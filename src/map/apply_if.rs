// <apply_if> 条件表达式评估
//
// OsmAnd render.xml 里 <apply_if> 用法：
//   <apply_if tag="ref" equals="A1" color="#ff0000"/>       仅当对象有 ref=A1
//   <apply_if tag="maxspeed" greater="80" strokeWidth="8"/>  仅当 maxspeed>80
//   <apply_if tag="oneway" equals="yes" strokeWidth="6"/>   仅当 oneway=yes
//   <apply_if tag="bridge" equals="yes" bridgeColor="#..."/>
//   <apply_if any_night_color="true" color="#abcdef"/>     夜间模式下用另一套颜色
//
// 我们把 apply_if 的条件编译为 ApplyIfExpr，渲染时根据 OBF MapObject 标签 + 上下文评估。
// 如果表达式为 false，整个 apply_if 的属性不生效。

use std::collections::HashMap;

/// 单个 apply_if 条件
#[derive(Clone, Debug, PartialEq)]
pub enum ApplyIfExpr {
    /// 对象的 tag 存在且 value 等于
    Eq { tag: String, value: String },
    /// 对象的 tag 存在且 value 数值大于（解析失败时不匹配）
    Greater { tag: String, value: f64 },
    /// 对象的 tag 存在且 value 数值小于
    Less { tag: String, value: f64 },
    /// 对象有该 tag（任意值）
    Has { tag: String },
    /// 夜间模式下生效（OsmAnd 文档中使用 any_night_color 触发夜间差异样式）
    NightMode(bool),
}

impl ApplyIfExpr {
    /// 从 apply_if 元素的属性集提取条件；返回 None 表示这是无条件 apply
    ///
    /// 我们用启发式：以下任意一个属性存在即视为条件：
    ///   - equals="xxx"
    ///   - greater="xxx"
    ///   - less="xxx"
    ///   - any_night_color="true"/"false"
    ///   - tag="xxx" 且没有 equals/greater/less → Has
    pub fn from_attrs(attrs: &HashMap<String, String>) -> Option<ApplyIfExpr> {
        let tag = attrs.get("tag")?.clone();
        if let Some(eq) = attrs.get("equals") {
            return Some(ApplyIfExpr::Eq { tag, value: eq.clone() });
        }
        if let Some(g) = attrs.get("greater").and_then(|s| s.parse::<f64>().ok()) {
            return Some(ApplyIfExpr::Greater { tag, value: g });
        }
        if let Some(l) = attrs.get("less").and_then(|s| s.parse::<f64>().ok()) {
            return Some(ApplyIfExpr::Less { tag, value: l });
        }
        Some(ApplyIfExpr::Has { tag })
    }

    /// 从任何属性集判断是否含 nightMode 条件（优先级高于 tag 条件）
    pub fn from_night_attrs(attrs: &HashMap<String, String>) -> Option<ApplyIfExpr> {
        attrs.get("any_night_color").and_then(|s| match s.as_str() {
            "true" => Some(ApplyIfExpr::NightMode(true)),
            "false" => Some(ApplyIfExpr::NightMode(false)),
            _ => None,
        })
    }

    /// 评估条件
    ///
    /// - `object_tags`：OBF MapObject 的 (key, value) 标签表
    /// - `night`：当前渲染上下文是否夜间
    pub fn eval(&self, object_tags: &HashMap<String, String>, night: bool) -> bool {
        match self {
            ApplyIfExpr::Eq { tag, value } => {
                object_tags.get(tag).map(|v| v == value).unwrap_or(false)
            }
            ApplyIfExpr::Greater { tag, value } => {
                object_tags.get(tag).and_then(|v| v.parse::<f64>().ok())
                    .map(|x| x > *value).unwrap_or(false)
            }
            ApplyIfExpr::Less { tag, value } => {
                object_tags.get(tag).and_then(|v| v.parse::<f64>().ok())
                    .map(|x| x < *value).unwrap_or(false)
            }
            ApplyIfExpr::Has { tag } => object_tags.contains_key(tag),
            ApplyIfExpr::NightMode(expected) => night == *expected,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn eq_matches_exact() {
        let e = ApplyIfExpr::Eq { tag: "ref".into(), value: "A1".into() };
        assert!(e.eval(&tags(&[("ref", "A1")]), false));
        assert!(!e.eval(&tags(&[("ref", "A2")]), false));
        assert!(!e.eval(&tags(&[]), false));
    }

    #[test]
    fn greater_parses_number() {
        let e = ApplyIfExpr::Greater { tag: "maxspeed".into(), value: 80.0 };
        assert!(e.eval(&tags(&[("maxspeed", "120")]), false));
        assert!(!e.eval(&tags(&[("maxspeed", "60")]), false));
        assert!(!e.eval(&tags(&[("maxspeed", "fast")]), false));
    }

    #[test]
    fn less_parses_number() {
        let e = ApplyIfExpr::Less { tag: "maxspeed".into(), value: 30.0 };
        assert!(e.eval(&tags(&[("maxspeed", "20")]), false));
        assert!(!e.eval(&tags(&[("maxspeed", "40")]), false));
    }

    #[test]
    fn has_matches_any_value() {
        let e = ApplyIfExpr::Has { tag: "bridge".into() };
        assert!(e.eval(&tags(&[("bridge", "yes")]), false));
        assert!(e.eval(&tags(&[("bridge", "no")]), false));
        assert!(!e.eval(&tags(&[]), false));
    }

    #[test]
    fn night_mode_conditional() {
        let day = ApplyIfExpr::NightMode(false);
        let night = ApplyIfExpr::NightMode(true);
        assert!(day.eval(&tags(&[]), false));
        assert!(!day.eval(&tags(&[]), true));
        assert!(night.eval(&tags(&[]), true));
        assert!(!night.eval(&tags(&[]), false));
    }

    #[test]
    fn from_attrs_prefers_equals_over_has() {
        let mut a = HashMap::new();
        a.insert("tag".into(), "ref".into());
        a.insert("equals".into(), "A1".into());
        a.insert("greater".into(), "100".into()); // 应被忽略
        match ApplyIfExpr::from_attrs(&a) {
            Some(ApplyIfExpr::Eq { value, .. }) => assert_eq!(value, "A1"),
            other => panic!("expected Eq, got {:?}", other),
        }
    }

    #[test]
    fn from_night_attrs_handles_flag() {
        let mut a = HashMap::new();
        a.insert("any_night_color".into(), "true".into());
        match ApplyIfExpr::from_night_attrs(&a) {
            Some(ApplyIfExpr::NightMode(true)) => {}
            other => panic!("expected NightMode(true), got {:?}", other),
        }
    }
}
