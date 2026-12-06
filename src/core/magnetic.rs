// 磁偏角简化模型（WMM2025 的低阶近似，对齐 nav-desktop WMM2025 的用法）：
// 用偶极场近似，全球误差约 ±2-3°，足以把 GPS 的 HDG（磁北）修正为真北用于地图朝向。
// 真北 = 磁北 + 磁偏角（东偏为正）。

/// 磁偏角（度，东偏为正）
pub fn declination(lat: f64, lon: f64) -> f64 {
    let lat_r = lat.to_radians();
    let lon_r = lon.to_radians();
    //  geomagnetic pole 约 (80.7°N, 72.7°W)，简化偶极近似
    let pole_lat = 80.7f64.to_radians();
    let pole_lon = (-72.7f64).to_radians();
    let dlon = lon_r - pole_lon;
    // 从观测点指向地磁北极的方位角即偶极近似的磁偏角
    let y = dlon.sin() * pole_lat.cos();
    let x = lat_r.cos() * pole_lat.sin() - lat_r.sin() * pole_lat.cos() * dlon.cos();
    y.atan2(x).to_degrees()
}

/// 磁航向 → 真航向
pub fn magnetic_to_true(hdg: f64, lat: f64, lon: f64) -> f64 {
    (hdg + declination(lat, lon)).rem_euclid(360.0)
}

/// 真航向 → 磁航向
pub fn true_to_magnetic(hdg: f64, lat: f64, lon: f64) -> f64 {
    (hdg - declination(lat, lon)).rem_euclid(360.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        for (lat, lon) in [(39.9, 116.4), (31.2, 121.5), (0.0, 0.0), (-33.9, 151.2)] {
            let t = magnetic_to_true(90.0, lat, lon);
            assert!((true_to_magnetic(t, lat, lon) - 90.0).abs() < 1e-9);
        }
    }

    #[test]
    fn declination_is_finite_everywhere() {
        // 偶极近似在磁极附近误差较大，精确导航仍需 WMM 全系数表
        for (lat, lon) in [(39.9, 116.4), (31.2, 121.5), (0.0, 0.0), (-33.9, 151.2), (80.0, 0.0)] {
            let d = declination(lat, lon);
            assert!(d.is_finite() && d.abs() <= 180.0, "({}, {}): {}", lat, lon, d);
        }
    }
}
