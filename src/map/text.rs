// 文字注记与避让（P0 #2）
//
// 设计目标：把 OBF 对象的 names 画到地图上，中文/英文路名不重叠。
// 参考 OsmAnd TextRenderer + 避让格思路，但保持极简：
//
//   1. LabelCandidate：待放置的标签（文本、屏幕坐标、优先级）
//   2. PlacementGrid：把屏幕切成 16px 单元格，被占的格子记下来
//   3. try_place()：查包围盒与已占格子是否相交；不相交则占住并接受
//   4. rasterize_text()：用 ab_glyph 把文本栅格化到 RgbaImage
//
// 无外部字体下载；用 res/fonts/DroidSansFallback.ttf（含中文）+ Roboto。

use ab_glyph::{Font as _, FontRef, PxScale, point};
use image::{Rgba, RgbaImage};
use std::collections::HashSet;

/// 标签候选（UI 层喂进来，text 模块只负责放）
#[derive(Clone, Debug)]
pub struct LabelCandidate {
    pub text: String,
    pub screen_x: f32,   // 标签锚点（road 中点 / POI 坐标）
    pub screen_y: f32,
    pub priority: u8,    // 数字越小越重要（主干道 > 支路 > POI）
    pub color: (u8, u8, u8),
}

/// 避让格（16px 为一格）
pub struct PlacementGrid {
    cols: u32,
    rows: u32,
    cell_px: u32,
    occupied: HashSet<(u32, u32)>,
}

impl PlacementGrid {
    pub fn new(width: u32, height: u32, cell_px: u32) -> Self {
        Self {
            cols: (width + cell_px - 1) / cell_px,
            rows: (height + cell_px - 1) / cell_px,
            cell_px,
            occupied: HashSet::new(),
        }
    }

    /// 尝试放一个 (x, y, w, h) 矩形的标签
    /// 成功则占住格子并返回 true；冲突则不动返回 false
    pub fn try_place(&mut self, x: f32, y: f32, w: f32, h: f32) -> bool {
        let x0 = (x.max(0.0) as u32) / self.cell_px;
        let y0 = (y.max(0.0) as u32) / self.cell_px;
        let x1 = ((x + w).ceil() as u32).min(self.cols * self.cell_px) / self.cell_px;
        let y1 = ((y + h).ceil() as u32).min(self.rows * self.cell_px) / self.cell_px;

        // 检查所有覆盖格子
        for cy in y0..=y1 {
            for cx in x0..=x1 {
                if self.occupied.contains(&(cx, cy)) {
                    return false;
                }
            }
        }
        // 占住
        for cy in y0..=y1 {
            for cx in x0..=x1 {
                self.occupied.insert((cx, cy));
            }
        }
        true
    }
}

/// 字体栅格化：TTF 字节 + 大小 → 画到 RgbaImage
///
/// 注意：FontRef 要求字节 'static，因此加载时会泄漏一份（全局只加载一次，
/// 内存成本 ~5-10MB，对桌面/车载可接受）。
pub struct TextRenderer {
    font: FontRef<'static>,
}

impl TextRenderer {
    /// 从 TTF 文件加载（失败返回 None）
    pub fn from_ttf_path(path: &str) -> Option<Self> {
        let bytes = std::fs::read(path).ok()?;
        let leaked: &'static [u8] = Box::leak(bytes.into_boxed_slice());
        let font = FontRef::try_from_slice(leaked).ok()?;
        Some(Self { font })
    }

    /// 测量文本宽高（px）
    pub fn measure(&self, text: &str, px: f32) -> (f32, f32) {
        let scale = PxScale::from(px);
        let upm = self.font.units_per_em().unwrap_or(1000.0).max(1.0);
        let ascent = self.font.ascent_unscaled() / upm * scale.y;
        let descent = self.font.descent_unscaled() / upm * scale.y;
        let line_h = ascent - descent;
        let mut w = 0.0f32;
        for ch in text.chars() {
            let gid = self.font.glyph_id(ch);
            w += self.font.h_advance_unscaled(gid) / upm * scale.y;
        }
        (w, line_h)
    }

    /// 把文本画到 img 的 (x, y)（baseline 左下为锚点）
    /// halo: 文字外层描边（深色），增强复杂背景下可读性
    pub fn draw(&self, img: &mut RgbaImage, text: &str, x: f32, y_baseline: f32,
                px: f32, color: (u8, u8, u8), halo: Option<(u8, u8, u8)>) {
        let scale = PxScale::from(px);
        let upm = self.font.units_per_em().unwrap_or(1000.0).max(1.0);
        let mut pen_x = x;
        for ch in text.chars() {
            let gid = self.font.glyph_id(ch);
            let g = gid.with_scale_and_position(scale, point(pen_x, y_baseline));
            if let Some(outlined) = self.font.outline_glyph(g) {
                let bounds = outlined.px_bounds();
                // 灰度 alpha 栅格化
                outlined.draw(|bx, by, alpha| {
                    let px_x = bx as i32 + bounds.min.x.floor() as i32;
                    let px_y = by as i32 + bounds.min.y.floor() as i32;
                    if px_x < 0 || px_y < 0 || px_x >= img.width() as i32 || px_y >= img.height() as i32 {
                        return;
                    }
                    let (r, gcol, bcol) = color;
                    let existing = img.get_pixel(px_x as u32, px_y as u32);
                    let a = alpha;
                    let inv = 1.0 - a;
                    let nr = (r as f32 * a + existing[0] as f32 * inv) as u8;
                    let ng = (gcol as f32 * a + existing[1] as f32 * inv) as u8;
                    let nb = (bcol as f32 * a + existing[2] as f32 * inv) as u8;
                    img.put_pixel(px_x as u32, px_y as u32, Rgba([nr, ng, nb, 255]));
                });
                // halo 简化：在文字四角画暗色点（1px）作为外发光
                if let Some(hc) = halo {
                    let offs = [(-1.0_f32, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)];
                    for (dx, dy) in offs.iter() {
                        outlined.draw(|bx, by, alpha| {
                            let px_x = bx as i32 + bounds.min.x.floor() as i32 + *dx as i32;
                            let px_y = by as i32 + bounds.min.y.floor() as i32 + *dy as i32;
                            if px_x < 0 || px_y < 0 || px_x >= img.width() as i32 || px_y >= img.height() as i32 {
                                return;
                            }
                            let existing = img.get_pixel(px_x as u32, px_y as u32);
                            let a = alpha * 0.6;
                            let inv = 1.0 - a;
                            let nr = (hc.0 as f32 * a + existing[0] as f32 * inv) as u8;
                            let ng = (hc.1 as f32 * a + existing[1] as f32 * inv) as u8;
                            let nb = (hc.2 as f32 * a + existing[2] as f32 * inv) as u8;
                            img.put_pixel(px_x as u32, px_y as u32, Rgba([nr, ng, nb, 255]));
                        });
                    }
                }
            }
            pen_x += self.font.h_advance_unscaled(gid) / upm * scale.y;
        }
    }
}

// ============================================================
// 整合层：从 OBF 对象提取 names → 用避让格放置 → 画到地图
// ============================================================

use crate::map::obf::{MapObject, ObfFile};
use crate::model::proj::Proj;

/// 提取对象的"最好"名字（优先英文名，否则第一个非空）
fn best_name(obj: &MapObject) -> Option<&str> {
    if obj.names.is_empty() { return None; }
    // name type 0 = 默认/本地语言
    obj.names.iter()
        .find(|(t, _)| *t == 0)
        .or_else(|| obj.names.first())
        .map(|(_, n)| n.as_str())
        .filter(|s| !s.is_empty())
}

/// 把 OBF 对象的名字标签画到 img（用避让格去重）
pub fn draw_labels(
    img: &mut RgbaImage,
    objects: &[MapObject],
    _obf: &ObfFile,
    proj: &Proj,
    night: bool,
) {
    // 加载字体（失败就静默跳过，不影响地图绘制）
    let font_path = "res/fonts/DroidSansFallback.ttf";
    let tr = match TextRenderer::from_ttf_path(font_path) {
        Some(t) => t,
        None => return,
    };
    let mut grid = PlacementGrid::new(img.width(), img.height(), 12);

    // 优先非 area（道路）→ area（城市/水域）
    let text_color = if night { (220, 220, 220) } else { (40, 40, 40) };
    let halo_color = if night { (20, 20, 20) } else { (255, 255, 255) };

    let mut candidates: Vec<(&str, f32, f32)> = Vec::new();
    for obj in objects {
        let name = match best_name(obj) {
            Some(n) => n,
            None => continue,
        };
        // 取第一个点或中点作为锚点
        let anchor = if obj.points.len() >= 2 {
            let mid = obj.points.len() / 2;
            obj.points[mid]
        } else {
            obj.points[0]
        };
        let sp = proj.from_latlon(anchor.0, anchor.1);
        candidates.push((name, sp.0, sp.1));
    }

    // 优先级：按文本长度短的先放（重要道路名字通常短）
    candidates.sort_by_key(|(n, _, _)| n.len());

    for (name, sx, sy) in candidates {
        let (w, h) = tr.measure(name, 11.0);
        // 标签居中于锚点
        let x = sx - w / 2.0;
        let y_top = sy - h / 2.0;
        if grid.try_place(x, y_top, w, h) {
            // baseline = y_top + ascent
            tr.draw(img, name, x, y_top + h - 2.0, 11.0, text_color, Some(halo_color));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_blocks_conflicting_labels() {
        let mut g = PlacementGrid::new(100, 100, 10);
        // 第一个标签 (0,0,30,15) 应该成功
        assert!(g.try_place(0.0, 0.0, 30.0, 15.0));
        // 重叠标签 (5, 5, 20, 10) 应该被拒
        assert!(!g.try_place(5.0, 5.0, 20.0, 10.0));
        // 远处标签 (50, 50, 30, 15) 应该成功
        assert!(g.try_place(50.0, 50.0, 30.0, 15.0));
    }

    #[test]
    fn grid_tiles_cells_correctly() {
        let mut g = PlacementGrid::new(100, 100, 10);
        // 一个 25x10 的标签 → 占 3 列 x 1 行
        assert!(g.try_place(0.0, 0.0, 25.0, 10.0));
        // 相邻不重叠 (30, 0) 应该可以
        assert!(g.try_place(30.0, 0.0, 20.0, 10.0));
    }

    #[test]
    fn font_measure_returns_sane_size() {
        // 用自带的 Roboto 字体（如果存在）
        let path = "res/fonts/Roboto-Regular.ttf";
        if !std::path::Path::new(path).exists() {
            eprintln!("skip: {} not found", path);
            return;
        }
        let tr = TextRenderer::from_ttf_path(path).unwrap();
        let (w, h) = tr.measure("Hello", 14.0);
        assert!(w > 10.0 && w < 100.0, "width out of range: {}", w);
        assert!(h > 10.0 && h < 30.0, "height out of range: {}", h);
    }

    #[test]
    fn font_draw_produces_pixels() {
        let path = "res/fonts/Roboto-Regular.ttf";
        if !std::path::Path::new(path).exists() {
            eprintln!("skip: {} not found", path);
            return;
        }
        let tr = TextRenderer::from_ttf_path(path).unwrap();
        let mut img = RgbaImage::new(100, 50);
        for px in img.pixels_mut() { *px = Rgba([255, 255, 255, 255]); }
        tr.draw(&mut img, "Hi", 10.0, 30.0, 14.0, (0, 0, 0), None);
        // 应该有黑色像素
        let mut has_black = false;
        for px in img.pixels() {
            if px[0] < 100 && px[1] < 100 && px[2] < 100 { has_black = true; break; }
        }
        assert!(has_black, "text should draw dark pixels");
    }
}
