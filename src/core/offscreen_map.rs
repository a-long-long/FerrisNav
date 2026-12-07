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
use crate::model::proj::Proj;
use image::{Rgba, RgbaImage};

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
    pub night: bool,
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

/// 离屏渲染为 RGBA 字节（Slint `SharedPixelBuffer` 直接消费，避免 PNG 往返）
pub fn render_to_rgba(input: &OffscreenMapInput) -> Result<(u32, u32, Vec<u8>), String> {
    let img = render_to_image(input)?;
    Ok((img.width(), img.height(), img.into_raw()))
}

/// 渲染核心：返回 RGBA 图像，PNG 导出与 GUI 帧共用同一管线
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

    let proj = Proj::new(input.view_lat, input.view_lon, input.zoom, 0.0, w as f32, h as f32);

    // 2. OBF 对象绘制
    if !input.obf_objects.is_empty() {
        // 按 OBF index 拿到 encoding rules
        if let Some(obf) = input.obf_file {
            for idx in &obf.map_indexes {
                // 找匹配的 encoding rule
                for obj in input.obf_objects {
                    // types[0] 对应 encoding rule id；我们简化：用 points 描边，area 多边形
                    if obj.area {
                        fill_polygon(&mut img, &obj.points, &proj, bg_color(input.night));
                    } else if !obj.points.is_empty() {
                        draw_polyline(&mut img, &obj.points, &proj, road_color(input.night));
                    }
                }
                let _ = idx; // placeholder 避免未用
            }
        }
    }

    // 3. 路线绿线
    if !input.route_points.is_empty() && input.route_points.len() >= 2 {
        draw_polyline(&mut img, input.route_points, &proj, (50, 200, 80));
    }

    // 4. GPS 当前位置红点（半径 6px）
    if let (Some(lat), Some(lon)) = (input.gps_lat, input.gps_lon) {
        let p = proj.from_latlon(lat, lon);
        draw_dot(&mut img, p.0 as i32, p.1 as i32, 6, (220, 40, 40));
    }

    // 5. 边界裁剪提示边框
    for x in 0..w {
        img.put_pixel(x, 0, Rgba([0, 0, 0, 255]));
        img.put_pixel(x, h - 1, Rgba([0, 0, 0, 255]));
    }

    Ok(img)
}

fn bg_color(night: bool) -> (u8, u8, u8) {
    if night { (40, 45, 55) } else { (200, 200, 200) }
}

fn road_color(night: bool) -> (u8, u8, u8) {
    if night { (180, 180, 180) } else { (120, 120, 140) }
}

fn draw_polyline(img: &mut RgbaImage, points: &[(f64, f64)], proj: &Proj, color: (u8, u8, u8)) {
    for pair in points.windows(2) {
        let a = proj.from_latlon(pair[0].0, pair[0].1);
        let b = proj.from_latlon(pair[1].0, pair[1].1);
        draw_line_bresenham(img, a.0 as i32, a.1 as i32, b.0 as i32, b.1 as i32, color);
    }
}

fn fill_polygon(img: &mut RgbaImage, points: &[(f64, f64)], proj: &Proj, color: (u8, u8, u8)) {
    // 简化：用 scanline 填充
    if points.len() < 3 { return; }
    let pts: Vec<(i32, i32)> = points.iter().map(|p| {
        let pp = proj.from_latlon(p.0, p.1);
        (pp.0 as i32, pp.1 as i32)
    }).collect();
    let (mut min_y, mut max_y) = (i32::MAX, i32::MIN);
    for &(_, y) in &pts {
        min_y = min_y.min(y); max_y = max_y.max(y);
    }
    for y in min_y..=max_y {
        let mut intersections: Vec<i32> = Vec::new();
        for w in pts.windows(2) {
            let (x1, y1) = w[0];
            let (x2, y2) = w[1];
            if (y1 <= y && y2 > y) || (y2 <= y && y1 > y) {
                let x = x1 + (y - y1) * (x2 - x1) / (y2 - y1);
                intersections.push(x);
            }
        }
        intersections.sort();
        for pair in intersections.windows(2) {
            let (x1, x2) = (pair[0], pair[1]);
            for x in x1..=x2 {
                if x >= 0 && x < img.width() as i32 && y >= 0 && y < img.height() as i32 {
                    img.put_pixel(x as u32, y as u32, Rgba([color.0, color.1, color.2, 255]));
                }
            }
        }
    }
}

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
            night: false,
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
            route_points: &[], night: true,
        };
        let (w, h, rgba) = render_to_rgba(&input).unwrap();
        assert_eq!((w, h), (64, 48));
        assert_eq!(rgba.len(), 64 * 48 * 4);
        let inner = (2 * 64 + 2) * 4; // 避开边界黑框
        assert_eq!(&rgba[inner..inner + 4], &[30, 34, 40, 255]); // 夜间背景
    }

    #[test]
    fn rejects_zero_size() {
        let input = OffscreenMapInput {
            view_lat: 31.0, view_lon: 121.0, zoom: 14.0,
            width: 0, height: 256,
            obf_file: None, obf_objects: &[],
            gps_lat: None, gps_lon: None,
            route_points: &[], night: false,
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
}
