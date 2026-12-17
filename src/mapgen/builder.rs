// MapBuilder：把基础矢量按 zoom 逐级泛化，产出多 MapLayer（接线 map::simplify）
//
// 对齐 MAPGEN-PARITY.md 的 `builders::map`：生成器拿到最高细节矢量后，需要为
// 每个 OBF zoom level 生成一份泛化几何。这里直接把 src/map/simplify.rs 的
// Visvalingam-Whyatt 化简接进管线：zoom 越小（粗层）保留点数越少。

use super::writer::MapLayer;
use crate::map::obf::MapObject;
use crate::map::simplify::{simplify_objects, SimplifyConfig};

/// 地图层构建器
pub struct MapBuilder {
    pub base: Vec<MapObject>,
}

impl MapBuilder {
    pub fn new(base: Vec<MapObject>) -> Self {
        Self { base }
    }

    /// 按 zoom 逐级泛化生成多层。
    ///
    /// `zooms` 与 `points_per_level` 一一对应；每个 level 用 simplify 把基础矢量
    /// 化简到 `points_per_level[i]` 个点（面积环闭合化简、POI 原样保留）。
    pub fn build(&self, zooms: &[(i32, i32)], points_per_level: &[usize]) -> Vec<MapLayer> {
        zooms
            .iter()
            .zip(points_per_level.iter())
            .map(|(&(min_zoom, max_zoom), &keep)| {
                let cfg = SimplifyConfig { min_points: keep.max(2), min_area: 0.0 };
                MapLayer { min_zoom, max_zoom, objects: simplify_objects(&self.base, cfg) }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(id: i64, pts: Vec<(f64, f64)>) -> MapObject {
        MapObject { points: pts, types: vec![1], additional_types: vec![], names: vec![(0, "路".into())], area: false, id }
    }

    #[test]
    fn builder_produces_nested_lod_layers() {
        let pts: Vec<(f64, f64)> = (0..40)
            .map(|i| (22.0 + i as f64 * 0.001, 113.0 + (i as f64 * 0.3).sin() * 0.001))
            .collect();
        let base = vec![line(1, pts)];
        let b = MapBuilder::new(base);
        let layers = b.build(&[(8, 10), (11, 13), (14, 16)], &[4, 8, 16]);
        assert_eq!(layers.len(), 3);
        assert_eq!(layers[0].objects[0].points.len(), 4);
        assert_eq!(layers[1].objects[0].points.len(), 8);
        assert_eq!(layers[2].objects[0].points.len(), 16);
        // 子集关系：粗层点都在细层里（同源 VW，删除序列嵌套）
        let key = |p: (f64, f64)| ((p.0 * 1e4).round() as i64, (p.1 * 1e4).round() as i64);
        let fine: std::collections::HashSet<_> =
            layers[2].objects[0].points.iter().map(|&p| key(p)).collect();
        for p in &layers[0].objects[0].points {
            assert!(fine.contains(&key(*p)), "粗层点应是细层点的子集");
        }
    }

    #[test]
    fn builder_keeps_short_features_intact() {
        // 2 点线段无法再化简，应原样保留
        let base = vec![line(1, vec![(0.0, 0.0), (0.01, 0.01)])];
        let layers = MapBuilder::new(base).build(&[(14, 16)], &[8]);
        assert_eq!(layers[0].objects[0].points.len(), 2);
    }
}
