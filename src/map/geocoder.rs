// 在线地理编码：Photon（komoot）正向/反向，对齐 nav-desktop data/Geocoder.java。
// 本地搜索不足 8 条时补齐；无图区域右键/卡片可反查省市区街道。
// 网络请求放后台线程，UI 侧 poll() 非阻塞取结果。

use serde_json::Value;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

#[derive(Clone, Debug)]
pub struct GeoPlace {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub description: String,
}

#[derive(Clone, Debug)]
pub struct GeocodeResult {
    pub query: String,
    pub reverse: bool,
    pub places: Vec<GeoPlace>,
    pub error: Option<String>,
}

pub struct Geocoder {
    tx: Sender<(String, bool, f64, f64)>,
    rx: Receiver<GeocodeResult>,
}

impl Geocoder {
    pub fn new() -> Self {
        let (tx_req, rx_req) = mpsc::channel::<(String, bool, f64, f64)>();
        let (tx_res, rx_res) = mpsc::channel::<GeocodeResult>();
        thread::spawn(move || {
            for (query, reverse, lat, lon) in rx_req {
                let url = if reverse {
                    format!("https://photon.komoot.io/reverse?lat={}&lon={}", lat, lon)
                } else {
                    format!("https://photon.komoot.io/api/?q={}&limit=8&lat={}&lon={}",
                        urlencode(&query), lat, lon)
                };
                let result = match ureq::get(&url).call() {
                    Ok(resp) => match resp.into_string() {
                        Ok(body) => parse_photon(&body).map(|places| GeocodeResult {
                            query: query.clone(), reverse, places, error: None,
                        }).unwrap_or_else(|e| GeocodeResult {
                            query: query.clone(), reverse, places: Vec::new(), error: Some(e),
                        }),
                        Err(e) => GeocodeResult {
                            query: query.clone(), reverse, places: Vec::new(),
                            error: Some(format!("读取响应失败: {}", e)),
                        },
                    },
                    Err(e) => GeocodeResult {
                        query: query.clone(), reverse, places: Vec::new(),
                        error: Some(format!("请求失败: {}", e)),
                    },
                };
                if tx_res.send(result).is_err() { return; }
            }
        });
        Self { tx: tx_req, rx: rx_res }
    }

    /// 正向搜索：query 为关键词，lat/lon 为附近中心（用于排序）
    pub fn search(&self, query: &str, lat: f64, lon: f64) {
        let _ = self.tx.send((query.to_string(), false, lat, lon));
    }

    /// 反向编码：坐标 → 地址描述
    pub fn reverse(&self, lat: f64, lon: f64) {
        let _ = self.tx.send((String::new(), true, lat, lon));
    }

    /// 非阻塞取结果
    pub fn poll(&self) -> Option<GeocodeResult> { self.rx.try_recv().ok() }
}

impl Default for Geocoder { fn default() -> Self { Self::new() } }

/// 解析 Photon GeoJSON FeatureCollection（纯函数，便于测试）
pub fn parse_photon(body: &str) -> Result<Vec<GeoPlace>, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| format!("JSON 解析失败: {}", e))?;
    let features = v.get("features").and_then(Value::as_array)
        .ok_or_else(|| "缺少 features".to_string())?;
    let mut out = Vec::new();
    for f in features {
        let props = f.get("properties").unwrap_or(&Value::Null);
        let geom = f.get("geometry").unwrap_or(&Value::Null);
        let coords = geom.get("coordinates").and_then(Value::as_array);
        let (lon, lat) = match coords {
            Some(c) if c.len() >= 2 => (
                c[0].as_f64().unwrap_or(0.0), c[1].as_f64().unwrap_or(0.0),
            ),
            _ => continue,
        };
        let get = |k: &str| props.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let name = ["name", "street", "city", "town", "village", "state", "country"]
            .iter().map(|k| get(k)).find(|s| !s.is_empty()).unwrap_or_default();
        if name.is_empty() { continue; }
        let mut parts = Vec::new();
        for k in ["housenumber", "street", "postcode", "city", "town", "village", "state", "country"] {
            let s = get(k);
            if !s.is_empty() && s != name && !parts.contains(&s) { parts.push(s); }
        }
        out.push(GeoPlace { name, lat, lon, description: parts.join(" · ") });
    }
    Ok(out)
}

fn urlencode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_photon_features() {
        let body = r#"{"features":[
          {"geometry":{"coordinates":[121.47,31.23]},"properties":{"name":"外滩","city":"上海市","state":"上海","country":"中国"}},
          {"geometry":{"coordinates":[116.4,39.9]},"properties":{"street":"长安街","city":"北京市","country":"中国"}}
        ]}"#;
        let places = parse_photon(body).unwrap();
        assert_eq!(places.len(), 2);
        assert_eq!(places[0].name, "外滩");
        assert_eq!(places[0].lat, 31.23);
        assert!(places[0].description.contains("上海市"));
        assert!(places[1].description.contains("北京市"));
    }

    #[test]
    fn urlencode_handles_chinese_and_space() {
        assert_eq!(urlencode("外 滩"), "%E5%A4%96%20%E6%BB%A9");
    }
}
