// P2 #12 在线路由引擎：OSRM / GraphHopper / OpenRouteService
// 三者都接受 (lon,lat) 序列，返回 GeoJSON coordinates。统一解析为 Route。
// 对齐 OsmAnd OnlineRoutingEngine（OSRM/GraphHopper/ORS 三选一）。

use crate::model::route::{Maneuver, Route};

/// 在线路由引擎枚举
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnlineEngine {
    Osrm,
    GraphHopper,
    Ors,
}

impl Default for OnlineEngine {
    fn default() -> Self { OnlineEngine::Osrm }
}

impl OnlineEngine {
    pub fn from_str(s: &str) -> Self {
        match s {
            "graphhopper" | "gh" => OnlineEngine::GraphHopper,
            "ors" | "openrouteservice" => OnlineEngine::Ors,
            _ => OnlineEngine::Osrm,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            OnlineEngine::Osrm => "osrm",
            OnlineEngine::GraphHopper => "graphhopper",
            OnlineEngine::Ors => "ors",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            OnlineEngine::Osrm => "OSRM（公共）",
            OnlineEngine::GraphHopper => "GraphHopper（需 API Key）",
            OnlineEngine::Ors => "OpenRouteService（需 API Key）",
        }
    }

    /// 构造请求 URL。key 仅 GraphHopper/ORS 用。
    pub fn build_url(self, from: (f64, f64), to: (f64, f64), key: &str) -> Result<String, String> {
        let (flon, flat) = (from.1, from.0);
        let (tlon, tlat) = (to.1, to.0);
        match self {
            OnlineEngine::Osrm => Ok(format!(
                "https://router.project-osrm.org/route/v1/driving/{},{};{},{}?overview=full&geometries=geojson",
                flon, flat, tlon, tlat)),
            OnlineEngine::GraphHopper => {
                if key.trim().is_empty() {
                    return Err("GraphHopper 需要 API Key（设置页→在线路由填 gh_key）".into());
                }
                Ok(format!(
                    "https://graphhopper.com/api/1/route?point={},{}&point={},{}&profile=car&instructions=false&calc_points=true&points_encoded=false&key={}",
                    flat, flon, tlat, tlon, key.trim()))
            }
            OnlineEngine::Ors => {
                if key.trim().is_empty() {
                    return Err("OpenRouteService 需要 API Key（设置页→在线路由填 ors_key）".into());
                }
                Ok(format!(
                    "https://api.openrouteservice.org/v2/directions/driving-car/geojson",
                ))
                // 实际请求走 POST（见 plan_blocking_post）
            }
        }
    }

    /// ORS 需要 POST + JSON body；OSRM/GraphHopper 直接 GET
    pub fn use_post(self) -> bool {
        matches!(self, OnlineEngine::Ors)
    }

    /// 对应 source 字符串
    pub fn source_label(self) -> &'static str {
        match self {
            OnlineEngine::Osrm => "OSRM 在线路由",
            OnlineEngine::GraphHopper => "GraphHopper 在线路由",
            OnlineEngine::Ors => "OpenRouteService 在线路由",
        }
    }
}

/// 从响应 body 解析 Route
/// 三者实际返回形态：
/// - OSRM: routes[0].geometry.coordinates = [[lon,lat],...]，指标 routes[0].distance/duration(秒)
/// - GraphHopper: paths[0].points.coordinates = [[lon,lat],...]（points_encoded=false），
///   指标 paths[0].distance + paths[0].time(毫秒)；部分网关会返回 GeoJSON features
/// - ORS /geojson: features[0].geometry.coordinates = [[lon,lat],...]，
///   指标 features[0].properties.summary.distance/duration(秒)
pub fn parse_geojson(body: &str, engine: OnlineEngine) -> Result<Route, String> {
    let json: serde_json::Value = serde_json::from_str(body)
        .map_err(|e| format!("{} JSON 解析失败: {}", engine.as_str(), e))?;

    // 取 coordinates 数组
    let coords = extract_coordinates(&json, engine)
        .ok_or_else(|| format!("{} 未返回线路 coordinates", engine.as_str()))?;

    let points: Vec<(f64, f64)> = coords.iter().filter_map(|p| {
        let a = p.as_array()?;
        let lon = a.get(0)?.as_f64()?;
        let lat = a.get(1)?.as_f64()?;
        Some((lat, lon))
    }).collect();
    if points.len() < 2 {
        return Err(format!("{} 线路点数不足", engine.as_str()));
    }

    // 取 distance/duration（不同引擎字段位置不同）
    let (dist, time) = extract_metrics(&json, engine);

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
    r.source = engine.source_label().into();
    Ok(r)
}

fn extract_coordinates<'a>(json: &'a serde_json::Value, engine: OnlineEngine) -> Option<&'a Vec<serde_json::Value>> {
    match engine {
        OnlineEngine::Osrm => json.get("routes")?.get(0)?
            .get("geometry")?.get("coordinates")?.as_array(),
        OnlineEngine::GraphHopper => {
            // P1-6：GraphHopper /route 返回 paths[0].points.coordinates。
            if let Some(coords) = json.get("paths").and_then(|p| p.get(0))
                .and_then(|path| path.get("points"))
                .and_then(|pts| pts.get("coordinates"))
                .and_then(|c| c.as_array()) {
                return Some(coords);
            }
            // 兼容直接返回 GeoJSON FeatureCollection 的部署/网关。
            json.get("features")?.get(0)?
                .get("geometry")?.get("coordinates")?.as_array()
        }
        OnlineEngine::Ors => {
            // P1-6：ORS /geojson 返回 FeatureCollection：features[0].geometry.coordinates。
            if let Some(coords) = json.get("features").and_then(|f| f.get(0))
                .and_then(|feat| feat.get("geometry"))
                .and_then(|g| g.get("coordinates"))
                .and_then(|c| c.as_array()) {
                return Some(coords);
            }
            // 兼容 routes[0] 形态。
            json.get("routes")?.get(0)?
                .get("geometry")?.get("coordinates")?.as_array()
        }
    }
}

fn extract_metrics(json: &serde_json::Value, engine: OnlineEngine) -> (f64, f64) {
    match engine {
        OnlineEngine::Osrm => {
            let Some(route) = json.get("routes").and_then(|r| r.get(0)) else { return (0.0, 0.0); };
            (
                route.get("distance").and_then(|v| v.as_f64()).unwrap_or(0.0),
                route.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0),
            )
        }
        OnlineEngine::GraphHopper => {
            // P1-6：GraphHopper paths[0].distance + paths[0].time（毫秒）。
            if let Some(path) = json.get("paths").and_then(|p| p.get(0)) {
                let dist = path.get("distance").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let time_ms = path.get("time").and_then(|v| v.as_f64()).unwrap_or(0.0);
                return (dist, time_ms / 1000.0);
            }
            // 兼容 GeoJSON features[0].properties（duration 已是秒）。
            if let Some(p) = json.get("features").and_then(|f| f.get(0))
                .and_then(|f| f.get("properties")) {
                let dist = p.get("distance").and_then(|v| v.as_f64())
                    .or_else(|| p.get("summary").and_then(|s| s.get("distance")).and_then(|v| v.as_f64()))
                    .unwrap_or(0.0);
                let time = p.get("duration").and_then(|v| v.as_f64())
                    .or_else(|| p.get("summary").and_then(|s| s.get("duration")).and_then(|v| v.as_f64()))
                    .unwrap_or(0.0);
                return (dist, time);
            }
            (0.0, 0.0)
        }
        OnlineEngine::Ors => {
            // P1-6：ORS /geojson 指标在 features[0].properties.summary.distance/duration。
            if let Some(props) = json.get("features").and_then(|f| f.get(0))
                .and_then(|f| f.get("properties")) {
                let summary = props.get("summary");
                let dist = summary.and_then(|s| s.get("distance")).and_then(|v| v.as_f64())
                    .or_else(|| props.get("distance").and_then(|v| v.as_f64()))
                    .unwrap_or(0.0);
                let time = summary.and_then(|s| s.get("duration")).and_then(|v| v.as_f64())
                    .or_else(|| props.get("duration").and_then(|v| v.as_f64()))
                    .unwrap_or(0.0);
                return (dist, time);
            }
            if let Some(route) = json.get("routes").and_then(|r| r.get(0)) {
                let dist = route.get("distance").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let time = route.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0);
                return (dist, time);
            }
            (0.0, 0.0)
        }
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
    fn engine_from_str_roundtrip() {
        assert_eq!(OnlineEngine::from_str("osrm"), OnlineEngine::Osrm);
        assert_eq!(OnlineEngine::from_str("graphhopper"), OnlineEngine::GraphHopper);
        assert_eq!(OnlineEngine::from_str("gh"), OnlineEngine::GraphHopper);
        assert_eq!(OnlineEngine::from_str("ors"), OnlineEngine::Ors);
        assert_eq!(OnlineEngine::from_str("openrouteservice"), OnlineEngine::Ors);
        assert_eq!(OnlineEngine::from_str("unknown"), OnlineEngine::Osrm);
    }

    #[test]
    fn osrm_url_contains_lon_lat() {
        let url = OnlineEngine::Osrm.build_url((39.9, 116.4), (40.0, 116.5), "").unwrap();
        println!("OSRM URL: {}", url);
        // f64 to_string: 116.4 -> "116.4", 39.9 -> "39.9", 116.5 -> "116.5", 40.0 -> "40"
        assert_eq!(url,
            "https://router.project-osrm.org/route/v1/driving/116.4,39.9;116.5,40?overview=full&geometries=geojson");
    }

    #[test]
    fn graphhopper_requires_key() {
        assert!(OnlineEngine::GraphHopper.build_url((39.9, 116.4), (40.0, 116.5), "").is_err());
        let url = OnlineEngine::GraphHopper.build_url((39.9, 116.4), (40.0, 116.5), "mykey").unwrap();
        assert!(url.contains("graphhopper.com"));
        assert!(url.contains("mykey"));
    }

    #[test]
    fn ors_requires_key_and_uses_post() {
        assert!(OnlineEngine::Ors.build_url((39.9, 116.4), (40.0, 116.5), "").is_err());
        assert!(OnlineEngine::Ors.use_post());
        assert!(!OnlineEngine::Osrm.use_post());
    }

    #[test]
    fn parse_osrm_geojson() {
        let body = r#"{"routes":[{"distance":1234.5,"duration":120.0,"geometry":{"coordinates":[[117.0,39.0],[117.1,39.1],[117.2,39.2]]}}]}"#;
        let r = parse_geojson(body, OnlineEngine::Osrm).unwrap();
        assert_eq!(r.points.len(), 3);
        assert_eq!(r.source, "OSRM 在线路由");
    }

    #[test]
    fn parse_graphhopper_paths_response() {
        // P1-6：GraphHopper /route 实际返回 paths[]，time 为毫秒，points 未编码时是 coordinates 对象。
        let body = r#"{
            "paths": [{
                "distance": 5000.0,
                "time": 300000,
                "points": {"coordinates": [[116.4,39.9],[116.5,39.95],[116.6,40.0]]}
            }]
        }"#;
        let r = parse_geojson(body, OnlineEngine::GraphHopper).unwrap();
        assert_eq!(r.points.len(), 3);
        assert!((r.total_distance - 5000.0).abs() < 1.0);
        assert!((r.total_time - 300.0).abs() < 1.0);
        assert_eq!(r.source, "GraphHopper 在线路由");
    }

    #[test]
    fn parse_ors_featurecollection_response() {
        // P1-6：ORS /geojson 返回 FeatureCollection，指标在 properties.summary。
        let body = r#"{
            "type": "FeatureCollection",
            "features": [{
                "type": "Feature",
                "geometry": {"type": "LineString", "coordinates": [[116.0,39.0],[116.5,39.5],[117.0,40.0]]},
                "properties": {"summary": {"distance": 8000.0, "duration": 600.0}}
            }]
        }"#;
        let r = parse_geojson(body, OnlineEngine::Ors).unwrap();
        assert_eq!(r.points.len(), 3);
        assert!((r.total_distance - 8000.0).abs() < 1.0);
        assert!((r.total_time - 600.0).abs() < 1.0);
        assert_eq!(r.source, "OpenRouteService 在线路由");
    }

    #[test]
    fn parse_empty_routes_errors() {
        assert!(parse_geojson(r#"{"routes":[]}"#, OnlineEngine::Osrm).is_err());
        assert!(parse_geojson(r#"{"features":[]}"#, OnlineEngine::GraphHopper).is_err());
    }
}
