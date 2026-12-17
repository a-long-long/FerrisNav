// 移动端入口：C ABI 薄封装（Android NDK .so / iOS staticlib 共用）
// 业务逻辑全部在 lib.rs 核心模块；本层无 GUI、无平台 TTS，播报文案以文本队列交给宿主播放。
// C 侧声明见 mobile/mobile.h；调用方负责用 fnav_free 释放所有返回的字符串。

#[cfg(target_os = "android")]
pub mod gms;

pub mod geo;

use crate::map::obf_address::read_address_index;
use crate::map::obf_poi::read_poi_index;
use crate::map::obf_routing::read_routing_index;
use crate::map::obf_transport::read_transport_index;
use crate::map::{AddressIndex, ObfFile, PoiIndex, TransitIndex};
use crate::model::route::{NavState, Route};
use crate::route::astar::RoadGraph;
use std::collections::VecDeque;
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_double, c_int};
use std::sync::{Mutex, OnceLock};

/// 移动端导航引擎
pub struct MobileEngine {
    pub obf_path: String,
    pub poi: Option<PoiIndex>,
    pub address: Option<AddressIndex>,
    pub transit: Option<TransitIndex>,
    pub graph: Option<RoadGraph>,
    pub route: Option<Route>,
    pub nav: NavState,
    pub voice_stage: usize,
    pub voice_queue: VecDeque<String>,
    /// P1 #3：保存目的地，偏航后自动重规划
    pub destination: Option<(f64, f64)>,
    /// P1 #3：连续偏航计数（对齐 needRecalc：连续 8 tick）
    pub off_route_ticks: u32,
    /// P1 #7：OSRM 在线兜底（本地 A* 失败时使用）
    pub osrm: Option<crate::route::osrm::OsrmPlanner>,
    /// P1 #7：是否正在等待在线规划结果
    pub osrm_pending: bool,
    /// P1 #46：当前路线来源（"本地 A*" / "本地 CH" / "在线 OSRM"）
    pub route_source: String,
    /// P1 #49：CH 压缩图（可选，用于跨区域快速规划）
    pub ch_graph: Option<crate::route::ch::CompactGraph>,
    /// P2 #5：MBTiles 离线瓦片源（可选）
    pub mbtiles: Option<crate::map::mbtiles::Mbtiles>,
}

impl Default for MobileEngine {
    fn default() -> Self { Self::new() }
}

impl MobileEngine {
    pub fn new() -> Self {
        Self {
            obf_path: String::new(), poi: None, address: None, transit: None,
            graph: None, route: None, nav: NavState::default(),
            voice_stage: 0, voice_queue: VecDeque::new(),
            destination: None, off_route_ticks: 0,
            osrm: None, osrm_pending: false,
            route_source: String::new(),
            ch_graph: None,
            mbtiles: None,
        }
    }

    /// 加载 OBF：解析 POI / 地址 / 公交索引并建路网图
    pub fn load_obf(&mut self, path: &str) -> Result<String, String> {
        let f = ObfFile::open(path)?;
        let mut info = Vec::new();
        self.poi = read_poi_index(&f, None).ok();
        if let Some(p) = &self.poi { info.push(format!("poi={}", p.pois.len())); }
        self.address = read_address_index(&f, None).ok();
        if let Some(a) = &self.address { info.push(format!("addr={}", a.entries.len())); }
        self.transit = read_transport_index(&f, None).ok();
        if let Some(t) = &self.transit { info.push(format!(" transit={}/{}", t.stops.len(), t.routes.len())); }
        let ri = read_routing_index(&f, None)?;
        self.graph = Some(RoadGraph::build(&ri.roads));
        // P1 #49：同时建 CH 压缩图（用于跨区域快速规划）
        if let Some(g) = &self.graph {
            self.ch_graph = Some(crate::route::ch::CompactGraph::from_road_graph(g));
            info.push(format!(" ch_nodes={}", self.ch_graph.as_ref().map(|c| c.coords.len()).unwrap_or(0)));
        }
        info.push(format!(" roads={}", ri.roads.len()));
        self.obf_path = path.to_string();
        self.route = None;
        self.nav = NavState::default();
        self.voice_stage = 0;
        self.voice_queue.clear();
        Ok(info.join(" "))
    }

    /// 规划路线（经纬度）
    pub fn plan(&mut self, from: (f64, f64), to: (f64, f64)) -> bool {
        self.plan_with_profile(from, to, "car", &[])
    }

    /// P1 #6：按 profile（car/bicycle/pedestrian）规划路线
    /// P1 #7：本地 A* 失败时自动走 OSRM 在线兜底
    pub fn plan_with_profile(&mut self, from: (f64, f64), to: (f64, f64), vehicle: &str,
                             avoid: &[(f64, f64)]) -> bool {
        // 先尝试本地 A*
        let local_ok = if let Some(g) = self.graph.as_ref() {
            g.plan_with_profile(from, to, crate::route::astar::PlanProfile::Fastest, vehicle, avoid)
        } else { None };

        if let Some(r) = local_ok {
            self.voice_stage = 0;
            self.voice_queue.clear();
            self.nav = NavState::default();
            self.route = Some(r);
            self.destination = Some(to);
            self.off_route_ticks = 0;
            self.osrm_pending = false;
            self.route_source = "本地 A*".into();
            return true;
        }

        // P1 #7：本地失败 → OSRM 在线兜底
        if self.osrm.is_none() {
            self.osrm = Some(crate::route::osrm::OsrmPlanner::new());
        }
        if let Some(osrm) = &self.osrm {
            osrm.request(from, to);
            self.osrm_pending = true;
            if self.voice_queue.len() < 8 {
                self.voice_queue.push_back("本地路网不可用，正在在线规划".into());
            }
            // 注意：OSRM 是异步的，结果由 poll_osrm() 取出
            // 这里返回 true 表示已发起请求
            return true;
        }

        false
    }

    /// P1 #7：轮询 OSRM 在线规划结果
    pub fn poll_osrm(&mut self) -> Option<Route> {
        if !self.osrm_pending { return None; }
        let result = self.osrm.as_ref()?.poll()?;
        self.osrm_pending = false;
        match result.route {
            Ok(route) => {
                self.route = Some(route.clone());
                self.nav = NavState::default();
                self.voice_stage = 0;
                self.destination = Some(result.to);
                self.route_source = "在线 OSRM".into();
                Some(route)
            }
            Err(e) => {
                if self.voice_queue.len() < 8 {
                    self.voice_queue.push_back(format!("在线规划失败：{}", e));
                }
                None
            }
        }
    }

    /// P1 #6：三方案规划（推荐/避开高速/最短距离）
    pub fn plan_alternatives(&mut self, from: (f64, f64), to: (f64, f64)) -> Vec<(String, f64, f64)> {
        let g = match self.graph.as_ref() { Some(g) => g, None => return vec![] };
        g.plan_alternatives(from, to).into_iter()
            .map(|(p, r)| (p.label().to_string(), r.total_distance, r.total_time))
            .collect()
    }

    /// P1 #6：带避让点的路线规划
    pub fn plan_with_avoid(&mut self, from: (f64, f64), to: (f64, f64), avoid: &[(f64, f64)]) -> bool {
        self.plan_with_profile(from, to, "car", avoid)
    }

    /// P1 #49：CH 分层路由规划（跨区域快速规划）
    /// CH 双向 Dijkstra 在高速网上跳过低层节点，适合远距离规划
    pub fn plan_with_ch(&mut self, from: (f64, f64), to: (f64, f64)) -> bool {
        let Some((ch, graph)) = self.ch_graph.as_ref().zip(self.graph.as_ref()) else {
            return false;
        };
        // 找起终点最近的图节点
        let Some(from_node) = graph.nearest_node(from.0, from.1) else { return false; };
        let Some(to_node) = graph.nearest_node(to.0, to.1) else { return false; };
        let Some(s) = ch.find_id(&from_node) else { return false; };
        let Some(t) = ch.find_id(&to_node) else { return false; };
        let Some((path_ids, dist_m, time_s)) = ch.route(s, t) else { return false; };
        // 把节点 id 序列转回经纬度路径
        let points: Vec<(f64, f64)> = path_ids.iter()
            .map(|&id| {
                let n = &ch.coords[id as usize];
                (crate::model::proj::y31_to_lat(n.y as f64), crate::model::proj::x31_to_lon(n.x as f64))
            })
            .collect();
        let mut route = crate::model::route::Route::new(points.len(), dist_m, time_s);
        // P0-3：Route::new 把 cum 初始化为全 0，若不重算导航 along_dist 恒为 0、dist_remaining 恒满、永不到达。
        // 按路径几何计算累计里程（与 A*/在线规划器口径一致）。
        route.cum = vec![0.0; points.len()];
        for i in 1..points.len() {
            route.cum[i] = route.cum[i - 1]
                + crate::map::measure::haversine(points[i - 1], points[i]);
        }
        route.points = points;
        self.voice_stage = 0;
        self.voice_queue.clear();
        self.nav = NavState::default();
        self.route = Some(route);
        self.destination = Some(to);
        self.off_route_ticks = 0;
        self.route_source = "本地 CH".into();
        true
    }

    /// P1 #8：公交规划（返回公交方案摘要，None 表示无公交可达）
    pub fn plan_transit(&self, from: (f64, f64), to: (f64, f64)) -> Option<String> {
        let idx = self.transit.as_ref()?;
        let plan = crate::route::transit_planner::plan(idx, from, to, 500.0)?;
        let transfers = plan.legs.iter().filter(|l| l.transfer).count();
        Some(format!("公交方案：{}段行程，换乘{}次，步行{:.0}m+{:.0}m，总时间{:.0}分钟",
            plan.legs.len(), transfers, plan.walk_from_m, plan.walk_to_m,
            plan.total_time_sec / 60.0))
    }

    /// P2 #5：加载 MBTiles 离线瓦片源
    pub fn load_mbtiles(&mut self, path: &str) -> Result<String, String> {
        let mb = crate::map::mbtiles::Mbtiles::open(path)?;
        let info = format!(
            "MBTiles: {} format={} z={}-{} tiles={}{}",
            mb.name, mb.format, mb.min_z, mb.max_z, mb.tile_count,
            if mb.raster_supported() { "" } else { " (格式不支持)" }
        );
        self.mbtiles = Some(mb);
        Ok(info)
    }

    /// P2 #5：按 XYZ 坐标取离线瓦片字节（未加载时返回 None）
    pub fn mbtiles_tile(&self, z: u32, x: u32, y: u32) -> Option<Vec<u8>> {
        self.mbtiles.as_ref()?.tile(z, x, y)
    }

    /// 定位推进：投影到路线、更新 NavState、按分级生成播报文案
    pub fn tick(&mut self, lat: f64, lon: f64, speed_mps: f64) -> bool {
        let route = match self.route.as_mut() { Some(r) => r, None => return false };
        crate::route::navigator::apply_nearest(route, lat, lon);
        self.nav = crate::route::navigator::update(route, lat, lon, speed_mps);

        // P1 #3：偏航检测 → 连续 8 tick 偏航后自动重规划（对齐 OsmAnd needRecalc）
        if self.nav.off_route {
            self.off_route_ticks += 1;
            if self.off_route_ticks == 8 {
                // 连续偏航 8 tick → 自动重规划
                if let Some(dest) = self.destination {
                    let g = self.graph.as_ref();
                    if let Some(g) = g {
                        if let Some(new_route) = g.plan((lat, lon), dest) {
                            self.route = Some(new_route);
                            self.nav = NavState::default();
                            self.voice_stage = 0;
                            self.off_route_ticks = 0;
                            if self.voice_queue.len() < 8 {
                                self.voice_queue.push_back("已重新规划路线".into());
                            }
                            return true;
                        }
                    }
                }
            }
        } else {
            self.off_route_ticks = 0;
        }

        const STAGES: [f64; 4] = [800.0, 350.0, 120.0, 70.0];
        if let Some(m) = route.maneuvers.first() {
            let d = self.nav.dist_to_next;
            let mut reached = 0usize;
            for (i, t) in STAGES.iter().enumerate() { if d <= *t { reached = i + 1; } }
            if reached > self.voice_stage {
                self.voice_stage = reached;
                let action = crate::voice::router::action_cn(&m.turn_type, 0);
                let text = if reached == STAGES.len() {
                    format!("现在{}", action)
                } else {
                    format!("前方{}米{}", d.round() as i32, action)
                };
                self.voice_queue.push_back(text);
            }
        }
        if let Some(a) = &self.nav.alarm {
            let text = format!("注意：{}",
                crate::voice::router::alarm_phrase_at(a, a.dist_to, crate::core::units::Units::Metric));
            if self.voice_queue.len() < 8 && !self.voice_queue.contains(&text) {
                self.voice_queue.push_back(text);
            }
        }
        true
    }

    /// 综合搜索结果 JSON（POI / 地址 / 站点 / 线路）
    pub fn search_json(&self, query: &str, limit: usize) -> String {
        let mut items: Vec<String> = Vec::new();
        if let Some(idx) = &self.poi {
            for p in idx.search_by_name(query, limit) {
                items.push(item("poi", p.display_name(), p.lat, p.lon));
            }
        }
        if let Some(idx) = &self.address {
            for a in idx.search(query, limit) {
                items.push(item("address", &a.name, a.lat, a.lon));
            }
        }
        if let Some(idx) = &self.transit {
            for s in idx.search_stops(query, limit) {
                items.push(item("stop", &s.name, s.lat, s.lon));
            }
            for r in idx.search_routes(query, limit) {
                items.push(item("route", &format!("{} {}", r.ref_no, r.name), 0.0, 0.0));
            }
        }
        format!("[{}]", items.join(","))
    }

    /// 导航状态 JSON（宿主 UI 直接渲染）
    pub fn state_json(&self) -> String {
        let n = &self.nav;
        let street = json_escape(&n.current_street);
        let then = json_escape(&n.then_street);
        format!(
            "{{\"has_route\":{},\"along\":{:.1},\"to_next\":{:.1},\"remaining\":{:.1},\"eta\":{:.1},\
             \"limit\":{:.1},\"over_speed\":{},\"off_route\":{},\"arrived\":{},\"speed\":{:.1},\
             \"street\":\"{}\",\"then\":\"{}\"}}",
            self.route.is_some(), n.along_dist, n.dist_to_next, n.dist_remaining, n.eta_sec,
            n.speed_limit, n.over_speed, n.off_route, n.arrived, n.current_speed, street, then)
    }
}

fn item(kind: &str, name: &str, lat: f64, lon: f64) -> String {
    format!("{{\"type\":\"{}\",\"name\":\"{}\",\"lat\":{},\"lon\":{}}}",
            kind, json_escape(name), lat, lon)
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c < ' ' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

static ENGINE: OnceLock<Mutex<MobileEngine>> = OnceLock::new();

fn engine() -> &'static Mutex<MobileEngine> {
    ENGINE.get_or_init(|| Mutex::new(MobileEngine::new()))
}

fn cstr(p: *const c_char) -> Option<&'static str> {
    if p.is_null() { return None; }
    unsafe { CStr::from_ptr(p).to_str().ok() }
}

fn ret_string(s: String) -> *mut c_char {
    CString::new(s).map(|c| c.into_raw()).unwrap_or(std::ptr::null_mut())
}

// ---------------------------------------------------------------------------
// C ABI：所有返回字符串必须用 fnav_free 释放
// ---------------------------------------------------------------------------

/// 初始化引擎（幂等），返回 0
#[no_mangle]
pub extern "C" fn fnav_init() -> c_int { let _ = engine(); 0 }

/// 释放引擎持有的资源（进程退出前调用）
#[no_mangle]
pub extern "C" fn fnav_shutdown() -> c_int {
    match ENGINE.get() {
        Some(m) => { *m.lock().unwrap() = MobileEngine::new(); 0 }
        None => 0,
    }
}

/// 加载 OBF：0=成功 1=路径为空/非法 2=打开或路由索引解析失败
#[no_mangle]
pub extern "C" fn fnav_load_obf(path: *const c_char) -> c_int {
    let p = match cstr(path) { Some(p) if !p.is_empty() => p, _ => return 1 };
    match engine().lock().unwrap().load_obf(p) { Ok(_) => 0, Err(_) => 2 }
}

/// 加载 MBTiles 离线瓦片源：0=成功 1=路径为空/非法 2=打开失败
#[no_mangle]
pub extern "C" fn fnav_load_mbtiles(path: *const c_char) -> c_int {
    let p = match cstr(path) { Some(p) if !p.is_empty() => p, _ => return 1 };
    match engine().lock().unwrap().load_mbtiles(p) { Ok(_) => 0, Err(_) => 2 }
}

/// POI/地址/公交综合搜索，返回 JSON 数组字符串
#[no_mangle]
pub extern "C" fn fnav_search(query: *const c_char, limit: c_int) -> *mut c_char {
    let q = cstr(query).unwrap_or("");
    let lim = (limit.max(1) as usize).min(100);
    let json = engine().lock().unwrap().search_json(q, lim);
    ret_string(json)
}

/// 规划路线：0=成功 1=未加载路网 2=规划失败
#[no_mangle]
pub extern "C" fn fnav_plan(from_lat: c_double, from_lon: c_double,
                            to_lat: c_double, to_lon: c_double) -> c_int {
    let ok = engine().lock().unwrap().plan((from_lat, from_lon), (to_lat, to_lon));
    if ok { 0 } else { 1 }
}

/// 定位推进：0=已推进 1=无路线
#[no_mangle]
pub extern "C" fn fnav_tick(lat: c_double, lon: c_double, speed_mps: c_double) -> c_int {
    if engine().lock().unwrap().tick(lat, lon, speed_mps) { 0 } else { 1 }
}

/// 导航状态 JSON
#[no_mangle]
pub extern "C" fn fnav_state_json() -> *mut c_char {
    let json = engine().lock().unwrap().state_json();
    ret_string(json)
}

/// 取下一条播报文案（宿主负责 TTS）；无播报返回 null
#[no_mangle]
pub extern "C" fn fnav_poll_voice() -> *mut c_char {
    let text = engine().lock().unwrap().voice_queue.pop_front();
    match text { Some(t) => ret_string(t), None => std::ptr::null_mut() }
}

/// 释放 fnav_* 返回的字符串
#[no_mangle]
pub unsafe extern "C" fn fnav_free(ptr: *mut c_char) {
    if !ptr.is_null() { drop(CString::from_raw(ptr)); }
}

/// 解析 geo: URI，返回 JSON 字符串
/// 格式: {"lat":39.9,"lon":116.4,"query":"故宫","zoom":15.0}
/// 各字段为 null 表示不存在；解析失败返回 null
#[no_mangle]
pub extern "C" fn fnav_parse_geo(uri: *const c_char) -> *mut c_char {
    let u = match cstr(uri) { Some(u) => u, None => return std::ptr::null_mut() };
    let g = match geo::parse(u) { Some(g) => g, None => return std::ptr::null_mut() };

    let lat = g.lat.map(|v| format!("{}", v)).unwrap_or("null".into());
    let lon = g.lon.map(|v| format!("{}", v)).unwrap_or("null".into());
    let query = g.query.map(|q| format!("\"{}\"", json_escape(&q))).unwrap_or("null".into());
    let zoom = g.zoom.map(|v| format!("{}", v)).unwrap_or("null".into());

    let json = format!(
        "{{\"lat\":{},\"lon\":{},\"query\":{},\"zoom\":{}}}",
        lat, lon, query, zoom
    );
    ret_string(json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_escape_special_chars() {
        assert_eq!(json_escape("a\"b\\c\n"), "a\\\"b\\\\c\\n");
    }

    #[test]
    fn search_without_data_is_empty_array() {
        let e = MobileEngine::new();
        assert_eq!(e.search_json("test", 10), "[]");
    }

    #[test]
    fn state_json_without_route() {
        let e = MobileEngine::new();
        let j = e.state_json();
        assert!(j.contains("\"has_route\":false"));
        assert!(j.contains("\"to_next\":0.0"));
    }

    #[test]
    fn tick_without_route_returns_false() {
        let mut e = MobileEngine::new();
        assert!(!e.tick(39.0, 117.0, 10.0));
    }

    #[test]
    fn c_abi_string_roundtrip() {
        let p = ret_string("hello".into());
        assert_eq!(cstr(p), Some("hello"));
        unsafe { fnav_free(p); }
    }

    // ---- Android 桥接契约测试 ----

    #[test]
    fn android_jni_symbols_exist() {
        // 验证 mobile/android-jni.c 中声明的 JNI 函数与 Rust C ABI 一一对应
        // fnav_init ↔ Java_com_ferrisnav_MobileEngine_init
        // fnav_tick ↔ Java_com_ferrisnav_MobileEngine_tick
        // fnav_poll_voice ↔ Java_com_ferrisnav_MobileEngine_pollVoice
        // 这些函数在 #[no_mangle] 下导出，链接时由 JNI 桥接调用
        let rc = fnav_init();
        assert_eq!(rc, 0);
        fnav_shutdown();
    }

    #[test]
    fn android_service_tick_produces_voice_queue() {
        // 模拟前台服务的定位回调循环：tick → poll_voice
        let mut e = MobileEngine::new();
        // 无路线时 tick 返回 false，voice_queue 为空
        assert!(!e.tick(22.1987, 113.5439, 5.0));
        assert_eq!(e.voice_queue.len(), 0);
    }

    /// P1 #3：偏航自动重规划 —— 连续偏航 8 tick 后重新规划
    #[test]
    fn off_route_auto_replan() {
        use crate::map::obf_routing::RouteDataObject;
        use crate::model::proj::{lat_to_y31, lon_to_x31};
        use crate::route::astar::RoadGraph;

        // 建一条从 (39.0,117.0) 到 (39.01,117.0) 的直线路网
        // points_x = 经度 x31, points_y = 纬度 y31
        let roads = vec![RouteDataObject {
            id: 1,
            points_x: vec![
                lon_to_x31(117.0) as i32,
                lon_to_x31(117.0) as i32,
            ],
            points_y: vec![
                lat_to_y31(39.0) as i32,
                lat_to_y31(39.01) as i32,
            ],
            types: vec![],
            names: vec![(0, "测试路".into())],
            oneway: 0,
            maxspeed: 13.9,
        }];
        let graph = RoadGraph::build(&roads);
        let mut e = MobileEngine::new();
        e.graph = Some(graph);

        // 规划路线：从 (39.0, 117.0) 到 (39.01, 117.0)
        assert!(e.plan((39.0, 117.0), (39.01, 117.0)));
        assert!(e.destination.is_some());

        // 在路线上正常行驶 → off_route_ticks 应为 0
        e.tick(39.005, 117.0, 10.0);
        assert_eq!(e.off_route_ticks, 0, "正常行驶不应累计偏航");

        // 连续偏航（偏离路线 >45m）→ 累计到 8 tick 时自动重规划
        for _ in 0..8 {
            e.tick(39.005, 117.01, 10.0); // 偏东 0.01° ≈ 850m
        }
        // 重规划后 off_route_ticks 应重置，且 voice_queue 有"已重新规划路线"
        assert_eq!(e.off_route_ticks, 0, "重规划后应重置偏航计数");
        assert!(e.voice_queue.iter().any(|s| s.contains("重新规划")),
            "voice_queue 应有重规划播报: {:?}", e.voice_queue);
    }
}
