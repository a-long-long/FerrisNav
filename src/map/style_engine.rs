// OsmAnd render.xml 样式引擎
// 解析 <renderingConstant>/<renderingAttribute> 变量表与 <line>/<polygon>/<text>/<point> 规则，
// 用 tag/value + minzoom/maxzoom + nightMode/roadStyle/appMode 条件匹配 OBF MapObject。
// 条件匹配的规则优先于无条件规则（对齐 nav-desktop RenderingRulesStorage 的 switch 分支）。

use crate::core::color::Color;
use quick_xml::events::Event;
use quick_xml::reader::Reader;
use std::collections::HashMap;
use std::path::Path;
use crate::map::apply_if::ApplyIfExpr;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RuleKind { Line, Polygon, Text, Point }

#[derive(Clone, Debug)]
pub struct StyleRule {
    pub kind: RuleKind,
    pub tag: String,
    pub value: String,
    pub minzoom: u8,
    pub maxzoom: u8,
    pub color: Option<Color>,
    pub stroke_width: Option<f32>,
    pub fill_color: Option<Color>,
    pub z_order: i32,
    pub additional: Option<String>,
    pub night_mode: Option<bool>,
    pub road_style: Option<String>,
    pub app_mode: Option<String>,
    /// P1 #54：文字注记字号（pt）
    pub text_size: Option<f32>,
    /// P1 #54：文字注记颜色
    pub text_color: Option<Color>,
    /// P1 #54：虚线模式（如 "5,3" = 5px 实 3px 空）
    pub dasharray: Option<Vec<f32>>,
    /// 由 <apply_if> 注入的条件表达式。
    /// None 表示普通规则；Some(...) 表示只有表达式评估为真时这条规则才生效。
    pub apply_if_cond: Option<ApplyIfExpr>,
}

/// 规则匹配上下文：昼夜 / 道路风格 / 出行方式 / apply_if 对象标签
#[derive(Clone, Debug)]
pub struct RenderContext {
    pub night: bool,
    pub road_style: String,
    pub app_mode: String,
    /// 关闭后所有 `<apply_if>` 影子规则都不参与匹配（UI 开关）
    pub apply_if_enabled: bool,
    /// OBF 编码规则还原出的对象标签，供 Eq/Greater/Less/Has 条件求值
    pub object_tags: Option<std::collections::HashMap<String, String>>,
}

impl Default for RenderContext {
    fn default() -> Self {
        Self { night: false, road_style: String::new(), app_mode: String::new(),
               apply_if_enabled: true, object_tags: None }
    }
}

#[derive(Clone, Debug)]
pub struct RenderStyle {
    pub name: String,
    pub default_color: Color,
    pub rules: Vec<StyleRule>,
    #[allow(dead_code)] // 变量表已用于规则解析，保留供后续 <apply> 展开
    constants: HashMap<String, String>,
}

impl RenderStyle {
    /// 从 XML 文本解析样式
    pub fn parse(xml: &str) -> Result<Self, String> {
        let mut reader = Reader::from_str(xml);
        reader.trim_text(true);
        let mut name = "default".to_string();
        let mut default_color = Color::from_rgb(0xEB, 0xE7, 0xE4);
        let mut constants: HashMap<String, String> = HashMap::new();
        let mut rules = Vec::new();

        // 属性栈：Start 时压入合并后的属性，End 时弹出
        let mut stack: Vec<HashMap<String, String>> = Vec::new();
        let mut section: Option<RuleKind> = None;
        let mut attr_name: Option<String> = None;

        loop {
            let ev = reader.read_event().map_err(|e| format!("XML 解析失败: {}", e))?;
            match &ev {
                Event::Start(e) | Event::Empty(e) => {
                    let _is_empty = matches!(&ev, Event::Empty(_));
                    let tag = String::from_utf8_lossy(e.local_name().as_ref()).to_string();
                    let mut attrs: HashMap<String, String> = HashMap::new();
                    for a in e.attributes().with_checks(false).flatten() {
                        let k = String::from_utf8_lossy(a.key.as_ref()).to_string();
                        let v = String::from_utf8_lossy(&a.value).to_string();
                        attrs.insert(k, v);
                    }
                    // 合并父级属性（子级覆盖）
                    let mut merged = stack.last().cloned().unwrap_or_default();
                    for (k, v) in &attrs { merged.insert(k.clone(), v.clone()); }
                    let is_empty = matches!(&ev, Event::Empty(_));
                    // <apply> 无条件追加属性到父 case
                    // <apply_if> 若含条件 → 生成带 apply_if_cond 的影子规则；否则等同 <apply>
                    if tag == "apply" {
                        if let Some(parent) = stack.last_mut() {
                            for (k, v) in attrs { parent.insert(k, v); }
                        }
                        continue;
                    }
                    if tag == "apply_if" {
                        let cond = ApplyIfExpr::from_night_attrs(&attrs)
                            .or_else(|| ApplyIfExpr::from_attrs(&attrs));
                        if let (Some(cond), Some(parent)) = (cond, stack.last()) {
                            // 影子规则：主 tag/value 继承父 case；apply_if 的 tag/equals/greater/less
                            // 只属于条件表达式，不能覆盖规则匹配字段，否则影子规则永远匹配不到。
                            let mut shadow_attrs = parent.clone();
                            for (k, v) in &attrs {
                                if matches!(k.as_str(), "tag" | "equals" | "greater" | "less" | "any_night_color") {
                                    continue;
                                }
                                shadow_attrs.insert(k.clone(), v.clone());
                            }
                            // 仅当父 case 已确定 section（即已进入 line/polygon/text/point）时才生成
                            if let Some(kind) = section {
                                push_rule_with_cond(&mut rules, kind, &shadow_attrs, &constants, Some(cond));
                            }
                        } else if let Some(parent) = stack.last_mut() {
                            // 无有效条件 → 退化为普通 apply
                            for (k, v) in attrs { parent.insert(k, v); }
                        }
                        continue;
                    }

                    match tag.as_str() {
                        "renderingStyle" => {
                            if let Some(n) = merged.get("name") { name = n.clone(); }
                            if let Some(c) = merged.get("defaultColor") {
                                if let Some(rgb) = parse_color(c, &constants) { default_color = rgb; }
                            }
                        }
                        "renderingConstant" => {
                            if let (Some(n), Some(v)) = (merged.get("name"), merged.get("value")) {
                                constants.insert(n.clone(), v.clone());
                            }
                        }
                        "renderingAttribute" => {
                            if let Some(n) = merged.get("name") { attr_name = Some(n.clone()); }
                            if let (Some(n), Some(v)) = (merged.get("name"), merged.get("attrColorValue")) {
                                constants.insert(n.clone(), v.clone());
                            }
                        }
                        "line" => section = Some(RuleKind::Line),
                        "polygon" => section = Some(RuleKind::Polygon),
                        "text" => section = Some(RuleKind::Text),
                        "point" => section = Some(RuleKind::Point),
                        "case" if attr_name.is_some() && merged.contains_key("attrColorValue") => {
                            let n = attr_name.clone().unwrap();
                            let v = merged.get("attrColorValue").cloned().unwrap();
                            // 具体色值覆盖 $变量引用，避免 motorwayRoadLowZoomColor → motorwayRoadColor 循环
                            if !v.starts_with('$') || !constants.contains_key(&n) {
                                constants.insert(n, v);
                            }
                        }
                        "case" if section.is_some() && is_empty => {
                            push_rule(&mut rules, section.unwrap(), &merged, &constants);
                        }
                        "case" if section.is_some() => {
                            // 非空 case：延迟到 End(case)，让 <apply> 子元素的属性先合并进栈帧
                        }
                        _ => {}
                    }
                    if !is_empty && matches!(tag.as_str(), "switch" | "case"
                        | "line" | "polygon" | "text" | "point" | "renderingAttribute") {
                        stack.push(merged);
                    }
                    if is_empty && tag == "renderingAttribute" { attr_name = None; }
                }
                Event::End(e) => {
                    let tag = String::from_utf8_lossy(e.local_name().as_ref()).to_string();
                    if tag == "case" {
                        if let (Some(kind), Some(attrs)) = (section, stack.last()) {
                            push_rule(&mut rules, kind, attrs, &constants);
                        }
                        stack.pop();
                    } else if tag == "switch" {
                        stack.pop();
                    } else if matches!(tag.as_str(), "line" | "polygon" | "text" | "point") {
                        section = None;
                        stack.clear();
                    } else if tag == "renderingAttribute" {
                        attr_name = None;
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }
        // 变量二次展开（引用链最多 3 层）
        for _ in 0..3 {
            let snapshot = constants.clone();
            for v in constants.values_mut() {
                *v = expand_vars(v, &snapshot);
            }
        }
        for r in &mut rules {
            if let Some(c) = r.color { r.color = Some(resolve_color(c, &constants)); }
            if let Some(c) = r.fill_color { r.fill_color = Some(resolve_color(c, &constants)); }
        }
        let _ = attr_name;
        Ok(Self { name, default_color, rules, constants })
    }

    /// 从文件解析；路径不存在时返回 Err
    pub fn open(path: &Path) -> Result<Self, String> {
        let xml = std::fs::read_to_string(path)
            .map_err(|e| format!("读取样式 {} 失败: {}", path.display(), e))?;
        Self::parse(&xml)
    }

    /// 列出资源目录中的内置样式（id → 路径）
    pub fn builtin_dir() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("res/styles/net/osmand/render")
    }

    /// 按 tag/value/zoom 查样式（默认日间、无道路风格）
    pub fn lookup(&self, tag: &str, value: &str, zoom: u8) -> Option<&StyleRule> {
        self.lookup_with(tag, value, zoom, &RenderContext::default())
    }

    /// 按 tag/value/zoom + 上下文条件查样式（条件命中优先于通用规则）
    pub fn lookup_with(&self, tag: &str, value: &str, zoom: u8, ctx: &RenderContext) -> Option<&StyleRule> {
        let mut best: Option<&StyleRule> = None;
        let mut best_score = -1i32;
        for r in &self.rules {
            if !ctx.apply_if_enabled && r.apply_if_cond.is_some() { continue; }
            if !condition_matches(r, ctx) { continue; }
            if (zoom as i32) < r.minzoom as i32 || (zoom as f64) > r.maxzoom as f64 + 0.5 { continue; }
            let mut score = if r.tag == tag && r.value == value { 2 }
                        else if r.tag == tag && r.value == "*" { 1 }
                        else if r.tag == tag { 0 } // tag 命中即可兜底（OBF value 常为编码数字）
                        else { continue };
            // 条件明确的规则优先（nightMode=true 优先于不区分昼夜的通用规则）
            if r.night_mode.is_some() || r.road_style.is_some() || r.app_mode.is_some() { score += 3; }
            if r.apply_if_cond.is_some() { score += 2; }
            let better = if score > best_score {
                true
            } else if score == best_score {
                match best {
                    None => true,
                    Some(b) => {
                        let fill = |x: &StyleRule| x.color.is_some() || x.stroke_width.is_some() || x.fill_color.is_some();
                        let prio = |k: RuleKind| match k {
                            RuleKind::Line => 3, RuleKind::Polygon => 2,
                            RuleKind::Text => 1, RuleKind::Point => 0,
                        };
                        (fill(r) && !fill(b)) || (fill(r) == fill(b) && prio(r.kind) > prio(b.kind))
                    }
                }
            } else { false };
            if better { best = Some(r); best_score = score; }
        }
        best
    }
}

/// 从合并后的 case 属性生成一条样式规则
fn push_rule(rules: &mut Vec<StyleRule>, kind: RuleKind, attrs: &HashMap<String, String>,
             constants: &HashMap<String, String>) {
    push_rule_with_cond(rules, kind, attrs, constants, None);
}

/// 从合并后的 case 属性生成一条样式规则；可选附带 apply_if 条件
fn push_rule_with_cond(rules: &mut Vec<StyleRule>, kind: RuleKind, attrs: &HashMap<String, String>,
                       constants: &HashMap<String, String>, apply_if: Option<ApplyIfExpr>) {
    // tag/value 可能为空（如纯条件 case 或嵌套 switch），用通配符 "*" 表示匹配所有
    let t = attrs.get("tag").cloned().unwrap_or_default();
    let v = attrs.get("value").cloned().unwrap_or_default();
    if t.is_empty() && v.is_empty() {
        // 无 tag/value 的 case：仍生成规则，用 "*" 匹配
        // 这类规则通常依赖 minzoom/nightMode 等条件过滤
    }
    let t = if t.is_empty() { "*".to_string() } else { t };
    let v = if v.is_empty() { "*".to_string() } else { v };
    let expand = |key: &str| -> Option<String> {
        attrs.get(key).map(|s| expand_vars(s, constants))
    };
    rules.push(StyleRule {
        kind,
        tag: t.clone(), value: v.clone(),
        minzoom: attrs.get("minzoom").and_then(|s| s.parse().ok()).unwrap_or(0),
        maxzoom: attrs.get("maxzoom").and_then(|s| s.parse().ok()).unwrap_or(22),
        color: expand("color").and_then(|s| parse_color(&s, constants)),
        stroke_width: expand("strokeWidth").and_then(|s| parse_first_num(&s)),
        fill_color: expand("fillColor").and_then(|s| parse_color(&s, constants)),
        z_order: attrs.get("layer").and_then(|s| s.parse().ok()).unwrap_or(0),
        additional: attrs.get("additional").cloned(),
        night_mode: attrs.get("nightMode").and_then(|s| match s.as_str() {
            "true" => Some(true), "false" => Some(false), _ => None,
        }),
        road_style: attrs.get("roadStyle").cloned(),
        app_mode: attrs.get("appMode").cloned(),
        // P1 #54：文字注记样式
        text_size: expand("textSize").and_then(|s| parse_first_num(&s)),
        text_color: expand("textColor").and_then(|s| parse_color(&s, constants)),
        // P1 #54：虚线模式（"5,3" → [5.0, 3.0]）
        dasharray: expand("dasharray").map(|s| {
            s.split(',')
                .filter_map(|p| p.trim().parse::<f32>().ok())
                .collect::<Vec<_>>()
        }).filter(|v: &Vec<f32>| !v.is_empty()),
        apply_if_cond: apply_if,
    });
}

/// 规则条件是否匹配当前渲染上下文
fn condition_matches(r: &StyleRule, ctx: &RenderContext) -> bool {
    if let Some(night) = r.night_mode {
        if night != ctx.night { return false; }
    }
    if let Some(style) = &r.road_style {
        if style != &ctx.road_style { return false; }
    }
    if let Some(mode) = &r.app_mode {
        if mode != &ctx.app_mode { return false; }
    }
    // apply_if 条件：NightMode 从上下文取，对象条件从 OBF 编码规则还原的标签表取
    if let Some(cond) = &r.apply_if_cond {
        let empty_tags: HashMap<String, String> = HashMap::new();
        let tags = ctx.object_tags.as_ref().unwrap_or(&empty_tags);
        if !cond.eval(tags, ctx.night) { return false; }
    }
    true
}

/// 展开 $variable 引用（最多 4 层，防止循环）
fn expand_vars(s: &str, constants: &HashMap<String, String>) -> String {
    let mut out = s.to_string();
    for _ in 0..4 {
        let mut changed = false;
        for (k, v) in constants {
            let needle = format!("${}", k);
            if out.contains(&needle) && !v.contains(&needle) {
                out = out.replace(&needle, v);
                changed = true;
            }
        }
        if !changed { break; }
    }
    out
}

/// 解析颜色：#RGB / #RRGGBB / #AARRGGBB / $变量 / 命名色
fn parse_color(s: &str, constants: &HashMap<String, String>) -> Option<Color> {
    let s = expand_vars(s.trim(), constants);
    if s.is_empty() || s.eq_ignore_ascii_case("$null") { return None; }
    let hex = s.trim_start_matches('#');
    match hex.len() {
        3 => {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()?;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()?;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()?;
            Some(Color::from_rgb(r * 17, g * 17, b * 17))
        }
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            Some(Color::from_rgb(r, g, b))
        }
        8 => {
            let a = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let r = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let g = u8::from_str_radix(&hex[4..6], 16).ok()?;
            let b = u8::from_str_radix(&hex[6..8], 16).ok()?;
            Some(Color::from_rgba_premultiplied(r, g, b, a))
        }
        _ => None,
    }
}

/// 变量最终解析（规则里存的是 Color，这里仅处理命名色字符串兜底）
fn resolve_color(c: Color, _: &HashMap<String, String>) -> Color { c }

/// 从 "5:3" 或 "2" 取第一个数
fn parse_first_num(s: &str) -> Option<f32> {
    s.split(':').next().and_then(|p| p.trim().parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r##"<?xml version="1.0"?>
<renderingStyle name="test" defaultColor="#ebe7e4">
  <renderingConstant name="road" value="#ff8f00"/>
  <renderingAttribute name="trunkColor"><case attrColorValue="#e86a2c"/></renderingAttribute>
  <line>
    <switch minzoom="6">
      <case tag="highway" value="motorway" color="$road" strokeWidth="5:3" layer="2"/>
      <case tag="highway" value="trunk" color="$trunkColor" strokeWidth="4"/>
    </switch>
  </line>
  <polygon>
    <case tag="natural" value="water" fillColor="#a8c8e0" color="#558bc0"/>
  </polygon>
  <text>
    <case tag="place" value="city" color="#333333"/>
  </text>
</renderingStyle>"##;

    #[test]
    fn parses_rules_and_variables() {
        let st = RenderStyle::parse(SAMPLE).unwrap();
        assert_eq!(st.name, "test");
        assert_eq!(st.rules.len(), 4);
        let m = st.lookup("highway", "motorway", 10).unwrap();
        assert_eq!(m.kind, RuleKind::Line);
        assert_eq!(m.stroke_width, Some(5.0));
        assert_eq!(m.z_order, 2);
        assert_eq!(m.color, Some(Color::from_rgb(0xFF, 0x8F, 0x00)));
        let t = st.lookup("highway", "trunk", 10).unwrap();
        assert_eq!(t.color, Some(Color::from_rgb(0xE8, 0x6A, 0x2C)));
        assert!(st.lookup("highway", "motorway", 2).is_none(), "minzoom 应生效");
        let w = st.lookup("natural", "water", 10).unwrap();
        assert_eq!(w.kind, RuleKind::Polygon);
        assert_eq!(w.fill_color, Some(Color::from_rgb(0xA8, 0xC8, 0xE0)));
    }

    #[test]
    fn apply_assignments_override_parent_case() {
        let xml = r##"<renderingStyle name="t">
          <line>
            <switch>
              <case tag="highway" value="residential" color="#111111" strokeWidth="3">
                <apply color="#ff0000" strokeWidth="7"/>
              </case>
            </switch>
          </line>
        </renderingStyle>"##;
        let st = RenderStyle::parse(xml).unwrap();
        let r = st.lookup("highway", "residential", 15).unwrap();
        assert_eq!(r.color, Some(Color::from_rgb(0xFF, 0, 0)), "apply 应覆盖父 case 颜色");
        assert_eq!(r.stroke_width, Some(7.0), "apply 应覆盖父 case 线宽");
    }

    /// P1 #54：text_size / text_color / dasharray 解析测试
    #[test]
    fn parses_text_and_dasharray() {
        let xml = r##"<renderingStyle name="t">
          <text>
            <case tag="place" value="city" textSize="14" textColor="#333333"/>
          </text>
          <line>
            <case tag="highway" value="footway" color="#999999" dasharray="5,3"/>
          </line>
        </renderingStyle>"##;
        let st = RenderStyle::parse(xml).unwrap();
        // 文字规则
        let t = st.lookup("place", "city", 15).unwrap();
        assert_eq!(t.kind, RuleKind::Text);
        assert_eq!(t.text_size, Some(14.0));
        assert_eq!(t.text_color, Some(Color::from_rgb(0x33, 0x33, 0x33)));
        // 虚线规则
        let l = st.lookup("highway", "footway", 15).unwrap();
        assert_eq!(l.dasharray, Some(vec![5.0, 3.0]));
    }

    #[test]
    fn night_mode_conditions_select_distinct_colors() {
        let xml = r##"<renderingStyle name="t">
          <line>
            <case tag="highway" value="residential" color="#dddddd"/>
            <case tag="highway" value="residential" nightMode="true" color="#222222"/>
          </line>
        </renderingStyle>"##;
        let st = RenderStyle::parse(xml).unwrap();
        let day = st.lookup_with("highway", "residential", 15, &RenderContext::default()).unwrap();
        let night = st.lookup_with("highway", "residential", 15,
            &RenderContext { night: true, ..Default::default() }).unwrap();
        assert_eq!(day.color, Some(Color::from_rgb(0xDD, 0xDD, 0xDD)));
        assert_eq!(night.color, Some(Color::from_rgb(0x22, 0x22, 0x22)));
    }

    #[test]
    fn road_style_and_app_mode_conditions() {
        let xml = r##"<renderingStyle name="t">
          <line>
            <case tag="highway" value="primary" color="#ff0000"/>
            <case tag="highway" value="primary" roadStyle="germanRoadAtlas" color="#ffff00"/>
            <case tag="highway" value="primary" appMode="bicycle" color="#00ff00"/>
          </line>
        </renderingStyle>"##;
        let st = RenderStyle::parse(xml).unwrap();
        let base = st.lookup("highway", "primary", 15).unwrap();
        assert_eq!(base.color, Some(Color::from_rgb(0xFF, 0, 0)));
        let de = st.lookup_with("highway", "primary", 15,
            &RenderContext { road_style: "germanRoadAtlas".into(), ..Default::default() }).unwrap();
        assert_eq!(de.color, Some(Color::from_rgb(0xFF, 0xFF, 0)));
        let bike = st.lookup_with("highway", "primary", 15,
            &RenderContext { app_mode: "bicycle".into(), ..Default::default() }).unwrap();
        assert_eq!(bike.color, Some(Color::from_rgb(0, 0xFF, 0)));
        let unmatched = st.lookup_with("highway", "primary", 15,
            &RenderContext { road_style: "unknown".into(), ..Default::default() }).unwrap();
        assert_eq!(unmatched.color, Some(Color::from_rgb(0xFF, 0, 0)));
    }

    #[test]
    fn parses_builtin_default_style() {
        let path = RenderStyle::builtin_dir().join("default.render.xml");
        let st = RenderStyle::open(&path).expect("默认样式应可解析");
        assert!(st.rules.len() > 100, "规则数={}", st.rules.len());
        let motor = st.lookup("highway", "motorway", 10).expect("motorway 规则");
        assert_eq!(motor.kind, RuleKind::Line);
        assert!(motor.color.is_some(), "motorway 颜色应解析成功，实际={:?}", motor.color);
        assert!(st.lookup("highway", "residential", 15).is_some());
        assert!(st.lookup("building", "yes", 15).is_some() || st.lookup("building", "*", 15).is_some());
    }

    #[test]
    fn apply_if_night_color_selects_distinct_style() {
        // OsmAnd 常见写法：基础规则 + apply_if any_night_color=true 生成夜间版本
        let xml = r##"<renderingStyle name="t">
          <line>
            <case tag="highway" value="residential" color="#dddddd">
              <apply_if any_night_color="true" color="#222222"/>
            </case>
          </line>
        </renderingStyle>"##;
        let st = RenderStyle::parse(xml).unwrap();
        // 应有 2 条规则：基础 + 影子
        let (base, shadow) = {
            let mut base = None;
            let mut shadow = None;
            for r in &st.rules {
                if r.apply_if_cond.is_some() { shadow = Some(r.clone()); }
                else { base = Some(r.clone()); }
            }
            (base.unwrap(), shadow.expect("apply_if 应生成影子规则"))
        };
        assert_eq!(base.color, Some(Color::from_rgb(0xDD, 0xDD, 0xDD)));
        assert_eq!(shadow.color, Some(Color::from_rgb(0x22, 0x22, 0x22)));
        // 日间：基础规则生效（base 无 apply_if，能命中；shadow 是 NightMode(true)，不命中）
        let day = st.lookup_with("highway", "residential", 15, &RenderContext::default()).unwrap();
        assert_eq!(day.color, Some(Color::from_rgb(0xDD, 0xDD, 0xDD)));
        // 夜间：shadow 优先
        let night = st.lookup_with("highway", "residential", 15,
            &RenderContext { night: true, ..Default::default() }).unwrap();
        assert_eq!(night.color, Some(Color::from_rgb(0x22, 0x22, 0x22)));
    }

    #[test]
    fn apply_if_tag_condition_generates_shadow_rule() {
        // 含 tag 条件的 apply_if 生成影子规则；目前无 object_tags 注入，依赖 tag 的条件不命中
        let xml = r##"<renderingStyle name="t">
          <line>
            <case tag="highway" value="residential" color="#dddddd">
              <apply_if tag="bridge" equals="yes" color="#ff0000"/>
            </case>
          </line>
        </renderingStyle>"##;
        let st = RenderStyle::parse(xml).unwrap();
        // 应有 2 条规则：base + shadow
        let shadow_count = st.rules.iter().filter(|r| r.apply_if_cond.is_some()).count();
        assert_eq!(shadow_count, 1, "apply_if tag=bridge equals=yes 应生成 1 条影子规则");
        // 不传 object_tags 时：依赖 tag 的 shadow 不命中，基础规则生效
        let day = st.lookup_with("highway", "residential", 15, &RenderContext::default()).unwrap();
        assert_eq!(day.color, Some(Color::from_rgb(0xDD, 0xDD, 0xDD)));
        // 注入对象标签后：apply_if 影子规则命中
        let mut tags = HashMap::new();
        tags.insert("bridge".to_string(), "yes".to_string());
        let ctx = RenderContext { object_tags: Some(tags.clone()), ..Default::default() };
        let bridge = st.lookup_with("highway", "residential", 15, &ctx).unwrap();
        assert_eq!(bridge.color, Some(Color::from_rgb(0xFF, 0, 0)));
        // UI 关闭条件样式后：影子规则整体剔除，回到基础样式
        let off = RenderContext { apply_if_enabled: false, object_tags: Some(tags), ..Default::default() };
        let plain = st.lookup_with("highway", "residential", 15, &off).unwrap();
        assert_eq!(plain.color, Some(Color::from_rgb(0xDD, 0xDD, 0xDD)));
    }

    #[test]
    fn plain_apply_still_overrides_without_shadow() {
        // 不带条件的 <apply> 仍按旧行为：直接覆盖父 case 属性，不生成影子规则
        let xml = r##"<renderingStyle name="t">
          <line>
            <case tag="highway" value="residential" color="#dddddd">
              <apply color="#ff0000"/>
            </case>
          </line>
        </renderingStyle>"##;
        let st = RenderStyle::parse(xml).unwrap();
        assert_eq!(st.rules.len(), 1, "plain <apply> 不应生成额外影子规则");
        let r = st.lookup("highway", "residential", 15).unwrap();
        assert_eq!(r.color, Some(Color::from_rgb(0xFF, 0, 0)));
    }
}
