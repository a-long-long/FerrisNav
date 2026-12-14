// 双 Slint UI 共用的控件动作分发：把逐控件点击映射到 FerrisNav 核心库。
// UI 骨架从 OsmAnd 源码提取，行为入口沿用旧 Slint 回调命名与核心库公开 API。

use ferrisnav::core::grid::{format_label, GridMode};
use ferrisnav::core::offscreen_map::{render_to_rgba, OffscreenMapInput};
use ferrisnav::core::settings::{Settings, K_GRID, K_GRID_MODE, K_LAT, K_LON, K_ZOOM};
use ferrisnav::data::favorites::Favorites;
use ferrisnav::data::search_history::SearchHistory;
use ferrisnav::map::layers::LayerSet;
use ferrisnav::map::style_engine::RenderContext;
use std::sync::atomic::{AtomicBool, Ordering};

/// 重渲染防重入：大帧渲染放后台线程，渲染中再次触发动作直接提示。
static RENDER_BUSY: AtomicBool = AtomicBool::new(false);

fn try_begin_render() -> bool {
    RENDER_BUSY.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_ok()
}

fn end_render() {
    RENDER_BUSY.store(false, Ordering::SeqCst);
}

/// 定位按钮：读取实际设置，给 UI 一个可验证的反馈。
pub fn locate() -> String {
    let settings = Settings::load();
    let map_dir = settings.get("mapdir", "未设置");
    format!("定位入口已触发；地图目录：{}", map_dir)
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
    };
    let (w, h, rgba) = render_to_rgba(&input)?;
    let mut buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(w, h);
    buffer.make_mut_bytes().copy_from_slice(&rgba);
    Ok(slint::Image::from_rgba8(buffer))
}

/// 候选 OBF：(路径, 默认视野中心纬度, 默认视野中心经度)。
/// 优先级：FERRISNAV_OBF > 澳门样本 > 北京样本。
fn candidate_obfs() -> Vec<(String, f64, f64)> {
    let mut v = Vec::new();
    if let Ok(p) = std::env::var("FERRISNAV_OBF") {
        v.push((p, 22.1987, 113.5439));
    }
    v.push(("F:/net.osmand.plus/files/Macao_asia.obf".into(), 22.1987, 113.5439));
    v.push(("E:/Osmand/map_data/China_beijing_asia_2.obf".into(), 39.9042, 116.4074));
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
#[allow(dead_code)]
pub fn view_status() -> (String, String) {
    let s = Settings::load();
    let (lat, lon, zoom) = current_view();
    let coord = match grid_mode_of(&s) {
        Some(m) => format_label(lat, lon, m),
        None => format!("{:.5}°N  {:.5}°E", lat, lon),
    };
    (coord, format!("zoom {:.0} · {}", zoom, active_obf_name()))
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

        let style_path = RenderStyle::builtin_dir().join("default.render.xml");
        let style = match RenderStyle::open(&style_path) {
            Ok(s) => s,
            Err(e) => {
                last_err = format!("样式加载失败: {}", e);
                continue;
            }
        };
        let mut style_ctx = RenderContext::default();
        style_ctx.road_style = "default".into();
        style_ctx.app_mode = "car".into();

        let input = OffscreenMapInput {
            view_lat: lat,
            view_lon: lon,
            zoom,
            width,
            height,
            obf_file: Some(&file),
            obf_objects: &visible,
            gps_lat: None,
            gps_lon: None,
            route_points: &[],
            tiles: &[],
            terrain_tiles: &[],
            terrain_view_zoom: zoom,
            layers: None,
            style: Some(&style),
            style_ctx,
            night: false,
        };
        let (w, h, mut rgba) = render_to_rgba(&input)?;
        if let Some(mode) = grid {
            draw_grid_overlay(&mut rgba, w, h, lat, lon, zoom, mode);
        }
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
    let proj = Proj::new(lat, lon, zoom, 0.0, w as f32, h as f32);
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
        "放大" => return Some(zoom_by(1.0)),
        "缩小" => return Some(zoom_by(-1.0)),
        "正北朝上" => {
            let mut s = Settings::load();
            s.put("view.rotate", "0");
            s.put_bool("loc.follow", false);
            s.save();
            return Some(ActionOutcome::redraw(
                "正北朝上：旋转复位，跟随已关闭".into(),
            ));
        }
        "网格" => return Some(cycle_grid()),
        _ => {}
    }
    if !ferrisnav::map::obf_poi::category_tags(t).is_empty() {
        return Some(category_search(t));
    }
    None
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
        settings.put("daynight", if night { "night" } else { "day" });
        settings.save();
        return format!("昼夜模式已写入：{}", if night { "night" } else { "day" });
    }
    if text.contains("搜索") || text.contains("查找") {
        let mut history = SearchHistory::load();
        history.record(text);
        return format!("已记录搜索词：{}", text);
    }
    if text.contains("语音") || text.contains("播报") || text.contains("TTS") {
        return format!("语音入口已触发：{}（VoiceRouter/VoicePlayer 已保留）", text);
    }
    if text.contains("路线") || text.contains("导航") || text.contains("行程") {
        return format!("路线入口已触发：{}（起终点交由 fnav_plan / RoadGraph::plan）", text);
    }
    if text.contains("下载") || text.contains("更新") || text.contains("区域") {
        return format!("资源入口已触发：{}（ResourceManager/DownloadManager 已保留）", text);
    }
    if text.contains("设置") || text.contains("单位") || text.contains("语言") {
        let settings = Settings::load();
        return format!("设置入口已触发：{}（当前键数 {}）", text, settings.keys("").len());
    }
    if text.contains("退出") {
        return "退出动作已收到；Slint 窗口关闭由各 UI 入口处理".to_string();
    }
    format!("已触发：{}", text)
}
