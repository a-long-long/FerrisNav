// 坐标网格模式：WGS84 经纬网 / UTM / CGCS2000 高斯 3° / 高斯 6°。
// 对齐 nav-desktop 的 GridSettings：按中央经线分带，横轴墨卡托（TM）正算，
// 输出带号+公里网读数（东距 false easting=500km，北距赤道为 0）。

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridMode { Wgs84, Utm, Gk3, Gk6 }

impl GridMode {
    pub fn from_str(s: &str) -> Self {
        match s {
            "utm" => GridMode::Utm,
            "gk3" => GridMode::Gk3,
            "gk6" => GridMode::Gk6,
            _ => GridMode::Wgs84,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct GridLabel {
    pub easting: f64,  // 米
    pub northing: f64, // 米
    pub zone: u32,
}

/// UTM 带号（1..60），宽 6°
pub fn utm_zone(lon: f64) -> u32 {
    (((lon + 180.0) / 6.0).floor() as i32 + 1).clamp(1, 60) as u32
}

/// 高斯 3° / 6° 带号（从 0 起算，中国范围 3°带 24..45，6°带 13..23）
pub fn gk_zone(lon: f64, width: f64) -> u32 {
    ((lon / width).floor() + 1.0).round() as u32
}

pub fn central_meridian(zone: u32, mode: GridMode) -> f64 {
    match mode {
        GridMode::Utm => -183.0 + 6.0 * zone as f64,
        GridMode::Gk3 => 3.0 * zone as f64,
        GridMode::Gk6 => 6.0 * zone as f64 - 3.0,
        GridMode::Wgs84 => 0.0,
    }
}

/// 横轴墨卡托正算（Krüger 级数，WGS84椭球，精度约 1m）
pub fn tm_forward(lat: f64, lon: f64, lon0: f64, scale: f64) -> (f64, f64) {
    let a = 6378137.0f64;      // WGS84 长半轴
    let f = 1.0 / 298.257223563;
    let e2 = f * (2.0 - f);
    let ep2 = e2 / (1.0 - e2);
    let phi = lat.to_radians();
    let dl = (lon - lon0).to_radians();
    let n = phi.tan();
    let n2 = n * n;
    let n4 = n2 * n2;
    let n6 = n4 * n2;
    let t = phi.cos();
    let l = dl.cos();
    let l2 = l * l;
    let l3 = l2 * l;
    let l4 = l3 * l;
    let l5 = l4 * l;
    let l6 = l5 * l;
    let nu = a / (1.0 - e2 * phi.sin() * phi.sin()).sqrt();
    let m = a * ((1.0 - e2 / 4.0 - 3.0 * e2 * e2 / 64.0 - 5.0 * e2 * e2 * e2 / 256.0) * phi
        - (3.0 * e2 / 8.0 + 3.0 * e2 * e2 / 32.0 + 45.0 * e2 * e2 * e2 / 1024.0) * (2.0 * phi).sin()
        + (15.0 * e2 * e2 / 256.0 + 45.0 * e2 * e2 * e2 / 1024.0) * (4.0 * phi).sin()
        - (35.0 * e2 * e2 * e2 / 3072.0) * (6.0 * phi).sin());
    let e = scale * (nu * l * dl + nu / 6.0 * l3 * dl * (1.0 - n2 + ep2 * t * t - 5.0 * e2 * t * t)
        + nu / 120.0 * l5 * dl * (5.0 - 18.0 * n2 + n4 + 72.0 * ep2 * t * t - 58.0 * e2 * t * t))
        + 500000.0;
    let nn = scale * (m + nu * n * dl * dl / 2.0 * l2
        + nu * n / 24.0 * dl.powi(4) * l4 * (5.0 - n2 + 9.0 * ep2 * t * t + 4.0 * ep2 * ep2 * t * t * t * t)
        + nu * n / 720.0 * dl.powi(6) * l6 * (61.0 - 58.0 * n2 + n4));
    (e, nn)
}

/// 按模式取当前点的网格读数
pub fn grid_label(lat: f64, lon: f64, mode: GridMode) -> GridLabel {
    match mode {
        GridMode::Wgs84 => GridLabel { easting: lon, northing: lat, zone: 0 },
        GridMode::Utm => {
            let z = utm_zone(lon);
            let (e, n) = tm_forward(lat, lon, central_meridian(z, mode), 0.9996);
            GridLabel { easting: e, northing: n, zone: z }
        }
        GridMode::Gk3 | GridMode::Gk6 => {
            let w = if mode == GridMode::Gk3 { 3.0 } else { 6.0 };
            let z = gk_zone(lon, w);
            let (e, n) = tm_forward(lat, lon, central_meridian(z, mode), 1.0);
            GridLabel { easting: e, northing: n, zone: z }
        }
    }
}

/// 底栏网格读数格式
pub fn format_label(lat: f64, lon: f64, mode: GridMode) -> String {
    match mode {
        GridMode::Wgs84 => format!("{:.5}°N {:.5}°E", lat, lon),
        m => {
            let g = grid_label(lat, lon, m);
            let prefix = match m { GridMode::Utm => "UTM", GridMode::Gk3 => "GK3", GridMode::Gk6 => "GK6", _ => "" };
            format!("{} {}/{} E{:.0} N{:.0}", prefix, g.zone, if m == GridMode::Utm { "UTM" } else { "GK" }, g.easting, g.northing)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utm_zones() {
        assert_eq!(utm_zone(0.0), 31);
        assert_eq!(utm_zone(116.4), 50);
        assert_eq!(utm_zone(121.5), 51);
        assert_eq!(utm_zone(-180.0), 1);
    }

    #[test]
    fn gk_zones_china() {
        assert_eq!(gk_zone(116.4, 3.0), 39);  // 中央经线 117°
        assert_eq!(gk_zone(121.5, 3.0), 41);  // 中央经线 123°
        assert_eq!(gk_zone(116.4, 6.0), 20);  // 中央经线 117°
    }

    #[test]
    fn tm_forward_known_values() {
        // 中央经线上东距 = 500km
        let (e0, _) = tm_forward(31.0, 123.0, 123.0, 1.0);
        assert!((e0 - 500000.0).abs() < 0.1, "e0={}", e0);
        // 关于中央经线对称的两点：东距和 = 1000km，北距相等
        let (e1, n1) = tm_forward(31.0, 122.0, 123.0, 1.0);
        let (e2, n2) = tm_forward(31.0, 124.0, 123.0, 1.0);
        assert!((e1 + e2 - 1000000.0).abs() < 1.0, "e1={} e2={}", e1, e2);
        assert!((n1 - n2).abs() < 1.0, "n1={} n2={}", n1, n2);
        assert!(e1 < 500000.0 && e2 > 500000.0);
    }

    #[test]
    fn formats_readable_label() {
        let s = format_label(31.2304, 121.4737, GridMode::Wgs84);
        assert!(s.contains("31.23040°N"));
        let u = format_label(31.2304, 121.4737, GridMode::Utm);
        assert!(u.contains("UTM 51"));
        let g = format_label(31.2304, 121.4737, GridMode::Gk3);
        assert!(g.contains("GK3 41"));
    }
}
