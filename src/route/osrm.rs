// OSRM 在线路由兜底：本地 OBF 路网规划失败时走公共 OSRM（对齐 nav-desktop OnlineRouting）
// 网络请求放到后台线程，UI 线程只入队 / 轮询结果，避免阻塞。

use crate::model::route::{Maneuver, Route};
use std::sync::mpsc;

const OSRM_URL: &str = "https://router.project-osrm.org/route/v1/driving";

/// 一次 OSRM 规划结果
#[derive(Clone, Debug)]
pub struct OsrmResult {
    pub from: (f64, f64),
    pub to: (f64, f64),
    pub route: Result<Route, String>,
}

/// 后台 OSRM 规划器（单线程串行请求，去重进行中的请求）
pub struct OsrmPlanner {
    tx: mpsc::Sender<((f64, f64), (f64, f64))>,
    rx: mpsc::Receiver<OsrmResult>,
}

impl Default for OsrmPlanner {
    fn default() -> Self { Self::new() }
}

impl OsrmPlanner {
    pub fn new() -> Self {
        let (req_tx, req_rx) = mpsc::channel::<((f64, f64), (f64, f64))>();
        let (res_tx, res_rx) = mpsc::channel::<OsrmResult>();
        std::thread::spawn(move || {
            while let Ok((from, to)) = req_rx.recv() {
                let route = plan_blocking(from, to);
                let _ = res_tx.send(OsrmResult { from, to, route });
            }
        });
        Self { tx: req_tx, rx: res_rx }
    }

    /// 入队规划请求
    pub fn request(&self, from: (f64, f64), to: (f64, f64)) {
        let _ = self.tx.send((from, to));
    }

    /// 取出已完成的结果（非阻塞）
    pub fn poll(&self) -> Option<OsrmResult> {
        match self.rx.try_recv() {
            Ok(r) => Some(r),
            Err(_) => None,
        }
    }
}

/// 同步请求 OSRM（只在后台线程调用）
pub fn plan_blocking(from: (f64, f64), to: (f64, f64)) -> Result<Route, String> {
    let url = format!("{}/{},{};{},{}?overview=full&geometries=geojson",
                      OSRM_URL, from.1, from.0, to.1, to.0);
    let body = ureq::get(&url)
        .set("User-Agent", "FerrisNav/0.1")
        .timeout(std::time::Duration::from_secs(15))
        .call()
        .map_err(|e| format!("OSRM 请求失败: {}", e))?
        .into_string()
        .map_err(|e| format!("OSRM 响应读取失败: {}", e))?;
    parse_geojson(&body)
}

/// 解析 OSRM GeoJSON 响应为 Route：coordinates 是 [lon, lat] 数组
pub fn parse_geojson(body: &str) -> Result<Route, String> {
    let json: serde_json::Value = serde_json::from_str(body)
        .map_err(|e| format!("OSRM JSON 解析失败: {}", e))?;
    let route = json.get("routes").and_then(|r| r.get(0))
        .ok_or_else(|| "OSRM 未返回线路".to_string())?;
    let coords = route.get("geometry").and_then(|g| g.get("coordinates"))
        .and_then(|c| c.as_array())
        .ok_or_else(|| "OSRM 无 geometry.coordinates".to_string())?;
    let points: Vec<(f64, f64)> = coords.iter().filter_map(|p| {
        let a = p.as_array()?;
        let lon = a.get(0)?.as_f64()?;
        let lat = a.get(1)?.as_f64()?;
        Some((lat, lon))
    }).collect();
    if points.len() < 2 { return Err("OSRM 线路点数不足".into()); }
    let dist = route.get("distance").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let time = route.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let mut r = Route::new(points.len(), dist, time);
    r.points = points;
    r.cum = cumulative(&r.points);
    r.speeds = vec![0.0; r.cum.len()];
    r.maneuvers.push(Maneuver {
        turn_type: "start".into(),
        street: String::new(),
        dist_from_start: 0.0,
        ..Default::default()
    });
    r.source = "OSRM 在线路由".into();
    Ok(r)
}

fn cumulative(pts: &[(f64, f64)]) -> Vec<f64> {
    let mut out = vec![0.0; pts.len()];
    for i in 1..pts.len() {
        out[i] = out[i - 1] + haversine(pts[i - 1], pts[i]);
    }
    out
}

fn haversine(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (la1, lo1) = (a.0.to_radians(), a.1.to_radians());
    let (la2, lo2) = (b.0.to_radians(), b.1.to_radians());
    let h = ((la2 - la1) / 2.0).sin().powi(2)
        + la1.cos() * la2.cos() * ((lo2 - lo1) / 2.0).sin().powi(2);
    2.0 * 6371008.8 * h.sqrt().asin()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_osrm_geojson() {
        let body = r#"{"routes":[{"distance":1234.5,"duration":120.0,"geometry":{"coordinates":[[117.0,39.0],[117.1,39.1],[117.2,39.2]]}}]}"#;
        let r = parse_geojson(body).unwrap();
        assert_eq!(r.points.len(), 3);
        assert!((r.points[0].0 - 39.0).abs() < 1e-9);
        assert!((r.total_distance - 1234.5).abs() < 1e-6);
        assert!(r.cum[2] > r.cum[1] && r.cum[1] > 0.0);
        assert_eq!(r.source, "OSRM 在线路由");
    }

    #[test]
    fn parse_osrm_no_route() {
        assert!(parse_geojson(r#"{"routes":[]}"#).is_err());
        assert!(parse_geojson(r#"{"code":"NoRoute"}"#).is_err());
    }

    #[test]
    fn planner_is_nonblocking() {
        let p = OsrmPlanner::new();
        assert!(p.poll().is_none()); // 未请求时无结果，不阻塞
    }

    #[test]
    fn parse_geojson_extracts_route_metadata() {
        // P1 #3：验证 OSRM 返回的距离/时长被正确映射到 Route
        let body = r#"{
            "code": "Ok",
            "routes": [{
                "distance": 5432.1,
                "duration": 480.5,
                "geometry": {"coordinates": [[116.4,39.9],[116.5,39.95],[116.6,40.0]]}
            }]
        }"#;
        let r = parse_geojson(body).unwrap();
        assert_eq!(r.points.len(), 3);
        assert_eq!(r.source, "OSRM 在线路由");
        assert!((r.total_distance - 5432.1).abs() < 1.0);
        assert!((r.total_time - 480.5).abs() < 1.0);
        // 累积距离单调递增
        for i in 1..r.cum.len() {
            assert!(r.cum[i] > r.cum[i-1], "cum[{}] 应大于 cum[{}]", i, i-1);
        }
    }
}
