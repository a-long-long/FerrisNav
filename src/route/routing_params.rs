// OsmAnd routing.xml 参数解析（对齐 nav-desktop RoutingConfiguration）：
// 顶层 <attribute> + <routingProfile> 的 <attribute>/<parameter> 列表，
// 把影响 A* 的关键参数（速度系数/启发系数/高速惩罚/最大速度）接进路线规划。

use quick_xml::events::Event;
use quick_xml::reader::Reader;
use std::collections::HashMap;
use std::path::Path;

#[derive(Clone, Debug, Default)]
pub struct RoutingProfile {
    pub name: String,
    pub params: HashMap<String, String>,
}

#[derive(Clone, Debug)]
pub struct RoutingParams {
    pub global: HashMap<String, String>,
    pub profiles: Vec<RoutingProfile>,
}

impl RoutingParams {
    pub fn parse(xml: &str) -> Result<Self, String> {
        let mut reader = Reader::from_str(xml);
        reader.trim_text(true);
        let mut global = HashMap::new();
        let mut profiles: Vec<RoutingProfile> = Vec::new();
        let mut in_profile: Option<usize> = None;
        loop {
            match reader.read_event().map_err(|e| e.to_string())? {
                Event::Start(ref e) | Event::Empty(ref e) => {
                    let tag = String::from_utf8_lossy(e.local_name().as_ref()).to_string();
                    let attrs: HashMap<String, String> = e.attributes().with_checks(false).flatten()
                        .map(|a| (String::from_utf8_lossy(a.key.as_ref()).to_string(),
                                  String::from_utf8_lossy(&a.value).to_string())).collect();
                    match tag.as_str() {
                        "attribute" | "parameter" => {
                            if let (Some(n), Some(v)) = (attrs.get("name"), attrs.get("value")) {
                                if !v.is_empty() {
                                    if let Some(i) = in_profile {
                                        profiles[i].params.insert(n.clone(), v.clone());
                                    } else {
                                        global.insert(n.clone(), v.clone());
                                    }
                                }
                            }
                        }
                        "routingProfile" => {
                            if let Some(n) = attrs.get("name") {
                                let mut profile = RoutingProfile { name: n.clone(), params: HashMap::new() };
                                // P1 #2：解析 routingProfile 标签自身属性（minSpeed/defaultSpeed/maxSpeed/heuristicCoefficient 等）
                                // 这些属性直接影响 A* 速度估算
                                for (k, v) in &attrs {
                                    if k != "name" && !v.is_empty() {
                                        profile.params.insert(k.clone(), v.clone());
                                    }
                                }
                                profiles.push(profile);
                                in_profile = Some(profiles.len() - 1);
                            }
                        }
                        _ => {}
                    }
                }
                Event::End(ref e) => {
                    if e.local_name().as_ref() == b"routingProfile" { in_profile = None; }
                }
                Event::Eof => break,
                _ => {}
            }
        }
        Ok(Self { global, profiles })
    }

    pub fn open_builtin() -> Result<Self, String> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("res/routing/routing.xml");
        Self::parse(&std::fs::read_to_string(path).map_err(|e| e.to_string())?)
    }

    pub fn profile(&self, name: &str) -> Option<&RoutingProfile> {
        self.profiles.iter().find(|p| p.name == name)
    }

    fn value(&self, profile: &str, key: &str) -> Option<&str> {
        self.profile(profile).and_then(|p| p.params.get(key))
            .or_else(|| self.global.get(key))
            .map(|s| s.as_str())
    }

    /// 启发函数系数（默认 1）
    pub fn heuristic_coefficient(&self, profile: &str) -> f64 {
        self.value(profile, "heuristicCoefficient").and_then(|s| s.parse().ok()).unwrap_or(1.0)
    }

    /// 速度系数（默认 1）
    pub fn speed_factor(&self, profile: &str) -> f64 {
        self.value(profile, "speedFactor").and_then(|s| s.parse().ok()).unwrap_or(1.0)
    }

    /// 高速惩罚系数（默认 1；0 表示完全避开）
    pub fn motorway_factor(&self, profile: &str) -> f64 {
        self.value(profile, "motorwayFactor").and_then(|s| s.parse().ok()).unwrap_or(1.0)
    }

    /// P1-1：默认速度（m/s）。routing.xml 中速度单位为 km/h（如 car defaultSpeed=45），
    /// 这里统一换算为 m/s；缺省值本身已是 m/s。
    pub fn default_speed(&self, profile: &str) -> f64 {
        self.value(profile, "defaultSpeed")
            .and_then(|s| s.parse::<f64>().ok())
            .map(|kmh| kmh / 3.6)
            .unwrap_or(8.0)
    }

    /// P1-1：最大速度（m/s），由 routing.xml 的 km/h 换算
    pub fn max_speed(&self, profile: &str) -> f64 {
        self.value(profile, "maxSpeed")
            .and_then(|s| s.parse::<f64>().ok())
            .map(|kmh| kmh / 3.6)
            .unwrap_or(40.0)
    }

    /// P1-1：最小速度（m/s），由 routing.xml 的 km/h 换算
    pub fn min_speed(&self, profile: &str) -> f64 {
        self.value(profile, "minSpeed")
            .and_then(|s| s.parse::<f64>().ok())
            .map(|kmh| kmh / 3.6)
            .unwrap_or(1.0)
    }

    /// P1 #2：sharpTurn 惩罚（秒），急转弯延迟
    pub fn sharp_turn_penalty(&self, profile: &str) -> f64 {
        self.value(profile, "sharpTurn").and_then(|s| s.parse().ok()).unwrap_or(0.0)
    }

    /// P1 #2：slightTurn 惩罚（秒），缓转弯延迟
    pub fn slight_turn_penalty(&self, profile: &str) -> f64 {
        self.value(profile, "slightTurn").and_then(|s| s.parse().ok()).unwrap_or(0.0)
    }

    /// 参数总数（诊断）
    pub fn count(&self) -> usize { self.global.len() + self.profiles.iter().map(|p| p.params.len()).sum::<usize>() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_builtin_routing_xml() {
        let p = RoutingParams::open_builtin().expect("routing.xml");
        assert!(p.count() >= 30, "参数数={}", p.count());
        assert!(p.profiles.len() >= 5, "profile 数={}", p.profiles.len());
        assert!(p.profile("car").is_some());
        assert!(p.profile("bicycle").is_some() || p.profile("bike").is_some());
        assert_eq!(p.global.get("planRoadDirection").map(|s| s.as_str()), Some("0"));
        assert_eq!(p.global.get("zoomToLoadTiles").map(|s| s.as_str()), Some("16"));
    }

    #[test]
    fn parses_inline_profile_overrides() {
        let xml = r##"<osmand_routing_config>
          <attribute name="heuristicCoefficient" value="1.2"/>
          <routingProfile name="car">
            <attribute name="speedFactor" value="1.5"/>
            <attribute name="motorwayFactor" value="0"/>
          </routingProfile>
        </osmand_routing_config>"##;
        let p = RoutingParams::parse(xml).unwrap();
        assert_eq!(p.heuristic_coefficient("car"), 1.2);
        assert_eq!(p.speed_factor("car"), 1.5);
        assert_eq!(p.motorway_factor("car"), 0.0);
        assert_eq!(p.speed_factor("bicycle"), 1.0);
    }
}
