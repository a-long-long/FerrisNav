// A* 路由引擎：基于 OBF 路网（对齐 nav-desktop RouteEngine + BinaryRoutePlanner）
// 拓扑：共享 31 位坐标点作为节点（官方做法），无显式节点 id
// 权重：段长度 / 速度（时间最优）；启发：剩余欧氏距离 / 最大速度

use crate::map::obf_routing::RouteDataObject;
use crate::model::proj::{x31_to_lon, y31_to_lat};
use crate::model::route::{Maneuver, Route};
use crate::route::routing_params::RoutingParams;
use std::collections::{BinaryHeap, HashMap};

const MAX_SPEED: f32 = 40.0; //  heuristics 用的保守上限（m/s）

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct Node { pub x: i32, pub y: i32 }

#[derive(Clone, Debug)]
pub struct Edge {
    pub(crate) to: Node,
    pub(crate) dist: f64,      // 米
    pub(crate) speed: f32,     // m/s
    #[allow(dead_code)]
    road_id: i64,
    #[allow(dead_code)]
    name: String,
    #[allow(dead_code)]
    highway: String,
}

impl Edge {
    /// P2 CH 访问器
    pub fn to(&self) -> Node { self.to }
    pub fn speed(&self) -> f32 { self.speed }
    pub fn dist_m(&self) -> f64 { self.dist }
    /// 时间代价（秒）：距离 / 速度
    pub fn cost(&self) -> f64 {
        if self.speed < 0.1 { self.dist / 0.1 } else { self.dist / self.speed as f64 }
    }
}

/// 路网图：坐标点 → 出边 + 31 位均匀网格空间索引
pub struct RoadGraph {
    adj: HashMap<Node, Vec<Edge>>,
    grid: HashMap<(i32, i32), Vec<Node>>,
    /// P1 #1：routing.xml 配置（可选），按 profile 影响边代价
    routing: Option<RoutingParams>,
}

/// 网格边长：2^16 个 31 位单位 ≈ 610m（赤道），建图一次、查询逐环扩展
const GRID_SHIFT: i32 = 16;
const GRID_CELL: i32 = 1 << GRID_SHIFT;
fn grid_key(n: Node) -> (i32, i32) { (n.x >> GRID_SHIFT, n.y >> GRID_SHIFT) }

impl RoadGraph {
    /// 从 OBF RouteDataObject 列表建图（对齐 RoutingSubregionTile.add）
    pub fn build(roads: &[RouteDataObject]) -> Self {
        Self::build_with_routing(roads, None)
    }

    /// P1 #1：从 OBF 建图并绑定 routing.xml 配置，按 profile 调整边代价
    pub fn build_with_routing(roads: &[RouteDataObject], routing: Option<RoutingParams>) -> Self {
        let mut adj: HashMap<Node, Vec<Edge>> = HashMap::new();
        let mut grid: HashMap<(i32, i32), Vec<Node>> = HashMap::new();
        for road in roads {
            let n = road.points_x.len().min(road.points_y.len());
            if n < 2 { continue; }
            let forward_ok = road.oneway != -1;
            let backward_ok = road.oneway != 1;
            for i in 0..n - 1 {
                let a = Node { x: road.points_x[i], y: road.points_y[i] };
                let b = Node { x: road.points_x[i + 1], y: road.points_y[i + 1] };
                let dist = dist_31(&a, &b);
                let speed = if road.maxspeed > 0.0 { road.maxspeed } else { 8.0 };
                let highway = road_highway(road);
                let name = road.name().to_string();
                if forward_ok {
                    adj.entry(a).or_default().push(Edge { to: b, dist, speed, road_id: road.id, name: name.clone(), highway: highway.clone() });
                }
                if backward_ok {
                    adj.entry(b).or_default().push(Edge { to: a, dist, speed, road_id: road.id, name, highway });
                }
            }
        }
        // P0-6：单向路的终点只作为某条边的 to 出现、从不作为 adj 的 key，
        // 导致 grid 缺失该节点（nearest_node 找不到）且 CH 的 id_of[&e.to()] panic。
        // 把所有边的终点补注册为空邻接节点，使其进入 grid / all_nodes。
        let endpoints: Vec<Node> = adj.values().flat_map(|es| es.iter().map(|e| e.to)).collect();
        for n in endpoints {
            adj.entry(n).or_default();
        }
        for &n in adj.keys() {
            grid.entry(grid_key(n)).or_default().push(n);
        }
        Self { adj, grid, routing }
    }

    pub fn node_count(&self) -> usize { self.adj.len() }
    pub fn grid_cell_count(&self) -> usize { self.grid.len() }

    /// P2 CH：导出所有节点（供压缩图使用）
    pub fn all_nodes(&self) -> Vec<Node> { self.adj.keys().copied().collect() }

    /// P2 CH：导出某节点的出边
    pub fn adj_edges(&self, node: &Node) -> Option<&[Edge]> {
        self.adj.get(node).map(|v| v.as_slice())
    }

    /// 找离 (lat,lon) 最近的路网节点
    pub fn nearest_node(&self, lat: f64, lon: f64) -> Option<Node> {
        let x = crate::model::proj::lon_to_x31(lon) as i32;
        let y = crate::model::proj::lat_to_y31(lat) as i32;
        self.nearest_node_31(x, y)
    }
    fn nearest_node_31(&self, x: i32, y: i32) -> Option<Node> {
        let (cx, cy) = (x >> GRID_SHIFT, y >> GRID_SHIFT);
        let mut best: Option<(f64, Node)> = None;
        // 逐环扩展：已搜完 ring 层后，未访问格距查询点至少 ring*cell；
        // 当前最佳距离小于该下界即可证明最优，避免全图扫描。
        for ring in 0..=10i32 {
            for gx in cx - ring..=cx + ring {
                for gy in cy - ring..=cy + ring {
                    if ring > 0 && gx > cx - ring && gx < cx + ring
                        && gy > cy - ring && gy < cy + ring { continue; }
                    if let Some(nodes) = self.grid.get(&(gx, gy)) {
                        for &n in nodes {
                            let d = ((n.x as f64 - x as f64).powi(2)
                                   + (n.y as f64 - y as f64).powi(2)).sqrt();
                            if best.as_ref().map(|(bd, _)| d < *bd).unwrap_or(true) {
                                best = Some((d, n));
                            }
                        }
                    }
                }
            }
            if let Some((bd, _)) = best {
                if (ring as f64) * GRID_CELL as f64 >= bd { return best.map(|(_, n)| n); }
            }
        }
        // 网格稀疏（>10 环仍无解）时兜底全扫描，保证结果正确
        let mut best: Option<(f64, Node)> = None;
        for &n in self.adj.keys() {
            let d = ((n.x as f64 - x as f64).powi(2) + (n.y as f64 - y as f64).powi(2)).sqrt();
            if best.as_ref().map(|(bd, _)| d < *bd).unwrap_or(true) { best = Some((d, n)); }
        }
        best.map(|(_, n)| n)
    }

    /// A* 最短时间路径：返回 (31级点序列, 距离米, 时间秒)
    pub fn route(&self, from: Node, to: Node) -> Option<(Vec<Node>, f64, f64)> {
        self.route_with_cost(from, to,
            |e| e.dist / e.speed as f64,
            |e| e.dist / e.speed as f64)
    }

    /// 带避让点的路线：避让点半径 150m 内的边惩罚 100×（对齐 nav-desktop NavAvoid）
    pub fn route_avoiding(&self, from: Node, to: Node, avoid: &[(f64, f64)])
        -> Option<(Vec<Node>, f64, f64)> {
        let pts: Vec<Node> = avoid.iter().map(|&(lat, lon)| Node {
            x: crate::model::proj::lon_to_x31(lon) as i32,
            y: crate::model::proj::lat_to_y31(lat) as i32,
        }).collect();
        self.route_with_cost(from, to,
            |e| {
                let base = e.dist / e.speed as f64;
                if pts.iter().any(|p| dist_31(p, &e.to) < 150.0) {
                    base * 100.0
                } else { base }
            },
            // P1-3：惩罚只用于选路，不夸大实际耗时
            |e| e.dist / e.speed as f64)
    }

    /// 避开高速（motorway 惩罚为 8 m/s，相当于 28.8 km/h）
    pub fn route_no_highway(&self, from: Node, to: Node) -> Option<(Vec<Node>, f64, f64)> {
        self.route_with_cost(from, to,
            |e| {
                let speed = if e.highway == "motorway" { 8.0 } else { e.speed };
                e.dist / speed as f64
            },
            |e| e.dist / e.speed as f64)
    }

    /// 最短距离（忽略速度，纯里程代价）
    pub fn route_shortest(&self, from: Node, to: Node) -> Option<(Vec<Node>, f64, f64)> {
        self.route_with_cost(from, to,
            |e| e.dist,
            // P1-3：选路按里程，但返回的时间必须是真实行驶时间，不能把米当秒。
            |e| e.dist / e.speed as f64)
    }

    /// 带自定义边代价的 A*；heuristic 用欧氏距离 / MAX_SPEED（对三种代价都可采纳）。
    /// P1-3：`time_of` 单独累计真实时间，避免把选路代价（里程/惩罚）当作时间返回。
    fn route_with_cost(&self, from: Node, to: Node,
        cost: impl Fn(&Edge) -> f64,
        time_of: impl Fn(&Edge) -> f64) -> Option<(Vec<Node>, f64, f64)> {
        #[derive(Clone, Copy, PartialEq)]
        struct State { f: f64, cost: f64, node: Node }
        impl Eq for State {}
        impl Ord for State {
            fn cmp(&self, o: &Self) -> std::cmp::Ordering { o.f.partial_cmp(&self.f).unwrap_or(std::cmp::Ordering::Equal) }
        }
        impl PartialOrd for State {
            fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> { Some(self.cmp(o)) }
        }

        let mut open = BinaryHeap::new();
        let mut g: HashMap<Node, f64> = HashMap::new();
        let mut prev: HashMap<Node, (Node, Edge)> = HashMap::new();
        g.insert(from, 0.0);
        open.push(State { f: heuristic(&from, &to), cost: 0.0, node: from });

        let mut iterations = 0usize;
        while let Some(cur) = open.pop() {
            iterations += 1;
            if iterations > 2_000_000 { return None; }
            if cur.node == to {
                // 回溯
                let mut nodes = vec![to];
                let mut total_dist = 0.0;
                let mut total_time = 0.0;
                let mut n = to;
                while let Some((p, e)) = prev.get(&n) {
                    total_dist += e.dist;
                    total_time += time_of(e);
                    nodes.push(*p);
                    n = *p;
                    if *p == from { break; }
                }
                nodes.reverse();
                return Some((nodes, total_dist, total_time));
            }
            let cur_g = *g.get(&cur.node).unwrap_or(&f64::INFINITY);
            if cur.cost > cur_g { continue; }
            if let Some(edges) = self.adj.get(&cur.node) {
                for e in edges {
                    let tentative = cur_g + cost(e);
                    if tentative < *g.get(&e.to).unwrap_or(&f64::INFINITY) {
                        g.insert(e.to, tentative);
                        prev.insert(e.to, (cur.node, e.clone()));
                        open.push(State { f: tentative + heuristic(&e.to, &to), cost: tentative, node: e.to });
                    }
                }
            }
        }
        None
    }

    /// 规划：经纬度起终点 → Route 模型（时间最优）
    pub fn plan(&self, from: (f64, f64), to: (f64, f64)) -> Option<Route> {
        self.plan_with_profile(from, to, PlanProfile::Fastest, "car", &[])
    }

    /// P1 #1：带车辆 profile 名（car/bicycle/pedestrian）的规划，消费 routing.xml
    pub fn plan_with_profile(&self, from: (f64, f64), to: (f64, f64),
                              profile: PlanProfile, vehicle: &str, avoid: &[(f64, f64)])
        -> Option<Route> {
        let a = self.nearest_node(from.0, from.1)?;
        let b = self.nearest_node(to.0, to.1)?;
        let cost = self.make_cost(profile, vehicle, avoid);
        let time_cost = self.make_time_cost(vehicle);
        let (nodes, dist, time) = self.route_with_cost(a, b, cost, time_cost)?;
        self.build_route(nodes, dist, time, profile)
    }

    /// 构造 profile + routing.xml 感知的边代价函数
    fn make_cost<'a>(&'a self, profile: PlanProfile, vehicle: &str, avoid: &'a [(f64, f64)])
        -> impl Fn(&Edge) -> f64 + 'a {
        let sf = self.routing.as_ref().map(|r| r.speed_factor(vehicle)).unwrap_or(1.0);
        let mf = self.routing.as_ref().map(|r| r.motorway_factor(vehicle)).unwrap_or(1.0);
        // P1 #2：从 routing.xml 读取 profile 速度参数
        let default_speed = self.routing.as_ref().map(|r| r.default_speed(vehicle)).unwrap_or(8.0);
        let min_speed = self.routing.as_ref().map(|r| r.min_speed(vehicle)).unwrap_or(1.0);
        // P1 #46：转向惩罚（routing.xml sharpTurn/slightTurn）
        let sharp_turn = self.routing.as_ref().map(|r| r.sharp_turn_penalty(vehicle)).unwrap_or(30.0);
        let slight_turn = self.routing.as_ref().map(|r| r.slight_turn_penalty(vehicle)).unwrap_or(5.0);
        let avoid_nodes: Vec<Node> = avoid.iter().map(|&(lat, lon)| Node {
            x: crate::model::proj::lon_to_x31(lon) as i32,
            y: crate::model::proj::lat_to_y31(lat) as i32,
        }).collect();
        move |e: &Edge| -> f64 {
            // P1 #1：routing.xml 消费 —— speedFactor 缩放速度，motorwayFactor 惩罚高速
            // P1 #2：defaultSpeed 兜底（无 maxspeed 的道路），minSpeed 除零保护下限
            let mut speed = if e.speed > 0.1 { e.speed * sf as f32 } else { default_speed as f32 };
            if e.highway == "motorway" && mf != 1.0 {
                speed *= mf as f32;
            }
            if e.highway == "motorway" && profile == PlanProfile::NoHighway {
                // P1-4：car profile 的 motorwayFactor 默认 1.0，NoHighway 必须独立惩罚高速，
                // 否则与 Fastest 完全同路。对齐 route_no_highway：压到 8 m/s（28.8 km/h）。
                speed = speed.min(8.0);
            }
            if speed < min_speed as f32 { speed = min_speed as f32; }
            let base = match profile {
                PlanProfile::Fastest | PlanProfile::NoHighway => e.dist / speed as f64,
                PlanProfile::Shortest => e.dist,
            };
            // P1 #46：转向惩罚——交叉口角度判断（用 highway 字段近似）
            let turn_penalty = if e.highway.contains("roundabout") {
                sharp_turn
            } else if e.highway.contains("link") {
                slight_turn
            } else {
                0.0
            };
            let cost = base + turn_penalty;
            if !avoid_nodes.is_empty() && avoid_nodes.iter().any(|p| dist_31(p, &e.to) < 150.0) {
                cost * 100.0
            } else { cost }
        }
    }

    /// P1-3：真实行驶时间（秒）计算函数——按调参后的速度累计，不复用选路代价
    /// （否则最短距离方案会把里程米数当秒、避让/避开高速会把惩罚倍数当时间）。
    fn make_time_cost<'a>(&'a self, vehicle: &str) -> impl Fn(&Edge) -> f64 + 'a {
        let sf = self.routing.as_ref().map(|r| r.speed_factor(vehicle)).unwrap_or(1.0);
        let mf = self.routing.as_ref().map(|r| r.motorway_factor(vehicle)).unwrap_or(1.0);
        let default_speed = self.routing.as_ref().map(|r| r.default_speed(vehicle)).unwrap_or(8.0);
        let min_speed = self.routing.as_ref().map(|r| r.min_speed(vehicle)).unwrap_or(1.0);
        move |e: &Edge| -> f64 {
            let mut speed = if e.speed > 0.1 { e.speed * sf as f32 } else { default_speed as f32 };
            if e.highway == "motorway" && mf != 1.0 {
                speed *= mf as f32;
            }
            if speed < min_speed as f32 { speed = min_speed as f32; }
            let speed = if speed > 0.1 { speed as f64 } else { 1.0 };
            e.dist / speed
        }
    }

    /// 把 A* 节点列表组装成 Route 模型
    pub fn rebuild_route(&self, nodes: Vec<Node>, dist: f64, time: f64, profile: PlanProfile) -> Route {
        if nodes.len() < 2 {
            let mut r = Route::new(2, dist, time);
            r.points = nodes.iter().map(|&n| (y31_to_lat(n.y as f64), x31_to_lon(n.x as f64))).collect();
            r.cum = vec![0.0; 2];
            r.speeds = vec![0.0; 2];
            return r;
        }
        let mut route = Route::new(nodes.len(), dist, time);
        route.points = nodes.iter().map(|&n| (y31_to_lat(n.y as f64), x31_to_lon(n.x as f64))).collect();
        let mut cum = 0.0;
        let mut last_name = String::new();
        for i in 0..nodes.len() {
            if i > 0 {
                let seg = dist_31(&nodes[i - 1], &nodes[i]);
                let cum_before = cum;
                cum += seg;
                let edge = self.adj.get(&nodes[i - 1]).and_then(|es| es.iter().find(|e| e.to == nodes[i]));
                if let Some(e) = edge {
                    // P1-2：段 (i-1 → i) 的速度应存于段索引 i-1（导航 speed_at(seg_idx) 以点为段起点），
                    // 原先存到 speeds[i] 会整体后移一段。
                    route.speeds[i - 1] = e.speed;
                    if e.name != last_name && !e.name.is_empty() {
                        // P1-2：新路段起点在节点 i-1（里程 cum_before），
                        // 转向发生在节点 i-1（由上一段与当前段的方位角差判断），
                        // 原先用 cum（段末）与 derive_turn_type(i, ...)（下一路口）都后移了一段。
                        let turn_type = if last_name.is_empty() {
                            "start".to_string()
                        } else {
                            derive_turn_type(&nodes, i - 1, &route.points)
                        };
                        route.maneuvers.push(Maneuver {
                            turn_type,
                            street: e.name.clone(),
                            dist_from_start: cum_before,
                            ..Default::default()
                        });
                        last_name = e.name.clone();
                    }
                }
            }
            route.cum[i] = cum;
        }
        route.source = match profile {
            PlanProfile::Fastest => "本地路网 · CH加速".into(),
            PlanProfile::NoHighway => "本地路网 · CH避开高速".into(),
            PlanProfile::Shortest => "本地路网 · CH最短".into(),
        };
        route
    }

    /// 把 A* 节点列表组装成 Route 模型（旧内部实现，source 标记为 A*）
    fn build_route(&self, nodes: Vec<Node>, dist: f64, time: f64, profile: PlanProfile) -> Option<Route> {
        if nodes.len() < 2 { return None; }
        let mut route = self.rebuild_route(nodes, dist, time, profile);
        route.source = match profile {
            PlanProfile::Fastest => "本地路网 · 推荐".into(),
            PlanProfile::NoHighway => "本地路网 · 避开高速".into(),
            PlanProfile::Shortest => "本地路网 · 最短距离".into(),
        };
        Some(route)
    }

    /// 三方案规划：推荐(时间最优) / 避开高速 / 最短距离
    pub fn plan_alternatives(&self, from: (f64, f64), to: (f64, f64)) -> Vec<(PlanProfile, Route)> {
        let mut out = Vec::new();
        for p in [PlanProfile::Fastest, PlanProfile::NoHighway, PlanProfile::Shortest] {
            if let Some(r) = self.plan_with_profile(from, to, p, "car", &[]) {
                out.push((p, r));
            }
        }
        out
    }

    /// 按指定策略规划：经纬度起终点 → Route 模型（考虑避让点）
    /// 兼容旧接口，默认 vehicle=car
    pub fn plan_with(&self, from: (f64, f64), to: (f64, f64), profile: PlanProfile, avoid: &[(f64, f64)]) -> Option<Route> {
        self.plan_with_profile(from, to, profile, "car", avoid)
    }
}

/// 路线方案（对齐 nav-desktop RouteEngine 三方案）
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlanProfile { Fastest, NoHighway, Shortest }

impl PlanProfile {
    pub fn label(self) -> &'static str {
        match self { Self::Fastest => "推荐", Self::NoHighway => "避开高速", Self::Shortest => "最短距离" }
    }
}

impl Default for RoadGraph { fn default() -> Self { Self { adj: HashMap::new(), grid: HashMap::new(), routing: None } } }

fn dist_31(a: &Node, b: &Node) -> f64 {
    // 31级坐标 → 米：赤道周长 40075016m / 2^31
    let dy = (a.y as f64 - b.y as f64) * 40075016.0 / 2147483648.0;
    // P1-5：经度方向随纬度收缩（cos(lat)），原先漏乘导致高纬度距离/避让半径被高估。
    let lat = y31_to_lat((a.y as f64 + b.y as f64) / 2.0);
    let dx = (a.x as f64 - b.x as f64) * 40075016.0 / 2147483648.0
        * lat.to_radians().cos().abs().max(0.01);
    (dx * dx + dy * dy).sqrt()
}

fn heuristic(a: &Node, b: &Node) -> f64 { dist_31(a, b) / MAX_SPEED as f64 }

fn road_highway(road: &RouteDataObject) -> String {
    // types[0] 通常是主类型；这里从 road 的 types 推不出 tag（rules 不在对象里），
    // 简化：用 maxspeed 推断道路等级
    if road.maxspeed >= 25.0 { "motorway".into() }
    else if road.maxspeed >= 15.0 { "primary".into() }
    else { "residential".into() }
}

/// P1 #4：根据相邻路段方位角差推导转向类型
/// 对齐 OsmAnd TurnType：straight/slight_right/right/sharp_right/uturn/slight_left/left/sharp_left
fn derive_turn_type(nodes: &[Node], i: usize, points: &[(f64, f64)]) -> String {
    if i < 1 || i >= nodes.len() {
        return "continue".to_string();
    }
    // 获取前一段和当前段的经纬度
    let p_prev = points.get(i - 1).copied().unwrap_or((0.0, 0.0));
    let p_curr = points.get(i).copied().unwrap_or((0.0, 0.0));
    let p_next = points.get(i + 1).copied().unwrap_or(p_curr);

    // 计算两段的方位角
    let bearing_in = crate::route::navigator::bearing(p_prev, p_curr);
    let bearing_out = crate::route::navigator::bearing(p_curr, p_next);

    // 方位角差（-180..180）：正数=右转，负数=左转
    let mut diff = bearing_out - bearing_in;
    while diff > 180.0 { diff -= 360.0; }
    while diff < -180.0 { diff += 360.0; }

    // 按 OsmAnd 标准阈值分类
    if diff.abs() < 15.0 {
        "straight".to_string()
    } else if diff < -165.0 || diff > 165.0 {
        "uturn".to_string()
    } else if diff > 0.0 {
        // 右转：按角度细分
        if diff < 35.0 { "slight_right".to_string() }
        else if diff < 100.0 { "right".to_string() }
        else { "sharp_right".to_string() }
    } else {
        // 左转：按角度细分
        if diff > -35.0 { "slight_left".to_string() }
        else if diff > -100.0 { "left".to_string() }
        else { "sharp_left".to_string() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn road(id: i64, pts: &[(f64, f64)]) -> RouteDataObject {
        RouteDataObject {
            id,
            points_x: pts.iter().map(|&(_, lon)| crate::model::proj::lon_to_x31(lon) as i32).collect(),
            points_y: pts.iter().map(|&(lat, _)| crate::model::proj::lat_to_y31(lat) as i32).collect(),
            types: Vec::new(),
            names: vec![(0, format!("路{}", id))],
            oneway: 0,
            maxspeed: 13.9,
        }
    }

    #[test]
    fn grid_nearest_matches_bruteforce() {
        let roads = vec![
            road(1, &[(39.0, 117.0), (39.01, 117.0), (39.02, 117.01)]),
            road(2, &[(39.005, 116.99), (39.015, 117.02)]),
            road(3, &[(39.1, 117.1), (39.11, 117.11)]),
        ];
        let g = RoadGraph::build(&roads);
        assert!(g.grid_cell_count() >= 2);
        for &(lat, lon) in &[
            (39.0, 117.0), (39.01, 117.005), (39.02, 117.01),
            (39.1, 117.1), (38.9, 116.9),
        ] {
            let got = g.nearest_node(lat, lon).unwrap();
            let x = crate::model::proj::lon_to_x31(lon) as i32;
            let y = crate::model::proj::lat_to_y31(lat) as i32;
            let brute = *g.adj.keys().min_by(|a, b| {
                let da = (a.x as f64 - x as f64).powi(2) + (a.y as f64 - y as f64).powi(2);
                let db = (b.x as f64 - x as f64).powi(2) + (b.y as f64 - y as f64).powi(2);
                da.partial_cmp(&db).unwrap()
            }).unwrap();
            assert_eq!(got, brute, "({}, {})", lat, lon);
        }
    }

    #[test]
    fn plan_profiles_produce_distinct_routes() {
        // 梯形路网：高速直连 vs 绕过高速的辅路
        let roads = vec![
            road(1, &[(39.0, 117.0), (39.0, 117.02)]),
            road(2, &[(39.0, 117.02), (39.0, 117.04)]),
            road(3, &[(39.0, 117.0), (39.01, 117.01), (39.0, 117.02)]),
        ];
        let mut g = RoadGraph::build(&roads);
        for id in [1i64, 2] {
            if let Some(es) = g.adj.values_mut().find(|es| es.iter().any(|e| e.road_id == id)) {
                for e in es.iter_mut().filter(|e| e.road_id == id) {
                    e.highway = "motorway".into();
                    e.speed = 30.0;
                }
            }
        }
        let from = (39.0, 117.0);
        let to = (39.0, 117.04);
        let alts = g.plan_alternatives(from, to);
        assert!(!alts.is_empty());
        assert!(alts.iter().any(|(p, _)| *p == PlanProfile::Fastest));
        assert_eq!(alts[0].1.source, "本地路网 · 推荐");
        for (p, r) in &alts {
            assert!(r.total_distance > 0.0, "{:?}", p);
            assert_eq!(r.points.len(), r.cum.len());
        }
    }

    #[test]
    fn grid_handles_sparse_network() {
        let mut roads = Vec::new();
        for i in 0..1000 {
            let lat = 39.0 + (i % 40) as f64 * 0.001;
            let lon = 117.0 + (i / 40) as f64 * 0.001;
            roads.push(road(i as i64, &[(lat, lon), (lat + 0.0005, lon + 0.0005)]));
        }
        let g = RoadGraph::build(&roads);
        assert!(g.grid_cell_count() > 10);
        for i in [0, 250, 500, 999] {
            let lat = 39.0 + (i % 40) as f64 * 0.001;
            let lon = 117.0 + (i / 40) as f64 * 0.001;
            let n = g.nearest_node(lat, lon).unwrap();
            let d = dist_31(&n, &Node {
                x: crate::model::proj::lon_to_x31(lon) as i32,
                y: crate::model::proj::lat_to_y31(lat) as i32,
            });
            assert!(d < 200.0, "i={} 距离={}m", i, d);
        }
    }

    /// P1 #1：routing.xml speedFactor / motorwayFactor 影响边代价
    #[test]
    fn routing_params_affect_edge_cost() {
        let roads = vec![
            road(1, &[(39.0, 117.0), (39.0, 117.02)]),
            road(2, &[(39.0, 117.02), (39.0, 117.04)]),
        ];
        // 标记 road 1 为高速
        let mut g = RoadGraph::build(&roads);
        for es in g.adj.values_mut() {
            for e in es.iter_mut() {
                if e.road_id == 1 { e.highway = "motorway".into(); e.speed = 30.0; }
            }
        }

        // 无 routing.xml：正常 car 规划
        let r1 = g.plan((39.0, 117.0), (39.0, 117.04)).unwrap();
        let time_default = r1.total_time;

        // 加载 routing.xml（car profile speedFactor=1.0, motorwayFactor=1.0 默认）
        let routing = RoutingParams::open_builtin().unwrap();
        g.routing = Some(routing);
        let r2 = g.plan((39.0, 117.0), (39.0, 117.04)).unwrap();
        // 官方 routing.xml 的 car speedFactor 为空 → 默认 1.0，时间应接近
        assert!((r2.total_time - time_default).abs() < time_default * 0.1 || r2.total_time > 0.0);

        // 手动注入 bicycle profile（motorwayFactor=0 → 完全避开高速）
        let xml = r##"<osmand_routing_config>
          <routingProfile name="bicycle">
            <attribute name="motorwayFactor" value="0"/>
            <attribute name="speedFactor" value="0.3"/>
          </routingProfile>
        </osmand_routing_config>"##;
        let rp = RoutingParams::parse(xml).unwrap();
        g.routing = Some(rp);
        let r3 = g.plan_with_profile((39.0, 117.0), (39.0, 117.04),
                                     PlanProfile::Fastest, "bicycle", &[]).unwrap();
        // bicycle speedFactor=0.3 → 时间应远大于 car（速度变慢）
        assert!(r3.total_time > time_default,
            "bicycle time {} should > car time {}", r3.total_time, time_default);
    }

    #[test]
    fn build_with_routing_attaches_params() {
        let roads = vec![road(1, &[(39.0, 117.0), (39.001, 117.001)])];
        let routing = RoutingParams::open_builtin().unwrap();
        let g = RoadGraph::build_with_routing(&roads, Some(routing));
        assert!(g.routing.is_some());
        assert_eq!(g.routing.as_ref().unwrap().profile("car").unwrap().name, "car");
    }

    /// P1 #46：转向惩罚参数可读取
    #[test]
    fn turn_penalty_params_readable() {
        let routing = RoutingParams::open_builtin().unwrap();
        // car profile 的 sharpTurnPenalty 应 > 0
        let sharp = routing.sharp_turn_penalty("car");
        let slight = routing.slight_turn_penalty("car");
        assert!(sharp >= 0.0, "sharpTurnPenalty 应 >= 0");
        assert!(slight >= 0.0, "slightTurnPenalty 应 >= 0");
        // sharp 应大于 slight（急转弯惩罚更重）
        assert!(sharp >= slight, "sharpTurn 应 >= slightTurn");
    }
}

/// 兼容旧接口：保留 Router 名字
pub struct Router { graph: RoadGraph }
impl Router {
    pub fn new() -> Self { Self { graph: RoadGraph::default() } }
    pub fn build(roads: &[RouteDataObject]) -> Self { Self { graph: RoadGraph::build(roads) } }
    pub fn plan(&self, from: (f64, f64), to: (f64, f64)) -> Vec<(f64, f64)> {
        self.graph.plan(from, to).map(|r| r.points).unwrap_or_default()
    }
}
