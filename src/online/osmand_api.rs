// OsmAnd 官方在线服务端点（对齐 https://osmand.net/docs/technical/osmand-api）
// 与第三方路由引擎（OSRM/GraphHopper）区分：这里实现 OsmAnd 自家 API 协议
// 仅构造 URL + 解析响应，不实际发起网络请求（测试用 fixture）

/// OsmAnd 官方 API 端点
pub mod endpoints {
    /// OsmAnd 路线规划（自家路由服务器）
    pub const ROUTE: &str = "https://osmand.net/api/route";
    /// OsmAnd 搜索（自家 POI 搜索）
    pub const SEARCH: &str = "https://osmand.net/api/search";
    /// OsmAnd 逆地理编码（坐标 → 地址）
    pub const REVERSE_GEOCODE: &str = "https://osmand.net/api/reverse_geocoding";
    /// OsmAnd 天气（插件数据）
    pub const WEATHER: &str = "https://osmand.net/api/weather";
    /// OsmAnd 区域边界（下载器用）
    pub const REGION_BOUNDARY: &str = "https://osmand.net/api/region_boundary";
    /// OsmAnd 版本检查（更新提示）
    pub const VERSION_CHECK: &str = "https://osmand.net/api/version_check";
}

/// 路线请求参数（对齐 OsmAndRouteActivity 官方协议）
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RouteRequest {
    pub start_lat: f64,
    pub start_lon: f64,
    pub end_lat: f64,
    pub end_lon: f64,
    pub vehicle: String,        // car/bicycle/pedestrian
    pub avoid_highways: bool,
    pub avoid_tolls: bool,
    pub avoid_ferries: bool,
    pub alternative: bool,
}

impl RouteRequest {
    /// 构造 OsmAnd 官方 API URL（与官方客户端一致）
    pub fn build_url(&self) -> String {
        let avoid = format!(
            "{}|{}|{}",
            if self.avoid_highways { "highway" } else { "" },
            if self.avoid_tolls { "toll" } else { "" },
            if self.avoid_ferries { "ferry" } else { "" },
        );
        format!(
            "{}?start_lat={}&start_lon={}&end_lat={}&end_lon={}&vehicle={}&avoidEstimationType={}&alternative={}",
            endpoints::ROUTE,
            self.start_lat, self.start_lon,
            self.end_lat, self.end_lon,
            self.vehicle,
            avoid,
            self.alternative,
        )
    }
}

/// 搜索请求参数
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SearchRequest {
    pub query: String,
    pub lat: f64,
    pub lon: f64,
    pub limit: u32,
    pub search_lat: Option<f64>,  // 可选中心纬度
    pub search_lon: Option<f64>,
}

impl SearchRequest {
    pub fn build_url(&self) -> String {
        let q = url_encode(&self.query);
        let mut url = format!(
            "{}?q={}&lat={}&lon={}&limit={}",
            endpoints::SEARCH, q, self.lat, self.lon, self.limit
        );
        if let (Some(la), Some(lo)) = (self.search_lat, self.search_lon) {
            url.push_str(&format!("&search_lat={}&search_lon={}", la, lo));
        }
        url
    }
}

/// 逆地理编码请求
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReverseGeocodeRequest {
    pub lat: f64,
    pub lon: f64,
    pub locale: String,  // zh_CN / en
}

impl ReverseGeocodeRequest {
    pub fn build_url(&self) -> String {
        format!(
            "{}?lat={}&lon={}&locale={}",
            endpoints::REVERSE_GEOCODE, self.lat, self.lon, self.locale
        )
    }
}

/// OsmAnd API 响应解析（JSON 响应最小字段）
/// 官方格式：{"routes": [{"distance":..,"time":..,"path":[[lat,lon],...]}], "status": "OK"}
pub struct OsmandApiResponse;

impl OsmandApiResponse {
    /// 解析路线响应，返回 (distance_m, time_sec, path) 列表
    pub fn parse_routes(body: &str) -> Result<Vec<RouteSummary>, String> {
        let v: serde_json::Value = serde_json::from_str(body).map_err(|e| format!("JSON: {}", e))?;
        let arr = v.get("routes").and_then(|r| r.as_array()).ok_or("缺少 routes")?;
        let mut out = Vec::new();
        for r in arr {
            let distance = r.get("distance").and_then(|d| d.as_f64()).unwrap_or(0.0);
            let time = r.get("time").and_then(|t| t.as_f64()).unwrap_or(0.0);
            let path: Vec<(f64, f64)> = r.get("path")
                .and_then(|p| p.as_array())
                .map(|arr| arr.iter()
                    .filter_map(|pt| {
                        let lat = pt.get(0)?.as_f64()?;
                        let lon = pt.get(1)?.as_f64()?;
                        Some((lat, lon))
                    })
                    .collect())
                .unwrap_or_default();
            out.push(RouteSummary { distance, time, path });
        }
        Ok(out)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RouteSummary {
    pub distance: f64,   // 米
    pub time: f64,       // 秒
    pub path: Vec<(f64, f64)>,
}

/// 极简 URL 编码（避免引入 percent-encoding crate）
pub fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '-' | '_' | '.' | '~' => out.push(c),
            ' ' => out.push_str("%20"),
            _ => {
                let mut buf = [0u8; 4];
                for b in c.encode_utf8(&mut buf).as_bytes() {
                    out.push_str(&format!("%{:02X}", b));
                }
            }
        }
    }
    out
}

// ---------- 测试 ----------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_url_contains_all_params() {
        let req = RouteRequest {
            start_lat: 39.9, start_lon: 116.4,
            end_lat: 40.0, end_lon: 116.5,
            vehicle: "car".into(),
            avoid_highways: true, avoid_tolls: false, avoid_ferries: false,
            alternative: true,
        };
        let url = req.build_url();
        assert!(url.starts_with("https://osmand.net/api/route?"));
        assert!(url.contains("start_lat=39.9"));
        assert!(url.contains("end_lon=116.5"));
        assert!(url.contains("vehicle=car"));
        assert!(url.contains("alternative=true"));
    }

    #[test]
    fn search_url_encodes_chinese() {
        let req = SearchRequest {
            query: "外滩".into(), lat: 31.2, lon: 121.4, limit: 5,
            ..Default::default()
        };
        let url = req.build_url();
        assert!(url.contains("q="));
        // 中文被编码为 %XX
        assert!(url.contains("%E5%A4%96"));
    }

    #[test]
    fn reverse_geocode_url_has_locale() {
        let req = ReverseGeocodeRequest { lat: 39.9, lon: 116.4, locale: "zh_CN".into() };
        let url = req.build_url();
        assert!(url.contains("locale=zh_CN"));
    }

    #[test]
    fn parse_official_route_response() {
        let body = r#"{
            "status": "OK",
            "routes": [
                {"distance": 1500.5, "time": 300.0, "path": [[39.9,116.4],[39.95,116.45],[40.0,116.5]]},
                {"distance": 2000.0, "time": 400.0, "path": [[39.9,116.4],[40.0,116.5]]}
            ]
        }"#;
        let routes = OsmandApiResponse::parse_routes(body).unwrap();
        assert_eq!(routes.len(), 2);
        assert_eq!(routes[0].distance, 1500.5);
        assert_eq!(routes[0].time, 300.0);
        assert_eq!(routes[0].path.len(), 3);
        assert_eq!(routes[0].path[0], (39.9, 116.4));
    }

    #[test]
    fn parse_rejects_invalid_json() {
        assert!(OsmandApiResponse::parse_routes("not json").is_err());
        assert!(OsmandApiResponse::parse_routes(r#"{"status":"ERR"}"#).is_err());
    }

    #[test]
    fn url_encode_matches_expected() {
        assert_eq!(url_encode("hello world"), "hello%20world");
        assert_eq!(url_encode("a-b_c.d~e"), "a-b_c.d~e");
    }
}
