// 设置页多子页导航（对齐 OsmAnd Android Settings 主界面）
//
// 布局：
//   ┌─────────────┬──────────────────────────┐
//   │ ⚙ 设置      │ ← 返回  当前类别名         │
//   ├─────────────┼──────────────────────────┤
//   │ 🗺 地图      │                          │
//   │ 🛣 路线      │   当前类别的内容           │
//   │ ⛰ 地形      │                          │
//   │ 📐 3D 视图   │                          │
//   │ 🚨 告警     │                          │
//   │ 🌡 单位制   │                          │
//   │ 🎨 样式     │                          │
//   │ 💬 语音     │                          │
//   └─────────────┴──────────────────────────┘
//
// 状态：
//   - List  → 显示所有类别列表
//   - Page(kind) → 显示某个类别的子页
//
// 交互：
//   - 点击类别行 → 切换到 Page(kind)
//   - Page 顶部 "← 返回" 按钮 → 回到 List
//   - Esc 键 → 若在 Page 先回 List，再按才关闭窗口

use eframe::egui;
use crate::core::settings::{self, Settings};
use crate::core::units::Units;

/// 设置页类别（OsmAnd: SettingsMainActivity 的首屏列表项）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsPage {
    Map,          // 地图
    Route,        // 路线
    Terrain,      // 地形
    View3d,       // 3D 视图
    Alarm,        // 告警
    Units,        // 单位制
    Style,        // 样式
    Voice,        // 语音
}

impl SettingsPage {
    pub fn all() -> &'static [(SettingsPage, &'static str, &'static str)] {
        &[
            (SettingsPage::Map,    "🗺", "地图"),
            (SettingsPage::Route,   "🛣", "路线"),
            (SettingsPage::Terrain, "⛰", "地形"),
            (SettingsPage::View3d,  "📐", "3D 视图"),
            (SettingsPage::Alarm,   "🚨", "告警"),
            (SettingsPage::Units,   "🌡", "单位制"),
            (SettingsPage::Style,   "🎨", "样式"),
            (SettingsPage::Voice,   "💬", "语音"),
        ]
    }

    pub fn title(&self) -> &'static str {
        match self {
            SettingsPage::Map => "地图",
            SettingsPage::Route => "路线",
            SettingsPage::Terrain => "地形",
            SettingsPage::View3d => "3D 视图",
            SettingsPage::Alarm => "告警",
            SettingsPage::Units => "单位制",
            SettingsPage::Style => "样式",
            SettingsPage::Voice => "语音",
        }
    }

    /// 简要描述（显示在列表行右方，类似 OsmAnd 的 summary）
    pub fn summary(&self, s: &Settings) -> String {
        match self {
            SettingsPage::Map => {
                let style = s.get(settings::K_STYLE, "default");
                let lang = match s.get(settings::K_MAPLANG, "zh").as_str() {
                    "zh" => "中文",
                    "local" => "本地",
                    _ => "?",
                };
                format!("{} · {}", style, lang)
            }
            SettingsPage::Route => {
                let v = s.get(settings::K_VEHICLE, "car");
                crate::ui::menu::vehicle_name(&v).to_string()
            }
            SettingsPage::Terrain => {
                let shade = s.get_bool(settings::K_SHOW_SCALE, true);
                if shade { "已启用".to_string() } else { "已关闭".to_string() }
            }
            SettingsPage::View3d => {
                if s.get_bool(settings::K_3D, false) {
                    format!("俯仰 {}°", s.get_int(settings::K_3D_PITCH, 45))
                } else {
                    "已关闭".to_string()
                }
            }
            SettingsPage::Alarm => "限速 / 摄像头 / 铁路 / 隧道".to_string(),
            SettingsPage::Units => {
                let u = Units::from_str(&s.get(settings::K_UNITS, "METRIC"));
                match u {
                    Units::Metric => "公制",
                    Units::Imperial => "英制",
                    Units::Nautical => "海里",
                }.to_string()
            }
            SettingsPage::Style => s.get(settings::K_STYLE, "default"),
            SettingsPage::Voice => {
                if s.get_bool("voice.enabled", true) { "已启用".to_string() } else { "已关闭".to_string() }
            }
        }
    }
}

/// 设置页导航状态
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NavState {
    #[default]
    List,
    Page(SettingsPage),
}

impl NavState {
    pub fn go_back(&mut self) -> bool {
        // 返回上一层；返回 true 表示已经在 List 层（可以关闭窗口）
        match self {
            NavState::List => true,
            NavState::Page(_) => {
                *self = NavState::List;
                false
            }
        }
    }
}

/// 主入口：渲染设置窗口。
///
/// - `nav` 是调用方持有的当前导航状态（List 或 Page）；ESC / 返回按钮会就地更新
/// - 返回 (是否要关闭整个窗口, 是否有 dirty 需要保存)
pub fn show_settings_window(
    ctx: &egui::Context,
    nav: &mut NavState,
    settings: &mut Settings,
) -> (bool, bool) {
    let mut close_window = false;
    let mut dirty = false;

    let title = "设置";
    let _win = egui::Window::new(title)
        .collapsible(false)
        .resizable(true)
        .default_width(560.0)
        .default_height(520.0)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.set_min_width(480.0);
            ui.set_min_height(420.0);

            // ── 头部栏（返回 + 当前页名） ──
            let current_page = match *nav {
                NavState::List => None,
                NavState::Page(p) => Some(p),
            };
            ui.horizontal(|ui| {
                match current_page {
                    None => {
                        ui.strong("⚙ 设置");
                        ui.label("· 选择类别");
                    }
                    Some(page) => {
                        if ui.button("← 返回").clicked() {
                            *nav = NavState::List;
                        }
                        ui.separator();
                        ui.strong(page.title());
                    }
                }
            });
            ui.separator();

            // ── 主体：左侧列表 / 右侧内容 ──
            match nav {
                NavState::List => {
                    list_view(ui, nav, settings);
                }
                NavState::Page(page) => {
                    page_view(ui, *page, settings, &mut dirty);
                }
            }

            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("关闭").clicked() {
                    close_window = true;
                }
                if ui.add_enabled(dirty, egui::Button::new("立即保存")).clicked() {
                    // app 层在 dirty 时统一保存
                }
            });
        });

    // ESC 处理：先返回上一层，再关闭窗口
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        if nav.go_back() {
            close_window = true;
        }
    }

    (close_window, dirty)
}

/// 左侧列表（占满整个窗口宽度，OsmAnd 风格：全宽列表 + 右箭头 summary）
fn list_view(ui: &mut egui::Ui, nav: &mut NavState, s: &Settings) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        for (page, icon, name) in SettingsPage::all() {
            ui.add_sized([ui.available_width(), 44.0], egui::Button::new(
                egui::RichText::new(format!("{}  {}", icon, name)).size(16.0)
            ))
            .on_hover_text(page.summary(s))
            .clicked()
            .then(|| {
                *nav = NavState::Page(*page);
            });
            // 右方 summary（灰字）
            let summary = page.summary(s);
            ui.label(egui::RichText::new(format!("    ↳ {}", summary)).size(11.0).weak());
            ui.separator();
        }
    });
}

/// 右侧子页内容（按类别分发）
fn page_view(ui: &mut egui::Ui, page: SettingsPage, s: &mut Settings, dirty: &mut bool) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        match page {
            SettingsPage::Map => page_map(ui, s, dirty),
            SettingsPage::Route => page_route(ui, s, dirty),
            SettingsPage::Terrain => page_terrain(ui, s, dirty),
            SettingsPage::View3d => page_view3d(ui, s, dirty),
            SettingsPage::Alarm => page_alarm(ui, s, dirty),
            SettingsPage::Units => page_units(ui, s, dirty),
            SettingsPage::Style => page_style(ui, s, dirty),
            SettingsPage::Voice => page_voice(ui, s, dirty),
        }
    });
}

// ─── 各子页内容 ─────────────────────────────────────────────────────

fn page_map(ui: &mut egui::Ui, s: &mut Settings, dirty: &mut bool) {
    ui.heading("地图显示");
    bool_setting(ui, s, "显示比例尺", settings::K_SHOW_SCALE, true, dirty);
    bool_setting(ui, s, "左下角坐标读数", settings::K_SHOW_COORD, false, dirty);

    ui.separator();
    ui.label("地图注记:");
    bool_setting(ui, s, "地名/小区名称", settings::K_LABEL_PLACE, true, dirty);
    bool_setting(ui, s, "楼号注记", settings::K_LABEL_HOUSENUM, true, dirty);
    bool_setting(ui, s, "建筑物名称", settings::K_LABEL_BUILDING, true, dirty);
    bool_setting(ui, s, "水系名称", settings::K_LABEL_WATER, true, dirty);
    bool_setting(ui, s, "道路通行方向箭头", settings::K_ONEWAY, false, dirty);

    ui.separator();
    ui.horizontal(|ui| {
        ui.label("地图语言:");
        let cur = s.get(settings::K_MAPLANG, "zh");
        if ui.selectable_label(cur == "zh", "中文").clicked() {
            s.put(settings::K_MAPLANG, "zh"); *dirty = true;
        }
        if ui.selectable_label(cur == "local", "本地语言").clicked() {
            s.put(settings::K_MAPLANG, "local"); *dirty = true;
        }
    });

    ui.separator();
    ui.horizontal(|ui| {
        ui.label("坐标格式:");
        let mut f = s.get_int(settings::K_COORD_FORMAT, 0);
        if ui.add(egui::Slider::new(&mut f, 0..=3).text("度/度分/度分秒/UTM")).changed() {
            s.put_int(settings::K_COORD_FORMAT, f); *dirty = true;
        }
    });
}

fn page_route(ui: &mut egui::Ui, s: &mut Settings, dirty: &mut bool) {
    ui.heading("路线偏好");
    ui.label("出行方式:");
    let cur = s.get(settings::K_VEHICLE, "car");
    for v in ["car", "truck", "bicycle", "pedestrian", "public_transport"] {
        if ui.selectable_label(cur == v, crate::ui::menu::vehicle_name(v)).clicked() {
            s.put(settings::K_VEHICLE, v); *dirty = true;
        }
    }
    ui.separator();
    bool_setting(ui, s, "导航时自动缩放", settings::K_AUTOSCALE, true, dirty);
    bool_setting(ui, s, "在线路由兜底 (OSRM)", "route.osrm", false, dirty);
}

fn page_terrain(ui: &mut egui::Ui, s: &mut Settings, dirty: &mut bool) {
    ui.heading("地形与阴影");
    bool_setting(ui, s, "等高线高程标注", settings::K_CONTOUR_LABELS, false, dirty);
    let mut strength = s.get_int(settings::K_HILL_STRENGTH, 50);
    if ui.add(egui::Slider::new(&mut strength, 0..=100).text("阴影强度")).changed() {
        s.put_int(settings::K_HILL_STRENGTH, strength); *dirty = true;
    }
    let mut z = s.get_f64(settings::K_HILL_Z, 1.0);
    if ui.add(egui::Slider::new(&mut z, 0.1..=5.0).text("垂直放大")).changed() {
        s.put_f64(settings::K_HILL_Z, z); *dirty = true;
    }
    ui.separator();
    let terrain_dir = crate::map::tiles::cache_root().join("terrain");
    let cached = crate::map::tiles::count_cache_files(&terrain_dir);
    ui.label(format!("高程缓存：{} 个文件", cached));
    if ui.button("清除高程缓存").clicked() {
        let removed = crate::map::tiles::clear_terrain_cache();
        ui.label(format!("已清除 {} 个文件", removed));
    }
}

fn page_view3d(ui: &mut egui::Ui, s: &mut Settings, dirty: &mut bool) {
    ui.heading("3D 视图");
    bool_setting(ui, s, "启用 3D 地形视图", settings::K_3D, false, dirty);
    bool_setting(ui, s, "贴 2D 底图", settings::K_3D_TEXTURE, true, dirty);
    bool_setting(ui, s, "网格线框", settings::K_3D_WIRE, false, dirty);
    let mut pitch = s.get_int(settings::K_3D_PITCH, 45);
    if ui.add(egui::Slider::new(&mut pitch, 0..=80).text("俯仰角")).changed() {
        s.put_int(settings::K_3D_PITCH, pitch); *dirty = true;
    }
    let mut exag = s.get_f64(settings::K_3D_EXAG, 1.0);
    if ui.add(egui::Slider::new(&mut exag, 0.1..=5.0).text("垂直夸张")).changed() {
        s.put_f64(settings::K_3D_EXAG, exag); *dirty = true;
    }
    ui.label("操作提示：Shift+拖动调俯仰角，Ctrl+拖动旋转");
}

fn page_alarm(ui: &mut egui::Ui, s: &mut Settings, dirty: &mut bool) {
    ui.heading("告警类别");
    for (key, name) in [
        ("speed_limit", "限速"), ("speed_camera", "摄像头"), ("railway", "铁路道口"),
        ("tunnel", "隧道"), ("bump", "减速带"), ("crossing", "人行横道"),
    ] {
        let k = format!("{}{}", settings::K_ALARM, key);
        bool_setting(ui, s, name, &k, true, dirty);
    }
}

fn page_units(ui: &mut egui::Ui, s: &mut Settings, dirty: &mut bool) {
    ui.heading("单位制");
    let units = Units::from_str(&s.get(settings::K_UNITS, "METRIC"));
    for (v, name) in [(Units::Metric, "公制 (km, m)"), (Units::Imperial, "英制 (mi, ft)"), (Units::Nautical, "海里 (nm)")] {
        if ui.selectable_label(units == v, name).clicked() {
            s.put(settings::K_UNITS, v.as_str()); *dirty = true;
        }
    }
}

fn page_style(ui: &mut egui::Ui, s: &mut Settings, dirty: &mut bool) {
    ui.heading("地图样式");
    ui.label("OsmAnd render.xml 样式:");
    let cur = s.get(settings::K_STYLE, "default");
    let dir = crate::map::style_engine::RenderStyle::builtin_dir();
    let mut names: Vec<String> = std::fs::read_dir(&dir).ok()
        .map(|rd| rd.flatten().filter_map(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            n.strip_suffix(".render.xml").map(|s| s.to_string())
        }).collect()).unwrap_or_default();
    names.sort();
    if names.is_empty() { names = vec!["default".into(), "LightRS".into(), "topo".into(), "mapnik".into()]; }
    for name in &names {
        if ui.selectable_label(cur == name.as_str(), name).clicked() {
            s.put(settings::K_STYLE, name);
            let path = dir.join(format!("{}.render.xml", name));
            match crate::map::render::load_style(&path) {
                Ok(_) => {}
                Err(e) => s.put("__style_error", &e),
            }
            *dirty = true;
        }
    }
    let err = s.get("__style_error", "");
    if !err.is_empty() {
        ui.colored_label(egui::Color32::RED, format!("加载失败: {}", err));
    }
}

fn page_voice(ui: &mut egui::Ui, s: &mut Settings, dirty: &mut bool) {
    ui.heading("语音播报");
    bool_setting(ui, s, "启用语音播报", "voice.enabled", true, dirty);
    bool_setting(ui, s, "限速告警语音", "voice.speed", true, dirty);
    bool_setting(ui, s, "转向告警语音", "voice.turn", true, dirty);
    ui.label("（TTS 引擎接入点 · 待实现）");
}

// ─── 工具 ────────────────────────────────────────────────────────────

fn bool_setting(ui: &mut egui::Ui, s: &mut Settings, label: &str, key: &str, def: bool, dirty: &mut bool) {
    let mut v = s.get_bool(key, def);
    if ui.checkbox(&mut v, label).changed() {
        s.put_bool(key, v); *dirty = true;
    }
}

// ─── 测试 ────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nav_back_from_list_closes() {
        let mut nav = NavState::List;
        assert!(nav.go_back(), "List 层 go_back 应返回 true（关闭窗口）");
    }

    #[test]
    fn nav_back_from_page_returns_list() {
        let mut nav = NavState::Page(SettingsPage::Map);
        assert!(!nav.go_back(), "Page 层 go_back 不应关闭窗口");
        assert_eq!(nav, NavState::List);
    }

    #[test]
    fn nav_two_backs_closes() {
        let mut nav = NavState::Page(SettingsPage::Route);
        assert!(!nav.go_back());
        assert!(nav.go_back());
    }

    #[test]
    fn all_pages_have_title() {
        for (page, _, name) in SettingsPage::all() {
            assert_eq!(page.title(), *name);
        }
    }
}
