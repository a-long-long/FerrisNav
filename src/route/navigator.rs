// 导航进度计算：对齐 nav-desktop route/Navigator.java
// 纯计算：把定位点投影到路线，算沿路里程/距下一转向/剩余距离ETA/偏航/告警。
// 注意次序（改前必读）：
//   1) 先按 cum 实际长度夹点数，再投影（nearestIdx 可能被外部写坏）
//   2) 投影结果的 nearestIdx 写回，必须在算 alongDist 之前
//   3) maneuvers 为空必须在查转向之前早退
//   4) ETA 与告警用同一个速度 v（etaSpeed）

use crate::model::route::{Alarm, NavState, Route};

pub const OFF_ROUTE_M: f64 = 45.0;
pub const ARRIVE_M: f64 = 25.0;

/// 投影结果：最近段起点下标 / 垂距(米) / 段内比例(0..1) —— 三者必须成套传递
struct Near { i: usize, d: f64, t: f64 }

/// 导航状态推进：由「路线 + 当前位置 + 当前速度」算出这一帧该显示什么
pub fn update(r: &Route, lat: f64, lon: f64, speed_mps: f64) -> NavState {
    let mut st = NavState::default();
    st.current_speed = speed_mps;
    if r.points.len() < 2 { return st; }
    let n = point_count(r);
    if n < 2 { return st; }

    let nb = project_nearest(r, lat, lon, n);
    // 写回 nearestIdx（在算 alongDist 之前）
    // 注意：r 是 & 不可变；上层在需要时用 apply_nearest 写回。这里用局部 nb.i。
    fill_progress(&mut st, r, &nb);

    if r.maneuvers.is_empty() {
        st.index = -1;
        st.eta_sec = seconds_to(st.dist_remaining, eta_speed(speed_mps, r));
        return st;
    }
    let v = eta_speed(speed_mps, r);
    fill_maneuver(&mut st, r, nb.i, speed_mps);
    st.eta_sec = seconds_to(st.dist_remaining, v);
    find_alarm(r, &mut st, v);
    st
}

/// 把投影出的最近段下标写回 Route（上层显式调用，避免 update 持有 &mut）
pub fn apply_nearest(r: &mut Route, lat: f64, lon: f64) {
    let n = point_count(r);
    if n >= 2 {
        r.nearest_idx = project_nearest(r, lat, lon, n).i;
    }
}

/// P1 #43：导航状态前缀——到达 / 偏航 / 超速（供 UI 状态行拼接）
pub fn status_prefix(st: &NavState) -> &'static str {
    if st.arrived {
        "已到达 · "
    } else if st.off_route {
        "⚠ 偏航 · "
    } else if st.over_speed {
        "⚠ 超速 · "
    } else {
        ""
    }
}

/// points 与 cum 长度不一致时按 cum 收口
fn point_count(r: &Route) -> usize { r.points.len().min(r.cum.len()) }

/// 在游标附近的窗口里找最近的一段；上下界都要夹（只夹下界会 cum[bestI+1] 越界）
fn project_nearest(r: &Route, lat: f64, lon: f64, n: usize) -> Near {
    let cur = if r.nearest_idx > n - 2 { 0 } else { r.nearest_idx };
    let from = cur.saturating_sub(15);
    let to = (cur + 500).min(n - 2);
    let mut best_d = f64::MAX;
    let mut best_i = from;
    let mut best_t = 0.0;
    for i in from..=to {
        let (d, t) = project(r.points[i], r.points[i + 1], (lat, lon));
        if d < best_d { best_d = d; best_i = i; best_t = t; }
    }
    Near { i: best_i, d: best_d, t: best_t }
}

/// 第一个"里程超过当前进度 3 米"的转向；没有就落在最后一个
fn maneuver_index(r: &Route, along_dist: f64) -> usize {
    for (i, m) in r.maneuvers.iter().enumerate() {
        if m.dist_from_start > along_dist + 3.0 { return i; }
    }
    r.maneuvers.len().saturating_sub(1)
}

/// ETA 测速：有实时速度就用，否则用全程均速兜底（再没有就 12 m/s）
fn eta_speed(speed_mps: f64, r: &Route) -> f64 {
    if speed_mps > 2.5 { speed_mps }
    else if r.total_distance > 0.0 { r.total_distance / r.total_time.max(1.0) }
    else { 12.0 }
}

/// 剩余时间：速度太慢按 0（避免 d/0.3 的荒谬 ETA）
fn seconds_to(dist_m: f64, v: f64) -> f64 { if v > 0.5 { dist_m / v } else { 0.0 } }

/// 写回①：沿路里程 = 已走段累计 + 段内比例 × 段长；偏航；到达
fn fill_progress(st: &mut NavState, r: &Route, nb: &Near) {
    let seg_len = r.cum[nb.i + 1] - r.cum[nb.i];
    st.along_dist = r.cum[nb.i] + seg_len * nb.t;
    st.dist_to_route = nb.d;
    st.off_route = nb.d > OFF_ROUTE_M;
    st.dist_remaining = (r.total_distance - st.along_dist).max(0.0);
    st.arrived = st.dist_remaining < ARRIVE_M;
}

/// 写回②：当前/下一转向、距转向、限速、超速
fn fill_maneuver(st: &mut NavState, r: &Route, seg_idx: usize, speed_mps: f64) {
    if r.maneuvers.is_empty() {
        st.dist_to_next = 0.0;
        st.current_street.clear();
        st.then_street.clear();
        st.speed_limit = r.speed_at(seg_idx);
        return;
    }
    let idx = maneuver_index(r, st.along_dist);
    st.index = idx as i32;
    let m = &r.maneuvers[idx];
    st.dist_to_next = (m.dist_from_start - st.along_dist).max(0.0);
    st.current_street = m.street.clone();
    st.then_street = r.maneuvers.get(idx + 1).map(|m| m.street.clone()).unwrap_or_default();
    st.speed_limit = r.speed_at(seg_idx);
    st.over_speed = st.speed_limit > 0.0 && speed_mps > st.speed_limit as f64 + 10.0 / 3.6;
}

/// 找前方最值得提示的告警（对齐 Alarms.priority）
fn find_alarm(r: &Route, st: &mut NavState, v: f64) {
    if r.alarms.is_empty() { return; }
    let speed = if v > 0.5 { v } else { 12.0 };
    let mut best: Option<Alarm> = None;
    let mut best_pr = i32::MAX;
    let mut best_dist = 0.0;
    for a in &r.alarms {
        // 区间型（隧道）：已经在里面
        if a.is_range() && st.along_dist >= a.dist_from_start && st.along_dist <= a.end_dist_from_start {
            st.in_tunnel = true;
            continue;
        }
        let mut d = a.dist_from_start - st.along_dist;
        if d < -20.0 { continue; }   // 已经过去
        if d < 0.0 { d = 0.0; }
        let t = d / speed;
        let pr = alarm_priority(a, t, d);
        if pr == i32::MAX { continue; }
        if best.is_none() || pr < best_pr || (pr == best_pr && d < best_dist) {
            best = Some(a.clone());
            best_pr = pr;
            best_dist = d;
        }
    }
    if let Some(mut b) = best {
        b.dist_to = best_dist;
        st.alarm = Some(b);
        st.alarm_dist = best_dist;
        st.alarm_priority = best_pr;
    }
}

/// 告警优先级（对齐 Alarms.priority）：越小越优先，MAX 表示还不该提示
pub fn alarm_priority(a: &Alarm, time_sec: f64, dist: f64) -> i32 {
    if dist > 1500.0 { return i32::MAX; }
    let p = a.priority();
    if time_sec < 6.0 || dist < 75.0 { return p; }
    if a.is_camera() && (time_sec < 15.0 || dist < 150.0) { return p; }
    if a.alarm_type == "toll" && (time_sec < 30.0 || dist < 500.0) { return p; }
    if time_sec < 7.0 || dist < 100.0 { return p + 10; } // +MAXIMUM.priority
    i32::MAX
}

/// 点到线段投影 → (垂距米, 段内比例 t)。1 度纬度 111320m，经度按纬度 cos 缩放。
pub fn project(a: (f64, f64), b: (f64, f64), p: (f64, f64)) -> (f64, f64) {
    let lat_m = 111320.0;
    let lon_m = 111320.0 * (p.0.to_radians().cos());
    let bx = (b.1 - a.1) * lon_m;
    let by = (b.0 - a.0) * lat_m;
    let px = (p.1 - a.1) * lon_m;
    let py = (p.0 - a.0) * lat_m;
    let len2 = bx * bx + by * by;
    let mut t = if len2 > 0.0 { (px * bx + py * by) / len2 } else { 0.0 };
    t = t.clamp(0.0, 1.0);
    let cx = bx * t;
    let cy = by * t;
    ((px - cx).hypot(py - cy), t)
}

/// 方位角：正北 0，顺时针，度
pub fn bearing(a: (f64, f64), b: (f64, f64)) -> f64 {
    let lat1 = a.0.to_radians(); let lat2 = b.0.to_radians();
    let dl = (b.1 - a.1).to_radians();
    let y = dl.sin() * lat2.cos();
    let x = lat1.cos() * lat2.sin() - lat1.sin() * lat2.cos() * dl.cos();
    (y.atan2(x).to_degrees() + 360.0) % 360.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route_with_2pts() -> Route {
        let mut r = Route::new(2, 1000.0, 100.0);
        // 两点相距约 0.009° 纬度 ≈ 1000m
        r.points = vec![(39.0, 117.0), (39.009, 117.0)];
        r.cum = vec![0.0, 1000.0];
        r.speeds = vec![20.0, 20.0]; // 72 km/h
        r.maneuvers = vec![crate::model::route::Maneuver {
            turn_type: "right".into(), street: "测试路".into(),
            dist_from_start: 800.0, ..Default::default()
        }];
        r
    }

    #[test]
    fn project_on_segment() {
        // 点在线段中点 → 垂距 0，t=0.5
        let (d, t) = project((39.0, 117.0), (39.01, 117.0), (39.005, 117.0));
        assert!(d < 1.0, "d={}", d);
        assert!((t - 0.5).abs() < 0.01, "t={}", t);
    }

    #[test]
    fn progress_along_route() {
        let r = route_with_2pts();
        // 起点 → alongDist=0，距转向=800，剩余=1000
        let st = update(&r, 39.0, 117.0, 10.0);
        assert!(st.along_dist < 1.0, "along={}", st.along_dist);
        assert!((st.dist_to_next - 800.0).abs() < 1.0, "distToTurn={}", st.dist_to_next);
        assert!((st.dist_remaining - 1000.0).abs() < 1.0, "remain={}", st.dist_remaining);
        // 半程 → alongDist≈500，距转向≈300
        let st = update(&r, 39.0045, 117.0, 10.0);
        assert!((st.along_dist - 500.0).abs() < 20.0, "along={}", st.along_dist);
        assert!((st.dist_to_next - 300.0).abs() < 20.0, "distToTurn={}", st.dist_to_next);
    }

    #[test]
    fn off_route_detected() {
        let r = route_with_2pts();
        // 偏离 0.001° 经度 ≈ 100m > 45m
        let st = update(&r, 39.0045, 117.001, 10.0);
        assert!(st.off_route, "distToRoute={}", st.dist_to_route);
    }

    #[test]
    fn bearing_north_east() {
        assert!((bearing((39.0, 117.0), (39.01, 117.0)) - 0.0).abs() < 0.1);
        assert!((bearing((39.0, 117.0), (39.0, 117.01)) - 90.0).abs() < 1.0);
    }

    #[test]
    fn eta_and_overspeed() {
        let r = route_with_2pts();
        // 起点，速度 25m/s > 限速 20 + 2.8 → 超速
        let st = update(&r, 39.0, 117.0, 25.0);
        assert!(st.over_speed);
        assert!(st.eta_sec > 0.0 && st.eta_sec < 200.0, "eta={}", st.eta_sec);
    }

    /// P1 #6：点到折线最短距离 —— 偏航重规划的核心判定
    #[test]
    fn min_dist_polyline_measures_offroute() {
        // 一条沿经度方向 0.01° ≈ 1113m 的路线（两段）
        let pts: Vec<(f64, f64)> = vec![
            (39.0, 117.0),
            (39.005, 117.0),
            (39.01, 117.0),
        ];
        // 路线正上方：距离应该很小
        let on_route = min_dist_polyline(39.005, 117.0, &pts);
        assert!(on_route < 5.0, "在线上应 < 5m，实际 {}", on_route);
        // 偏离 0.001° 纬度 ≈ 111m
        let off_route = min_dist_polyline(39.005, 117.001, &pts);
        assert!(off_route > OFF_ROUTE_M, "偏航应 > {}m，实际 {}", OFF_ROUTE_M, off_route);
        assert!(off_route < 200.0, "偏航应 < 200m，实际 {}", off_route);
    }

    /// P1 #43：status_prefix 状态前缀优先级（到达 > 偏航 > 超速）
    #[test]
    fn status_prefix_priority() {
        // 正常状态 → 空前缀
        let st = NavState::default();
        assert_eq!(status_prefix(&st), "");
        // 超速 → "⚠ 超速 · "
        let mut st = NavState::default();
        st.over_speed = true;
        assert_eq!(status_prefix(&st), "⚠ 超速 · ");
        // 偏航 + 超速 → 偏航优先
        let mut st = NavState::default();
        st.off_route = true;
        st.over_speed = true;
        assert_eq!(status_prefix(&st), "⚠ 偏航 · ");
        // 到达 + 偏航 → 到达优先
        let mut st = NavState::default();
        st.arrived = true;
        st.off_route = true;
        assert_eq!(status_prefix(&st), "已到达 · ");
    }
}

/// P1 #6：计算点到折线的最短距离（米），main.rs 用于偏航判定
pub fn min_dist_polyline(lat: f64, lon: f64, pts: &[(f64, f64)]) -> f64 {
    let mut best = f64::MAX;
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let d = project(a, b, (lat, lon)).0;
        if d < best { best = d; }
    }
    if best == f64::MAX { 0.0 } else { best }
}
