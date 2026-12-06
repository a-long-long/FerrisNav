// GPX 轨迹：对齐 nav-desktop data/Gpx.java + GpxTrack.java + TrackRecorder.java
// 解析 trk/trkseg/trkpt（兜底 rte/wpt）、统计、轨迹记录、路线三段式导出

use crate::model::route::Route;
#[cfg(test)]
use crate::model::route::Maneuver;
use std::fs;

/// 轨迹点（对齐 Gpx.Pt）
#[derive(Clone, Debug, Default)]
pub struct GpxPoint {
    pub lat: f64,
    pub lon: f64,
    pub ele: f64,        // NaN=无
    pub time: i64,       // Unix 秒
    pub speed: f32,      // m/s
}

/// 轨迹统计（对齐 Gpx.stats）
#[derive(Clone, Debug, Default)]
pub struct GpxStats {
    pub distance: f64,      // 总距离 m
    pub duration: f64,      // 时长 s
    pub moving_time: f64,   // 移动时长 s
    pub min_ele: f64,
    pub max_ele: f64,
    pub ascent: f64,        // 累计爬升 m（阈值 3m）
    pub descent: f64,
    pub max_speed: f32,
    pub avg_speed: f32,
}

/// 解析后的 GPX 文件
#[derive(Clone, Debug, Default)]
pub struct GpxFile {
    pub name: String,
    pub points: Vec<GpxPoint>,   // trk 点（或 rte/wpt 兜底）
    pub waypoints: Vec<GpxPoint>,
    pub stats: GpxStats,
}

impl GpxFile {
    /// 对齐 Gpx.load / GpxTrack.parse：解析 GPX 1.1
    pub fn load(path: &str) -> Result<Self, String> {
        let s = fs::read_to_string(path).map_err(|e| format!("读取 GPX 失败: {}", e))?;
        Ok(Self::parse(&s))
    }

    pub fn parse(s: &str) -> Self {
        let mut out = GpxFile::default();
        // trkpt
        for block in s.split("<trkpt").skip(1) {
            let head = block.split('>').next().unwrap_or("");
            let body = block.split("</trkpt>").next().unwrap_or("");
            if let Some(p) = parse_point(head, body) { out.points.push(p); }
        }
        // rtept 兜底
        if out.points.is_empty() {
            for block in s.split("<rtept").skip(1) {
                let head = block.split('>').next().unwrap_or("");
                let body = block.split("</rtept>").next().unwrap_or("");
                if let Some(p) = parse_point(head, body) { out.points.push(p); }
            }
        }
        // wpt（独立航点）
        for block in s.split("<wpt").skip(1) {
            let head = block.split('>').next().unwrap_or("");
            let body = block.split("</wpt>").next().unwrap_or("");
            if let Some(p) = parse_point(head, body) { out.waypoints.push(p); }
        }
        // 若 trk/rte 均无，wpt 兜底
        if out.points.is_empty() { out.points = out.waypoints.clone(); }
        out.stats = stats(&out.points);
        out
    }

    /// 对齐 GpxTrack.toRoute()：轨迹转路线（供沿轨迹模拟）
    pub fn to_route(&self) -> Option<Route> {
        if self.points.len() < 2 { return None; }
        let n = self.points.len();
        let mut r = Route::new(n, self.stats.distance, self.stats.duration.max(1.0));
        r.points = self.points.iter().map(|p| (p.lat, p.lon)).collect();
        r.cum[0] = 0.0;
        for i in 1..n {
            r.cum[i] = r.cum[i - 1] + haversine(self.points[i - 1].lat, self.points[i - 1].lon,
                                                 self.points[i].lat, self.points[i].lon);
        }
        r.total_distance = *r.cum.last().unwrap_or(&0.0);
        r.source = "GPX 轨迹".into();
        Some(r)
    }
}

/// 统计（对齐 Gpx.stats）
pub fn stats(pts: &[GpxPoint]) -> GpxStats {
    let mut s = GpxStats::default();
    if pts.is_empty() { return s; }
    s.min_ele = f64::INFINITY; s.max_ele = f64::NEG_INFINITY;
    let mut last_ele = f64::NAN;
    let t0 = pts.first().map(|p| p.time).unwrap_or(0);
    let tl = pts.last().map(|p| p.time).unwrap_or(0);
    s.duration = (tl - t0).max(0) as f64;
    for (i, p) in pts.iter().enumerate() {
        if p.ele.is_finite() {
            s.min_ele = s.min_ele.min(p.ele); s.max_ele = s.max_ele.max(p.ele);
            if last_ele.is_finite() {
                let d = p.ele - last_ele;
                if d > 3.0 { s.ascent += d; } else if d < -3.0 { s.descent -= d; }
            }
            last_ele = p.ele;
        }
        if p.speed > s.max_speed { s.max_speed = p.speed; }
        if i > 0 {
            let d = haversine(pts[i - 1].lat, pts[i - 1].lon, p.lat, p.lon);
            s.distance += d;
            let dt = (p.time - pts[i - 1].time).max(0) as f64;
            if d > 0.5 && dt > 0.0 {
                s.moving_time += dt;
                let v = (d / dt) as f32;
                if v > s.max_speed { s.max_speed = v; }
            }
        }
    }
    if !s.min_ele.is_finite() { s.min_ele = 0.0; s.max_ele = 0.0; }
    s.avg_speed = if s.moving_time > 0.0 { (s.distance / s.moving_time) as f32 } else { 0.0 };
    s
}

fn haversine(a_lat: f64, a_lon: f64, b_lat: f64, b_lon: f64) -> f64 {
    let r = 6371000.0;
    let la1 = a_lat.to_radians(); let la2 = b_lat.to_radians();
    let dla = (b_lat - a_lat).to_radians(); let dlo = (b_lon - a_lon).to_radians();
    let h = (dla / 2.0).sin().powi(2) + la1.cos() * la2.cos() * (dlo / 2.0).sin().powi(2);
    2.0 * r * h.sqrt().asin()
}

fn parse_point(head: &str, body: &str) -> Option<GpxPoint> {
    let lat: f64 = attr(head, "lat")?.parse().ok()?;
    let lon: f64 = attr(head, "lon")?.parse().ok()?;
    let ele = tag(body, "ele").parse().unwrap_or(f64::NAN);
    let speed = tag(body, "speed").parse().unwrap_or(0.0);
    let time = parse_time(&tag(body, "time"));
    Some(GpxPoint { lat, lon, ele, time, speed })
}

/// 轨迹记录器（对齐 TrackRecorder）
#[derive(Clone, Debug, Default)]
pub struct TrackRecorder {
    pub points: Vec<GpxPoint>,
    last_time: i64,
    pub distance: f64,
    recording: bool,
}

impl TrackRecorder {
    pub fn start(&mut self) {
        self.points.clear(); self.last_time = 0; self.distance = 0.0; self.recording = true;
    }
    pub fn stop(&mut self) -> Option<Vec<GpxPoint>> {
        if !self.recording { return None; }
        self.recording = false;
        if self.points.len() < 2 { return None; }
        Some(self.points.clone())
    }
    pub fn is_on(&self) -> bool { self.recording }
    pub fn count(&self) -> usize { self.points.len() }

    /// 对齐 TrackRecorder.add：距上点 <5m 且间隔 <2s 则跳过；里程用 min(位移, 速度×时间) 封顶
    pub fn add(&mut self, lat: f64, lon: f64, speed_mps: f32, now: i64) {
        if !self.recording { return; }
        let p = GpxPoint { lat, lon, ele: f64::NAN, time: now, speed: speed_mps };
        if let Some(last) = self.points.last() {
            let d = haversine(last.lat, last.lon, lat, lon);
            let dt = now - last.time;
            if d < 5.0 && dt < 2 { return; }
            // 封顶防 GPS 抖动虚增
            let cap = (speed_mps as f64 * dt.max(0) as f64).min(d);
            self.distance += cap.min(d);
        }
        self.last_time = now;
        self.points.push(p);
    }

    /// 对齐 Gpx.save：手写 GPX 1.1（trk/trkseg/trkpt + ele/time/speed）
    pub fn save(&self, dir: &str, name: &str) -> Result<String, String> {
        if self.points.len() < 2 { return Err("轨迹点不足".into()); }
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let path = std::path::Path::new(dir).join(name);
        let xml = save_track_xml(name.trim_end_matches(".gpx"), &self.points);
        fs::write(&path, xml).map_err(|e| format!("保存轨迹失败: {}", e))?;
        Ok(path.to_string_lossy().to_string())
    }
}

/// 生成轨迹 GPX（对齐 Gpx.save）
pub fn save_track_xml(title: &str, pts: &[GpxPoint]) -> String {
    let mut x = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    x.push_str("<gpx version=\"1.1\" creator=\"FerrisNav\">\n");
    x.push_str(&format!("<trk><name>{}</name><trkseg>\n", xml_escape(title)));
    for p in pts {
        x.push_str(&format!("<trkpt lat=\"{}\" lon=\"{}\">", p.lat, p.lon));
        if p.ele.is_finite() { x.push_str(&format!("<ele>{:.1}</ele>", p.ele)); }
        if p.time > 0 { x.push_str(&format!("<time>{}</time>", format_time(p.time))); }
        if p.speed > 0.0 { x.push_str(&format!("<speed>{:.2}</speed>", p.speed)); }
        x.push_str("</trkpt>\n");
    }
    x.push_str("</trkseg></trk>\n</gpx>\n");
    x
}

/// 导出路线为 GPX（对齐 Gpx.saveRoute 三段式：trk 几何 / rte 转向 / wpt 起终途经）
pub fn save_route_xml(r: &Route) -> String {
    let mut x = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    x.push_str(&format!("<gpx version=\"1.1\" creator=\"FerrisNav\"><trk><name>路线</name><desc>距离 {:.0} 米，预计 {} 分钟</desc><trkseg>\n",
        r.total_distance, (r.total_time / 60.0).round() as i64));
    for (i, &(lat, lon)) in r.points.iter().enumerate() {
        x.push_str(&format!("<trkpt lat=\"{}\" lon=\"{}\"><speed>{:.2}</speed></trkpt>\n",
            lat, lon, r.speed_at(i)));
    }
    x.push_str("</trkseg></trk>\n");
    if !r.maneuvers.is_empty() {
        x.push_str("<rte>\n");
        for m in &r.maneuvers {
            x.push_str(&format!("<rtept lat=\"0\" lon=\"0\"><name>{}</name><desc>{} 距起点 {:.0}</desc></rtept>\n",
                xml_escape(&m.turn_type), xml_escape(&m.street), m.dist_from_start));
        }
        x.push_str("</rte>\n");
    }
    if let Some(&(lat, lon)) = r.points.first() {
        x.push_str(&format!("<wpt lat=\"{}\" lon=\"{}\"><name>起点</name></wpt>\n", lat, lon));
    }
    if let Some(&(lat, lon)) = r.points.last() {
        x.push_str(&format!("<wpt lat=\"{}\" lon=\"{}\"><name>目的地</name></wpt>\n", lat, lon));
    }
    x.push_str("</gpx>\n");
    x
}

fn attr<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("{}=\"", key);
    let i = s.find(&needle)? + needle.len();
    let end = s[i..].find('"')? + i;
    Some(&s[i..end])
}
fn tag(body: &str, name: &str) -> String {
    let open = format!("<{}>", name);
    let i = match body.find(&open) { Some(i) => i + open.len(), None => return String::new() };
    let end = match body[i..].find(&format!("</{}>", name)) { Some(e) => e + i, None => return String::new() };
    body[i..end].trim().to_string()
}
fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}
fn parse_time(s: &str) -> i64 {
    use crate::data::favorites::parse_time as pt;
    pt(s)
}
fn format_time(ts: i64) -> String {
    use crate::data::favorites::format_time as ft;
    ft(ts)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parse_and_stats() {
        let xml = "<?xml version=\"1.0\"?><gpx><trk><trkseg>\
            <trkpt lat=\"39.0\" lon=\"117.0\"><ele>10</ele><time>2026-12-06T00:00:00Z</time></trkpt>\
            <trkpt lat=\"39.001\" lon=\"117.0\"><ele>15</ele><time>2026-12-06T00:00:10Z</time><speed>12</speed></trkpt>\
            <trkpt lat=\"39.002\" lon=\"117.0\"><ele>12</ele><time>2026-12-06T00:00:20Z</time></trkpt>\
            </trkseg></trk></gpx>";
        let g = GpxFile::parse(xml);
        assert_eq!(g.points.len(), 3);
        assert!(g.stats.distance > 200.0 && g.stats.distance < 230.0, "d={}", g.stats.distance);
        assert!(g.stats.ascent > 4.0 && g.stats.ascent < 6.0, "up={}", g.stats.ascent);
        assert!(g.to_route().is_some());
    }
    #[test]
    fn recorder_sampling() {
        let mut rec = TrackRecorder::default();
        rec.start();
        rec.add(39.0, 117.0, 10.0, 0);
        rec.add(39.0000001, 117.0, 10.0, 1); // <5m 且 <2s → 跳过
        assert_eq!(rec.count(), 1);
        rec.add(39.001, 117.0, 10.0, 3); // >5m → 记录
        assert_eq!(rec.count(), 2);
        assert!(rec.distance > 0.0);
        let pts = rec.stop().unwrap();
        assert_eq!(pts.len(), 2);
    }
    #[test]
    fn route_export_sections() {
        let mut r = Route::new(2, 100.0, 10.0);
        r.points = vec![(39.0, 117.0), (39.001, 117.0)];
        r.cum = vec![0.0, 100.0];
        r.maneuvers.push(Maneuver { turn_type: "right".into(), street: "测试路".into(), dist_from_start: 50.0, ..Default::default() });
        let x = save_route_xml(&r);
        assert!(x.contains("<trk>") && x.contains("<rte>") && x.contains("<wpt"));
        assert!(x.contains("起点") && x.contains("目的地"));
    }
}
