// 离屏地形图导出：不依赖屏幕快照，直接用高程网格生成 Hillshade / 高程色带 PNG。
// 对齐 nav-desktop 的地形可视化，但输出为独立 PNG 文件（可离线比对/分享）。

use std::path::Path;

/// 导出模式
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TerrainExportMode { Hillshade, HeightColor }

/// 从高程网格（行优先，米）离屏生成 PNG
pub fn export_grid_png(path: &str, heights: &[f32], w: u32, h: u32,
                       mode: TerrainExportMode) -> Result<(), String> {
    if heights.len() < (w as usize) * (h as usize) {
        return Err(format!("高程网格不足: {} < {}", heights.len(), w as usize * h as usize));
    }
    let mut img = image::RgbaImage::new(w, h);
    let mut min = f32::INFINITY;
    let mut max = f32::NEG_INFINITY;
    for &v in heights.iter().take(w as usize * h as usize) {
        min = min.min(v); max = max.max(v);
    }
    if !min.is_finite() { min = 0.0; }
    if !max.is_finite() { max = 1.0; }
    let span = (max - min).max(1.0);
    let at = |x: u32, y: u32| heights[y as usize * w as usize + x as usize];
    for y in 0..h {
        for x in 0..w {
            let v = at(x, y);
            let px = match mode {
                TerrainExportMode::HeightColor => {
                    let t = ((v - min) / span).clamp(0.0, 1.0);
                    // 低地绿 → 高地棕 → 山顶白
                    let (r, g, b) = if t < 0.5 {
                        let s = t / 0.5;
                        (40.0 + 160.0 * s, 110.0 + 60.0 * s, 50.0 + 30.0 * s)
                    } else {
                        let s = (t - 0.5) / 0.5;
                        (200.0 + 55.0 * s, 170.0 + 75.0 * s, 80.0 + 175.0 * s)
                    };
                    image::Rgba([r as u8, g as u8, b as u8, 255])
                }
                TerrainExportMode::Hillshade => {
                    let l = at(x.saturating_sub(1), y);
                    let r = at((x + 1).min(w - 1), y);
                    let u = at(x, y.saturating_sub(1));
                    let d = at(x, (y + 1).min(h - 1));
                    let dzdx = (r - l) / 20.0;
                    let dzdy = (d - u) / 20.0;
                    let inv = 1.0 / (dzdx * dzdx + dzdy * dzdy + 1.0).sqrt();
                    let light = ((-0.5 * dzdx - 0.7 * dzdy + 1.0) * inv).clamp(0.15, 1.0);
                    let base = ((v - min) / span * 120.0 + 60.0).clamp(0.0, 255.0) as u8;
                    image::Rgba([
                        (base as f32 * light) as u8,
                        (base as f32 * light) as u8,
                        (base as f32 * light) as u8,
                        255,
                    ])
                }
            };
            img.put_pixel(x, y, px);
        }
    }
    if let Some(p) = Path::new(path).parent() {
        if !p.as_os_str().is_empty() { std::fs::create_dir_all(p).map_err(|e| e.to_string())?; }
    }
    img.save(path).map_err(|e| format!("保存 PNG 失败: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exports_offline_png_without_screen() {
        let p = std::env::temp_dir().join(format!("ferrisnav-terrain-{}.png", std::process::id()));
        let w = 16u32; let h = 16u32;
        let mut grid = vec![0.0f32; (w * h) as usize];
        for y in 0..h as usize {
            for x in 0..w as usize {
                grid[y * w as usize + x] = (x * x + y * y) as f32;
            }
        }
        export_grid_png(p.to_str().unwrap(), &grid, w, h, TerrainExportMode::Hillshade).unwrap();
        let decoded = image::open(&p).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (w, h));
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn rejects_short_grid() {
        let p = std::env::temp_dir().join(format!("ferrisnav-terrain-bad-{}.png", std::process::id()));
        assert!(export_grid_png(p.to_str().unwrap(), &[0.0], 8, 8, TerrainExportMode::HeightColor).is_err());
    }
}
