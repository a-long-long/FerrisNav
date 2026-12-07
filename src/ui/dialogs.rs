// 对话框集：对齐 nav-desktop ui/fx/*DialogFx.java
// 统一由 App 管理开关状态，这里只负责绘制。

use eframe::egui;
use crate::core::settings::{self, Settings};
use crate::core::units::Units;
use crate::ui::menu::vehicle_name;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dialog {
    Settings,
    MapPrefs,
    RoutePrefs,
    Style,
    Region,
    FavAdd,
    FavGroup,
    ViaDialog,
    Alarm,
    Help,
    About,
    Input { title: String, prompt: String, key: String },
    Message { title: String, body: String },
}

/// 渲染当前对话框，返回 (关闭?, 设置需保存?)
pub fn show(
    ctx: &egui::Context,
    dialog: &mut Option<Dialog>,
    settings: &mut Settings,
) -> bool {
    let mut dirty = false;
    let d = match dialog.as_ref() {
        Some(d) => d.clone(),
        None => return false,
    };
    let title = match &d {
        Dialog::Settings => "设置",
        Dialog::MapPrefs => "地图源 / POI 显示类别",
        Dialog::RoutePrefs => "路线参数（车型）",
        Dialog::Style => "地图样式",
        Dialog::Region => "区域管理",
        Dialog::FavAdd => "加入收藏",
        Dialog::FavGroup => "收藏分组",
        Dialog::ViaDialog => "途经点",
        Dialog::Alarm => "告警提示",
        Dialog::Help => "帮助（快捷键）",
        Dialog::About => "关于 FerrisNav",
        Dialog::Input { title, .. } => title,
        Dialog::Message { title, .. } => title,
    };
    let mut close = false;
    let _win = egui::Window::new(title)
        .collapsible(false)
        .resizable(true)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.set_min_width(400.0);
            ui.set_max_width(560.0);
            match &d {
                // Dialog::Settings 已迁移到 ui::settings.rs（多子页导航），App 层拦截
                Dialog::Settings => {
                    ui.label("（设置已迁移到多子页导航）");
                }
                Dialog::RoutePrefs => route_prefs(ui, settings, &mut dirty),
                Dialog::MapPrefs => map_prefs(ui, settings, &mut dirty),
                Dialog::Style => style_dialog(ui, settings, &mut dirty),
                Dialog::Help => help(ui),
                Dialog::About => about(ui),
                Dialog::ViaDialog => via_dialog(ui),
                Dialog::Alarm => alarm_dialog(ui, settings, &mut dirty),
                Dialog::Message { body, .. } => { ui.label(body); }
                Dialog::Input { prompt, key, .. } => {
                    ui.label(prompt);
                    let mut v = settings.get(key, "");
                    if ui.text_edit_singleline(&mut v).lost_focus() {
                        settings.put(key, &v);
                        dirty = true;
                    }
                }
                Dialog::FavAdd => fav_add(ui, settings),
                Dialog::FavGroup | Dialog::Region => {
                    ui.label("（本模块待接入数据层）");
                }
            }
            ui.separator();
            if ui.button("关闭").clicked() { close = true; }
        });
    // ESC 关闭
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) { close = true; }
    if close { *dialog = None; }
    dirty
}

fn settings_tab(ui: &mut egui::Ui, s: &mut Settings, dirty: &mut bool) {
    {
        ui.collapsing("常规", |ui| {
            let units = Units::from_str(&s.get(settings::K_UNITS, "METRIC"));
            let mut u = units;
            ui.horizontal(|ui| {
                ui.label("单位制:");
                for (v, name) in [(Units::Metric, "公制"), (Units::Imperial, "英制"), (Units::Nautical, "海里")] {
                    if ui.selectable_label(u == v, name).clicked() { u = v; s.put(settings::K_UNITS, v.as_str()); *dirty = true; }
                }
            });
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
                if ui.selectable_label(cur == "zh", "中文").clicked() { s.put(settings::K_MAPLANG, "zh"); *dirty = true; }
                if ui.selectable_label(cur == "local", "本地语言").clicked() { s.put(settings::K_MAPLANG, "local"); *dirty = true; }
            });
            ui.horizontal(|ui| {
                ui.label("坐标格式:");
                let mut f = s.get_int(settings::K_COORD_FORMAT, 0);
                if ui.add(egui::Slider::new(&mut f, 0..=3).text("")).changed() { s.put_int(settings::K_COORD_FORMAT, f); *dirty = true; }
            });
            ui.separator();
            ui.label("快捷键:");
            ui.monospace("Ctrl+, 设置   Ctrl+F 搜索   Ctrl+B 朝向   Esc 退出");
            ui.monospace("方向键 平移   +/- 缩放   Shift+方向 加速");
        });
        ui.collapsing("地形", |ui| {
            bool_setting(ui, s, "等高线高程标注", settings::K_CONTOUR_LABELS, false, dirty);
            let mut strength = s.get_int(settings::K_HILL_STRENGTH, 50);
            if ui.add(egui::Slider::new(&mut strength, 0..=100).text("阴影强度")).changed() {
                s.put_int(settings::K_HILL_STRENGTH, strength); *dirty = true;
            }
            let mut z = s.get_f64(settings::K_HILL_Z, 1.0);
            if ui.add(egui::Slider::new(&mut z, 0.1..=5.0).text("垂直放大")).changed() {
                s.put_f64(settings::K_HILL_Z, z); *dirty = true;
            }
            let terrain_dir = crate::map::tiles::cache_root().join("terrain");
            let cached = crate::map::tiles::count_cache_files(&terrain_dir);
            ui.label(format!("高程缓存：{} 个文件（~/.navdesktop/terrain）", cached));
            if ui.button("清除高程缓存").clicked() {
                let removed = crate::map::tiles::clear_terrain_cache();
                ui.label(format!("已清除 {} 个文件", removed));
            }
        });
        ui.collapsing("3D视图", |ui| {
            bool_setting(ui, s, "3D 地形视图", settings::K_3D, false, dirty);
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
        });
    }
}

fn bool_setting(ui: &mut egui::Ui, s: &mut Settings, label: &str, key: &str, def: bool, dirty: &mut bool) {
    let mut v = s.get_bool(key, def);
    if ui.checkbox(&mut v, label).changed() {
        s.put_bool(key, v); *dirty = true;
    }
}

fn route_prefs(ui: &mut egui::Ui, s: &mut Settings, dirty: &mut bool) {
    ui.label("出行方式:");
    let cur = s.get(settings::K_VEHICLE, "car");
    for v in ["car", "truck", "bicycle", "pedestrian", "public_transport"] {
        if ui.selectable_label(cur == v, vehicle_name(v)).clicked() {
            s.put(settings::K_VEHICLE, v); *dirty = true;
        }
    }
    ui.separator();
    bool_setting(ui, s, "导航时自动缩放", settings::K_AUTOSCALE, true, dirty);
    bool_setting(ui, s, "在线路由兜底 (OSRM)", "route.osrm", false, dirty);
    ui.separator();
    ui.label("（路线参数 routing.xml 待接入）");
}

fn map_prefs(ui: &mut egui::Ui, s: &mut Settings, dirty: &mut bool) {
    ui.label("当前地图源:");
    let cur = s.get(settings::K_TILE, "");
    if ui.selectable_label(cur.is_empty(), "矢量地图（内置）").clicked() { s.put(settings::K_TILE, ""); *dirty = true; }
    let tile_dir = crate::map::tiles::cache_root().join("tiles");
    let cached = crate::map::tiles::count_cache_files(&tile_dir);
    ui.label(format!("瓦片缓存：{} 个文件（~/.navdesktop/tiles）", cached));
    ui.horizontal(|ui| {
        if ui.button("添加 XYZ…").clicked() { s.put("__xyz_prompt", "1"); *dirty = true; }
        if ui.button("打开 MBTiles…").clicked() { s.put("__mbtiles_prompt", "1"); *dirty = true; }
        if ui.button("清除缓存").clicked() {
            let removed = crate::map::tiles::clear_tile_cache();
            ui.label(format!("已清除 {}", removed));
        }
    });
    ui.separator();
    ui.label("POI 显示类别:");
    ui.horizontal_wrapped(|ui| {
        for name in ["公厕", "停车", "加油", "餐饮", "银行", "公园", "酒店", "医院", "学校", "超市"] {
            if ui.button(name).clicked() {
                s.put("__poi_quick", name);
                *dirty = true;
            }
        }
    });
    bool_setting(ui, s, "统一搜索核心", settings::K_UISEARCH, true, dirty);
    bool_setting(ui, s, "在线地名搜索", settings::K_ONLINESEARCH, false, dirty);
}

fn style_dialog(ui: &mut egui::Ui, s: &mut Settings, dirty: &mut bool) {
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
    if !err.is_empty() { ui.colored_label(egui::Color32::RED, format!("加载失败: {}", err)); }
}

fn alarm_dialog(ui: &mut egui::Ui, s: &mut Settings, dirty: &mut bool) {
    ui.label("告警类别:");
    for (key, name) in [
        ("speed_limit", "限速"), ("speed_camera", "摄像头"), ("railway", "铁路道口"),
        ("tunnel", "隧道"), ("bump", "减速带"), ("crossing", "人行横道"),
    ] {
        let k = format!("{}{}", settings::K_ALARM, key);
        bool_setting(ui, s, name, &k, true, dirty);
    }
}

fn via_dialog(ui: &mut egui::Ui) {
    ui.label("途经点列表（待接入路线数据）");
    ui.horizontal(|ui| { let _ = ui.button("删除选中"); let _ = ui.button("清空"); });
}

fn fav_add(ui: &mut egui::Ui, s: &mut Settings) {
    let mut name = s.get("__fav_name", "");
    let mut desc = s.get("__fav_desc", "");
    let mut group = s.get("__fav_group", "默认");
    ui.horizontal(|ui| { ui.label("名称:"); ui.text_edit_singleline(&mut name); });
    ui.horizontal(|ui| { ui.label("备注:"); ui.text_edit_singleline(&mut desc); });
    ui.horizontal(|ui| { ui.label("分组:"); ui.text_edit_singleline(&mut group); });
    ui.label("保存位置：当前地图中心（可在地图上先定位目标）");
    s.put("__fav_name", &name);
    s.put("__fav_desc", &desc);
    s.put("__fav_group", &group);
    ui.horizontal(|ui| {
        if ui.button("取消").clicked() { s.put("__fav_cancel", "1"); }
        if ui.button("保存").clicked() && !name.trim().is_empty() { s.put("__fav_save", "1"); }
    });
}

fn help(ui: &mut egui::Ui) {
    ui.monospace("Ctrl+,     打开设置");
    ui.monospace("Ctrl+F     打开搜索栏");
    ui.monospace("Ctrl+B     地图朝向循环");
    ui.monospace("Ctrl+Shift+D / A / Z / Enter / R   测量距离/面积/撤销/结束/结果");
    ui.monospace("Ctrl+Shift+E  导出地图 PNG");
    ui.monospace("Esc        退出 / 关闭对话框");
    ui.monospace("方向键      平移地图（Shift 加速）");
    ui.monospace("+ / -       缩放地图");
}

fn about(ui: &mut egui::Ui) {
    ui.heading("FerrisNav");
    ui.label("Rust 离线车载导航");
    ui.label("PBF 地图 + NMEA GPS + A* 路由 + TTS 语音");
    ui.label("本版本为 nav-desktop (Java) 的 Rust 移植。");
    ui.label("版本 0.1.0");
}
