// P2 #4 图层体系：对齐 OsmAnd views/layers/ 的图层开关概念。
// 把渲染管线各步骤（瓦片/地形/矢量/注记/POI图标/路线/GPS/GPX）注册成独立图层，
// 用户可在图层页开关；状态持久化到 settings（key = layer.<name>）。

use crate::core::settings::Settings;

/// 已知图层 key 列表（按渲染顺序）
/// 对齐 OsmAnd views/layers/ 40+ 图层的核心子集
pub const LAYER_KEYS: &[&str] = &[
    "tiles",           // 瓦片底图（在线/MBTiles）
    "terrain",         // 地形山体阴影 + 等高线
    "vector",          // OBF 矢量（道路/水域/绿地）
    "labels",          // 路名/POI 文字注记
    "poi_icons",       // POI SVG 图标
    "favorites",       // 收藏夹标记点
    "route",           // 当前规划路线绿线
    "gpx",             // GPX 轨迹
    "gps",             // GPS 当前位置红点
    "street_name",     // 底部路名提示条（StreetNameHelperLayer）
    "distance_ruler",  // 距离标尺（DistanceRulerLayer）
    "context_menu",    // 长按/右键要素卡（ContextMenuLayer）
    "map_marker",      // 地图标记点（MapMarkerLayer）
];

/// 图层中文显示名（对齐 OsmAnd 官方图层类名）
pub fn layer_display_name(key: &str) -> &'static str {
    match key {
        "tiles" => "瓦片底图",
        "terrain" => "地形阴影/等高线",
        "vector" => "OBF 矢量（道路/水域）",
        "labels" => "路名/POI 注记",
        "poi_icons" => "POI 图标",
        "favorites" => "收藏夹标记",
        "route" => "规划路线",
        "gpx" => "GPX 轨迹",
        "gps" => "GPS 定位",
        "street_name" => "路名提示条",
        "distance_ruler" => "距离标尺",
        "context_menu" => "要素卡/长按菜单",
        "map_marker" => "地图标记点",
        _ => "未知图层",
    }
}

/// 默认图层开关：哪些默认开启
fn default_enabled(key: &str) -> bool {
    match key {
        // 地形默认关（在线下载慢），GPX 预留默认关
        "terrain" | "gpx" => false,
        // 收藏夹/要素卡/路名条默认开（OsmAnd 默认行为）
        _ => true,
    }
}

/// 图层开关集合（轻量 Copy，渲染管线每帧查询）
#[derive(Clone, Copy, Debug)]
pub struct LayerSet {
    /// 用位掩码存储 13 个图层的开关状态（bit0 = tiles, bit1 = terrain, ...）
    bits: u16,
}

impl Default for LayerSet {
    /// 默认状态：应用 default_enabled() 的开关组合
    fn default() -> Self {
        let mut bits = 0u16;
        for (i, &key) in LAYER_KEYS.iter().enumerate() {
            if default_enabled(key) {
                bits |= 1 << i;
            }
        }
        Self { bits }
    }
}

impl LayerSet {
    /// 从 settings 读取全部图层开关
    pub fn from_settings(settings: &Settings) -> Self {
        let mut bits = 0u16;
        for (i, &key) in LAYER_KEYS.iter().enumerate() {
            let default = default_enabled(key);
            let enabled = settings.get_bool(&format!("layer.{}", key), default);
            if enabled {
                bits |= 1 << i;
            }
        }
        Self { bits }
    }

    /// 把当前状态写回 settings
    pub fn save_to_settings(&self, settings: &mut Settings) {
        for &key in LAYER_KEYS.iter() {
            settings.put_bool(&format!("layer.{}", key), self.enabled(key));
        }
    }

    /// 查询某图层是否开启
    pub fn enabled(&self, key: &str) -> bool {
        let Some(idx) = LAYER_KEYS.iter().position(|&k| k == key) else {
            return true; // 未知图层默认开
        };
        self.bits & (1 << idx) != 0
    }

    /// 切换某图层开关，返回新状态
    pub fn toggle(&mut self, key: &str) -> bool {
        let Some(idx) = LAYER_KEYS.iter().position(|&k| k == key) else {
            return true;
        };
        let mask = 1 << idx;
        self.bits ^= mask;
        self.bits & mask != 0
    }

    /// 生成 UI 列表行："[√] 瓦片底图" / "[ ] 地形阴影/等高线"
    pub fn ui_lines(&self) -> Vec<String> {
        LAYER_KEYS.iter().map(|&key| {
            let mark = if self.enabled(key) { "√" } else { " " };
            format!("[{}] {}", mark, layer_display_name(key))
        }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_layers_mostly_on() {
        let s = LayerSet::default();
        assert!(s.enabled("tiles"));
        assert!(s.enabled("vector"));
        assert!(s.enabled("route"));
        assert!(!s.enabled("terrain"), "地形默认关");
        assert!(!s.enabled("gpx"), "GPX 默认关");
    }

    #[test]
    fn toggle_flips_state() {
        let mut s = LayerSet::default();
        assert!(!s.enabled("terrain"));
        let on = s.toggle("terrain");
        assert!(on);
        assert!(s.enabled("terrain"));
        let off = s.toggle("terrain");
        assert!(!off);
        assert!(!s.enabled("terrain"));
    }

    #[test]
    fn roundtrip_via_settings() {
        let mut settings = Settings::new_in_memory();
        let mut s = LayerSet::from_settings(&settings);
        // 默认状态保存
        s.save_to_settings(&mut settings);
        assert!(settings.get_bool("layer.tiles", false));
        assert!(!settings.get_bool("layer.terrain", true));
        // 切换 terrain 并保存
        s.toggle("terrain");
        s.save_to_settings(&mut settings);
        // 重新读取应一致
        let s2 = LayerSet::from_settings(&settings);
        assert!(s2.enabled("terrain"));
        assert!(s2.enabled("tiles"));
    }

    #[test]
    fn ui_lines_have_marks() {
        let s = LayerSet::default();
        let lines = s.ui_lines();
        assert_eq!(lines.len(), LAYER_KEYS.len());
        assert!(lines[0].contains("[√]"));   // tiles 默认开
        assert!(lines[1].contains("[ ]"));  // terrain 默认关
    }

    #[test]
    fn unknown_layer_defaults_on() {
        let s = LayerSet::default();
        assert!(s.enabled("nonexistent_layer"));
    }
}
