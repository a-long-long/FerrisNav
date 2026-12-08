// P2 #13 长按要素卡：在视野中心附近查找最近的 POI/道路/水体/林地等要素，
// 显示其名称、类型、距离（米），对齐 OsmAnd ContextMenuLayer 的要素卡。

use crate::map::obf::MapObject;

/// 一张要素卡（可序列化到 Slint 属性）
#[derive(Clone, Debug, Default)]
pub struct FeatureCard {
    pub title: String,
    pub subtitle: String,
    pub distance_m: f64,
    pub lat: f64,
    pub lon: f64,
}

/// 在 objects 中查找 (lat, lon) 附近最近的 MapObject（haversine 距离，m）
/// max_dist_m 之外的对象被忽略；优先返回有名称的对象
pub fn find_nearest(objects: &[MapObject], lat: f64, lon: f64, max_dist_m: f64) -> Option<FeatureCard> {
    let mut best_named: Option<(f64, &MapObject)> = None;
    let mut best_any: Option<(f64, &MapObject)> = None;
    for obj in objects {
        if obj.points.is_empty() { continue; }
        // 取对象首点到 (lat, lon) 的距离作为代表距离
        let (olat, olon) = obj.points[0];
        let d = haversine(lat, lon, olat, olon);
        if d > max_dist_m { continue; }
        let has_name = obj.names.iter().any(|(_, n)| !n.is_empty());
        if has_name {
            match best_named {
                None => best_named = Some((d, obj)),
                Some((bd, _)) if d < bd => best_named = Some((d, obj)),
                _ => {}
            }
        } else {
            match best_any {
                None => best_any = Some((d, obj)),
                Some((bd, _)) if d < bd => best_any = Some((d, obj)),
                _ => {}
            }
        }
    }
    // 优先有名称的；否则回退到任意要素
    let (dist, obj) = best_named.or(best_any)?;
    let name = obj.names.iter()
        .find(|(_, n)| !n.is_empty())
        .map(|(_, n)| n.clone())
        .unwrap_or_else(|| type_label(obj));
    let subtitle = type_label(obj);
    Some(FeatureCard {
        title: name,
        subtitle,
        distance_m: dist,
        lat: obj.points[0].0,
        lon: obj.points[0].1,
    })
}

fn type_label(obj: &MapObject) -> String {
    // OBF types 编码：type_id >> 3；简单兜底返回编号
    if obj.types.is_empty() { return "要素".into(); }
    let type_id = obj.types[0] >> 3;
    format!("要素 #{}", type_id)
}

fn haversine(la1: f64, lo1: f64, la2: f64, lo2: f64) -> f64 {
    let (la1, lo1) = (la1.to_radians(), lo1.to_radians());
    let (la2, lo2) = (la2.to_radians(), lo2.to_radians());
    let h = ((la2 - la1) / 2.0).sin().powi(2)
        + la1.cos() * la2.cos() * ((lo2 - lo1) / 2.0).sin().powi(2);
    2.0 * 6371008.8 * h.sqrt().asin()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn haversine_basic() {
        // 北京到上海约 1067 km
        let d = haversine(39.9, 116.4, 31.2, 121.5);
        assert!(d > 1_000_000.0 && d < 1_200_000.0, "d={}", d);
    }

    #[test]
    fn nearest_prefers_named_object() {
        let objects = vec![
            // 最近的无名对象
            MapObject {
                points: vec![(31.24, 121.49)],
                types: vec![120],
                names: vec![],
                area: false,
                id: 1,
            },
            // 稍远但有名称
            MapObject {
                points: vec![(31.2401, 121.4901)],
                types: vec![200],
                names: vec![(0, "外滩".into())],
                area: false,
                id: 2,
            },
        ];
        let card = find_nearest(&objects, 31.24, 121.49, 500.0).unwrap();
        assert_eq!(card.title, "外滩"); // 优先有名称
    }

    #[test]
    fn nearest_exceeds_max_dist_returns_none() {
        let objects = vec![
            MapObject {
                points: vec![(32.0, 122.0)], // 离查询点很远
                types: vec![120],
                names: vec![(0, "远物".into())],
                area: false,
                id: 1,
            },
        ];
        assert!(find_nearest(&objects, 31.24, 121.49, 100.0).is_none());
    }
}
