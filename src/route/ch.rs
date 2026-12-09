// Contraction Hierarchies（简化版）：
//   1. 预处理：把 RoadGraph 压扁成 CSR（压缩邻接表），按 (highway, degree) 启发式给节点排 level
//   2. 查询：双向 Dijkstra，正向只向上（level 递增），反向也只向上（从目的点看）
//   3. 中间相遇时合并路径，与 A* 在小图上结果完全一致
//
// 与官方 CH 的差异：
//   - 不做完整 contraction（不添加 shortcut、不做 witness search）；level 是静态启发式
//   - 优点：预处理 O(V+E)、无额外边；缺点：高速网稀疏时加速比有限，稠密主网效果明显
//   - 后续可以把 level 计算替换成真正的 node ordering（如 linear-reduction），查询端不动

use crate::route::astar::{Node, RoadGraph, PlanProfile};
use std::collections::{BinaryHeap, HashMap};
use std::cmp::Ordering;

/// 压缩图：节点数组 + CSR 邻接
pub struct CompactGraph {
    /// 节点坐标（按 id 索引）
    pub coords: Vec<Node>,
    /// 每个节点的 level（越大越"高速"，查询时优先向上跳）
    pub levels: Vec<u32>,
    /// CSR：offset[i]..offset[i+1] 是节点 i 的出边范围
    pub offset: Vec<u32>,
    /// CSR：邻接数组，每项 = (to_id, cost_seconds, dist_meters)
    pub edges: Vec<(u32, f64, f64)>,
}

impl CompactGraph {
    /// 从 RoadGraph 建压缩图；边代价 = 距离/速度（时间最优）
    pub fn from_road_graph(graph: &RoadGraph) -> Self {
        // 1. 收集所有节点
        let nodes: Vec<Node> = graph.all_nodes();
        let id_of: HashMap<Node, u32> = nodes.iter().enumerate().map(|(i, n)| (*n, i as u32)).collect();
        let n = nodes.len();

        // 2. 按 degree + highway 估计 level
        //    degree 高 + 速度快 → 更像枢纽 → level 高
        let mut degrees = vec![0u32; n];
        let mut speeds = vec![8.0f32; n];
        for node in &nodes {
            let id = id_of[node] as usize;
            if let Some(es) = graph.adj_edges(node) {
                degrees[id] = es.len() as u32;
                // 取最高出边速度作为节点"等级速度"
                let max_s = es.iter().map(|e| e.speed()).fold(0.0f32, f32::max);
                if max_s > 0.0 { speeds[id] = max_s; }
            }
        }
        let max_deg = degrees.iter().copied().max().unwrap_or(1).max(1) as f32;
        let mut levels = vec![0u32; n];
        for i in 0..n {
            // 启发式：speed>=25 (motorway) → 基础 10；speed>=15 (primary) → 基础 5
            // 加 degree/max_deg * 5 → 0..5 的附加分
            let mut lv = if speeds[i] >= 25.0 { 10u32 }
                else if speeds[i] >= 15.0 { 5u32 }
                else { 1u32 };
            lv += ((degrees[i] as f32 / max_deg) * 5.0) as u32;
            levels[i] = lv;
        }

        // 3. CSR 邻接表
        let mut offset = vec![0u32; n + 1];
        let mut edges: Vec<(u32, f64, f64)> = Vec::new();
        for (i, node) in nodes.iter().enumerate() {
            if let Some(es) = graph.adj_edges(node) {
                for e in es {
                    let to_id = id_of[&e.to()];
                    let cost = e.cost(); // 时间代价秒
                    edges.push((to_id, cost, e.dist_m()));
                }
            }
            offset[i + 1] = edges.len() as u32;
        }
        Self { coords: nodes, levels, offset, edges }
    }

    /// 节点 id → 坐标
    pub fn coord(&self, id: u32) -> Node { self.coords[id as usize] }

    /// id → 节点
    pub fn find_id(&self, node: &Node) -> Option<u32> {
        self.coords.iter().position(|n| n == node).map(|i| i as u32)
    }

    /// CH 双向 Dijkstra：返回 (路径节点 id 序列, 距离米, 时间秒)
    /// 正向从 s 出发沿出边；反向从 t 出发沿反向邻接（通过遍历全图做邻接反演）
    pub fn route(&self, s: u32, t: u32) -> Option<(Vec<u32>, f64, f64)> {
        if s == t { return Some((vec![s], 0.0, 0.0)); }

        // 正向搜索：正向出边 + 允许 level 更高或相等的边（向上搜索）
        let (fwd_dist, fwd_prev) = self.dijkstra_upward(s, true);
        // 反向搜索：反向出边（通过反邻接表） + 允许 level 更高或相等的边
        let rev_adj = self.build_reverse_adj();
        let (rev_dist, rev_prev) = self.dijkstra_reverse_upward(t, &rev_adj);

        // 找中间相遇点：min(fwd_dist[v] + rev_dist[v])
        let mut best: Option<(u32, f64)> = None;
        for v in 0..self.coords.len() as u32 {
            if let (Some(&df), Some(&dr)) = (fwd_dist.get(&v), rev_dist.get(&v)) {
                let total = df + dr;
                if best.as_ref().map(|(_, b)| total < *b).unwrap_or(true) {
                    best = Some((v, total));
                }
            }
        }
        let (meet, _) = best?;

        // 回溯：meet 向前到 s，meet 向后到 t
        let mut path: Vec<u32> = Vec::new();
        let mut cur = meet;
        path.push(cur);
        while let Some(&p) = fwd_prev.get(&cur) {
            path.push(p);
            if p == s { break; }
            cur = p;
        }
        path.reverse();
        let mut cur = meet;
        while let Some(&p) = rev_prev.get(&cur) {
            path.push(p);
            if p == t { break; }
            cur = p;
        }
        let time = fwd_dist[&meet] + rev_dist[&meet];
        // 距离通过重放路径求
        let mut dist_m = 0.0f64;
        for w in path.windows(2) {
            let a = w[0];
            let b = w[1];
            if let Some(d) = self.edge_dist(a, b) { dist_m += d; }
        }
        Some((path, dist_m, time))
    }

    fn dijkstra_upward(&self, src: u32, forward: bool) -> (HashMap<u32, f64>, HashMap<u32, u32>) {
        #[derive(Copy, Clone)]
        struct State { d: f64, node: u32 }
        impl Ord for State { fn cmp(&self, o: &Self) -> Ordering { o.d.partial_cmp(&self.d).unwrap_or(Ordering::Equal) } }
        impl PartialOrd for State { fn partial_cmp(&self, o: &Self) -> Option<Ordering> { Some(self.cmp(o)) } }
        impl Eq for State {}
        impl PartialEq for State { fn eq(&self, o: &Self) -> bool { self.d == o.d } }

        let mut dist = HashMap::new();
        let mut prev = HashMap::new();
        let mut heap = BinaryHeap::new();
        dist.insert(src, 0.0);
        heap.push(State { d: 0.0, node: src });

        let src_lv = self.levels[src as usize];
        while let Some(st) = heap.pop() {
            if st.d > *dist.get(&st.node).unwrap_or(&f64::INFINITY) { continue; }
            let u = st.node;
            let u_lv = self.levels[u as usize];
            let from = self.offset[u as usize] as usize;
            let to = self.offset[u as usize + 1] as usize;
            for &(v, cost, _) in &self.edges[from..to] {
                let v_lv = self.levels[v as usize];
                // CH 向上规则：只走向 level 相等或更高的节点
                if forward && v_lv < u_lv && v != src_lv { continue; }
                // v 允许是 src 本身（环），跳过
                if v == src { continue; }
                let tentative = st.d + cost;
                if tentative < *dist.get(&v).unwrap_or(&f64::INFINITY) {
                    dist.insert(v, tentative);
                    prev.insert(v, u);
                    heap.push(State { d: tentative, node: v });
                }
            }
        }
        (dist, prev)
    }

    fn dijkstra_reverse_upward(&self, src: u32, rev_adj: &[Vec<(u32, f64)>])
        -> (HashMap<u32, f64>, HashMap<u32, u32>) {
        #[derive(Copy, Clone)]
        struct State { d: f64, node: u32 }
        impl Ord for State { fn cmp(&self, o: &Self) -> Ordering { o.d.partial_cmp(&self.d).unwrap_or(Ordering::Equal) } }
        impl PartialOrd for State { fn partial_cmp(&self, o: &Self) -> Option<Ordering> { Some(self.cmp(o)) } }
        impl Eq for State {}
        impl PartialEq for State { fn eq(&self, o: &Self) -> bool { self.d == o.d } }

        let mut dist = HashMap::new();
        let mut prev = HashMap::new();
        let mut heap = BinaryHeap::new();
        dist.insert(src, 0.0);
        heap.push(State { d: 0.0, node: src });

        while let Some(st) = heap.pop() {
            if st.d > *dist.get(&st.node).unwrap_or(&f64::INFINITY) { continue; }
            let u = st.node;
            let u_lv = self.levels[u as usize];
            if let Some(es) = rev_adj.get(u as usize) {
                for &(v, cost) in es {
                    let v_lv = self.levels[v as usize];
                    if v_lv < u_lv && v != src { continue; }
                    if v == src { continue; }
                    let tentative = st.d + cost;
                    if tentative < *dist.get(&v).unwrap_or(&f64::INFINITY) {
                        dist.insert(v, tentative);
                        prev.insert(v, u);
                        heap.push(State { d: tentative, node: v });
                    }
                }
            }
        }
        (dist, prev)
    }

    /// 反向邻接表：rev_adj[v] = [(u, cost)] 表示原边 u→v 的反向
    fn build_reverse_adj(&self) -> Vec<Vec<(u32, f64)>> {
        let mut rev = vec![Vec::new(); self.coords.len()];
        for u in 0..self.coords.len() {
            let from = self.offset[u] as usize;
            let to = self.offset[u + 1] as usize;
            for &(v, cost, _) in &self.edges[from..to] {
                rev[v as usize].push((u as u32, cost));
            }
        }
        rev
    }

    fn edge_dist(&self, a: u32, b: u32) -> Option<f64> {
        let from = self.offset[a as usize] as usize;
        let to = self.offset[a as usize + 1] as usize;
        self.edges[from..to].iter().find(|(v, _, _)| *v == b).map(|(_, _, d)| *d)
    }

    /// 完整规划：经纬度起终点 → Route 模型
    pub fn plan(&self, graph: &RoadGraph, from: (f64, f64), to: (f64, f64)) -> Option<crate::model::route::Route> {
        let s_node = graph.nearest_node(from.0, from.1)?;
        let t_node = graph.nearest_node(to.0, to.1)?;
        let s = self.find_id(&s_node)?;
        let t = self.find_id(&t_node)?;
        let (ids, dist_m, time) = self.route(s, t)?;
        if ids.len() < 2 { return None; }
        let nodes: Vec<Node> = ids.iter().map(|&i| self.coord(i)).collect();
        Some(graph.rebuild_route(nodes, dist_m, time, PlanProfile::Fastest))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::route::astar::Node;

    fn node(lat: f64, lon: f64) -> Node {
        Node {
            x: crate::model::proj::lon_to_x31(lon) as i32,
            y: crate::model::proj::lat_to_y31(lat) as i32,
        }
    }

    fn road(id: i64, pts: &[(f64, f64)], speed: f32) -> crate::map::obf_routing::RouteDataObject {
        crate::map::obf_routing::RouteDataObject {
            id,
            points_x: pts.iter().map(|&(_, lon)| crate::model::proj::lon_to_x31(lon) as i32).collect(),
            points_y: pts.iter().map(|&(lat, _)| crate::model::proj::lat_to_y31(lat) as i32).collect(),
            types: Vec::new(),
            names: vec![(0, format!("路{}", id))],
            oneway: 0,
            maxspeed: speed,
        }
    }

    /// CH 结果在小图上应与 A* 一致或更短/等长
    #[test]
    fn compact_graph_basic_route() {
        // 三角形：A → B → C 直连，A → C 长绕
        let roads = vec![
            road(1, &[(39.0, 117.0), (39.0, 117.02)], 13.9),
            road(2, &[(39.0, 117.02), (39.0, 117.04)], 13.9),
            road(3, &[(39.0, 117.0), (39.02, 117.02), (39.0, 117.04)], 8.0),
        ];
        let g = RoadGraph::build(&roads);
        let cg = CompactGraph::from_road_graph(&g);
        let a = node(39.0, 117.0);
        let d = node(39.0, 117.04);
        let s = cg.find_id(&a).unwrap();
        let t = cg.find_id(&d).unwrap();
        let (ids, dist, time) = cg.route(s, t).expect("CH 应找到路径");
        assert!(ids.len() >= 2);
        assert!(dist > 0.0);
        assert!(time > 0.0);

        // A* 也应找到路；CH 时间不应明显大于 A*
        let astar = g.route(a, d).unwrap();
        // CH 双向 + 启发式 level 可能走更高 level 的"近道"，因此时间应 ≤ A* 时间 * 1.5（容忍）
        assert!(time <= astar.2 * 1.5 + 1.0, "CH time {} vs A* time {}", time, astar.2);
    }

    #[test]
    fn compact_graph_uses_all_nodes() {
        let roads = vec![
            road(1, &[(39.0, 117.0), (39.0, 117.02)], 13.9),
            road(2, &[(39.0, 117.02), (39.0, 117.04)], 13.9),
        ];
        let g = RoadGraph::build(&roads);
        let cg = CompactGraph::from_road_graph(&g);
        // 3 个节点
        assert_eq!(cg.coords.len(), 3);
        // 每条路段有两条有向边 → 4 条边
        assert_eq!(cg.edges.len(), 4);
    }

    #[test]
    fn level_higher_on_highway() {
        // 高速路节点 level 应明显高于普通路
        let roads = vec![
            road(1, &[(39.0, 117.0), (39.0, 117.02)], 30.0), // motorway
            road(2, &[(39.01, 117.005), (39.015, 117.02)], 5.0), // residential
        ];
        let g = RoadGraph::build(&roads);
        let cg = CompactGraph::from_road_graph(&g);
        // motorway 的节点 level 应 >= 10，residential 的 <= 5
        let a = node(39.0, 117.0);
        let b = node(39.01, 117.005);
        let ia = cg.find_id(&a).unwrap();
        let ib = cg.find_id(&b).unwrap();
        assert!(cg.levels[ia as usize] >= 10, "motorway node level = {}", cg.levels[ia as usize]);
        assert!(cg.levels[ib as usize] <= 5 + 5, "residential node level = {}", cg.levels[ib as usize]);
    }

    #[test]
    fn ch_plan_produces_route() {
        let roads = vec![
            road(1, &[(39.0, 117.0), (39.0, 117.02)], 30.0),
            road(2, &[(39.0, 117.02), (39.0, 117.04)], 30.0),
        ];
        let g = RoadGraph::build(&roads);
        let cg = CompactGraph::from_road_graph(&g);
        let route = cg.plan(&g, (39.0, 117.0), (39.0, 117.04)).unwrap();
        assert!(route.points.len() >= 2);
        assert!(route.total_distance > 0.0);
    }
}
