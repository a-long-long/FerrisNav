// 瓦片/地形渲染层：对齐 nav-desktop render/TileLayer.java + TerrainLayer.java
// 把下载好的 PNG 解码成 egui 纹理，按 Web Mercator 铺到屏幕；地形阴影/等高线叠加。
// 网络 IO 全部交给 tiles::Downloader 后台线程池，UI 线程只读缓存。

use crate::map::terrain::{self, Terrain};
use crate::map::tiles::{lat_to_tile_y, lon_to_tile_x, Downloader, TileCache};
use eframe::egui;
use std::collections::{HashMap, HashSet};

/// 图层渲染器（纹理缓存 + 后台下载）
pub struct LayerRenderer {
    pub tiles: TileCache,
    pub terrain: Terrain,
    downloader: Downloader,
    textures: HashMap<(String, u32, u32, u32), egui::TextureHandle>,
    last_done: usize,
    hill_params: Option<(f64, f64)>,
    contours: HashMap<(u32, u32, u32, i32), Vec<(f64, bool, Vec<(f32, f32, f32, f32)>)>>,
}

impl LayerRenderer {
    pub fn new() -> Self {
        Self {
            tiles: TileCache::new(),
            terrain: Terrain::new(),
            downloader: Downloader::new(),
            textures: HashMap::new(),
            last_done: 0,
            hill_params: None,
            contours: HashMap::new(),
        }
    }

    /// 本帧是否有新瓦片下载完成（调用方据此请求 repaint）
    pub fn poll_downloads(&mut self) -> bool {
        let done = self.downloader.done_count();
        if done == self.last_done { return false; }
        self.last_done = done;
        true
    }

    /// 铺 XYZ 瓦片（对齐 TileLayer.paintTiles）
    pub fn paint_tiles(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        rect: egui::Rect,
        source_id: &str,
        view_lat: f64, view_lon: f64, zoom: f64,
    ) {
        let source = match self.tiles.source(source_id) { Some(s) => s.clone(), None => return };
        let tz = (zoom.round() as i32).clamp(source.min_z as i32, source.max_z as i32) as u32;
        let n = 1u64 << tz;
        let center_x = lon_to_tile_x(view_lon, tz);
        let center_y = lat_to_tile_y(view_lat, tz);
        let px_per_tile = 256.0 * 2f64.powf(zoom - tz as f64);
        let cx_px = center_x * 256.0;
        let cy_px = center_y * 256.0;
        let midx = rect.center().x as f64;
        let midy = rect.center().y as f64;
        let (x0, x1, y0, y1) = visible_tiles(rect, center_x, center_y, midx, midy, px_per_tile);
        let mut drawn_parents: HashSet<(String, u32, u32, u32)> = HashSet::new();
        for x in x0..=x1 {
            for y in y0..=y1 {
                if x < 0 || y < 0 || (x as u64) >= n || (y as u64) >= n { continue; } // 不做环绕
                let (x, y) = (x as u32, y as u32);
                let (png, ptz, px, py) = match self.tiles.get_cached(source_id, tz, x, y) {
                    Some(d) => (d, tz, x, y),
                    None => {
                        self.tiles.queue(&mut self.downloader, source_id, tz, x, y);
                        match self.tiles.parent_cached(source_id, tz, x, y) {
                            Some((d, pz, ppx, ppy)) => {
                                let key = (source_id.to_string(), pz, ppx, ppy);
                                if !drawn_parents.insert(key) { continue; }
                                (d, pz, ppx, ppy)
                            }
                            None => continue,
                        }
                    }
                };
                let key = (source_id.to_string(), ptz, px, py);
                let tex = match self.textures.entry(key) {
                    std::collections::hash_map::Entry::Occupied(e) => e.get().clone(),
                    std::collections::hash_map::Entry::Vacant(e) => {
                        let img = match image::load_from_memory(&png) {
                            Ok(i) => i.to_rgba8(),
                            Err(_) => continue,
                        };
                        let (w, h) = (img.width() as usize, img.height() as usize);
                        let pixels = img.into_raw();
                        let color = egui::ColorImage::from_rgba_unmultiplied([w, h], &pixels);
                        let t = ctx.load_texture(
                            format!("tile_{}_{}_{}_{}", source_id, ptz, px, py), color,
                            egui::TextureOptions::LINEAR);
                        e.insert(t.clone());
                        t
                    }
                };
                let scale = px_per_tile / 256.0;
                let parent_scale = 2f64.powi(tz as i32 - ptz as i32);
                let sx = midx + (px as f64 * 256.0 * parent_scale - cx_px) * scale;
                let sy = midy + (py as f64 * 256.0 * parent_scale - cy_px) * scale;
                let sw = px_per_tile * parent_scale;
                let tr = egui::Rect::from_min_size(
                    egui::pos2(sx as f32, sy as f32), egui::vec2(sw as f32, sw as f32));
                let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                painter.image(tex.id(), tr, uv, egui::Color32::WHITE);
            }
        }
    }

    /// 绘制地形阴影（Horn 1981）与等高线（对齐 TerrainLayer.drawTerrain）
    pub fn paint_terrain(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        rect: egui::Rect,
        view_lat: f64, view_lon: f64, zoom: f64,
        show_hillshade: bool, show_contours: bool,
        strength: f64, zf: f64,
    ) {
        if !show_hillshade && !show_contours { return; }
        if self.contours.len() > 64 { self.contours.clear(); }
        // 强度/夸张系数变化 → 阴影纹理失效（等高线即时计算无需失效）
        if self.hill_params != Some((strength, zf)) {
            self.hill_params = Some((strength, zf));
            self.textures.retain(|k, _| k.0 != "__hillshade__");
        }
        let tz = Terrain::tile_zoom(zoom);
        let center_x = lon_to_tile_x(view_lon, tz);
        let center_y = lat_to_tile_y(view_lat, tz);
        let px_per_tile = 256.0 * 2f64.powf(zoom - tz as f64);
        let cx_px = center_x * 256.0;
        let cy_px = center_y * 256.0;
        let midx = rect.center().x as f64;
        let midy = rect.center().y as f64;
        let (x0, x1, y0, y1) = visible_tiles(rect, center_x, center_y, midx, midy, px_per_tile);
        let (minor, major) = terrain::contour_interval(zoom);
        let m_per_px = 40075016.686 * view_lat.to_radians().cos() / (2f64.powf(zoom) * 256.0);
        let cell = 2.0 * m_per_px; // step=2px

        for x in x0..=x1 {
            for y in y0..=y1 {
                if x < 0 || y < 0 { continue; }
                let (x, y) = (x as u32, y as u32);
                let grid = match self.terrain.tile_cached(tz, x, y) {
                    Some(g) => g,
                    None => {
                        self.terrain.queue(&mut self.downloader, tz, x, y);
                        continue;
                    }
                };
                let scale = px_per_tile / 256.0;
                let sx = midx + (x as f64 * 256.0 - cx_px) * scale;
                let sy = midy + (y as f64 * 256.0 - cy_px) * scale;
                let tr = egui::Rect::from_min_size(
                    egui::pos2(sx as f32, sy as f32), egui::vec2(px_per_tile as f32, px_per_tile as f32));

                // 1. Hillshade → 灰度 RGBA 纹理（按瓦片坐标缓存）
                if show_hillshade {
                    let key = ("__hillshade__".to_string(), tz, x, y);
                    let tex = match self.textures.entry(key) {
                        std::collections::hash_map::Entry::Occupied(e) => e.get().clone(),
                        std::collections::hash_map::Entry::Vacant(e) => {
                            let shade = terrain::hillshade(&grid, cell, strength, zf);
                            let mut pixels = Vec::with_capacity(256 * 256 * 4);
                            for v in shade {
                                let a = (v.abs() * 255.0).clamp(0.0, 255.0) as u8;
                                let c = if v >= 0.0 { [255, 255, 255, a] } else { [0, 0, 0, a] };
                                pixels.extend_from_slice(&c);
                            }
                            let img = egui::ColorImage::from_rgba_unmultiplied([256, 256], &pixels);
                            let t = ctx.load_texture("hillshade", img, egui::TextureOptions::LINEAR);
                            e.insert(t.clone());
                            t
                        }
                    };
                    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                    painter.image(tex.id(), tr, uv, egui::Color32::WHITE);
                }

                // 2. 等高线（marching squares，几何按瓦片+zoom 缓存，避免每帧 2.6M 次采样）
                if show_contours {
                    let ckey = (tz, x, y, zoom.round() as i32);
                    let levels = match self.contours.entry(ckey) {
                        std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                        std::collections::hash_map::Entry::Vacant(e) => {
                            let mut min_e = f64::INFINITY;
                            let mut max_e = f64::NEG_INFINITY;
                            for &v in &grid {
                                if v.is_finite() { min_e = min_e.min(v as f64); max_e = max_e.max(v as f64); }
                            }
                            let mut out = Vec::new();
                            if min_e.is_finite() && max_e.is_finite() {
                                let mut level = (min_e / minor).ceil() * minor;
                                let mut count = 0;
                                while level <= max_e && count < 40 {
                                    let is_major = (level % major).abs() < 1e-6;
                                    let segs = terrain::contour_segments(&grid, level);
                                    if !segs.is_empty() { out.push((level, is_major, segs)); }
                                    level += minor;
                                    count += 1;
                                }
                            }
                            e.insert(out)
                        }
                    };
                    for (_, is_major, segs) in levels.iter() {
                        let color = if *is_major {
                            egui::Color32::from_rgba_unmultiplied(0x8A, 0x5A, 0x2B, 0xAA)
                        } else {
                            egui::Color32::from_rgba_unmultiplied(0x9C, 0x56, 0x15, 0x55)
                        };
                        let width = if *is_major { 1.2 } else { 0.7 };
                        for &(x1, y1, x2, y2) in segs {
                            let p1 = egui::pos2(
                                (sx + x1 as f64 / 256.0 * px_per_tile) as f32,
                                (sy + y1 as f64 / 256.0 * px_per_tile) as f32);
                            let p2 = egui::pos2(
                                (sx + x2 as f64 / 256.0 * px_per_tile) as f32,
                                (sy + y2 as f64 / 256.0 * px_per_tile) as f32);
                            painter.line_segment([p1, p2], egui::Stroke::new(width, color));
                        }
                    }
                }
            }
        }
    }

    /// 清除纹理缓存（换源时）
    pub fn clear_textures(&mut self) { self.textures.clear(); }
}

impl Default for LayerRenderer { fn default() -> Self { Self::new() } }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::proj::Proj;

    #[test]
    fn tile_position_matches_proj_at_fractional_zoom() {
        let (lat, lon, zoom) = (31.2304, 121.4737, 14.7);
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1200.0, 800.0));
        let tz = 14u32;
        let center_x = lon_to_tile_x(lon, tz);
        let center_y = lat_to_tile_y(lat, tz);
        let px_per_tile = 256.0 * 2f64.powf(zoom - tz as f64);
        let cx_px = center_x * 256.0;
        let cy_px = center_y * 256.0;
        let midx = rect.center().x as f64;
        let midy = rect.center().y as f64;
        let scale = px_per_tile / 256.0;
        let (tx, ty) = (center_x.floor() as u32, center_y.floor() as u32);
        let sx = midx + (tx as f64 * 256.0 - cx_px) * scale;
        let sy = midy + (ty as f64 * 256.0 - cy_px) * scale;
        let tile_lon = crate::map::tiles::tile_x_to_lon(tx as f64, tz);
        let tile_lat = crate::map::tiles::tile_y_to_lat(ty as f64, tz);
        let proj = Proj::new(lat, lon, zoom, 0.0, rect.width(), rect.height());
        let p = proj.from_latlon(tile_lat, tile_lon);
        assert!((p.0 as f64 - sx).abs() < 1.0, "屏幕 X 偏差: proj={} tile={}", p.0, sx);
        assert!((p.1 as f64 - sy).abs() < 1.0, "屏幕 Y 偏差: proj={} tile={}", p.1, sy);
    }

    #[test]
    fn visible_range_covers_center_and_viewport() {
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1200.0, 800.0));
        let (lon, lat, zoom) = (121.4737, 31.2304, 14.7);
        let tz = 14u32;
        let center_x = lon_to_tile_x(lon, tz);
        let center_y = lat_to_tile_y(lat, tz);
        let px = 256.0 * 2f64.powf(zoom - tz as f64);
        let (x0, x1, y0, y1) = visible_tiles(
            rect, center_x, center_y, rect.center().x as f64, rect.center().y as f64, px);
        assert!((x0 as f64) <= center_x && (x1 as f64) >= center_x);
        assert!((y0 as f64) <= center_y && (y1 as f64) >= center_y);
        assert!(x1 - x0 >= 4 && y1 - y0 >= 3, "范围 {}..{} {}..{}", x0, x1, y0, y1);
    }
}

/// 可见瓦片索引范围
fn visible_tiles(rect: egui::Rect, center_x: f64, center_y: f64, midx: f64, midy: f64, px: f64) -> (i64, i64, i64, i64) {
    (
        ((rect.left() as f64 - midx) / px + center_x).floor() as i64,
        ((rect.right() as f64 - midx) / px + center_x).ceil() as i64,
        ((rect.top() as f64 - midy) / px + center_y).floor() as i64,
        ((rect.bottom() as f64 - midy) / px + center_y).ceil() as i64,
    )
}

