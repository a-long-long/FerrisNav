// 公交/地铁路线规划（对齐 nav-desktop route/TransitPlanner.java）
// 在 OBF TransitIndex 上构建「站点×线路」图：同线路相邻站 RUN、同站换乘 TRANSFER，
// Dijkstra 求最短耗时，输出逐段明细（线路名 / 上下车站 / 时间）。
//  realism 有限：无班次表，按 travel_time 或站间 2 分钟估算；无实时数据。

use crate::map::obf_transport::{TransitIndex, TransitRoute};
use std::collections::{BinaryHeap, HashMap};

#[derive(Clone, Debug)]
pub struct TransitLeg {
    pub route: String,
    pub from_stop: String,
    pub to_stop: String,
    pub from_lat: f64, pub from_lon: f64,
    pub to_lat: f64, pub to_lon: f64,
    pub time_sec: f64,
    pub transfer: bool,
}

#[derive(Clone, Debug, Default)]
pub struct TransitPlan {
    pub legs: Vec<TransitLeg>,
    pub walk_from_m: f64,
    pub walk_to_m: f64,
    pub total_time_sec: f64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
struct Node { stop: i64, route: i64 }

#[derive(Clone)]
struct Edge { to: Node, cost: f64, leg: TransitLeg }

/// 按 OsmAnd route_type 推断发车间隔（秒）：地铁/火车 5min，公交 10min，渡轮 20min
pub fn headway_sec(route_type: &str) -> f64 {
    match route_type {
        "1" | "2" => 300.0,  // 地铁/轻轨
        "3" => 420.0,        // 火车
        "7" => 1200.0,       // 渡轮
        "0" | "4" | "5" | "6" => 600.0, // 公交/长途/电车
        _ => 600.0,
    }
}

/// 站间默认耗时（秒）：轨道 2min，公交 3min，无 travel_time 时使用
fn default_stop_time(route_type: &str) -> f64 {
    match route_type { "1" | "2" | "3" => 120.0, "7" => 600.0, _ => 180.0 }
}

fn haversine(a: (f64, f64), b: (f64, f64)) -> f64 {
    let r = 6371000.0;
    let p1 = a.0.to_radians(); let p2 = b.0.to_radians();
    let dp = p2 - p1; let dl = (b.1 - a.1).to_radians();
    let h = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
    2.0 * r * h.sqrt().asin()
}

/// 规划公交行程（带可选 GTFS 静态时刻表）：起点/终点 500m 内站点可上下车
pub fn plan(index: &TransitIndex, from: (f64, f64), to: (f64, f64), max_walk_m: f64) -> Option<TransitPlan> {
    plan_with_gtfs(index, from, to, max_walk_m, None)
}

/// 有 GTFS 时按最近一班真实发车时间估算候车（替换固定发车间隔）
pub fn plan_with_gtfs(index: &TransitIndex, from: (f64, f64), to: (f64, f64),
                      max_walk_m: f64, gtfs: Option<&super::gtfs::Gtfs>) -> Option<TransitPlan> {
    if index.routes.is_empty() { return None; }

    // 站点坐标表
    let mut stop_pos: HashMap<i64, (f64, f64, String)> = HashMap::new();
    for s in &index.stops {
        stop_pos.insert(s.id, (s.lat, s.lon, s.name.clone()));
    }
    for r in &index.routes {
        for s in &r.stops {
            stop_pos.entry(s.id).or_insert((s.lat, s.lon, s.name.clone()));
        }
    }

    // 构图：同线路相邻站 + 同站换乘
    let mut adj: HashMap<Node, Vec<Edge>> = HashMap::new();
    for r in &index.routes {
        for pair in r.stops.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            let time = if b.travel_time > 0 { b.travel_time as f64 } else { default_stop_time(&r.route_type) };
            let leg = TransitLeg {
                route: route_label(r), from_stop: a.name.clone(), to_stop: b.name.clone(),
                from_lat: a.lat, from_lon: a.lon, to_lat: b.lat, to_lon: b.lon,
                time_sec: time, transfer: false,
            };
            adj.entry(Node { stop: a.id, route: r.id }).or_default().push(Edge {
                to: Node { stop: b.id, route: r.id }, cost: time, leg: leg.clone(),
            });
            adj.entry(Node { stop: b.id, route: r.id }).or_default().push(Edge {
                to: Node { stop: a.id, route: r.id }, cost: time, leg,
            });
        }
    }
    // 同站换乘：5 分钟
    let by_stop: HashMap<i64, Vec<i64>> = {
        let mut m: HashMap<i64, Vec<i64>> = HashMap::new();
        for r in &index.routes {
            for s in &r.stops { m.entry(s.id).or_default().push(r.id); }
        }
        m
    };
    for (&stop, routes) in &by_stop {
        for &ra in routes {
            for &rb in routes {
                if ra == rb { continue; }
                let p = stop_pos.get(&stop).cloned().unwrap_or_default();
                let leg = TransitLeg {
                    route: "换乘".into(), from_stop: p.2.clone(), to_stop: p.2.clone(),
                    from_lat: p.0, from_lon: p.1, to_lat: p.0, to_lon: p.1,
                    time_sec: 300.0, transfer: true,
                };
                adj.entry(Node { stop, route: ra }).or_default().push(Edge {
                    to: Node { stop, route: rb }, cost: 300.0, leg,
                });
            }
        }
    }

    // 起点/终点附近站点
    let starts: Vec<(Node, f64)> = by_stop.iter().filter_map(|(&stop, routes)| {
        let p = stop_pos.get(&stop)?;
        let d = haversine(from, (p.0, p.1));
        if d > max_walk_m { return None; }
        Some(routes.iter().map(|&r| (Node { stop, route: r }, d)).collect::<Vec<_>>())
    }).flatten().collect();
    let goals: HashMap<Node, f64> = by_stop.iter().filter_map(|(&stop, routes)| {
        let p = stop_pos.get(&stop)?;
        let d = haversine(to, (p.0, p.1));
        if d > max_walk_m { return None; }
        Some(routes.iter().map(|&r| (Node { stop, route: r }, d)).collect::<Vec<_>>())
    }).flatten().collect();
    if starts.is_empty() || goals.is_empty() { return None; }

    // Dijkstra
    #[derive(Clone, Copy, PartialEq)]
    struct St { cost: f64, node: Node }
    impl Eq for St {}
    impl Ord for St { fn cmp(&self, o: &Self) -> std::cmp::Ordering { o.cost.partial_cmp(&self.cost).unwrap_or(std::cmp::Ordering::Equal) } }
    impl PartialOrd for St { fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> { Some(self.cmp(o)) } }

    let mut open = BinaryHeap::new();
    let mut dist: HashMap<Node, f64> = HashMap::new();
    let mut prev: HashMap<Node, (Node, Edge)> = HashMap::new();
    // 线路类型 → 发车间隔表（用于起点候车估算）
    let headways: HashMap<i64, f64> = index.routes.iter()
        .map(|r| (r.id, headway_sec(&r.route_type))).collect();
    // 当前时刻（秒，本地时区按 UTC+8 简化；GTFS 表按日重复）
    let now_sec = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default().as_secs() % 86400;
    // 当天日期 YYYYMMDD（UTC+8 简化）
    let today_yyyymmdd = today_yyyymmdd();
    for (n, d) in &starts {
        // 优先 GTFS 实际班次：站点经纬度匹配最近 stop（150m 内），查下一班发车
        let gtfs_wait = gtfs.and_then(|g| {
            let p = stop_pos.get(&n.stop)?;
            let id = g.stop_pos.iter()
                .filter(|(_, &(lat, lon))| haversine((p.0, p.1), (lat, lon)) <= 150.0)
                .min_by(|a, b| haversine((p.0, p.1), *a.1).partial_cmp(&haversine((p.0, p.1), *b.1)).unwrap())
                .map(|(id, _)| id.as_str())?;
            g.next_departure_on(id, now_sec as i32, Some(&today_yyyymmdd)).map(|(w, _, _)| w as f64)
        });
        let wait = gtfs_wait.unwrap_or_else(|| headways.get(&n.route).copied().unwrap_or(600.0) * 0.5);
        let cost = d / 1.3 + wait; // 步行 1.3 m/s + 候车
        if cost < *dist.get(n).unwrap_or(&f64::INFINITY) {
            dist.insert(*n, cost);
            open.push(St { cost, node: *n });
        }
    }
    let mut best_goal: Option<(Node, f64)> = None;
    while let Some(cur) = open.pop() {
        if cur.cost > *dist.get(&cur.node).unwrap_or(&f64::INFINITY) { continue; }
        if let Some(&walk) = goals.get(&cur.node) {
            let total = cur.cost + walk / 1.3;
            if best_goal.map(|(_, b)| total < b).unwrap_or(true) { best_goal = Some((cur.node, total)); }
        }
        if let Some(edges) = adj.get(&cur.node) {
            for e in edges {
                let nd = cur.cost + e.cost;
                if nd < *dist.get(&e.to).unwrap_or(&f64::INFINITY) {
                    dist.insert(e.to, nd);
                    prev.insert(e.to, (cur.node, e.clone()));
                    open.push(St { cost: nd, node: e.to });
                }
            }
        }
    }
    let (mut node, total) = best_goal?;
    let walk_from_m = starts.iter().find(|(n, _)| *n == node).map(|(_, d)| *d).unwrap_or(0.0);
    // 回溯逐段
    let mut legs = Vec::new();
    let mut guard = 0usize;
    while let Some((p, e)) = prev.get(&node) {
        legs.push(e.leg.clone());
        node = *p;
        guard += 1;
        if guard > 500 { break; }
    }
    legs.reverse();
    if legs.is_empty() { return None; }
    Some(TransitPlan {
        legs, walk_from_m, walk_to_m: *goals.get(&node).unwrap_or(&0.0),
        total_time_sec: total,
    })
}

fn route_label(r: &TransitRoute) -> String {
    if r.ref_no.is_empty() { r.name.clone() } else { format!("{} {}", r.ref_no, r.name) }
}

/// 当天日期 YYYYMMDD（UTC+8 简化）
fn today_yyyymmdd() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    // UTC+8
    let secs8 = secs + 8 * 3600;
    let days = (secs8 / 86400) as i64;
    let (y, m, d) = civil_from_days(days);
    format!("{:04}{:02}{:02}", y, m, d)
}

/// Unix 日数 → (year, month, day)（Howard Hinnant civil_from_days）
/// days=0 是 1970-01-01
fn civil_from_days(days: i64) -> (i32, i32, i32) {
    let z = days + 719468; // 1970-01-01 → Rata Die 偏移
    let era = (if z >= 0 { z } else { z - 146096 }) / 146097;
    let doe = (z - era * 146097) as i64; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = (doy - (153 * mp + 2) / 5 + 1) as i32; // [1, 31]
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as i32; // [1, 12]
    let y = (if m <= 2 { y + 1 } else { y }) as i32;
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::obf_transport::{TransitIndex, TransitRoute, TransitRouteStop};

    fn stop(id: i64, name: &str, lat: f64, lon: f64) -> TransitRouteStop {
        TransitRouteStop { id, name: name.into(), lat, lon, travel_time: 120 }
    }

    #[test]
    fn plans_single_route_trip() {
        let mut idx = TransitIndex::default();
        idx.routes.push(TransitRoute {
            id: 1, name: "1路".into(), ref_no: "1".into(), route_type: "bus".into(),
            stops: vec![stop(1, "A", 31.0, 121.0), stop(2, "B", 31.01, 121.0),
                        stop(3, "C", 31.02, 121.0)],
            ..Default::default()
        });
        let plan = plan(&idx, (31.0, 121.0), (31.02, 121.0), 500.0).unwrap();
        assert_eq!(plan.legs.len(), 2);
        assert!(plan.legs.iter().all(|l| !l.transfer));
        assert!(plan.total_time_sec > 0.0);
        assert_eq!(plan.legs[0].route, "1 1路");
    }

    #[test]
    fn headway_by_route_type() {
        assert_eq!(headway_sec("1"), 300.0);  // 地铁
        assert_eq!(headway_sec("7"), 1200.0); // 渡轮
        assert_eq!(headway_sec("bus"), 600.0);
        assert_eq!(default_stop_time("1"), 120.0);
        assert_eq!(default_stop_time("bus"), 180.0);
    }

    #[test]
    fn metro_wait_shorter_than_bus() {
        fn trip(rt: &str) -> f64 {
            let mut idx = TransitIndex::default();
            idx.routes.push(TransitRoute {
                id: 1, name: "T".into(), ref_no: String::new(), route_type: rt.into(),
                stops: vec![stop(1, "A", 31.0, 121.0), stop(2, "B", 31.01, 121.0)],
                ..Default::default()
            });
            plan(&idx, (31.0, 121.0), (31.01, 121.0), 500.0).unwrap().total_time_sec
        }
        assert!(trip("1") < trip("0"), "地铁候车应短于公交");
    }

    #[test]
    fn no_plan_when_out_of_walk_range() {
        let mut idx = TransitIndex::default();
        idx.routes.push(TransitRoute {
            id: 1, name: "1路".into(), stops: vec![stop(1, "A", 31.0, 121.0), stop(2, "B", 31.01, 121.0)],
            ..Default::default()
        });
        assert!(plan(&idx, (0.0, 0.0), (1.0, 1.0), 500.0).is_none());
    }

    #[test]
    fn civil_from_days_known_dates() {
        // 1970-01-01 = days 0
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        // 2000-01-01
        assert_eq!(civil_from_days(10957), (2000, 1, 1));
        // 2026-12-07
        assert_eq!(civil_from_days(20794), (2026, 12, 7));
    }

    #[test]
    fn today_yyyymmdd_format() {
        let s = today_yyyymmdd();
        assert_eq!(s.len(), 8);
        assert!(s.chars().all(|c| c.is_ascii_digit()));
    }
}
