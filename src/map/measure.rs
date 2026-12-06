// 地图测量工具：折线距离（Haversine）与球面多边形面积
// 对齐 nav-desktop 的 MeasureDistance / MeasureArea 交互结果。

const EARTH_R: f64 = 6371008.8; // IUGG 平均半径（米）

/// 路径累计距离（米）
pub fn path_distance(pts: &[(f64, f64)]) -> f64 {
    if pts.len() < 2 { return 0.0; }
    let mut total = 0.0;
    for w in pts.windows(2) {
        total += haversine(w[0], w[1]);
    }
    total
}

/// 球面多边形面积（平方米），闭合多边形自动连接首尾
pub fn polygon_area(pts: &[(f64, f64)]) -> f64 {
    if pts.len() < 3 { return 0.0; }
    let mut sum = 0.0;
    for i in 0..pts.len() {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        let (la1, lo1) = (a.0.to_radians(), a.1.to_radians());
        let (la2, lo2) = (b.0.to_radians(), b.1.to_radians());
        sum += (lo2 - lo1) * (2.0 + la1.sin() + la2.sin());
    }
    (sum * EARTH_R * EARTH_R / 2.0).abs()
}

pub fn haversine(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (la1, lo1) = (a.0.to_radians(), a.1.to_radians());
    let (la2, lo2) = (b.0.to_radians(), b.1.to_radians());
    let dla = la2 - la1;
    let dlo = lo2 - lo1;
    let h = (dla / 2.0).sin().powi(2) + la1.cos() * la2.cos() * (dlo / 2.0).sin().powi(2);
    2.0 * EARTH_R * h.sqrt().asin()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_one_degree_latitude() {
        let pts = [(0.0, 0.0), (1.0, 0.0)];
        let d = path_distance(&pts);
        assert!((d - 111195.0).abs() < 100.0, "距离={}m", d);
    }

    #[test]
    fn distance_accumulates() {
        let pts = [(0.0, 0.0), (0.0, 1.0), (0.0, 2.0)];
        assert!((path_distance(&pts) - 222390.0).abs() < 200.0);
        assert_eq!(path_distance(&[]), 0.0);
        assert_eq!(path_distance(&[(0.0, 0.0)]), 0.0);
    }

    #[test]
    fn area_one_degree_square() {
        // 赤道附近 1°×1° 约 12364 km²
        let pts = [(0.0, 0.0), (0.0, 1.0), (1.0, 1.0), (1.0, 0.0)];
        let a = polygon_area(&pts);
        assert!((a / 1e6 - 12364.0).abs() < 30.0, "面积={}km²", a / 1e6);
        assert_eq!(polygon_area(&[(0.0, 0.0), (1.0, 1.0)]), 0.0);
    }

    #[test]
    fn area_independent_of_starting_vertex() {
        let pts = [(0.0, 0.0), (0.0, 1.0), (1.0, 1.0), (1.0, 0.0)];
        let rotated = [pts[2], pts[3], pts[0], pts[1]];
        assert!((polygon_area(&pts) - polygon_area(&rotated)).abs() < 1.0);
    }
}
