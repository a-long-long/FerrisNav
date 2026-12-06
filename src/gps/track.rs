// 沿 GPX 轨迹精确插值定位源
// 按 GPX <time> 时间轴二分定位航段，段内线性插值经纬度/高程/速度，
// 航向取航段真实方位角；无有效时间时退化为按距离/点速度推进。
// 输出 NMEA GGA/RMC 喂入现有 parse_nmea 链路，UI 与导航逻辑无需改动。

use crate::data::gpx::GpxPoint;
use crate::gps::connection::{GpsEvent, GpsReader};
use crate::route::navigator::bearing;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

/// 插值出的一个定位快照
#[derive(Clone, Copy, Debug)]
pub struct TrackFix {
    pub lat: f64,
    pub lon: f64,
    pub ele: f64,
    pub speed_mps: f64,
    pub bearing_deg: f64,
    pub sec: f64,
}

/// 回放参数
#[derive(Clone, Copy, Debug)]
pub struct TrackPlayOptions {
    pub speed_factor: f64, // 1.0=按轨迹原始时间
    pub loop_track: bool,  // 到终点后从头循环
    pub tick_ms: u64,      // 定位输出间隔
}

impl Default for TrackPlayOptions {
    fn default() -> Self {
        Self { speed_factor: 1.0, loop_track: false, tick_ms: 200 }
    }
}

/// 轨迹时间轴：把"有时间戳"和"无时间戳"两种情况统一为单调递增秒轴
#[derive(Clone)]
pub struct TrackTimeline {
    pts: Vec<GpxPoint>,
    times: Vec<f64>,
    pub duration: f64,
    time_based: bool,
    first_unix: i64,
}

impl TrackTimeline {
    pub fn new(points: &[GpxPoint]) -> Self {
        let pts: Vec<GpxPoint> = points.iter()
            .filter(|p| p.lat.is_finite() && p.lon.is_finite() && (p.lat != 0.0 || p.lon != 0.0))
            .cloned().collect();
        let n = pts.len();
        if n < 2 {
            return Self { pts, times: Vec::new(), duration: 0.0, time_based: false, first_unix: 0 };
        }
        let time_based = pts[0].time > 0 && pts[n - 1].time > pts[0].time;
        let mut times = vec![0.0; n];
        if time_based {
            let t0 = pts[0].time;
            for i in 0..n {
                times[i] = (pts[i].time - t0).max(0) as f64;
                if i > 0 && times[i] <= times[i - 1] {
                    times[i] = times[i - 1] + 0.001; // 时间戳重复时保持单调
                }
            }
        } else {
            for i in 1..n {
                let d = haversine(pts[i - 1].lat, pts[i - 1].lon, pts[i].lat, pts[i].lon);
                let v = if pts[i].speed > 0.5 { pts[i].speed as f64 }
                        else if pts[i - 1].speed > 0.5 { pts[i - 1].speed as f64 }
                        else { 13.9 }; // 默认 50 km/h
                times[i] = times[i - 1] + d / v;
            }
        }
        let duration = times[n - 1];
        let first_unix = pts[0].time;
        Self { pts, times, duration, time_based, first_unix }
    }

    /// 相对时间 t_sec 处的插值定位
    pub fn at(&self, t_sec: f64) -> Option<TrackFix> {
        let n = self.pts.len();
        if n < 2 || self.duration <= 0.0 { return None; }
        let t = t_sec.clamp(0.0, self.duration);
        let mut i = self.times.partition_point(|&tv| tv <= t).saturating_sub(1);
        if i >= n - 1 { i = n - 2; }
        let (a, b) = (&self.pts[i], &self.pts[i + 1]);
        let span = (self.times[i + 1] - self.times[i]).max(1e-6);
        let f = ((t - self.times[i]) / span).clamp(0.0, 1.0);
        let lat = a.lat + (b.lat - a.lat) * f;
        let lon = a.lon + (b.lon - a.lon) * f;
        let ele = if a.ele.is_finite() && b.ele.is_finite() { a.ele + (b.ele - a.ele) * f }
                  else if b.ele.is_finite() { b.ele }
                  else if a.ele.is_finite() { a.ele }
                  else { 0.0 };
        let mut speed = haversine(a.lat, a.lon, b.lat, b.lon) / span;
        if a.speed > 0.0 && b.speed > 0.0 {
            speed = (a.speed as f64 + b.speed as f64) / 2.0;
        } else if b.speed > 0.0 {
            speed = b.speed as f64;
        } else if a.speed > 0.0 {
            speed = a.speed as f64;
        }
        Some(TrackFix {
            lat, lon, ele, speed_mps: speed,
            bearing_deg: bearing((a.lat, a.lon), (b.lat, b.lon)),
            sec: t,
        })
    }

    /// 回放时刻对应的 Unix 秒（无原始时间戳时返回 0，NMEA 只填相对时间）
    pub fn unix_at(&self, t_sec: f64) -> i64 {
        if self.time_based { self.first_unix + t_sec.round() as i64 } else { 0 }
    }
}

/// 便捷插值（每次重建时间轴；播放循环请用 TrackTimeline）
pub fn interpolate_at(points: &[GpxPoint], t_sec: f64) -> Option<TrackFix> {
    TrackTimeline::new(points).at(t_sec)
}

/// 启动后台轨迹回放定位源
pub fn start_track_playback(points: Vec<GpxPoint>, opts: TrackPlayOptions) -> GpsReader {
    let (tx, rx) = mpsc::channel::<GpsEvent>();
    let timeline = TrackTimeline::new(&points);
    let label = format!("GPX 轨迹回放 ({} 点 / {:.0}s)", timeline.pts_count(), timeline.duration);
    let worker = thread::spawn(move || {
        let mut play_t = 0.0f64;
        let mut last = Instant::now();
        loop {
            let now = Instant::now();
            let dt = now.duration_since(last).as_secs_f64();
            last = now;
            play_t += dt * opts.speed_factor.max(0.01);
            if play_t > timeline.duration {
                if opts.loop_track && timeline.duration > 0.0 {
                    play_t %= timeline.duration;
                } else {
                    let _ = tx.send(GpsEvent::Error("轨迹回放结束".into()));
                    return;
                }
            }
            if let Some(fix) = timeline.at(play_t) {
                let unix = timeline.unix_at(play_t);
                for line in fix_to_nmea(&fix, unix) {
                    if tx.send(GpsEvent::Line(line)).is_err() { return; }
                }
            }
            thread::sleep(Duration::from_millis(opts.tick_ms.max(20)));
        }
    });
    GpsReader::new(rx, label, worker)
}

impl TrackTimeline {
    fn pts_count(&self) -> usize { self.pts.len() }
}

/// 定位快照 → NMEA GGA + RMC（含 XOR 校验和）
pub fn fix_to_nmea(fix: &TrackFix, unix: i64) -> Vec<String> {
    let (lat_raw, lat_h) = fmt_lat(fix.lat);
    let (lon_raw, lon_h) = fmt_lon(fix.lon);
    let (time_s, date_s) = fmt_utc(unix);
    let alt = if fix.ele.is_finite() { fix.ele } else { 0.0 };
    let speed_kn = fix.speed_mps / 0.514444; // m/s → kn
    let gga = format!(
        "GPGGA,{},{},{},{},{},1,08,0.9,{:.1},M,10.0,M,,",
        time_s, lat_raw, lat_h, lon_raw, lon_h, alt);
    let rmc = format!(
        "GPRMC,{},A,{},{},{},{},{:.1},{:.1},{},,,A",
        time_s, lat_raw, lat_h, lon_raw, lon_h, speed_kn, fix.bearing_deg, date_s);
    [gga, rmc].iter().map(|body| {
        let cs = body.bytes().fold(0u8, |a, b| a ^ b);
        format!("${}*{:02X}", body, cs)
    }).collect()
}

fn fmt_lat(v: f64) -> (String, &'static str) {
    let h = if v >= 0.0 { "N" } else { "S" };
    let a = v.abs();
    let deg = a.floor() as u32;
    (format!("{:02}{:07.4}", deg, (a - a.floor()) * 60.0), h)
}

fn fmt_lon(v: f64) -> (String, &'static str) {
    let h = if v >= 0.0 { "E" } else { "W" };
    let a = v.abs();
    let deg = a.floor() as u32;
    (format!("{:03}{:07.4}", deg, (a - a.floor()) * 60.0), h)
}

fn fmt_utc(unix: i64) -> (String, String) {
    let secs = unix.max(0) as u64;
    let days = (secs / 86400) as i64;
    let sod = secs % 86400;
    let (y, m, d) = civil_from_days(days);
    (format!("{:02}{:02}{:02}.00", sod / 3600, (sod % 3600) / 60, sod % 60),
     format!("{:02}{:02}{:02}", d, m, y % 100))
}

/// Unix 天数 → 公历年月日（Howard Hinnant 算法，无 chrono 依赖）
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + if m <= 2 { 1 } else { 0 }, m, d)
}

fn haversine(a_lat: f64, a_lon: f64, b_lat: f64, b_lon: f64) -> f64 {
    let r = 6371000.0;
    let la1 = a_lat.to_radians();
    let la2 = b_lat.to_radians();
    let dla = (b_lat - a_lat).to_radians();
    let dlo = (b_lon - a_lon).to_radians();
    let h = (dla / 2.0).sin().powi(2) + la1.cos() * la2.cos() * (dlo / 2.0).sin().powi(2);
    2.0 * r * h.sqrt().asin()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gps::nmea::{parse_nmea, GpsInfo};

    fn pts_timed() -> Vec<GpxPoint> {
        vec![
            GpxPoint { lat: 39.0, lon: 117.0, ele: 10.0, time: 1_700_000_000, speed: 10.0 },
            GpxPoint { lat: 39.009, lon: 117.0, ele: 20.0, time: 1_700_000_100, speed: 10.0 },
            GpxPoint { lat: 39.009, lon: 117.009, ele: 30.0, time: 1_700_000_200, speed: 10.0 },
        ]
    }

    #[test]
    fn timed_interpolation_midpoint() {
        let tl = TrackTimeline::new(&pts_timed());
        assert_eq!(tl.duration, 200.0);
        let mid = tl.at(50.0).unwrap();
        assert!((mid.lat - 39.0045).abs() < 1e-9, "lat={}", mid.lat);
        assert!((mid.lon - 117.0).abs() < 1e-9);
        assert!((mid.ele - 15.0).abs() < 1e-6);
        assert!((mid.speed_mps - 10.0).abs() < 1e-6);
        // 正北向第一段 → bearing 0
        assert!(mid.bearing_deg < 0.1 || mid.bearing_deg > 359.9, "bearing={}", mid.bearing_deg);
        let end = tl.at(200.0).unwrap();
        assert!((end.lat - 39.009).abs() < 1e-9);
        assert!((end.bearing_deg - 90.0).abs() < 0.1, "bearing={}", end.bearing_deg);
    }

    #[test]
    fn untimed_uses_distance_and_speed() {
        let pts = vec![
            GpxPoint { lat: 39.0, lon: 117.0, ele: 0.0, time: 0, speed: 10.0 },
            GpxPoint { lat: 39.009, lon: 117.0, ele: 0.0, time: 0, speed: 10.0 },
        ];
        let tl = TrackTimeline::new(&pts);
        assert!((tl.duration - 100.17).abs() < 2.0, "duration={}", tl.duration);
        let mid = tl.at(tl.duration / 2.0).unwrap();
        assert!((mid.lat - 39.0045).abs() < 1e-3, "lat={}", mid.lat);
        assert!((mid.speed_mps - 10.0).abs() < 1e-6);
    }

    #[test]
    fn nmea_roundtrip_through_parse_nmea() {
        let fix = TrackFix {
            lat: 31.2304, lon: 121.4737, ele: 12.5,
            speed_mps: 13.9, bearing_deg: 45.0, sec: 0.0,
        };
        let mut gps = GpsInfo::default();
        for line in fix_to_nmea(&fix, 1_700_000_000) {
            assert!(line.starts_with('$') && line.contains('*'), "line={}", line);
            parse_nmea(&line, &mut gps);
        }
        assert!(gps.fix_valid);
        assert!((gps.latitude - 31.2304).abs() < 1e-4, "lat={}", gps.latitude);
        assert!((gps.longitude - 121.4737).abs() < 1e-4, "lon={}", gps.longitude);
        assert!((gps.speed_kmh - 50.0).abs() < 0.3, "kmh={}", gps.speed_kmh);
        assert!((gps.track_deg - 45.0).abs() < 0.1);
        assert!((gps.altitude - 12.5).abs() < 0.2);
    }

    #[test]
    fn interpolate_at_is_equivalent_to_timeline() {
        let pts = pts_timed();
        let a = interpolate_at(&pts, 123.0).unwrap();
        let b = TrackTimeline::new(&pts).at(123.0).unwrap();
        assert!((a.lat - b.lat).abs() < 1e-12 && (a.lon - b.lon).abs() < 1e-12);
    }
}
