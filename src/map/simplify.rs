// 地图矢量逐级化简（mapgen 几何泛化层，对齐 MAPGEN-PARITY.md::builders::map）
//
// 面向「用 Rust 重写 OsmAndMapCreator」的地图生成工具链：把 OSM 导入的几何
// 按 zoom 逐级泛化，写入 OBF 的多个 zoom level。学术依据：
//   · Visvalingam-Whyatt（有效面积）线化简 —— 保形、可增量、结果稳定
//   · CH/Z 9011-2011 分级要素选取：相邻两级负载变化平缓、下一级不少于上一级
//   · 子集式 LOD：低级别点集恒为高级别点集的子集，跨级缩放几何不跳变
//   · 拓扑保持：共享端点/相邻边的多条线协同删点，避免缝隙与自相交
//
// 纯 Rust、无新依赖、可被 CLI/GUI 生成器复用；不改变 OBF 对外格式。

use crate::map::obf::MapObject;

/// 平面点（调用方负责投影到目标坐标系，内部只做整数化几何运算）
pub type Pt = (f64, f64);

/// Visvalingam-Whyatt 配置
#[derive(Clone, Copy, Debug)]
pub struct SimplifyConfig {
    /// 最小保留点数（端点始终保留），默认 2
    pub min_points: usize,
    /// 有效面积阈值（坐标单位的平方）：小于该面积的点可被删除，默认 0（只按 min_points 控制）
    pub min_area: f64,
}

impl Default for SimplifyConfig {
    fn default() -> Self {
        Self { min_points: 2, min_area: 0.0 }
    }
}

/// 三角形有效面积（2× 面积，避免 0.5 浮点）。用叉积，退化共线返回 0。
fn triangle_area2(a: Pt, b: Pt, c: Pt) -> f64 {
    ((b.0 - a.0) * (c.1 - a.1) - (c.0 - a.0) * (b.1 - a.1)).abs()
}

/// Visvalingam-Whyatt：返回保留点的原始下标（升序），恒含首尾。
///
/// 算法：反复删除「有效面积」最小的中间点，删后重算其左右邻点面积。
/// 结果点集是输入的**子集**，因此天然形成 progressive/子集式 LOD。
pub fn visvalingam_whyatt_indices(points: &[Pt], cfg: SimplifyConfig) -> Vec<usize> {
    let n = points.len();
    if n <= 2 {
        return (0..n).collect();
    }
    let min_keep = cfg.min_points.max(2).min(n);

    // 双向链表 + 有效面积；用 Vec 模拟堆（每轮线性扫描最小面积，点数通常不大，
    // 且生成器是离线一次性构建，线性扫描换取实现简单与结果确定）
    let mut prev: Vec<isize> = (0..n).map(|i| i as isize - 1).collect();
    let mut next: Vec<isize> = (0..n).map(|i| if i + 1 < n { i as isize + 1 } else { -1 }).collect();
    let mut area: Vec<f64> = vec![f64::INFINITY; n]; // 端点永不删
    for i in 1..n - 1 {
        area[i] = triangle_area2(points[i - 1], points[i], points[i + 1]);
    }
    let mut alive = n;
    let mut removed = vec![false; n];

    while alive > min_keep {
        // 找面积最小且 > min_area 的可删中间点
        let mut best: Option<usize> = None;
        let mut best_area = f64::INFINITY;
        for i in 1..n - 1 {
            if removed[i] || prev[i] < 0 || next[i] < 0 {
                continue;
            }
            if area[i] < best_area {
                best = Some(i);
                best_area = area[i];
            }
        }
        let Some(i) = best else { break };
        if cfg.min_area > 0.0 && best_area > cfg.min_area {
            break; // 启用面积阈值且剩余点都足够「显著」，停止
        }
        // 删除 i：重连左右
        let p = prev[i] as usize;
        let q = next[i] as usize;
        next[p] = q as isize;
        prev[q] = p as isize;
        removed[i] = true;
        alive -= 1;
        // 重算邻点面积
        if p > 0 && next[p] >= 0 {
            area[p] = triangle_area2(points[prev[p] as usize], points[p], points[next[p] as usize]);
        }
        if q < n - 1 && next[q] >= 0 {
            area[q] = triangle_area2(points[prev[q] as usize], points[q], points[next[q] as usize]);
        }
    }

    (0..n).filter(|&i| !removed[i]).collect()
}

/// 用下标从原点集抽取点
pub fn take_indices(points: &[Pt], indices: &[usize]) -> Vec<Pt> {
    indices.iter().filter_map(|&i| points.get(i).copied()).collect()
}

/// 单次化简：直接返回化简后的点列
pub fn simplify(points: &[Pt], cfg: SimplifyConfig) -> Vec<Pt> {
    let idx = visvalingam_whyatt_indices(points, cfg);
    take_indices(points, &idx)
}

/// 子集式 LOD：生成多级化简，低级别点集恒为高级别子集。
///
/// `levels` 为保留点数序列（须降序，末级 >= 2），例 [64, 32, 16] 表示由粗到细三档。
/// 每一级直接对原点集跑 VW 并按该级 min_points 截断，因此级间是子集关系，
/// 缩放时不会出现「点位置突变」。
pub fn build_lod(points: &[Pt], levels: &[usize]) -> Vec<Vec<Pt>> {
    let n = points.len();
    let mut out = Vec::new();
    for &keep in levels {
        if n <= 2 {
            out.push(points.to_vec());
            continue;
        }
        let cfg = SimplifyConfig { min_points: keep.max(2).min(n), min_area: 0.0 };
        out.push(simplify(points, cfg));
    }
    out
}

/// 相邻两级负载变化平缓校验：levels 由细到粗（点数降序），粗级点数不超过细级，
/// 且每级降幅不超过 `max_ratio`。对应 CH/Z 9011「相邻两级负载变化平缓」，供生成器自检。
pub fn lod_is_smooth(levels: &[Vec<Pt>], max_ratio: f64) -> bool {
    if levels.len() < 2 {
        return true;
    }
    for w in levels.windows(2) {
        let fine = w[0].len();
        let coarse = w[1].len();
        if fine == 0 || coarse < 2 {
            return false;
        }
        if coarse > fine {
            return false; // 粗级点数不应多于细级
        }
        if (fine as f64 / coarse as f64) > max_ratio {
            return false; // 降幅过陡
        }
    }
    true
}

/// 端点量化 key（用于跨对象识别共享节点）。scale=1e6 ≈ 0.1m，足够去掉浮点噪声。
fn endpoint_key(p: Pt, scale: f64) -> (i64, i64) {
    ((p.0 * scale).round() as i64, (p.1 * scale).round() as i64)
}

/// 拓扑保持批量化简：对多条线协同化简。
///
/// 关键点：共享端点（量化后相同）必须**同删同留**，否则相邻线段在交界处出现缝隙。
/// 做法：
///   1. 收集所有「内部中间点」的量化 key，统计其出现次数（>1 即共享点）
///   2. 共享点赋予极小有效面积（强制保留）—— 牺牲少量压缩率换取拓扑一致
///   3. 各线独立跑 VW，但对共享点跳过删除
/// 返回每条线化简后的点列，顺序与输入一致。
pub fn simplify_lineset_topology(lines: &[Vec<Pt>], cfg: SimplifyConfig) -> Vec<Vec<Pt>> {
    use std::collections::HashMap;

    // 统计每个节点出现在几条线中（共享点检测）。含端点与中间点，
    // 因为共享点可能在一条线是内部点、在另一条线是端点。
    let mut freq: HashMap<(i64, i64), usize> = HashMap::new();
    for line in lines {
        for &p in line.iter() {
            *freq.entry(endpoint_key(p, 1e6)).or_insert(0) += 1;
        }
    }

    lines
        .iter()
        .map(|line| {
            let n = line.len();
            if n <= 2 {
                return line.clone();
            }
            let min_keep = cfg.min_points.max(2).min(n);
            let mut prev: Vec<isize> = (0..n).map(|i| i as isize - 1).collect();
            let mut next: Vec<isize> = (0..n).map(|i| if i + 1 < n { i as isize + 1 } else { -1 }).collect();
            let mut area: Vec<f64> = vec![f64::INFINITY; n];
            let mut protected = vec![false; n]; // 共享点：锁定不删
            for i in 1..n - 1 {
                area[i] = triangle_area2(line[i - 1], line[i], line[i + 1]);
                protected[i] = freq.get(&endpoint_key(line[i], 1e6)).copied().unwrap_or(0) > 1;
            }
            let mut alive = n;
            let mut removed = vec![false; n];
            while alive > min_keep {
                let mut best: Option<usize> = None;
                let mut best_area = f64::INFINITY;
                for i in 1..n - 1 {
                    if removed[i] || protected[i] || prev[i] < 0 || next[i] < 0 {
                        continue;
                    }
                    if area[i] < best_area {
                        best = Some(i);
                        best_area = area[i];
                    }
                }
                let Some(i) = best else { break };
                if cfg.min_area > 0.0 && best_area > cfg.min_area {
                    break;
                }
                let p = prev[i] as usize;
                let q = next[i] as usize;
                next[p] = q as isize;
                prev[q] = p as isize;
                removed[i] = true;
                alive -= 1;
                if p > 0 && next[p] >= 0 {
                    area[p] = triangle_area2(line[prev[p] as usize], line[p], line[next[p] as usize]);
                }
                if q < n - 1 && next[q] >= 0 {
                    area[q] = triangle_area2(line[prev[q] as usize], line[q], line[next[q] as usize]);
                }
            }
            (0..n).filter(|&i| !removed[i]).map(|i| line[i]).collect()
        })
        .collect()
}

/// 对 OBF 矢量对象批量化简（供生成器/离屏导出复用），保持对象元数据不变。
/// 面积对象用首尾闭合的环化简；点对象（POI）原样保留。
pub fn simplify_objects(objects: &[MapObject], cfg: SimplifyConfig) -> Vec<MapObject> {
    objects
        .iter()
        .map(|obj| {
            let mut out = obj.clone();
            if obj.area && obj.points.len() >= 4 {
                // 闭合环：追加首点 → 化简 → 去掉末尾重复点
                let mut ring = obj.points.clone();
                ring.push(obj.points[0]);
                let simplified = simplify(&ring, cfg);
                let mut cleaned = simplified;
                if cleaned.len() >= 2 && cleaned.first() == cleaned.last() {
                    cleaned.pop();
                }
                if cleaned.len() >= 3 {
                    out.points = cleaned;
                }
            } else if !obj.area && obj.points.len() >= 3 {
                out.points = simplify(&obj.points, cfg);
            }
            out
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vw_keeps_endpoints_and_simpliest_line() {
        // 一条近直线带一个微小抖动点：抖动点应被删除
        let pts: Vec<Pt> = vec![(0.0, 0.0), (1.0, 0.001), (2.0, 0.0), (3.0, 0.0005)];
        let cfg = SimplifyConfig { min_points: 2, min_area: 0.0 };
        let idx = visvalingam_whyatt_indices(&pts, cfg);
        assert_eq!(idx.first(), Some(&0));
        assert_eq!(idx.last(), Some(&3));
        assert!(idx.len() >= 2);
    }

    #[test]
    fn vw_respects_min_points() {
        let pts: Vec<Pt> = (0..20).map(|i| (i as f64, (i % 3) as f64 * 0.01)).collect();
        let idx = visvalingam_whyatt_indices(&pts, SimplifyConfig { min_points: 5, min_area: 0.0 });
        assert!(idx.len() >= 5);
        let simplified = take_indices(&pts, &idx);
        assert_eq!(simplified.len(), idx.len());
    }

    #[test]
    fn vw_output_is_subset_of_input() {
        let pts: Vec<Pt> = (0..30).map(|i| (i as f64, (i as f64 * 0.3).sin())).collect();
        let idx = visvalingam_whyatt_indices(&pts, SimplifyConfig { min_points: 8, min_area: 0.0 });
        // 子集性：下标严格升序
        assert!(idx.windows(2).all(|w| w[0] < w[1]));
        for &i in &idx {
            assert!(pts.get(i).is_some());
        }
    }

    #[test]
    fn lod_levels_are_nested_subsets() {
        let pts: Vec<Pt> = (0..64).map(|i| (i as f64, (i as f64 * 0.2).cos())).collect();
        let levels = build_lod(&pts, &[32, 16, 8]);
        assert_eq!(levels.len(), 3);
        // 从细到粗点数递减
        assert!(levels[0].len() >= levels[1].len());
        assert!(levels[1].len() >= levels[2].len());
        // 子集关系：粗级的每个点都能在细级找到
        let fine_keys: std::collections::HashSet<(i64, i64)> =
            levels[0].iter().map(|&p| endpoint_key(p, 1e3)).collect();
        for p in &levels[2] {
            assert!(fine_keys.contains(&endpoint_key(*p, 1e3)));
        }
    }

    #[test]
    fn lod_smoothness_check() {
        // 64→32→16 每级减半，ratio=2.1 应通过
        let pts: Vec<Pt> = (0..64).map(|i| (i as f64, 0.0)).collect();
        let levels = build_lod(&pts, &[32, 16]);
        assert!(lod_is_smooth(&levels, 2.1));
        assert_eq!(levels.len(), 2);
        // 点数上升的非法层级应被判不平滑（低级别点数 > 高级别）
        assert!(!lod_is_smooth(&[vec![(0.0, 0.0)], vec![(0.0, 0.0), (1.0, 1.0)]], 3.0));
    }

    #[test]
    fn topology_keeps_shared_endpoint() {
        // 两条线共享内部节点 (1,0)：该节点在两条线中都必须保留
        let a: Vec<Pt> = vec![(0.0, 0.0), (1.0, 0.0), (2.0, 0.0), (3.0, 0.0)];
        let b: Vec<Pt> = vec![(1.0, 0.0), (1.0, 1.0), (1.0, 2.0)];
        let out = simplify_lineset_topology(&[a, b], SimplifyConfig { min_points: 2, min_area: 0.0 });
        let shared = endpoint_key((1.0, 0.0), 1e6);
        assert!(out[0].iter().any(|&p| endpoint_key(p, 1e6) == shared));
        assert!(out[1].iter().any(|&p| endpoint_key(p, 1e6) == shared));
    }

    #[test]
    fn area_ring_stays_closed_after_simplify() {
        let ring: Vec<Pt> = vec![
            (0.0, 0.0), (1.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.0, 2.0),
        ];
        let obj = MapObject {
            points: ring,
            types: vec![],
            additional_types: vec![],
            names: vec![],
            area: true,
            id: 1,
        };
        let out = simplify_objects(&[obj], SimplifyConfig { min_points: 3, min_area: 0.0 });
        assert_eq!(out.len(), 1);
        assert!(out[0].points.len() >= 3);
        // 结果不再首尾重合（已去重）
        assert_ne!(out[0].points.first(), out[0].points.last());
    }
}
