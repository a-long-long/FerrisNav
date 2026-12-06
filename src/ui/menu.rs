// 主菜单：对齐 nav-desktop MainMenuFx.java 的 15 段结构
// 每次打开重建，从右侧菜单钮弹出。

use eframe::egui;
use crate::core::settings;
use crate::core::style;

/// 菜单动作（对齐 MainMenuFx 各项）
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    CloseMenu,
    Dashboard,
    LoadMapDir,
    Simulate,
    SystemGps,
    SerialGps,
    NmeaUdp,
    OrientationCycle,
    Vehicle(String),
    DayNight(String),
    TogglePoi,
    TogglePoiIcons,
    ToggleFavorite,
    TrackShow,
    TileSource(String),
    ToggleHillshade,
    ToggleContours,
    HillStrength(f64),
    HillZ(f64),
    ClearRoute,
    DownloadMap,
    ImportGpx,
    ReverseRoute,
    UseAltRoute(usize),
    AlongRoute(String),
    AvoidHere,
    ClearAvoid,
    TransitPlan,
    AddMarker,
    ClearMarkers,
    RecordParking,
    ClearParking,
    GotoCoordinate,
    CopyCoordinate,
    PickStart,
    PickVia,
    ClearVias,
    PickDestination,
    ComputeRoute,
    StartNavigation,
    StopNavigation,
    ToggleVoice,
    CycleGridMode,
    TestVoice,
    FavAddHere,
    FavList,
    FavExport,
    GpxImport,
    GpxSimulate,
    GpxClear,
    StartRecording,
    RoutePrefs,
    ViaDialog,
    AlarmDialog,
    StageDialog,
    RegionDialog,
    StyleDialog,
    SettingsDialog,
    MapPrefsDialog,
    FavAddDialog,
    FavGroupDialog,
    GpxInfo,
    SaveRouteGpx,
    MeasureMode(String),
    ExportPng,
    ExportTerrainPng,
    Help,
    About,
    Fullscreen,
    Quit,
    None,
}

/// 渲染主菜单 Area，返回被点击的动作。
/// anchor 为右侧菜单按钮的屏幕矩形。
pub fn show(
    ctx: &egui::Context,
    anchor: egui::Rect,
    settings: &settings::Settings,
    s: &MenuState,
    sources: &[crate::map::tiles::Source],
    alt_routes: &[(crate::route::astar::PlanProfile, crate::model::route::Route)],
    drawer: bool,
) -> Action {
    let mut action = Action::None;
    let width = if drawer { 300.0 } else { 268.0 };
    let (x, y) = if drawer {
        (0.0, 0.0)
    } else {
        (anchor.left() - width - 4.0, (anchor.top() - 380.0).max(4.0))
    };
    egui::Area::new(egui::Id::new("main_menu"))
        .order(egui::Order::Foreground)
        .fixed_pos(egui::pos2(x, y))
        .show(ctx, |ui| {
            style::card_frame(ui).show(ui, |ui| {
                ui.set_width(width - 16.0);
                ui.set_max_height(ctx.screen_rect().height() - 16.0);
                if drawer {
                    ui.horizontal(|ui| {
                        ui.heading("FerrisNav");
                        if ui.button("×").clicked() { action = Action::CloseMenu; }
                    });
                    // 配置文件头部（对齐 OsmAnd 抽屉顶部 appMode 切换行）
                    let cur = settings.get(settings::K_VEHICLE, "car");
                    ui.label(egui::RichText::new("配置文件").small().weak());
                    ui.horizontal_wrapped(|ui| {
                        for (v, name) in [
                            ("car", "汽车"), ("bicycle", "自行车"), ("pedestrian", "步行"),
                            ("truck", "卡车"), ("boat", "船"), ("public_transport", "公交"),
                        ] {
                            let accent = crate::ui::theme::Accent::from_vehicle(v);
                            let selected = cur == v;
                            let color = if selected { accent.light() } else { egui::Color32::GRAY };
                            let b = ui.add(egui::Button::new(egui::RichText::new(name).color(color))
                                .small().min_size(egui::vec2(72.0, 26.0)));
                            if b.clicked() { action = Action::Vehicle(v.into()); }
                        }
                    });
                    ui.separator();
                }
                egui::ScrollArea::vertical().show(ui, |ui| {
                    menu_section(ui, "主页", |ui| {
                        if ui.button("仪表板").clicked() { action = Action::Dashboard; }
                    });
                    // 快捷操作（对齐 OsmAnd QuickActionsWidget 轮盘常用项）
                    menu_section(ui, "快捷操作", |ui| {
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("导航").clicked() { action = Action::ViaDialog; }
                            if ui.button("收藏").clicked() { action = Action::FavAddHere; }
                            if ui.button("测量").clicked() { action = Action::MeasureMode("distance".into()); }
                            if ui.button("定位").clicked() { action = Action::Simulate; }
                        });
                    });
                    // 1. 定位来源
                    menu_section(ui, "定位来源", |ui| {
                        if ui.button("加载地图目录…").clicked() { action = Action::LoadMapDir; }
                        if ui.button("模拟定位（沿路线）").clicked() { action = Action::Simulate; }
                        if ui.button("系统定位 (Windows)").clicked() { action = Action::SystemGps; }
                        if ui.button("串口/蓝牙 GPS (SPP)…").clicked() { action = Action::SerialGps; }
                        if ui.button("NMEA over UDP…").clicked() { action = Action::NmeaUdp; }
                        if ui.button(format!("地图朝向：{}", s.orientation)).clicked() { action = Action::OrientationCycle; }
                    });
                    // 2. 出行方式
                    menu_section(ui, "出行方式", |ui| {
                        for v in ["car", "truck", "bicycle", "pedestrian", "public_transport"] {
                            let name = vehicle_name(v);
                            let selected = settings.get(settings::K_VEHICLE, "car") == v;
                            if ui.selectable_label(selected, name).clicked() { action = Action::Vehicle(v.into()); }
                        }
                    });
                    // 3. 昼夜模式
                    menu_section(ui, "昼夜模式", |ui| {
                        for (id, name) in [("auto", "自动（日出日落）"), ("day", "白天"), ("night", "夜间")] {
                            let selected = settings.get(settings::K_DAYNIGHT, "auto") == id;
                            if ui.selectable_label(selected, name).clicked() { action = Action::DayNight(id.into()); }
                        }
                    });
                    // 4. 图层
                    menu_section(ui, "图层", |ui| {
                        toggle(ui, "地点标注 (POI 点)", settings, settings::K_SHOW_POI, false, &mut action, Action::TogglePoi);
                        toggle(ui, "POI 用官方图标", settings, settings::K_POI_ICONS, true, &mut action, Action::TogglePoiIcons);
                        toggle(ui, "在地图上显示收藏", settings, settings::K_FAV_SHOW, false, &mut action, Action::ToggleFavorite);
                        toggle(ui, "显示轨迹", settings, settings::K_GPX_SHOW, false, &mut action, Action::TrackShow);
                        toggle(ui, "天气图层（在线）", settings, settings::K_WEATHER, false, &mut action, Action::None);
                        ui.separator();
                        ui.label("在线瓦片源");
                        let cur = settings.get(settings::K_TILE, "");
                        if ui.selectable_label(cur.is_empty(), "关闭（纯离线）").clicked() {
                            action = Action::TileSource(String::new());
                        }
                        for src in sources {
                            if ui.selectable_label(cur == src.id, &src.name).clicked() {
                                action = Action::TileSource(src.id.clone());
                            }
                        }
                        if ui.button("POI 显示类别…").clicked() { action = Action::MapPrefsDialog; }
                        if ui.button("地图源…").clicked() { action = Action::MapPrefsDialog; }
                        if ui.button("清除路线").clicked() { action = Action::ClearRoute; }
                        if ui.button("把中心加入地图标记").clicked() { action = Action::AddMarker; }
                        if ui.button("清空地图标记").clicked() { action = Action::ClearMarkers; }
                        if ui.button("记录停车点（中心）").clicked() { action = Action::RecordParking; }
                        if ui.button("清除停车点").clicked() { action = Action::ClearParking; }
                    });
                    // 5. 收藏
                    menu_section(ui, "收藏", |ui| {
                        if ui.button("把地图中心加入收藏…").clicked() { action = Action::FavAddHere; }
                        if ui.button("收藏列表 / 分组管理…").clicked() { action = Action::FavList; }
                        if ui.button("新建分组…").clicked() { action = Action::FavGroupDialog; }
                        if ui.button("导入收藏 (GPX)…").clicked() { action = Action::ImportGpx; }
                        if ui.button("导出收藏 (GPX)…").clicked() { action = Action::FavExport; }
                    });
                    // 6. 轨迹项
                    menu_section(ui, "轨迹", |ui| {
                        if ui.button("导入 GPX 轨迹…").clicked() { action = Action::GpxImport; }
                        if ui.button("沿轨迹精确回放定位").clicked() { action = Action::GpxSimulate; }
                        if ui.button("清除 GPX 轨迹").clicked() { action = Action::GpxClear; }
                        if ui.button("轨迹信息…").clicked() { action = Action::GpxInfo; }
                        if ui.button("开始/停止记录轨迹").clicked() { action = Action::StartRecording; }
                        if ui.button("轨迹配色（单色/速度/海拔）").clicked() { action = Action::None; }
                        if ui.button("下载地图…").clicked() { action = Action::DownloadMap; }
                    });
                    // 7. 路线参数/POI/录制
                    menu_section(ui, "路线 / POI", |ui| {
                        if ui.button("选择起点（地图点击）").clicked() { action = Action::PickStart; }
                        if ui.button("选择终点（地图点击）").clicked() { action = Action::PickDestination; }
                        if ui.button("计算路线").clicked() { action = Action::ComputeRoute; }
                        for (i, (p, r)) in alt_routes.iter().enumerate() {
                            if ui.button(format!("方案{}：{} · {:.1}km", i + 2, p.label(), r.total_distance / 1000.0)).clicked() {
                                action = Action::UseAltRoute(i);
                            }
                        }
                        if ui.button("开始导航").clicked() { action = Action::StartNavigation; }
                        if ui.button("停止导航").clicked() { action = Action::StopNavigation; }
                        if ui.button("路线参数…").clicked() { action = Action::RoutePrefs; }
                        if ui.button("反向路线").clicked() { action = Action::ReverseRoute; }
                        if ui.button("避让地图中心附近道路").clicked() { action = Action::AvoidHere; }
                        if ui.button("清空避让").clicked() { action = Action::ClearAvoid; }
                        if ui.button("公交/地铁行程规划").clicked() { action = Action::TransitPlan; }
                        if ui.button("添加途经点").clicked() { action = Action::PickVia; }
                        if ui.button("清空途经点").clicked() { action = Action::ClearVias; }
                        if ui.button("途经点列表…").clicked() { action = Action::ViaDialog; }
                        if ui.button("告警提示…").clicked() { action = Action::AlarmDialog; }
                        if ui.button("POI 分类…").clicked() { action = Action::MapPrefsDialog; }
                        for (cat, name) in [("fuel", "加油站"), ("charging_station", "充电站"),
                                            ("restaurant", "餐饮"), ("parking", "停车场")] {
                            if ui.button(format!("沿路线找{}", name)).clicked() {
                                action = Action::AlongRoute(cat.into());
                            }
                        }
                        if ui.button("开始/停止记录轨迹").clicked() { action = Action::StartRecording; }
                        if ui.button("轨迹信息…").clicked() { action = Action::GpxInfo; }
                    });
                    // 8. 导出/避让
                    menu_section(ui, "导出 / 避让", |ui| {
                        if ui.button("导出路线为 GPX…").clicked() { action = Action::SaveRouteGpx; }
                        if ui.button("避让道路…").clicked() { action = Action::None; }
                        if ui.button("地图样式…").clicked() { action = Action::StyleDialog; }
                        if ui.button("区域管理…").clicked() { action = Action::RegionDialog; }
                    });
                    // 9. 地形
                    menu_section(ui, "地形", |ui| {
                        toggle(ui, "地形阴影", settings, settings::K_HILLSHADE, false, &mut action, Action::ToggleHillshade);
                        toggle(ui, "等高线", settings, settings::K_CONTOURS, false, &mut action, Action::ToggleContours);
                        let mut strength = settings.get_f64(settings::K_HILL_STRENGTH, 1.0) as f32;
                        if ui.add(egui::Slider::new(&mut strength, 0.2..=3.0).text("阴影强度")).changed() {
                            action = Action::HillStrength(strength as f64);
                        }
                        let mut zf = settings.get_f64(settings::K_HILL_Z, 1.0) as f32;
                        if ui.add(egui::Slider::new(&mut zf, 0.2..=4.0).text("高程夸张")).changed() {
                            action = Action::HillZ(zf as f64);
                        }
                        if ui.button("地形设置…").clicked() { action = Action::SettingsDialog; }
                    });
                    // 10. 3D
                    menu_section(ui, "3D", |ui| {
                        toggle(ui, "3D 地形视图", settings, settings::K_3D, false, &mut action, Action::None);
                        if ui.button("3D 视图设置…").clicked() { action = Action::SettingsDialog; }
                        if ui.button("导入 PBF/OSM 生成地图…").clicked() { action = Action::LoadMapDir; }
                    });
                    // 11. 坐标/测量
                    menu_section(ui, "坐标 / 测量", |ui| {
                        if ui.button("按坐标定位…").clicked() { action = Action::GotoCoordinate; }
                
                        if ui.button("复制当前中心坐标").clicked() { action = Action::CopyCoordinate; }
                        if ui.button("测量距离").clicked() { action = Action::MeasureMode("distance".into()); }
                        if ui.button("测量面积").clicked() { action = Action::MeasureMode("area".into()); }
                        if ui.button("结束测量").clicked() { action = Action::MeasureMode("off".into()); }
                        if ui.button("导出地图为 PNG…").clicked() { action = Action::ExportPng; }
                        if ui.button("导出地形高程图 PNG…").clicked() { action = Action::ExportTerrainPng; }
                    });
                    // 12. 设置/关于
                    menu_section(ui, "系统", |ui| {
                        if ui.button("全屏").clicked() { action = Action::Fullscreen; }
                        if ui.button("设置… (Ctrl+,)").clicked() { action = Action::SettingsDialog; }
                        if ui.button("帮助").clicked() { action = Action::Help; }
                        if ui.button("关于").clicked() { action = Action::About; }
                    });
                    // 13. 语音
                    menu_section(ui, "坐标网格", |ui| {
                        if ui.button("切换坐标网格模式").clicked() {
                            action = Action::CycleGridMode;
                        }
                        ui.label(format!("当前: {}", settings.get("grid.mode", "wgs84")));
                    });
                    menu_section(ui, "语音播报", |ui| {
                        toggle(ui, "语音播报", settings, "voice", true, &mut action, Action::ToggleVoice);
                        if ui.button("测试播报（前方道路）").clicked() { action = Action::TestVoice; }
                        ui.label(format!("后端: {}", crate::voice::tts::detect_backend().name()));
                    });
                    ui.separator();
                    if ui.button("退出 (Esc)").clicked() { action = Action::Quit; }
                });
            });
        });
    action
}

fn menu_section(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.collapsing(title, |ui| { add(ui); });
}

fn toggle(
    ui: &mut egui::Ui, label: &str, settings: &settings::Settings, key: &str,
    def: bool, action: &mut Action, on_action: Action,
) {
    let mut v = settings.get_bool(key, def);
    if ui.checkbox(&mut v, label).clicked() {
        // 真正的写入由 App 统一处理（这里只读展示状态）
        *action = on_action;
    }
}

pub fn vehicle_name(id: &str) -> &'static str {
    match id {
        "truck" => "卡车", "bicycle" => "自行车", "pedestrian" => "步行",
        "public_transport" => "公共交通", _ => "汽车",
    }
}

#[derive(Clone, Debug, Default)]
pub struct MenuState { pub orientation: String }
