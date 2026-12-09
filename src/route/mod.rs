// 路由模块: A* 算法
// 参考 skedaddle 的双向加权 A* + ALT 地标加速

pub mod astar;
pub mod ch;
pub mod navigator;
pub mod osrm;
pub mod online_engine;
pub mod gtfs;
pub mod routing_params;
pub mod transit_planner;

/// 把一段路线追加到已有路线末尾（途经点分段规划拼接用）
pub fn append_leg(target: &mut crate::model::route::Route, leg: crate::model::route::Route) {
    let offset = target.cum.last().copied().unwrap_or(0.0);
    let skip = if target.points.last() == leg.points.first() { 1 } else { 0 };
    for (i, &p) in leg.points.iter().enumerate().skip(skip) {
        target.points.push(p);
        target.cum.push(offset + leg.cum.get(i).copied().unwrap_or(leg.cum.last().copied().unwrap_or(0.0)));
        target.speeds.push(leg.speeds.get(i).copied().unwrap_or(0.0));
    }
    for mut m in leg.maneuvers {
        m.dist_from_start += offset;
        target.maneuvers.push(m);
    }
    for mut a in leg.alarms {
        a.dist_from_start += offset;
        if a.end_dist_from_start >= 0.0 { a.end_dist_from_start += offset; }
        target.alarms.push(a);
    }
    if let Some(&p) = leg.points.first() { target.vias.push(p); }
    target.via_dist.push(offset);
    target.total_distance += leg.total_distance;
    target.total_time += leg.total_time;
}

pub use astar::{RoadGraph, Router};
pub use navigator::{update as navigator_update, apply_nearest, bearing, OFF_ROUTE_M, ARRIVE_M};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::route::{Maneuver, Route};

    #[test]
    fn append_leg_merges_points_and_shifts_distances() {
        let mut a = Route::new(2, 100.0, 10.0);
        a.points = vec![(0.0, 0.0), (0.1, 0.1)];
        a.cum = vec![0.0, 100.0];
        a.maneuvers.push(Maneuver { dist_from_start: 0.0, ..Default::default() });
        let mut b = Route::new(2, 50.0, 5.0);
        b.points = vec![(0.1, 0.1), (0.2, 0.2)]; // 首点与 a 末点重合
        b.cum = vec![0.0, 50.0];
        b.maneuvers.push(Maneuver { dist_from_start: 0.0, ..Default::default() });
        append_leg(&mut a, b);
        assert_eq!(a.points.len(), 3); // 重合点只保留一次
        assert_eq!(a.cum, vec![0.0, 100.0, 150.0]);
        assert_eq!(a.total_distance, 150.0);
        assert_eq!(a.total_time, 15.0);
        assert_eq!(a.maneuvers[1].dist_from_start, 100.0);
        assert_eq!(a.vias.len(), 1);
        assert_eq!(a.via_dist, vec![100.0]);
    }
}
