// 主应用窗口（对齐 nav-desktop NavApp）
// 布局：全屏地图铺底 + 浮层岛（ChromeLayout）+ 右侧圆钮列 + 主菜单 + 对话框

use crate::core::settings::{self, Settings};
use crate::core::style;
use crate::gps::{parse_nmea, GpsEvent, GpsInfo, GpsReader};
use crate::model::chrome::{self, Rects, State as ChromeState};
use crate::ui::dialogs::{self, Dialog};
use crate::ui::menu::{self, Action, MenuState};
use eframe::egui;

/// egui 0.27 的 Area::new 需要 Id
fn area(id: &str) -> egui::Area { egui::Area::new(egui::Id::new(id)) }

/// 文件名时间戳 yyyyMMdd-HHmmss（std 实现）
fn chrono_stamp() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64).unwrap_or(0) + 8 * 3600; // 东八区
    let days = secs.div_euclid(86400);
    let sod = secs.rem_euclid(86400);
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = mp + if mp < 10 { 3 } else { -9 };
    let y = y + if mo <= 2 { 1 } else { 0 };
    format!("{:04}{:02}{:02}-{:02}{:02}{:02}", y, mo, d, sod / 3600, (sod % 3600) / 60, sod % 60)
}

pub struct App {
    // --- 核心状态 ---
    settings: Settings,
    gps: GpsInfo,
    reader: Option<GpsReader>,
    last_raw: String,

    // --- 视图状态 ---
    view_lat: f64,
    view_lon: f64,
    zoom: f64,
    #[allow(dead_code)] // 3D Ctrl+拖动旋转待接线（Proj::rotate）
    rotate: f64,
    follow: bool,
    orientation: i32, // 0=北朝上 1=航向朝上 2=手动

    // --- UI 状态 ---
    dashboard_open: bool,
    palette: crate::ui::theme::Palette,
    ui_icons: crate::ui::icons::UiIcons,
    press_start: Option<std::time::Instant>,
    long_press_done: bool,
    search_open: bool,
    search_text: String,
    search_history: Vec<String>,
    menu_open: bool,
    dialog: Option<Dialog>,
    settings_nav: crate::ui::settings::NavState,
    quickwheel_open: bool,
    menu_state: MenuState,
    show_skyplot: bool,
    navigating: bool,
    route_exists: bool,
    measure: Option<String>,
    measure_points: Vec<(f64, f64)>,
    hint: String,

    // --- 在线图层（瓦片 / 地形） ---
    layers: crate::map::LayerRenderer,

    // --- 数据源输入 ---
    #[allow(dead_code)] // TCP 定位源地址由 gps/connection.rs 从 settings 直接读取
    tcp_host: String,
    #[allow(dead_code)]
    tcp_port: String,
    need_save: bool,

    // --- OBF 地图数据 ---
    obf: Option<crate::map::obf::ObfFile>,
    obf_loaded: Vec<crate::map::obf::MapObject>,
    obf_rules: Vec<crate::map::obf::EncodingRule>,
    obf_zoom_idx: usize,
    map_loaded: bool,

    // --- 路由状态 ---
    road_graph: Option<crate::route::astar::RoadGraph>,
    osrm: crate::route::osrm::OsrmPlanner,
    geocoder: crate::map::geocoder::Geocoder,
    online_places: Vec<crate::map::geocoder::GeoPlace>,
    transit_plan: Option<crate::route::transit_planner::TransitPlan>,
    markers: crate::data::markers::MapMarkers,
    parking: crate::data::parking::Parking,
    downloader: crate::data::downloader::DownloadManager,
    download_items: Vec<crate::data::downloader::DownloadItem>,
    download_filter: String,
    download_progress: Option<(String, u64, u64)>,
    region_tree: Option<crate::map::region_tree::RegionTree>,
    gtfs: Option<crate::route::gtfs::Gtfs>,
    context_menu: Option<(f32, f32, f64, f64)>, // x,y,lat,lon
    feature_info: Option<(f64, f64, String)>,   // lat,lon,描述
    route: Option<crate::model::route::Route>,
    alt_routes: Vec<(crate::route::astar::PlanProfile, crate::model::route::Route)>,
    route_from: Option<(f64, f64)>,
    route_to: Option<(f64, f64)>,
    vias: Vec<(f64, f64)>,
    picking: Option<String>, // "from" / "to" 点击地图拾取

    // --- POI 搜索状态 ---
    poi_index: Option<crate::map::obf_poi::PoiIndex>,
    poi_results: Vec<crate::map::obf_poi::Poi>,
    show_results: bool,
    sheet_state: crate::ui::sheet::SheetState,
    selected_poi: Option<crate::map::obf_poi::Poi>,

    // --- 地址搜索状态（城市/街道/门牌） ---
    address_index: Option<crate::map::obf_address::AddressIndex>,
    address_results: Vec<crate::map::obf_address::AddressEntry>,

    // --- 公交搜索状态（站点/线路） ---
    transport_index: Option<crate::map::obf_transport::TransitIndex>,
    transit_stop_results: Vec<crate::map::obf_transport::TransitStop>,
    transit_route_results: Vec<crate::map::obf_transport::TransitRoute>,

    // --- 语音播报状态 ---
    voice: crate::voice::tts::VoicePlayer,
    voice_router: Option<crate::voice::router::VoiceRouter>,
    last_voice_tick: Option<std::time::Instant>,
    off_route_ticks: u32,
    last_replan: Option<std::time::Instant>,

    // --- 导航进度状态（Navigator.State） ---
    nav_state: crate::model::route::NavState,

    // --- 收藏 / GPX 轨迹 ---
    favorites: crate::data::favorites::Favorites,
    gpx_points: Vec<crate::data::gpx::GpxPoint>,
    gpx_stats: crate::data::gpx::GpxStats,
    track_rec: crate::data::gpx::TrackRecorder,
    fav_dialog_idx: Option<usize>,  // 编辑收藏的下标（None=新增）
    show_fav_list: bool,
    #[allow(dead_code)] // GPX 信息由 show_results 面板内的轨迹统计展示
    show_gpx_info: bool,
    show_grid: bool,
}

impl Default for App {
    fn default() -> Self {
        let settings = Settings::load();
        let view_lat = settings.get_f64(settings::K_LAT, 31.2304);  // 上海
        let view_lon = settings.get_f64(settings::K_LON, 121.4737);
        let zoom = settings.get_f64(settings::K_ZOOM, 14.0);
        // 支持 FERRISNAV_OBF 环境变量启动时加载（对齐 nav-desktop 的命令行地图目录）
        let env_obf = std::env::var("FERRISNAV_OBF").unwrap_or_default();
        let startup_obf = if !env_obf.is_empty() && crate::map::obf::ObfFile::exists(&env_obf) {
            Some(env_obf)
        } else {
            let saved = settings.get(settings::K_MAPDIR, "");
            if !saved.is_empty() && crate::map::obf::ObfFile::exists(&saved) { Some(saved) } else { None }
        };
        let mut app = Self {
            settings,
            gps: GpsInfo::default(),
            reader: None,
            last_raw: String::new(),
            view_lat, view_lon, zoom,
            rotate: 0.0,
            follow: true,
            orientation: 0,
            dashboard_open: false,
            palette: crate::ui::theme::Palette::light(crate::ui::theme::Accent::Default),
            ui_icons: crate::ui::icons::UiIcons::new(),
            press_start: None,
            long_press_done: false,
            search_open: false,
            search_text: String::new(),
            search_history: Vec::new(),
            menu_open: false,
            dialog: None,
            settings_nav: crate::ui::settings::NavState::default(),
            quickwheel_open: false,
            menu_state: MenuState { orientation: "北朝上".into() },
            show_skyplot: false,
            navigating: false,
            route_exists: false,
            measure: None,
            measure_points: Vec::new(),
            hint: "未连接 GPS — 从主菜单选择定位来源".into(),
            layers: crate::map::LayerRenderer::new(),
            tcp_host: "127.0.0.1".into(),
            tcp_port: "10110".into(),
            need_save: false,
            obf: None,
            obf_loaded: Vec::new(),
            obf_rules: Vec::new(),
            obf_zoom_idx: 0,
            map_loaded: false,
            road_graph: None,
            osrm: crate::route::osrm::OsrmPlanner::new(),
            geocoder: crate::map::geocoder::Geocoder::new(),
            online_places: Vec::new(),
            transit_plan: None,
            markers: crate::data::markers::MapMarkers::load(),
            parking: crate::data::parking::Parking::load(),
            downloader: crate::data::downloader::DownloadManager::new(
                crate::data::downloader::DownloadManager::default_dir()),
            download_items: Vec::new(),
            download_filter: String::new(),
            download_progress: None,
            region_tree: crate::map::region_tree::RegionTree::open(
                &crate::map::region_tree::RegionTree::builtin_path()).ok(),
            gtfs: crate::route::gtfs::Gtfs::builtin_path().and_then(|p|
                crate::route::gtfs::Gtfs::open_dir(&p).ok()),
            context_menu: None,
            feature_info: None,
            route: None,
            alt_routes: Vec::new(),
            route_from: None,
            route_to: None,
            vias: Vec::new(),
            picking: None,
            poi_index: None,
            poi_results: Vec::new(),
            show_results: false,
            sheet_state: crate::ui::sheet::SheetState::Half,
            selected_poi: None,
            address_index: None,
            address_results: Vec::new(),
            transport_index: None,
            transit_stop_results: Vec::new(),
            transit_route_results: Vec::new(),
            voice: crate::voice::tts::VoicePlayer::new(),
            voice_router: None,
            last_voice_tick: None,
            off_route_ticks: 0,
            last_replan: None,
            nav_state: crate::model::route::NavState::default(),
            favorites: {
                let mut f = crate::data::favorites::Favorites::load();
                if let Ok(p) = std::env::var("FERRISNAV_FAV") {
                    if let Ok(s) = std::fs::read_to_string(&p) {
                        // 用临时路径让 Favorites 解析外部文件
                        let tmp = crate::data::favorites::Favorites::path();
                        let _ = std::fs::write(&tmp, &s);
                        f = crate::data::favorites::Favorites::load();
                    }
                }
                f
            },
            gpx_points: Vec::new(),
            gpx_stats: crate::data::gpx::GpxStats::default(),
            track_rec: crate::data::gpx::TrackRecorder::default(),
            fav_dialog_idx: None,
            show_fav_list: false,
            show_gpx_info: false,
            show_grid: true,
        };
        // 用户自定义 XYZ 源（设置面板输入后持久化）
        let custom_url = app.settings.get("tile.customUrl", "");
        if !custom_url.is_empty() { app.layers.tiles.set_custom_source(&custom_url); }
        // 恢复用户选择的 render.xml 样式
        let saved_style = app.settings.get(settings::K_STYLE, "default");
        let style_path = crate::map::style_engine::RenderStyle::builtin_dir()
            .join(format!("{}.render.xml", saved_style));
        let _ = crate::map::render::load_style(&style_path);
        // 恢复已保存的本地 MBTiles 源
        let saved_mb = app.settings.get(settings::K_MBTILES, "");
        for path in saved_mb.split(';').filter(|p| !p.is_empty()) {
            let _ = app.layers.tiles.register_mbtiles(path);
        }
        // 语音：从设置读取开关，初始化播报路由
        let voice_on = app.settings.get(crate::core::settings::K_VOICE, "1") != "0";
        app.voice.set_enabled(voice_on);
        let units = crate::core::units::Units::from_str(&app.settings.get(crate::core::settings::K_UNITS, "METRIC"));
        app.voice_router = Some(crate::voice::router::VoiceRouter::new(app.voice.clone(), units));

        // 启动自动定位（UDP 10110 / 已存在串口 / Windows 系统定位）
        if app.settings.get_bool("gps.auto", true) {
            app.reader = crate::gps::auto_locate();
        }
        if let Some(path) = startup_obf {
            app.load_obf(&path);
        }
        // 诊断：启动时自动搜索 POI（FERRISNAV_SEARCH=关键词）
        if let Ok(q) = std::env::var("FERRISNAV_SEARCH") {
            if !q.is_empty() {
                app.search_text = q.clone();
                app.do_search(&q);
            }
        }
        // 诊断：启动时自动规划一条路线并绘制（FERRISNAV_ROUTE_TEST=1）
        if std::env::var("FERRISNAV_ROUTE_TEST").unwrap_or_default() == "1" {
            if app.road_graph.is_some() {
                // 用路网的首尾节点经纬度作为起终点（与 test-astar 一致）
                let f = app.obf.as_ref().unwrap();
                if let Ok(ri) = crate::map::obf_routing::read_routing_index(f, None) {
                    if ri.roads.len() >= 2 {
                        let a = ri.roads[0].latlon(0);
                        let last = &ri.roads[ri.roads.len() - 1];
                        let b = last.latlon(last.points_x.len() - 1);
                        app.route_from = Some(a);
                        app.route_to = Some(b);
                        app.compute_route();
                    }
                }
            }
        }
        app
    }
}

impl App {
    /// 加载 OBF 地图（对齐 nav-desktop 的 MapData.loadDir / applyMapData）
    fn load_obf(&mut self, path: &str) {
        match crate::map::obf::ObfFile::open(path) {
            Ok(f) => {
                // 选 zoom 最接近当前的 root（OBF root 按 zoom 分档）
                let target = self.zoom as i32;
                let idx = f.map_indexes.first()
                    .map(|mi| {
                        mi.roots.iter().enumerate()
                            .min_by_key(|(_, r)| (r.min_zoom - target).abs())
                            .map(|(i, _)| i).unwrap_or(0)
                    }).unwrap_or(0);
                let objects = f.read_objects(0, idx).unwrap_or_default();
                // 加载后按实际要素范围 fit bounds（中位数+MAD 剔除异常点）
                let all_points: Vec<(f64, f64)> = objects.iter()
                    .flat_map(|o| o.points.iter().copied()).collect();
                if let Some((min_lat, max_lat, min_lon, max_lon)) =
                    crate::map::fit::robust_bounds(&all_points)
                {
                    self.view_lat = (min_lat + max_lat) / 2.0;
                    self.view_lon = (min_lon + max_lon) / 2.0;
                    let span = (max_lon - min_lon).max(max_lat - min_lat);
                    self.zoom = crate::map::fit::zoom_for_span(span, 600.0);
                    self.follow = false;
                } else if let Some((lat, lon)) = f.center(idx) {
                    self.view_lat = lat;
                    self.view_lon = lon;
                    self.follow = false;
                }
                // 加载 POI 索引（对齐 nav-desktop 的 MapPoi / PoiCategories）
                let mut poi_info = String::new();
                match crate::map::obf_poi::read_poi_index(&f, None) {
                    Ok(pi) if !pi.pois.is_empty() => {
                        poi_info = format!(" · POI {}", pi.pois.len());
                        self.poi_index = Some(pi);
                    }
                    _ => { self.poi_index = None; }
                }
                // 加载地址索引（城市/街道/门牌，对齐 nav-desktop AddressSearch）
                let mut addr_info = String::new();
                match crate::map::obf_address::read_address_index(&f, None) {
                    Ok(ai) if !ai.entries.is_empty() => {
                        addr_info = format!(" · 地址 {}", ai.entries.len());
                        self.address_index = Some(ai);
                    }
                    _ => { self.address_index = None; }
                }
                // 加载公交索引（站点/线路，对齐 nav-desktop TransportIndex）
                let mut transit_info = String::new();
                match crate::map::obf_transport::read_transport_index(&f, None) {
                    Ok(ti) if !ti.stops.is_empty() || !ti.routes.is_empty() => {
                        transit_info = format!(" · 公交 {}/{}", ti.stops.len(), ti.routes.len());
                        self.transport_index = Some(ti);
                    }
                    _ => { self.transport_index = None; }
                }
                // 加载路由索引并建图（对齐 nav-desktop 的 RouteEngine attach）
                let mut route_info = String::new();
                match crate::map::obf_routing::read_routing_index(&f, None) {
                    Ok(ri) if !ri.roads.is_empty() => {
                        let graph = crate::route::astar::RoadGraph::build(&ri.roads);
                        route_info = format!(" · 路网 {} 路/{} 节点", ri.roads.len(), graph.node_count());
                        self.road_graph = Some(graph);
                    }
                    _ => { self.road_graph = None; }
                }
                self.hint = format!("地图已加载: {} ({} 个要素){}{}{}{}", path, objects.len(), route_info, poi_info, addr_info, transit_info);
                self.obf_rules = f.map_indexes.first().map(|m| m.rules.clone()).unwrap_or_default();
                self.obf_loaded = objects;
                self.obf = Some(f);
                self.obf_zoom_idx = idx;
                self.map_loaded = true;
            }
            Err(e) => { self.hint = format!("地图加载失败: {}", e); }
        }
    }

    fn source_label(&self) -> &str {
        self.reader.as_ref().map(|r| r.label.as_str()).unwrap_or("未连接")
    }

    /// 保存收藏（带错误提示）
    fn save_favorites(&mut self) {
        if let Err(e) = self.favorites.save() {
            self.hint = format!("保存收藏失败: {}", e);
        }
    }

    /// 执行 POI + 地址搜索（对齐 nav-desktop SearchFieldModel / MapPoi / AddressSearch）
    fn do_search(&mut self, query: &str) {
        let q = query.trim();
        if !q.is_empty() {
            self.search_history.retain(|h| h != q);
            self.search_history.insert(0, q.to_string());
            self.search_history.truncate(8);
        }
        let mut pois: Vec<crate::map::obf_poi::Poi> = Vec::new();
        if let Some(idx) = self.poi_index.as_ref() {
            pois = idx.search_by_name(query, 30).into_iter().cloned().collect();
            // 名称无结果时尝试中文类别词表
            if pois.is_empty() {
                pois = idx.search_by_category(query, 30).into_iter().cloned().collect();
            }
        }
        let mut addrs: Vec<crate::map::obf_address::AddressEntry> = Vec::new();
        if let Some(idx) = self.address_index.as_ref() {
            addrs = idx.search(query, 20).into_iter().cloned().collect();
        }
        let mut tstops: Vec<crate::map::obf_transport::TransitStop> = Vec::new();
        let mut troutes: Vec<crate::map::obf_transport::TransitRoute> = Vec::new();
        if let Some(idx) = self.transport_index.as_ref() {
            tstops = idx.search_stops(query, 10).into_iter().cloned().collect();
            troutes = idx.search_routes(query, 10).into_iter().cloned().collect();
        }
        let total = pois.len() + addrs.len() + tstops.len() + troutes.len();
        // 本地结果不足 8 条时请求 Photon 在线补齐（设置可关）
        self.online_places.clear();
        if !q.is_empty() && total < 8 && self.settings.get_bool(settings::K_ONLINESEARCH, true) {
            self.geocoder.search(q, self.view_lat, self.view_lon);
        }
        self.hint = if total == 0 {
            format!("搜索 {:?}: 无结果", query)
        } else {
            format!("搜索 {:?}: {} 个结果（地点 {} / 地址 {} / 站点 {} / 线路 {}）",
                    query, total, pois.len(), addrs.len(), tstops.len(), troutes.len())
        };
        self.poi_results = pois;
        self.address_results = addrs;
        self.transit_stop_results = tstops;
        self.transit_route_results = troutes;
        self.show_results = total > 0;
    }

    /// 计算路线（起终点都选好后）
    fn compute_route(&mut self) {
        let (from, to) = match (self.route_from, self.route_to) {
            (Some(a), Some(b)) => (a, b),
            _ => { self.hint = "请先选择起点和终点（主菜单 → 路线规划）".into(); return; }
        };
        let online = self.settings.get("route.osrm", "0") == "1";
        let graph = match self.road_graph.as_ref() {
            Some(g) => g,
            None => {
                if online {
                    self.hint = "本地无路网，正在请求 OSRM 在线路由…".into();
                    self.osrm.request(from, to);
                } else {
                    self.hint = "当前地图没有路网数据（无 routingIndex）".into();
                }
                return;
            }
        };
        // 避让点：settings avoid.points = "lat,lon;lat,lon"（主菜单「避让此处」添加）
        let avoid: Vec<(f64, f64)> = self.settings.get(settings::K_AVOID, "")
            .split(';').filter_map(|s| {
                let mut it = s.split(',');
                let lat = it.next()?.parse().ok()?;
                let lon = it.next()?.parse().ok()?;
                Some((lat, lon))
            }).collect();
        // 途经点把路线拆成多段依次规划，再拼接为一条 Route
        let mut legs = vec![from];
        legs.extend(self.vias.iter().copied());
        legs.push(to);
        let mut merged: Option<crate::model::route::Route> = None;
        let mut ok = true;
        // routing.xml 参数：按所选出行方式读速度/高速系数，映射为 A* 策略
        let rp_name = self.settings.get(settings::K_VEHICLE, "car");
        let rp = crate::route::routing_params::RoutingParams::open_builtin().ok();
        let motorway_factor = rp.as_ref().map(|p| p.motorway_factor(&rp_name)).unwrap_or(1.0);
        let speed_factor = rp.as_ref().map(|p| p.speed_factor(&rp_name)).unwrap_or(1.0);
        let plan_profile = if motorway_factor <= 0.01 {
            crate::route::astar::PlanProfile::NoHighway
        } else if speed_factor < 0.8 {
            crate::route::astar::PlanProfile::Shortest
        } else {
            crate::route::astar::PlanProfile::Fastest
        };
        for pair in legs.windows(2) {
            let leg_result = if avoid.is_empty() {
                graph.plan_with(pair[0], pair[1], plan_profile, &[])
            } else {
                graph.plan_with(pair[0], pair[1], plan_profile, &avoid)
            };
            match leg_result {
                Some(r) => match merged.as_mut() {
                    Some(m) => crate::route::append_leg(m, r),
                    None => merged = Some(r),
                },
                None => { ok = false; break; }
            }
        }
        // 备选方案：无途经点时用三策略规划；经去重后存起来供菜单切换
        self.alt_routes.clear();
        if self.vias.is_empty() {
            for (p, r) in graph.plan_alternatives(from, to) {
                if self.alt_routes.iter().all(|(_, e)| (e.total_distance - r.total_distance).abs() > 1.0
                    || e.points.len() != r.points.len()) {
                    self.alt_routes.push((p, r));
                }
            }
        }
        match merged {
            Some(r) if ok => {
                self.hint = format!("路线: {} 点, {:.0} m, {:.0} 秒{} · {} 个方案",
                    r.points.len(), r.total_distance, r.total_time,
                    if self.vias.is_empty() { String::new() } else { format!("（含 {} 个途经点）", self.vias.len()) },
                    self.alt_routes.len() + 1);
                self.route_exists = true;
                self.route = Some(r);
            }
            _ => {
                if online {
                    self.hint = "本地规划失败，正在请求 OSRM 在线路由…".into();
                    self.osrm.request(from, to);
                } else {
                    self.hint = "未找到路径（路网不连通或起终点偏离太远）".into();
                }
            }
        }
    }

    fn drain_gps(&mut self) {
        if let Some(r) = &self.reader {
            for ev in r.try_drain() {
                match ev {
                    GpsEvent::Line(line) => {
                        self.last_raw = line.clone();
                        parse_nmea(&line, &mut self.gps);
                        if self.gps.fix_valid {
                            crate::core::daynight::set_lat(self.gps.latitude);
                            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_secs() as i64).unwrap_or(0);
                            self.track_rec.add(self.gps.latitude, self.gps.longitude,
                                               (self.gps.speed_kmh / 3.6) as f32, now);
                        }
                        if self.gps.fix_valid && self.follow {
                            self.view_lat = self.gps.latitude;
                            self.view_lon = self.gps.longitude;
                        }
                    }
                    GpsEvent::Error(e) => {
                        self.last_raw = format!("[ERROR] {}", e);
                        self.hint = format!("定位源错误: {}", e);
                        self.reader = None;
                    }
                }
            }
        }
    }

    fn chrome_state(&self) -> ChromeState {
        ChromeState {
            navigating: self.navigating,
            search_open: self.search_open,
            alts_count: 0,
            route_not_null: self.route_exists,
            transit: self.settings.get(settings::K_VEHICLE, "car") == "public_transport",
            transit_plans_empty: true,
            transit_card_height: 0,
            right_col_height: 8 * 46 + 7 * 10,
        }
    }

    fn handle_action(&mut self, action: Action) {
        match action {
            Action::Simulate => {
                self.reader = Some(crate::gps::start_simulated());
                self.hint = "模拟定位已启动（上海陆家嘴绕圈）".into();
            }
            Action::SystemGps => {
                match crate::gps::connect_system() {
                    Ok(r) => { self.reader = Some(r); self.hint = "系统定位已启动".into(); }
                    Err(e) => self.hint = format!("系统定位不可用: {}", e),
                }
            }
            Action::SerialGps => {
                if self.settings.get("gps.serial", "").is_empty() {
                    self.settings.put("gps.serial", "COM3");
                }
                self.dialog = Some(Dialog::Input {
                    title: "串口 GPS (SPP)".into(),
                    prompt: "输入 COM 口或设备路径（Windows: COM3 / Linux: /dev/ttyUSB0）：".into(),
                    key: "gps.serial".into(),
                });
            }
            Action::NmeaUdp => {
                if self.settings.get("gps.udpPort", "").is_empty() {
                    self.settings.put("gps.udpPort", "10110");
                }
                self.dialog = Some(Dialog::Input {
                    title: "NMEA over UDP".into(),
                    prompt: "输入 UDP 端口（默认 10110）：".into(),
                    key: "gps.udpPort".into(),
                });
            }
            Action::LoadMapDir => {
                let current = self.settings.get(settings::K_MAPDIR, "");
                self.dialog = Some(Dialog::Input {
                    title: "加载 OBF 地图".into(),
                    prompt: "输入 .obf 文件路径（可用 settings.mapDir 指定目录）：".into(),
                    key: "__load_obf".into(),
                });
                if !current.is_empty() { self.settings.put("__load_obf", &current); }
            }
            Action::OrientationCycle => {
                self.orientation = (self.orientation + 1) % 3;
                self.menu_state.orientation = ["北朝上", "航向朝上", "手动旋转"][self.orientation as usize].into();
            }
            Action::Vehicle(v) => { self.settings.put(settings::K_VEHICLE, &v); self.need_save = true; }
            Action::DayNight(v) => { self.settings.put(settings::K_DAYNIGHT, &v); self.need_save = true; }
            Action::TogglePoi => { let v = !self.settings.get_bool(settings::K_SHOW_POI, false); self.settings.put_bool(settings::K_SHOW_POI, v); self.need_save = true; }
            Action::TogglePoiIcons => { let v = !self.settings.get_bool(settings::K_POI_ICONS, true); self.settings.put_bool(settings::K_POI_ICONS, v); self.need_save = true; }
            Action::ToggleFavorite => { let v = !self.settings.get_bool(settings::K_FAV_SHOW, false); self.settings.put_bool(settings::K_FAV_SHOW, v); self.need_save = true; }
            Action::TrackShow => { let v = !self.settings.get_bool(settings::K_GPX_SHOW, false); self.settings.put_bool(settings::K_GPX_SHOW, v); self.need_save = true; }
            Action::TileSource(id) => {
                self.settings.put(settings::K_TILE, &id);
                self.layers.clear_textures();
                self.need_save = true;
                self.hint = if id.is_empty() { "在线瓦片已关闭（纯离线）".into() }
                            else { format!("在线瓦片源: {}（后台下载中）", id) };
            }
            Action::ToggleHillshade => {
                let v = !self.settings.get_bool(settings::K_HILLSHADE, false);
                self.settings.put_bool(settings::K_HILLSHADE, v);
                self.need_save = true;
            }
            Action::ToggleContours => {
                let v = !self.settings.get_bool(settings::K_CONTOURS, false);
                self.settings.put_bool(settings::K_CONTOURS, v);
                self.need_save = true;
            }
            Action::HillStrength(v) => { self.settings.put_f64(settings::K_HILL_STRENGTH, v); self.need_save = true; }
            Action::HillZ(v) => { self.settings.put_f64(settings::K_HILL_Z, v); self.need_save = true; }
            Action::ClearRoute => { self.route_exists = false; self.navigating = false; }
            Action::PickStart => { self.picking = Some("from".into()); self.hint = "请在地图上点击选择起点".into(); }
            Action::PickVia => { self.picking = Some("via".into()); self.hint = "请在地图上点击添加途经点".into(); }
            Action::ClearVias => { self.vias.clear(); self.hint = "途经点已清空".into(); }
            Action::ViaDialog => {
                let body = if self.vias.is_empty() {
                    "当前没有途经点。\n用「添加途经点」后在地图上点击。".to_string()
                } else {
                    self.vias.iter().enumerate()
                        .map(|(i, (la, lo))| format!("{}. ({:.5},{:.5})", i + 1, la, lo))
                        .collect::<Vec<_>>().join("\n")
                };
                self.dialog = Some(Dialog::Message { title: "途经点".into(), body });
            }
            Action::PickDestination => { self.picking = Some("to".into()); self.hint = "请在地图上点击选择终点".into(); }
            Action::ComputeRoute => self.compute_route(),
            Action::StartNavigation => {
                if self.route.is_some() {
                    self.navigating = true;
                    if let Some(r) = self.voice_router.as_mut() { r.reset(); r.start(); }
                    self.last_voice_tick = Some(std::time::Instant::now());
                    self.hint = "导航开始（语音播报已启用）".into();
                } else { self.hint = "请先计算路线".into(); }
            }
            Action::StopNavigation => {
                self.navigating = false;
                self.hint = "导航已停止".into();
            }
            Action::Dashboard => { self.dashboard_open = true; self.menu_open = false; }
            Action::CloseMenu => { self.menu_open = false; }
            Action::CycleGridMode => {
                let cur = self.settings.get(settings::K_GRID_MODE, "wgs84").clone();
                let next = match cur.as_str() {
                    "wgs84" => "utm", "utm" => "gk3", "gk3" => "gk6", _ => "wgs84"
                };
                self.settings.put(settings::K_GRID_MODE, next);
                self.hint = format!("坐标网格：{}", next);
                self.need_save = true;
            }
            Action::ToggleVoice => {
                let on = !self.voice.is_enabled();
                self.voice.set_enabled(on);
                self.settings.put(crate::core::settings::K_VOICE, if on { "1" } else { "0" });
                self.need_save = true;
                self.hint = format!("语音播报: {}", if on { "开" } else { "关" });
                if on { self.voice.say("语音播报已开启"); }
            }
            Action::TestVoice => {
                self.voice.say("前方300米右转，进入南京路");
                self.hint = format!("测试播报已排队（后端: {}）", self.voice.backend_name());
            }
            Action::DownloadMap => {
                let url = crate::data::downloader::INDEX_URL.to_string();
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let result = ureq::get(&url).call()
                        .map_err(|e| format!("请求索引失败: {}", e))
                        .and_then(|r| r.into_string().map_err(|e| e.to_string()))
                        .and_then(|s| crate::data::downloader::parse_index_xml(&s));
                    let _ = tx.send(result);
                });
                match rx.recv_timeout(std::time::Duration::from_secs(15)) {
                    Ok(Ok(items)) => {
                        self.hint = format!("在线地图索引 {} 项", items.len());
                        self.download_items = items;
                        self.show_results = true;
                    }
                    Ok(Err(e)) => self.hint = format!("获取索引失败: {}", e),
                    Err(_) => self.hint = "获取索引超时".into(),
                }
            }
            Action::ExportTerrainPng => {
                self.dialog = Some(Dialog::Input {
                    title: "导出地形高程图 PNG".into(),
                    prompt: "输入保存路径（离屏生成，不依赖屏幕截图）：".into(),
                    key: "__export_terrain_png".into(),
                });
            }
            Action::ExportPng => {
                self.dialog = Some(Dialog::Input {
                    title: "导出地图 PNG".into(),
                    prompt: "输入保存路径（如 D:\\map.png）：".into(),
                    key: "__export_png".into(),
                });
            }
            Action::GotoCoordinate => {
                self.dialog = Some(Dialog::Input {
                    title: "按坐标定位".into(),
                    prompt: "输入纬度,经度（十进制度，如 31.2304,121.4737）：".into(),
                    key: "__goto_coord".into(),
                });
            }
            Action::CopyCoordinate => {
                let text = format!("{:.6},{:.6}", self.view_lat, self.view_lon);
                self.settings.put("__clipboard", &text);
                self.hint = format!("已复制中心坐标: {}", text);
            }
            Action::AddMarker => {
                let name = format!("标记 {}", self.markers.markers.len() + 1);
                if self.markers.add(name.clone(), self.view_lat, self.view_lon) {
                    let _ = self.markers.save();
                    self.hint = format!("已添加地图标记：{}", name);
                } else {
                    self.hint = "此处 30m 内已有标记".into();
                }
            }
            Action::ClearMarkers => {
                self.markers.markers.clear();
                let _ = self.markers.save();
                self.hint = "已清空地图标记".into();
            }
            Action::RecordParking => {
                self.parking.record(self.view_lat, self.view_lon, "停车点".into());
                let _ = self.parking.save();
                self.hint = "已记录停车点（中心位置）".into();
            }
            Action::ClearParking => {
                self.parking.clear();
                let _ = self.parking.save();
                self.hint = "已清除停车点".into();
            }
            Action::TransitPlan => {
                let (from, to) = match (self.route_from, self.route_to) {
                    (Some(a), Some(b)) => (a, b),
                    _ => { self.hint = "公交规划：请先在地图选起点和终点".into(); return; }
                };
                let idx = match self.transport_index.as_ref() {
                    Some(i) => i,
                    None => { self.hint = "当前地图没有公交索引".into(); return; }
                };
                match crate::route::transit_planner::plan_with_gtfs(idx, from, to, 800.0, self.gtfs.as_ref()) {
                    Some(p) => {
                        self.hint = format!("公交方案：{} 段，约 {:.0} 分钟",
                            p.legs.len(), p.total_time_sec / 60.0);
                        self.transit_plan = Some(p);
                    }
                    None => { self.hint = "未找到公交方案（800m 内无站点或不连通）".into(); }
                }
            }
            Action::AvoidHere => {
                let key = format!("{}{}", settings::K_AVOID, "points");
                let mut list = self.settings.get(&key, "");
                let entry = format!("{:.5},{:.5}", self.view_lat, self.view_lon);
                if !list.split(';').any(|s| s == entry) {
                    if !list.is_empty() { list.push(';'); }
                    list.push_str(&entry);
                    self.settings.put(&key, &list);
                }
                self.need_save = true;
                self.hint = format!("已避让中心附近道路（{} 处），重新计算路线生效", list.split(';').count());
            }
            Action::ClearAvoid => {
                self.settings.remove(&format!("{}{}", settings::K_AVOID, "points"));
                self.need_save = true;
                self.hint = "已清空避让点".into();
            }
            Action::AlongRoute(cat) => {
                let route = match self.route.clone() {
                    Some(r) => r,
                    None => { self.hint = "请先计算路线，再沿路线搜索".into(); return; }
                };
                let pois: Vec<_> = match self.poi_index.as_ref() {
                    Some(idx) => idx.pois.iter().filter(|p| {
                        p.subcategory.eq_ignore_ascii_case(&cat) || p.category.eq_ignore_ascii_case(&cat)
                    }).cloned().collect(),
                    None => { self.hint = "未加载 POI 索引".into(); return; }
                };
                let hits = crate::map::along::search_along(&pois, &route, 300.0, 30);
                self.poi_results = hits.iter().map(|h| h.poi.clone()).collect();
                self.show_results = !hits.is_empty();
                self.hint = format!("沿路线找到 {} 个{}（300m 内）", hits.len(), cat);
            }
            Action::UseAltRoute(i) => {
                if let Some((_, r)) = self.alt_routes.get(i) {
                    self.route = Some(r.clone());
                    self.route_exists = true;
                    self.hint = format!("已切换到方案{}", i + 2);
                    if let Some(vr) = self.voice_router.as_mut() { vr.reset(); }
                }
            }
            Action::ReverseRoute => {
                if let (Some(a), Some(b)) = (self.route_from, self.route_to) {
                    self.route_from = Some(b);
                    self.route_to = Some(a);
                    self.compute_route();
                } else { self.hint = "请先选择起终点".into(); }
            }
            Action::StartRecording => {
                if self.track_rec.is_on() {
                    let dir = self.settings.get(settings::K_GPXDIR, "gpx");
                    match self.track_rec.stop() {
                        Some(_) => {
                            let name = format!("track-{}.gpx", chrono_stamp());
                            match self.track_rec.save(&dir, &name) {
                                Ok(p) => self.hint = format!("轨迹已保存: {}", p),
                                Err(e) => self.hint = format!("保存失败: {}", e),
                            }
                        }
                        None => self.hint = "轨迹点不足（<2），已丢弃".into(),
                    }
                } else {
                    self.track_rec.start();
                    self.hint = "开始记录轨迹".into();
                    self.voice.say("开始记录轨迹");
                }
            }
            Action::ImportGpx => {
                self.dialog = Some(Dialog::Input {
                    title: "导入 GPX".into(),
                    prompt: "输入 GPX 文件路径（轨迹/收藏均可）：".into(),
                    key: "__import_gpx".into(),
                });
            }
            Action::SaveRouteGpx => {
                if let Some(r) = &self.route {
                    let xml = crate::data::gpx::save_route_xml(r);
                    let dir = self.settings.get(settings::K_GPXDIR, "gpx");
                    let name = format!("route-{}.gpx", chrono_stamp());
                    let _ = std::fs::create_dir_all(&dir);
                    let path = std::path::Path::new(&dir).join(&name);
                    match std::fs::write(&path, xml) {
                        Ok(_) => self.hint = format!("路线已导出: {}", path.display()),
                        Err(e) => self.hint = format!("导出失败: {}", e),
                    }
                } else { self.hint = "请先计算路线".into(); }
            }
            Action::MeasureMode(m) => {
                self.measure = if m == "off" { None } else { Some(m) };
                self.measure_points.clear();
            }
            Action::Fullscreen => { /* 由 eframe 处理 */ }
            Action::Help => self.dialog = Some(Dialog::Help),
            Action::About => self.dialog = Some(Dialog::About),
            Action::Quit => {}
            Action::SettingsDialog => self.dialog = Some(Dialog::Settings),
            Action::RoutePrefs => self.dialog = Some(Dialog::RoutePrefs),
            Action::MapPrefsDialog => self.dialog = Some(Dialog::MapPrefs),
            Action::StyleDialog => self.dialog = Some(Dialog::Style),
            Action::StageDialog => { self.hint = "3D 视图设置：待接入".into(); }
            Action::RegionDialog => self.dialog = Some(Dialog::Region),
            Action::FavAddHere => {
                let mut e = crate::data::favorites::FavoriteEntry::new("", self.view_lat, self.view_lon);
                e.name = format!("收藏 {:.4},{:.4}", self.view_lat, self.view_lon);
                self.fav_dialog_idx = None;
                if self.favorites.add(e) { self.save_favorites(); }
                self.hint = "已把地图中心加入收藏".into();
            }
            Action::FavList => { self.show_fav_list = !self.show_fav_list; }
            Action::FavExport => {
                let xml = self.favorites.export_group(crate::data::favorites::DEFAULT_GROUP);
                let path = "favorites-export.gpx";
                match std::fs::write(path, xml) {
                    Ok(_) => self.hint = format!("收藏已导出: {}", path),
                    Err(e) => self.hint = format!("导出失败: {}", e),
                }
            }
            Action::FavAddDialog => self.dialog = Some(Dialog::FavAdd),
            Action::FavGroupDialog => self.dialog = Some(Dialog::Input {
                title: "新增收藏分组".into(),
                prompt: "输入分组名称（保存后可在收藏列表中按分组管理）：".into(),
                key: "__fav_group_new".into(),
            }),
            Action::AlarmDialog => self.dialog = Some(Dialog::Alarm),
            Action::GpxImport => {
                self.dialog = Some(Dialog::Input {
                    title: "导入 GPX 轨迹".into(),
                    prompt: "输入 GPX 文件路径：".into(),
                    key: "__import_gpx".into(),
                });
            }
            Action::GpxSimulate => {
                if self.gpx_points.len() >= 2 {
                    // 用 to_route() 生成带 cum/total_distance 的路线，避免进度被钳死在 0
                    let gf = crate::data::gpx::GpxFile {
                        name: String::new(), points: self.gpx_points.clone(),
                        waypoints: Vec::new(), stats: self.gpx_stats.clone(),
                    };
                    if let Some(r) = gf.to_route() {
                        self.road_graph = Some(crate::route::astar::RoadGraph::default());
                        self.route_exists = true;
                        self.route = Some(r);
                        self.nav_state = crate::model::route::NavState::default();
                        self.navigating = true;
                        self.follow = true;
                        if let Some(vr) = self.voice_router.as_mut() { vr.reset(); vr.start(); }
                        self.last_voice_tick = Some(std::time::Instant::now());
                        // 精确插值定位源：按 GPX 时间轴推进，产生 fix_valid 的 NMEA
                        let timeline = crate::gps::TrackTimeline::new(&self.gpx_points);
                        self.reader = Some(crate::gps::start_track_playback(
                            self.gpx_points.clone(), crate::gps::TrackPlayOptions::default()));
                        self.hint = format!("沿轨迹精确回放已启动（{} 点 / {:.0}s / {:.0}m）",
                            self.gpx_points.len(), timeline.duration, self.gpx_stats.distance);
                    } else { self.hint = "轨迹点不足，无法生成路线".into(); }
                } else { self.hint = "请先导入 GPX 轨迹".into(); }
            }
            Action::GpxClear => {
                self.gpx_points.clear();
                self.gpx_stats = crate::data::gpx::GpxStats::default();
                self.hint = "已清除 GPX 轨迹".into();
            }
            Action::GpxInfo => {
                let d = self.gpx_stats.distance;
                let t = self.gpx_stats.duration;
                self.dialog = Some(Dialog::Message {
                    title: "轨迹信息".into(),
                    body: format!("点数: {}\n距离: {:.0} m\n时长: {:.0} s\n爬升: {:.0} m / 下降: {:.0} m\n均速: {:.1} m/s",
                        self.gpx_points.len(), d, t, self.gpx_stats.ascent, self.gpx_stats.descent, self.gpx_stats.avg_speed),
                });
            }
            Action::None => {}
        }
    }

    fn input(&mut self, ctx: &egui::Context) {
        // 快捷键
        ctx.input(|i| {
            if i.key_pressed(egui::Key::F) && i.modifiers.ctrl { self.search_open = true; }
            if i.key_pressed(egui::Key::B) && i.modifiers.ctrl { self.handle_action(Action::OrientationCycle); }
            if i.key_pressed(egui::Key::Comma) && i.modifiers.ctrl { self.dialog = Some(Dialog::Settings); }
            if i.key_pressed(egui::Key::Plus) || i.key_pressed(egui::Key::Equals) { self.zoom = (self.zoom + 0.6).min(20.0); self.follow = false; }
            if i.key_pressed(egui::Key::Minus) { self.zoom = (self.zoom - 0.6).max(2.0); self.follow = false; }
            if i.key_pressed(egui::Key::ArrowLeft) { self.view_lon -= 0.01; self.follow = false; }
            if i.key_pressed(egui::Key::ArrowRight) { self.view_lon += 0.01; self.follow = false; }
            if i.key_pressed(egui::Key::ArrowUp) { self.view_lat += 0.01; self.follow = false; }
            if i.key_pressed(egui::Key::ArrowDown) { self.view_lat -= 0.01; self.follow = false; }
        });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        // OsmAnd 手机版主题：明暗 + 配置文件强调色（全局注入 egui visuals）
        let night_ui = crate::core::daynight::is_night(
            &self.settings.get(settings::K_DAYNIGHT, "auto"),
            self.settings.get_int("map.tzOffset", 8) as i32);
        let accent = crate::ui::theme::Accent::from_vehicle(&self.settings.get(settings::K_VEHICLE, "car"));
        let theme = if night_ui { crate::ui::theme::Theme::Dark } else { crate::ui::theme::Theme::Light };
        let palette = crate::ui::theme::Palette::for_mode(theme, accent);
        crate::ui::theme::install(ctx, &palette);
        self.palette = palette;
        let pal = self.palette;
        self.drain_gps();
        // OsmAnd 手机版 Back 分层拦截：对话框 → 抽屉 → 搜索 → 右键菜单 → 结果卡 → 退出提示
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.dialog.is_some() { self.dialog = None; }
            else if self.quickwheel_open { self.quickwheel_open = false; }
            else if self.dashboard_open { self.dashboard_open = false; }
            else if self.menu_open { self.menu_open = false; }
            else if self.search_open { self.search_open = false; }
            else if self.context_menu.is_some() { self.context_menu = None; }
            else if self.show_results { self.show_results = false; }
            else { self.hint = "再次按 Esc 退出".into(); }
        }
        self.input(ctx);
        // render.xml 条件分支上下文（昼夜 / 道路风格 / 出行方式）
        crate::map::render::set_render_context(crate::map::style_engine::RenderContext {
            night: crate::core::daynight::is_night(
                &self.settings.get(settings::K_DAYNIGHT, "auto"),
                self.settings.get_int("map.tzOffset", 8) as i32),
            road_style: self.settings.get("map.roadStyle", ""),
            app_mode: self.settings.get(settings::K_VEHICLE, "car"),
        });
        // 在线瓦片/地形后台下载完成 → 重绘以显示新纹理
        if self.layers.poll_downloads() { ctx.request_repaint(); }

        // 地图下载进度
        if let Some(ev) = self.downloader.poll() {
            match ev {
                crate::data::downloader::DownloadEvent::Progress { name, done, total } => {
                    self.download_progress = Some((name, done, total));
                }
                crate::data::downloader::DownloadEvent::Done { name, .. } => {
                    self.hint = format!("已安装地图: {}", name);
                    self.download_progress = None;
                }
                crate::data::downloader::DownloadEvent::Failed { name, error } => {
                    self.hint = format!("下载 {} 失败: {}", name, error);
                    self.download_progress = None;
                }
            }
        }
        // 在线地名搜索结果（Photon）
        if let Some(res) = self.geocoder.poll() {
            if !res.reverse && res.query == self.search_text {
                self.online_places = res.places.clone();
                if !res.places.is_empty() {
                    self.show_results = true;
                    self.hint = format!("在线补充 {} 个地名", res.places.len());
                } else if let Some(e) = res.error {
                    self.hint = format!("在线搜索不可用: {}", e);
                }
            }
        }
        // OSRM 在线路由结果（仅接受与当前终点一致的结果，避免过期）
        if let Some(res) = self.osrm.poll() {
            if self.route_to.is_some() && res.to == self.route_to.unwrap() {
                match res.route {
                    Ok(r) => {
                        self.hint = format!("OSRM 路线: {} 点, {:.0} m, {:.0} 秒",
                                            r.points.len(), r.total_distance, r.total_time);
                        self.route_exists = true;
                        self.route = Some(r);
                        self.navigating = false;
                        self.nav_state = crate::model::route::NavState::default();
                    }
                    Err(e) => self.hint = e,
                }
            }
        }

        // 新增收藏分组
        let new_group = self.settings.get("__fav_group_new", "");
        if !new_group.is_empty() {
            self.settings.remove("__fav_group_new");
            let name = new_group.trim().to_string();
            if !name.is_empty() && !self.favorites.groups.iter().any(|g| g.name == name) {
                let color = self.favorites.next_color();
                self.favorites.groups.push(crate::data::favorites::Group {
                    name: name.clone(), color, hidden: false,
                });
                self.save_favorites();
                self.hint = format!("已新增分组: {}", name);
            } else {
                self.hint = "分组名无效或已存在".into();
            }
            self.dialog = None;
            self.need_save = true;
        }

        // 收藏添加对话框：保存 / 取消
        if self.settings.get("__fav_save", "") == "1" {
            self.settings.remove("__fav_save");
            let name = self.settings.get("__fav_name", "");
            let desc = self.settings.get("__fav_desc", "");
            let group = self.settings.get("__fav_group", "默认");
            let fav_lat = self.settings.get("__fav_lat", "").parse::<f64>().unwrap_or(self.view_lat);
            let fav_lon = self.settings.get("__fav_lon", "").parse::<f64>().unwrap_or(self.view_lon);
            let mut e = crate::data::favorites::FavoriteEntry::new(&name, fav_lat, fav_lon);
            e.desc = desc;
            if !group.trim().is_empty() { e.group = group.trim().to_string(); }
            if self.favorites.add(e) {
                self.save_favorites();
                self.hint = format!("已收藏: {}", name);
            } else {
                self.hint = "该位置已有同名收藏".into();
            }
            for k in ["__fav_name", "__fav_desc", "__fav_group", "__fav_lat", "__fav_lon"] { self.settings.remove(k); }
            self.dialog = None;
            self.need_save = true;
        } else if self.settings.get("__fav_cancel", "") == "1" {
            self.settings.remove("__fav_cancel");
            for k in ["__fav_name", "__fav_desc", "__fav_group", "__fav_lat", "__fav_lon"] { self.settings.remove(k); }
            self.dialog = None;
        }

        // 设置面板的 POI 类别快搜
        let poi_quick = self.settings.get("__poi_quick", "");
        if !poi_quick.is_empty() {
            self.settings.remove("__poi_quick");
            self.dialog = None;
            self.search_text = poi_quick.clone();
            self.do_search(&poi_quick);
            self.need_save = true;
        }

        // 设置面板请求输入自定义 XYZ URL
        if self.settings.get("__xyz_prompt", "") == "1" {
            self.settings.remove("__xyz_prompt");
            self.dialog = Some(crate::ui::dialogs::Dialog::Input {
                title: "自定义 XYZ 瓦片源".into(),
                prompt: "输入 URL 模板（需含 {z}/{x}/{y}，可选 {s} 子域）：".into(),
                key: "__xyz_url".into(),
            });
            self.need_save = true;
        }
        let xyz_url = self.settings.get("__xyz_url", "");
        if !xyz_url.is_empty() {
            self.settings.remove("__xyz_url");
            if self.layers.tiles.set_custom_source(&xyz_url) {
                self.settings.put("tile.customUrl", &xyz_url);
                self.settings.put(settings::K_TILE, "custom");
                self.layers.clear_textures();
                self.hint = "自定义 XYZ 源已启用".into();
            } else {
                self.hint = "XYZ URL 必须包含 {z}/{x}/{y}".into();
            }
            self.need_save = true;
        }

        // 设置面板请求打开本地 MBTiles
        if self.settings.get("__mbtiles_prompt", "") == "1" {
            self.settings.remove("__mbtiles_prompt");
            self.dialog = Some(crate::ui::dialogs::Dialog::Input {
                title: "打开 MBTiles 瓦片库".into(),
                prompt: "输入 .mbtiles 文件完整路径：".into(),
                key: "__mbtiles_path".into(),
            });
            self.need_save = true;
        }
        let mb_path = self.settings.get("__mbtiles_path", "");
        if !mb_path.is_empty() {
            self.settings.remove("__mbtiles_path");
            match self.layers.tiles.register_mbtiles(&mb_path) {
                Ok(src) => {
                    let id = src.id.clone();
                    let name = src.name.clone();
                    let mut list = self.settings.get(settings::K_MBTILES, "");
                    if !list.split(';').any(|p| p == mb_path) {
                        if !list.is_empty() { list.push(';'); }
                        list.push_str(&mb_path);
                        self.settings.put(settings::K_MBTILES, &list);
                    }
                    self.settings.put(settings::K_TILE, &id);
                    self.layers.clear_textures();
                    self.hint = format!("MBTiles 已启用：{}", name);
                }
                Err(e) => self.hint = format!("MBTiles 打开失败：{}", e),
            }
            self.need_save = true;
        }

        // 导航中：每 200ms 用真实 Navigator 推进进度 + 喂播报路由（对齐 nav-desktop onTick 200ms）
        if self.navigating {
            let tick = self.last_voice_tick.get_or_insert_with(std::time::Instant::now);
            if tick.elapsed() >= std::time::Duration::from_millis(200) {
                *tick = std::time::Instant::now();
                if let Some(route) = self.route.as_mut() {
                    let speed = self.gps.speed_kmh / 3.6;
                    // 有 GPS 定位用真实位置，否则沿路线模拟推进（便于无 GPS 时验证分级播报）
                    if self.gps.fix_valid {
                        crate::route::navigator::apply_nearest(route, self.gps.latitude, self.gps.longitude);
                        self.nav_state = crate::route::navigator::update(route, self.gps.latitude, self.gps.longitude, speed);
                    } else {
                        // 模拟推进：沿路线按速度前进（cum 插值找经纬度）
                        let new_along = (self.nav_state.along_dist + speed * 0.2).min(route.total_distance);
                        self.nav_state = crate::route::navigator::update(route, 0.0, 0.0, speed);
                        self.nav_state.along_dist = new_along;
                        self.nav_state.dist_remaining = (route.total_distance - new_along).max(0.0);
                        self.nav_state.dist_to_next = (route.maneuvers.first()
                            .map(|m| m.dist_from_start).unwrap_or(0.0) - new_along).max(0.0);
                        self.nav_state.eta_sec = if speed > 0.5 { self.nav_state.dist_remaining / speed } else { 0.0 };
                    }
                    // 告警：直接用 Navigator 挑出的最值得提示的一个
                    if let Some(a) = self.nav_state.alarm.clone() {
                        self.nav_state.alarm_dist = a.dist_to;
                    }
                    if let Some(router) = self.voice_router.as_mut() {
                        router.update(route, &self.nav_state, self.nav_state.dist_remaining, speed);
                    }
                }
                // 偏航自动重规划：连续 8 tick（约 1.6s）偏离且距上次 >8s 则从当前位置重算
                if self.nav_state.off_route {
                    self.off_route_ticks += 1;
                } else {
                    self.off_route_ticks = 0;
                }
                let cooldown_ok = self.last_replan
                    .map(|t| t.elapsed() >= std::time::Duration::from_secs(8))
                    .unwrap_or(true);
                if self.off_route_ticks >= 8 && cooldown_ok && self.gps.fix_valid {
                    if let Some(_to) = self.route_to {
                        self.route_from = Some((self.gps.latitude, self.gps.longitude));
                        self.vias.clear();
                        self.last_replan = Some(std::time::Instant::now());
                        self.off_route_ticks = 0;
                        self.compute_route();
                        if let Some(r) = self.route.as_mut() {
                            crate::route::navigator::apply_nearest(r, self.gps.latitude, self.gps.longitude);
                        }
                        if let Some(vr) = self.voice_router.as_mut() { vr.reset(); vr.start(); }
                        self.voice.say("已偏离路线，正在重新规划");
                        self.hint = "偏航，已自动重新规划路线".into();
                    }
                }
                // 导航自动缩放：速度越高视野越远，平滑过渡避免跳变
                if self.follow && self.settings.get_bool(settings::K_AUTOSCALE, true) {
                    let kmh = self.gps.speed_kmh as f64;
                    let target = if kmh < 20.0 { 17.0 }
                                 else if kmh < 50.0 { 16.0 }
                                 else if kmh < 90.0 { 15.0 }
                                 else { 14.0 };
                    let delta = target - self.zoom;
                    if delta.abs() > 0.05 { self.zoom += delta * 0.3; }
                }
            }
        }

        // 剪贴板输出（egui 只能通过 ctx.output 写）
        let clip = self.settings.get("__clipboard", "");
        if !clip.is_empty() {
            self.settings.remove("__clipboard");
            ctx.output_mut(|o| o.copied_text = clip);
        }
        // 离屏地形高程图导出：按当前视野采样 128×128 高程网格
        let terrain_path = self.settings.get("__export_terrain_png", "");
        if !terrain_path.is_empty() {
            self.settings.remove("__export_terrain_png");
            const W: usize = 128;
            const H: usize = 128;
            let mut grid = vec![0.0f32; W * H];
            for j in 0..H {
                for i in 0..W {
                    let sx = i as f64 / W as f64 * 800.0;
                    let sy = j as f64 / H as f64 * 600.0;
                    let proj = crate::model::proj::Proj::new(self.view_lat, self.view_lon,
                        self.zoom, 0.0, 800.0, 600.0);
                    let lat = proj.lat_of(sx, sy);
                    let lon = proj.lon_of(sx, sy);
                    grid[j * W + i] = self.layers.terrain.height_at_cached(lat, lon, self.zoom).unwrap_or(0.0);
                }
            }
            match crate::map::terrain_export::export_grid_png(&terrain_path, &grid,
                W as u32, H as u32, crate::map::terrain_export::TerrainExportMode::Hillshade) {
                Ok(_) => self.hint = format!("已离屏导出地形图: {}", terrain_path),
                Err(e) => self.hint = format!("地形图导出失败: {}", e),
            }
        }
        // 导出地图 PNG 路径提交（离屏渲染，不依赖屏幕快照）
        let png_path = self.settings.get("__export_png", "");
        if !png_path.is_empty() {
            self.settings.remove("__export_png");
            let gps = self.gps.clone();
            let route_points: Vec<(f64, f64)> = self.route.as_ref()
                .map(|r| r.points.iter().map(|p| (p.0, p.1)).collect())
                .unwrap_or_default();
            let input = crate::core::offscreen_map::OffscreenMapInput {
                view_lat: self.view_lat,
                view_lon: self.view_lon,
                zoom: self.zoom,
                width: 1024,
                height: 1024,
                obf_file: None,
                obf_objects: &self.obf_loaded,
                gps_lat: if gps.fix_valid { Some(gps.latitude) } else { None },
                gps_lon: if gps.fix_valid { Some(gps.longitude) } else { None },
                route_points: &route_points,
                night: crate::core::daynight::is_night(
                    &self.settings.get(settings::K_DAYNIGHT, "auto"),
                    self.settings.get_int("map.timezone", 8)),
            };
            match crate::core::offscreen_map::render_to_png(&png_path, &input) {
                Ok(_) => self.hint = format!("已导出离屏地图 PNG: {}", png_path),
                Err(e) => self.hint = format!("导出失败: {}", e),
            }
        }
        // 按坐标定位输入提交
        let coord = self.settings.get("__goto_coord", "");
        if !coord.is_empty() {
            self.settings.remove("__goto_coord");
            let parts: Vec<&str> = coord.split(',').map(str::trim).collect();
            if parts.len() == 2 {
                if let (Ok(lat), Ok(lon)) = (parts[0].parse::<f64>(), parts[1].parse::<f64>()) {
                    if (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon) {
                        self.view_lat = lat;
                        self.view_lon = lon;
                        self.follow = false;
                        self.hint = format!("已定位到 {:.5},{:.5}", lat, lon);
                    } else { self.hint = "纬度范围 -90..90，经度 -180..180".into(); }
                } else { self.hint = "坐标格式无效，应为 纬度,经度".into(); }
            } else { self.hint = "请输入 纬度,经度（逗号分隔）".into(); }
        }
        // GPS 定位源输入对话框提交后真正连接
        let serial = self.settings.get("gps.serial", "");
        if !serial.is_empty() && self.settings.get("__gps_applied", "") != serial {
            match crate::gps::connect_serial(&serial) {
                Ok(r) => { self.reader = Some(r); self.hint = format!("串口定位已连接: {}", serial); }
                Err(e) => self.hint = format!("串口定位失败: {}", e),
            }
            self.settings.put("__gps_applied", &serial);
        }
        let udp_port = self.settings.get("gps.udpPort", "");
        if !udp_port.is_empty() && self.settings.get("__udp_applied", "") != udp_port {
            match udp_port.parse::<u16>() {
                Ok(p) => match crate::gps::connect_udp(p) {
                    Ok(r) => { self.reader = Some(r); self.hint = format!("UDP 定位已连接: {}", p); }
                    Err(e) => self.hint = format!("UDP 定位失败: {}", e),
                },
                Err(_) => self.hint = "UDP 端口必须是 0-65535 的数字".into(),
            }
            self.settings.put("__udp_applied", &udp_port);
        }

        // OBF 路径输入对话框提交后加载
        let load_path = self.settings.get("__load_obf", "");
        if !load_path.is_empty() {
            self.settings.remove("__load_obf");
            self.settings.put(settings::K_MAPDIR, &load_path);
            self.load_obf(&load_path);
            self.need_save = true;
        }
        // GPX 导入对话框提交后加载
        let gpx_path = self.settings.get("__import_gpx", "");
        if !gpx_path.is_empty() {
            self.settings.remove("__import_gpx");
            self.settings.put(settings::K_GPXDIR, std::path::Path::new(&gpx_path)
                .parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default().as_str());
            match crate::data::gpx::GpxFile::load(&gpx_path) {
                Ok(g) => {
                    self.hint = format!("GPX 已导入: {} 点, {:.0} m", g.points.len(), g.stats.distance);
                    if !g.points.is_empty() {
                        self.view_lat = g.points[0].lat;
                        self.view_lon = g.points[0].lon;
                        self.follow = false;
                    }
                    self.gpx_stats = g.stats;
                    self.gpx_points = g.points;
                    self.settings.put_bool(settings::K_GPX_SHOW, true);
                }
                Err(e) => self.hint = format!("GPX 导入失败: {}", e),
            }
            self.need_save = true;
        }

        let screen = ctx.screen_rect();
        let w = screen.width() as i32;
        let h = screen.height() as i32;
        let rects: Rects = chrome::compute(w, h, self.chrome_state());

        // 1. 全屏地图
        area("map_canvas")
            .order(egui::Order::Background)
            .fixed_pos(egui::pos2(0.0, 0.0))
            .show(ctx, |ui| {
                let (_, resp) = ui.allocate_exact_size(egui::vec2(w as f32, h as f32), egui::Sense::click_and_drag());
                let p = ui.painter();
                p.rect_filled(screen, 0.0, egui::Color32::from_gray(28));
                let layer_style = crate::ui::panels::LayerStyle {
                    source: self.settings.get(settings::K_TILE, ""),
                    show_hillshade: self.settings.get_bool(settings::K_HILLSHADE, false),
                    show_contours: self.settings.get_bool(settings::K_CONTOURS, false),
                    strength: self.settings.get_f64(settings::K_HILL_STRENGTH, 1.0),
                    zf: self.settings.get_f64(settings::K_HILL_Z, 1.0),
                    enabled_3d: self.settings.get_bool(settings::K_3D, false),
                    pitch: self.settings.get_int(settings::K_3D_PITCH, 45) as f64,
                    yaw: self.rotate,
                    exag: self.settings.get_f64(settings::K_3D_EXAG, 1.0),
                    wireframe: self.settings.get_bool(settings::K_3D_WIRE, false),
                    texture_3d: self.settings.get_bool(settings::K_3D_TEXTURE, true),
                };
                crate::ui::panels::map_canvas(ui, &self.gps, self.view_lat, self.view_lon, self.zoom, self.follow, &self.measure, &self.measure_points, &self.obf_loaded, &self.obf_rules, &self.route_from, &self.route_to, &self.vias, &self.route, &self.poi_results, &self.selected_poi, &self.favorites, &self.gpx_points, &self.track_rec, self.settings.get_bool(settings::K_FAV_SHOW, false), self.settings.get_bool(settings::K_GPX_SHOW, false), self.show_grid,
                    &self.settings.get(settings::K_GRID_MODE, "wgs84"),
                    crate::core::daynight::is_night(
                        &self.settings.get(settings::K_DAYNIGHT, "auto"),
                        self.settings.get_int("map.timezone", 8)),
                    &mut self.layers, &layer_style, &self.markers.markers, &self.parking.spots);

                // 地图拖拽：3D 下 Shift+拖动调俯仰、Ctrl+拖动旋转，否则平移
                if resp.dragged() {
                    let d = resp.drag_delta();
                    let modifiers = ui.ctx().input(|i| i.modifiers);
                    if modifiers.shift && self.settings.get_bool(settings::K_3D, false) {
                        let pitch = self.settings.get_int(settings::K_3D_PITCH, 45)
                            - (d.y as i32) / 2;
                        self.settings.put_int(settings::K_3D_PITCH, pitch.clamp(10, 85));
                        self.need_save = true;
                    } else if modifiers.ctrl && self.settings.get_bool(settings::K_3D, false) {
                        self.rotate = (self.rotate + d.x as f64 * 0.5).rem_euclid(360.0);
                    } else {
                        let deg_per_px = 360.0 / (256.0 * 2f64.powf(self.zoom));
                        self.view_lon -= d.x as f64 * deg_per_px;
                        self.view_lat += d.y as f64 * deg_per_px;
                        self.follow = false;
                    }
                }
                // 右键上下文菜单：记录位置 + 反算经纬度
                if resp.secondary_clicked() {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        let proj = crate::model::proj::Proj::new(self.view_lat, self.view_lon, self.zoom, 0.0, w as f32, h as f32);
                        let (lat, lon) = if self.settings.get_bool(settings::K_3D, false) {
                            let cam = crate::map::perspective::Perspective::new_yaw(
                                screen.center().x as f64, screen.center().y as f64, h as f64,
                                self.settings.get_int(settings::K_3D_PITCH, 45) as f64,
                                self.rotate,
                                self.settings.get_f64(settings::K_3D_EXAG, 1.0),
                                self.zoom, self.view_lat);
                            let (dx, dy) = cam.unproject(pos.x as f64, pos.y as f64);
                            (proj.lat_of(dx + screen.center().x as f64, dy + screen.center().y as f64),
                             proj.lon_of(dx + screen.center().x as f64, dy + screen.center().y as f64))
                        } else {
                            (proj.lat_of(pos.x as f64, pos.y as f64),
                             proj.lon_of(pos.x as f64, pos.y as f64))
                        };
                        self.context_menu = Some((pos.x, pos.y, lat, lon));
                    }
                }
                // 长按地图（OsmAnd ContextMenuLayer.onLongPressEvent）：按下 >500ms 且未拖动时弹上下文菜单
                let pointer_down = ctx.input(|i| i.pointer.button_down(egui::PointerButton::Primary));
                if resp.hovered() && pointer_down {
                    if self.press_start.is_none() { self.press_start = Some(std::time::Instant::now()); }
                } else {
                    self.press_start = None;
                    self.long_press_done = false;
                }
                let long_press = self.press_start
                    .map(|t| t.elapsed() >= std::time::Duration::from_millis(500) && !self.long_press_done)
                    .unwrap_or(false);
                if long_press {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        // 区分：在地图正中央 100×100 范围长按 → 弹 QuickActions 轮盘；
                        // 其它位置长按 → 弹选址 context_menu（保持原行为）
                        let center = screen.center();
                        let in_center_zone = (pos.x - center.x).abs() < 50.0 && (pos.y - center.y).abs() < 50.0;
                        let held_600ms = self.press_start
                            .map(|t| t.elapsed() >= std::time::Duration::from_millis(600))
                            .unwrap_or(false);
                        if in_center_zone && held_600ms {
                            // QuickActions 轮盘
                            self.quickwheel_open = true;
                            self.long_press_done = true;
                        } else {
                            let proj = crate::model::proj::Proj::new(self.view_lat, self.view_lon,
                                self.zoom, 0.0, w as f32, h as f32);
                            let lat = proj.lat_of(pos.x as f64, pos.y as f64);
                            let lon = proj.lon_of(pos.x as f64, pos.y as f64);
                            self.context_menu = Some((pos.x, pos.y, lat, lon));
                            self.hint = format!("长按选址 {:.5}°N {:.5}°E", lat, lon);
                            self.long_press_done = true;
                        }
                    }
                }
                // 地图点击：测量落点优先，否则拾取起终点
                if resp.clicked() {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        let proj = crate::model::proj::Proj::new(self.view_lat, self.view_lon, self.zoom, 0.0, w as f32, h as f32);
                        let (lat, lon) = if self.settings.get_bool(settings::K_3D, false) {
                            let cam = crate::map::perspective::Perspective::new_yaw(
                                screen.center().x as f64, screen.center().y as f64, h as f64,
                                self.settings.get_int(settings::K_3D_PITCH, 45) as f64,
                                self.rotate,
                                self.settings.get_f64(settings::K_3D_EXAG, 1.0),
                                self.zoom, self.view_lat);
                            let (dx, dy) = cam.unproject(pos.x as f64, pos.y as f64);
                            (proj.lat_of(dx + screen.center().x as f64, dy + screen.center().y as f64),
                             proj.lon_of(dx + screen.center().x as f64, dy + screen.center().y as f64))
                        } else {
                            (proj.lat_of(pos.x as f64, pos.y as f64),
                             proj.lon_of(pos.x as f64, pos.y as f64))
                        };
                        // 要素信息：点击处最近 POI（150m 内）
                        if let Some(idx) = &self.poi_index {
                            let mut best: Option<(&crate::map::obf_poi::Poi, f64)> = None;
                            for p in &idx.pois {
                                let d = crate::map::measure::haversine((lat, lon), (p.lat, p.lon));
                                if d < 150.0 && best.map(|(_, bd)| d < bd).unwrap_or(true) { best = Some((p, d)); }
                            }
                            if let Some((p, _)) = best {
                                self.feature_info = Some((p.lat, p.lon, format!("{} · {} · {}", p.display_name(), p.kind(), p.category)));
                            } else { self.feature_info = None; }
                        }
                        if self.measure.is_some() {
                            self.measure_points.push((lat, lon));
                        } else {
                            match self.picking.take() {
                                Some(p) if p == "via" => {
                                    self.vias.push((lat, lon));
                                    self.hint = format!("途经点 {}: ({:.5},{:.5})", self.vias.len(), lat, lon);
                                }
                                Some(p) if p == "from" => {
                                    self.route_from = Some((lat, lon));
                                    self.hint = format!("起点: ({:.5},{:.5}) — 请选终点", lat, lon);
                                }
                                Some(p) if p == "to" => {
                                    self.route_to = Some((lat, lon));
                                    self.hint = format!("终点: ({:.5},{:.5}) — 计算路线中…", lat, lon);
                                    self.compute_route();
                                }
                                _ => {}
                            }
                        }
                    }
                }
            });

        // 地图右键上下文菜单
        if let Some((mx, my, lat, lon)) = self.context_menu {
            let mut close = false;
            let menu_pos = egui::pos2(mx.min(ctx.screen_rect().right() - 170.0), my.min(ctx.screen_rect().bottom() - 230.0));
            let resp = egui::Window::new("map_context")
                .id(egui::Id::new("map_context_menu"))
                .fixed_pos(menu_pos).resizable(false).collapsible(false)
                .title_bar(false)
                .show(ctx, |ui| {
                    ui.set_width(160.0);
                    if ui.button("设为起点").clicked() { self.route_from = Some((lat, lon)); close = true; }
                    if ui.button("设为终点").clicked() { self.route_to = Some((lat, lon)); self.compute_route(); close = true; }
                    if ui.button("添加途经点").clicked() { self.vias.push((lat, lon)); close = true; }
                    if ui.button("加入收藏").clicked() {
                        self.settings.put("__fav_lat", &format!("{}", lat));
                        self.settings.put("__fav_lon", &format!("{}", lon));
                        self.dialog = Some(Dialog::FavAdd); close = true;
                    }
                    if ui.button("以此为中心").clicked() { self.view_lat = lat; self.view_lon = lon; close = true; }
                    if ui.button("复制坐标").clicked() {
                        let s = crate::core::grid::format_label(lat, lon,
                            crate::core::grid::GridMode::from_str(&self.settings.get(settings::K_GRID_MODE, "wgs84")));
                        ctx.output_mut(|o| o.copied_text = s); close = true;
                    }
                    if ui.button("要素信息").clicked() {
                        self.feature_info = Some((lat, lon, format!("{:.5}°N {:.5}°E", lat, lon)));
                        close = true;
                    }
                    if ui.button("从此搜索").clicked() { self.search_text = format!("{:.5},{:.5}", lat, lon); close = true; }
                });
            let clicked_outside = ctx.input(|i| i.pointer.button_clicked(egui::PointerButton::Primary))
                && resp.map(|r| !r.response.hovered()).unwrap_or(true);
            if close || clicked_outside { self.context_menu = None; }
        }

        // 要素信息卡（点击 POI 后显示）
        if let Some((lat, lon, desc)) = self.feature_info.clone() {
            let resp = egui::Window::new("feature_info")
                .id(egui::Id::new("feature_info_card"))
                .fixed_pos(egui::pos2(20.0, 70.0)).resizable(false).collapsible(false)
                .title_bar(false)
                .show(ctx, |ui| {
                    ui.set_width(260.0);
                    ui.label(egui::RichText::new("要素信息").strong());
                    ui.label(&desc);
                    ui.label(format!("{:.5}°N {:.5}°E", lat, lon));
                    ui.horizontal(|ui| {
                        if ui.button("设为终点").clicked() {
                            self.route_to = Some((lat, lon)); self.compute_route();
                        }
                        if ui.button("关闭").clicked() { self.feature_info = None; }
                    });
                });
            if resp.map(|r| r.response.hovered()).unwrap_or(false)
                && ctx.input(|i| i.pointer.button_clicked(egui::PointerButton::Secondary)) {
                self.feature_info = None;
            }
        }

        // 1.5 QuickActions 长按轮盘（对齐 OsmAnd QuickActionsWidget）
        //     触发：在地图正中央 100×100 范围长按 ≥ 600ms
        if self.quickwheel_open {
            let items = crate::ui::quickactions::default_items();
            let r = crate::ui::quickactions::show_wheel(ctx, screen.center(), &items);
            if let Some(action_id) = r.action_id {
                // 映射到现有 Action
                let act = match action_id.as_str() {
                    "navigate"    => Some(Action::ViaDialog),
                    "fav"         => Some(Action::FavAddHere),
                    "measure"     => Some(Action::MeasureMode("distance".into())),
                    "locate"      => Some(Action::Simulate),
                    "add_marker"  => Some(Action::AddMarker),
                    "daynight"    => Some(Action::DayNight(self.settings.get(settings::K_DAYNIGHT, "auto"))),
                    _             => None,
                };
                if let Some(a) = act {
                    self.handle_action(a);
                }
                self.quickwheel_open = false;
            } else if !r.still_open {
                self.quickwheel_open = false;
            }
        }

        // 2. 顶部搜索栏 / 类别条 / 打开搜索钮
        if rects.top_bar.visible {
            area("top_bar").fixed_pos(egui::pos2(rects.top_bar.x as f32, rects.top_bar.y as f32))
                .show(ctx, |ui| {
                    ui.set_width(rects.top_bar.w as f32);
                    style::themed_card_frame(&pal).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let response = ui.add(egui::TextEdit::singleline(&mut self.search_text)
                                .hint_text("搜索地点/类别…").desired_width(rects.top_bar.w as f32 - 90.0));
                            // 输入即搜索（延迟由 repaint 控制，实时联想）
                            if response.changed() && !self.search_text.trim().is_empty() {
                                let q = self.search_text.clone();
                                self.do_search(&q);
                            }
                            if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                let q = self.search_text.clone();
                                self.do_search(&q);
                            }
                            if ui.button("搜").clicked() {
                                let q = self.search_text.clone();
                                self.do_search(&q);
                            }
                            if ui.button("×").clicked() { self.search_open = false; self.show_results = false; }
                        });
                    });
                });
        }
        if rects.cat_bar.visible {
            area("cat_bar").fixed_pos(egui::pos2(rects.cat_bar.x as f32, rects.cat_bar.y as f32))
                .show(ctx, |ui| {
                    ui.set_width(rects.cat_bar.w as f32);
                    ui.horizontal_wrapped(|ui| {
                        if !self.search_history.is_empty() {
                            ui.label("历史:");
                            let history = self.search_history.clone();
                            for h in history.iter().take(5) {
                                if ui.button(h).clicked() {
                                    self.search_text = h.clone();
                                    self.do_search(h);
                                }
                            }
                            ui.separator();
                        }
                        for c in ["加油", "停车", "餐饮", "酒店", "医院", "银行", "公园", "充电", "超市"] {
                            if ui.button(c).clicked() {
                                self.search_text = c.into();
                                let q = c.to_string();
                                self.do_search(&q);
                            }
                        }
                    });
                });
        }
        if rects.btn_open_search.visible {
            area("btn_search").fixed_pos(egui::pos2(rects.btn_open_search.x as f32, rects.btn_open_search.y as f32))
                .show(ctx, |ui| {
                    if ui.add(egui::Button::new("🔍").min_size(egui::vec2(46.0, 46.0))).clicked() {
                        self.search_open = true;
                    }
                });
        }

        // POI + 地址 + 公交搜索结果列表（对齐 nav-desktop results 岛）
        if self.show_results && (!self.poi_results.is_empty() || !self.address_results.is_empty()
            || !self.transit_stop_results.is_empty() || !self.transit_route_results.is_empty()) {
            let sheet_h = (screen.height() as f32 * self.sheet_state.height_ratio()).max(72.0);
            let sheet_y = screen.height() as f32 - sheet_h - 8.0;
            area("results").fixed_pos(egui::pos2(rects.results.x as f32, sheet_y))
                .show(ctx, |ui| {
                    ui.set_width(rects.results.w as f32);
                    style::themed_card_frame(&pal).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if ui.button(format!("≡ {}", self.sheet_state.label())).clicked() {
                                self.sheet_state = self.sheet_state.next();
                            }
                            ui.strong(format!("搜索结果 ({})",
                                self.poi_results.len() + self.address_results.len()
                                + self.transit_stop_results.len() + self.transit_route_results.len()));
                            if ui.button("×").clicked() { self.show_results = false; }
                        });
                        ui.separator();
                        if self.sheet_state != crate::ui::sheet::SheetState::Collapsed {
                        egui::ScrollArea::vertical().max_height(sheet_h - 72.0).show(ui, |ui| {
                            let results = self.poi_results.clone();
                            for poi in &results {
                                let label = if poi.display_name().is_empty() {
                                    format!("[{}] {:.5},{:.5}", poi.kind(), poi.lat, poi.lon)
                                } else {
                                    format!("{} · {}", poi.display_name(), poi.kind())
                                };
                                if ui.button(&label).clicked() {
                                    self.view_lat = poi.lat;
                                    self.view_lon = poi.lon;
                                    self.follow = false;
                                    self.selected_poi = Some(poi.clone());
                                    self.hint = format!("定位到: {} ({:.5},{:.5})", label, poi.lat, poi.lon);
                                }
                            }
                            addrs_section(ui, &self.address_results, &mut self.view_lat,
                                          &mut self.view_lon, &mut self.follow,
                                          &mut self.selected_poi, &mut self.hint);
                            transit_section(ui, &self.transit_stop_results, &self.transit_route_results,
                                            &mut self.view_lat, &mut self.view_lon, &mut self.follow,
                                            &mut self.selected_poi, &mut self.hint);
                            if !self.download_items.is_empty() {
                                ui.separator();
                                ui.label(egui::RichText::new("在线地图下载").strong());
                                if let Some(tree) = &self.region_tree {
                                    let regions = tree.search(&self.download_filter, 5);
                                    if !regions.is_empty() {
                                        ui.label(format!("区域匹配 {} 项：", regions.len()));
                                        for r in regions {
                                            ui.label(format!("  {} · {}", r.name_zh, r.download_name));
                                        }
                                    }
                                }
                                ui.text_edit_singleline(&mut self.download_filter);
                                let filter = self.download_filter.to_ascii_lowercase();
                                let shown: Vec<_> = self.download_items.iter()
                                    .filter(|it| filter.is_empty() || it.name.to_ascii_lowercase().contains(&filter)
                                        || it.description.to_ascii_lowercase().contains(&filter))
                                    .take(40).collect();
                                for it in shown {
                                    if ui.button(format!("{} · {:.1} MB · {}",
                                        it.display_name(), it.size_mb, it.date)).clicked() {
                                        self.downloader.download(it.clone());
                                        self.hint = format!("开始下载 {}", it.name);
                                    }
                                }
                                if let Some((name, done, total)) = &self.download_progress {
                                    let pct = if *total > 0 { *done as f32 / *total as f32 } else { 0.0 };
                                    ui.label(format!("下载 {}: {:.0}%", name, pct * 100.0));
                                    ui.add(egui::ProgressBar::new(pct));
                                }
                            }
                            if let Some(plan) = &self.transit_plan {
                                ui.separator();
                                ui.label(egui::RichText::new(format!("公交行程 · 约 {:.0} 分钟",
                                    plan.total_time_sec / 60.0)).strong());
                                for (i, leg) in plan.legs.iter().enumerate() {
                                    ui.label(format!("{}. {}：{} → {} · {:.0} 分钟{}",
                                        i + 1, leg.route, leg.from_stop, leg.to_stop,
                                        leg.time_sec / 60.0,
                                        if leg.transfer { "（换乘）" } else { "" }));
                                }
                            }
                            if !self.online_places.is_empty() {
                                ui.separator();
                                ui.label(egui::RichText::new("在线地名").weak());
                                for p in &self.online_places {
                                    let label = if p.description.is_empty() { p.name.clone() }
                                                else { format!("{} · {}", p.name, p.description) };
                                    if ui.button(label).clicked() {
                                        self.view_lat = p.lat;
                                        self.view_lon = p.lon;
                                        self.follow = false;
                                        self.hint = format!("在线定位: {}", p.name);
                                    }
                                }
                            }
                        });
                        } // sheet_state != Collapsed
                    });
                });
        }

        // 3. 导航顶栏 / 底栏
        if rects.nav_top.visible {
            area("nav_top").fixed_pos(egui::pos2(rects.nav_top.x as f32, rects.nav_top.y as f32))
                .show(ctx, |ui| {
                    ui.set_width(rects.nav_top.w as f32);
                    crate::ui::panels::nav_top(ui, &self.gps, &self.settings, &self.nav_state);
                });
        }
        if rects.nav_bottom.visible {
            area("nav_bottom").fixed_pos(egui::pos2(rects.nav_bottom.x as f32, rects.nav_bottom.y as f32))
                .show(ctx, |ui| {
                    ui.set_width(rects.nav_bottom.w as f32);
                    crate::ui::panels::nav_bottom(ui, &self.gps, &self.settings, &self.hint, &self.nav_state, &self.route);
                });
        }

        // 4. 路线卡 / 备选卡
        if rects.route_card.visible {
            area("route_card").fixed_pos(egui::pos2(rects.route_card.x as f32, rects.route_card.y as f32))
                .show(ctx, |ui| {
                    ui.set_width(rects.route_card.w as f32);
                    style::themed_card_frame(&pal).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.strong("路线");
                            if ui.button("×").clicked() { self.handle_action(Action::ClearRoute); }
                        });
                        ui.label("路线摘要（待接入路由引擎）");
                    });
                });
        }

        // 5. HUD 按钮（OsmAnd 手机版官方图标）
        // 布局：phone=四角（左上配置/搜索/罗盘、左下菜单/导航、右下定位/3D/缩放），desktop=右侧竖排
        let hud_phone = self.settings.get(settings::K_HUD_LAYOUT, "phone") == "phone";
        let mut click_locate = false;
        let mut click_zoom_in = false;
        let mut click_zoom_out = false;
        let mut click_orient = false;
        let mut click_route = false;
        let mut click_daynight = false;
        let mut click_menu = false;
        let mut click_search = false;
        let mut click_config = false;
        {
            let icons = &mut self.ui_icons;
            let daynight = self.settings.get(settings::K_DAYNIGHT, "auto").clone();
            let tint = pal.button_text;
            let tint_accent = pal.accent;
            let (sw, sh) = (screen.width() as f32, screen.height() as f32);
            let pad = 12.0;
            let step = 56.0;
            let right_col_x = rects.right_col.x as f32;
            let right_col_y = rects.right_col.y as f32;
            // 每个按钮的屏幕左上角位置
            let pos = |idx: usize| -> egui::Pos2 {
                if hud_phone {
                    match idx {
                        0 => egui::pos2(pad, sh - pad - 2.0 * step),        // 菜单
                        1 => egui::pos2(pad, sh - pad - step),              // 导航
                        2 => egui::pos2(sw - pad - 46.0, sh - pad - 3.0 * step), // 定位
                        3 => egui::pos2(sw - pad - 46.0, sh - pad - 2.0 * step), // 3D/昼夜
                        4 => egui::pos2(sw - pad - 46.0, sh - pad - step),  // 放大
                        5 => egui::pos2(sw - pad - 46.0, sh - pad),         // 缩小
                        6 => egui::pos2(pad, pad + step),                   // 搜索
                        7 => egui::pos2(pad, pad),                          // 配置
                        _ => egui::pos2(pad, pad + 2.0 * step),             // 罗盘
                    }
                } else {
                    egui::pos2(right_col_x, right_col_y + idx as f32 * step)
                }
            };
            let mut hud_btn = |id: &str, idx: usize, icon: crate::ui::icons::UiIcon,
                               color: eframe::egui::Color32, hit: &mut bool| {
                let clicked = area(id).fixed_pos(pos(idx)).show(ctx, |ui| {
                    icons.button(ui, ctx, icon, 46.0, color)
                }).inner;
                if clicked { *hit = true; }
            };
            hud_btn("hud_menu", 0, crate::ui::icons::UiIcon::Menu, tint, &mut click_menu);
            hud_btn("hud_nav", 1, crate::ui::icons::UiIcon::Navigate, tint, &mut click_route);
            hud_btn("hud_locate", 2, crate::ui::icons::UiIcon::MyLocation, tint_accent, &mut click_locate);
            let dn_icon = if daynight == "night" { crate::ui::icons::UiIcon::TwoD }
                          else if daynight == "day" { crate::ui::icons::UiIcon::ThreeD }
                          else { crate::ui::icons::UiIcon::ConfigureScreen };
            hud_btn("hud_daynight", 3, dn_icon, tint, &mut click_daynight);
            hud_btn("hud_zoomin", 4, crate::ui::icons::UiIcon::ZoomIn, tint, &mut click_zoom_in);
            hud_btn("hud_zoomout", 5, crate::ui::icons::UiIcon::ZoomOut, tint, &mut click_zoom_out);
            hud_btn("hud_search", 6, crate::ui::icons::UiIcon::Search, tint, &mut click_search);
            hud_btn("hud_config", 7, crate::ui::icons::UiIcon::ConfigureScreen, tint, &mut click_config);
            hud_btn("hud_compass", 8, crate::ui::icons::UiIcon::Compass, tint, &mut click_orient);
        }
        if click_locate { self.follow = true; }
        if click_zoom_in { self.zoom = (self.zoom + 1.0).min(20.0); }
        if click_zoom_out { self.zoom = (self.zoom - 1.0).max(2.0); }
        if click_orient { self.handle_action(Action::OrientationCycle); }
        if click_route { self.route_exists = true; }
        if click_daynight {
            let dn = self.settings.get(settings::K_DAYNIGHT, "auto").clone();
            let next = if dn == "auto" { "day" } else if dn == "day" { "night" } else { "auto" };
            self.settings.put(settings::K_DAYNIGHT, next);
            self.need_save = true;
        }
        if click_search { self.search_open = true; }
        if click_config { self.handle_action(Action::StyleDialog); }
        if click_menu { self.menu_open = !self.menu_open; }

        // 6. 主菜单
        if self.menu_open {
            let anchor = egui::Rect::from_min_size(
                egui::pos2(rects.right_col.x as f32, rects.right_col.y as f32 + 7.0 * 56.0),
                egui::vec2(58.0, 46.0),
            );
            let action = menu::show(ctx, anchor, &self.settings, &self.menu_state, &self.layers.tiles.sources, &self.alt_routes, hud_phone);
            if action != Action::None {
                // 滑块连续调整时保持菜单打开
                if !matches!(action, Action::HillStrength(_) | Action::HillZ(_)) {
                    self.menu_open = false;
                }
                self.handle_action(action);
            }
        }

        // 6.5 仪表板（OsmAnd Dashboard 卡片流）
        if self.dashboard_open {
            area("dashboard").anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    style::themed_card_frame(&pal).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.strong("仪表板");
                            if ui.button("×").clicked() { self.dashboard_open = false; }
                        });
                        let stats = crate::ui::dashboard::DashboardStats {
                            lat: self.view_lat, lon: self.view_lon, zoom: self.zoom,
                            favorites: self.favorites.entries.len(),
                            tracks: 0,
                            maps: self.layers.tiles.sources.len(),
                        };
                        let clicked = {
                            let icons = &mut self.ui_icons;
                            crate::ui::dashboard::show(ui, icons, &pal, &stats)
                        };
                        if let Some(card) = clicked {
                            self.dashboard_open = false;
                            match card {
                                crate::ui::dashboard::DashboardCard::Search => self.search_open = true,
                                crate::ui::dashboard::DashboardCard::Favorites => self.show_fav_list = true,
                                crate::ui::dashboard::DashboardCard::Navigation => self.handle_action(Action::ViaDialog),
                                crate::ui::dashboard::DashboardCard::Settings => self.handle_action(Action::SettingsDialog),
                                crate::ui::dashboard::DashboardCard::MapStyles => self.handle_action(Action::StyleDialog),
                                crate::ui::dashboard::DashboardCard::Measure => self.handle_action(Action::MeasureMode("distance".into())),
                                crate::ui::dashboard::DashboardCard::Download => self.handle_action(Action::DownloadMap),
                                crate::ui::dashboard::DashboardCard::Tracks => self.show_results = true,
                            }
                        }
                    });
                });
        }

        // 7. GPS 信息卡（可折叠，默认收起——车载布局地图优先）
        if self.show_skyplot {
            area("gps_card").anchor(egui::Align2::RIGHT_TOP, egui::vec2(-80.0, 8.0))
                .show(ctx, |ui| {
                    style::themed_card_frame(&pal).show(ui, |ui| {
                        ui.set_width(230.0);
                        ui.horizontal(|ui| {
                            ui.heading("GPS");
                            if ui.button("×").clicked() { self.show_skyplot = false; }
                        });
                        crate::ui::panels::skyplot_panel(ui, &self.gps);
                        crate::ui::panels::info_panel(ui, &self.gps, self.source_label());
                    });
                });
        }

        // 7.5 收藏列表浮层（对齐 nav-desktop ResultsList 收藏页）
        if self.show_fav_list {
            area("fav_list").anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .show(ctx, |ui| {
                    ui.set_width(420.0);
                    style::themed_card_frame(&pal).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.strong(format!("收藏 ({})", self.favorites.entries.len()));
                            if ui.button("×").clicked() { self.show_fav_list = false; }
                        });
                        ui.separator();
                        egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                            let mut remove_idx = None;
                            for (i, e) in self.favorites.entries.iter().enumerate() {
                                ui.horizontal(|ui| {
                                    ui.label("★");
                                    if ui.button(&e.name).clicked() {
                                        self.view_lat = e.lat; self.view_lon = e.lon;
                                        self.follow = false;
                                        self.hint = format!("定位到收藏: {}", e.name);
                                    }
                                    ui.label(egui::RichText::new(&e.group).size(10.0).color(style::TEXT_MUTED));
                                    if ui.small_button("删").clicked() { remove_idx = Some(i); }
                                });
                            }
                            if let Some(i) = remove_idx {
                                self.favorites.remove(i);
                                self.save_favorites();
                            }
                        });
                    });
                });
        }

        // 8. 底部状态提示
        area("status_bar").anchor(egui::Align2::LEFT_BOTTOM, egui::vec2(8.0, -4.0))
            .show(ctx, |ui| {
                ui.label(egui::RichText::new(&self.hint).size(11.0).color(style::TEXT_MUTED));
                if ui.small_button(if self.show_skyplot { "隐藏GPS" } else { "GPS详情" }).clicked() {
                    self.show_skyplot = !self.show_skyplot;
                }
            });

        // 9. 对话框
        //    - Dialog::Settings 走新的多子页导航窗口 (ui::settings)
        //    - 其它对话框走老的 dialogs::show
        if self.dialog == Some(Dialog::Settings) {
            let (close, dirty) = crate::ui::settings::show_settings_window(
                ctx,
                &mut self.settings_nav,
                &mut self.settings,
            );
            if close {
                self.dialog = None;
                self.settings_nav = crate::ui::settings::NavState::default();
            }
            if dirty {
                self.need_save = true;
            }
        } else if dialogs::show(ctx, &mut self.dialog, &mut self.settings) {
            self.need_save = true;
        }

        if self.need_save {
            self.settings.save();
            self.need_save = false;
        }
        if self.reader.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        let _ = frame;
    }
}

/// 搜索结果中的地址分区（点击定位）
fn addrs_section(
    ui: &mut egui::Ui,
    addrs: &[crate::map::obf_address::AddressEntry],
    view_lat: &mut f64, view_lon: &mut f64, follow: &mut bool,
    selected_poi: &mut Option<crate::map::obf_poi::Poi>,
    hint: &mut String,
) {
    if addrs.is_empty() { return; }
    ui.separator();
    ui.label(egui::RichText::new("地址").size(11.0).color(style::TEXT_MUTED));
    for a in addrs {
        let label = if a.city.is_empty() {
            format!("[{}] {}", a.kind.label(), a.name)
        } else if a.street.is_empty() {
            format!("[{}] {} · {}", a.kind.label(), a.city, a.name)
        } else {
            format!("[{}] {} · {} {}", a.kind.label(), a.city, a.street, a.name)
        };
        if ui.button(&label).clicked() {
            *view_lat = a.lat;
            *view_lon = a.lon;
            *follow = false;
            *selected_poi = None;
            *hint = format!("定位到地址: {} ({:.5},{:.5})", label, a.lat, a.lon);
        }
    }
}

/// 搜索结果中的公交分区（站点点击定位，线路定位到首站）
fn transit_section(
    ui: &mut egui::Ui,
    stops: &[crate::map::obf_transport::TransitStop],
    routes: &[crate::map::obf_transport::TransitRoute],
    view_lat: &mut f64, view_lon: &mut f64, follow: &mut bool,
    selected_poi: &mut Option<crate::map::obf_poi::Poi>,
    hint: &mut String,
) {
    if stops.is_empty() && routes.is_empty() { return; }
    if !stops.is_empty() {
        ui.separator();
        ui.label(egui::RichText::new("公交站点").size(11.0).color(style::TEXT_MUTED));
        for s in stops {
            let label = if s.name.is_empty() { format!("站点 {}", s.id) }
                        else { format!("{} · {}", s.name, s.id) };
            if ui.button(&label).clicked() {
                *view_lat = s.lat;
                *view_lon = s.lon;
                *follow = false;
                *selected_poi = None;
                *hint = format!("定位到站点: {} ({:.5},{:.5})", label, s.lat, s.lon);
            }
        }
    }
    if !routes.is_empty() {
        ui.separator();
        ui.label(egui::RichText::new("公交线路").size(11.0).color(style::TEXT_MUTED));
        for r in routes {
            let label = format!("{} {} · {} ({}站)", r.ref_no, r.name, r.route_type, r.stops.len());
            if ui.button(&label).clicked() {
                *selected_poi = None;
                if let Some(first) = r.stops.first() {
                    *view_lat = first.lat;
                    *view_lon = first.lon;
                    *follow = false;
                    *hint = format!("线路 {}: {} · 首站 {} ({}站)",
                                    r.ref_no, r.name, first.name, r.stops.len());
                } else {
                    *hint = format!("线路 {}: {} · 无站点坐标", r.ref_no, r.name);
                }
            }
        }
    }
}
