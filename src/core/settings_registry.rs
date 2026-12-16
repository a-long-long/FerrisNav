// 设置项注册表：结构化管理 OsmAnd 官方设置项的 key/默认值/中文说明
// 对齐 OsmAnd/res/values/strings.xml 中的设置项与 SharedPreferences 默认值

/// 设置项类型
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SettingType {
    Bool,
    Int,
    Float,
    String,
}

/// 设置项定义
#[derive(Clone, Debug)]
pub struct SettingDef {
    pub key: &'static str,
    pub name_zh: &'static str,
    pub setting_type: SettingType,
    /// 默认值（字符串表示）
    pub default_value: &'static str,
    /// 说明
    pub description: &'static str,
    /// 分类
    pub category: SettingCategory,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SettingCategory {
    Map,       // 地图显示
    Route,     // 路线规划
    Voice,     // 语音播报
    Gps,       // 定位
    Ui,        // 界面
    Privacy,   // 隐私
}

/// 官方设置项注册表（对齐 OsmAnd SharedPreferences 默认值）
pub static SETTINGS_REGISTRY: &[SettingDef] = &[
    // 地图显示
    SettingDef {
        key: "map.zoom", name_zh: "默认缩放",
        setting_type: SettingType::Float, default_value: "12.0",
        description: "启动时的默认缩放级别", category: SettingCategory::Map,
    },
    SettingDef {
        key: "map.lang", name_zh: "地图语言",
        setting_type: SettingType::String, default_value: "zh_CN",
        description: "路名/POI 显示语言（zh_CN/en/ru/auto）", category: SettingCategory::Map,
    },
    SettingDef {
        key: "daynight", name_zh: "日夜模式",
        setting_type: SettingType::String, default_value: "auto",
        description: "auto/day/night", category: SettingCategory::Map,
    },
    SettingDef {
        key: "poi.show", name_zh: "显示 POI",
        setting_type: SettingType::Bool, default_value: "1",
        description: "在地图上显示 POI 图标", category: SettingCategory::Map,
    },
    SettingDef {
        key: "grid", name_zh: "显示网格",
        setting_type: SettingType::Bool, default_value: "0",
        description: "显示坐标网格线", category: SettingCategory::Map,
    },
    SettingDef {
        key: "favorites.show", name_zh: "显示收藏夹",
        setting_type: SettingType::Bool, default_value: "1",
        description: "在地图上显示收藏夹标记", category: SettingCategory::Map,
    },
    SettingDef {
        key: "gpx.show", name_zh: "显示 GPX 轨迹",
        setting_type: SettingType::Bool, default_value: "1",
        description: "在地图上显示已加载的 GPX 轨迹", category: SettingCategory::Map,
    },
    // 路线规划
    SettingDef {
        key: "vehicle", name_zh: "交通工具",
        setting_type: SettingType::String, default_value: "car",
        description: "car/bicycle/pedestrian", category: SettingCategory::Route,
    },
    SettingDef {
        key: "route.alternative", name_zh: "显示备选路线",
        setting_type: SettingType::Bool, default_value: "1",
        description: "规划时同时计算备选路线", category: SettingCategory::Route,
    },
    SettingDef {
        key: "route.avoid_tolls", name_zh: "避开收费",
        setting_type: SettingType::Bool, default_value: "0",
        description: "规划路线时避开收费站", category: SettingCategory::Route,
    },
    SettingDef {
        key: "route.avoid_highways", name_zh: "避开高速",
        setting_type: SettingType::Bool, default_value: "0",
        description: "规划路线时避开高速公路", category: SettingCategory::Route,
    },
    SettingDef {
        key: "route.avoid_ferries", name_zh: "避开轮渡",
        setting_type: SettingType::Bool, default_value: "0",
        description: "规划路线时避开轮渡", category: SettingCategory::Route,
    },
    // 语音播报
    SettingDef {
        key: "voice", name_zh: "语音播报",
        setting_type: SettingType::Bool, default_value: "1",
        description: "转向/限速/告警语音播报开关", category: SettingCategory::Voice,
    },
    SettingDef {
        key: "voice.volume", name_zh: "语音音量",
        setting_type: SettingType::Int, default_value: "80",
        description: "0-100，播报音量百分比", category: SettingCategory::Voice,
    },
    SettingDef {
        key: "alarm.speed", name_zh: "超速告警",
        setting_type: SettingType::Bool, default_value: "1",
        description: "超速时语音告警", category: SettingCategory::Voice,
    },
    SettingDef {
        key: "alarm.speed_threshold", name_zh: "超速告警阈值",
        setting_type: SettingType::Int, default_value: "10",
        description: "超出限速多少百分比时告警", category: SettingCategory::Voice,
    },
    // GPS
    SettingDef {
        key: "gps.simulation", name_zh: "模拟定位",
        setting_type: SettingType::Bool, default_value: "0",
        description: "无 GPS 硬件时使用模拟位置", category: SettingCategory::Gps,
    },
    SettingDef {
        key: "gps.autostart", name_zh: "启动时自动定位",
        setting_type: SettingType::Bool, default_value: "1",
        description: "App 启动时自动开始 GPS 定位", category: SettingCategory::Gps,
    },
    // 界面
    SettingDef {
        key: "ui.hudLayout", name_zh: "HUD 布局",
        setting_type: SettingType::String, default_value: "phone",
        description: "phone（四角）/desktop（右侧竖排）", category: SettingCategory::Ui,
    },
    SettingDef {
        key: "ui.distance_units", name_zh: "距离单位",
        setting_type: SettingType::String, default_value: "metric",
        description: "metric（公里）/imperial（英里）", category: SettingCategory::Ui,
    },
    // 隐私
    SettingDef {
        key: "privacy.send_anonymous", name_zh: "发送匿名统计",
        setting_type: SettingType::Bool, default_value: "0",
        description: "匿名使用数据（不含位置）", category: SettingCategory::Privacy,
    },
];

/// 按 key 查找设置项定义
pub fn find(key: &str) -> Option<&'static SettingDef> {
    SETTINGS_REGISTRY.iter().find(|s| s.key == key)
}

/// 按分类列出设置项
pub fn list_by_category(cat: SettingCategory) -> Vec<&'static SettingDef> {
    SETTINGS_REGISTRY.iter().filter(|s| s.category == cat).collect()
}

/// 列出全部设置项
pub fn list_all() -> &'static [SettingDef] {
    SETTINGS_REGISTRY
}

/// 从注册表获取某 key 的默认值（替代硬编码）
pub fn default_for(key: &str) -> Option<&'static str> {
    find(key).map(|s| s.default_value)
}

// ---------- 测试 ----------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_has_official_defaults() {
        // 关键默认值必须与 OsmAnd 一致
        assert_eq!(default_for("vehicle"), Some("car"));
        assert_eq!(default_for("map.lang"), Some("zh_CN"));
        assert_eq!(default_for("daynight"), Some("auto"));
    }

    #[test]
    fn unknown_key_returns_none() {
        assert!(find("not_exist").is_none());
        assert!(default_for("not_exist").is_none());
    }

    #[test]
    fn list_by_category_returns_subset() {
        let map_settings = list_by_category(SettingCategory::Map);
        assert!(!map_settings.is_empty());
        assert!(map_settings.iter().all(|s| s.category == SettingCategory::Map));
    }

    #[test]
    fn all_entries_have_required_fields() {
        for s in SETTINGS_REGISTRY {
            assert!(!s.key.is_empty());
            assert!(!s.name_zh.is_empty());
            assert!(!s.default_value.is_empty());
        }
    }

    #[test]
    fn bool_defaults_are_0_or_1() {
        for s in SETTINGS_REGISTRY {
            if s.setting_type == SettingType::Bool {
                assert!(s.default_value == "0" || s.default_value == "1",
                    "{} 布尔默认值应为 0/1", s.key);
            }
        }
    }
}
