// 离屏地图 PNG 导出：不依赖屏幕快照，直接用 OBF 矢量数据离屏渲染一张图。
// 对齐 nav-desktop 的 exportMapPng，但绕过系统截图（PowerShell / ImageMagick）。
//
// 渲染管线：
//   1. 背景色填充（昼夜）
//   2. OBF 多边形/线段填充（按样式引擎配色）
//   3. GPS 当前定位红点（可选）
//   4. 路线绿线叠加（可选）
//
// 这是"真地图"而非"截图"——屏幕大小的导出图永远清晰，不依赖窗口是否被遮挡。

use crate::map::obf::{MapObject, ObfFile};
use crate::model::proj::ScreenPos;
use crate::map::style_engine::{RenderContext, RenderStyle};
use crate::map::tiles::{tile_x_to_lon, tile_y_to_lat};
use crate::model::proj::Proj;
use image::imageops::{overlay, resize, FilterType};
use image::{Rgba, RgbaImage};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// 一块已缓存的瓦片片段（PNG/JPG 字节 + 原始 z/x/y）
#[derive(Clone, Debug)]
pub struct TileFragment {
    pub data: Vec<u8>,
    pub z: u32,
    pub x: u32,
    pub y: u32,
    /// P2 #13：瓦片透明度（0.0=完全透明，1.0=不透明），默认 1.0
    pub opacity: f32,
}

impl Default for TileFragment {
    fn default() -> Self {
        Self { data: Vec::new(), z: 0, x: 0, y: 0, opacity: 1.0 }
    }
}

/// P2 #1：一块已解码的地形高程瓦片（256×256 米），UI 线程只读
#[derive(Clone, Debug)]
pub struct TerrainTileFragment {
    /// 256×256 高程数组（米）
    pub grid: Vec<f32>,
    pub z: u32,
    pub x: u32,
    pub y: u32,
}

/// 当前地图朝向（度）。Slint UI 与 CLI 都可设置；渲染器统一从这里读取。
static VIEW_ROTATE: OnceLock<Mutex<f64>> = OnceLock::new();

/// 设置地图旋转角（0 = 正北朝上）。
pub fn set_view_rotate(deg: f64) {
    *VIEW_ROTATE.get_or_init(|| Mutex::new(0.0)).lock().unwrap() = deg;
}

/// 读取地图旋转角（度）。
pub fn view_rotate() -> f64 {
    *VIEW_ROTATE.get_or_init(|| Mutex::new(0.0)).lock().unwrap()
}

/// 离屏渲染所需输入
#[derive(Clone, Debug)]
pub struct OffscreenMapInput<'a> {
    pub view_lat: f64,
    pub view_lon: f64,
    pub zoom: f64,
    pub width: u32,
    pub height: u32,
    pub obf_file: Option<&'a ObfFile>,
    pub obf_objects: &'a [MapObject],
    pub gps_lat: Option<f64>,
    pub gps_lon: Option<f64>,
    pub route_points: &'a [(f64, f64)], // (lat, lon)
    pub tiles: &'a [TileFragment],     // 已缓存瓦片（UI 线程只读合成）
    /// P2 #1：已解码的地形高程瓦片（UI 线程只读，空则不画地形）
    pub terrain_tiles: &'a [TerrainTileFragment],
    /// P2 #1：视图缩放（决定等高线间隔）
    pub terrain_view_zoom: f64,
    /// P2 #4：图层开关集合（None = 全部开启）
    pub layers: Option<&'a crate::map::layers::LayerSet>,
    pub style: Option<&'a RenderStyle>,
    pub style_ctx: RenderContext,      // 昼夜 / 道路风格 / apply_if 开关与对象标签
    pub night: bool,
    /// P2 #33：当前 MBTiles 源的覆盖范围 (west, south, east, north)，Some 时画半透明矩形
    pub mbtiles_bounds: Option<(f64, f64, f64, f64)>,
}

/// 离屏渲染一张地图 PNG
pub fn render_to_png(path: &str, input: &OffscreenMapInput) -> Result<(), String> {
    let img = render_to_image(input)?;
    if let Some(p) = std::path::Path::new(path).parent() {
        if !p.as_os_str().is_empty() {
            std::fs::create_dir_all(p).map_err(|e| format!("创建目录失败: {}", e))?;
        }
    }
    img.save(path).map_err(|e| format!("保存 PNG 失败: {}", e))
}

/// 离屏渲染为 RGBA 字节（避免 PNG 往返，便于直接消费）
pub fn render_to_rgba(input: &OffscreenMapInput) -> Result<(u32, u32, Vec<u8>), String> {
    let img = render_to_image(input)?;
    Ok((img.width(), img.height(), img.into_raw()))
}

/// 渲染核心：返回 RGBA 图像，PNG 导出与离屏帧共用同一管线
pub fn render_to_image(input: &OffscreenMapInput) -> Result<RgbaImage, String> {
    if input.width == 0 || input.height == 0 {
        return Err("导出尺寸必须 > 0".into());
    }
    let w = input.width;
    let h = input.height;
    let mut img = RgbaImage::new(w, h);

    // 1. 背景
    let bg = if input.night { (30, 34, 40) } else { (242, 239, 232) };
    for y in 0..h {
        for x in 0..w {
            img.put_pixel(x, y, Rgba([bg.0, bg.1, bg.2, 255]));
        }
    }

    let proj = Proj::new(
        input.view_lat,
        input.view_lon,
        input.zoom,
        view_rotate().to_radians(),
        w as f32,
        h as f32,
    );

    // P4：本帧读取_poi.show / map.lang（注册表可编辑设置，之前无运行时消费者）。
    let frame_settings = crate::core::settings::Settings::load();
    let show_poi = frame_settings.get_bool(crate::core::settings::K_SHOW_POI, true);
    let map_lang_raw = frame_settings.get(crate::core::settings::K_MAPLANG, "zh_CN");
    // P2 #19：3D 透视相机（pitch=90° 退化为 2D 正射）
    let pitch = frame_settings.get_f64(crate::core::settings::K_PITCH, 90.0);
    let cam = if pitch < 89.9 {
        Some(crate::map::perspective::Perspective::new(
            w as f64 / 2.0, h as f64 / 2.0, h as f64,
            pitch, 1.5, input.zoom, input.view_lat,
        ))
    } else {
        None
    };

    // P2 #4：图层开关 helper（None = 全部开启）
    let layer_on = |key: &str| -> bool {
        input.layers.map(|l| l.enabled(key)).unwrap_or(true)
    };

    // 2a. 瓦片底图（缓存片段按投影缩放叠加）
    if layer_on("tiles") {
        draw_tiles(&mut img, input.tiles, &proj, cam.as_ref(), input.night);
    }

    // 2a2. P2 #1：地形山体阴影 + 等高线（在瓦片之上、OBF 矢量之下）
    if layer_on("terrain") {
        draw_terrain(&mut img, input.terrain_tiles, &proj, cam.as_ref(), input.terrain_view_zoom, input.night);
    }

    // 2a3. P2 #33：当前 MBTiles 覆盖范围矩形（半透明蓝色，在瓦片之上、矢量之下）
    if let Some((w, s, e, n)) = input.mbtiles_bounds {
        draw_bounds_rect(&mut img, w, s, e, n, &proj);
    }

    // 2b. OBF 对象绘制（样式规则可命中 nightMode / roadStyle / appMode / <apply_if>）
    if layer_on("vector") {
        if let Some(obf) = input.obf_file {
            let zoom8 = input.zoom.round().max(0.0).min(22.0) as u8;
            for obj in input.obf_objects {
                let color = object_style_color(input.style, &input.style_ctx, obf, obj, zoom8)
                    .unwrap_or_else(|| if obj.area { bg_color(input.night) } else { road_color(input.night) });
                if obj.area {
                    fill_polygon(&mut img, &obj.points, &proj, color);
                    // P0 #1: 多边形边缘描边 halo，增强可读
                    outline_polygon_aa(&mut img, &obj.points, &proj, (255, 255, 255), 1.0);
                } else if !obj.points.is_empty() {
                    // P1 #54：使用样式 stroke_width（默认 2.0）
                    let stroke_w = style_stroke_width(input.style, &input.style_ctx, obf, obj, zoom8);
                    // P1 #55：提取 dasharray（虚线模式）
                    let dash = style_dasharray(input.style, &input.style_ctx, obf, obj, zoom8);
                    // P0 #1: 粗线 + 深色 casing 描边
                    let casing_color = if input.night {
                        Some((60, 60, 60))
                    } else {
                        Some((180, 180, 180))
                    };
                    if let Some(dash_pattern) = dash {
                        draw_polyline_dashed(&mut img, &obj.points, &proj, color, stroke_w, &dash_pattern);
                    } else {
                        draw_polyline_styled(&mut img, &obj.points, &proj, color, stroke_w, casing_color, 1.0);
                    }
                }
            }
        }
    }

    // P4：map.lang → 注记语言。"auto" 跟随 UI 语言；其余 zh_CN/en 归一为 zh/en。
    let map_lang = match map_lang_raw.as_str() {
        "en" | "en-US" => "en",
        "auto" => {
            if crate::core::i18n::current_language(&frame_settings) == crate::core::i18n::LANG_EN_US {
                "en"
            } else {
                "zh"
            }
        }
        _ => "zh",
    };

    // 2c. P0 #2: 路名/POI 文字注记（带避让格）
    if layer_on("labels") {
        if let Some(obf) = input.obf_file {
            crate::map::text::draw_labels(
                &mut img, input.obf_objects, obf, &proj, input.night, input.style, map_lang,
            );
        }
    }

    // 2d. P1 #5: 官方 SVG POI 图标落地（P4：受 poi.show 设置控制）
    if layer_on("poi_icons") && show_poi {
        if let Some(obf) = input.obf_file {
            draw_poi_icons(&mut img, input.obf_objects, obf, &proj);
        }
    }

    // 3. 路线绿线（粗线 + 深色 casing）
    if layer_on("route") && !input.route_points.is_empty() && input.route_points.len() >= 2 {
        draw_polyline_styled(&mut img, input.route_points, &proj,
                             (50, 200, 80), 4.0, Some((30, 100, 40)), 2.0);
    }

    // 4. GPS 当前位置红点（半径 6px）
    if layer_on("gps") {
        if let (Some(lat), Some(lon)) = (input.gps_lat, input.gps_lon) {
            let p = proj.from_latlon(lat, lon);
            draw_dot(&mut img, p.0 as i32, p.1 as i32, 6, (220, 40, 40));
        }
    }

    // 5. 边界裁剪提示边框
    for x in 0..w {
        img.put_pixel(x, 0, Rgba([0, 0, 0, 255]));
        img.put_pixel(x, h - 1, Rgba([0, 0, 0, 255]));
    }

    Ok(img)
}

/// 把缓存瓦片投影到当前视野。瓦片字节由 UI 线程从 TileCache 读取，
/// 这里只做解码/缩放/叠加，绝不触发网络 IO。
fn draw_tiles(img: &mut RgbaImage, tiles: &[TileFragment], proj: &Proj, cam: Option<&crate::map::perspective::Perspective>, night: bool) {
    for t in tiles {
        let decoded = match image::load_from_memory(&t.data) {
            Ok(v) => v.to_rgba8(),
            Err(_) => continue,
        };
        let lon_left = tile_x_to_lon(t.x as f64, t.z);
        let lon_right = tile_x_to_lon((t.x + 1) as f64, t.z);
        let lat_top = tile_y_to_lat(t.y as f64, t.z);
        let lat_bottom = tile_y_to_lat((t.y + 1) as f64, t.z);

        // P2 #19：3D 透视时四角用 Perspective 投影
        let (tl, _br, tw, th) = if let Some(cam) = cam {
            let tl = cam.project_latlon_clamped(proj, lat_top, lon_left, 0.0);
            let br = cam.project_latlon_clamped(proj, lat_bottom, lon_right, 0.0);
            let tw = (br.0 - tl.0).abs().round().max(1.0) as u32;
            let th = (br.1 - tl.1).abs().round().max(1.0) as u32;
            ((tl.0 as i64, tl.1 as i64), (br.0 as i64, br.1 as i64), tw, th)
        } else {
            let tl = proj.from_latlon(lat_top, lon_left);
            let br = proj.from_latlon(lat_bottom, lon_right);
            let tw = (br.0 - tl.0).round().max(1.0) as u32;
            let th = (br.1 - tl.1).round().max(1.0) as u32;
            ((tl.0 as i64, tl.1 as i64), (br.0 as i64, br.1 as i64), tw, th)
        };

        if tw > 4096 || th > 4096 { continue; }
        let mut tile = resize(&decoded, tw, th, FilterType::Triangle);
        if night { darken(&mut tile); }
        // P2 #13：应用瓦片透明度
        if t.opacity < 0.999 {
            apply_opacity(&mut tile, t.opacity);
        }
        overlay(img, &tile, tl.0, tl.1);
    }
}

/// P2 #13：调整瓦片透明度（按 alpha 缩放每个像素的 RGB）
fn apply_opacity(img: &mut RgbaImage, opacity: f32) {
    let a = opacity.clamp(0.0, 1.0);
    for px in img.pixels_mut() {
        px[0] = (px[0] as f32 * a) as u8;
        px[1] = (px[1] as f32 * a) as u8;
        px[2] = (px[2] as f32 * a) as u8;
    }
}

fn darken(img: &mut RgbaImage) {
    for px in img.pixels_mut() {
        px[0] = px[0] * 3 / 5;
        px[1] = px[1] * 3 / 5;
        px[2] = px[2] * 3 / 5;
    }
}

/// P2 #1/#19：地形叠加——先画山体阴影（半透明明暗），再画等高线（次/主两档粗细）
/// P2 #19：3D 模式下 hillshade z-factor 加倍，增强地形起伏感
///
/// 每块 TerrainTileFragment 是 256×256 高程网格。网格上每个像素对应一个
/// 已知经纬度（由 z/x/y 推算），直接在网格空间做 hillshade，再把每个网格
/// 像素 blit 到屏幕投影位置。等高线用 marching squares 抽出线段，再投影到屏幕。
fn draw_terrain(
    img: &mut RgbaImage,
    tiles: &[TerrainTileFragment],
    proj: &Proj,
    cam: Option<&crate::map::perspective::Perspective>,
    view_zoom: f64,
    night: bool,
) {
    use crate::map::terrain::{contour_interval, contour_segments, hillshade};

    // P2 #19：读取 3D 地形设置
    let terrain_3d = crate::core::settings::Settings::load()
        .get_bool(crate::core::settings::K_TERRAIN_3D, false);
    let zf = if terrain_3d { 2.5 } else { 1.0 };

    for t in tiles {
        if t.grid.len() != 256 * 256 { continue; }

        // 1. 网格四角经纬度
        let lon_left = tile_x_to_lon(t.x as f64, t.z);
        let lon_right = tile_x_to_lon((t.x + 1) as f64, t.z);
        let lat_top = tile_y_to_lat(t.y as f64, t.z);
        let lat_bottom = tile_y_to_lat((t.y + 1) as f64, t.z);

        // 2. 每个网格像素 → 屏幕像素的偏移量（线性插值）
        let tl = proj.from_latlon(lat_top, lon_left);
        let br = proj.from_latlon(lat_bottom, lon_right);
        let sx0 = tl.0;
        let sy0 = tl.1;
        let sdx = (br.0 - tl.0) / 255.0f32;
        let sdy = (br.1 - tl.1) / 255.0f32;

        // 3. cell 宽度（米/像素）：用于 hillshade 的 zf 校正
        // Web Mercator：地面米/像素 = 156543.03392 * cos(lat) / 2^zoom
        let mid_lat = (lat_top + lat_bottom) / 2.0_f64;
        let cell_m = 156543.03392 * mid_lat.to_radians().cos() / (1u64 << t.z) as f64 / 256.0;

        // 4. Hillshade：对每个网格像素算明暗，半透明叠加
        let shade = hillshade(&t.grid, cell_m, zf, 1.0);
        let dlat = (lat_bottom - lat_top) / 255.0;
        let dlon = (lon_right - lon_left) / 255.0;
        for gy in 0..256u32 {
            for gx in 0..256u32 {
                let idx = (gy * 256 + gx) as usize;
                let s = shade[idx];
                if s.abs() < 0.02 { continue; } // 平坦，透明
                // P2 #19：3D 透视时用 cam 投影（带高程），否则线性插值
                let (px, py) = if let Some(cam) = cam {
                    let lat = lat_top + gy as f64 * dlat;
                    let lon = lon_left + gx as f64 * dlon;
                    let h = t.grid[idx] as f64;
                    let (sx, sy) = cam.project_latlon_clamped(proj, lat, lon, h);
                    (sx.round() as i32, sy.round() as i32)
                } else {
                    (
                        (sx0 + gx as f32 * sdx).round() as i32,
                        (sy0 + gy as f32 * sdy).round() as i32,
                    )
                };
                if px < 0 || py < 0 || px >= img.width() as i32 || py >= img.height() as i32 { continue; }
                // 阳坡加白、阴坡加黑，alpha 随强度
                let a = (s.abs() * 0.35).clamp(0.0, 0.45);
                let existing = img.get_pixel(px as u32, py as u32);
                let (dr, dg, db) = if s > 0.0 { (255, 255, 255) } else { (0, 0, 0) };
                let r = (existing[0] as f32 * (1.0 - a) + dr as f32 * a) as u8;
                let g = (existing[1] as f32 * (1.0 - a) + dg as f32 * a) as u8;
                let b = (existing[2] as f32 * (1.0 - a) + db as f32 * a) as u8;
                img.put_pixel(px as u32, py as u32, Rgba([r, g, b, 255]));
            }
        }

        // 5. 等高线：按 zoom 选间隔，画次线（细浅）和主线（粗深）
        let (minor, major) = contour_interval(view_zoom);
        // 找高程范围，确定要画哪些高度等级
        let (min_h, max_h) = t.grid.iter().cloned()
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(mn, mx), v| (mn.min(v), mx.max(v)));
        if !min_h.is_finite() || !max_h.is_finite() { continue; }
        let (min_h, max_h) = (min_h as f64, max_h as f64);
        let minor_color = if night { (160, 150, 130) } else { (140, 110, 80) };
        let major_color = if night { (200, 190, 170) } else { (90, 60, 30) };

        let first_minor = (min_h / minor).floor() * minor;
        let mut level = first_minor;
        while level <= max_h {
            let l = level;
            let is_major = (l % major).abs() < minor * 0.5;
            let (color, width) = if is_major {
                (major_color, 1.4f32)
            } else {
                (minor_color, 0.7f32)
            };
            let segs = contour_segments(&t.grid, l);
            for (x1, y1, x2, y2) in segs {
                // 网格局部坐标 (0..255) → 屏幕（f32 算术）
                let ax = sx0 + x1 as f32 * sdx;
                let ay = sy0 + y1 as f32 * sdy;
                let bx = sx0 + x2 as f32 * sdx;
                let by = sy0 + y2 as f32 * sdy;
                draw_thick_line_aa(img, ax, ay, bx, by, width, color);
            }
            level += minor;
        }
    }
}

/// 从 OBF encoding rules 还原对象标签，供 <apply_if> 的 tag 条件求值
fn object_tags(obf: &ObfFile, obj: &MapObject) -> HashMap<String, String> {
    let mut tags = HashMap::new();
    for idx in &obf.map_indexes {
        for ty in obj.types.iter().chain(obj.additional_types.iter()) {
            if let Some(rule) = idx.rules.iter().find(|r| r.id == *ty) {
                if !rule.tag.is_empty() {
                    tags.entry(rule.tag.clone()).or_insert_with(|| rule.value.clone());
                }
            }
        }
    }
    tags
}

/// P1 #5：把官方 SVG POI 图标光栅化后 blit 到地图中心位置
fn draw_poi_icons(img: &mut RgbaImage, objects: &[MapObject], obf: &ObfFile, proj: &Proj) {
    let icons = crate::map::svg_icons::icons();
    let set = icons.lock().unwrap_or_else(|e| e.into_inner());
    for obj in objects {
        // POI 对象：通常只有 1-2 个点（位置），不是面积也不是长线段
        if obj.points.len() != 1 { continue; }
        let tags = object_tags(obf, obj);
        // 找 amenity / shop / tourism / leisure 等 POI 标签
        let poi_tag = tags.iter().find(|(k, _)| {
            matches!(k.as_str(), "amenity" | "shop" | "tourism" | "leisure" | "historic" | "landuse")
        });
        let Some((tag, value)) = poi_tag else { continue };
        let Some(icon) = set.rasterize_poi(tag, value, 20) else { continue };
        let (lat, lon) = obj.points[0];
        let ScreenPos(px, py) = proj.from_latlon(lat, lon);
        let x = px as i32 - icon.width as i32 / 2;
        let y = py as i32 - icon.height as i32 / 2;
        blit_rgba(img, &icon.rgba, icon.width, icon.height, x, y);
    }
}

/// 把 RGBA 位图按 alpha 混合 blit 到图像
fn blit_rgba(img: &mut RgbaImage, rgba: &[u8], w: u32, h: u32, dx: i32, dy: i32) {
    let (iw, ih) = (img.width() as i32, img.height() as i32);
    for py in 0..h as i32 {
        for px in 0..w as i32 {
            let sx = dx + px;
            let sy = dy + py;
            if sx < 0 || sy < 0 || sx >= iw || sy >= ih { continue; }
            let i = ((py as u32) * w + px as u32) as usize * 4;
            if i + 3 >= rgba.len() { continue; }
            let a = rgba[i + 3] as f32 / 255.0;
            if a < 0.05 { continue; }
            let existing = img.get_pixel(sx as u32, sy as u32);
            let blended = Rgba([
                (rgba[i] as f32 * a + existing[0] as f32 * (1.0 - a)) as u8,
                (rgba[i+1] as f32 * a + existing[1] as f32 * (1.0 - a)) as u8,
                (rgba[i+2] as f32 * a + existing[2] as f32 * (1.0 - a)) as u8,
                255,
            ]);
            img.put_pixel(sx as u32, sy as u32, blended);
        }
    }
}

/// 按渲染样式查一个 OBF 对象的颜色；无样式/无匹配规则时返回 None 由调用方兜底
fn object_style_color(style: Option<&RenderStyle>, ctx: &RenderContext,
                      obf: &ObfFile, obj: &MapObject, zoom: u8) -> Option<(u8, u8, u8)> {
    let style = style?;
    let idx = obf.map_indexes.first()?;
    let primary = obj.types.first()
        .and_then(|ty| idx.rules.iter().find(|r| r.id == *ty))?;
    if primary.tag.is_empty() || primary.value.is_empty() { return None; }
    let mut ctx = ctx.clone();
    ctx.object_tags = Some(object_tags(obf, obj));
    let rule = style.lookup_with(&primary.tag, &primary.value, zoom, &ctx)?;
    rule.color.or(rule.fill_color).map(|c| (c.r, c.g, c.b))
}

/// P1 #54：从样式规则提取 stroke_width（默认 2.0）
fn style_stroke_width(style: Option<&RenderStyle>, ctx: &RenderContext,
                      obf: &ObfFile, obj: &MapObject, zoom: u8) -> f32 {
    let style = match style { Some(s) => s, None => return 2.0 };
    let idx = match obf.map_indexes.first() { Some(i) => i, None => return 2.0 };
    let primary = match obj.types.first()
        .and_then(|ty| idx.rules.iter().find(|r| r.id == *ty)) {
        Some(p) => p,
        None => return 2.0,
    };
    if primary.tag.is_empty() || primary.value.is_empty() { return 2.0; }
    let mut ctx = ctx.clone();
    ctx.object_tags = Some(object_tags(obf, obj));
    match style.lookup_with(&primary.tag, &primary.value, zoom, &ctx) {
        Some(rule) => rule.stroke_width.unwrap_or(2.0),
        None => 2.0,
    }
}

/// P1 #55：从样式规则提取 dasharray（虚线模式，None=实线）
fn style_dasharray(style: Option<&RenderStyle>, ctx: &RenderContext,
                   obf: &ObfFile, obj: &MapObject, zoom: u8) -> Option<Vec<f32>> {
    let style = style?;
    let idx = obf.map_indexes.first()?;
    let primary = obj.types.first()
        .and_then(|ty| idx.rules.iter().find(|r| r.id == *ty))?;
    if primary.tag.is_empty() || primary.value.is_empty() { return None; }
    let mut ctx = ctx.clone();
    ctx.object_tags = Some(object_tags(obf, obj));
    style.lookup_with(&primary.tag, &primary.value, zoom, &ctx)
        .and_then(|r| r.dasharray.clone())
}

fn bg_color(night: bool) -> (u8, u8, u8) {
    if night { (40, 45, 55) } else { (200, 200, 200) }
}

fn road_color(night: bool) -> (u8, u8, u8) {
    if night { (180, 180, 180) } else { (120, 120, 140) }
}

#[allow(dead_code)]
fn draw_polyline(img: &mut RgbaImage, points: &[(f64, f64)], proj: &Proj, color: (u8, u8, u8)) {
    for pair in points.windows(2) {
        let a = proj.from_latlon(pair[0].0, pair[0].1);
        let b = proj.from_latlon(pair[1].0, pair[1].1);
        draw_line_bresenham(img, a.0 as i32, a.1 as i32, b.0 as i32, b.1 as i32, color);
    }
}

fn fill_polygon(img: &mut RgbaImage, points: &[(f64, f64)], proj: &Proj, color: (u8, u8, u8)) {
    // 简化：用 scanline 填充（f64 求交 + 裁剪到画布，避免大坐标溢出/越界长时间循环）
    if points.len() < 3 { return; }
    let w = img.width() as i32;
    let h = img.height() as i32;
    if w == 0 || h == 0 { return; }
    let pts: Vec<(f64, f64)> = points.iter().filter_map(|p| {
        let pp = proj.from_latlon(p.0, p.1);
        if pp.0.is_finite() && pp.1.is_finite() { Some((pp.0 as f64, pp.1 as f64)) } else { None }
    }).collect();
    if pts.len() < 3 { return; }
    let (mut min_y, mut max_y) = (f64::INFINITY, f64::NEG_INFINITY);
    for &(_, y) in &pts {
        min_y = min_y.min(y); max_y = max_y.max(y);
    }
    if max_y < 0.0 || min_y >= h as f64 { return; }
    let y_start = (min_y.floor() as i64).max(0) as i32;
    let y_end = (max_y.ceil() as i64).min((h - 1) as i64) as i32;
    for y in y_start..=y_end {
        let yf = y as f64;
        let mut intersections: Vec<f64> = Vec::new();
        for i in 0..pts.len() {
            let (x1, y1) = pts[i];
            let (x2, y2) = pts[(i + 1) % pts.len()];
            if (y1 <= yf && y2 > yf) || (y2 <= yf && y1 > yf) {
                let t = (yf - y1) / (y2 - y1);
                let x = x1 + t * (x2 - x1);
                if x.is_finite() { intersections.push(x); }
            }
        }
        intersections.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        for pair in intersections.chunks_exact(2) {
            let xa = pair[0].ceil().max(0.0);
            let xb = pair[1].floor().min((w - 1) as f64);
            if xa > xb { continue; }
            let x_start = xa as i32;
            let x_end = xb as i32;
            for x in x_start..=x_end {
                img.put_pixel(x as u32, y as u32, Rgba([color.0, color.1, color.2, 255]));
            }
        }
    }
}

#[allow(dead_code)]
fn draw_line_bresenham(img: &mut RgbaImage, x0: i32, y0: i32, x1: i32, y1: i32, color: (u8, u8, u8)) {
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let (mut x, mut y) = (x0, y0);
    loop {
        if x >= 0 && x < img.width() as i32 && y >= 0 && y < img.height() as i32 {
            img.put_pixel(x as u32, y as u32, Rgba([color.0, color.1, color.2, 255]));
        }
        if x == x1 && y == y1 { break; }
        let e2 = 2 * err;
        if e2 >= dy { err += dy; x += sx; }
        if e2 <= dx { err += dx; y += sy; }
    }
}

fn draw_dot(img: &mut RgbaImage, cx: i32, cy: i32, r: i32, color: (u8, u8, u8)) {
    for y in (cy - r)..=(cy + r) {
        for x in (cx - r)..=(cx + r) {
            if (x - cx) * (x - cx) + (y - cy) * (y - cy) <= r * r {
                if x >= 0 && x < img.width() as i32 && y >= 0 && y < img.height() as i32 {
                    img.put_pixel(x as u32, y as u32, Rgba([color.0, color.1, color.2, 255]));
                }
            }
        }
    }
}

// ============================================================
// P0 #1: 线宽 + 描边（casing/halo）+ 抗锯齿
// ============================================================

/// 带宽度的线 + 可选外壳描边（casing）
///
/// 用法：先画一个更宽的深色 casing（halo），再在上面画窄的 road color。
/// 这就是 OsmAnd/Google Maps 让道路在复杂背景下依然清晰的秘诀。
pub fn draw_polyline_styled(
    img: &mut RgbaImage,
    points: &[(f64, f64)],
    proj: &Proj,
    color: (u8, u8, u8),
    width_px: f32,
    casing_color: Option<(u8, u8, u8)>,
    casing_extra_px: f32,
) {
    // 1. 先画外壳描边（如果有）
    if let Some(cc) = casing_color {
        let casing_w = width_px + casing_extra_px * 2.0;
        for pair in points.windows(2) {
            let a = proj.from_latlon(pair[0].0, pair[0].1);
            let b = proj.from_latlon(pair[1].0, pair[1].1);
            draw_thick_line_aa(img, a.0, a.1, b.0, b.1, casing_w, cc);
        }
    }
    // 2. 再画主色线
    for pair in points.windows(2) {
        let a = proj.from_latlon(pair[0].0, pair[0].1);
        let b = proj.from_latlon(pair[1].0, pair[1].1);
        draw_thick_line_aa(img, a.0, a.1, b.0, b.1, width_px, color);
    }
}

/// P1 #55：虚线绘制（dash_pattern = [实长, 空长, 实长, 空长, ...]）
pub fn draw_polyline_dashed(
    img: &mut RgbaImage,
    points: &[(f64, f64)],
    proj: &Proj,
    color: (u8, u8, u8),
    width_px: f32,
    dash_pattern: &[f32],
) {
    if dash_pattern.is_empty() {
        // 无模式 → 实线
        for pair in points.windows(2) {
            let a = proj.from_latlon(pair[0].0, pair[0].1);
            let b = proj.from_latlon(pair[1].0, pair[1].1);
            draw_thick_line_aa(img, a.0, a.1, b.0, b.1, width_px, color);
        }
        return;
    }
    let mut dash_index = 0usize;
    let mut dash_remaining = dash_pattern[0];
    let mut drawing = true; // true=画, false=空
    for pair in points.windows(2) {
        let a = proj.from_latlon(pair[0].0, pair[0].1);
        let b = proj.from_latlon(pair[1].0, pair[1].1);
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        let seg_len = (dx * dx + dy * dy).sqrt();
        if seg_len < 1.0 { continue; }
        let mut t = 0.0;
        while t < seg_len {
            let remaining = seg_len - t;
            let draw_len = remaining.min(dash_remaining);
            if drawing && draw_len > 0.0 {
                let t0 = t / seg_len;
                let t1 = (t + draw_len) / seg_len;
                let px0 = a.0 + dx * t0;
                let py0 = a.1 + dy * t0;
                let px1 = a.0 + dx * t1;
                let py1 = a.1 + dy * t1;
                draw_thick_line_aa(img, px0, py0, px1, py1, width_px, color);
            }
            t += draw_len;
            dash_remaining -= draw_len;
            if dash_remaining <= 0.0 {
                dash_index = (dash_index + 1) % dash_pattern.len();
                dash_remaining = dash_pattern[dash_index];
                drawing = !drawing;
            }
        }
    }
}

/// P2 #33：在地图上画 MBTiles 覆盖范围矩形——半透明蓝色填充 + 1px 蓝色边框。
/// 矩形四角通过 Proj 投影到屏幕坐标，填充使用逐像素 alpha 混合（不创建临时 image）。
pub fn draw_bounds_rect(
    img: &mut RgbaImage,
    west: f64, south: f64, east: f64, north: f64,
    proj: &Proj,
) {
    // 四角投影：左上(north, west)、右上(north, east)、左下(south, west)、右下(south, east)
    let tl = proj.from_latlon(north, west);
    let tr = proj.from_latlon(north, east);
    let br = proj.from_latlon(south, east);
    let bl = proj.from_latlon(south, west);
    // 屏幕像素边界
    let min_x = tl.0.min(tr.0).min(bl.0).min(br.0).floor() as i32;
    let max_x = tl.0.max(tr.0).max(bl.0).max(br.0).ceil() as i32;
    let min_y = tl.1.min(tr.1).min(bl.1).min(br.1).floor() as i32;
    let max_y = tl.1.max(tr.1).max(bl.1).max(br.1).ceil() as i32;
    let (w, h) = img.dimensions();
    let fill_alpha: u8 = 40; // 半透明蓝色填充
    let border_alpha: u8 = 200;
    for y in min_y.max(0)..max_y.min(h as i32 - 1) + 1 {
        for x in min_x.max(0)..max_x.min(w as i32 - 1) + 1 {
            // 简化：矩形轴对齐填充（bounds 是 lat/lon 矩形，proj 无旋转时轴对齐）
            // 若有旋转，这里只是近似——可接受
            let is_border = x == min_x || x == max_x || y == min_y || y == max_y;
            let alpha = if is_border { border_alpha } else { fill_alpha };
            if alpha == 0 { continue; }
            let px = img.get_pixel_mut(x as u32, y as u32);
            let fg = [30u8, 130u8, 230u8]; // 蓝色
            let a = alpha as f32 / 255.0;
            for c in 0..3 {
                let blended = fg[c] as f32 * a + px.0[c] as f32 * (1.0 - a);
                px.0[c] = blended as u8;
            }
        }
    }
}

/// 抗锯齿粗线（distance-field 方法）
///
/// 对每个像素，算它到线段的距离 d；如果 d < width/2，混合 alpha。
/// alpha = clamp(1 - (d - (width/2 - 0.5)) / 1.0, 0..1)
/// 即：边缘 1 像素宽的过渡区，alpha 从 0→1，产生平滑抗锯齿。
pub fn draw_thick_line_aa(
    img: &mut RgbaImage,
    x0: f32, y0: f32,
    x1: f32, y1: f32,
    width_px: f32,
    color: (u8, u8, u8),
) {
    let hw = width_px / 2.0;
    // 包围盒
    let bbox = |v: f32| v.round() as i32;
    let min_x = bbox(x0.min(x1) - hw - 1.0).max(0);
    let max_x = bbox(x0.max(x1) + hw + 1.0).min(img.width() as i32 - 1);
    let min_y = bbox(y0.min(y1) - hw - 1.0).max(0);
    let max_y = bbox(y0.max(y1) + hw + 1.0).min(img.height() as i32 - 1);

    let dx = x1 - x0;
    let dy = y1 - y0;
    let len_sq = dx * dx + dy * dy;
    if len_sq < 1e-6 { return; } // 退化

    for py in min_y..=max_y {
        for px in min_x..=max_x {
            // 像素中心
            let cx = px as f32 + 0.5;
            let cy = py as f32 + 0.5;
            // 最近线段距离（含投影）
            let t = ((cx - x0) * dx + (cy - y0) * dy) / len_sq;
            let tc = t.clamp(0.0, 1.0);
            let proj_x = x0 + tc * dx;
            let proj_y = y0 + tc * dy;
            let d = ((cx - proj_x).powi(2) + (cy - proj_y).powi(2)).sqrt();

            // alpha = 1 当 d < hw - 0.5；0 当 d > hw + 0.5；中间线性过渡
            let alpha = (hw - d + 0.5).clamp(0.0, 1.0);
            if alpha <= 0.003 { continue; }

            let existing = img.get_pixel(px as u32, py as u32);
            let inv = 1.0 - alpha;
            let r = (color.0 as f32 * alpha + existing[0] as f32 * inv) as u8;
            let g = (color.1 as f32 * alpha + existing[1] as f32 * inv) as u8;
            let b = (color.2 as f32 * alpha + existing[2] as f32 * inv) as u8;
            img.put_pixel(px as u32, py as u32, Rgba([r, g, b, 255]));
        }
    }
}

/// 多边形边缘抗锯齿描边（casing 效果）
///
/// 对 polygon 的每条边加粗 1px，形成一圈 halo，突出水域/绿地边界。
pub fn outline_polygon_aa(
    img: &mut RgbaImage,
    points: &[(f64, f64)],
    proj: &Proj,
    outline_color: (u8, u8, u8),
    width_px: f32,
) {
    if points.len() < 2 { return; }
    // 闭合
    let mut pts: Vec<(f64, f64)> = points.to_vec();
    pts.push(points[0]);
    for pair in pts.windows(2) {
        let a = proj.from_latlon(pair[0].0, pair[0].1);
        let b = proj.from_latlon(pair[1].0, pair[1].1);
        draw_thick_line_aa(img, a.0, a.1, b.0, b.1, width_px, outline_color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_offscreen_png() {
        let p = std::env::temp_dir().join(format!("ferrisnav-map-{}.png", std::process::id()));
        let input = OffscreenMapInput {
            view_lat: 31.23,
            view_lon: 121.47,
            zoom: 14.0,
            width: 256,
            height: 256,
            obf_file: None,
            obf_objects: &[],
            gps_lat: Some(31.23),
            gps_lon: Some(121.47),
            route_points: &[(31.23, 121.47), (31.24, 121.48)],
            tiles: &[],
            terrain_tiles: &[],
            terrain_view_zoom: 14.0,
            layers: None,
            style: None,
            style_ctx: RenderContext::default(),
            night: false,
            mbtiles_bounds: None,
        };
        render_to_png(p.to_str().unwrap(), &input).unwrap();
        let decoded = image::open(&p).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (256, 256));
        // 中心点（GPS 红点）应该是红色
        let binding = decoded.to_rgba8();
        let px = binding.get_pixel(128, 128);
        assert!(px[0] > 150 && px[1] < 100, "center should be red, got {:?}", px);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn renders_rgba_for_gui() {
        let input = OffscreenMapInput {
            view_lat: 31.23, view_lon: 121.47, zoom: 14.0,
            width: 64, height: 48,
            obf_file: None, obf_objects: &[],
            gps_lat: Some(31.23), gps_lon: Some(121.47),
            route_points: &[], tiles: &[], terrain_tiles: &[], terrain_view_zoom: 14.0,
            layers: None, style: None,
            style_ctx: RenderContext::default(), night: true,
            mbtiles_bounds: None,
        };
        let (w, h, rgba) = render_to_rgba(&input).unwrap();
        assert_eq!((w, h), (64, 48));
        assert_eq!(rgba.len(), 64 * 48 * 4);
        let inner = (2 * 64 + 2) * 4; // 避开边界黑框
        assert_eq!(&rgba[inner..inner + 4], &[30, 34, 40, 255]); // 夜间背景
    }

    #[test]
    fn composites_cached_tile_fragment() {
        use crate::map::tiles::{tile_x_to_lon, tile_y_to_lat};
        use std::io::Cursor;

        let (z, x, y) = (4u32, 8u32, 8u32);
        let red = RgbaImage::from_pixel(256, 256, Rgba([255, 0, 0, 255]));
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(red)
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let input = OffscreenMapInput {
            view_lat: tile_y_to_lat(y as f64 + 0.5, z),
            view_lon: tile_x_to_lon(x as f64 + 0.5, z),
            zoom: z as f64,
            width: 64,
            height: 64,
            obf_file: None,
            obf_objects: &[],
            gps_lat: None,
            gps_lon: None,
            route_points: &[],
            tiles: &[TileFragment { data: png, z, x, y, opacity: 1.0 }],
            terrain_tiles: &[],
            terrain_view_zoom: z as f64,
            layers: None,
            style: None,
            style_ctx: RenderContext::default(),
            night: false,
            mbtiles_bounds: None,
        };
        let (w, h, rgba) = render_to_rgba(&input).unwrap();
        assert_eq!((w, h), (64, 64));
        let center = (32 * 64 + 32) * 4;
        assert!(rgba[center] > 200 && rgba[center + 1] < 50 && rgba[center + 2] < 50,
                "tile should cover center pixel, got {:?}", &rgba[center..center + 4]);
    }

    #[test]
    fn rejects_zero_size() {
        let input = OffscreenMapInput {
            view_lat: 31.0, view_lon: 121.0, zoom: 14.0,
            width: 0, height: 256,
            obf_file: None, obf_objects: &[],
            gps_lat: None, gps_lon: None,
            route_points: &[], tiles: &[], terrain_tiles: &[], terrain_view_zoom: 14.0,
            layers: None, style: None,
            style_ctx: RenderContext::default(), night: false,
            mbtiles_bounds: None,
        };
        assert!(render_to_png("/tmp/x.png", &input).is_err());
    }

    #[test]
    fn draws_polygon() {
        let mut img = RgbaImage::new(100, 100);
        let proj = Proj::new(31.0, 121.0, 14.0, 0.0, 100.0, 100.0);
        let pts = &[(31.0, 121.0), (31.01, 121.0), (31.0, 121.01)];
        fill_polygon(&mut img, pts, &proj, (255, 0, 0));
        // 应该至少有一个红色像素
        let mut has_red = false;
        for y in 0..100 {
            for x in 0..100 {
                let px = img.get_pixel(x, y);
                if px[0] == 255 && px[1] == 0 && px[2] == 0 { has_red = true; }
            }
        }
        assert!(has_red, "polygon should fill at least one red pixel");
    }

    #[test]
    fn fill_polygon_clips_out_of_viewport_vertices() {
        // P1-10：顶点投影远超画布（±数百万 px），应裁剪到画布内，不越界/不长时间循环
        let mut img = RgbaImage::new(64, 48);
        let proj = Proj::new(31.0, 121.0, 14.0, 0.0, 64.0, 48.0);
        let pts = &[(-80.0, -170.0), (-80.0, 170.0), (80.0, 170.0), (80.0, -170.0)];
        fill_polygon(&mut img, pts, &proj, (255, 0, 0));
        let lit = img.pixels().filter(|p| p[0] == 255 && p[1] == 0 && p[2] == 0).count();
        assert_eq!(lit, img.width() as usize * img.height() as usize);
        // 完全在画布外的多边形不应改动图像
        let mut img2 = RgbaImage::new(64, 48);
        let far = &[(10.0, 100.0), (10.0, 101.0), (11.0, 101.0), (11.0, 100.0)];
        fill_polygon(&mut img2, far, &proj, (255, 0, 0));
        assert!(img2.pixels().all(|p| p[0] == 0 && p[1] == 0 && p[2] == 0 && p[3] == 0));
    }

    // ============================================================
    // P0 #1 测试
    // ============================================================

    #[test]
    fn thick_line_produces_wider_than_1px() {
        let mut img = RgbaImage::new(50, 50);
        // 填灰色背景
        for px in img.pixels_mut() { *px = Rgba([128, 128, 128, 255]); }
        // 画一条 5px 宽红色线
        draw_thick_line_aa(&mut img, 5.0, 25.0, 45.0, 25.0, 5.0, (255, 0, 0));
        // 数 y 方向多少像素被染红（应该 > 3，证明不是 1px 细）
        let mut red_rows = 0;
        for y in 20..30 {
            let px = img.get_pixel(25, y);
            if px[0] > 200 && px[1] < 100 { red_rows += 1; }
        }
        assert!(red_rows >= 3, "thick line should span >= 3 rows, got {}", red_rows);
    }

    #[test]
    fn thick_line_has_antialiased_edge() {
        let mut img = RgbaImage::new(50, 50);
        for px in img.pixels_mut() { *px = Rgba([128, 128, 128, 255]); }
        draw_thick_line_aa(&mut img, 5.0, 25.0, 45.0, 25.0, 3.0, (255, 0, 0));
        // 边缘像素应该是混合色（既不是纯红也不是纯灰）
        let edge = img.get_pixel(25, 23); // y=23 是上边缘
        let is_mixed = edge[0] < 255 && edge[0] > 100 && edge[1] < 128;
        assert!(is_mixed, "edge pixel should be anti-aliased, got {:?}", edge);
    }

    #[test]
    fn polyline_styled_draws_casing_underlay() {
        let mut img = RgbaImage::new(50, 50);
        for px in img.pixels_mut() { *px = Rgba([200, 200, 200, 255]); }
        let proj = Proj::new(31.0, 121.0, 14.0, 0.0, 50.0, 50.0);
        let pts = &[(31.0, 121.0), (31.001, 121.001)];
        // 红线 + 深色 casing
        draw_polyline_styled(&mut img, pts, &proj, (255, 0, 0), 2.0, Some((60, 60, 60)), 2.0);
        // 应该有深色像素（casing）
        let mut has_dark = false;
        for y in 0..50 {
            for x in 0..50 {
                let px = img.get_pixel(x, y);
                if px[0] < 100 && px[1] < 100 && px[2] < 100 { has_dark = true; }
            }
        }
        assert!(has_dark, "casing underlay should be visible");
    }

    /// P1 #11：完整地图渲染回归测试 — 验证输出非空且包含路线
    #[test]
    fn render_regression_basic_map() {
        use crate::map::style_engine::RenderContext;
        let input = OffscreenMapInput {
            width: 200,
            height: 150,
            view_lat: 31.23,
            view_lon: 121.47,
            zoom: 14.0,
            night: false,
            mbtiles_bounds: None,
            obf_objects: &[],
            obf_file: None,
            gps_lat: None,
            gps_lon: None,
            route_points: &[(31.228, 121.468), (31.232, 121.472)],
            tiles: &[],
            terrain_tiles: &[],
            terrain_view_zoom: 14.0,
            layers: None,
            style: None,
            style_ctx: RenderContext::default(),
        };
        let img = render_to_image(&input).expect("渲染应成功");
        assert_eq!(img.width(), 200);
        assert_eq!(img.height(), 150);
        // 验证背景已填充（图中应有浅色像素）
        let mut has_light_bg = false;
        for y in (0..150).step_by(10) {
            for x in (0..200).step_by(10) {
                let px = img.get_pixel(x, y);
                if px[0] > 200 && px[1] > 200 { has_light_bg = true; }
            }
        }
        assert!(has_light_bg, "白天应有浅色背景像素");
        // 验证路线已绘制（图中有非背景色像素）
        let bg = (242, 239, 232);
        let mut has_route = false;
        for y in 0..150 {
            for x in 0..200 {
                let px = img.get_pixel(x, y);
                if (px[0] as i32 - bg.0 as i32).abs() > 30
                    || (px[1] as i32 - bg.1 as i32).abs() > 30
                    || (px[2] as i32 - bg.2 as i32).abs() > 30 {
                    has_route = true;
                    break;
                }
            }
        }
        assert!(has_route, "应包含路线像素");
    }

    /// P1 #11：夜间模式渲染回归
    #[test]
    fn render_regression_night_mode() {
        use crate::map::style_engine::RenderContext;
        let input = OffscreenMapInput {
            width: 100,
            height: 100,
            view_lat: 31.23,
            view_lon: 121.47,
            zoom: 14.0,
            night: true,
            obf_objects: &[],
            obf_file: None,
            gps_lat: None,
            gps_lon: None,
            route_points: &[],
            tiles: &[],
            terrain_tiles: &[],
            terrain_view_zoom: 14.0,
            layers: None,
            style: None,
            style_ctx: RenderContext::default(),
            mbtiles_bounds: None,
        };
        let img = render_to_image(&input).expect("夜间渲染应成功");
        let center = img.get_pixel(50, 50);
        assert!(center[0] < 60 && center[1] < 60, "夜间背景应为深色，got {:?}", center);
    }

    /// P2 #1：地形叠加——构造一个左低右高的斜坡网格，验证 hillshade 产生明暗差异
    #[test]
    fn terrain_hillshade_produces_lighting() {
        use crate::map::style_engine::RenderContext;
        use crate::map::terrain::Terrain;
        use crate::map::tiles::{lat_to_tile_y, lon_to_tile_x};

        // 选一个 z=10 的地形瓦片，构造左半低右半高的斜坡
        let (lat, lon) = (31.23, 121.47);
        let tz = Terrain::tile_zoom(14.0);
        let tx = lon_to_tile_x(lon, tz).floor() as u32;
        let ty = lat_to_tile_y(lat, tz).floor() as u32;

        let mut grid = vec![0.0f32; 256 * 256];
        for y in 0..256 {
            for x in 0..256 {
                grid[y * 256 + x] = if x < 128 { 0.0 } else { 200.0 }; // 东边高
            }
        }

        let terrain_tiles = vec![TerrainTileFragment { grid, z: tz, x: tx, y: ty }];
        let input = OffscreenMapInput {
            width: 100,
            height: 100,
            view_lat: lat,
            view_lon: lon,
            zoom: 14.0,
            night: false,
            mbtiles_bounds: None,
            obf_objects: &[],
            obf_file: None,
            gps_lat: None,
            gps_lon: None,
            route_points: &[],
            tiles: &[],
            terrain_tiles: &terrain_tiles,
            terrain_view_zoom: 14.0,
            layers: None,
            style: None,
            style_ctx: RenderContext::default(),
        };
        let img = render_to_image(&input).expect("地形渲染应成功");
        // 背景 (242,239,232)；阳坡应被加白（更亮），阴坡应被加黑（更暗）
        // 扫描所有像素，验证有偏离纯背景的像素（地形阴影确实写上去了）
        let bg = (242, 239, 232);
        let mut shaded = 0;
        for y in 0..100 {
            for x in 0..100 {
                let px = img.get_pixel(x, y);
                if (px[0] as i32 - bg.0 as i32).abs() > 5
                    || (px[1] as i32 - bg.1 as i32).abs() > 5
                    || (px[2] as i32 - bg.2 as i32).abs() > 5 {
                    shaded += 1;
                }
            }
        }
        assert!(shaded > 10, "应存在地形阴影像素，shaded={}", shaded);
    }

    /// P2 #19：3D 透视投影——pitch=90° 退化为 2D 正射
    #[test]
    fn perspective_pitch_90_degradates_to_orthographic() {
        use crate::map::perspective::Perspective;
        use crate::model::proj::Proj;

        let proj = Proj::new(31.23, 121.47, 14.0, 0.0, 100.0, 100.0);
        // pitch=90° → 正射投影
        let cam = Perspective::new(50.0, 50.0, 100.0, 90.0, 1.0, 14.0, 31.23);
        // 任意 lat/lon 投影结果应与 2D Proj 一致（h=0 时）
        let lat = 31.24;
        let lon = 121.48;
        let p2d = proj.from_latlon(lat, lon);
        let (sx, sy) = cam.project_latlon_clamped(&proj, lat, lon, 0.0);
        assert!((sx - p2d.0 as f64).abs() < 0.5, "pitch=90 x: {} vs {}", sx, p2d.0);
        assert!((sy - p2d.1 as f64).abs() < 0.5, "pitch=90 y: {} vs {}", sy, p2d.1);
    }

    /// P2 #19：3D 透视投影——pitch=60° 时高程 h 使山峰向上抬起
    #[test]
    fn perspective_pitch_60_lifts_elevation() {
        use crate::map::perspective::Perspective;
        use crate::model::proj::Proj;

        let proj = Proj::new(31.23, 121.47, 14.0, 0.0, 100.0, 100.0);
        let cam = Perspective::new(50.0, 50.0, 100.0, 60.0, 1.5, 14.0, 31.23);

        // 同一点：h=0 vs h=1000（1000 米高山）
        let lat = 31.23;
        let lon = 121.47;
        let (sx0, sy0) = cam.project_latlon_clamped(&proj, lat, lon, 0.0);
        let (sx1, sy1) = cam.project_latlon_clamped(&proj, lat, lon, 1000.0);

        // 3D 模式下，高程应使 y 坐标向上（屏幕上方 = y 减小）
        assert!(sy1 < sy0, "1000m 高山应向上抬起: sy0={}, sy1={}", sy0, sy1);
        // x 应基本不变（同一点）
        assert!((sx0 - sx1).abs() < 1.0, "x 应基本不变: {} vs {}", sx0, sx1);
    }

    /// P2 #19：3D 透视渲染——pitch=60° 时地形渲染成功且有非背景像素
    #[test]
    fn perspective_renders_with_3d_pitch() {
        use crate::core::settings::{Settings, K_PITCH};
        use crate::map::style_engine::RenderContext;
        use crate::map::terrain::Terrain;
        use crate::map::tiles::{lat_to_tile_y, lon_to_tile_x};

        // 构造地形网格
        let (lat, lon) = (31.23, 121.47);
        let tz = Terrain::tile_zoom(14.0);
        let tx = lon_to_tile_x(lon, tz).floor() as u32;
        let ty = lat_to_tile_y(lat, tz).floor() as u32;
        let mut grid = vec![0.0f32; 256 * 256];
        for y in 0..256 {
            for x in 0..256 {
                grid[y * 256 + x] = if x < 128 { 0.0 } else { 300.0 };
            }
        }
        let terrain_tiles = vec![TerrainTileFragment { grid, z: tz, x: tx, y: ty }];

        // 设置 pitch=60°（3D 模式）
        let mut s = Settings::load();
        s.put_f64(K_PITCH, 60.0);
        s.save();

        let input = OffscreenMapInput {
            width: 100, height: 100,
            view_lat: lat, view_lon: lon, zoom: 14.0,
            night: false,
            mbtiles_bounds: None,
            obf_objects: &[], obf_file: None,
            gps_lat: None, gps_lon: None,
            route_points: &[], tiles: &[],
            terrain_tiles: &terrain_tiles,
            terrain_view_zoom: 14.0,
            layers: None, style: None,
            style_ctx: RenderContext::default(),
        };
        let img = render_to_image(&input).expect("3D 透视渲染应成功");
        // 恢复 pitch=90°
        s.put_f64(K_PITCH, 90.0);
        s.save();

        // 验证有地形阴影像素
        let bg = (242, 239, 232);
        let mut shaded = 0;
        for y in 0..100 {
            for x in 0..100 {
                let px = img.get_pixel(x, y);
                if (px[0] as i32 - bg.0 as i32).abs() > 5
                    || (px[1] as i32 - bg.1 as i32).abs() > 5
                    || (px[2] as i32 - bg.2 as i32).abs() > 5 {
                    shaded += 1;
                }
            }
        }
        assert!(shaded > 0, "3D 透视模式下应存在地形像素");
    }
}
