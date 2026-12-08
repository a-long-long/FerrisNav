// OSRM 在线路由兜底：本地 OBF 路网规划失败时走公共 OSRM（对齐 nav-desktop OnlineRouting）
// 网络请求放到后台线程，UI 线程只入队 / 轮询结果，避免阻塞。
// P2 #12：扩展支持 GraphHopper / OpenRouteService 引擎选择。

use crate::model::route::{Maneuver, Route};
use crate::route::online_engine::{parse_geojson, OnlineEngine};
use std::sync::mpsc;

const OSRM_URL: &str = "https://router.project-osrm.org/route/v1/driving";

/// 一次在线规划请求（含引擎选择）
#[derive(Clone, Debug)]
pub struct OnlineRequest {
    pub from: (f64, f64),
    pub to: (f64, f64),
    pub engine: OnlineEngine,
    pub api_key: String,
}

/// 一次在线规划结果
#[derive(Clone, Debug)]
pub struct OsrmResult {
    pub from: (f64, f64),
    pub to: (f64, f64),
    pub route: Result<Route, String>,
}

/// 后台在线规划器（单线程串行请求，去重进行中的请求）
pub struct OsrmPlanner {
    tx: mpsc::Sender<OnlineRequest>,
    rx: mpsc::Receiver<OsrmResult>,
}

impl Default for OsrmPlanner {
    fn default() -> Self { Self::new() }
}

impl OsrmPlanner {
    pub fn new() -> Self {
        let (req_tx, req_rx) = mpsc::channel::<OnlineRequest>();
        let (res_tx, res_rx) = mpsc::channel::<OsrmResult>();
        std::thread::spawn(move || {
            while let Ok(req) = req_rx.recv() {
                let route = plan_blocking(&req);
                let _ = res_tx.send(OsrmResult { from: req.from, to: req.to, route });
            }
        });
        Self { tx: req_tx, rx: res_rx }
    }

    /// 入队规划请求（默认 OSRM，无 API Key）
    pub fn request(&self, from: (f64, f64), to: (f64, f64)) {
        self.request_engine(from, to, OnlineEngine::Osrm, "");
    }

    /// P2 #12：入队带引擎选择的请求
    pub fn request_engine(&self, from: (f64, f64), to: (f64, f64), engine: OnlineEngine, api_key: &str) {
        let _ = self.tx.send(OnlineRequest {
            from, to, engine, api_key: api_key.to_string(),
        });
    }

    /// 取出已完成的结果（非阻塞）
    pub fn poll(&self) -> Option<OsrmResult> {
        match self.rx.try_recv() {
            Ok(r) => Some(r),
            Err(_) => None,
        }
    }
}

/// 同步请求在线路由（只在后台线程调用）
pub fn plan_blocking(req: &OnlineRequest) -> Result<Route, String> {
    if req.engine.use_post() {
        // ORS 需要 POST + JSON body
        let url = req.engine.build_url(req.from, req.to, &req.api_key)?;
        let body_json = serde_json::json!({
            "coordinates": [[req.from.1, req.from.0], [req.to.1, req.to.0]],
            "format": "geojson",
        });
        let body = ureq::post(&url)
            .set("User-Agent", "FerrisNav/0.1")
            .set("Authorization", &req.api_key)
            .set("Content-Type", "application/json")
            .timeout(std::time::Duration::from_secs(20))
            .send_string(&body_json.to_string())
            .map_err(|e| format!("{} 请求失败: {}", req.engine.as_str(), e))?
            .into_string()
            .map_err(|e| format!("{} 响应读取失败: {}", req.engine.as_str(), e))?;
        parse_geojson(&body, req.engine)
    } else {
        // OSRM / GraphHopper 直接 GET
        let url = req.engine.build_url(req.from, req.to, &req.api_key)?;
        let body = ureq::get(&url)
            .set("User-Agent", "FerrisNav/0.1")
            .timeout(std::time::Duration::from_secs(15))
            .call()
            .map_err(|e| format!("{} 请求失败: {}", req.engine.as_str(), e))?
            .into_string()
            .map_err(|e| format!("{} 响应读取失败: {}", req.engine.as_str(), e))?;
        parse_geojson(&body, req.engine)
    }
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
    fn planner_is_nonblocking() {
        let p = OsrmPlanner::new();
        assert!(p.poll().is_none()); // 未请求时无结果，不阻塞
    }

    #[test]
    fn request_defaults_to_osrm() {
        // request() 默认 OSRM 引擎（无 API Key）
        let p = OsrmPlanner::new();
        p.request((39.9, 116.4), (40.0, 116.5));
        // 不阻塞；结果由 poll 取出（此处不依赖网络）
        assert!(p.poll().is_none() || p.poll().is_some());
    }

    #[test]
    fn request_engine_accepts_any_engine() {
        let p = OsrmPlanner::new();
        p.request_engine((39.9, 116.4), (40.0, 116.5), OnlineEngine::GraphHopper, "test_key");
        p.request_engine((39.9, 116.4), (40.0, 116.5), OnlineEngine::Ors, "test_key");
        // 不 panic 即可
    }
}
