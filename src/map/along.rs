// 沿路线搜索 POI（对齐 nav-desktop data/RouteAlong + MapData.searchPoiAlong）
// 把 POI 投影到路线各段，返回距路线 N 米内且按沿路里程排序的地点。

use crate::map::obf_poi::Poi;
use crate::model::route::Route;

pub struct AlongHit {
    pub poi: Poi,
    pub dist_m: f64,      // 距路线的垂距
    pub along_m: f64,     // 沿路里程位置
}

/// 沿路线搜索：返回 (POI, 垂距, 沿路里程)，按沿路里程排序
pub fn search_along(pois: &[Poi], route: &Route, max_dist_m: f64, limit: usize) -> Vec<AlongHit> {
    if route.points.len() < 2 { return Vec::new(); }
    let mut hits = Vec::new();
    for poi in pois {
        let mut best = (f64::MAX, 0.0);
        for i in 0..route.points.len() - 1 {
            let a = route.points[i];
            let b = route.points[i + 1];
            let (d, t) = project_segment((poi.lat, poi.lon), a, b);
            if d < best.0 {
                let seg = route.cum.get(i + 1).copied().unwrap_or(0.0)
                        - route.cum.get(i).copied().unwrap_or(0.0);
                best = (d, route.cum.get(i).copied().unwrap_or(0.0) + seg * t);
            }
        }
        if best.0 <= max_dist_m {
            hits.push(AlongHit { poi: poi.clone(), dist_m: best.0, along_m: best.1 });
        }
    }
    hits.sort_by(|a, b| a.along_m.partial_cmp(&b.along_m).unwrap_or(std::cmp::Ordering::Equal));
    hits.truncate(limit);
    hits
}

/// 点 (lat,lon) 到线段 a-b 的近似距离(米)与段内比例 t
fn project_segment(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    // 局部等距投影：经度按 cos(lat) 缩放
    let k = (((a.0 + b.0) * 0.5).to_radians()).cos().max(0.01);
    let ax = a.1 * k; let ay = a.0;
    let bx = b.1 * k; let by = b.0;
    let px = p.1 * k; let py = p.0;
    let dx = bx - ax; let dy = by - ay;
    let len2 = dx * dx + dy * dy;
    let t = if len2 < 1e-12 { 0.0 } else { ((px - ax) * dx + (py - ay) * dy) / len2 };
    let t = t.clamp(0.0, 1.0);
    let qx = ax + t * dx; let qy = ay + t * dy;
    // 度 → 米（1° 纬度 ≈ 111320 m）
    let d = (((px - qx) * (px - qx) + (py - qy) * (py - qy))).sqrt() * 111320.0;
    (d, t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn poi(id: u64, lat: f64, lon: f64, cat: &str) -> Poi {
        Poi { id, lat, lon, name: format!("P{}", id), name_en: String::new(),
              category: "amenity".into(), subcategory: cat.into(), tags: Vec::new() }
    }

    #[test]
    fn finds_pois_near_route() {
        let mut route = Route::new(3, 2000.0, 200.0);
        route.points = vec![(31.0, 121.0), (31.0, 121.02), (31.0, 121.04)];
        route.cum = vec![0.0, 1000.0, 2000.0];
        let pois = vec![
            poi(1, 31.0001, 121.01, "fuel"),     // 距路线约 11m
            poi(2, 31.01, 121.02, "restaurant"),  // 距路线约 1.1km
            poi(3, 31.0002, 121.03, "parking"),   // 距路线约 22m
        ];
        let hits = search_along(&pois, &route, 100.0, 10);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].poi.id, 1);
        assert_eq!(hits[1].poi.id, 3);
        assert!(hits[0].along_m > 400.0 && hits[0].along_m < 600.0);
    }
}
