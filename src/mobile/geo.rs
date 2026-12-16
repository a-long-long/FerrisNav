// geo: URI 解析模块。
// 支持的格式：
//   geo:39.9087,116.3975          — 纯坐标
//   geo:39.9087,116.3975?q=北京天安门 — 坐标 + 查询文本
//   geo:0,0?q=北京天安门             — 纯查询文本（坐标忽略）
//
// 对应 Android Intent.ACTION_VIEW + geo: scheme，外部应用（浏览器、其他 App）
// 通过 `geo:` URI 唤起 FerrisNav 时，由 MainActivity 解析 Intent.getData()
// 并传入此模块。

/// geo: URI 解析结果
#[derive(Debug, Clone, PartialEq)]
pub struct GeoUri {
    /// 纬度（None 表示纯查询模式）
    pub lat: Option<f64>,
    /// 经度
    pub lon: Option<f64>,
    /// 查询文本（q= 参数值）
    pub query: Option<String>,
    /// 距离（z= zoom，暂不使用）
    pub zoom: Option<f64>,
}

impl GeoUri {
    /// 是否为纯坐标模式（无查询文本）
    pub fn is_coords_only(&self) -> bool {
        self.lat.is_some() && self.query.is_none()
    }

    /// 是否为纯查询模式（无坐标）
    pub fn is_query_only(&self) -> bool {
        self.query.is_some() && self.lat.is_none()
    }
}

/// 解析 geo: URI 字符串
///
/// # Examples
/// ```ignore
/// let g = parse("geo:39.9087,116.3975").unwrap();
/// assert_eq!(g.lat, Some(39.9087));
/// assert_eq!(g.lon, Some(116.3975));
///
/// let g = parse("geo:0,0?q=北京天安门").unwrap();
/// assert!(g.is_query_only());
/// assert_eq!(g.query.as_deref(), Some("北京天安门"));
/// ```
pub fn parse(uri: &str) -> Option<GeoUri> {
    // 必须以 geo: 开头
    let rest = uri.strip_prefix("geo:")?;

    // 分离坐标部分和查询字符串部分
    // 格式: geo:<lat>,<lon>?q=<query>&z=<zoom>
    let (coords_part, query_part) = match rest.find('?') {
        Some(qpos) => (&rest[..qpos], Some(&rest[qpos + 1..])),
        None => (rest, None),
    };

    // 解析坐标 "lat,lon"
    let (lat, lon) = if coords_part.is_empty() || coords_part == "0,0" {
        // 纯查询模式：geo:0,0?q=...
        (None, None)
    } else {
        let mut parts = coords_part.split(',');
        let lat: f64 = parts.next()?.trim().parse().ok()?;
        let lon: f64 = parts.next()?.trim().parse().ok()?;
        // 校验范围
        if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
            return None;
        }
        (Some(lat), Some(lon))
    };

    // 解析查询参数
    let mut query = None;
    let mut zoom = None;

    if let Some(q) = query_part {
        for param in q.split('&') {
            let (key, value) = match param.find('=') {
                Some(eq) => (&param[..eq], &param[eq + 1..]),
                None => continue,
            };
            match key {
                "q" => {
                    // URL 解码（简易处理：+ → 空格，%XX → 字符）
                    query = Some(url_decode(value));
                }
                "z" => {
                    zoom = value.parse().ok();
                }
                _ => {}
            }
        }
    }

    // 至少要有坐标或查询文本
    if lat.is_none() && query.is_none() {
        return None;
    }

    Some(GeoUri { lat, lon, query, zoom })
}

/// 简易 URL 解码（处理 + 和 %XX → UTF-8 字节流）
fn url_decode(s: &str) -> String {
    let mut bytes: Vec<u8> = Vec::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match c {
            '+' => bytes.push(b' '),
            '%' => {
                let hex: String = chars.by_ref().take(2).collect();
                if hex.len() == 2 {
                    if let Ok(byte) = u8::from_str_radix(&hex, 16) {
                        bytes.push(byte);
                    } else {
                        bytes.push(b'%');
                        bytes.extend(hex.as_bytes());
                    }
                } else {
                    bytes.push(b'%');
                    bytes.extend(hex.as_bytes());
                }
            }
            c => bytes.extend(c.to_string().as_bytes()),
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_coords_only() {
        let g = parse("geo:39.9087,116.3975").unwrap();
        assert_eq!(g.lat, Some(39.9087));
        assert_eq!(g.lon, Some(116.3975));
        assert!(g.query.is_none());
        assert!(g.is_coords_only());
    }

    #[test]
    fn parse_coords_with_query() {
        let g = parse("geo:39.9087,116.3975?q=北京天安门").unwrap();
        assert_eq!(g.lat, Some(39.9087));
        assert_eq!(g.lon, Some(116.3975));
        assert_eq!(g.query.as_deref(), Some("北京天安门"));
    }

    #[test]
    fn parse_query_only() {
        let g = parse("geo:0,0?q=上海外滩").unwrap();
        assert!(g.lat.is_none());
        assert!(g.lon.is_none());
        assert_eq!(g.query.as_deref(), Some("上海外滩"));
        assert!(g.is_query_only());
    }

    #[test]
    fn parse_with_zoom() {
        let g = parse("geo:39.9,116.4?q=故宫&z=15").unwrap();
        assert_eq!(g.lat, Some(39.9));
        assert_eq!(g.query.as_deref(), Some("故宫"));
        assert_eq!(g.zoom, Some(15.0));
    }

    #[test]
    fn parse_invalid_scheme() {
        assert!(parse("http://example.com").is_none());
        assert!(parse("maps:39.9,116.4").is_none());
    }

    #[test]
    fn parse_invalid_coords() {
        assert!(parse("geo:abc,def").is_none());
        assert!(parse("geo:999,116.4").is_none()); // 纬度越界
        assert!(parse("geo:39.9,999").is_none()); // 经度越界
    }

    #[test]
    fn parse_empty() {
        assert!(parse("geo:").is_none());
        assert!(parse("geo:?").is_none());
    }

    #[test]
    fn url_decode_plus() {
        assert_eq!(url_decode("hello+world"), "hello world");
    }

    #[test]
    fn url_decode_percent() {
        assert_eq!(url_decode("%E5%8C%97%E4%BA%AC"), "北京");
    }

    #[test]
    fn url_decode_mixed() {
        // "shanghai+%E5%A4%96%E6%BB%A9" = "shanghai 外滩"
        assert_eq!(url_decode("shanghai+%E5%A4%96%E6%BB%A9"), "shanghai 外滩");
    }
}