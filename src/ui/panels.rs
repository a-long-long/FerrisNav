// 面板组件：地图画布 / 导航横幅 / 导航底栏 / GPS 天顶图 / 信息卡片

use crate::core::style;
use crate::core::units::Units;
use crate::gps::GpsInfo;
use crate::model::proj::Proj;
use eframe::egui::{Color32, Pos2, Rect, Stroke};

/// 在线图层显示参数（由设置面板填入）
pub struct LayerStyle {
    pub source: String,        // 空串 = 不显示在线瓦片
    pub show_hillshade: bool,
    pub show_contours: bool,
    pub strength: f64,
    pub zf: f64,
    pub enabled_3d: bool,      // 3D 地形透视视图
    pub pitch: f64,            // 俯仰角（度）
    pub yaw: f64,              // 旋转角（度）
    pub exag: f64,             // 高程夸张系数
    pub wireframe: bool,       // 网格线框
    pub texture_3d: bool,      // 3D 地表贴 2D 底图纹理
}

impl Default for LayerStyle {
    fn default() -> Self {
        Self {
            source: String::new(), show_hillshade: false, show_contours: false,
            strength: 1.0, zf: 1.0,
            enabled_3d: false, pitch: 45.0, yaw: 0.0, exag: 1.0, wireframe: false, texture_3d: true,
        }
    }
}

/// 全屏地图画布（对齐 nav-desktop MapView；PBF 渲染尚未接入，先画网格 + 定位点）
pub fn map_canvas(
    ui: &mut egui::Ui, gps: &GpsInfo,
    view_lat: f64, view_lon: f64, zoom: f64, follow: bool,
    measure: &Option<String>,
    measure_points: &[(f64, f64)],
    obf_objects: &[crate::map::obf::MapObject],
    obf_rules: &[crate::map::obf::EncodingRule],
    route_from: &Option<(f64, f64)>,
    route_to: &Option<(f64, f64)>,
    vias: &[(f64, f64)],
    route: &Option<crate::model::route::Route>,
    poi_results: &[crate::map::obf_poi::Poi],
    selected_poi: &Option<crate::map::obf_poi::Poi>,
    favorites: &crate::data::favorites::Favorites,
    gpx_points: &[crate::data::gpx::GpxPoint],
    track_rec: &crate::data::gpx::TrackRecorder,
    show_fav: bool,
    show_gpx: bool,
    show_grid: bool,
    grid_mode: &str,
    night: bool,
    layers: &mut crate::map::LayerRenderer,
    layer_style: &LayerStyle,
    markers: &[crate::data::markers::MapMarker],
    parking: &[crate::data::parking::ParkingSpot],
) {
    let rect = ui.max_rect();
    let painter = ui.painter();

    // 底色：昼夜
    let bg = if night { Color32::from_rgb(0x1E, 0x22, 0x28) }
             else { Color32::from_rgb(0xF2, 0xEF, 0xE8) };
    painter.rect_filled(rect, 0.0, bg);

    // 在线图层（叠在底色之上、矢量数据之下，对齐 nav-desktop TileLayer/TerrainLayer 层级）
    if layer_style.enabled_3d {
        layers.paint_terrain_3d(
            ui.ctx(), painter, rect, &layer_style.source, view_lat, view_lon, zoom,
            layer_style.pitch, layer_style.yaw, layer_style.exag, layer_style.wireframe, layer_style.texture_3d);
    } else {
        if !layer_style.source.is_empty() {
            layers.paint_tiles(ui.ctx(), painter, rect, &layer_style.source, view_lat, view_lon, zoom);
        }
        layers.paint_terrain(ui.ctx(), painter, rect, view_lat, view_lon, zoom,
            layer_style.show_hillshade, layer_style.show_contours, layer_style.strength, layer_style.zf);
    }

    let proj = Proj::new(view_lat, view_lon, zoom, 0.0, rect.width(), rect.height());
    let cam = crate::map::perspective::Perspective::new_yaw(
        rect.center().x as f64, rect.center().y as f64, rect.height() as f64,
        layer_style.pitch, layer_style.yaw, layer_style.exag, zoom, view_lat);
    // 所有覆盖层统一经此投影：2D 时恒等，3D 时按地形高程透视
    let mut map_point = |lat: f64, lon: f64| -> Pos2 {
        if !layer_style.enabled_3d {
            let p = proj.from_latlon(lat, lon);
            return pos2(p.0, p.1);
        }
        let (x, y) = cam.project_latlon_clamped(&proj, lat, lon, 0.0);
        pos2(x as f32, y as f32)
    };
    // 3D 注记贴地由独立函数完成（见 draw_label_3d），避免闭包间借用冲突

    // 经纬网格（可开关；3D 模式下地形网格线框已提供参照）
    if show_grid && !layer_style.enabled_3d {
        let step = grid_step(zoom);
        let lat_min = proj.lat_of(0.0, rect.height() as f64);
        let lat_max = proj.lat_of(0.0, 0.0);
        let lon_min = proj.lon_of(0.0, 0.0);
        let lon_max = proj.lon_of(rect.width() as f64, 0.0);
        let grid_color = if night { Color32::from_gray(60) } else { Color32::from_gray(215) };
        let mut lat = (lat_min / step).floor() * step;
        while lat <= lat_max {
            let p = proj.from_latlon(lat, view_lon);
            let y = p.1;
            if y >= rect.top() && y <= rect.bottom() {
                painter.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], Stroke::new(0.5_f32, grid_color));
            }
            lat += step;
        }
        let mut lon = (lon_min / step).floor() * step;
        while lon <= lon_max {
            let p = proj.from_latlon(view_lat, lon);
            let x = p.0;
            if x >= rect.left() && x <= rect.right() {
                painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], Stroke::new(0.5_f32, grid_color));
            }
            lon += step;
        }
    }

    // OBF 矢量地图（道路/建筑/水系）
    if !obf_objects.is_empty() {
        crate::map::render::paint_objects_with(painter, obf_objects, obf_rules, &mut map_point, rect, zoom);
    }

    // 路线（对齐 nav-desktop MapRouteLayer：深蓝底 + 亮蓝线）
    if let Some(r) = route {
        if r.points.len() >= 2 {
            let pts: Vec<Pos2> = r.points.iter()
                .map(|&(lat, lon)| map_point(lat, lon)).collect();
            painter.add(egui::Shape::line(pts.clone(), Stroke::new(9.0_f32, Color32::from_rgba_unmultiplied(20, 58, 92, 160))));
            painter.add(egui::Shape::line(pts, Stroke::new(5.0_f32, style::BLUE)));
        }
    }

    // GPX 轨迹（红色折线，对齐 nav-desktop FeatureTracks）
    if show_gpx && gpx_points.len() >= 2 {
        let pts: Vec<Pos2> = gpx_points.iter()
            .map(|p| map_point(p.lat, p.lon)).collect();
        painter.add(egui::Shape::line(pts, Stroke::new(3.0_f32, Color32::from_rgb(0xD3, 0x2F, 0x2F))));
    }
    // 实时记录轨迹（红色粗线）
    if track_rec.is_on() && track_rec.points.len() >= 2 {
        let pts: Vec<Pos2> = track_rec.points.iter()
            .map(|p| map_point(p.lat, p.lon)).collect();
        painter.add(egui::Shape::line(pts, Stroke::new(4.0_f32, Color32::from_rgb(0xE4, 0x57, 0x2E))));
    }

    // 收藏标记（五角星，对齐 nav-desktop FeatureDeco）
    if show_fav {
        for e in &favorites.entries {
            if !favorites.group_visible(&e.group) { continue; }
            let p = map_point(e.lat, e.lon);
            let x = p.x; let y = p.y;
            if x < rect.left() || x > rect.right() || y < rect.top() || y > rect.bottom() { continue; }
            let c = Color32::from_rgb((favorites.color_of(e) >> 16) as u8, (favorites.color_of(e) >> 8) as u8, favorites.color_of(e) as u8);
            // 五角星：白底 + 分组色（简化为圆点+星形文字）
            painter.circle_filled(pos2(x, y), 6.0, Color32::WHITE);
            painter.text(pos2(x, y), egui::Align2::CENTER_CENTER, "★",
                         egui::FontId::proportional(12.0), c);
            if zoom >= 15.0 && !e.name.is_empty() {
                if layer_style.enabled_3d {
                    draw_label_3d(painter, &mut layers.terrain, &layers.depth, &proj, &cam, rect, zoom,
                        e.lat, e.lon, &e.name, 10.0, style::NAV, egui::Align2::CENTER_BOTTOM);
                } else {
                    painter.text(pos2(x, y - 10.0), egui::Align2::CENTER_BOTTOM, &e.name,
                                 egui::FontId::proportional(10.0), style::NAV);
                }
            }
        }
    }

    // POI 搜索结果标记（对齐 nav-desktop FeaturePois）
    for poi in poi_results {
        let p = map_point(poi.lat, poi.lon);
        let x = p.x; let y = p.y;
        if x < rect.left() || x > rect.right() || y < rect.top() || y > rect.bottom() { continue; }
        let is_sel = selected_poi.as_ref().map(|s| s.id == poi.id).unwrap_or(false);
        let color = if is_sel { style::ACCENT } else { Color32::from_rgb(0x8B, 0x4A, 0x8B) };
        // 官方 SVG 图标：优先 (tag,value) → poi_types.xml 权威映射，失败回退类别名，再回退圆点
        let mut icon_drawn = false;
        if let Ok(mut cache) = crate::map::svg_icons::icons().lock() {
            let size = if is_sel { 28 } else { 22 };
            let mut key = cache.icon_key(&poi.category, &poi.subcategory);
            if key.is_none() && !poi.subcategory.is_empty() {
                key = cache.icon_key("amenity", &poi.subcategory)
                    .or_else(|| cache.icon_key("shop", &poi.subcategory));
            }
            if key.is_none() { key = Some(poi.subcategory.clone()); }
            let tex = key.as_deref().and_then(|k| cache.texture(ui.ctx(), k, size))
                .or_else(|| cache.texture(ui.ctx(), &poi.category, size));
            if let Some(tex) = tex {
                let s = size as f32;
                painter.image(tex, egui::Rect::from_center_size(pos2(x, y), egui::vec2(s, s)),
                              egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                              Color32::WHITE);
                icon_drawn = true;
            }
        }
        if !icon_drawn {
            painter.circle_filled(pos2(x, y), if is_sel { 8.0 } else { 5.0 }, color);
            painter.circle_stroke(pos2(x, y), if is_sel { 11.0 } else { 7.0 }, Stroke::new(1.5_f32, Color32::WHITE));
        }
        if is_sel && !poi.display_name().is_empty() {
            if layer_style.enabled_3d {
                draw_label_3d(painter, &mut layers.terrain, &layers.depth, &proj, &cam, rect, zoom,
                    poi.lat, poi.lon, poi.display_name(), 12.0, style::NAV, egui::Align2::CENTER_BOTTOM);
            } else {
                painter.text(pos2(x, y - 14.0), egui::Align2::CENTER_BOTTOM,
                             poi.display_name(), egui::FontId::proportional(12.0), style::NAV);
            }
        }
    }

    // 地图标记（橙色菱形 + 名称）
    for m in markers {
        let p = map_point(m.lat, m.lon);
        if !rect.contains(p) { continue; }
        let size = 7.0;
        painter.add(egui::Shape::convex_polygon(vec![
            pos2(p.x, p.y - size), pos2(p.x + size, p.y),
            pos2(p.x, p.y + size), pos2(p.x - size, p.y),
        ], Color32::from_rgb(0xE6, 0x7E, 0x22), Stroke::new(1.0_f32, Color32::WHITE)));
        painter.text(pos2(p.x, p.y - 11.0), egui::Align2::CENTER_BOTTOM,
                     &m.name, egui::FontId::proportional(11.0), style::NAV);
    }

    // 停车点（蓝底 P 泪滴 + 已停时长）
    for spot in parking {
        let p = map_point(spot.lat, spot.lon);
        if !rect.contains(p) { continue; }
        painter.circle_filled(pos2(p.x, p.y), 9.0, Color32::from_rgb(0x2E, 0x6D, 0xB4));
        painter.circle_stroke(pos2(p.x, p.y), 9.0, Stroke::new(1.5_f32, Color32::WHITE));
        painter.text(pos2(p.x, p.y), egui::Align2::CENTER_CENTER, "P",
                     egui::FontId::proportional(11.0), Color32::WHITE);
        let mins = crate::data::parking::Parking::minutes(spot);
        painter.text(pos2(p.x, p.y + 14.0), egui::Align2::CENTER_TOP,
                     format!("停 {} 分钟", mins), egui::FontId::proportional(10.0), style::NAV);
    }

    // 途经点标记
    for (lat, lon) in vias {
        let p = map_point(*lat, *lon);
        painter.circle_filled(p, 6.0, Color32::from_rgb(0xE6, 0x8A, 0x20));
        painter.text(pos2(p.x, p.y - 13.0), egui::Align2::CENTER_BOTTOM, "途",
                     egui::FontId::proportional(11.0), Color32::WHITE);
    }

    // 起终点标记
    if let Some((lat, lon)) = route_from {
        let p = map_point(*lat, *lon);
        painter.circle_filled(p, 7.0, Color32::from_rgb(0x2E, 0x7D, 0x32));
        painter.text(pos2(p.x, p.y - 14.0), egui::Align2::CENTER_BOTTOM, "起",
                     egui::FontId::proportional(12.0), Color32::WHITE);
    }
    if let Some((lat, lon)) = route_to {
        let p = map_point(*lat, *lon);
        painter.circle_filled(p, 7.0, Color32::from_rgb(0xD3, 0x2F, 0x2F));
        painter.text(pos2(p.x, p.y - 14.0), egui::Align2::CENTER_BOTTOM, "终",
                     egui::FontId::proportional(12.0), Color32::WHITE);
    }

    // 定位点
    if gps.fix_valid && gps.latitude != 0.0 {
        let c = map_point(gps.latitude, gps.longitude);
        painter.circle_filled(c, 7.0, style::BLUE);
        painter.circle_stroke(c, 12.0, Stroke::new(2.0_f32, Color32::WHITE));
        // 航向箭头
        let heading = gps.track_deg.to_radians();
        let tip = Pos2::new(c.x + 18.0 * heading.sin() as f32, c.y - 18.0 * heading.cos() as f32);
        painter.line_segment([c, tip], Stroke::new(2.5_f32, style::ACCENT));
    }

    // 中心十字（未跟随时）
    if !follow {
        let c = rect.center();
        painter.line_segment([pos2(c.x - 8.0, c.y), pos2(c.x + 8.0, c.y)], Stroke::new(1.0_f32, Color32::GRAY));
        painter.line_segment([pos2(c.x, c.y - 8.0), pos2(c.x, c.y + 8.0)], Stroke::new(1.0_f32, Color32::GRAY));
    }

    // 测量模式提示
    if let Some(m) = measure {
        if !measure_points.is_empty() {
            let mut pts: Vec<Pos2> = measure_points.iter()
                .map(|&(lat, lon)| map_point(lat, lon))
                .collect();
            if m == "area" && pts.len() >= 3 { pts.push(pts[0]); }
            painter.add(egui::Shape::line(pts.clone(), Stroke::new(2.0_f32, style::ACCENT)));
            for &p in &pts { painter.circle_filled(p, 4.0, style::ACCENT); }
            let result = if m == "area" && measure_points.len() >= 3 {
                format!("面积 {:.3} km²", crate::map::measure::polygon_area(measure_points) / 1e6)
            } else {
                let d = crate::map::measure::path_distance(measure_points);
                if d >= 1000.0 { format!("距离 {:.2} km", d / 1000.0) }
                else { format!("距离 {:.0} m", d) }
            };
            if let Some(last) = pts.last() {
                painter.text(*last + egui::vec2(10.0, -10.0), egui::Align2::LEFT_BOTTOM,
                             result, egui::FontId::proportional(14.0), style::ACCENT);
            }
        }
        painter.text(rect.center(), egui::Align2::CENTER_TOP,
                     format!("测量模式: {}（点击落点，重新选择模式即清空）", m),
                     egui::FontId::proportional(14.0), style::ACCENT);
    }

    // 状态栏（坐标按当前网格模式显示）
    let coord = crate::core::grid::format_label(view_lat, view_lon,
        crate::core::grid::GridMode::from_str(grid_mode));
    let status = if !obf_objects.is_empty() {
        format!("OBF · {} 要素 · {} · z{:.1}", obf_objects.len(), coord, zoom)
    } else {
        format!("未加载地图 · {} · z{:.1} — 从菜单「加载 OBF 地图」", coord, zoom)
    };
    painter.text(
        pos2(rect.center().x, rect.bottom() - 20.0), egui::Align2::CENTER_CENTER,
        status, egui::FontId::proportional(11.0), Color32::from_gray(100),
    );
}

fn pos2(x: f32, y: f32) -> Pos2 { Pos2::new(x, y) }

/// 3D 注记逐字贴地：每个字符按自身地理偏移采样高程并透视投影，
/// 相机方向采样点若明显高于锚点则视为被地形遮挡而跳过整条注记。
#[allow(clippy::too_many_arguments)]
fn draw_label_3d(
    painter: &egui::Painter, terrain: &mut crate::map::terrain::Terrain,
    depth: &crate::map::depth::DepthBuffer,
    proj: &Proj, cam: &crate::map::perspective::Perspective,
    rect: egui::Rect, zoom: f64,
    lat: f64, lon: f64, text: &str, font_size: f32, color: Color32, align: egui::Align2,
) {
    if text.is_empty() { return; }
    // 像素级深度遮挡：锚点深度若大于该像素的地形深度，说明被前方地形挡住
    let h0 = terrain.height_at_cached(lat, lon, zoom).unwrap_or(0.0) as f64;
    let anchor_d = cam.depth_latlon(proj, lat, lon, h0);
    let (ax, ay) = cam.project_latlon_clamped(proj, lat, lon, h0);
    if depth.occluded(ax as f32 - rect.left(), ay as f32 - rect.top(), anchor_d) { return; }
    let mut project = |la: f64, lo: f64| -> egui::Pos2 {
        let h = terrain.height_at_cached(la, lo, zoom).unwrap_or(0.0) as f64;
        let (x, y) = cam.project_latlon_clamped(proj, la, lo, h);
        pos2(x as f32, y as f32)
    };
    let anchor = project(lat, lon);
    let scale = (anchor.y - rect.top()) / rect.height().max(1.0) as f32;
    let fs = (font_size * (0.7 + scale * 0.6)).clamp(8.0, 20.0);
    let f = egui::FontId::proportional(fs);
    let char_w = fs * 0.95;
    let chars: Vec<char> = text.chars().collect();
    let total_w = char_w * chars.len() as f32;
    let start_x = match align {
        egui::Align2::LEFT_BOTTOM | egui::Align2::LEFT_TOP | egui::Align2::LEFT_CENTER => anchor.x,
        egui::Align2::RIGHT_BOTTOM | egui::Align2::RIGHT_TOP | egui::Align2::RIGHT_CENTER => anchor.x - total_w,
        _ => anchor.x - total_w / 2.0,
    };
    let m_per_deg_lon = 111320.0 * lat.to_radians().cos();
    for (idx, ch) in chars.iter().enumerate() {
        let dx_m = (start_x + (idx as f32 + 0.5) * char_w - anchor.x) as f64;
        let dlon = dx_m / m_per_deg_lon.max(1.0);
        painter.text(project(lat, lon + dlon), egui::Align2::CENTER_CENTER,
                     ch.to_string(), f.clone(), color);
    }
}

fn grid_step(zoom: f64) -> f64 {
    if zoom >= 14.0 { 0.001 } else if zoom >= 11.0 { 0.01 } else if zoom >= 8.0 { 0.1 } else { 1.0 }
}

/// 导航顶栏：转向图标 / 距下一转向 / 路名 / 限速牌（对齐 nav-desktop nav_top）
pub fn nav_top(ui: &mut egui::Ui, _gps: &GpsInfo, settings: &crate::core::settings::Settings, ns: &crate::model::route::NavState) {
    let units = Units::from_str(&settings.get(crate::core::settings::K_UNITS, "METRIC"));
    let icon = if ns.index >= 0 { "转" } else { "定" };
    let dist = crate::core::units::format_distance(ns.dist_to_next, units);
    style::card_frame(ui).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(icon).size(32.0).color(style::NAV));
            ui.vertical(|ui| {
                ui.label(egui::RichText::new(&dist).size(20.0).strong());
                ui.label(if ns.current_street.is_empty() { "沿路线行驶" } else { &ns.current_street });
            });
            ui.separator();
            ui.vertical(|ui| {
                ui.label(egui::RichText::new("然后").size(11.0).color(style::TEXT_MUTED));
                ui.label(if ns.then_street.is_empty() { "—" } else { &ns.then_street });
            });
            ui.separator();
            let limit = (ns.speed_limit * 3.6).round() as i32;
            if limit > 0 {
                ui.label(egui::RichText::new(&limit.to_string()).size(24.0).strong().color(style::RED));
                ui.label("km/h");
                if ns.over_speed { ui.label(egui::RichText::new("超速").size(11.0).color(style::RED)); }
            } else {
                ui.label(egui::RichText::new("无限速数据").size(11.0).color(style::TEXT_MUTED));
            }
        });
    });
}

/// 导航底栏：四列信息 + hint（对齐 nav-desktop nav_bottom）
pub fn nav_bottom(ui: &mut egui::Ui, gps: &GpsInfo, settings: &crate::core::settings::Settings, hint: &str,
                  ns: &crate::model::route::NavState, route: &Option<crate::model::route::Route>) {
    let units = Units::from_str(&settings.get(crate::core::settings::K_UNITS, "METRIC"));
    // 到达时刻：本地时间 + ETA（std 无日期库，用 libc 风格秒数换算）
    let arrive = if ns.eta_sec > 0.0 {
        let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs()).unwrap_or(0) + ns.eta_sec as u64;
        let local_sec = (secs + 8 * 3600) % 86400; // 简化：东八区
        format!("{:02}:{:02}", local_sec / 3600, (local_sec % 3600) / 60)
    } else { "—".into() };
    style::card_frame(ui).show(ui, |ui| {
        ui.columns(4, |cols| {
            cols[0].label(format!("剩余\n{}", crate::core::units::format_distance(ns.dist_remaining, units)));
            cols[1].label(format!("预计\n{} 分钟", (ns.eta_sec / 60.0).round() as i64));
            cols[2].label(format!("到达\n{}", arrive));
            cols[3].label(format!("速度\n{}", crate::core::units::format_speed(gps.speed_kmh / 3.6, units)));
        });
        let status = if ns.off_route { "⚠ 已偏航" } else if ns.arrived { "✓ 已到达" } else { hint };
        ui.label(egui::RichText::new(status).size(11.0).color(if ns.off_route { style::RED } else { style::TEXT_MUTED }));
        let _ = route;
    });
}

/// GPS 信息卡片：经纬度 / 速度 / 高度 / 卫星
pub fn info_panel(ui: &mut egui::Ui, gps: &GpsInfo, source_label: &str) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.heading("GPS 状态");
        ui.label(format!("数据源: {}", source_label));
        let fix_text = match (gps.fix_valid, gps.fix_quality) {
            (true, 1) => "✓ GPS 定位", (true, 2) => "✓ DGPS",
            (false, _) => "✗ 未定位", (_, 0) => "✗ 无效", _ => "? 未知",
        };
        ui.label(fix_text);
        ui.separator();
        ui.columns(2, |cols| {
            cols[0].label(format!("纬度  {:.6}°", gps.latitude));
            cols[1].label(format!("经度  {:.6}°", gps.longitude));
            cols[0].label(format!("海拔  {:.1} m", gps.altitude));
            cols[1].label(format!("速度  {:.1} km/h", gps.speed_kmh));
            cols[0].label(format!("航向  {:.1}°", gps.track_deg));
            cols[1].label(format!("时间  {}", fmt_time(&gps.time)));
            cols[0].label(format!("用星  {}", gps.satellites_used));
            cols[1].label(format!("见星  {}", gps.satellites_in_view));
            cols[0].label(format!("HDOP  {:.2}", gps.hdop));
            cols[1].label(format!("PDOP  {:.2}", gps.pdop));
        });
    });
}

fn fmt_time(t: &str) -> String {
    if t.len() >= 6 { format!("{}:{}:{}", &t[0..2], &t[2..4], &t[4..6]) } else { t.to_string() }
}

/// 卫星天顶图：极坐标，中心=天顶，边缘=地平线
pub fn skyplot_panel(ui: &mut egui::Ui, gps: &GpsInfo) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.heading("卫星天顶图");
        let size = egui::Vec2::new(200.0, 200.0);
        let (resp, painter) = ui.allocate_painter(size, egui::Sense::hover());
        let rect = resp.rect;
        let center = rect.center();
        let radius = rect.width().min(rect.height()) / 2.0 - 8.0;
        painter.circle_stroke(center, radius, Stroke::new(1.0_f32, Color32::GRAY));
        painter.circle_stroke(center, radius * 0.5, Stroke::new(0.5_f32, Color32::DARK_GRAY));
        painter.line_segment([pos2(center.x - radius, center.y), pos2(center.x + radius, center.y)], Stroke::new(0.5_f32, Color32::DARK_GRAY));
        painter.line_segment([pos2(center.x, center.y - radius), pos2(center.x, center.y + radius)], Stroke::new(0.5_f32, Color32::DARK_GRAY));
        painter.text(pos2(center.x, center.y - radius - 4.0), egui::Align2::CENTER_BOTTOM, "N",
                     egui::FontId::proportional(11.0), Color32::LIGHT_GRAY);
        for sat in &gps.sats {
            let r = radius * (1.0 - sat.elevation / 90.0);
            let rad = (sat.azimuth - 90.0).to_radians();
            let x = center.x + r * rad.cos();
            let y = center.y + r * rad.sin();
            let color = if sat.snr >= 30.0 { Color32::GREEN } else if sat.snr >= 15.0 { Color32::YELLOW } else { Color32::GRAY };
            painter.circle_filled(pos2(x, y), 4.0, color);
            painter.text(pos2(x + 6.0, y - 6.0), egui::Align2::LEFT_BOTTOM, format!("{}", sat.svid),
                         egui::FontId::proportional(10.0), Color32::WHITE);
        }
        ui.allocate_rect(Rect::from_center_size(center, size), egui::Sense::hover());
    });
}
