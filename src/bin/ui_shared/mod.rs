use ferrisnav::core::daynight;
use ferrisnav::core::grid::{format_label, GridMode};
use ferrisnav::core::offscreen_map::{render_to_rgba, set_view_rotate, OffscreenMapInput};
use ferrisnav::core::settings::{
    Settings, K_APPLY_IF, K_DAYNIGHT, K_FAV_SHOW, K_GPX_SHOW, K_GRID, K_GRID_MODE, K_HUD_LAYOUT,
    K_LAT, K_LON, K_MAPDIR, K_MARKERS_SHOW, K_OBF_MAP, K_PITCH, K_STYLE, K_VEHICLE, K_VOICE, K_ZOOM,
};
use ferrisnav::data::favorites::Favorites;
use ferrisnav::data::search_history::SearchHistory;
use ferrisnav::gps::connection::{connect_tcp, start_simulated, GpsEvent, GpsReader};
use ferrisnav::gps::nmea::{parse_nmea, GpsInfo};
use ferrisnav::map::layers::LayerSet;
use ferrisnav::map::style_engine::RenderContext;
use ferrisnav::mobile::MobileEngine;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;

mod panel;
pub mod tiles_overlay;
pub use panel::{
    panel_action, panel_close, panel_context, panel_input, panel_open, panel_poll,
    panel_row_activated, panel_row_deleted, panel_tab, panel_tab_for_control, PanelView,
};

/// 重渲染防重入：大帧渲染放后台线程，渲染中再次触发动作直接提示。
static RENDER_BUSY: AtomicBool = AtomicBool::new(false);

/// P7：退出请求标志。面板/控件在 UI 线程发出，由各 UI 入口消费并真正关闭窗口。
static EXIT_REQUESTED: AtomicBool = AtomicBool::new(false);

/// 请求退出；由 UI 入口在回调线程消费（见 take_exit_request）。
pub fn request_exit() {
    EXIT_REQUESTED.store(true, Ordering::SeqCst);
}

/// 取出并清除退出请求（swap 保证一次请求只消费一次）。
pub fn take_exit_request() -> bool {
    EXIT_REQUESTED.swap(false, Ordering::SeqCst)
}

#[derive(Clone, Debug)]
pub struct SearchHit {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    /// P1 #43：结果来源标签（"POI" / "地址" / "公交" / "在线"）
    pub source: String,
    /// P1 #48：与当前视野中心的距离（米）
    pub distance_m: f64,
    /// P1 #48：匹配分数（名称匹配 + 来源优先级）
    pub score: u32,
}

impl SearchHit {
    /// P7 #63：统一构造入口——haversine 距离 + 来源优先级打分。
    /// 来源优先级：POI=60，地址=50，公交=40（在线更低）。距离越近再加 20/40。
    pub fn from_fields(name: String, lat: f64, lon: f64, source: &str) -> Self {
        let (vlat, vlon, _) = current_view();
        let lat_rad = (lat - vlat).to_radians();
        let lon_rad = (lon - vlon).to_radians();
        let a = (lat_rad / 2.0).sin().powi(2)
            + vlat.to_radians().cos() * lat.to_radians().cos() * (lon_rad / 2.0).sin().powi(2);
        let distance_m = 6371000.0 * 2.0 * a.sqrt().atan2((1.0 - a).sqrt());
        let base = match source {
            "POI" => 60,
            "地址" => 50,
            "公交" => 40,
            _ => 30,
        };
        let score = base + if distance_m < 500.0 { 40 } else if distance_m < 2000.0 { 20 } else { 0 };
        SearchHit { name, lat, lon, source: source.into(), distance_m, score }
    }
}

fn results() -> &'static Mutex<Vec<SearchHit>> {
    static R: OnceLock<Mutex<Vec<SearchHit>>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(Vec::new()))
}

fn destination() -> &'static Mutex<Option<SearchHit>> {
    static D: OnceLock<Mutex<Option<SearchHit>>> = OnceLock::new();
    D.get_or_init(|| Mutex::new(None))
}

fn gps_info_slot() -> &'static Mutex<GpsInfo> {
    static G: OnceLock<Mutex<GpsInfo>> = OnceLock::new();
    G.get_or_init(|| Mutex::new(GpsInfo::default()))
}

fn gps_reader_slot() -> &'static Mutex<Option<GpsReader>> {
    static R: OnceLock<Mutex<Option<GpsReader>>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(None))
}

fn engine() -> &'static Mutex<MobileEngine> {
    static E: OnceLock<Mutex<MobileEngine>> = OnceLock::new();
    E.get_or_init(|| Mutex::new(MobileEngine::new()))
}

static NAV_ACTIVE: AtomicBool = AtomicBool::new(false);
/// P1 #47：面板「条路线方案（点击切换）」按钮的轮转下标
static ALT_NEXT: AtomicUsize = AtomicUsize::new(0);
/// 当前选中的方案下标（供 route_status 显示真实方案名）
static SELECTED_ALT: AtomicUsize = AtomicUsize::new(0);

/// P1 #47：三方案缓存（供 select_alternative 切换）
fn alternatives_slot() -> &'static Mutex<Vec<(String, f64, f64)>> {
    static A: OnceLock<Mutex<Vec<(String, f64, f64)>>> = OnceLock::new();
    A.get_or_init(|| Mutex::new(vec![]))
}

/// P1 #47：避让点列表（供 plan_with_avoid 使用）
fn avoid_points_slot() -> &'static Mutex<Vec<(f64, f64)>> {
    static V: OnceLock<Mutex<Vec<(f64, f64)>>> = OnceLock::new();
    V.get_or_init(|| Mutex::new(vec![]))
}

fn try_begin_render() -> bool {
    RENDER_BUSY.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_ok()
}

fn end_render() {
    RENDER_BUSY.store(false, Ordering::SeqCst);
}

/// 确保 GPS 读取线程已启动：按 K_GPS_SOURCE 设置选择 simulated/tcp，环境变量 FERRISNAV_GPS_TCP 优先。
fn ensure_gps() {
    let mut guard = gps_reader_slot().lock().unwrap();
    if guard.is_some() {
        return;
    }
    // 环境变量优先（兼容旧用法）
    let reader = match std::env::var("FERRISNAV_GPS_TCP") {
        Ok(addr) => {
            let (host, port) = addr.rsplit_once(':').unwrap_or(("127.0.0.1", "10110"));
            connect_tcp(host, port.parse::<u16>().unwrap_or(10110))
                .unwrap_or_else(|_| start_simulated())
        }
        Err(_) => {
            // P2 #39：按设置选择 GPS 源
            let s = Settings::load();
            let source = s.get(ferrisnav::core::settings::K_GPS_SOURCE, "simulated");
            if source == "tcp" {
                let addr = s.get(ferrisnav::core::settings::K_GPS_TCP_ADDR, "127.0.0.1:10110");
                let (host, port) = addr.rsplit_once(':').unwrap_or(("127.0.0.1", "10110"));
                // P1 #61：TCP 失败 → 自动回退到 auto_locate（UDP → 串口 → 系统定位）→ 模拟
                match connect_tcp(host, port.parse::<u16>().unwrap_or(10110)) {
                    Ok(r) => r,
                    Err(_) => ferrisnav::gps::serial::auto_locate()
                        .unwrap_or_else(|| start_simulated()),
                }
            } else if source == "auto" {
                // P1 #61：自动探测模式
                ferrisnav::gps::serial::auto_locate()
                    .unwrap_or_else(|| start_simulated())
            } else {
                start_simulated()
            }
        }
    };
    *guard = Some(reader);
}

/// P2 #39：切换 GPS 源并重启读取线程。
pub fn gps_source_switch(next: &str) -> String {
    let mut s = Settings::load();
    s.put(ferrisnav::core::settings::K_GPS_SOURCE, next);
    s.save();
    // 清空当前 reader，下次 ensure_gps 会按新设置重建
    *gps_reader_slot().lock().unwrap() = None;
    ensure_gps();
    format!("GPS 源已切换为：{}", next)
}

/// 拉取并解析当前 GPS 状态。
fn poll_gps() -> GpsInfo {
    ensure_gps();
    let info = gps_info_slot();
    let mut out = info.lock().unwrap();
    let readers = gps_reader_slot().lock().unwrap();
    if let Some(reader) = readers.as_ref() {
        for ev in reader.try_drain() {
            if let GpsEvent::Line(line) = ev {
                parse_nmea(&line, &mut out);
            }
        }
    }
    out.clone()
}

/// 当前定位快照（纬度, 经度, 速度 km/h, 航向度）。
pub fn gps_snapshot() -> Option<(f64, f64, f64, f64)> {
    let g = poll_gps();
    if g.fix_valid || g.fix_quality > 0 {
        Some((g.latitude, g.longitude, g.speed_kmh, g.track_deg))
    } else {
        None
    }
}

/// P1 #38：GPS 状态摘要行（供设置面板 lines 显示）。
/// 调用 poll_gps() 拉取最新定位，格式化为一行文本。
pub fn gps_status_summary() -> String {
    let g = poll_gps();
    ferrisnav::gps::nmea::gps_status_line(&g)
}

/// P1 #40：卫星 SNR 摘要行（供设置面板 lines 显示）。
pub fn satellite_summary() -> String {
    let g = poll_gps();
    ferrisnav::gps::nmea::satellite_summary(&g)
}

/// P2 #39：传感器状态摘要行（供设置面板 lines 显示）。
/// 当前无已连接传感器时显示「无已连接设备」。
pub fn sensor_status_summary() -> String {
    // P1 #61：显示支持的传感器类型（静态元数据）
    use ferrisnav::sensors::SensorKind;
    let kinds = [
        SensorKind::HeartRate,
        SensorKind::BikeSpeed,
        SensorKind::Cadence,
        SensorKind::Power,
        SensorKind::SpeedCadence,
        SensorKind::BikePower,
    ];
    let names: Vec<&str> = kinds.iter().map(|k| k.label_zh()).collect();
    format!("支持 BLE {}（当前无已连接设备）", names.join("/"))
}

/// 定位按钮：把地图中心移到当前定位点并设置跟随。
pub fn locate_action() -> ActionOutcome {
    let Some((lat, lon, speed, track)) = gps_snapshot() else {
        return ActionOutcome::hint_only("定位：暂无有效定位，请稍候".into());
    };
    let mut s = Settings::load();
    s.put_f64(K_LAT, lat);
    s.put_f64(K_LON, lon);
    s.put_bool("loc.follow", true);
    if s.get_f64(K_ZOOM, 15.0) < 16.0 {
        s.put_f64(K_ZOOM, 16.0);
    }
    s.put_f64("view.rotate", track);
    s.save();
    set_view_rotate(track);
    ActionOutcome::redraw(format!(
        "定位：{:.5}, {:.5} · {:.0} km/h · 航向 {:.0}°",
        lat, lon, speed, track
    ))
}

#[allow(dead_code)]
pub fn locate() -> String {
    let map_dir = Settings::load().get(K_MAPDIR, "未设置");
    format!("定位入口已触发；地图目录：{}（{}）", map_dir, locate_action().hint)
}

/// 渲染一张核心库离屏地图帧，供两个 UI 顶部 Image 消费。
pub fn map_frame() -> Result<slint::Image, String> {
    let input = OffscreenMapInput {
        view_lat: 31.2397,
        view_lon: 121.4998,
        zoom: 15.0,
        width: 240,
        height: 400,
        obf_file: None,
        obf_objects: &[],
        gps_lat: None,
        gps_lon: None,
        route_points: &[],
        tiles: &[],
        terrain_tiles: &[],
        terrain_view_zoom: 15.0,
        layers: None,
        style: None,
        style_ctx: RenderContext::default(),
        night: false,
        mbtiles_bounds: None,
    };
    let (w, h, rgba) = render_to_rgba(&input)?;
    let mut buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(w, h);
    buffer.make_mut_bytes().copy_from_slice(&rgba);
    Ok(slint::Image::from_rgba8(buffer))
}

/// 候选 OBF：(路径, 默认视野中心纬度, 默认视野中心经度)。
/// 优先级：FERRISNAV_OBF 环境变量 > 设置 obf.map > mapDir 目录扫描 > 随包世界底图 > 本机样本。
fn candidate_obfs() -> Vec<(String, f64, f64)> {
    let mut v = Vec::new();
    let s = Settings::load();
    if let Ok(p) = std::env::var("FERRISNAV_OBF") {
        v.push((p, 22.1987, 113.5439));
    }
    let obf_map = s.get(K_OBF_MAP, "");
    if !obf_map.is_empty() {
        v.push((obf_map, 22.1987, 113.5439));
    }
    let map_dir = s.get(K_MAPDIR, "");
    if !map_dir.is_empty() {
        if let Ok(entries) = std::fs::read_dir(&map_dir) {
            let mut found: Vec<String> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().map_or(false, |x| x == "obf"))
                .map(|p| p.to_string_lossy().into_owned())
                .collect();
            found.sort();
            for p in found {
                v.push((p, 22.1987, 113.5439));
            }
        }
    }
    v.push(("res/world/World_basemap.obf".into(), 31.2397, 121.4998));
    v.push(("F:/net.osmand.plus/files/Macao_asia.obf".into(), 22.1987, 113.5439));
    v.push(("E:/Osmand/map_data/China_beijing_asia_2.obf".into(), 39.9042, 116.4074));
    v.dedup_by(|a, b| a.0 == b.0);
    v
}

fn default_view() -> (f64, f64, f64) {
    let first = candidate_obfs()
        .into_iter()
        .find(|(p, _, _)| std::path::Path::new(p).is_file());
    match first {
        Some((_, lat, lon)) => (lat, lon, 15.0),
        None => (22.1987, 113.5439, 15.0),
    }
}

/// 当前视图状态（Settings 持久化；缺省取可用 OBF 中心与 zoom 15）。
pub fn current_view() -> (f64, f64, f64) {
    let s = Settings::load();
    let (dlat, dlon, dzoom) = default_view();
    let lat = s.get(K_LAT, "").parse::<f64>().ok().unwrap_or(dlat);
    let lon = s.get(K_LON, "").parse::<f64>().ok().unwrap_or(dlon);
    let zoom = s.get_f64(K_ZOOM, dzoom).clamp(3.0, 19.0);
    (lat, lon, zoom)
}

/// 网格模式：`map.gridMode` ∈ wgs84/utm/gk3/gk6，且 `grid` 开关为真。
fn grid_mode_of(s: &Settings) -> Option<GridMode> {
    let name = s.get(K_GRID_MODE, "off");
    let on = s.get_bool(K_GRID, !matches!(name.as_str(), "" | "off"));
    if !on || matches!(name.as_str(), "" | "off") {
        return None;
    }
    Some(match name.as_str() {
        "utm" => GridMode::Utm,
        "gk3" => GridMode::Gk3,
        "gk6" => GridMode::Gk6,
        _ => GridMode::Wgs84,
    })
}

fn active_obf_name() -> String {
    candidate_obfs()
        .into_iter()
        .find(|(p, _, _)| std::path::Path::new(p).is_file())
        .and_then(|(p, _, _)| {
            std::path::Path::new(&p)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| "无地图数据".into())
}

/// 供桌面端坐标读数卡使用：(坐标文本, zoom/数据源文本)。
/// P4：ui.hudLayout = phone（紧凑 4 位小数） / desktop（详细 5 位 + 布局标记）。
#[allow(dead_code)]
pub fn view_status() -> (String, String) {
    let s = Settings::load();
    let (lat, lon, zoom) = current_view();
    let desktop = s.get(K_HUD_LAYOUT, "phone") == "desktop";
    let coord = match grid_mode_of(&s) {
        Some(m) => format_label(lat, lon, m),
        None if desktop => format!("{:.5}°N  {:.5}°E", lat, lon),
        None => format!("{:.4}°N {:.4}°E", lat, lon),
    };
    let info = if desktop {
        format!("桌面 HUD · zoom {:.0} · {}", zoom, active_obf_name())
    } else {
        format!("z{:.0} · {}", zoom, active_obf_name())
    };
    (coord, info)
}

/// 真实 OBF 地图帧的公共实现（手机端 480×640 / 桌面端 1280×800 共用）。
/// 读取 Settings 的视图状态与网格开关，离屏渲染后按需叠加坐标网格。
#[allow(dead_code)]
pub fn render_obf_rgba(width: u32, height: u32) -> Result<(u32, u32, Vec<u8>), String> {
    use ferrisnav::map::obf::ObfFile;
    use ferrisnav::map::style_engine::{RenderContext, RenderStyle};

    let settings = Settings::load();
    let saved_lat = settings.get(K_LAT, "").parse::<f64>().ok();
    let saved_lon = settings.get(K_LON, "").parse::<f64>().ok();
    let zoom = settings.get_f64(K_ZOOM, 15.0).clamp(3.0, 19.0);
    let grid = grid_mode_of(&settings);
    // 地图朝向以 Settings 为准（定位/正北按钮会同时写全局与 Settings）。
    set_view_rotate(settings.get_f64("view.rotate", 0.0));
    // P0：图层、昼夜、GPS、路线全部从真实状态进入渲染管线。
    let layers = LayerSet::from_settings(&settings);
    let (vlat, _, _) = current_view();
    daynight::set_lat(vlat);
    let night = daynight::is_night(&settings.get(K_DAYNIGHT, "day"), 8);
    let gps = gps_snapshot();
    let route_points: Vec<(f64, f64)> = engine()
        .lock()
        .unwrap()
        .route
        .as_ref()
        .map(|r| r.points.clone())
        .unwrap_or_default();
    let mut last_err = "无可用 OBF".to_string();

    for (path, clat, clon) in candidate_obfs() {
        let file = match ObfFile::open(&path) {
            Ok(f) => f,
            Err(e) => {
                last_err = format!("打开 {} 失败: {}", path, e);
                continue;
            }
        };
        let key = match select_root(&file.map_indexes, zoom) {
            Some(k) => k,
            None => {
                last_err = format!("{} 无可选 mapIndex", path);
                continue;
            }
        };
        let objects = match file.read_objects(key.0, key.1) {
            Ok(o) => o,
            Err(e) => {
                last_err = format!("读取 {} 失败: {}", path, e);
                continue;
            }
        };

        // 优先用持久化视图中心，视野内无对象时回退候选 OBF 默认中心。
        let centers: Vec<(f64, f64)> = match (saved_lat, saved_lon) {
            (Some(a), Some(b)) => vec![(a, b), (clat, clon)],
            _ => vec![(clat, clon)],
        };
        let mut chosen: Option<(f64, f64, Vec<ferrisnav::map::obf::MapObject>)> = None;
        for (lat, lon) in centers {
            let visible = visible_objects(&objects, lat, lon, zoom, width, height);
            if !visible.is_empty() {
                chosen = Some((lat, lon, visible));
                break;
            }
        }
        let Some((lat, lon, visible)) = chosen else {
            last_err = format!("{} 视野内无对象", path);
            continue;
        };

        let style_path = resolve_style_path(&settings.get(K_STYLE, "default.render.xml"));
        let style = match RenderStyle::open(&style_path) {
            Ok(s) => s,
            Err(e) => {
                last_err = format!("样式加载失败: {}", e);
                continue;
            }
        };
        let mut style_ctx = RenderContext::default();
        style_ctx.road_style = "default".into();
        style_ctx.night = night;
        style_ctx.apply_if_enabled = settings.get_bool(K_APPLY_IF, true);
        let vehicle = settings.get(K_VEHICLE, "car");
        style_ctx.app_mode = match vehicle.as_str() {
            "bicycle" | "pedestrian" | "public_transport" | "truck" => vehicle.clone(),
            _ => "car".into(),
        };

        // P2 #6：从 TileCache 取已缓存的瓦片叠加到地图帧
        let tile_fragments = tiles_overlay::collect_from_global(&settings, lat, lon, zoom, width, height);
        // P2 #7：从 Terrain 缓存取已缓存的高程网格（阴影/等高线）；地形图层关闭时不取也不入队下载
        let terrain_fragments = if layers.enabled("terrain") {
            tiles_overlay::collect_terrain_fragments(lat, lon, zoom, width, height)
        } else {
            Vec::new()
        };

        // P2 #33：若当前瓦片源是 MBTiles 且 bounds 显示开关开启，取其 bounds 用于画覆盖范围矩形
        let mbtiles_bounds = if settings.get_bool(ferrisnav::core::settings::K_SHOW_BOUNDS, true) {
            let src_id = settings.get(ferrisnav::core::settings::K_TILE, "");
            if src_id.is_empty() {
                None
            } else {
                let cache = tiles_overlay::tile_cache().lock().unwrap();
                cache.mbtiles_info(&src_id).and_then(|i| i.bounds)
            }
        } else {
            None
        };

        let input = OffscreenMapInput {
            view_lat: lat,
            view_lon: lon,
            zoom,
            width,
            height,
            obf_file: Some(&file),
            obf_objects: &visible,
            gps_lat: gps.map(|g| g.0),
            gps_lon: gps.map(|g| g.1),
            route_points: &route_points,
            tiles: &tile_fragments,
            terrain_tiles: &terrain_fragments,
            terrain_view_zoom: zoom,
            layers: Some(&layers),
            style: Some(&style),
            style_ctx,
            night,
            mbtiles_bounds,
        };
        let (w, h, mut rgba) = render_to_rgba(&input)?;
        if let Some(mode) = grid {
            draw_grid_overlay(&mut rgba, w, h, lat, lon, zoom, mode);
        }
        draw_pin_overlays(&mut rgba, w, h, lat, lon, zoom, &settings);
        return Ok((w, h, rgba));
    }
    Err(last_err)
}

/// 把 RGBA 原始缓冲转成 Slint 图像（可在 UI 线程构造）。
#[allow(dead_code)]
pub fn rgba_to_image(w: u32, h: u32, rgba: Vec<u8>) -> slint::Image {
    let mut buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(w, h);
    buffer.make_mut_bytes().copy_from_slice(&rgba);
    slint::Image::from_rgba8(buffer)
}

/// 在后台线程渲染一帧（RGBA 原始缓冲可跨线程），完成后回到 UI 线程由 `apply`
/// 构造 Slint 图像；渲染进行中再次调用返回 false，由调用方给用户提示。
pub fn spawn_render<F>(width: u32, height: u32, apply: F) -> bool
where
    F: FnOnce(Result<(u32, u32, Vec<u8>), String>) + Send + 'static,
{
    if !try_begin_render() {
        return false;
    }
    std::thread::spawn(move || {
        let result = render_obf_rgba(width, height);
        let applied = slint::invoke_from_event_loop(move || {
            apply(result);
            end_render();
        });
        if applied.is_err() {
            end_render();
        }
    });
    true
}

#[allow(dead_code)]
fn render_obf_frame(width: u32, height: u32) -> Result<slint::Image, String> {
    let (w, h, rgba) = render_obf_rgba(width, height)?;
    Ok(rgba_to_image(w, h, rgba))
}

/// 手机端：铺满形态的竖屏地图帧（480×640）。
#[allow(dead_code)]
pub fn mobile_map_frame() -> Result<slint::Image, String> {
    render_obf_frame(480, 640)
}

/// 桌面端：宽屏铺满地图帧（1280×800），配合悬浮控件岛。
#[allow(dead_code)]
pub fn desktop_map_frame() -> Result<slint::Image, String> {
    render_obf_frame(1280, 800)
}

/// 在渲染缓冲上叠加经纬网（按 zoom 自适应步长），`mode` 决定线色。
fn draw_grid_overlay(
    rgba: &mut [u8],
    w: u32,
    h: u32,
    lat: f64,
    lon: f64,
    zoom: f64,
    mode: GridMode,
) {
    use ferrisnav::model::proj::Proj;
    let proj = Proj::new(lat, lon, zoom, set_view_rotate_read().to_radians(), w as f32, h as f32);
    let step = match mode {
        GridMode::Wgs84 => {
            if zoom >= 17.0 { 0.002 } else if zoom >= 16.0 { 0.005 } else if zoom >= 15.0 { 0.01 }
            else if zoom >= 14.0 { 0.02 } else if zoom >= 13.0 { 0.05 } else { 0.1 }
        }
        _ => {
            if zoom >= 16.0 { 0.005 } else if zoom >= 15.0 { 0.01 } else { 0.02 }
        }
    };
    let color = match mode {
        GridMode::Wgs84 => [30u8, 70u8, 150u8],
        GridMode::Utm => [20, 120, 90],
        GridMode::Gk3 => [150, 90, 20],
        GridMode::Gk6 => [120, 50, 140],
    };
    let lat_a = proj.lat_of(w as f64 / 2.0, 0.0);
    let lat_b = proj.lat_of(w as f64 / 2.0, h as f64);
    let (min_lat, max_lat) = if lat_a < lat_b { (lat_a, lat_b) } else { (lat_b, lat_a) };
    let lon_a = proj.lon_of(0.0, h as f64 / 2.0);
    let lon_b = proj.lon_of(w as f64, h as f64 / 2.0);
    let (min_lon, max_lon) = if lon_a < lon_b { (lon_a, lon_b) } else { (lon_b, lon_a) };
    let mut count = 0;
    let mut la = (min_lat / step).floor() * step;
    while la <= max_lat && count < 200 {
        let y = proj.from_latlon(la, lon).1.round() as i32;
        if y >= 0 && y < h as i32 {
            for x in 0..w as i32 {
                blend_pixel(rgba, w, h, x, y, color, 0.55);
            }
        }
        la += step;
        count += 1;
    }
    count = 0;
    let mut lo = (min_lon / step).floor() * step;
    while lo <= max_lon && count < 200 {
        let x = proj.from_latlon(lat, lo).0.round() as i32;
        if x >= 0 && x < w as i32 {
            for y in 0..h as i32 {
                blend_pixel(rgba, w, h, x, y, color, 0.55);
            }
        }
        lo += step;
        count += 1;
    }
}

fn blend_pixel(rgba: &mut [u8], w: u32, h: u32, x: i32, y: i32, c: [u8; 3], a: f32) {
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
        return;
    }
    let idx = (y as u32 * w + x as u32) as usize * 4;
    if idx + 2 >= rgba.len() {
        return;
    }
    for k in 0..3 {
        let v = rgba[idx + k] as f32;
        rgba[idx + k] = (v * (1.0 - a) + c[k] as f32 * a) as u8;
    }
}

/// 解析样式名/路径：支持绝对路径、内置样式文件名（可省略 .render.xml）。
pub(super) fn resolve_style_path(key: &str) -> std::path::PathBuf {
    use ferrisnav::map::style_engine::RenderStyle;
    let base = RenderStyle::builtin_dir();
    let key = key.trim();
    if !key.is_empty() {
        let direct = std::path::Path::new(key);
        if direct.is_file() {
            return direct.to_path_buf();
        }
        let p = base.join(key);
        if p.is_file() {
            return p;
        }
        let p2 = base.join(format!("{}.render.xml", key));
        if p2.is_file() {
            return p2;
        }
    }
    base.join("default.render.xml")
}

/// 列出内置样式文件名（default.render.xml 等），用于设置面板循环切换。
pub(super) fn builtin_styles() -> Vec<String> {
    use ferrisnav::map::style_engine::RenderStyle;
    let dir = RenderStyle::builtin_dir();
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .ok()
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_file())
                .filter_map(|p| p.file_name().and_then(|n| n.to_str()).map(|s| s.to_string()))
                .filter(|n| n.ends_with(".render.xml"))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// P1 地图叠加：收藏/标记/停车点位与 GPX 轨迹线，直接画在 RGBA 帧上。
fn draw_pin_overlays(
    rgba: &mut [u8],
    w: u32,
    h: u32,
    lat: f64,
    lon: f64,
    zoom: f64,
    settings: &Settings,
) {
    use ferrisnav::data::markers::MapMarkers;
    use ferrisnav::data::parking::Parking;
    use ferrisnav::model::proj::Proj;
    let proj = Proj::new(
        lat,
        lon,
        zoom,
        set_view_rotate_read().to_radians(),
        w as f32,
        h as f32,
    );

    if settings.get_bool(K_GPX_SHOW, true) {
        let pts = panel::gpx_overlay_points();
        if pts.len() >= 2 {
            for pair in pts.windows(2) {
                let a = proj.from_latlon(pair[0].0, pair[0].1);
                let b = proj.from_latlon(pair[1].0, pair[1].1);
                draw_clipped_line(
                    rgba,
                    w,
                    h,
                    a.0 as f64,
                    a.1 as f64,
                    b.0 as f64,
                    b.1 as f64,
                    [30, 170, 90],
                    0.85,
                );
            }
        }
    }
    if settings.get_bool(K_FAV_SHOW, true) {
        let fav = Favorites::load();
        for e in &fav.entries {
            let p = proj.from_latlon(e.lat, e.lon);
            draw_disc(rgba, w, h, p.0.round() as i32, p.1.round() as i32, [230, 180, 0]);
        }
    }
    if settings.get_bool(K_MARKERS_SHOW, true) {
        let mark = MapMarkers::load();
        for m in &mark.markers {
            let p = proj.from_latlon(m.lat, m.lon);
            draw_disc(rgba, w, h, p.0.round() as i32, p.1.round() as i32, [230, 126, 34]);
        }
    }
    if settings.get_bool("parking.show", true) {
        let parking = Parking::load();
        for spot in &parking.spots {
            let p = proj.from_latlon(spot.lat, spot.lon);
            draw_disc(rgba, w, h, p.0.round() as i32, p.1.round() as i32, [33, 120, 220]);
        }
    }
}

fn draw_disc(rgba: &mut [u8], w: u32, h: u32, cx: i32, cy: i32, color: [u8; 3]) {
    for dy in -6..=6 {
        for dx in -6..=6 {
            let d2 = dx * dx + dy * dy;
            if d2 <= 36 {
                let c = if d2 >= 25 { [40, 40, 40] } else { color };
                blend_pixel(rgba, w, h, cx + dx, cy + dy, c, 1.0);
            }
        }
    }
}

fn clip_line(
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    max_x: f64,
    max_y: f64,
) -> Option<(f64, f64, f64, f64)> {
    let dx = x1 - x0;
    let dy = y1 - y0;
    let mut t0 = 0.0f64;
    let mut t1 = 1.0f64;
    let checks = [
        (-dx, x0),
        (dx, max_x - x0),
        (-dy, y0),
        (dy, max_y - y0),
    ];
    for (p, q) in checks {
        if p.abs() < 1e-12 {
            if q < 0.0 {
                return None;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                if r > t1 {
                    return None;
                }
                if r > t0 {
                    t0 = r;
                }
            } else {
                if r < t0 {
                    return None;
                }
                if r < t1 {
                    t1 = r;
                }
            }
        }
    }
    Some((x0 + t0 * dx, y0 + t0 * dy, x0 + t1 * dx, y0 + t1 * dy))
}

#[allow(clippy::too_many_arguments)]
fn draw_clipped_line(
    rgba: &mut [u8],
    w: u32,
    h: u32,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    color: [u8; 3],
    alpha: f32,
) {
    if w == 0 || h == 0 {
        return;
    }
    let Some((ax, ay, bx, by)) = clip_line(x0, y0, x1, y1, (w - 1) as f64, (h - 1) as f64) else {
        return;
    };
    let mut px = ax.round() as i32;
    let mut py = ay.round() as i32;
    let ex = bx.round() as i32;
    let ey = by.round() as i32;
    let dx = (ex - px).abs();
    let dy = (ey - py).abs();
    let sx = if px < ex { 1 } else { -1 };
    let sy = if py < ey { 1 } else { -1 };
    let mut err = dx - dy;
    let mut guard = 0usize;
    let max_steps = (w as usize + h as usize) * 2 + 8;
    loop {
        blend_pixel(rgba, w, h, px, py, color, alpha);
        if (px == ex && py == ey) || guard > max_steps {
            break;
        }
        guard += 1;
        let e2 = 2 * err;
        if e2 > -dy {
            err -= dy;
            px += sx;
        }
        if e2 < dx {
            err += dx;
            py += sy;
        }
    }
}

/// ui_shared 内的选层 helper（与 CLI 逻辑一致但独立，避免跨 crate 依赖）。
#[allow(dead_code)]
fn select_root(indexes: &[ferrisnav::map::obf::MapIndexInfo], zoom: f64) -> Option<(usize, usize)> {
    let z = zoom.round().max(0.0).min(22.0) as i32;
    let mut best: Option<(i32, i32, usize, usize)> = None;
    for (map_idx, index) in indexes.iter().enumerate() {
        for (level_idx, root) in index.roots.iter().enumerate() {
            let distance = if z < root.min_zoom {
                root.min_zoom - z
            } else if z > root.max_zoom {
                z - root.max_zoom
            } else {
                0
            };
            let score = (distance, -root.max_zoom, map_idx, level_idx);
            if best.map_or(true, |b| score < b) {
                best = Some(score);
            }
        }
    }
    best.map(|(_, _, map_idx, level_idx)| (map_idx, level_idx))
}

/// ui_shared 内的视野裁剪 helper。
#[allow(dead_code)]
fn visible_objects(
    objects: &[ferrisnav::map::obf::MapObject],
    lat: f64,
    lon: f64,
    zoom: f64,
    width: u32,
    height: u32,
) -> Vec<ferrisnav::map::obf::MapObject> {
    use ferrisnav::model::proj::{lat_to_y31, lon_to_x31};
    let k = 2f64.powf(zoom) * 256.0 / 2147483648.0;
    if k <= 0.0 || width == 0 || height == 0 {
        return Vec::new();
    }
    let cx = lon_to_x31(lon);
    let cy = lat_to_y31(lat);
    let hx = width as f64 / (2.0 * k);
    let hy = height as f64 / (2.0 * k);
    let (min_x, max_x) = (cx - hx, cx + hx);
    let (min_y, max_y) = (cy - hy, cy + hy);
    objects
        .iter()
        .filter(|obj| {
            let (mut ox0, mut oy0, mut ox1, mut oy1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for &(la, lo) in &obj.points {
                let x = lon_to_x31(lo);
                let y = lat_to_y31(la);
                ox0 = ox0.min(x);
                ox1 = ox1.max(x);
                oy0 = oy0.min(y);
                oy1 = oy1.max(y);
            }
            ox0 <= max_x && ox1 >= min_x && oy0 <= max_y && oy1 >= min_y
        })
        .cloned()
        .collect()
}

/// 地图快捷动作结果：hint 写回 UI，redraw 表示需要重渲染地图帧。
pub struct ActionOutcome {
    pub hint: String,
    pub redraw: bool,
}

impl ActionOutcome {
    fn hint_only(hint: String) -> Self {
        Self { hint, redraw: false }
    }
    fn redraw(hint: String) -> Self {
        Self { hint, redraw: true }
    }
}

/// 识别并执行真实地图动作：放大/缩小/正北朝上/网格/类别关键词；
/// 不匹配时返回 None，交回通用 activate()。
#[allow(dead_code)]
pub fn map_action(text: &str) -> Option<ActionOutcome> {
    let t = text.trim();
    match t {
        "我的位置" | "my-location" => return Some(locate_action()),
        "放大" | "zoom-in" => return Some(zoom_by(1.0)),
        "缩小" | "zoom-out" => return Some(zoom_by(-1.0)),
        // P1 #59：方向键平移地图
        "pan-up" => return Some(pan_map(0.0, 0.1)),
        "pan-down" => return Some(pan_map(0.0, -0.1)),
        "pan-left" => return Some(pan_map(-0.1, 0.0)),
        "pan-right" => return Some(pan_map(0.1, 0.0)),
        "正北朝上" => {
            let mut s = Settings::load();
            s.put_f64("view.rotate", 0.0);
            s.put_bool("loc.follow", false);
            s.save();
            set_view_rotate(0.0);
            return Some(ActionOutcome::redraw("正北朝上：旋转复位".into()));
        }
        "网格" => return Some(cycle_grid()),
        "夜间" => return Some(toggle_night()),
        "图层" => return Some(toggle_layer("poi_icons")),
        "路线" => return Some(plan_route_action()),
        // P1 #57：3D 倾斜视角循环（面板「3D 视图设置…」/ 关键字 pitch）
        "pitch" | "视角切换" | "3D 视图设置…" => return Some(pitch_cycle()),
        // P1 #58：语言循环切换（关键字触发，避免与 activate() 的「语言」状态展示冲突）
        "language" | "语言切换" => return Some(language_cycle()),
        // P1 #47：面板「条路线方案（点击切换）」按钮循环三方案
        "条路线方案（点击切换）" => {
            let n = alternatives_slot().lock().unwrap().len();
            if n == 0 {
                return Some(ActionOutcome::hint_only("路线：请先规划路线".into()));
            }
            let idx = ALT_NEXT.fetch_add(1, Ordering::SeqCst) % n;
            return Some(ActionOutcome::redraw(select_alternative(idx)));
        }
        // P1 #47：把当前视野中心加入避让点 / 清除全部避让点
        "避让道路" | "避让道路…" => {
            let (lat, lon, _) = current_view();
            return Some(ActionOutcome::hint_only(add_avoid_point(lat, lon)));
        }
        "避让点清除" | "清除避让点" => return Some(ActionOutcome::hint_only(clear_avoid_points())),
        _ => {}
    }
    if !ferrisnav::map::obf_poi::category_tags(t).is_empty() {
        return Some(category_search(t));
    }
    None
}

/// P1 #59：方向键平移地图（delta_lon/delta_lat 为视口比例）
fn pan_map(delta_lon: f64, delta_lat: f64) -> ActionOutcome {
    let (lat, lon, zoom) = current_view();
    // 按 zoom 计算每像素对应的经纬度增量
    let zoom_factor = 2f64.powi((zoom as i32).min(15));
    let dlat = delta_lat / zoom_factor * 180.0 / 1000.0;
    let dlon = delta_lon / zoom_factor * 180.0 / (1000.0 * lat.cos().max(0.1));
    let mut s = Settings::load();
    s.put_f64(K_LAT, (lat + dlat).clamp(-85.0, 85.0));
    s.put_f64(K_LON, lon + dlon);
    s.save();
    ActionOutcome::redraw(format!("平移：{:+.1}/{:+.1}", delta_lon * 10.0, delta_lat * 10.0))
}

fn toggle_night() -> ActionOutcome {
    let mut s = Settings::load();
    let cur = s.get(K_DAYNIGHT, "day");
    let next = if cur == "night" { "day" } else { "night" };
    s.put(K_DAYNIGHT, next);
    s.save();
    ActionOutcome::redraw(format!("昼夜模式：{}", if next == "night" { "夜间" } else { "白天" }))
}

/// P1 #58：语言循环切换（zh-CN ↔ en-US）
pub fn language_cycle() -> ActionOutcome {
    const KEY: &str = "ui.language";
    let mut s = Settings::load();
    let cur = s.get(KEY, "zh-CN");
    let next = if cur == "zh-CN" { "en-US" } else { "zh-CN" };
    s.put(KEY, next);
    s.save();
    let label = if next == "en-US" { "English (US)" } else { "中文（简体）" };
    ActionOutcome::redraw(format!("语言：{}", label))
}

fn toggle_layer(key: &str) -> ActionOutcome {
    let mut s = Settings::load();
    let mut layers = LayerSet::from_settings(&s);
    let on = layers.toggle(key);
    layers.save_to_settings(&mut s);
    s.save();
    let name = ferrisnav::map::layers::layer_display_name(key);
    ActionOutcome::redraw(format!("图层 {}：{}", name, if on { "开启" } else { "关闭" }))
}

fn plan_route_action() -> ActionOutcome {
    let Some(dest) = destination().lock().unwrap().clone() else {
        return ActionOutcome::hint_only("路线：请先从搜索结果选择终点".into());
    };
    let Some((path, _, _)) = candidate_obfs().into_iter().find(|(p, _, _)| std::path::Path::new(p).is_file()) else {
        return ActionOutcome::hint_only("路线：无可用 OBF".into());
    };
    let mut eng = engine().lock().unwrap();
    if eng.obf_path != path {
        if let Err(e) = eng.load_obf(&path) {
            return ActionOutcome::hint_only(format!("路线：加载路网失败（{}）", e));
        }
    }
    let (vlat, vlon, _) = current_view();
    let from = gps_snapshot().map(|g| (g.0, g.1)).unwrap_or((vlat, vlon));
    let vehicle = Settings::load().get(K_VEHICLE, "car");
    let avoid = avoid_points_slot().lock().unwrap().clone();
    if !eng.plan_with_profile(from, (dest.lat, dest.lon), &vehicle, &avoid) {
        return ActionOutcome::hint_only("路线：未找到可达路径".into());
    }
    // P0-2：本地路网规划失败时会转入异步 OSRM 兜底，此时 plan() 返回 true
    // 但 route 仍为 None。绝不能在此 unwrap()（会 panic UI 线程）；改为提示后台规划中，
    // 结果由 tick_nav() 周期调用 poll_osrm() 落地。
    if eng.route.is_none() {
        return ActionOutcome::hint_only("路线：本地路网不可用，已在后台在线规划，请稍后查看路线状态".into());
    }
    // P1 #6：列出三方案摘要（推荐/避开高速/最短距离）
    let alternatives = eng.plan_alternatives(from, (dest.lat, dest.lon));
    let (total_distance, total_time) = {
        let r = eng.route.as_ref().unwrap();
        (r.total_distance, r.total_time)
    };
    // 规划后先把 NavState 对齐到整条路线，避免出发前 HUD 显示 0 km。
    eng.nav.dist_remaining = total_distance;
    eng.nav.eta_sec = total_time;
    NAV_ACTIVE.store(false, Ordering::SeqCst);
    // P1 #6：三方案摘要
    let alt_summary: Vec<String> = alternatives.iter()
        .map(|(label, dist, time)| format!("{}：{:.1} km / {:.0} min", label, dist / 1000.0, time / 60.0))
        .collect();
    // P1 #47：缓存三方案供 select_alternative 切换
    *alternatives_slot().lock().unwrap() = alternatives;
    SELECTED_ALT.store(0, Ordering::SeqCst);
    // P1 #46：公交方案（如 OBF 含公交索引）
    let transit_summary = eng.plan_transit(from, (dest.lat, dest.lon))
        .map(|s| format!("{}", s))
        .unwrap_or_else(|| "公交：无可用线路".into());
    ActionOutcome::redraw(format!(
        "路线：{:.1} km / {:.0} min → {}\n{}\n{}",
        total_distance / 1000.0,
        total_time / 60.0,
        dest.name,
        alt_summary.join("\n"),
        transit_summary
    ))
}

/// P1 #47：切换三方案（idx=0 推荐 / 1 避开高速 / 2 最短距离）
pub fn select_alternative(idx: usize) -> String {
    let alts = alternatives_slot().lock().unwrap().clone();
    if idx >= alts.len() {
        return format!("方案 {} 不存在（共 {} 个）", idx + 1, alts.len());
    }
    let (label, _, _) = &alts[idx];
    // 重新用选定 profile 规划（库层 plan_with_profile）
    let dest = match destination().lock().unwrap().clone() {
        Some(d) => d,
        None => return "无目的地".into(),
    };
    let (vlat, vlon, _) = current_view();
    let from = gps_snapshot().map(|g| (g.0, g.1)).unwrap_or((vlat, vlon));
    let vehicle = Settings::load().get(K_VEHICLE, "car");
    let mut eng = engine().lock().unwrap();
    let profile = match label.as_str() {
        "避开高速" => ferrisnav::route::astar::PlanProfile::NoHighway,
        "最短距离" => ferrisnav::route::astar::PlanProfile::Shortest,
        _ => ferrisnav::route::astar::PlanProfile::Fastest,
    };
    let avoid = avoid_points_slot().lock().unwrap().clone();
    if let Some(graph) = eng.graph.as_ref() {
        if let Some(route) = graph.plan_with_profile(from, (dest.lat, dest.lon), profile, &vehicle, &avoid) {
            let (total_distance, total_time) = (route.total_distance, route.total_time);
            eng.route = Some(route);
            eng.nav = ferrisnav::model::route::NavState::default();
            // 出发前对齐 HUD 剩余里程/时间，并同步离线重规划所用的目的地
            eng.nav.dist_remaining = total_distance;
            eng.nav.eta_sec = total_time;
            eng.destination = Some((dest.lat, dest.lon));
            eng.off_route_ticks = 0;
            eng.route_source = "本地 A*".into();
            SELECTED_ALT.store(idx, Ordering::SeqCst);
            return format!("已切换到「{}」：{:.1} km / {:.0} min", label, total_distance / 1000.0, total_time / 60.0);
        }
    }
    format!("切换「{}」失败", label)
}

/// P1 #47：添加避让点（地图点击位置）
pub fn add_avoid_point(lat: f64, lon: f64) -> String {
    let mut v = avoid_points_slot().lock().unwrap();
    v.push((lat, lon));
    format!("已添加避让点（共 {} 个）", v.len())
}

/// P1 #47：清除所有避让点
pub fn clear_avoid_points() -> String {
    let mut v = avoid_points_slot().lock().unwrap();
    let n = v.len();
    v.clear();
    format!("已清除 {} 个避让点", n)
}

/// 把一次搜索命中写入全局结果槽（最多 20 条，供结果列表消费）。
/// P1 #48：计算 distance_m（距视野中心）和 score（名称匹配 + 来源优先级）
/// P7 #63：复用 SearchHit::from_fields，避免重复 haversine 与打分逻辑。
fn fill_results(hits: &[&ferrisnav::map::obf_poi::Poi]) {
    let mut items: Vec<SearchHit> = hits
        .iter()
        .take(20)
        .map(|p| {
            let n = p.display_name();
            let name = if n.is_empty() { p.kind() } else { n.to_string() };
            SearchHit::from_fields(name, p.lat, p.lon, "POI")
        })
        .collect();
    // P1 #48：按分数降序（同分按距离升序）排列，命中质量高 / 距离近的排在前面
    items.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| {
        a.distance_m.partial_cmp(&b.distance_m).unwrap_or(std::cmp::Ordering::Equal)
    }));
    *results().lock().unwrap() = items;
}

/// P7 #63：把异构来源（POI/地址/公交）的 SearchHit 列表合并排序写入结果槽。
/// 最多 20 条；按 score 降序，同分按 distance_m 升序。
fn commit_results(mut items: Vec<SearchHit>) {
    items.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| {
        a.distance_m.partial_cmp(&b.distance_m).unwrap_or(std::cmp::Ordering::Equal)
    }));
    items.truncate(20);
    *results().lock().unwrap() = items;
}

/// 搜索结果文本（供 Slint 结果列表消费）。
/// P1 #43：结果行带来源标签前缀。
/// P1 #48：结果行带距离后缀。
pub fn search_result_labels() -> Vec<String> {
    results().lock().unwrap().iter()
        .map(|h| {
            let src = if h.source.is_empty() { String::new() } else { format!("[{}] ", h.source) };
            let dist = if h.distance_m > 0.0 {
                if h.distance_m < 1000.0 {
                    format!(" ({:.0}m)", h.distance_m)
                } else {
                    format!(" ({:.1}km)", h.distance_m / 1000.0)
                }
            } else {
                String::new()
            };
            format!("{}{}{}", src, h.name, dist)
        })
        .collect()
}

/// P1 #48：搜索结果计数行（供设置面板显示）
pub fn search_result_summary() -> String {
    let hits = results().lock().unwrap();
    if hits.is_empty() {
        return "搜索：无结果".into();
    }
    let poi_count = hits.iter().filter(|h| h.source == "POI").count();
    let addr_count = hits.iter().filter(|h| h.source == "地址").count();
    let transit_count = hits.iter().filter(|h| h.source == "公交").count();
    format!("搜索：{} 条（POI {} · 地址 {} · 公交 {}）",
        hits.len(), poi_count, addr_count, transit_count)
}

/// 搜索结果模型（Slint `for` 列表消费，须在 UI 线程构造）。
pub fn results_model() -> slint::ModelRc<slint::SharedString> {
    string_model(search_result_labels())
}

/// 通用字符串列表模型（Slint 面板行/动作列表消费）。
pub fn string_model(items: Vec<String>) -> slint::ModelRc<slint::SharedString> {
    let labels: Vec<slint::SharedString> = items.into_iter().map(Into::into).collect();
    slint::ModelRc::from(std::rc::Rc::new(slint::VecModel::from(labels)))
}

/// 选中结果：把地图中心移到该 POI，返回给 UI 的提示。
pub fn focus_result(idx: usize) -> String {
    let hit = results().lock().unwrap().get(idx).cloned();
    let Some(hit) = hit else { return "结果：索引无效".into() };
    let mut s = Settings::load();
    s.put_f64(K_LAT, hit.lat);
    s.put_f64(K_LON, hit.lon);
    s.save();
    format!("已定位到：{}（{:.5}, {:.5}）", hit.name, hit.lat, hit.lon)
}

/// 直接按坐标/名称设终点（供地图长按要素卡「设为终点」使用）。
pub fn set_destination_point(name: &str, lat: f64, lon: f64) -> String {
    let hit = SearchHit {
        name: name.to_string(), lat, lon,
        source: "地图点选".into(), distance_m: 0.0, score: 0,
    };
    *destination().lock().unwrap() = Some(hit.clone());
    {
        let mut eng = engine().lock().unwrap();
        eng.route = None;
        eng.nav = Default::default();
        eng.destination = Some((lat, lon));
    }
    NAV_ACTIVE.store(false, Ordering::SeqCst);
    format!("已设终点：{}（{:.5}, {:.5}）", name, lat, lon)
}

/// 把搜索结果设为路线终点。
pub fn set_route_destination(idx: usize) -> String {
    let hit = results().lock().unwrap().get(idx).cloned();
    let Some(hit) = hit else { return "终点：索引无效".into() };
    *destination().lock().unwrap() = Some(hit.clone());
    {
        let mut eng = engine().lock().unwrap();
        eng.route = None;
        eng.nav = Default::default();
        eng.destination = Some((hit.lat, hit.lon));
    }
    NAV_ACTIVE.store(false, Ordering::SeqCst);
    format!("已设终点：{}，点击右侧「路线」或「出发」规划", hit.name)
}

pub fn route_go() -> ActionOutcome {
    let has_route = engine().lock().unwrap().route.is_some();
    if !has_route {
        let planned = plan_route_action();
        let now = engine().lock().unwrap().route.is_some();
        if !now {
            return planned;
        }
        NAV_ACTIVE.store(true, Ordering::SeqCst);
        panel::voice_start_nav();
        return ActionOutcome::redraw(format!("{} · 导航已开始", planned.hint));
    }
    NAV_ACTIVE.store(true, Ordering::SeqCst);
    panel::voice_start_nav();
    ActionOutcome::hint_only("导航已开始".into())
}

pub fn route_stop() -> String {
    NAV_ACTIVE.store(false, Ordering::SeqCst);
    "导航已停止".into()
}

pub fn route_status() -> String {
    let eng = engine().lock().unwrap();
    let Some(r) = &eng.route else {
        return "尚未规划路线".into();
    };
    // P4：ui.hudLayout = desktop 时 HUD 文案保留完整路名/转向上文；phone 走紧凑格式。
    let hud_desktop = Settings::load().get(K_HUD_LAYOUT, "phone") == "desktop";
    if NAV_ACTIVE.load(Ordering::SeqCst) {
        let n = &eng.nav;
        // P1 #43：状态前缀——到达 / 偏航 / 超速
        let prefix = ferrisnav::route::navigator::status_prefix(n);
        // P1 #39：turn-by-turn HUD——剩余 + ETA + 当前路名 + 下一转向距离
        // P4：phone 紧凑布局隐藏路名/下一转向细节，只留距离/ETA/速度。
        let street = if !hud_desktop || n.current_street.is_empty() {
            String::new()
        } else {
            format!(" · {}", n.current_street)
        };
        let next_turn = if !hud_desktop {
            String::new()
        } else if n.dist_to_next > 5.0 {
            format!(" · 下一转向 {}", panel::route_distance_text(n.dist_to_next))
        } else if n.dist_to_next > 0.0 {
            " · 即将转向".into()
        } else {
            String::new()
        };
        format!(
            "{}剩余 {} · ETA {:.0} min{}{} · {}",
            prefix,
            panel::route_distance_text(n.dist_remaining),
            n.eta_sec / 60.0,
            street,
            next_turn,
            panel::route_speed_text(n.current_speed)
        )
    } else {
        // P1 #46：显示路线来源（本地 A* / 在线 OSRM）
        let source = if eng.route_source.is_empty() {
            String::new()
        } else {
            format!(" · {}", eng.route_source)
        };
        // P1 #47：显示当前选中方案（推荐/避开高速/最短距离）
        let profile = alternatives_slot().lock().ok()
            .filter(|v| !v.is_empty())
            .map(|v| {
                let i = SELECTED_ALT.load(Ordering::SeqCst).min(v.len() - 1);
                format!(" · {}", v[i].0)
            })
            .unwrap_or_default();
        format!(
            "路线 {} · 约 {:.0} min（待出发）{}{}",
            panel::route_distance_text(r.total_distance),
            r.total_time / 60.0,
            source,
            profile
        )
    }
}

/// 导航 tick：有定位且处于导航态时推进 NavState，并更新语音路由器。
pub fn tick_nav() -> Option<String> {
    // P0-2：先轮询异步 OSRM 在线规划结果。本地失败后 plan() 返回 true 但 route=None，
    // 结果由后台线程算好后在此落地，否则在线路线永远不会应用到 UI/导航。
    {
        let mut eng = engine().lock().unwrap();
        if let Some(route) = eng.poll_osrm() {
            // 与本地规划一致：出发前把 HUD 对齐到整条路线。
            eng.nav.dist_remaining = route.total_distance;
            eng.nav.eta_sec = route.total_time;
            NAV_ACTIVE.store(false, Ordering::SeqCst);
            drop(eng);
            return Some(format!("在线路线已就绪 · {}", route_status()));
        }
    }
    if !NAV_ACTIVE.load(Ordering::SeqCst) {
        return None;
    }
    let Some((lat, lon, speed, _)) = gps_snapshot() else { return None };
    let speed_mps = speed / 3.6;
    let (advanced, route_snapshot, nav_snapshot) = {
        let mut eng = engine().lock().unwrap();
        let advanced = eng.tick(lat, lon, speed_mps);
        if advanced {
            (true, eng.route.clone(), Some(eng.nav.clone()))
        } else {
            (false, None, None)
        }
    };
    if !advanced {
        return None;
    }
    if let (Some(route), Some(nav)) = (route_snapshot.as_ref(), nav_snapshot.as_ref()) {
        panel::voice_update_nav(route, nav, speed_mps);
    }
    Some(route_status())
}

/// 后台导航轮询：把状态文本交回 UI 线程。
pub fn spawn_nav_loop<F>(apply: F)
where
    F: Fn(String) + Send + 'static,
{
    let apply = Arc::new(Mutex::new(apply));
    thread::spawn(move || loop {
        thread::sleep(Duration::from_millis(800));
        panel::sample_track();
        if let Some(status) = tick_nav() {
            let apply = Arc::clone(&apply);
            let _ = slint::invoke_from_event_loop(move || {
                if let Ok(f) = apply.lock() {
                    f(status);
                }
            });
        }
    });
}

/// 拖动地图：按当前 zoom 把像素位移换算成经纬度并写回设置。
pub fn map_pan(dx: f32, dy: f32) {
    let (lat, lon, zoom) = current_view();
    let lon_per_px = 360.0 / (256.0 * 2f64.powf(zoom));
    let lat_per_px = lon_per_px * lat.to_radians().cos().max(0.05);
    let rot = set_view_rotate_read().to_radians();
    let (dx, dy) = (dx as f64, dy as f64);
    // 屏幕位移按旋转角还原到东/南方向：与 Proj 的正向旋转互逆。
    let rx = dx * rot.cos() + dy * rot.sin();
    let ry = -dx * rot.sin() + dy * rot.cos();
    let mut s = Settings::load();
    s.put_f64(K_LON, (lon - rx * lon_per_px).clamp(-180.0, 180.0));
    s.put_f64(K_LAT, (lat + ry * lat_per_px).clamp(-85.0, 85.0));
    s.save();
}

/// 点击地图：换算坐标并给出最近 POI 提示。
pub fn map_click(x: f32, y: f32, width: u32, height: u32) -> String {
    use ferrisnav::map::obf::ObfFile;
    use ferrisnav::map::obf_poi::read_poi_index;
    use ferrisnav::model::proj::Proj;
    let (lat, lon, zoom) = current_view();
    let proj = Proj::new(lat, lon, zoom, set_view_rotate_read().to_radians(), width as f32, height as f32);
    let clat = proj.lat_of(x as f64, y as f64);
    let clon = proj.lon_of(x as f64, y as f64);
    let mut nearest = String::new();
    let mut context_poi: Option<(String, f64)> = None;
    if let Some((path, _, _)) = candidate_obfs().into_iter().find(|(p, _, _)| std::path::Path::new(p).is_file()) {
        if let Ok(file) = ObfFile::open(&path) {
            if let Ok(idx) = read_poi_index(&file, None) {
                let hits = idx.search_in_view(clat - 0.01, clat + 0.01, clon - 0.01, clon + 0.01, 20);
                if let Some(p) = hits.into_iter().min_by(|a, b| {
                    let da = (a.lat - clat).powi(2) + (a.lon - clon).powi(2);
                    let db = (b.lat - clat).powi(2) + (b.lon - clon).powi(2);
                    da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
                }) {
                    // 米制近似：haversine，供要素卡显示距离。
                    let dlat = (p.lat - clat).to_radians();
                    let dlon = (p.lon - clon).to_radians();
                    let ha = (dlat / 2.0).sin().powi(2)
                        + clat.to_radians().cos() * p.lat.to_radians().cos() * (dlon / 2.0).sin().powi(2);
                    let dist_m = 6371000.0 * 2.0 * ha.sqrt().atan2((1.0 - ha).sqrt());
                    let name = p.display_name().to_string();
                    nearest = format!(" · 最近：{}", name);
                    context_poi = Some((name, dist_m));
                }
            }
        }
    }
    // P2：写入点选上下文，UI 随后打开要素卡面板（长按/右键菜单）。
    panel::set_map_context(clat, clon, context_poi);
    format!("点击：{:.5}, {:.5}{}", clat, clon, nearest)
}

fn set_view_rotate_read() -> f64 {
    ferrisnav::core::offscreen_map::view_rotate()
}

fn zoom_by(delta: f64) -> ActionOutcome {
    let (lat, lon, zoom) = current_view();
    let next = (zoom + delta).clamp(3.0, 19.0);
    let mut s = Settings::load();
    s.put_f64(K_LAT, lat);
    s.put_f64(K_LON, lon);
    s.put_f64(K_ZOOM, next);
    s.save();
    if (next - zoom).abs() < 1e-9 {
        return ActionOutcome::hint_only(format!("缩放已达边界：{:.0}", zoom));
    }
    ActionOutcome::redraw(format!("缩放：{:.0} → {:.0}", zoom, next))
}

/// P1 #57：pitch 循环切换（90°=正射 2D / 75° / 60° / 45°）
pub fn pitch_cycle() -> ActionOutcome {
    const ORDER: [f64; 4] = [90.0, 75.0, 60.0, 45.0];
    let mut s = Settings::load();
    let current = s.get_f64(K_PITCH, 90.0);
    let idx = ORDER.iter().position(|&p| (p - current).abs() < 1.0).unwrap_or(0);
    let next = ORDER[(idx + 1) % ORDER.len()];
    s.put_f64(K_PITCH, next);
    s.save();
    if next >= 89.9 {
        ActionOutcome::redraw(format!("视角：正射 2D（{}°）", next))
    } else {
        ActionOutcome::redraw(format!("视角：3D 倾斜 {}°", next))
    }
}

fn cycle_grid() -> ActionOutcome {
    const ORDER: [&str; 5] = ["off", "wgs84", "utm", "gk3", "gk6"];
    let mut s = Settings::load();
    let cur = s.get(K_GRID_MODE, "off");
    let idx = ORDER.iter().position(|&x| x == cur).unwrap_or(0);
    let next = ORDER[(idx + 1) % ORDER.len()];
    s.put(K_GRID_MODE, next);
    s.put_bool(K_GRID, next != "off");
    s.save();
    if next == "off" {
        return ActionOutcome::redraw("坐标网格：已关闭".into());
    }
    let (lat, lon, _) = current_view();
    let mode = GridMode::from_str(next);
    let hint = format!("坐标网格：{}（{}）", next, format_label(lat, lon, mode));
    ActionOutcome::redraw(hint)
}

fn category_search(kw: &str) -> ActionOutcome {
    use ferrisnav::map::obf::ObfFile;
    use ferrisnav::map::obf_poi::read_poi_index;
    let mut history = SearchHistory::load();
    history.record(kw);
    results().lock().unwrap().clear();
    let (vlat, vlon, _) = current_view();
    let mut last_err = "无可用 OBF".to_string();
    for (path, _, _) in candidate_obfs() {
        let file = match ObfFile::open(&path) {
            Ok(f) => f,
            Err(e) => {
                last_err = e;
                continue;
            }
        };
        let idx = match read_poi_index(&file, None) {
            Ok(i) => i,
            Err(e) => {
                last_err = e;
                continue;
            }
        };
        let mut hits = idx.search_by_category(kw, 10000);
        if hits.is_empty() {
            last_err = format!("{} 无「{}」结果", path, kw);
            continue;
        }
        hits.sort_by(|a, b| {
            let da = (a.lat - vlat).powi(2) + (a.lon - vlon).powi(2);
            let db = (b.lat - vlat).powi(2) + (b.lon - vlon).powi(2);
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        });
        fill_results(&hits);
        let names: Vec<String> = hits
            .iter()
            .take(3)
            .map(|p| {
                let n = p.display_name();
                if n.is_empty() { p.kind() } else { n.to_string() }
            })
            .collect();
        return ActionOutcome::hint_only(format!(
            "类别「{}」：{} 个结果，最近：{}",
            kw,
            hits.len(),
            names.join("、")
        ));
    }
    ActionOutcome::hint_only(format!("类别「{}」：未找到（{}）", kw, last_err))
}

/// 搜索框提交：记录历史；类别词走类别索引，其它词按 POI/地址/公交三类本地索引汇总。
#[allow(dead_code)]
pub fn submit_search(text: &str) -> String {
    let q = text.trim();
    if q.is_empty() {
        return "搜索：请输入关键词".into();
    }
    // 类别词由 category_search 记录历史，这里只处理普通文本搜索，避免重复落盘。
    if !ferrisnav::map::obf_poi::category_tags(q).is_empty() {
        return category_search(q).hint;
    }
    let mut history = SearchHistory::load();
    history.record(q);
    results().lock().unwrap().clear();

    use ferrisnav::map::obf::ObfFile;
    use ferrisnav::map::obf_poi::read_poi_index;
    let mut last_err = "无可用 OBF".to_string();
    // P7 #63：跨所有候选 OBF 汇总三类本地命中，地址/公交结果条目真正进入结果列表。
    let mut items: Vec<SearchHit> = Vec::new();
    let mut addr_count = 0usize;
    let mut transit_count = 0usize;
    for (path, _, _) in candidate_obfs() {
        let file = match ObfFile::open(&path) {
            Ok(f) => f,
            Err(e) => {
                last_err = e;
                continue;
            }
        };
        // POI 名称索引
        if let Ok(idx) = read_poi_index(&file, None) {
            for p in idx.search_by_name(q, 20) {
                let n = p.display_name();
                let name = if n.is_empty() { p.kind() } else { n.to_string() };
                items.push(SearchHit::from_fields(name, p.lat, p.lon, "POI"));
            }
        }
        // 地址索引（城市/街道/门牌）——无该索引的 OBF 直接跳过，不计错。
        if let Ok(addr) = ferrisnav::map::obf_address::read_address_index(&file, None) {
            let hits = addr.search(q, 20);
            addr_count += hits.len();
            for e in hits {
                items.push(SearchHit::from_fields(e.full_name(), e.lat, e.lon, "地址"));
            }
        }
        // 公交索引（站点/线路）
        if let Ok(t) = ferrisnav::map::obf_transport::read_transport_index(&file, None) {
            let stops = t.search_stops(q, 20);
            let routes = t.search_routes(q, 20);
            transit_count += stops.len() + routes.len();
            for s in stops {
                items.push(SearchHit::from_fields(s.name.clone(), s.lat, s.lon, "公交"));
            }
            for r in routes {
                // 线路无单一坐标：用首末站中点或 fallback (0,0)；仅作列表条目。
                let (lat, lon) = match (r.stops.first(), r.stops.last()) {
                    (Some(a), Some(b)) => ((a.lat + b.lat) / 2.0, (a.lon + b.lon) / 2.0),
                    (Some(a), None) | (None, Some(a)) => (a.lat, a.lon),
                    _ => (0.0, 0.0),
                };
                items.push(SearchHit::from_fields(r.route_label(), lat, lon, "公交"));
            }
        }
    }
    if items.is_empty() {
        return format!("搜索「{}」：未找到（{}）", q, last_err);
    }
    // P7 #64：渐进半径搜索（对齐 OsmAnd SearchCoreAPI）。
    // 三档：1km / 5km / 20km。先按 score 降序排，然后按档位截断；
    // 近档命中足够（≥10 条）就不再放大，否则纳入远档。
    // 远档条目 score 不变，排序时仍按 score 优先（保证 POI 优先于地址）。
    items.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| {
        a.distance_m.partial_cmp(&b.distance_m).unwrap_or(std::cmp::Ordering::Equal)
    }));
    const TIERS_M: [f64; 3] = [1_000.0, 5_000.0, 20_000.0];
    const TIER_MIN: usize = 10;
    let mut picked: Vec<SearchHit> = Vec::new();
    let mut tier_used = 0usize;
    for (ti, &radius) in TIERS_M.iter().enumerate() {
        let bucket: Vec<SearchHit> = items.iter()
            .filter(|h| h.distance_m <= radius)
            .cloned()
            .collect();
        picked = bucket;
        tier_used = ti + 1;
        if picked.len() >= TIER_MIN { break; }
    }
    // 三档都不足时，保留全部 items（不限半径）。
    if picked.is_empty() && !items.is_empty() {
        picked = items.clone();
        tier_used = 3;
    }
    picked.truncate(20);
    let tier_label = match tier_used {
        1 => "1km",
        2 => "5km",
        3 => "20km",
        _ => "全局",
    };
    let names: Vec<String> = picked.iter().take(3).map(|h| h.name.clone()).collect();
    let poi_count = picked.iter().filter(|h| h.source == "POI").count();
    let total = picked.len();
    commit_results(picked);
    format!(
        "搜索「{}」：{} 条（POI {} · 地址 {} · 公交 {} · 半径 {}），最近：{}",
        q, total, poi_count, addr_count, transit_count, tier_label, names.join("、")
    )
}

/// 每个生成控件触发的统一入口。按文案分派到核心库，无法安全执行的动作给出明确提示。
pub fn activate(text: &str) -> String {
    if text.contains("收藏") {
        let fav = Favorites::load();
        return format!("收藏：{} 个点 / {} 个分组", fav.entries.len(), fav.groups.len());
    }
    if text.contains("历史") {
        let history = SearchHistory::load();
        return format!("历史：{} 条记录", history.entries().len());
    }
    if text.contains("图层") || text.contains("瓦片") || text.contains("等高线") {
        let settings = Settings::load();
        let layers = LayerSet::from_settings(&settings);
        return format!("图层：{}", layers.ui_lines().join(" "));
    }
    if text.contains("夜间") || text.contains("白天") || text.contains("昼夜") {
        let mut settings = Settings::load();
        let night = text.contains("夜间");
        settings.put(K_DAYNIGHT, if night { "night" } else { "day" });
        settings.save();
        return format!("昼夜模式已写入：{}", if night { "night" } else { "day" });
    }
    if text.contains("搜索") || text.contains("查找") {
        let mut history = SearchHistory::load();
        history.record(text);
        return format!("已记录搜索词：{}", text);
    }
    if text.contains("语音") || text.contains("播报") || text.contains("TTS") {
        let settings = Settings::load();
        return format!(
            "语音：{} · {} · 后端 Piper TTS（zh_CN-huayan-medium）",
            if settings.get_bool(K_VOICE, true) { "开启" } else { "关闭" },
            ferrisnav::voice::tts::status_line()
        );
    }
    if text.contains("路线") || text.contains("导航") || text.contains("行程") {
        return route_status();
    }
    if text.contains("下载") || text.contains("更新") || text.contains("区域") {
        let settings = Settings::load();
        let map_dir = settings.get(K_MAPDIR, "");
        let dir = if map_dir.trim().is_empty() {
            ferrisnav::data::downloader::DownloadManager::default_dir()
        } else {
            std::path::PathBuf::from(map_dir)
        };
        let mgr = ferrisnav::data::resources::ResourceManager::load(dir.clone())
            .unwrap_or_else(|_| ferrisnav::data::resources::ResourceManager::new(dir.clone()));
        let installed = mgr
            .list()
            .iter()
            .filter(|r| r.state == ferrisnav::data::resources::ResourceState::Installed)
            .count();
        let regions = ferrisnav::map::region_tree::RegionTree::open(
            &ferrisnav::map::region_tree::RegionTree::builtin_path(),
        )
        .map(|t| t.len())
        .unwrap_or(0);
        return format!(
            "资源：已安装 {} 项 · 区域树 {} 个节点 · 目录 {}",
            installed,
            regions,
            dir.display()
        );
    }
    if text.contains("设置") || text.contains("单位") || text.contains("语言") {
        let settings = Settings::load();
        let units = settings.get("units", "METRIC");
        let lang = ferrisnav::core::i18n::current_language(&settings);
        let style = settings.get(K_STYLE, "default.render.xml");
        return format!(
            "设置：单位 {} · 语言 {} · 样式 {} · 出行 {} · 键数 {}",
            units,
            lang,
            style,
            settings.get(K_VEHICLE, "car"),
            settings.keys("").len()
        );
    }
    // P7：只有明确的"退出程序"类控件才真正请求退出；避免误伤"退出测量"等文案。
    if matches!(text.trim(), "退出" | "退出程序" | "退出（Esc）" | "Esc=退出程序") {
        request_exit();
        return "正在退出…".to_string();
    }
    // P7：其余未识别控件给出明确提示，不再假装"已触发"。
    format!("无对应可执行动作：{}", text)
}
