// 地形图层：对齐 nav-desktop data/Terrain*.java
// 高程源：AWS Terrarium PNG（h=R*256+G+B/256-32768）
// 阴影：Horn 1981 光照模型（az=315°, alt=45°）
// 等高线：marching squares + 按 zoom 的间隔表

use crate::map::tiles::TileCache;
use crate::model::proj::{lon_to_x31, lat_to_y31};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

const TERRAIN_URL: &str = "https://s3.amazonaws.com/elevation-tiles-prod/terrarium/{z}/{x}/{y}.png";

/// 高程瓦片缓存（对齐 TerrainTiles）
pub struct Terrain {
    pub cache: TileCache,
    mem: HashMap<(u32, u32, u32), Vec<f32>>,
    failed: std::collections::HashSet<(u32, u32, u32)>,
}

impl Terrain {
    pub fn new() -> Self {
        let mut cache = TileCache::new();
        let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME"))
            .unwrap_or_else(|_| ".".to_string());
        cache.dir = PathBuf::from(home).join(".navdesktop").join("terrain");
        let _ = fs::create_dir_all(&cache.dir);
        Self { cache, mem: HashMap::new(), failed: std::collections::HashSet::new() }
    }

    /// 地形瓦片 zoom = clamp(round(viewZoom) - 1, 0, 12)（对齐 Terrain.tileZoom）
    pub fn tile_zoom(zoom: f64) -> u32 {
        ((zoom.round() as i32) - 1).clamp(0, 12) as u32
    }

    fn cache_path(&self, z: u32, x: u32, y: u32) -> PathBuf {
        self.cache.dir.join(z.to_string()).join(format!("{}_{}.png", x, y))
    }

    /// 取 256×256 高程数组（对齐 TerrainTiles.pixels）
    pub fn tile(&mut self, z: u32, x: u32, y: u32) -> Option<Vec<f32>> {
        let key = (z, x, y);
        if let Some(v) = self.mem.get(&key) { return Some(v.clone()); }
        if self.failed.contains(&key) { return None; }
        let path = self.cache_path(z, x, y);
        let png = if let Ok(d) = fs::read(&path) { Some(d) } else {
            let url = TERRAIN_URL.replace("{z}", &z.to_string())
                .replace("{x}", &x.to_string()).replace("{y}", &y.to_string());
            match super::tiles::download(&url) {
                Some(d) => {
                    if let Some(p) = path.parent() { let _ = fs::create_dir_all(p); }
                    let tmp = path.with_extension("png.tmp");
                    if fs::write(&tmp, &d).is_ok() {
                        let _ = fs::remove_file(&path);
                        let _ = fs::rename(&tmp, &path);
                    }
                    Some(d)
                }
                None => None,
            }
        };
        match png.and_then(|d| decode_terrarium(&d)) {
            Some(v) => { self.mem.insert(key, v.clone()); Some(v) }
            None => { self.failed.insert(key); None }
        }
    }

    /// 只读缓存的高程瓦片（UI 线程专用，绝不触发网络 IO）
    pub fn tile_cached(&mut self, z: u32, x: u32, y: u32) -> Option<Vec<f32>> {
        let key = (z, x, y);
        if let Some(v) = self.mem.get(&key) { return Some(v.clone()); }
        if self.failed.contains(&key) { return None; }
        let png = fs::read(self.cache_path(z, x, y)).ok()?;
        let v = decode_terrarium(&png)?;
        self.mem.insert(key, v.clone());
        Some(v)
    }

    /// 只读缓存的高程采样（UI 线程专用，绝不触发网络 IO）
    pub fn height_at_cached(&mut self, lat: f64, lon: f64, view_zoom: f64) -> Option<f32> {
        let z = Self::tile_zoom(view_zoom);
        let tx = crate::map::tiles::lon_to_tile_x(lon, z);
        let ty = crate::map::tiles::lat_to_tile_y(lat, z);
        let xi = tx.floor() as u32;
        let yi = ty.floor() as u32;
        let fx = tx - xi as f64;
        let fy = ty - yi as f64;
        let tile = self.tile_cached(z, xi, yi)?;
        bilinear(&tile, fx, fy)
    }

    /// 把地形瓦片下载交给后台线程池
    pub fn queue(&self, dl: &mut super::tiles::Downloader, z: u32, x: u32, y: u32) {
        if self.failed.contains(&(z, x, y)) { return; }
        let url = TERRAIN_URL.replace("{z}", &z.to_string())
            .replace("{x}", &x.to_string()).replace("{y}", &y.to_string());
        dl.request(url, self.cache_path(z, x, y));
    }

    /// 采样某经纬度的高程（米）：全局像素双线性插值（对齐 TerrainSampling）
    pub fn height_at(&mut self, lat: f64, lon: f64, view_zoom: f64) -> Option<f32> {
        let z = Self::tile_zoom(view_zoom);
        let tx = crate::map::tiles::lon_to_tile_x(lon, z);
        let ty = crate::map::tiles::lat_to_tile_y(lat, z);
        let xi = tx.floor() as u32; let yi = ty.floor() as u32;
        let fx = tx - xi as f64; let fy = ty - yi as f64;
        let tile = self.tile(z, xi, yi)?;
        bilinear(&tile, fx, fy)
    }
}

/// Terrarium PNG 解码：h = R*256 + G + B/256 - 32768
pub fn decode_terrarium(png: &[u8]) -> Option<Vec<f32>> {
    use image::GenericImageView;
    let img = image::load_from_memory(png).ok()?;
    let (w, h) = img.dimensions();
    let rgba = img.to_rgba8();
    let mut out = Vec::with_capacity((w * h) as usize);
    for p in rgba.pixels() {
        let elev = p[0] as f32 * 256.0 + p[1] as f32 + p[2] as f32 / 256.0 - 32768.0;
        out.push(elev);
    }
    Some(out)
}

fn bilinear(grid: &[f32], fx: f64, fy: f64) -> Option<f32> {
    if grid.len() != 256 * 256 { return None; }
    let x = (fx * 255.0).clamp(0.0, 255.0);
    let y = (fy * 255.0).clamp(0.0, 255.0);
    let x0 = x.floor() as usize; let y0 = y.floor() as usize;
    let x1 = (x0 + 1).min(255); let y1 = (y0 + 1).min(255);
    let dx = x - x0 as f64; let dy = y - y0 as f64;
    let a = grid[y0 * 256 + x0] as f64;
    let b = grid[y0 * 256 + x1] as f64;
    let c = grid[y1 * 256 + x0] as f64;
    let d = grid[y1 * 256 + x1] as f64;
    Some((a * (1.0 - dx) * (1.0 - dy) + b * dx * (1.0 - dy)
        + c * (1.0 - dx) * dy + d * dx * dy) as f32)
}

/// Horn 1981 光照强度（对齐 TerrainHillshade.hillshade）
/// az=315°, alt=45°, 返回 [-1,1]，平坦=0（透明），正=阳坡，负=阴坡
pub fn hillshade(grid: &[f32], cell: f64, strength: f64, zf: f64) -> Vec<f32> {
    let mut out = vec![0.0f32; grid.len()];
    if grid.len() != 256 * 256 { return out; }
    let az = 315.0f64.to_radians();
    let alt = 45.0f64.to_radians();
    let cos_z = alt.sin(); // sin(altitude)
    let sin_z = alt.cos();
    for y in 1..255 {
        for x in 1..255 {
            let i = y * 256 + x;
            // 中心差分求梯度（Horn 3x3 加权）
            let a = grid[(y - 1) * 256 + (x - 1)];
            let b = grid[(y - 1) * 256 + x];
            let c = grid[(y - 1) * 256 + (x + 1)];
            let d = grid[y * 256 + (x - 1)];
            let f = grid[y * 256 + (x + 1)];
            let g = grid[(y + 1) * 256 + (x - 1)];
            let h = grid[(y + 1) * 256 + x];
            let k = grid[(y + 1) * 256 + (x + 1)];
            let gx = (c as f64 + 2.0 * f as f64 + k as f64) - (a as f64 + 2.0 * d as f64 + g as f64);
            let gy = (g as f64 + 2.0 * h as f64 + k as f64) - (a as f64 + 2.0 * b as f64 + c as f64);
            let dzdx = gx / (8.0 * cell) * zf;
            let dzdy = gy / (8.0 * cell) * zf;
            let slope = dzdx.hypot(dzdy).atan();
            let aspect = (-dzdx).atan2(dzdy);
            let l = cos_z * slope.cos() + sin_z * slope.sin() * (az - aspect).cos();
            // 平坦处 l≈cos_z → 0（透明）；只在有坡度时叠加明暗，避免平原被整体洗白
            out[i] = ((l - cos_z) * 2.5 * strength) as f32;
        }
    }
    out
}

/// 等高线间隔表（对齐 TerrainContours.interval）：(次, 主) 米
pub fn contour_interval(zoom: f64) -> (f64, f64) {
    let z = zoom.round() as i32;
    match z {
        z if z < 8 => (500.0, 1000.0),
        8..=9 => (200.0, 1000.0),
        10..=11 => (100.0, 500.0),
        12 => (50.0, 200.0),
        13..=14 => (20.0, 100.0),
        _ => (10.0, 50.0),
    }
}

/// marching squares 从高程网格提取一条等高线段的简化实现
/// 返回线段列表（每塔 (x1,y1,x2,y2)，网格局部坐标 0..255）
pub fn contour_segments(grid: &[f32], level: f64) -> Vec<(f32, f32, f32, f32)> {
    let mut segs = Vec::new();
    if grid.len() != 256 * 256 { return segs; }
    let interp = |v1: f32, v2: f32| -> f32 {
        let d = v2 as f64 - v1 as f64;
        if d.abs() < 1e-6 { 0.5 } else { ((level - v1 as f64) / d).clamp(0.0, 1.0) as f32 }
    };
    let mut push = |a: (f32, f32), b: (f32, f32)| segs.push((a.0, a.1, b.0, b.1));
    for y in 0..255 {
        for x in 0..255 {
            let tl = grid[y * 256 + x];
            let tr = grid[y * 256 + x + 1];
            let bl = grid[(y + 1) * 256 + x];
            let br = grid[(y + 1) * 256 + x + 1];
            let mask = (tl as f64 > level) as u8 | ((tr as f64 > level) as u8) << 1
                     | ((br as f64 > level) as u8) << 2 | ((bl as f64 > level) as u8) << 3;
            if mask == 0 || mask == 15 { continue; }
            // 四条边的交点（存在时）
            let top = (x as f32 + interp(tl, tr), y as f32);
            let right = (x as f32 + 1.0, y as f32 + interp(tr, br));
            let bottom = (x as f32 + interp(bl, br), y as f32 + 1.0);
            let left = (x as f32, y as f32 + interp(tl, bl));
            match mask {
                1 | 14 => { push(left, top); }
                2 | 13 => { push(top, right); }
                3 | 12 => { push(left, right); }
                4 | 11 => { push(right, bottom); }
                5 => { push(left, top); push(right, bottom); }
                6 | 9 => { push(top, bottom); }
                7 | 8 => { push(left, bottom); }
                10 => { push(left, bottom); push(top, right); }
                _ => {}
            }
        }
    }
    segs
}

/// 31级坐标 → 经纬度（供渲染时定位瓦片，复用 proj 的函数）
pub fn merc_lat(y31: i32) -> f64 { crate::model::proj::y31_to_lat(y31 as f64) }
pub fn merc_lon(x31: i32) -> f64 { crate::model::proj::x31_to_lon(x31 as f64) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn terrarium_decode() {
        // 构造一个 1x1 PNG（R=128,G=0,B=0 → 128*256-32768=0）
        use image::{ImageBuffer, Rgba};
        let img: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_pixel(1, 1, Rgba([128, 0, 0, 255]));
        let mut buf = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img).write_to(&mut buf, image::ImageFormat::Png).unwrap();
        let buf = buf.into_inner();
        let v = decode_terrarium(&buf).unwrap();
        assert_eq!(v.len(), 1);
        assert!(v[0].abs() < 0.01, "elev={}", v[0]);
    }
    #[test]
    fn interval_by_zoom() {
        assert_eq!(contour_interval(7.0), (500.0, 1000.0));
        assert_eq!(contour_interval(10.0), (100.0, 500.0));
        assert_eq!(contour_interval(15.0), (10.0, 50.0));
    }
    #[test]
    fn contour_simple() {
        let mut grid = vec![0.0f32; 256 * 256];
        for y in 0..256 { for x in 0..256 { grid[y * 256 + x] = if x < 128 { 10.0 } else { 20.0 }; } }
        let segs = contour_segments(&grid, 15.0);
        assert!(segs.len() > 100, "segs={}", segs.len());
    }
    #[test]
    fn tile_zoom_scales() {
        assert_eq!(Terrain::tile_zoom(15.0), 12);
        assert_eq!(Terrain::tile_zoom(8.0), 7);
        assert_eq!(Terrain::tile_zoom(0.0), 0);
    }
}
