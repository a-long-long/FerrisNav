// P1 管理面板：把收藏/历史/标记/停车/GPX/图层/设置/下载/语音/工具接到真实核心 API。
// UI 只负责渲染 `PanelView`；所有状态与后台任务都收敛在本模块，避免阻塞 UI 线程。

use ferrisnav::core::daynight;
use ferrisnav::core::i18n;
use ferrisnav::core::settings::{
    Settings, K_AUTOSCALE, K_DAYNIGHT, K_FAV_SHOW, K_GPXDIR, K_GPX_SHOW, K_LANGUAGE, K_LAT,
    K_LON, K_MAPDIR, K_MARKERS_SHOW, K_ONLINESEARCH, K_ONLINE_ENGINE, K_PNGDIR, K_STYLE,
    K_UNITS, K_VEHICLE, K_VOICE,
};
use ferrisnav::core::units::{format_distance, format_speed, Units};
use ferrisnav::data::downloader::{DownloadEvent, DownloadItem, DownloadManager};
use ferrisnav::data::favorites::{FavoriteEntry, Favorites};
use ferrisnav::data::gpx::{GpxFile, TrackRecorder};
use ferrisnav::data::markers::MapMarkers;
use ferrisnav::data::parking::Parking;
use ferrisnav::data::resources::{ResourceManager, ResourceOrigin, ResourceState};
use ferrisnav::data::search_history::SearchHistory;
use ferrisnav::map::layers::{layer_display_name, LayerSet, LAYER_KEYS};
use ferrisnav::map::region_tree::RegionTree;
use ferrisnav::map::tiles;
use ferrisnav::model::route::{NavState, Route};
use ferrisnav::voice::router::VoiceRouter;
use ferrisnav::voice::tts::{self, VoicePlayer};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const TAB_KEYS: [&str; 10] = [
    "favorites", "history", "markers", "parking", "gpx", "layers", "settings", "downloads",
    "voice", "tools",
];

/// 交给 UI 渲染的面板快照；`redraw`/`refresh_results` 指示调用方联动地图与搜索结果。
pub struct PanelView {
    pub open: bool,
    pub title: String,
    pub actions: Vec<String>,
    pub lines: Vec<String>,
    pub deletable: bool,
    pub show_input: bool,
    pub placeholder: String,
    pub input: String,
    pub hint: Option<String>,
    pub redraw: bool,
    pub refresh_results: bool,
}

impl PanelView {
    fn closed(hint: Option<String>, redraw: bool, refresh_results: bool) -> Self {
        Self {
            open: false,
            title: "管理面板".into(),
            actions: Vec::new(),
            lines: Vec::new(),
            deletable: false,
            show_input: false,
            placeholder: String::new(),
            input: String::new(),
            hint,
            redraw,
            refresh_results,
        }
    }

    fn open_view(
        title: &str,
        lines: Vec<String>,
        actions: Vec<String>,
        deletable: bool,
        show_input: bool,
        placeholder: &str,
        input: &str,
    ) -> Self {
        Self {
            open: true,
            title: title.into(),
            actions,
            lines,
            deletable,
            show_input,
            placeholder: placeholder.into(),
            input: input.into(),
            hint: None,
            redraw: false,
            refresh_results: false,
        }
    }
}

#[derive(Clone)]
enum DlRow {
    None,
    Installed(String),
    Item(String),
    Region(String),
}

struct PanelState {
    tab: String,
    input: String,
    download_filter: String,
    download_progress: String,
    dl_rows: Vec<DlRow>,
    gpx_files: Vec<PathBuf>,
    seen_remote_rev: u64,
    last_export: String,
    /// P2 #11：设置面板输入模式（""=无输入框，"tile_custom"=输入自定义 XYZ URL）
    settings_input_mode: String,
    /// P2 #20：导出分辨率索引（0=1280, 1=1920, 2=2560）
    export_res_idx: usize,
    /// P2 #27：是否已在越界提示中（避免每帧重复提示）
    mbtiles_out_of_coverage: bool,
    /// P2 #29：是否已在 zoom 越界提示中
    mbtiles_zoom_out_of_range: bool,
    /// 上次轮询时记录的当前瓦片源，用于切源时重置越界提示状态
    mbtiles_seen_source: String,
    /// P1 对话框：Some 时 build_tab 渲染确认浮层（确定/取消），点击走 dispatch_dialog。
    dialog: Option<DialogKind>,
}

/// P1 对话框种类：复用面板 lines/actions/输入框契约，无需改 Slint。
#[derive(Clone, Copy, Debug, PartialEq)]
enum DialogKind {
    Exit,
    ClearFavorites,
    DownloadView,
    LocateByCoord,
    RouteParams,
}

impl DialogKind {
    /// 把工具页的「对话框·X」动作串解析为种类。
    fn from_action(act: &str) -> Option<Self> {
        if !act.starts_with("对话框·") { return None; }
        Some(match act {
            "对话框·退出确认" => Self::Exit,
            "对话框·清空收藏" => Self::ClearFavorites,
            "对话框·下载当前视野" => Self::DownloadView,
            "对话框·按坐标定位" => Self::LocateByCoord,
            "对话框·路线参数" => Self::RouteParams,
            _ => return None,
        })
    }

    /// P4：对话框标题走 i18n，随界面语言切换。
    fn title(self, lang: &str) -> &'static str {
        match self {
            Self::Exit => i18n::t("dialog.exit", lang),
            Self::ClearFavorites => i18n::t("dialog.clear_favorites", lang),
            Self::DownloadView => i18n::t("dialog.download_view", lang),
            Self::LocateByCoord => i18n::t("dialog.locate_coord", lang),
            Self::RouteParams => i18n::t("dialog.route_params", lang),
        }
    }

    /// P4：对话框正文走 i18n，随界面语言切换。
    fn body(self, lang: &str) -> Vec<String> {
        let key = match self {
            Self::Exit => "dialog.exit_body",
            Self::ClearFavorites => "dialog.clear_favorites_body",
            Self::DownloadView => "dialog.download_view_body",
            Self::LocateByCoord => "dialog.locate_coord_body",
            Self::RouteParams => "dialog.route_params_body",
        };
        vec![i18n::t(key, lang).into()]
    }

    fn show_input(self) -> bool { self == Self::LocateByCoord }
}

impl Default for PanelState {
    fn default() -> Self {
        Self {
            tab: "favorites".into(),
            input: String::new(),
            download_filter: String::new(),
            download_progress: String::new(),
            dl_rows: Vec::new(),
            gpx_files: Vec::new(),
            seen_remote_rev: 0,
            last_export: String::new(),
            settings_input_mode: String::new(),
            export_res_idx: 0,
            mbtiles_out_of_coverage: false,
            mbtiles_zoom_out_of_range: false,
            mbtiles_seen_source: String::new(),
            dialog: None,
        }
    }
}

fn state() -> &'static Mutex<PanelState> {
    static S: OnceLock<Mutex<PanelState>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(PanelState::default()))
}

/// P2 地图上下文：最近一次点选的坐标与最近 POI，供要素卡右键/长按面板消费。
#[derive(Clone, Debug)]
struct MapContext {
    lat: f64,
    lon: f64,
    poi: Option<(String, f64)>, // (名称, 距点选位置米)
}

fn map_context_slot() -> &'static Mutex<Option<MapContext>> {
    static C: OnceLock<Mutex<Option<MapContext>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(None))
}

/// 由 map_click 写入点选上下文。
pub fn set_map_context(lat: f64, lon: f64, poi: Option<(String, f64)>) {
    *map_context_slot().lock().unwrap() = Some(MapContext { lat, lon, poi });
}

/// 打开地图点选的要素卡面板（设为终点/收藏/避开道路等动作复用 panel-actions）。
pub fn panel_context() -> PanelView {
    let ctx = map_context_slot().lock().unwrap().clone();
    let ctx_lang = i18n::current_language(&Settings::load());
    let Some(ctx) = ctx else {
        return PanelView::open_view(
            i18n::t("context.title", &ctx_lang),
            vec!["尚未点选地图位置".into()],
            vec![], false, false, "", "",
        );
    };
    let card = match &ctx.poi {
        Some((name, dist)) => ferrisnav::map::feature_card::FeatureCard::with_poi(
            ctx.lat, ctx.lon, name, *dist, "",
        ),
        None => ferrisnav::map::feature_card::FeatureCard::coordinate_only(ctx.lat, ctx.lon),
    };
    let mut st = state().lock().unwrap();
    st.tab = "context".to_string();
    st.dialog = None;
    let lines = card.to_ui_lines();
    let actions = card.actions.clone();
    let mut v = PanelView::open_view(
        i18n::t("context.title", &ctx_lang), lines, actions, false, false, "", &st.input,
    );
    v.open = true;
    v
}

#[derive(Default)]
struct RemoteSlot {
    loading: bool,
    items: Vec<DownloadItem>,
    loaded: bool,
    error: String,
    revision: u64,
    last_msg: Option<String>,
}

fn remote_slot() -> &'static Mutex<RemoteSlot> {
    static R: OnceLock<Mutex<RemoteSlot>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(RemoteSlot::default()))
}

fn dl_mgr_slot() -> &'static Mutex<Option<DownloadManager>> {
    static M: OnceLock<Mutex<Option<DownloadManager>>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(None))
}

fn voice_player_slot() -> &'static Mutex<Option<VoicePlayer>> {
    static V: OnceLock<Mutex<Option<VoicePlayer>>> = OnceLock::new();
    V.get_or_init(|| Mutex::new(None))
}

fn router_slot() -> &'static Mutex<Option<(VoiceRouter, String)>> {
    static R: OnceLock<Mutex<Option<(VoiceRouter, String)>>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(None))
}

fn voice_install_slot() -> &'static Mutex<Option<Result<(), String>>> {
    static V: OnceLock<Mutex<Option<Result<(), String>>>> = OnceLock::new();
    V.get_or_init(|| Mutex::new(None))
}

static VOICE_INSTALLING: AtomicBool = AtomicBool::new(false);

fn gpx_overlay_slot() -> &'static Mutex<Vec<(f64, f64)>> {
    static G: OnceLock<Mutex<Vec<(f64, f64)>>> = OnceLock::new();
    G.get_or_init(|| Mutex::new(Vec::new()))
}

fn track_slot() -> &'static Mutex<Option<TrackRecorder>> {
    static T: OnceLock<Mutex<Option<TrackRecorder>>> = OnceLock::new();
    T.get_or_init(|| Mutex::new(None))
}

/// 当前 GPX 叠加点（供渲染线程读取）。
pub(super) fn gpx_overlay_points() -> Vec<(f64, f64)> {
    gpx_overlay_slot().lock().map(|g| g.clone()).unwrap_or_default()
}

/// 后台轮询采样轨迹点（仅在录制开关打开时生效）。
pub(super) fn sample_track() {
    let mut guard = match track_slot().lock() {
        Ok(g) => g,
        Err(_) => return,
    };
    let Some(rec) = guard.as_mut() else { return };
    if !rec.is_on() {
        return;
    }
    let Some((lat, lon, speed_kmh, _)) = super::gps_snapshot() else { return };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    rec.add(lat, lon, (speed_kmh / 3.6) as f32, now);
}

fn home_dir() -> PathBuf {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home)
}

fn map_dir() -> PathBuf {
    let s = Settings::load();
    let dir = s.get(K_MAPDIR, "");
    if dir.trim().is_empty() {
        DownloadManager::default_dir()
    } else {
        PathBuf::from(dir)
    }
}

fn gpx_dir() -> PathBuf {
    let s = Settings::load();
    let dir = s.get(K_GPXDIR, "");
    if dir.trim().is_empty() {
        home_dir().join(".navdesktop").join("gpx")
    } else {
        PathBuf::from(dir)
    }
}

fn png_dir() -> PathBuf {
    let s = Settings::load();
    let dir = s.get(K_PNGDIR, "");
    if dir.trim().is_empty() {
        home_dir().join(".navdesktop").join("exports")
    } else {
        PathBuf::from(dir)
    }
}

fn current_center() -> (f64, f64) {
    if let Some((lat, lon, _, _)) = super::gps_snapshot() {
        return (lat, lon);
    }
    let (lat, lon, _) = super::current_view();
    (lat, lon)
}

fn onoff(v: bool) -> &'static str {
    if v { "开启" } else { "关闭" }
}

fn vehicle_label(v: &str) -> &'static str {
    match v {
        "bicycle" => "自行车",
        "pedestrian" => "步行",
        "public_transport" => "公交",
        "truck" => "卡车",
        _ => "驾车",
    }
}

fn daynight_label(v: &str) -> &'static str {
    match v {
        "night" => "夜间",
        "auto" => "自动",
        _ => "白天",
    }
}

fn units_label(u: Units) -> &'static str {
    match u {
        Units::Metric => "公制",
        Units::Imperial => "英制",
        Units::Nautical => "海里",
    }
}

fn lang_label(code: &str) -> &'static str {
    match code {
        "en-US" => "English (US)",
        _ => "中文（简体）",
    }
}

/// P4：注册表 key → 设置行名称的 i18n key。
fn setting_name_key(reg_key: &str) -> &'static str {
    match reg_key {
        "daynight" => "settings.daynight",
        "map.lang" => "settings.language",
        "poi.show" => "settings.poi_show",
        "grid" => "settings.grid",
        "favorites.show" => "settings.favorites_show",
        "gpx.show" => "settings.gpx_show",
        "vehicle" => "settings.vehicle",
        "voice" => "settings.voice",
        "ui.hudLayout" => "settings.hud_layout",
        "ui.distance_units" => "settings.units",
        _ => "menu.panel",
    }
}

/// P4：注册表 key + 当前原始值 → 设置行取值的 i18n key。
/// 布尔项（无枚举）按 1/0 映射开/关；枚举项按各自取值映射。
fn setting_value_key(reg_key: &str, raw: &str) -> &'static str {
    match (reg_key, raw) {
        (_, "1") => "value.on",
        (_, "0") => "value.off",
        ("daynight", "day") => "settings.daynight.day",
        ("daynight", "night") => "settings.daynight.night",
        ("daynight", "auto") => "settings.daynight.auto",
        ("vehicle", "car") => "route.vehicle.car",
        ("vehicle", "bicycle") => "route.vehicle.bicycle",
        ("vehicle", "pedestrian") => "route.vehicle.pedestrian",
        ("vehicle", "public_transport") => "route.vehicle.public_transport",
        ("vehicle", "truck") => "route.vehicle.truck",
        ("ui.hudLayout", "phone") => "settings.hud_layout.phone",
        ("ui.hudLayout", "desktop") => "settings.hud_layout.desktop",
        ("ui.distance_units", "METRIC") => "settings.unit.metric",
        ("ui.distance_units", "IMPERIAL") => "settings.unit.imperial",
        ("map.lang", "zh_CN") => "settings.map_lang.zh_cn",
        ("map.lang", "en") => "settings.map_lang.en",
        ("map.lang", "auto") => "settings.map_lang.auto",
        _ => "",
    }
}

/// P4：生成一条本地化的可编辑设置行（显示用；点击仍按行索引分派）。
fn localized_setting_row(reg_key: &str, store: &str, raw: &str, lang: &str) -> String {
    let name = i18n::t(setting_name_key(reg_key), lang);
    let value_key = setting_value_key(reg_key, raw);
    // 未知取值回退到注册表 display_value，保证不丢信息。
    let value = if value_key.is_empty() {
        ferrisnav::core::settings_registry::display_value(reg_key, raw)
    } else {
        i18n::t(value_key, lang).to_string()
    };
    let _ = store; // 行文本不依赖存储 key；保留参数以对齐 EDITABLE_KEYS 元组语义
    format!("{} {}：{}", i18n::t("settings.toggle", lang), name, value)
}

fn style_label(key: &str) -> String {
    let path = super::resolve_style_path(key);
    path.file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.trim_end_matches(".render.xml").to_string())
        .unwrap_or_else(|| key.to_string())
}

/// P2 #10：瓦片源 ID → 显示名
fn tile_source_label(id: &str) -> String {
    match id {
        "" => "关闭（仅 OBF 矢量）".into(),
        "esri" => "Esri 卫星影像".into(),
        "osm" => "OpenStreetMap".into(),
        "topo" => "OpenTopoMap".into(),
        "carto_light" => "Carto 浅色".into(),
        "carto_dark" => "Carto 深色".into(),
        "cycle" => "CycleOSM".into(),
        "custom" => "自定义 XYZ".into(),
        other if other.starts_with("mb_") => format!("MBTiles · {}", &other[3..]),
        other => other.into(),
    }
}

/// P2 #13：瓦片透明度设置 → 显示名
fn tile_opacity_label(s: &Settings) -> String {
    let v = s.get_f64(ferrisnav::core::settings::K_TILE_OPACITY, 1.0);
    if (v - 1.0).abs() < 0.01 { "100%（不透明）".into() }
    else if (v - 0.75).abs() < 0.01 { "75%".into() }
    else if (v - 0.5).abs() < 0.01 { "50%（半透明）".into() }
    else if (v - 0.3).abs() < 0.01 { "30%（浅色底图）".into() }
    else { format!("{:.0}%", v * 100.0) }
}

/// P2 #37：叠加瓦片源标签——空=无叠加；否则显示源 id
fn overlay_label(s: &Settings) -> String {
    let v = s.get(ferrisnav::core::settings::K_TILE_OVERLAY, "");
    if v.is_empty() { "（无叠加）".into() } else { v }
}

/// P2 #37：缓存上限标签
fn cache_limit_label(s: &Settings) -> String {
    let v = s.get_f64(ferrisnav::core::settings::K_TILE_CACHE_LIMIT, 5000.0);
    format!("{}", v as usize)
}

fn online_route_on(s: &Settings) -> bool {
    let v = s.get(K_ONLINE_ENGINE, "");
    !(v.is_empty() || v == "off")
}

fn human_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / 1024.0 / 1024.0)
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{} B", bytes)
    }
}

fn tab_title(tab: &str, lang: &str) -> &'static str {
    let key = match tab {
        "favorites" => "menu.favorites",
        "history" => "menu.history",
        "markers" => "menu.markers",
        "parking" => "menu.parking",
        "gpx" => "menu.gpx",
        "layers" => "menu.layers",
        "settings" => "menu.settings",
        "downloads" => "menu.downloads",
        "voice" => "menu.voice",
        "tools" => "menu.tools",
        "context" => "context.title",
        _ => "menu.panel",
    };
    i18n::t(key, lang)
}

fn build_tab(st: &mut PanelState, tab: &str) -> PanelView {
    // P1 对话框：有活动对话框时优先渲染确认浮层（确定/取消），复用既有 lines/actions 契约。
    if let Some(kind) = st.dialog {
        let lang = i18n::current_language(&Settings::load());
        let mut lines = kind.body(&lang);
        lines.push(format!("{}：{}", i18n::t("dialog.current_page", &lang), tab_title(tab, &lang)));
        return PanelView::open_view(
            kind.title(&lang),
            lines,
            vec![i18n::t("dialog.ok", &lang).into(), i18n::t("dialog.cancel", &lang).into()],
            false,
            kind.show_input(),
            if kind.show_input() { i18n::t("dialog.latlon", &lang) } else { "" },
            &st.input,
        );
    }
    let lang = i18n::current_language(&Settings::load());
    let title = tab_title(tab, &lang);
    match tab {
        "favorites" => {
            let fav = Favorites::load();
            let lines = fav
                .entries
                .iter()
                .map(|e| format!("{} · {:.5}, {:.5} · {}", e.name, e.lat, e.lon, e.group))
                .collect();
            PanelView::open_view(
                title,
                lines,
                vec!["添加当前位置为收藏".into()],
                true,
                true,
                "收藏名称（留空自动命名）",
                &st.input,
            )
        }
        "history" => {
            let hist = SearchHistory::load();
            let lines = hist
                .entries()
                .iter()
                .map(|q| format!("搜索记录：{}", q))
                .collect();
            PanelView::open_view(
                title,
                lines,
                vec!["清空搜索历史".into()],
                false,
                false,
                "",
                &st.input,
            )
        }
        "markers" => {
            let mark = MapMarkers::load();
            let lines = mark
                .markers
                .iter()
                .map(|m| format!("{} · {:.5}, {:.5} · {}", m.name, m.lat, m.lon, m.color))
                .collect();
            PanelView::open_view(
                title,
                lines,
                vec!["添加当前位置为标记".into()],
                true,
                true,
                "标记名称（留空自动命名）",
                &st.input,
            )
        }
        "parking" => {
            let parking = Parking::load();
            let lines = parking
                .spots
                .iter()
                .map(|p| {
                    format!(
                        "{} · 已停 {} 分钟 · {:.5}, {:.5}",
                        p.name,
                        Parking::minutes(p),
                        p.lat,
                        p.lon
                    )
                })
                .collect();
            PanelView::open_view(
                title,
                lines,
                vec!["记录当前位置停车点".into(), "清空停车记录".into()],
                true,
                true,
                "停车点名称（留空自动命名）",
                &st.input,
            )
        }
        "gpx" => {
            let dir = gpx_dir();
            let filter = st.input.trim().to_ascii_lowercase();
            let mut files: Vec<PathBuf> = fs::read_dir(&dir)
                .ok()
                .map(|rd| {
                    rd.flatten()
                        .map(|e| e.path())
                        .filter(|p| {
                            p.extension()
                                .and_then(|e| e.to_str())
                                .map_or(false, |e| e.eq_ignore_ascii_case("gpx"))
                        })
                        .collect()
                })
                .unwrap_or_default();
            files.sort();
            if !filter.is_empty() {
                files.retain(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .map_or(false, |n| n.to_ascii_lowercase().contains(&filter))
                });
            }
            let lines = files
                .iter()
                .map(|p| {
                    let name = p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("未命名.gpx");
                    let size = fs::metadata(p).map(|m| m.len()).unwrap_or(0);
                    format!("{} · {}", name, human_size(size))
                })
                .collect();
            st.gpx_files = files;
            let recording = track_slot()
                .lock()
                .ok()
                .and_then(|g| g.as_ref().map(|r| (r.is_on(), r.count())))
                .unwrap_or((false, 0));
            let start_label = if recording.0 {
                format!("停止并保存轨迹（当前 {} 点）", recording.1)
            } else {
                "开始记录轨迹".to_string()
            };
            PanelView::open_view(
                title,
                lines,
                vec![start_label, "清除 GPX 叠加".into()],
                true,
                true,
                "筛选 GPX 文件名…",
                &st.input,
            )
        }
        "layers" => {
            let s = Settings::load();
            let layers = LayerSet::from_settings(&s);
            let lines = LAYER_KEYS
                .iter()
                .map(|&key| {
                    let mark = if layers.enabled(key) { "√" } else { " " };
                    format!("[{}] {}", mark, layer_display_name(key))
                })
                .collect();
            PanelView::open_view(
                title,
                lines,
                vec!["全部开启".into(), "全部关闭".into()],
                false,
                false,
                "",
                &st.input,
            )
        }
        "settings" => {
            let s = Settings::load();
            let lang = i18n::current_language(&s);
            // P0/P4：注册表驱动的可点击设置行，显示在列表最前（idx 0..N 由 panel_row_activated 处理）。
            // P4：行文本走 i18n（点击仍按行索引分派，本地化不影响行为）。
            let editable: Vec<String> = ferrisnav::core::settings_registry::EDITABLE_KEYS
                .iter()
                .map(|(reg_key, store)| {
                    let def = ferrisnav::core::settings_registry::find(reg_key).unwrap();
                    let cur = s.get(store, def.default_value);
                    localized_setting_row(reg_key, store, &cur, &lang)
                })
                .collect();
            let units = Units::from_str(&s.get(K_UNITS, "METRIC"));
            let dn = s.get(K_DAYNIGHT, "day");
            let effective_night = daynight::is_night(&dn, 8);
            let vehicle = vehicle_label(&s.get(K_VEHICLE, "car"));
            let style_key = s.get(K_STYLE, "default.render.xml");
            let style = style_label(&style_key);
            let (coord, info) = super::view_status();
            let tile_src = s.get(ferrisnav::core::settings::K_TILE, "");
            let tile_label = if tile_src.is_empty() {
                "关闭（仅 OBF 矢量）".to_string()
            } else {
                tile_source_label(&tile_src)
            };
            // P2 #23：列出已注册的 MBTiles 离线源
            let mb_raw = s.get(ferrisnav::core::settings::K_MBTILES, "");
            let mb_list: Vec<&str> = mb_raw.split(';').map(|x| x.trim()).filter(|x| !x.is_empty()).collect();
            let mb_line = if mb_list.is_empty() {
                "离线 MBTiles：（未加载）".into()
            } else {
                format!("离线 MBTiles：{} 个 · {}", mb_list.len(), mb_list.join("；"))
            };
            // P2 #26：逐张离线地图的元数据行（格式/z 范围/tile 数/bounds）
            let mut mb_meta_lines: Vec<String> = super::tiles_overlay::list_mbtiles_sources()
                .iter()
                .filter_map(|(id, name, _)| super::tiles_overlay::mbtiles_info_line(id, name))
                .collect();
            let mut lines = vec![
                format!("视图：{} · {}", coord, info),
                format!("样式：{} · 出行：{}", style, vehicle),
                format!(
                    "昼夜：{}（当前{}）· 单位：{}",
                    daynight_label(&dn),
                    if effective_night { "夜间" } else { "白天" },
                    units_label(units)
                ),
                format!(
                    "语言：{} · 语音：{}（{}）",
                    lang_label(&lang),
                    onoff(s.get_bool(K_VOICE, true)),
                    tts::status_line()
                ),
                format!(
                    "在线搜索：{} · 在线路由：{}",
                    onoff(s.get_bool(K_ONLINESEARCH, false)),
                    onoff(online_route_on(&s))
                ),
                // P1 #43：在线路由引擎详情 + routing profile 参数
                format!(
                    "在线路由引擎：{} · 出行参数：heuristic {:.1} · speedFactor {:.1}",
                    s.get(K_ONLINE_ENGINE, "off"),
                    ferrisnav::route::routing_params::RoutingParams::open_builtin()
                        .map(|p| p.heuristic_coefficient("car")).unwrap_or(1.0),
                    ferrisnav::route::routing_params::RoutingParams::open_builtin()
                        .map(|p| p.speed_factor("car")).unwrap_or(1.0)
                ),
                mb_line,
                super::tiles_overlay::cache_stats_line(),
                {
                    let (vlat, vlon, vzoom) = super::current_view();
                    // 默认桌面屏幕 1280x800；实际尺寸由调用方后续传入
                    super::tiles_overlay::viewport_cache_line(vlat, vlon, vzoom, 1280, 800)
                },
                // P1 #38：GPS 状态摘要（定位质量/卫星数/HDOP/海拔/速度/航向）
                super::gps_status_summary(),
                // P1 #40：卫星 SNR 摘要（used/view 视野数 + SNR>30/40 计数）
                super::satellite_summary(),
                // P2 #39：传感器状态行
                format!("传感器：{}", super::sensor_status_summary()),
                // P1 #48：搜索结果计数行
                super::search_result_summary(),
                // P1 #58：当前语言行
                format!("语言：{}", ferrisnav::core::i18n::current_language(&ferrisnav::core::settings::Settings::load())),
                // P1 #60：插件状态行
                ferrisnav::core::plugins::plugin_summary(),
            ];
            lines.append(&mut mb_meta_lines);
            // P0：可编辑设置行置于最前，保证 idx 与 EDITABLE_KEYS 对齐。
            for (i, row) in editable.into_iter().enumerate() {
                lines.insert(i, row);
            }
            // P2 #24：为每个已注册的离线 MBTiles 源生成切换按钮
            let mut actions = vec![
                format!("出行方式：{}（点击切换）", vehicle),
                format!("昼夜模式：{}（点击切换）", daynight_label(&dn)),
                format!("单位制：{}（点击切换）", units_label(units)),
                format!("界面语言：{}（点击切换）", lang_label(&lang)),
                format!("地图样式：{}（点击切换）", style),
                format!("瓦片源：{}（点击切换）", tile_label),
                "自定义 XYZ 源：输入 URL 模板 {z}/{x}/{y}".into(),
                "加载本地 MBTiles 文件（输入绝对路径）".into(),
            ];
            for (id, name, _path) in super::tiles_overlay::list_mbtiles_sources() {
                let mark = if tile_src == id { "✓ " } else { "" };
                actions.push(format!("切换离线地图：{}{}", mark, name));
                // P2 #25：每个离线地图同时提供「移除」按钮
                actions.push(format!("移除离线地图：{}", name));
                // P2 #28：每个离线地图提供「视野适配」按钮
                actions.push(format!("视野适配：{}", name));
            }
            actions.extend(vec![
                format!("瓦片透明度：{}（点击切换）", tile_opacity_label(&s)),
                format!("离线模式：{}（点击切换）", onoff(s.get_bool(ferrisnav::core::settings::K_OFFLINE_MODE, false))),
                format!("3D 地形：{}（点击切换）", onoff(s.get_bool(ferrisnav::core::settings::K_TERRAIN_3D, false))),
                format!("倾斜角度：{}°（点击切换）", s.get_f64(ferrisnav::core::settings::K_PITCH, 90.0)),
                format!("自动缩放：{}（点击切换）", onoff(s.get_bool(K_AUTOSCALE, true))),
                format!("在线搜索：{}（点击切换）", onoff(s.get_bool(K_ONLINESEARCH, false))),
                format!("在线路由：{}（点击切换）", onoff(online_route_on(&s))),
                format!("语音播报：{}（点击切换）", onoff(s.get_bool(K_VOICE, true))),
                "语音测试播报".into(),
                format!("GPS 源：{}（点击切换）", s.get(ferrisnav::core::settings::K_GPS_SOURCE, "simulated")),
                format!("收藏叠加：{}（点击切换）", onoff(s.get_bool(K_FAV_SHOW, true))),
                format!("标记叠加：{}（点击切换）", onoff(s.get_bool(K_MARKERS_SHOW, true))),
                format!("GPX 叠加：{}（点击切换）", onoff(s.get_bool(K_GPX_SHOW, true))),
                format!("MBTiles 覆盖范围：{}（点击切换）", onoff(s.get_bool(ferrisnav::core::settings::K_SHOW_BOUNDS, true))),
                "清除在线瓦片缓存".into(),
                "清除内存瓦片缓存".into(),
                "清除地形高程缓存".into(),
                format!("叠加瓦片源：{}（点击循环）", overlay_label(&s)),
                format!("叠加透明度：{:.0}%（点击切换）", s.get_f64(ferrisnav::core::settings::K_TILE_OVERLAY_OPACITY, 0.5) * 100.0),
                format!("缓存上限：{} 文件（点击循环）", cache_limit_label(&s)),
                "导出视野为 MBTiles".into(),
            ]);
            let show_input = st.settings_input_mode == "tile_custom" || st.settings_input_mode == "mbtiles_path";
            let placeholder = if st.settings_input_mode == "tile_custom" {
                "https://example.com/{z}/{x}/{y}.png"
            } else if st.settings_input_mode == "mbtiles_path" {
                "/path/to/offline-map.mbtiles"
            } else {
                ""
            };
            PanelView::open_view(title, lines, actions, false, show_input, placeholder, &st.input)
        }
        "downloads" => build_downloads(st, title),
        "voice" => {
            let s = Settings::load();
            let enabled = s.get_bool(K_VOICE, true);
            let lang = i18n::current_language(&s);
            let installing = VOICE_INSTALLING.load(Ordering::SeqCst);
            let lines = vec![
                format!("语音播报：{}", onoff(enabled)),
                format!("引擎状态：{}", tts::status_line()),
                "后端：Piper TTS · 语音包 zh_CN-huayan-medium".into(),
                format!("界面语言：{} · 播报语言：zh-CN", lang_label(&lang)),
            ];
            let install_label = if installing {
                "语音包后台下载中…".to_string()
            } else if tts::is_piper_available() {
                "语音包已安装（点击校验/补全）".to_string()
            } else {
                format!("安装/下载语音包（{}）", tts::status_line())
            };
            let actions = vec![
                format!("语音播报：{}（点击切换）", onoff(enabled)),
                "测试播报：FerrisNav 导航语音测试".into(),
                install_label,
            ];
            PanelView::open_view(
                title,
                lines,
                actions,
                false,
                true,
                "自定义测试播报文本…",
                &st.input,
            )
        }
        "tools" => {
            let root = tiles::cache_root();
            let tile_count = tiles::count_cache_files(&root.join("tiles"));
            let terrain_count = tiles::count_cache_files(&root.join("terrain"));
            let s = Settings::load();
            let units = Units::from_str(&s.get(K_UNITS, "METRIC"));
            let (_, _, zoom) = super::current_view();
            let export = if st.last_export.is_empty() {
                "无".to_string()
            } else {
                st.last_export.clone()
            };
            let lines = vec![
                format!("瓦片缓存：{} 个文件", tile_count),
                format!("地形缓存：{} 个文件", terrain_count),
                {
                    let (done, queued) = super::tiles_overlay::download_status();
                    format!("瓦片下载：{} 完成 · {} 排队", done, queued)
                },
                {
                    let size = super::tiles_overlay::disk_cache_size();
                    format!("磁盘缓存总大小：{}", human_size(size))
                },
                {
                    let names = super::tiles_overlay::source_names();
                    if names.is_empty() {
                        "瓦片源：（无）".into()
                    } else {
                        format!("瓦片源：{}", names.join("、"))
                    }
                },
                format!("导出目录：{}", png_dir().display()),
                format!("上次导出：{}", export),
                format!("单位制：{} · 当前缩放：{:.0}", units_label(units), zoom),
            ];
            let actions = vec![
                format!("导出当前地图为 PNG（{}）", export_res_label(st)),
                "切换导出分辨率".into(),
                "反查当前中心地址".into(),
                "沿路线搜索加油站/餐饮".into(),
                "清除瓦片缓存".into(),
                "清除地形缓存".into(),
                "预下载当前视野（zoom 10-15）".into(),
                "下载视野缺失瓦片（当前 zoom）".into(),
                "清空搜索历史".into(),
                format!("切换单位制（当前{}）", units_label(units)),
                "正北朝上（旋转复位）".into(),
                // P1 对话框入口（点击后 build_tab 渲染确认浮层）
                "对话框·退出确认".into(),
                "对话框·清空收藏".into(),
                "对话框·下载当前视野".into(),
                "对话框·按坐标定位".into(),
                "对话框·路线参数".into(),
            ];
            PanelView::open_view(title, lines, actions, false, false, "", &st.input)
        }
        _ => PanelView::open_view(title, Vec::new(), Vec::new(), false, false, "", &st.input),
    }
}

fn build_downloads(st: &mut PanelState, title: &str) -> PanelView {
    let dir = map_dir();
    let mgr = ResourceManager::load(dir.clone()).unwrap_or_else(|_| ResourceManager::new(dir.clone()));
    let mut lines: Vec<String> = Vec::new();
    let mut rows: Vec<DlRow> = Vec::new();
    if !st.download_progress.is_empty() {
        lines.push(format!("状态：{}", st.download_progress));
        rows.push(DlRow::None);
    }
    let filter = st.input.trim().to_ascii_lowercase();

    let installed: Vec<String> = mgr
        .list()
        .iter()
        .filter(|r| r.state != ResourceState::Removed)
        .map(|r| {
            let state = match r.state {
                ResourceState::Installed => "已安装",
                ResourceState::Updating => "待更新",
                ResourceState::Downloading => "下载中",
                ResourceState::Corrupt => "损坏",
                ResourceState::Available => "可下载",
                ResourceState::Verifying => "校验中",
                ResourceState::Removed => "已卸载",
            };
            format!("[{}] {} · {} · {}", state, r.file_name, r.kind.as_str(), human_size(r.size))
        })
        .collect();
    for (line, rec) in installed.into_iter().zip(
        mgr.list()
            .iter()
            .filter(|r| r.state != ResourceState::Removed)
            .map(|r| r.id.clone()),
    ) {
        lines.push(line);
        rows.push(DlRow::Installed(rec));
    }

    let (loading, error, items, loaded) = {
        let slot = remote_slot().lock().unwrap();
        let items: Vec<DownloadItem> = slot
            .items
            .iter()
            .filter(|it| {
                if filter.is_empty() {
                    return true;
                }
                it.name.to_ascii_lowercase().contains(&filter)
                    || it.description.to_ascii_lowercase().contains(&filter)
                    || it.country().to_ascii_lowercase().contains(&filter)
                    || it.kind.to_ascii_lowercase().contains(&filter)
            })
            .take(if filter.is_empty() { 30 } else { 50 })
            .cloned()
            .collect();
        (slot.loading, slot.error.clone(), items, slot.loaded)
    };
    if loading {
        lines.push("正在拉取在线索引…".into());
        rows.push(DlRow::None);
    } else if !error.is_empty() {
        lines.push(format!("在线索引错误：{}", error));
        rows.push(DlRow::None);
    }
    for it in &items {
        lines.push(format!(
            "[可下载] {} · {:.1} MB · {}",
            it.display_name(),
            it.size_mb,
            it.date
        ));
        rows.push(DlRow::Item(it.name.clone()));
    }
    if let Ok(tree) = RegionTree::open(&RegionTree::builtin_path()) {
        let mut regions: Vec<(String, String)> = Vec::new();
        if !filter.is_empty() {
            for n in tree.search(&filter, 6) {
                regions.push((format!("{} {} · {}", n.name_zh, n.name_en, n.key), n.key.clone()));
            }
        } else {
            let (vlat, vlon, _) = super::current_view();
            if let Some(n) = tree.deepest_at(vlat, vlon) {
                regions.push((format!("{} {} · {}", n.name_zh, n.name_en, n.key), n.key.clone()));
            }
        }
        for (text, key) in regions {
            lines.push(format!("[区域] {}", text));
            rows.push(DlRow::Region(key));
        }
    }
    if lines.is_empty() {
        lines.push(format!(
            "{}",
            if loaded {
                "无匹配资源/区域（可清除筛选或刷新索引）"
            } else {
                "暂无资源清单；点击刷新在线索引"
            }
        ));
        rows.push(DlRow::None);
    }
    st.dl_rows = rows;

    let actions = vec![
        if loading { "正在拉取在线索引…".into() } else { "刷新在线索引".into() },
        "检查资源更新".into(),
        "更新全部待更新".into(),
        "扫描本地资源".into(),
        "按当前位置筛选区域".into(),
        "清除筛选".into(),
    ];
    PanelView::open_view(
        title,
        lines,
        actions,
        true,
        true,
        "筛选区域/下载项（如 China 北京）…",
        &st.input,
    )
}

/// 从地图/目录控件文案推断要打开的管理面板。
pub fn panel_tab_for_control(text: &str) -> Option<&'static str> {
    let t = text.trim();
    if t.is_empty() || !ferrisnav::map::obf_poi::category_tags(t).is_empty() {
        return None;
    }
    // 地图动作控件（map_action 精确匹配）不按「设置/语言」子串误判为打开面板
    if t == "3D 视图设置…" || t == "语言切换" {
        return None;
    }
    if t.contains("收藏") {
        return Some("favorites");
    }
    if t.contains("历史") {
        return Some("history");
    }
    if t.contains("标记") {
        return Some("markers");
    }
    if t.contains("停车点") || t.contains("停车记录") || t.contains("停车管理") {
        return Some("parking");
    }
    if t.contains("GPX") || t.contains("gpx") || t.contains("轨迹") {
        return Some("gpx");
    }
    if t.contains("图层") {
        return Some("layers");
    }
    if t.contains("语音") || t.contains("播报") || t.contains("TTS") {
        return Some("voice");
    }
    if t.contains("下载") || t.contains("更新") || t.contains("区域") || t.contains("资源") {
        return Some("downloads");
    }
    if t.contains("导出") || t.contains("缓存") || t.contains("清空") || t.contains("清理") {
        return Some("tools");
    }
    if t.contains("设置")
        || t.contains("单位")
        || t.contains("语言")
        || t.contains("样式")
        || t.contains("出行方式")
        || t.contains("昼夜")
    {
        return Some("settings");
    }
    None
}

/// 打开指定面板并返回视图。
pub fn panel_open(tab: &str, input: &str) -> PanelView {
    let mut st = state().lock().unwrap();
    st.dialog = None;
    st.settings_input_mode.clear();
    st.tab = if TAB_KEYS.contains(&tab) { tab.to_string() } else { "favorites".to_string() };
    if st.tab == "downloads" {
        st.input = st.download_filter.clone();
    } else {
        st.input = input.trim().to_string();
    }
    let tab = st.tab.clone();
    let mut v = build_tab(&mut st, &tab);
    v.hint = Some(format!("{} · 已打开", v.title));
    v
}

/// 切换顶部页签（0..9）。
pub fn panel_tab(idx: usize) -> PanelView {
    let tab = TAB_KEYS.get(idx).copied().unwrap_or("favorites");
    let mut st = state().lock().unwrap();
    st.dialog = None;
    st.settings_input_mode.clear();
    st.tab = tab.to_string();
    st.input = if tab == "downloads" { st.download_filter.clone() } else { String::new() };
    let mut v = build_tab(&mut st, tab);
    v.hint = Some(format!("{} · 已切换", v.title));
    v
}

pub fn panel_close() -> PanelView {
    let mut st = state().lock().unwrap();
    st.dialog = None;
    st.settings_input_mode.clear();
    PanelView::closed(None, false, false)
}

/// 提交输入框文本：按当前页签执行添加/筛选/播报等语义。
pub fn panel_input(text: &str) -> PanelView {
    let mut st = state().lock().unwrap();
    // P1：坐标对话框的输入直接作为「纬度,经度」定位，等效于确定。
    if st.dialog == Some(DialogKind::LocateByCoord) {
        st.input = text.trim().to_string();
        let (hint, redraw, _) = confirm_dialog(&mut st);
        let cur_tab = st.tab.clone();
        let mut v = build_tab(&mut st, &cur_tab);
        v.open = true;
        v.hint = Some(hint);
        v.redraw = redraw;
        return v;
    }
    let tab = st.tab.clone();
    let input = text.trim().to_string();
    match tab.as_str() {
        "favorites" => {
            st.input = input;
            let (hint, redraw) = add_favorite(&mut st);
            let mut v = build_tab(&mut st, "favorites");
            v.open = true;
            v.hint = Some(hint);
            v.redraw = redraw;
            v
        }
        "markers" => {
            st.input = input;
            let (hint, redraw) = add_marker(&mut st);
            let mut v = build_tab(&mut st, "markers");
            v.open = true;
            v.hint = Some(hint);
            v.redraw = redraw;
            v
        }
        "parking" => {
            st.input = input;
            let (hint, redraw) = add_parking(&mut st);
            let mut v = build_tab(&mut st, "parking");
            v.open = true;
            v.hint = Some(hint);
            v.redraw = redraw;
            v
        }
        "gpx" => {
            st.input = input;
            let mut v = build_tab(&mut st, "gpx");
            v.open = true;
            v.hint = Some(format!("GPX 筛选：{}", if v.input.is_empty() { "全部" } else { &v.input }));
            v
        }
        "downloads" => {
            st.download_filter = input.clone();
            st.input = input;
            let dl_lang = i18n::current_language(&Settings::load());
            let mut v = build_downloads(&mut st, tab_title("downloads", &dl_lang));
            v.hint = Some(format!(
                "下载筛选：{}",
                if v.input.is_empty() { "全部" } else { &v.input }
            ));
            v
        }
        "voice" => {
            if input.is_empty() {
                let mut v = build_tab(&mut st, "voice");
                v.hint = Some("语音测试：请输入文本或点击测试播报按钮".into());
                return v;
            }
            let hint = voice_say(&input);
            st.input.clear();
            let mut v = build_tab(&mut st, "voice");
            v.open = true;
            v.hint = Some(hint);
            v
        }
        "settings" => {
            // P2 #11：自定义 XYZ 源 URL 输入提交
            if st.settings_input_mode == "tile_custom" {
                st.input = input.clone();
                let (hint, redraw, done) = if input.is_empty() {
                    ("已取消自定义瓦片源".to_string(), false, true)
                } else if ferrisnav::map::tiles::Source::custom(&input).is_none() {
                    (format!("URL 非法：需含 {{z}}/{{x}}/{{y}} — {}", input), false, false)
                } else {
                    // 写入设置并切换到 custom 源
                    let mut s = Settings::load();
                    s.put(ferrisnav::core::settings::K_TILE_CUSTOM, &input);
                    s.put(ferrisnav::core::settings::K_TILE, "custom");
                    s.save();
                    (format!("自定义瓦片源已设置：{}", input), true, true)
                };
                if done {
                    st.settings_input_mode.clear();
                }
                let mut v = build_tab(&mut st, "settings");
                v.open = true;
                v.hint = Some(hint);
                v.redraw = redraw;
                return v;
            }
            // P2 #23：MBTiles 文件路径输入提交
            if st.settings_input_mode == "mbtiles_path" {
                st.input = input.clone();
                if input.is_empty() {
                    st.settings_input_mode.clear();
                    let mut v = build_tab(&mut st, "settings");
                    v.open = true;
                    v.hint = Some("已取消加载离线 MBTiles".into());
                    return v;
                }
                let (hint, redraw) = super::tiles_overlay::register_mbtiles_file(&input);
                // 仅在成功加载后退出输入模式；失败保留输入模式便于用户修正路径
                if redraw {
                    st.settings_input_mode.clear();
                }
                let mut v = build_tab(&mut st, "settings");
                v.open = true;
                v.hint = Some(hint);
                v.redraw = redraw;
                return v;
            }
            let mut v = build_tab(&mut st, "settings");
            v.open = true;
            v
        }
        _ => {
            let mut v = build_tab(&mut st, &tab);
            v.open = true;
            v
        }
    }
}

/// 点击行：定位/筛选/切换图层/触发下载/加载 GPX。
pub fn panel_row_activated(idx: usize) -> PanelView {
    let mut st = state().lock().unwrap();
    let tab = st.tab.clone();
    let outcome = match tab.as_str() {
        "favorites" => {
            let fav = Favorites::load();
            if let Some(e) = fav.entries.get(idx) {
                let mut s = Settings::load();
                s.put_f64(K_LAT, e.lat);
                s.put_f64(K_LON, e.lon);
                s.save();
                RowOutcome {
                    hint: format!("已定位收藏：{}（{:.5}, {:.5}）", e.name, e.lat, e.lon),
                    redraw: true,
                    refresh_results: false,
                    keep_open: false,
                }
            } else {
                RowOutcome::none("收藏：索引无效")
            }
        }
        "history" => {
            let hist = SearchHistory::load();
            if let Some(q) = hist.entries().get(idx).cloned() {
                let hint = super::submit_search(&q);
                RowOutcome {
                    hint,
                    redraw: false,
                    refresh_results: true,
                    keep_open: false,
                }
            } else {
                RowOutcome::none("历史：索引无效")
            }
        }
        "markers" => {
            let mark = MapMarkers::load();
            if let Some(m) = mark.markers.get(idx) {
                let mut s = Settings::load();
                s.put_f64(K_LAT, m.lat);
                s.put_f64(K_LON, m.lon);
                s.save();
                RowOutcome {
                    hint: format!("已定位标记：{}（{:.5}, {:.5}）", m.name, m.lat, m.lon),
                    redraw: true,
                    refresh_results: false,
                    keep_open: false,
                }
            } else {
                RowOutcome::none("标记：索引无效")
            }
        }
        "parking" => {
            let parking = Parking::load();
            if let Some(p) = parking.spots.get(idx) {
                let mut s = Settings::load();
                s.put_f64(K_LAT, p.lat);
                s.put_f64(K_LON, p.lon);
                s.save();
                RowOutcome {
                    hint: format!("已定位停车点：{}（{:.5}, {:.5}）", p.name, p.lat, p.lon),
                    redraw: true,
                    refresh_results: false,
                    keep_open: false,
                }
            } else {
                RowOutcome::none("停车：索引无效")
            }
        }
        "gpx" => activate_gpx_row(&st, idx),
        "layers" => {
            if let Some(&key) = LAYER_KEYS.get(idx) {
                let mut s = Settings::load();
                let mut layers = LayerSet::from_settings(&s);
                let on = layers.toggle(key);
                layers.save_to_settings(&mut s);
                s.save();
                RowOutcome {
                    hint: format!("图层 {}：{}", layer_display_name(key), onoff(on)),
                    redraw: true,
                    refresh_results: false,
                    keep_open: true,
                }
            } else {
                RowOutcome::none("图层：索引无效")
            }
        }
        "downloads" => activate_download_row(&mut st, idx),
        "settings" => {
            // P0：点击注册表设置行（idx 0..N）循环切换并写入真实 Settings key。
            if let Some(&(reg_key, store)) = ferrisnav::core::settings_registry::EDITABLE_KEYS.get(idx) {
                let def = ferrisnav::core::settings_registry::find(reg_key).unwrap();
                let mut s = Settings::load();
                let cur = s.get(store, def.default_value);
                let next = ferrisnav::core::settings_registry::next_value(reg_key, &cur);
                s.put(store, &next);
                s.save();
                let shown = ferrisnav::core::settings_registry::display_value(reg_key, &next);
                RowOutcome {
                    hint: format!("{}：{}", def.name_zh, shown),
                    redraw: true,
                    refresh_results: false,
                    keep_open: true,
                }
            } else {
                RowOutcome::none("设置项：索引超出范围")
            }
        }
        _ => RowOutcome::none(""),
    };
    finish_row(&mut st, tab, outcome)
}

struct RowOutcome {
    hint: String,
    redraw: bool,
    refresh_results: bool,
    keep_open: bool,
}

impl RowOutcome {
    fn none(hint: &str) -> Self {
        Self {
            hint: hint.to_string(),
            redraw: false,
            refresh_results: false,
            keep_open: true,
        }
    }
}

fn finish_row(st: &mut PanelState, tab: String, outcome: RowOutcome) -> PanelView {
    if outcome.keep_open {
        let mut v = build_tab(st, &tab);
        v.open = true;
        if !outcome.hint.is_empty() {
            v.hint = Some(outcome.hint);
        }
        v.redraw = outcome.redraw;
        v.refresh_results = outcome.refresh_results;
        v
    } else {
        PanelView::closed(Some(outcome.hint), outcome.redraw, outcome.refresh_results)
    }
}

fn activate_gpx_row(st: &PanelState, idx: usize) -> RowOutcome {
    let Some(path) = st.gpx_files.get(idx) else {
        return RowOutcome::none("GPX：索引无效");
    };
    let text = path.to_string_lossy().to_string();
    match GpxFile::load(&text) {
        Ok(g) if !g.points.is_empty() => {
            let pts: Vec<(f64, f64)> = g.points.iter().map(|p| (p.lat, p.lon)).collect();
            *gpx_overlay_slot().lock().unwrap() = pts.clone();
            // P2 #39：启动 GPX 轨迹回放——把轨迹当 GPS 源驱动导航
            let track_pts: Vec<ferrisnav::data::gpx::GpxPoint> = g.points.clone();
            let reader = ferrisnav::gps::track::start_track_playback(
                track_pts,
                ferrisnav::gps::track::TrackPlayOptions::default(),
            );
            *super::gps_reader_slot().lock().unwrap() = Some(reader);
            let mut s = Settings::load();
            s.put_bool(K_GPX_SHOW, true);
            let mut layers = LayerSet::from_settings(&s);
            if !layers.enabled("gpx") {
                layers.toggle("gpx");
                layers.save_to_settings(&mut s);
            }
            if let (Some(first), Some(last)) = (pts.first(), pts.last()) {
                let lat = (first.0 + last.0) / 2.0;
                let lon = (first.1 + last.1) / 2.0;
                s.put_f64(K_LAT, lat);
                s.put_f64(K_LON, lon);
            }
            s.save();
            RowOutcome {
                hint: format!(
                    "已加载 GPX：{} 点 · {} · 叠加已开启 · 回放已启动",
                    g.points.len(),
                    format_distance(g.stats.distance, Units::Metric)
                ),
                redraw: true,
                refresh_results: false,
                keep_open: false,
            }
        }
        Ok(_) => RowOutcome::none("GPX：轨迹无有效点"),
        Err(e) => RowOutcome::none(&format!("GPX 加载失败：{}", e)),
    }
}

fn activate_download_row(st: &mut PanelState, idx: usize) -> RowOutcome {
    let row = st.dl_rows.get(idx).cloned().unwrap_or(DlRow::None);
    match row {
        DlRow::Installed(id) => {
            let dir = map_dir();
            let mut mgr = ResourceManager::load(dir.clone()).unwrap_or_else(|_| ResourceManager::new(dir));
            let Some(rec) = mgr.get(&id).cloned() else {
                return RowOutcome::none("资源记录不存在");
            };
            if rec.state == ResourceState::Updating {
                let plans = mgr.plan_incremental_updates();
                let Some(plan) = plans.into_iter().find(|p| p.id == id) else {
                    return RowOutcome::none("该资源缺少可用的更新地址");
                };
                if let Err(e) = mgr.start_update(&id) {
                    return RowOutcome::none(&format!("更新启动失败：{}", e));
                }
                ensure_download_mgr();
                if let Ok(guard) = dl_mgr_slot().lock() {
                    if let Some(dm) = guard.as_ref() {
                        dm.download_update(plan);
                        st.download_progress = format!("开始更新：{}", id);
                        return RowOutcome {
                            hint: format!("开始后台更新：{}", id),
                            redraw: false,
                            refresh_results: false,
                            keep_open: true,
                        };
                    }
                }
                return RowOutcome::none("下载器不可用");
            }
            RowOutcome::none(&format!(
                "{}：{}（{}，{}）",
                rec.file_name,
                rec.state.as_str(),
                rec.kind.as_str(),
                mgr.record_path(&rec).display()
            ))
        }
        DlRow::Item(name) => {
            let item = remote_slot()
                .lock()
                .ok()
                .and_then(|slot| slot.items.iter().find(|it| it.name == name).cloned());
            let Some(item) = item else {
                return RowOutcome::none("下载项不在当前在线索引中，请刷新索引");
            };
            ensure_download_mgr();
            let mut started = false;
            if let Ok(guard) = dl_mgr_slot().lock() {
                if let Some(dm) = guard.as_ref() {
                    dm.download(item.clone());
                    started = true;
                }
            }
            if started {
                st.download_progress = format!("已加入队列：{}", item.display_name());
                RowOutcome {
                    hint: format!("已加入下载队列：{}（{:.1} MB）", item.display_name(), item.size_mb),
                    redraw: false,
                    refresh_results: false,
                    keep_open: true,
                }
            } else {
                RowOutcome::none("下载器不可用")
            }
        }
        DlRow::Region(key) => {
            if let Ok(tree) = RegionTree::open(&RegionTree::builtin_path()) {
                if let Some(node) = tree.index_of(&key).and_then(|i| tree.node(i)) {
                    st.download_filter = key.clone();
                    st.input = key.clone();
                    return RowOutcome {
                        hint: format!("区域筛选：{} {}（{}）", node.name_zh, node.name_en, node.key),
                        redraw: false,
                        refresh_results: false,
                        keep_open: true,
                    };
                }
            }
            RowOutcome::none("区域节点不存在")
        }
        DlRow::None => RowOutcome::none(""),
    }
}

/// 点击行尾「删除」：删除收藏/标记/停车/GPX 文件/已注册资源。
pub fn panel_row_deleted(idx: usize) -> PanelView {
    let mut st = state().lock().unwrap();
    let tab = st.tab.clone();
    let (hint, redraw) = match tab.as_str() {
        "favorites" => {
            let mut fav = Favorites::load();
            let removed = fav.remove(idx);
            match (removed, fav.save()) {
                (Some(e), Ok(())) => (format!("已删除收藏：{}", e.name), true),
                (Some(_), Err(e)) => (format!("收藏保存失败：{}", e), false),
                (None, _) => ("收藏：索引无效".to_string(), false),
            }
        }
        "markers" => {
            let mut mark = MapMarkers::load();
            let removed = mark.remove(idx);
            match (removed, mark.save()) {
                (Some(m), Ok(())) => (format!("已删除标记：{}", m.name), true),
                (Some(_), Err(e)) => (format!("标记保存失败：{}", e), false),
                (None, _) => ("标记：索引无效".to_string(), false),
            }
        }
        "parking" => {
            let mut parking = Parking::load();
            if idx < parking.spots.len() {
                let removed = parking.spots.remove(idx);
                match parking.save() {
                    Ok(()) => (format!("已删除停车点：{}", removed.name), true),
                    Err(e) => (format!("停车记录保存失败：{}", e), false),
                }
            } else {
                ("停车：索引无效".to_string(), false)
            }
        }
        "gpx" => {
            let Some(path) = st.gpx_files.get(idx).cloned() else {
                return finish_row(&mut st, tab, RowOutcome::none("GPX：索引无效"));
            };
            match fs::remove_file(&path) {
                Ok(()) => {
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("GPX")
                        .to_string();
                    (format!("已删除 GPX 文件：{}", name), false)
                }
                Err(e) => (format!("删除 GPX 失败：{}", e), false),
            }
        }
        "downloads" => {
            if let Some(DlRow::Installed(id)) = st.dl_rows.get(idx).cloned() {
                let dir = map_dir();
                let mut mgr =
                    ResourceManager::load(dir.clone()).unwrap_or_else(|_| ResourceManager::new(dir));
                if let Some(rec) = mgr.get(&id).cloned() {
                    if rec.origin == ResourceOrigin::Bundled {
                        ("随包资源不可删除".to_string(), false)
                    } else {
                        match mgr.remove(&id) {
                            Ok(()) => (format!("已卸载资源：{}", id), true),
                            Err(e) => (format!("卸载失败：{}", e), false),
                        }
                    }
                } else {
                    ("资源记录不存在".to_string(), false)
                }
            } else {
                ("只有已安装记录可以删除".to_string(), false)
            }
        }
        _ => ("当前面板不支持删除".to_string(), false),
    };
    let mut v = build_tab(&mut st, &tab);
    v.open = true;
    v.hint = Some(hint);
    v.redraw = redraw;
    v
}

/// 点击动作按钮：按当前页签与按钮文案分发。
pub fn panel_action(idx: usize) -> PanelView {
    let mut st = state().lock().unwrap();
    let tab = st.tab.clone();
    let current = build_tab(&mut st, &tab);
    let Some(act) = current.actions.get(idx).cloned() else {
        let mut v = current;
        v.hint = Some("动作索引无效".into());
        return v;
    };
    // P1：对话框入口动作先设置活动对话框；确定/取消交给 dispatch_action 的对话框分支。
    let (hint, redraw, refresh) = if let Some(kind) = DialogKind::from_action(&act) {
        st.dialog = Some(kind);
        let dlg_lang = i18n::current_language(&Settings::load());
        (format!("{} · 请确认", kind.title(&dlg_lang)), false, false)
    } else {
        dispatch_action(&mut st, &tab, &act)
    };
    let mut v = build_tab(&mut st, &tab);
    v.open = true;
    v.hint = Some(hint);
    v.redraw = redraw;
    v.refresh_results = refresh;
    v
}

fn dispatch_action(st: &mut PanelState, tab: &str, act: &str) -> (String, bool, bool) {
    // P1：活动对话框的确定/取消优先处理（含 en-US 本地化标签）。
    if st.dialog.is_some() {
        let lang = i18n::current_language(&Settings::load());
        let cancel = i18n::t("dialog.cancel", &lang);
        let ok = i18n::t("dialog.ok", &lang);
        if act == cancel || act == "取消" || act == "Cancel" {
            st.dialog = None;
            return ("已取消".into(), false, false);
        }
        if act == ok || act == "确定" || act == "OK" {
            return confirm_dialog(st);
        }
    }
    match tab {
        "favorites" => {
            if act.starts_with("添加当前位置为收藏") {
                let (hint, redraw) = add_favorite(st);
                return (hint, redraw, false);
            }
        }
        "history" => {
            if act.starts_with("清空搜索历史") {
                let mut hist = SearchHistory::load();
                hist.clear();
                return ("搜索历史已清空".into(), false, false);
            }
        }
        "markers" => {
            if act.starts_with("添加当前位置为标记") {
                let (hint, redraw) = add_marker(st);
                return (hint, redraw, false);
            }
        }
        "parking" => {
            if act.starts_with("记录当前位置停车点") {
                let (hint, redraw) = add_parking(st);
                return (hint, redraw, false);
            }
            if act.starts_with("清空停车记录") {
                let mut p = Parking::load();
                let n = p.spots.len();
                p.clear();
                return match p.save() {
                    Ok(()) => (format!("停车记录已清空（{} 条）", n), true, false),
                    Err(e) => (format!("停车记录保存失败：{}", e), false, false),
                };
            }
        }
        "gpx" => {
            if act.starts_with("开始记录") {
                let mut guard = track_slot().lock().unwrap();
                let rec = guard.get_or_insert_with(TrackRecorder::default);
                rec.start();
                let (lat, lon) = current_center();
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                rec.add(lat, lon, 0.0, now);
                return ("GPX 轨迹开始记录（后台每 800ms 采样）".into(), false, false);
            }
            if act.starts_with("停止并保存轨迹") {
                let result = {
                    let mut guard = track_slot().lock().unwrap();
                    if let Some(rec) = guard.as_mut() {
                        let stopped = rec.stop();
                        let dir = gpx_dir();
                        match stopped {
                            Some(pts) => {
                                if let Err(e) = fs::create_dir_all(&dir) {
                                    Some(Err(format!("创建 GPX 目录失败：{}", e)))
                                } else {
                                    let secs = SystemTime::now()
                                        .duration_since(UNIX_EPOCH)
                                        .map(|d| d.as_secs())
                                        .unwrap_or(0);
                                    let name = format!("track-{}.gpx", secs);
                                    let path = dir.join(&name);
                                    let xml = ferrisnav::data::gpx::save_track_xml(
                                        &format!("track-{}", secs),
                                        &pts,
                                    );
                                    match fs::write(&path, xml) {
                                        Ok(()) => {
                                            *gpx_overlay_slot().lock().unwrap() =
                                                pts.iter().map(|p| (p.lat, p.lon)).collect();
                                            let mut s = Settings::load();
                                            s.put_bool(K_GPX_SHOW, true);
                                            let mut layers = LayerSet::from_settings(&s);
                                            if !layers.enabled("gpx") {
                                                layers.toggle("gpx");
                                                layers.save_to_settings(&mut s);
                                            }
                                            s.save();
                                            Some(Ok((path, pts.len())))
                                        }
                                        Err(e) => Some(Err(format!("保存轨迹失败：{}", e))),
                                    }
                                }
                            }
                            None => Some(Err("轨迹点不足（至少需要 2 个点）".to_string())),
                        }
                    } else {
                        Some(Err("当前没有在录制轨迹".to_string()))
                    }
                };
                return match result {
                    Some(Ok((path, n))) => (
                        format!("轨迹已保存（{} 点）：{}", n, path.display()),
                        true,
                        false,
                    ),
                    Some(Err(e)) => (e, false, false),
                    None => ("轨迹记录器不可用".into(), false, false),
                };
            }
            if act.starts_with("清除 GPX 叠加") {
                gpx_overlay_slot().lock().unwrap().clear();
                let mut s = Settings::load();
                s.put_bool(K_GPX_SHOW, false);
                s.save();
                return ("GPX 叠加已清除".into(), true, false);
            }
        }
        "layers" => {
            if act == "全部开启" || act == "全部关闭" {
                let want = act == "全部开启";
                let mut s = Settings::load();
                let mut layers = LayerSet::from_settings(&s);
                for &key in LAYER_KEYS {
                    if layers.enabled(key) != want {
                        layers.toggle(key);
                    }
                }
                layers.save_to_settings(&mut s);
                s.save();
                return (
                    format!("全部图层已{}", if want { "开启" } else { "关闭" }),
                    true,
                    false,
                );
            }
        }
        "settings" => return dispatch_settings(st, act),
        "downloads" => return dispatch_downloads(st, act),
        "voice" => {
            if act.starts_with("语音播报：") {
                let (hint, _) = toggle_voice();
                return (hint, false, false);
            }
            if act.starts_with("测试播报：") {
                let hint = voice_say("FerrisNav 导航语音测试");
                return (hint, false, false);
            }
            if act.contains("语音包") {
                return (install_voice_bg(), false, false);
            }
        }
        "tools" => return dispatch_tools(st, act),
        "context" => {
            let ctx = map_context_slot().lock().unwrap().clone();
            let (lat, lon, name) = ctx.as_ref()
                .map(|c| (c.lat, c.lon, c.poi.as_ref().map(|(n, _)| n.clone()).unwrap_or_else(|| "当前位置".into())))
                .unwrap_or((0.0, 0.0, "当前位置".into()));
            if act.starts_with("设为终点") || act.starts_with("导航到") {
                return (super::set_destination_point(&name, lat, lon), true, false);
            }
            if act.starts_with("设为起点") {
                let mut s = Settings::load();
                s.put_f64(K_LAT, lat);
                s.put_f64(K_LON, lon);
                s.save();
                return (format!("已设起点：{:.5}, {:.5}", lat, lon), true, false);
            }
            if act.starts_with("搜索附近") {
                return (super::submit_search(&name), false, true);
            }
            if act.starts_with("收藏") {
                let mut fav = Favorites::load();
                let e = ferrisnav::data::favorites::FavoriteEntry::new(&name, lat, lon);
                let added = fav.add(e);
                if added { let _ = fav.save(); }
                return (
                    if added { format!("已收藏：{}", name) } else { format!("已存在收藏：{}", name) },
                    added, false,
                );
            }
            if act.starts_with("避开此处道路") {
                return (super::add_avoid_point(lat, lon), false, false);
            }
            if act.starts_with("查看详情") {
                return (format!("地点：{}（{:.5}, {:.5}）", name, lat, lon), false, false);
            }
            // 拨打电话 / 共享：POI 索引无电话字段，给出明确提示而非静默。
            return (format!("{}：当前 POI 数据不含该信息", act), false, false);
        }
        _ => {}
    }
    let _ = act;
    (format!("无对应可执行动作：{}", act), false, false)
}

fn dispatch_settings(st: &mut PanelState, act: &str) -> (String, bool, bool) {
    if act.starts_with("出行方式：") {
        let mut s = Settings::load();
        let cur = s.get(K_VEHICLE, "car");
        let next = match cur.as_str() {
            "car" => "bicycle",
            "bicycle" => "pedestrian",
            "pedestrian" => "public_transport",
            "public_transport" => "truck",
            _ => "car",
        };
        s.put(K_VEHICLE, next);
        s.save();
        return (format!("出行方式：{}", vehicle_label(next)), true, false);
    }
    if act.starts_with("昼夜模式：") {
        let mut s = Settings::load();
        let cur = s.get(K_DAYNIGHT, "day");
        let next = match cur.as_str() {
            "day" => "night",
            "night" => "auto",
            _ => "day",
        };
        s.put(K_DAYNIGHT, next);
        s.save();
        let night = daynight::is_night(next, 8);
        return (
            format!(
                "昼夜模式：{}（当前{}）",
                daynight_label(next),
                if night { "夜间" } else { "白天" }
            ),
            true,
            false,
        );
    }
    if act.starts_with("单位制：") {
        return (cycle_units(), false, false);
    }
    if act.starts_with("界面语言：") {
        let mut s = Settings::load();
        let cur = i18n::current_language(&s);
        let langs = i18n::available_languages();
        let idx = langs.iter().position(|(c, _)| *c == cur).unwrap_or(0);
        let next = langs[(idx + 1) % langs.len()];
        s.put(K_LANGUAGE, next.0);
        s.save();
        return (format!("界面语言：{}（{}）", next.1, next.0), false, false);
    }
    if act.starts_with("地图样式：") {
        let styles = super::builtin_styles();
        if styles.is_empty() {
            return ("地图样式：未找到内置样式文件".into(), false, false);
        }
        let mut s = Settings::load();
        let cur_path = super::resolve_style_path(&s.get(K_STYLE, "default.render.xml"));
        let cur = cur_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("default.render.xml")
            .to_string();
        let idx = styles.iter().position(|x| *x == cur).unwrap_or(0);
        let next = &styles[(idx + 1) % styles.len()];
        s.put(K_STYLE, next);
        s.save();
        return (
            format!("地图样式：{}（{}）", style_label(next), next),
            true,
            false,
        );
    }
    if act.starts_with("自动缩放：") {
        let mut s = Settings::load();
        let next = !s.get_bool(K_AUTOSCALE, true);
        s.put_bool(K_AUTOSCALE, next);
        s.save();
        return (format!("自动缩放：{}", onoff(next)), false, false);
    }
    if act.starts_with("在线搜索：") {
        let mut s = Settings::load();
        let next = !s.get_bool(K_ONLINESEARCH, false);
        s.put_bool(K_ONLINESEARCH, next);
        s.save();
        return (format!("在线搜索：{}", onoff(next)), false, false);
    }
    if act.starts_with("在线路由：") {
        let mut s = Settings::load();
        let on = online_route_on(&s);
        s.put(K_ONLINE_ENGINE, if on { "off" } else { "osrm" });
        s.save();
        return (
            format!("在线路由：{}", if on { "关闭" } else { "开启（osrm）" }),
            false,
            false,
        );
    }
    if act.starts_with("语音播报：") {
        let (hint, _) = toggle_voice();
        return (hint, false, false);
    }
    if act == "语音测试播报" {
        let hint = voice_say("FerrisNav 语音播报测试");
        return (hint, false, false);
    }
    if act.starts_with("GPS 源：") {
        // P2 #39：循环切换 simulated → tcp → simulated
        let s = Settings::load();
        let cur = s.get(ferrisnav::core::settings::K_GPS_SOURCE, "simulated");
        let next = if cur == "simulated" { "tcp" } else { "simulated" };
        let hint = super::gps_source_switch(next);
        return (hint, true, false);
    }
    if act.starts_with("收藏叠加：") {
        let mut s = Settings::load();
        let next = !s.get_bool(K_FAV_SHOW, true);
        s.put_bool(K_FAV_SHOW, next);
        s.save();
        return (format!("收藏叠加：{}", onoff(next)), true, false);
    }
    if act.starts_with("标记叠加：") {
        let mut s = Settings::load();
        let next = !s.get_bool(K_MARKERS_SHOW, true);
        s.put_bool(K_MARKERS_SHOW, next);
        s.save();
        return (format!("标记叠加：{}", onoff(next)), true, false);
    }
    if act.starts_with("GPX 叠加：") {
        let mut s = Settings::load();
        let next = !s.get_bool(K_GPX_SHOW, true);
        s.put_bool(K_GPX_SHOW, next);
        s.save();
        return (format!("GPX 叠加：{}", onoff(next)), true, false);
    }
    if act.starts_with("瓦片源：") {
        // P2 #10：循环切换内置瓦片源 → 关闭
        let sources = ["", "esri", "osm", "topo", "carto_light", "carto_dark", "cycle"];
        let mut s = Settings::load();
        let cur = s.get(ferrisnav::core::settings::K_TILE, "");
        let idx = sources.iter().position(|x| *x == cur.as_str()).unwrap_or(0);
        let next = sources[(idx + 1) % sources.len()];
        s.put(ferrisnav::core::settings::K_TILE, next);
        s.save();
        let label = tile_source_label(next);
        return (format!("瓦片源：{}", label), true, false);
    }
    if act.starts_with("自定义 XYZ 源") {
        // P2 #11：进入输入模式，等用户输入 URL 模板
        st.settings_input_mode = "tile_custom".into();
        st.input = String::new();
        return ("请输入瓦片 URL 模板（含 {z}/{x}/{y}）".into(), false, false);
    }
    if act.starts_with("加载本地 MBTiles 文件") {
        // P2 #23：进入输入模式，等用户输入 .mbtiles 绝对路径
        st.settings_input_mode = "mbtiles_path".into();
        st.input = String::new();
        return ("请输入离线 MBTiles 文件的绝对路径".into(), false, false);
    }
    if act.starts_with("切换离线地图：") {
        // P2 #24：按按钮文案（去掉 "切换离线地图：" 和 "✓ " 前缀）反查源 id 并切换
        let label = act.trim_start_matches("切换离线地图：").trim_start_matches('✓').trim_start_matches(' ').to_string();
        for (id, name, _) in super::tiles_overlay::list_mbtiles_sources() {
            if name == label {
                let (hint, redraw) = super::tiles_overlay::switch_mbtiles_source(&id);
                return (hint, redraw, false);
            }
        }
        return (format!("离线地图未找到：{}", label), false, false);
    }
    if act.starts_with("移除离线地图：") {
        // P2 #25：按按钮文案（去掉 "移除离线地图：" 前缀）反查源 id 并卸载
        let label = act.trim_start_matches("移除离线地图：").to_string();
        for (id, name, _) in super::tiles_overlay::list_mbtiles_sources() {
            if name == label {
                let (hint, redraw) = super::tiles_overlay::unregister_mbtiles_source(&id);
                return (hint, redraw, false);
            }
        }
        return (format!("离线地图未找到：{}", label), false, false);
    }
    if act.starts_with("视野适配：") {
        // P2 #28：按按钮文案反查源 id，按 bounds 计算最佳 zoom 并写 K_LAT/K_LON/K_ZOOM
        let label = act.trim_start_matches("视野适配：").to_string();
        for (id, name, _) in super::tiles_overlay::list_mbtiles_sources() {
            if name == label {
                // 默认桌面屏幕 1280x800；实际窗口尺寸由调用方在后续迭代传入
                let (hint, redraw) = super::tiles_overlay::fit_mbtiles_to_view(&id, 1280, 800);
                return (hint, redraw, false);
            }
        }
        return (format!("离线地图未找到：{}", label), false, false);
    }
    if act.starts_with("MBTiles 覆盖范围：") {
        // P2 #34：切换 bounds 矩形显示开关
        let mut s = Settings::load();
        let next = !s.get_bool(ferrisnav::core::settings::K_SHOW_BOUNDS, true);
        s.put_bool(ferrisnav::core::settings::K_SHOW_BOUNDS, next);
        s.save();
        return (format!("MBTiles 覆盖范围：{}", onoff(next)), true, false);
    }
    if act == "清除在线瓦片缓存" {
        // P2 #31：一键清磁盘缓存（不清内存、不清 MBTiles）
        let (hint, redraw) = super::tiles_overlay::clear_disk_cache();
        return (hint, redraw, false);
    }
    if act == "清除内存瓦片缓存" {
        // P2 #32：一键清内存缓存（不清磁盘、不清 MBTiles）
        let (hint, redraw) = super::tiles_overlay::clear_memory_cache();
        return (hint, redraw, false);
    }
    if act == "清除地形高程缓存" {
        // P2 #32：一键清地形高程磁盘缓存（不清瓦片、不清 MBTiles）
        let (hint, redraw) = super::tiles_overlay::clear_terrain_disk_cache();
        return (hint, redraw, false);
    }
    if act.starts_with("叠加瓦片源：") {
        // P2 #37：循环切换叠加瓦片源（无叠加 → esri → osm → topo → 无叠加）
        let mut s = Settings::load();
        let cur = s.get(ferrisnav::core::settings::K_TILE_OVERLAY, "");
        let next = match cur.as_str() {
            "" => "esri",
            "esri" => "osm",
            "osm" => "topo",
            "topo" => "carto_light",
            "carto_light" => "",
            _ => "",
        };
        s.put(ferrisnav::core::settings::K_TILE_OVERLAY, next);
        s.save();
        let label = if next.is_empty() { "（无叠加）".into() } else { next.to_string() };
        return (format!("叠加瓦片源：{}", label), true, false);
    }
    if act.starts_with("叠加透明度：") {
        // P2 #37：叠加透明度循环 25%/50%/75%
        let mut s = Settings::load();
        let cur = s.get_f64(ferrisnav::core::settings::K_TILE_OVERLAY_OPACITY, 0.5);
        let next = if cur < 0.3 { 0.5 } else if cur < 0.6 { 0.75 } else { 0.25 };
        s.put_f64(ferrisnav::core::settings::K_TILE_OVERLAY_OPACITY, next);
        s.save();
        return (format!("叠加透明度：{:.0}%", next * 100.0), true, false);
    }
    if act.starts_with("缓存上限：") {
        // P2 #37：缓存上限循环 2000/5000/10000/20000
        let mut s = Settings::load();
        let cur = s.get_f64(ferrisnav::core::settings::K_TILE_CACHE_LIMIT, 5000.0);
        let next = match cur as usize {
            2000 => 5000.0,
            5000 => 10000.0,
            10000 => 20000.0,
            _ => 2000.0,
        };
        s.put_f64(ferrisnav::core::settings::K_TILE_CACHE_LIMIT, next);
        s.save();
        return (format!("缓存上限：{} 文件", next as usize), false, false);
    }
    if act == "导出视野为 MBTiles" {
        // P2 #37：把当前视野已缓存瓦片导出为 .mbtiles（跨平台临时目录 + 唯一文件名，避免重复导出失败）
        let s = Settings::load();
        let (lat, lon, zoom) = super::current_view();
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let out = std::env::temp_dir().join(format!(
            "ferrisnav-export-z{}-{:.4}-{:.4}-{}.mbtiles",
            zoom as u32, lat, lon, ts
        ));
        let out_str = out.to_string_lossy().to_string();
        match super::tiles_overlay::export_viewport_to_mbtiles(&s, lat, lon, zoom, 1280, 800, &out_str) {
            Ok((n, path)) => return (format!("已导出 {} 个瓦片到 {}", n, path), false, false),
            Err(e) => return (format!("导出失败: {}", e), false, false),
        }
    }
    if act.starts_with("瓦片透明度：") {
        // P2 #13：循环切换透明度 100% → 75% → 50% → 30% → 100%
        let levels = [1.0, 0.75, 0.5, 0.3];
        let mut s = Settings::load();
        let cur = s.get_f64(ferrisnav::core::settings::K_TILE_OPACITY, 1.0);
        let idx = levels.iter().position(|x| (x - cur).abs() < 0.01).unwrap_or(0);
        let next = levels[(idx + 1) % levels.len()];
        s.put_f64(ferrisnav::core::settings::K_TILE_OPACITY, next);
        s.save();
        return (format!("瓦片透明度：{:.0}%", next * 100.0), true, false);
    }
    if act.starts_with("离线模式：") {
        // P2 #17/#18：切换飞行模式；开启时自动关闭在线搜索和在线路由
        let mut s = Settings::load();
        let next = !s.get_bool(ferrisnav::core::settings::K_OFFLINE_MODE, false);
        s.put_bool(ferrisnav::core::settings::K_OFFLINE_MODE, next);
        if next {
            // P2 #18：离线模式开启 → 自动关闭在线服务
            s.put_bool(K_ONLINESEARCH, false);
            s.put(K_ONLINE_ENGINE, "off");
        }
        s.save();
        return (format!("离线模式：{}（{}）", onoff(next), if next { "禁止网络请求，在线服务已关闭" } else { "允许网络请求" }), true, false);
    }
    if act.starts_with("3D 地形：") {
        // P2 #19：切换 3D 地形夸张（hillshade z-factor）
        let mut s = Settings::load();
        let next = !s.get_bool(ferrisnav::core::settings::K_TERRAIN_3D, false);
        s.put_bool(ferrisnav::core::settings::K_TERRAIN_3D, next);
        s.save();
        return (format!("3D 地形：{}（hillshade z-factor {}）", onoff(next), if next { "2.5×" } else { "1.0×" }), true, false);
    }
    if act.starts_with("倾斜角度：") {
        // P2 #19：循环切换 90°（正射）→ 75° → 60° → 45° → 90°
        let angles = [90.0, 75.0, 60.0, 45.0];
        let mut s = Settings::load();
        let cur = s.get_f64(ferrisnav::core::settings::K_PITCH, 90.0);
        let idx = angles.iter().position(|x| (x - cur).abs() < 0.5).unwrap_or(0);
        let next = angles[(idx + 1) % angles.len()];
        s.put_f64(ferrisnav::core::settings::K_PITCH, next);
        s.save();
        let mode = if next >= 89.9 { "正射 2D" } else { "3D 透视" };
        return (format!("倾斜角度：{:.0}°（{}）", next, mode), true, false);
    }
    (format!("无对应可执行动作：{}", act), false, false)
}

fn dispatch_downloads(st: &mut PanelState, act: &str) -> (String, bool, bool) {
    if act.starts_with("刷新在线索引") {
        spawn_remote_index();
        return ("开始后台拉取在线索引…".into(), false, false);
    }
    if act.starts_with("检查资源更新") {
        let items = remote_slot().lock().unwrap().items.clone();
        if items.is_empty() {
            let loading = remote_slot().lock().unwrap().loading;
            return (
                if loading {
                    "在线索引仍在拉取，请稍候再检查更新".into()
                } else {
                    "请先刷新在线索引".into()
                },
                false,
                false,
            );
        }
        let dir = map_dir();
        let mut mgr = ResourceManager::load(dir.clone()).unwrap_or_else(|_| ResourceManager::new(dir));
        return match mgr.detect_updates(&items) {
            Ok(ids) if ids.is_empty() => ("资源更新检查：全部为最新".into(), false, false),
            Ok(ids) => (
                format!("发现 {} 项待更新：{}", ids.len(), ids.join("、")),
                false,
                false,
            ),
            Err(e) => (format!("检查更新失败：{}", e), false, false),
        };
    }
    if act.starts_with("更新全部待更新") {
        let dir = map_dir();
        let mut mgr = ResourceManager::load(dir.clone()).unwrap_or_else(|_| ResourceManager::new(dir));
        let pending: Vec<String> = mgr.pending_updates().iter().map(|r| r.id.clone()).collect();
        if pending.is_empty() {
            return ("没有待更新资源（请先检查资源更新）".into(), false, false);
        }
        let plans = mgr.plan_incremental_updates();
        ensure_download_mgr();
        let mut started = 0usize;
        if let Ok(guard) = dl_mgr_slot().lock() {
            if let Some(dm) = guard.as_ref() {
                for plan in plans {
                    let id = plan.id.clone();
                    if mgr.start_update(&id).is_ok() {
                        dm.download_update(plan);
                        started += 1;
                    }
                }
            }
        }
        if started > 0 {
            st.download_progress = format!("已排队更新 {} 项", started);
            return (format!("开始后台更新 {} 项资源", started), false, false);
        }
        return ("更新未能启动（下载器不可用）".into(), false, false);
    }
    if act.starts_with("扫描本地资源") {
        let dir = map_dir();
        let mut mgr = ResourceManager::load(dir.clone()).unwrap_or_else(|_| ResourceManager::new(dir));
        return match mgr.scan_installed() {
            Ok(n) => (format!("本地资源扫描完成：新增 {} 条记录", n), false, false),
            Err(e) => (format!("扫描本地资源失败：{}", e), false, false),
        };
    }
    if act.starts_with("按当前位置筛选区域") {
        let (lat, lon, _) = super::current_view();
        if let Ok(tree) = RegionTree::open(&RegionTree::builtin_path()) {
            if let Some(node) = tree.deepest_at(lat, lon) {
                st.download_filter = node.key.clone();
                st.input = node.key.clone();
                return (
                    format!("已按当前位置筛选区域：{}（{}）", node.name_zh, node.key),
                    false,
                    false,
                );
            }
        }
        return ("当前位置没有匹配的区域节点".into(), false, false);
    }
    if act == "清除筛选" {
        st.download_filter.clear();
        st.input.clear();
        return ("下载筛选已清除".into(), false, false);
    }
    (format!("无对应可执行动作：{}", act), false, false)
}

fn dispatch_tools(st: &mut PanelState, act: &str) -> (String, bool, bool) {
    if act.starts_with("切换导出分辨率") {
        // P2 #20：循环切换导出分辨率 1280 → 1920 → 2560 → 1280
        st.export_res_idx = (st.export_res_idx + 1) % EXPORT_RES_PRESETS.len();
        return (format!("导出分辨率：{}", export_res_label(st)), false, false);
    }
    if act.starts_with("反查当前中心地址") {
        // P2 #21：反向地理编码——查询当前视野中心的地址
        let (lat, lon, _) = super::current_view();
        geocoder_slot().lock().unwrap().reverse(lat, lon);
        return (format!("正在反查 {:.4}, {:.4} 的地址…", lat, lon), false, false);
    }
    if act.starts_with("沿路线搜索加油站") {
        // P2 #22：沿路线 POI 搜索——搜索路线 500m 内加油站/餐饮
        return match search_along_route() {
            Ok(msg) => (msg, false, false),
            Err(e) => (format!("沿路线搜索失败：{}", e), false, false),
        };
    }
    if act.starts_with("导出当前地图") {
        return match export_map_png(st.export_res_idx) {
            Ok(path) => {
                st.last_export = path.clone();
                (format!("地图已导出：{}", path), false, false)
            }
            Err(e) => (format!("导出失败：{}", e), false, false),
        };
    }
    if act.starts_with("清除瓦片缓存") {
        let n = tiles::clear_tile_cache();
        return (format!("瓦片缓存已清除：{} 个文件", n), false, false);
    }
    if act.starts_with("清除地形缓存") {
        let n = tiles::clear_terrain_cache();
        return (format!("地形缓存已清除：{} 个文件", n), false, false);
    }
    if act.starts_with("预下载当前视野") {
        // P2 #15：批量入队当前视野在 zoom 10-15 的所有瓦片
        let s = Settings::load();
        let (lat, lon, zoom) = super::current_view();
        let queued = super::tiles_overlay::preload_area(&s, lat, lon, zoom, 480, 640, 10, 15);
        return (format!("已入队 {} 个瓦片预下载", queued), true, false);
    }
    if act.starts_with("下载视野缺失瓦片") {
        // P2 #36：只补当前视野当前 zoom 缺失的瓦片
        let s = Settings::load();
        let (lat, lon, zoom) = super::current_view();
        let queued = super::tiles_overlay::download_viewport_missing(&s, lat, lon, zoom, 1280, 800);
        return (format!("已入队 {} 个缺失瓦片下载", queued), true, false);
    }
    if act.starts_with("清空搜索历史") {
        let mut hist = SearchHistory::load();
        hist.clear();
        return ("搜索历史已清空".into(), false, false);
    }
    if act.starts_with("切换单位制") {
        return (cycle_units(), false, false);
    }
    if act.starts_with("正北朝上") {
        let mut s = Settings::load();
        s.put_f64("view.rotate", 0.0);
        s.put_bool("loc.follow", false);
        s.save();
        super::set_view_rotate(0.0);
        return ("正北朝上：旋转复位".into(), true, false);
    }
    (format!("无对应可执行动作：{}", act), false, false)
}

/// P1 对话框确定：按种类执行真实动作，清除对话框状态并返回 (hint, redraw, refresh)。
fn confirm_dialog(st: &mut PanelState) -> (String, bool, bool) {
    let Some(kind) = st.dialog.take() else {
        return ("无活动对话框".into(), false, false);
    };
    match kind {
        DialogKind::Exit => {
            // P7：发出退出请求（UI 入口在回调线程消费并真正 hide 窗口）。
            super::request_exit();
            ("正在退出…".into(), false, false)
        }
        DialogKind::ClearFavorites => {
            let mut fav = Favorites::load();
            let n = fav.entries.len();
            fav.entries.clear();
            let _ = fav.save();
            (format!("已清空 {} 个收藏点", n), true, false)
        }
        DialogKind::DownloadView => {
            let s = Settings::load();
            let (lat, lon, zoom) = super::current_view();
            let queued = super::tiles_overlay::preload_area(&s, lat, lon, zoom, 480, 640, 10, 15);
            (format!("已确认入队 {} 个瓦片下载", queued), false, false)
        }
        DialogKind::LocateByCoord => {
            let parts: Vec<&str> = st.input.split(',').collect();
            if parts.len() != 2 {
                // 输入非法时保留对话框与已输入文本，便于用户修正后重试
                st.dialog = Some(DialogKind::LocateByCoord);
                return ("坐标格式错误：需「纬度,经度」".into(), false, false);
            }
            let (lat, lon) = match (parts[0].trim().parse::<f64>(), parts[1].trim().parse::<f64>()) {
                (Ok(a), Ok(b)) if (-85.0..=85.0).contains(&a) && (-180.0..=180.0).contains(&b) => (a, b),
                _ => {
                    st.dialog = Some(DialogKind::LocateByCoord);
                    return ("坐标非法：纬度 ±85 / 经度 ±180".into(), false, false);
                }
            };
            let mut s = Settings::load();
            s.put_f64(K_LAT, lat);
            s.put_f64(K_LON, lon);
            s.save();
            st.input.clear();
            (format!("已定位到 {:.5}, {:.5}", lat, lon), true, false)
        }
        DialogKind::RouteParams => {
            let params = ferrisnav::route::routing_params::RoutingParams::open_builtin();
            let hint = match params {
                Ok(p) => format!(
                    "路线参数：heuristic {:.1} · speedFactor {:.1}",
                    p.heuristic_coefficient("car"), p.speed_factor("car")
                ),
                Err(_) => "路线参数：未找到内置 routing.xml".into(),
            };
            (hint, false, false)
        }
    }
}

fn cycle_units() -> String {
    let mut s = Settings::load();
    let cur = Units::from_str(&s.get(K_UNITS, "METRIC"));
    let next = match cur {
        Units::Metric => Units::Imperial,
        Units::Imperial => Units::Nautical,
        Units::Nautical => Units::Metric,
    };
    s.put(K_UNITS, next.as_str());
    s.save();
    format!("单位制：{}", units_label(next))
}

fn toggle_voice() -> (String, bool) {
    let mut s = Settings::load();
    let next = !s.get_bool(K_VOICE, true);
    s.put_bool(K_VOICE, next);
    s.save();
    if let Ok(guard) = voice_player_slot().lock() {
        if let Some(p) = guard.as_ref() {
            p.set_enabled(next);
        }
    }
    (format!("语音播报：{}", onoff(next)), false)
}

fn voice_say(text: &str) -> String {
    let s = Settings::load();
    let enabled = s.get_bool(K_VOICE, true);
    if !enabled {
        return "语音播报已关闭，请先开启语音播报".into();
    }
    if !tts::is_piper_available() {
        return format!(
            "语音未就绪：{}（可在语音面板下载语音包）",
            tts::status_line()
        );
    }
    let mut guard = match voice_player_slot().lock() {
        Ok(g) => g,
        Err(_) => return "语音播放器不可用".into(),
    };
    let player = guard.get_or_insert_with(VoicePlayer::new);
    player.set_enabled(true);
    player.say(text);
    format!("语音播报：{}（{}）", text, player.backend_name())
}

fn install_voice_bg() -> String {
    if tts::is_piper_available() {
        return format!("语音包已安装：{}", tts::status_line());
    }
    if VOICE_INSTALLING.swap(true, Ordering::SeqCst) {
        return "语音包正在后台下载…".into();
    }
    std::thread::spawn(|| {
        let res = tts::install_now();
        if let Ok(mut slot) = voice_install_slot().lock() {
            *slot = Some(res);
        }
        VOICE_INSTALLING.store(false, Ordering::SeqCst);
    });
    "开始后台下载 Piper 语音包（约 100MB）".into()
}

fn add_favorite(st: &mut PanelState) -> (String, bool) {
    let (lat, lon) = current_center();
    let name = if st.input.trim().is_empty() {
        let fav = Favorites::load();
        format!("收藏点 {}", fav.entries.len() + 1)
    } else {
        st.input.trim().to_string()
    };
    let mut fav = Favorites::load();
    let entry = FavoriteEntry::new(&name, lat, lon);
    if !fav.add(entry) {
        return ("收藏：同名且 80m 内已存在".into(), false);
    }
    match fav.save() {
        Ok(()) => {
            st.input.clear();
            (format!("收藏已添加：{}（{:.5}, {:.5}）", name, lat, lon), true)
        }
        Err(e) => (format!("收藏保存失败：{}", e), false),
    }
}

fn add_marker(st: &mut PanelState) -> (String, bool) {
    let (lat, lon) = current_center();
    let name = if st.input.trim().is_empty() {
        let mark = MapMarkers::load();
        format!("标记 {}", mark.markers.len() + 1)
    } else {
        st.input.trim().to_string()
    };
    let mut mark = MapMarkers::load();
    if !mark.add(name.clone(), lat, lon) {
        return ("标记：30m 内已有标记".into(), false);
    }
    match mark.save() {
        Ok(()) => {
            st.input.clear();
            (format!("标记已添加：{}（{:.5}, {:.5}）", name, lat, lon), true)
        }
        Err(e) => (format!("标记保存失败：{}", e), false),
    }
}

fn add_parking(st: &mut PanelState) -> (String, bool) {
    let (lat, lon) = current_center();
    let mut parking = Parking::load();
    let name = if st.input.trim().is_empty() {
        format!("停车点 {}", parking.spots.len() + 1)
    } else {
        st.input.trim().to_string()
    };
    parking.record(lat, lon, name.clone());
    match parking.save() {
        Ok(()) => {
            st.input.clear();
            (format!("停车点已记录：{}（{:.5}, {:.5}）", name, lat, lon), true)
        }
        Err(e) => (format!("停车记录保存失败：{}", e), false),
    }
}

fn ensure_download_mgr() {
    if let Ok(mut slot) = dl_mgr_slot().lock() {
        if slot.is_none() {
            *slot = Some(DownloadManager::new(map_dir()));
        }
    }
}

fn spawn_remote_index() {
    {
        let mut slot = remote_slot().lock().unwrap();
        if slot.loading {
            return;
        }
        slot.loading = true;
        slot.error.clear();
        slot.last_msg = None;
        slot.revision = slot.revision.wrapping_add(1);
    }
    std::thread::spawn(|| {
        let res = ResourceManager::fetch_remote_index();
        let mut slot = remote_slot().lock().unwrap();
        match res {
            Ok(items) => {
                let n = items.len();
                slot.items = items;
                slot.loaded = true;
                slot.error.clear();
                slot.last_msg = Some(format!("在线索引已更新：{} 项", n));
            }
            Err(e) => {
                slot.error = e.clone();
                slot.last_msg = Some(format!("在线索引失败：{}", e));
            }
        }
        slot.loading = false;
        slot.revision = slot.revision.wrapping_add(1);
    });
}

/// P2 #21：Geocoder 全局实例（后台线程 Photon 查询）
/// 包在 Mutex 里：mpsc::Receiver 不是 Sync，但 Mutex<Geocoder> 是 Sync，可放 static。
fn geocoder_slot() -> &'static Mutex<ferrisnav::map::geocoder::Geocoder> {
    use ferrisnav::map::geocoder::Geocoder;
    static G: OnceLock<Mutex<Geocoder>> = OnceLock::new();
    G.get_or_init(|| Mutex::new(Geocoder::new()))
}

/// P2 #22：沿路线 POI 搜索——从 OBF 提取 POI，筛选加油站/餐饮，按沿路里程排序
fn search_along_route() -> Result<String, String> {
    use ferrisnav::map::along::search_along;
    use ferrisnav::map::obf::ObfFile;
    use ferrisnav::map::obf_poi::Poi;

    let route = super::engine().lock().unwrap().route.clone()
        .ok_or_else(|| "无当前路线，请先规划路线".to_string())?;

    // 从候选 OBF 提取 POI（简化：用 MapObject 点构造 Poi）
    let settings = Settings::load();
    let zoom = settings.get_f64(ferrisnav::core::settings::K_ZOOM, 15.0);
    let (_lat, _lon, _) = super::current_view();
    let mut pois: Vec<Poi> = Vec::new();
    for (path, _, _) in super::candidate_obfs() {
        if let Ok(file) = ObfFile::open(&path) {
            if let Some(key) = super::select_root(&file.map_indexes, zoom) {
                if let Ok(objects) = file.read_objects(key.0, key.1) {
                    for obj in objects {
                        // 从 types 判断是否 POI（简化：有 name 就当 POI）
                        if let Some((_, name)) = obj.names.first() {
                            if name.is_empty() { continue; }
                            let Some(&(plat, plon)) = obj.points.first() else { continue };
                            // 只保留加油站/餐饮类（简化：按名称关键词过滤）
                            let lower = name.to_lowercase();
                            if lower.contains("fuel") || lower.contains("gas") || lower.contains("station")
                                || lower.contains("restaurant") || lower.contains("food")
                                || lower.contains("cafe") || lower.contains("bar")
                            {
                                pois.push(Poi {
                                    id: obj.id as u64,
                                    lat: plat, lon: plon,
                                    name: name.clone(),
                                    name_en: String::new(),
                                    category: "amenity".into(),
                                    subcategory: "poi".into(),
                                    tags: Vec::new(),
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    if pois.is_empty() {
        return Ok(format!("路线 {:.1} km 内未找到加油站/餐饮 POI", route.total_distance / 1000.0));
    }

    let hits = search_along(&pois, &route, 500.0, 10);
    if hits.is_empty() {
        return Ok(format!("路线 {:.1} km、500m 范围内未找到 POI（共 {} 个候选）", route.total_distance / 1000.0, pois.len()));
    }

    let mut lines = Vec::new();
    for h in &hits {
        lines.push(format!("{:.1}km · {}（距路线 {:.0}m）",
            h.along_m / 1000.0, h.poi.name, h.dist_m));
    }
    Ok(format!("沿路线 POI（{} 个）：{}", hits.len(), lines.join("；")))
}

/// P2 #20：导出分辨率预设列表（宽度，高度按 16:10 比例计算）
const EXPORT_RES_PRESETS: [(u32, &str); 3] = [(1280, "1280×800"), (1920, "1920×1200"), (2560, "2560×1600")];

/// 当前导出分辨率显示标签
fn export_res_label(st: &PanelState) -> &'static str {
    let idx = st.export_res_idx.min(EXPORT_RES_PRESETS.len() - 1);
    EXPORT_RES_PRESETS[idx].1
}

fn export_map_png(export_res_idx: usize) -> Result<String, String> {
    // P0-1：调用方 panel_action 已持有 state().lock()，此处不得再次加锁（Mutex 不可重入会自锁）。
    // 分辨率索引由调用方从已持有的 PanelState 传入。
    let idx = export_res_idx.min(EXPORT_RES_PRESETS.len() - 1);
    let w = EXPORT_RES_PRESETS[idx].0;
    let h = (w as f64 * 0.625) as u32; // 16:10
    let (w, h, rgba) = super::render_obf_rgba(w, h)?;
    let dir = png_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("创建导出目录失败: {}", e))?;
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let path = dir.join(format!("ferrisnav-map-{}.png", secs));
    let img = image::RgbaImage::from_raw(w, h, rgba).ok_or("像素缓冲尺寸不匹配")?;
    img.save(&path).map_err(|e| format!("保存 PNG 失败: {}", e))?;
    Ok(format!("{}（{}×{}）", path.to_string_lossy(), w, h))
}

/// 周期轮询：拉取远程索引结果、下载进度/完成事件、语音包安装结果。
/// 只有状态变化时才返回 Some(新视图)，避免 UI 每秒无意义重绘。
pub fn panel_poll() -> Option<PanelView> {
    let mut changed = false;
    let mut hint: Option<String> = None;
    let mut dl_msg: Option<String> = None;

    // P2 #21：轮询反向地理编码结果
    if let Some(res) = geocoder_slot().lock().unwrap().poll() {
        if res.reverse {
            match &res.error {
                Some(e) => hint = Some(format!("反查失败：{}", e)),
                None => {
                    if let Some(place) = res.places.first() {
                        hint = Some(format!("当前位置：{} · {}", place.name, place.description));
                    } else {
                        hint = Some("当前位置：未找到地址".into());
                    }
                }
            }
            changed = true;
        }
    }

    let dl_events = {
        let mut out: Vec<DownloadEvent> = Vec::new();
        if let Ok(guard) = dl_mgr_slot().lock() {
            if let Some(mgr) = guard.as_ref() {
                while let Some(ev) = mgr.poll() {
                    out.push(ev);
                }
            }
        }
        out
    };
    for ev in dl_events {
        let msg = match ev {
            DownloadEvent::Progress { name, done, total } => {
                let pct = if total > 0 { done.saturating_mul(100) / total } else { 0 };
                format!("下载 {}: {}%（{}/{}）", name, pct, done, total)
            }
            DownloadEvent::Done { name, path } => {
                let dir = map_dir();
                if let Ok(mut mgr) = ResourceManager::load(dir) {
                    // P0-7：待更新资源在此提交目标版本；普通下载走扫描补齐。
                    let _ = mgr.complete_download(&name, &path);
                }
                format!("下载完成：{} → {}", name, path.display())
            }
            DownloadEvent::Failed { name, error } => {
                // P0-7：更新失败回滚 pending，避免旧文件被误标为新版本，并可重新检查更新。
                let dir = map_dir();
                if let Ok(mut mgr) = ResourceManager::load(dir) {
                    let _ = mgr.abort_update(&name);
                }
                format!("下载失败：{}：{}", name, error)
            }
        };
        dl_msg = Some(msg);
        changed = true;
    }

    let remote = {
        let slot = remote_slot().lock().unwrap();
        (slot.revision, slot.last_msg.clone(), slot.loading)
    };
    let install_res = {
        let mut slot = voice_install_slot().lock().unwrap();
        slot.take()
    };
    if let Some(res) = install_res {
        hint = Some(match res {
            Ok(()) => format!("语音包安装完成：{}", tts::status_line()),
            Err(e) => format!("语音包安装失败：{}", e),
        });
        changed = true;
    }

    let mut st = state().lock().unwrap();
    if dl_msg.is_some() {
        st.download_progress = dl_msg.clone().unwrap_or_default();
    }
    if remote.0 != st.seen_remote_rev {
        st.seen_remote_rev = remote.0;
        if remote.1.is_some() {
            hint = remote.1.clone();
        }
        changed = true;
    }
    let _ = remote.2;

    // 切换/卸载 MBTiles 源后重置越界提示状态，使新源能重新提示
    let cur_src = Settings::load().get(ferrisnav::core::settings::K_TILE, "");
    if cur_src != st.mbtiles_seen_source {
        st.mbtiles_seen_source = cur_src;
        st.mbtiles_out_of_coverage = false;
        st.mbtiles_zoom_out_of_range = false;
    }

    // P2 #27：检查当前 MBTiles 视野是否越界（仅状态切换时提示，避免每帧刷屏）
    let (cur_lat, cur_lon, cur_zoom) = super::current_view();
    let coverage_msg = super::tiles_overlay::mbtiles_coverage_status(cur_lat, cur_lon);
    let now_out = matches!(coverage_msg, Some(Some(_)));
    if now_out && !st.mbtiles_out_of_coverage {
        if let Some(Some(msg)) = coverage_msg {
            hint = Some(msg);
            changed = true;
        }
    } else if !now_out && st.mbtiles_out_of_coverage {
        // 重新进入覆盖范围，提示一次
        hint = Some("已进入离线地图覆盖范围".into());
        changed = true;
    }
    st.mbtiles_out_of_coverage = now_out;

    // P2 #29：检查当前 zoom 是否在 MBTiles 支持范围内（仅状态切换时提示）
    let zoom_msg = super::tiles_overlay::mbtiles_zoom_status(cur_zoom);
    let now_zoom_out = matches!(zoom_msg, Some(Some(_)));
    if now_zoom_out && !st.mbtiles_zoom_out_of_range {
        if let Some(Some(msg)) = zoom_msg {
            // 不覆盖已有的 coverage hint，追加拼接
            hint = Some(match hint.take() {
                Some(h) => format!("{} · {}", h, msg),
                None => msg,
            });
            changed = true;
        }
    } else if !now_zoom_out && st.mbtiles_zoom_out_of_range {
        hint = Some(match hint.take() {
            Some(h) => format!("{} · zoom 已回到离线地图支持范围", h),
            None => "zoom 已回到离线地图支持范围".into(),
        });
        changed = true;
    }
    st.mbtiles_zoom_out_of_range = now_zoom_out;

    if !changed {
        return None;
    }
    let tab = st.tab.clone();
    let mut v = build_tab(&mut st, &tab);
    v.open = true;
    v.hint = hint.or(dl_msg);
    Some(v)
}

/// 导航开始时播报「开始导航」。
pub(super) fn voice_start_nav() {
    voice_router_do(|r| r.start());
}

/// 导航 tick 时更新 VoiceRouter（仅在开启且 Piper 可用时创建实例）。
pub(super) fn voice_update_nav(route: &Route, nav: &NavState, speed_mps: f64) {
    voice_router_do(|r| r.update(route, nav, nav.dist_remaining, speed_mps));
}

fn voice_router_do<F: FnOnce(&mut VoiceRouter)>(f: F) {
    let s = Settings::load();
    if !s.get_bool(K_VOICE, true) || !tts::is_piper_available() {
        return;
    }
    let unit_key = Units::from_str(&s.get(K_UNITS, "METRIC")).as_str().to_string();
    let mut guard = match router_slot().lock() {
        Ok(g) => g,
        Err(_) => return,
    };
    let need_new = guard
        .as_ref()
        .map_or(true, |(_, u)| *u != unit_key);
    if need_new {
        let units = Units::from_str(&unit_key);
        *guard = Some((VoiceRouter::new(VoicePlayer::new(), units), unit_key));
    }
    if let Some((router, _)) = guard.as_mut() {
        f(router);
    }
}

/// 供 route_status 使用的单位格式化封装（避免重复读取 Settings）。
pub(super) fn route_distance_text(meters: f64) -> String {
    let s = Settings::load();
    format_distance(meters, Units::from_str(&s.get(K_UNITS, "METRIC")))
}

pub(super) fn route_speed_text(mps: f64) -> String {
    let s = Settings::load();
    format_speed(mps, Units::from_str(&s.get(K_UNITS, "METRIC")))
}

#[allow(dead_code)]
fn _unused_path(_p: &Path) {}
