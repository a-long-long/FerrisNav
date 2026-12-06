// 地图 fit-bounds：用中位数 + MAD（中位绝对偏差）剔除异常点，
// 避免个别 (0,0)/极性坐标把整幅地图缩到很低 zoom（对齐 nav-desktop fitMapToData 的意图）。

/// 有序切片的中位数
fn median(sorted: &[f64]) -> f64 {
    if sorted.is_empty() { return 0.0; }
    let n = sorted.len();
    if n % 2 == 1 { sorted[n / 2] }
    else { (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0 }
}

/// 稳健可视范围：(min_lat, max_lat, min_lon, max_lon)
/// 过滤非法坐标，再按 5×MAD 剔除远离主体的异常点。
pub fn robust_bounds(points: &[(f64, f64)]) -> Option<(f64, f64, f64, f64)> {
    let mut lats: Vec<f64> = points.iter().map(|&(lat, _)| lat)
        .filter(|&v| v.is_finite() && (-90.0..=90.0).contains(&v)).collect();
    let mut lons: Vec<f64> = points.iter().map(|&(_, lon)| lon)
        .filter(|&v| v.is_finite() && (-180.0..=180.0).contains(&v)).collect();
    if lats.len() < 4 || lons.len() < 4 { return None; }
    lats.sort_by(|a, b| a.partial_cmp(b).unwrap());
    lons.sort_by(|a, b| a.partial_cmp(b).unwrap());

    let med_lat = median(&lats);
    let med_lon = median(&lons);
    let mut dev_lat: Vec<f64> = lats.iter().map(|v| (v - med_lat).abs()).collect();
    let mut dev_lon: Vec<f64> = lons.iter().map(|v| (v - med_lon).abs()).collect();
    dev_lat.sort_by(|a, b| a.partial_cmp(b).unwrap());
    dev_lon.sort_by(|a, b| a.partial_cmp(b).unwrap());
    // MAD 下限 0.01°（约 1km），避免密集点集把容差压成 0
    let lim_lat = median(&dev_lat).max(0.01) * 5.0;
    let lim_lon = median(&dev_lon).max(0.01) * 5.0;

    let keep_lat: Vec<f64> = lats.iter().copied()
        .filter(|v| (v - med_lat).abs() <= lim_lat).collect();
    let keep_lon: Vec<f64> = lons.iter().copied()
        .filter(|v| (v - med_lon).abs() <= lim_lon).collect();
    if keep_lat.len() < 3 || keep_lon.len() < 3 { return None; }

    Some((keep_lat[0], keep_lat[keep_lat.len() - 1],
          keep_lon[0], keep_lon[keep_lon.len() - 1]))
}

/// 按跨度计算 zoom（使 span 填满 viewport_px 像素）
pub fn zoom_for_span(span_deg: f64, viewport_px: f64) -> f64 {
    if !span_deg.is_finite() || span_deg <= 0.0 { return 14.0; }
    (360.0 * viewport_px.max(1.0) / (256.0 * span_deg)).log2().clamp(2.0, 18.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn median_values() {
        assert_eq!(median(&[]), 0.0);
        assert_eq!(median(&[1.0]), 1.0);
        assert_eq!(median(&[1.0, 3.0]), 2.0);
        assert_eq!(median(&[1.0, 2.0, 9.0]), 2.0);
    }

    #[test]
    fn filters_far_outliers() {
        let pts = vec![
            (39.00, 117.00), (39.05, 117.05), (39.10, 117.10), (39.15, 117.15),
            (39.20, 117.20), (0.0, 0.0), (89.0, -179.0), (12.0, 55.0),
        ];
        let (la, lb, lo, lb2) = robust_bounds(&pts).unwrap();
        assert!((la - 39.0).abs() < 1e-6, "min_lat={}", la);
        assert!((lb - 39.2).abs() < 1e-6, "max_lat={}", lb);
        assert!((lo - 117.0).abs() < 1e-6, "min_lon={}", lo);
        assert!((lb2 - 117.2).abs() < 1e-6, "max_lon={}", lb2);
    }

    #[test]
    fn keeps_wide_but_legitimate_map() {
        // 全国范围（跨度 50°）不应被误裁
        let pts: Vec<(f64, f64)> = (0..40).map(|i| {
            (20.0 + i as f64 * 1.2, 75.0 + i as f64 * 1.3)
        }).collect();
        let (la, lb, _, _) = robust_bounds(&pts).unwrap();
        assert!(la < 21.0 && lb > 64.0, "lat {}..{}", la, lb);
    }

    #[test]
    fn too_few_points() {
        assert!(robust_bounds(&[(1.0, 2.0), (3.0, 4.0)]).is_none());
        assert!(robust_bounds(&[]).is_none());
    }

    #[test]
    fn zoom_monotonic() {
        assert!(zoom_for_span(0.1, 600.0) > zoom_for_span(10.0, 600.0));
        assert_eq!(zoom_for_span(0.0, 600.0), 14.0);
    }
}
