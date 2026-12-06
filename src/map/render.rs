// 矢量渲染器：对齐 nav-desktop 的 LegacyBasemap / MapLabels 简化版
// 把 OBF MapObject（types + 坐标）光栅化为屏幕像素

use crate::map::obf::{EncodingRule, MapObject};
use crate::model::proj::Proj;
use eframe::egui::{Color32, Painter, Stroke};
use std::sync::{OnceLock, RwLock};

/// 当前激活的 render.xml 样式（默认 OsmAnd default，可由设置面板切换）
static ACTIVE_STYLE: OnceLock<RwLock<super::style_engine::RenderStyle>> = OnceLock::new();

pub fn active_style() -> &'static RwLock<super::style_engine::RenderStyle> {
    ACTIVE_STYLE.get_or_init(|| {
        let style = super::style_engine::RenderStyle::open(
            &super::style_engine::RenderStyle::builtin_dir().join("default.render.xml")
        ).unwrap_or_else(|_| super::style_engine::RenderStyle::parse("<renderingStyle/>").unwrap());
        RwLock::new(style)
    })
}

/// 切换当前样式（返回样式名）
pub fn load_style(path: &std::path::Path) -> Result<String, String> {
    let style = super::style_engine::RenderStyle::open(path)?;
    let name = style.name.clone();
    *active_style().write().unwrap() = style;
    Ok(name)
}

/// 样式规则（对齐 OsmAnd render.xml 的 tag/value → 颜色/线宽）
#[derive(Clone, Debug)]
pub struct Style {
    pub color: Color32,
    pub width: f32,
    pub fill: Option<Color32>,
    pub zorder: i32,
    pub label: bool,
}

/// 内置简化配色（对齐 nav-desktop LegacyRoads/LegacyAreas 的配色）
pub fn style_for(rule: &EncodingRule) -> Style {
    let t = rule.tag.as_str();
    let v = rule.value.as_str();
    match t {
        "highway" => match v {
            "motorway" | "motorway_link" => Style { color: Color32::from_rgb(0xFF, 0x8F, 0x00), width: 5.0, fill: None, zorder: 20, label: true },
            "trunk" | "trunk_link" => Style { color: Color32::from_rgb(0xE8, 0x6A, 0x2C), width: 4.0, fill: None, zorder: 19, label: true },
            "primary" | "primary_link" => Style { color: Color32::from_rgb(0xD9, 0x9B, 0x4E), width: 3.5, fill: None, zorder: 18, label: true },
            "secondary" => Style { color: Color32::from_rgb(0xC8, 0xB0, 0x6A), width: 3.0, fill: None, zorder: 17, label: true },
            "tertiary" => Style { color: Color32::from_rgb(0xB8, 0xB8, 0x8A), width: 2.5, fill: None, zorder: 16, label: false },
            "residential" | "living_street" | "unclassified" => Style { color: Color32::from_rgb(0x9A, 0x9A, 0x9A), width: 2.0, fill: None, zorder: 15, label: false },
            "service" => Style { color: Color32::from_rgb(0x88, 0x88, 0x88), width: 1.5, fill: None, zorder: 14, label: false },
            "footway" | "path" | "pedestrian" => Style { color: Color32::from_rgb(0xC0, 0x90, 0x60), width: 1.2, fill: None, zorder: 13, label: false },
            "cycleway" => Style { color: Color32::from_rgb(0x30, 0x80, 0x40), width: 1.2, fill: None, zorder: 13, label: false },
            _ => Style { color: Color32::from_gray(130), width: 1.2, fill: None, zorder: 12, label: false },
        },
        "building" => Style { color: Color32::from_rgb(0x9C, 0x8C, 0x82), width: 0.5, fill: Some(Color32::from_rgb(0xD8, 0xD0, 0xC8)), zorder: 8, label: false },
        "natural" | "landuse" => match v {
            "water" | "reservoir" | "river" => Style { color: Color32::from_rgb(0x55, 0x8B, 0xC0), width: 0.5, fill: Some(Color32::from_rgb(0xA8, 0xC8, 0xE0)), zorder: 2, label: false },
            "forest" | "wood" => Style { color: Color32::from_rgb(0x3C, 0x7A, 0x3C), width: 0.5, fill: Some(Color32::from_rgb(0xC8, 0xDE, 0xC0)), zorder: 1, label: false },
            "park" | "grass" => Style { color: Color32::from_rgb(0x60, 0xA0, 0x50), width: 0.5, fill: Some(Color32::from_rgb(0xD0, 0xE8, 0xC8)), zorder: 1, label: false },
            _ => Style { color: Color32::from_gray(180), width: 0.5, fill: None, zorder: 1, label: false },
        },
        "waterway" => Style { color: Color32::from_rgb(0x55, 0x8B, 0xC0), width: 2.0, fill: None, zorder: 10, label: true },
        "railway" => Style { color: Color32::from_gray(80), width: 1.5, fill: None, zorder: 12, label: false },
        "boundary" => Style { color: Color32::from_rgb(0x90, 0x70, 0xA0), width: 1.0, fill: None, zorder: 5, label: false },
        "place" => Style { color: Color32::from_gray(60), width: 0.0, fill: None, zorder: 30, label: true },
        _ => Style { color: Color32::from_gray(140), width: 0.8, fill: None, zorder: 10, label: false },
    }
}

static RENDER_CTX: OnceLock<RwLock<super::style_engine::RenderContext>> = OnceLock::new();

/// 设置全局渲染上下文（昼夜 / 道路风格 / 出行方式），由 App 每帧或状态变化时调用
pub fn set_render_context(ctx: super::style_engine::RenderContext) {
    let lock = RENDER_CTX.get_or_init(|| RwLock::new(super::style_engine::RenderContext::default()));
    if let Ok(mut g) = lock.write() { *g = ctx; }
}

/// 读取当前渲染上下文
pub fn render_context() -> super::style_engine::RenderContext {
    RENDER_CTX.get_or_init(|| RwLock::new(super::style_engine::RenderContext::default()))
        .read().map(|g| g.clone()).unwrap_or_default()
}

/// 用已加载的 render.xml 样式覆盖内置配色（使用全局渲染上下文）
pub fn style_from_xml(rule: &EncodingRule, rs: &super::style_engine::RenderStyle, zoom: f64) -> Option<Style> {
    style_from_xml_with(rule, rs, zoom, &render_context())
}

/// 带昼夜/道路风格/出行方式的样式匹配
pub fn style_from_xml_with(rule: &EncodingRule, rs: &super::style_engine::RenderStyle, zoom: f64,
                           ctx: &super::style_engine::RenderContext) -> Option<Style> {
    let z = (zoom as u8).min(22);
    let r = rs.lookup_with(&rule.tag, &rule.value, z, ctx)?;
    let fallback = style_for(rule); // 用内置规则兜底线宽/填充（render.xml 的 <apply> 子块尚未展开）
    let width = r.stroke_width.unwrap_or(fallback.width);
    Some(Style {
        color: r.color.unwrap_or(fallback.color),
        width: if r.kind == super::style_engine::RuleKind::Polygon { 0.0 } else { width },
        fill: r.fill_color.or(fallback.fill),
        zorder: if r.z_order != 0 { r.z_order + 10 } else { fallback.zorder },
        label: r.kind == super::style_engine::RuleKind::Text || fallback.label,
    })
}

/// 按 minZoom 与 type 标志挑选主样式；完全不匹配时回退首个规则，避免要素消失
fn pick_style(obj: &MapObject, rules: &[EncodingRule], zoom: f64) -> Option<Style> {
    let mut best: Option<Style> = None;
    let mut fallback: Option<Style> = None;
    for &tid in &obj.types {
        if let Some(rule) = rules.iter().find(|r| r.id == tid) {
            let rs = active_style().read().unwrap();
            let st = style_from_xml(rule, &rs, zoom).unwrap_or_else(|| style_for(rule));
            drop(rs);
            if fallback.is_none() { fallback = Some(st.clone()); }
            if (rule.min_zoom as f64) > zoom + 0.5 { continue; }
            if rule.type_flags != 0 { continue; } // additional(%2==1) 与属性规则(type=2) 均不作为主样式
            if best.as_ref().map(|b| st.zorder < b.zorder).unwrap_or(true) { best = Some(st); }
        }
    }
    best.or(fallback)
}

/// 绘制一批 OBF 对象（按 zorder 排序后画）
pub fn paint_objects(
    painter: &Painter, objects: &[MapObject], rules: &[EncodingRule], proj: &Proj,
    clip: eframe::egui::Rect, zoom: f64,
) {
    let mut project = |lat: f64, lon: f64| {
        let p = proj.from_latlon(lat, lon);
        eframe::egui::pos2(p.0, p.1)
    };
    paint_objects_with(painter, objects, rules, &mut project, clip, zoom);
}

/// 自定义经纬度→屏幕投影版本（3D 透视模式下贴合地形）
pub fn paint_objects_with(
    painter: &Painter, objects: &[MapObject], rules: &[EncodingRule],
    project: &mut dyn FnMut(f64, f64) -> eframe::egui::Pos2,
    clip: eframe::egui::Rect, zoom: f64,
) {
    let mut items: Vec<(&MapObject, Style)> = Vec::new();
    for obj in objects {
        if let Some(st) = pick_style(obj, rules, zoom) { items.push((obj, st)); }
    }
    items.sort_by(|a, b| b.1.zorder.cmp(&a.1.zorder)); // 高等级先画，注记预算优先给道路/水系

    let mut label_budget = 160usize;
    for (obj, st) in items {
        if obj.points.is_empty() { continue; }
        let pts: Vec<eframe::egui::Pos2> = obj.points.iter()
            .map(|&(lat, lon)| project(lat, lon))
            .collect();
        if obj.area && pts.len() >= 3 {
            if let Some(fill) = st.fill {
                painter.add(eframe::egui::Shape::convex_polygon(pts.clone(), fill, Stroke::NONE));
            }
        }
        if st.width > 0.0 && pts.len() >= 2 {
            painter.add(eframe::egui::Shape::line(pts.clone(), Stroke::new(st.width, st.color)));
        }
        // 地图注记：OSM 风格的白底深色文字，优先高 zorder 要素，数量封顶避免刷屏
        if label_budget > 0 && !obj.names.is_empty() && (st.label || (zoom >= 14.0 && st.zorder >= 12)) {
            if let Some(name) = obj.names.iter().map(|(_, n)| n.as_str()).find(|n| !n.is_empty()) {
                let anchor = if obj.area && pts.len() >= 3 {
                    pts.iter().fold(eframe::egui::pos2(0.0, 0.0), |a, p| eframe::egui::pos2(a.x + p.x / pts.len() as f32, a.y + p.y / pts.len() as f32))
                } else {
                    pts[pts.len() / 2]
                };
                if clip.contains(anchor) {
                    let font = eframe::egui::FontId::proportional(11.0);
                    let color = eframe::egui::Color32::from_rgb(0x33, 0x33, 0x33);
                    let galley = painter.layout_no_wrap(name.to_string(), font, color);
                    let rect = eframe::egui::Rect::from_center_size(anchor, galley.size());
                    painter.add(eframe::egui::Shape::rect_filled(rect.expand(2.0), 2.0,
                        eframe::egui::Color32::from_white_alpha(200)));
                    painter.galley(rect.min, galley, color);
                    label_budget -= 1;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(id: u32, tag: &str, value: &str, min_zoom: i32, type_flags: u32) -> EncodingRule {
        EncodingRule { id, tag: tag.into(), value: value.into(), min_zoom, type_flags }
    }

    #[test]
    fn skip_attribute_and_high_minzoom_rules() {
        // 本测试验证内置规则筛选逻辑，清空 XML 样式避免覆盖 zorder
        *active_style().write().unwrap() =
            crate::map::style_engine::RenderStyle::parse("<renderingStyle/>").unwrap();
        let rules = vec![
            rule(1, "name", "", 2, 2),                 // 属性规则
            rule(2, "highway", "residential", 12, 0),  // 几何规则
            rule(3, "highway", "motorway", 5, 0),      // 几何规则
        ];
        let obj = MapObject {
            points: Vec::new(), types: vec![1, 2, 3], names: Vec::new(), area: false, id: 0,
        };
        // zoom=10：name 是属性跳过，residential minZoom=12 跳过，只剩 motorway(zorder 20)
        assert_eq!(pick_style(&obj, &rules, 10.0).map(|s| s.zorder), Some(20));
        // zoom=13：residential 生效，zorder 15 < 20
        assert_eq!(pick_style(&obj, &rules, 13.0).map(|s| s.zorder), Some(15));
        // zoom=3：全部几何规则未达 minZoom，回退属性规则(name zorder 10)
        assert_eq!(pick_style(&obj, &rules, 3.0).map(|s| s.zorder), Some(10));
    }

    #[test]
    fn style_for_known_tags() {
        assert_eq!(style_for(&rule(1, "highway", "motorway", 0, 0)).zorder, 20);
        assert!(style_for(&rule(2, "natural", "water", 0, 0)).fill.is_some());
    }
}
