// 插件注册表：OsmAnd 官方插件 ID/名称/类别/默认启用状态
// 不做运行时动态加载（见 PARITY.md 第6行：不做插件市场），
// 仅提供 ID/目录识别 + 启用状态查询，供 UI 显示与功能开关判断。

/// 插件类别
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginCategory {
    Maps,        // 地图扩展（等高线、地貌等）
    Navigation,  // 导航辅助（车道、速度限制等）
    Utilities,   // 实用工具（行程编辑、GPX 等）
    External,    // 外部数据集成（天气、AIS、传感器）
    Access,      // 无障碍（Parkinson 模式等）
}

/// 插件元数据（静态注册，对齐 OsmAnd src/net/osmand/plus/plugins/*）
#[derive(Clone, Copy, Debug)]
pub struct PluginInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub category: PluginCategory,
    /// 默认启用状态（对齐 OsmAnd 首选项默认值）
    pub default_enabled: bool,
    /// P1 #60：插件消费的数据类型（空=无外部数据）
    pub data_consumed: &'static str,
}

/// 官方插件注册表（按 OsmAnd 4.12 内置插件清单）
pub static PLUGIN_REGISTRY: &[PluginInfo] = &[
    PluginInfo { id: "osmand.srtm",            name: "SRTM 等高线",       description: "地形等高线与坡度渲染",                       category: PluginCategory::Maps,       default_enabled: false, data_consumed: "SRTM DEM 高程栅格" },
    PluginInfo { id: "osmand.skimaps",         name: "滑雪地图",          description: "雪道难度等级、索道、雪场标记",               category: PluginCategory::Maps,       default_enabled: false, data_consumed: "OBF ski_map 图层" },
    PluginInfo { id: "osmand.parkinsondog",    name: "Parkinson 模式",    description: "大按钮语音优先界面，方便震颤用户操作",       category: PluginCategory::Access,    default_enabled: false, data_consumed: "" },
    PluginInfo { id: "osmand.travelnotes",     name: "旅游指南",          description: "Wikipedia/Wikivoyage 离线景点介绍",          category: PluginCategory::Utilities, default_enabled: false, data_consumed: "Wikivoyage OBF 索引" },
    PluginInfo { id: "osmand.trips",           name: "行程编辑",          description: "GPX 行程记录/编辑/导出",                     category: PluginCategory::Utilities,   default_enabled: true, data_consumed: "GPX 轨迹文件" },
    PluginInfo { id: "osmand.telegram",        name: "Telegram 分享",     description: "位置/路线一键分享到 Telegram",               category: PluginCategory::External,   default_enabled: false, data_consumed: "Telegram Bot API" },
    PluginInfo { id: "osmand.externalsensors", name: "外部传感器",        description: "BLE/ANT+ 心率、速度、踏频等设备接入",        category: PluginCategory::External,   default_enabled: false, data_consumed: "BLE/ANT+ 传感器数据" },
    PluginInfo { id: "osmand.weather",         name: "天气图层",          description: "实时天气、雷达、预报叠加在地图上",           category: PluginCategory::External,   default_enabled: false, data_consumed: "OpenWeatherMap API" },
    PluginInfo { id: "osmand.aistracker",      name: "AIS 船舶追踪",      description: "近岸船舶位置与状态显示",                     category: PluginCategory::External,   default_enabled: false, data_consumed: "AIS 船舶基站信号" },
    PluginInfo { id: "osmand.development",     name: "开发模式",          description: "调试信息、图层顺序、开发者选项",             category: PluginCategory::Utilities,  default_enabled: false, data_consumed: "" },
];

/// 按 ID 查找插件
pub fn find_plugin(id: &str) -> Option<&'static PluginInfo> {
    PLUGIN_REGISTRY.iter().find(|p| p.id == id)
}

/// 列出指定类别的所有插件
pub fn list_by_category(cat: PluginCategory) -> Vec<&'static PluginInfo> {
    PLUGIN_REGISTRY.iter().filter(|p| p.category == cat).collect()
}

/// 列出全部插件（UI 插件目录用）
pub fn list_all() -> &'static [PluginInfo] {
    PLUGIN_REGISTRY
}

/// 插件总数
pub fn count() -> usize {
    PLUGIN_REGISTRY.len()
}

/// 默认启用的插件数（OsmAnd 首次启动的启用状态）
pub fn count_default_enabled() -> usize {
    PLUGIN_REGISTRY.iter().filter(|p| p.default_enabled).count()
}

/// P1 #60：生成插件列表状态行（用于设置面板显示）
pub fn plugin_summary() -> String {
    let total = count();
    let with_data = PLUGIN_REGISTRY.iter().filter(|p| !p.data_consumed.is_empty()).count();
    format!("插件：{} 个（{} 个消费外部数据）", total, with_data)
}

/// P1 #60：列出消费指定数据类型的插件（如 "SRTM" / "BLE" / "OpenWeather"）
pub fn plugins_consuming(keyword: &str) -> Vec<&'static PluginInfo> {
    PLUGIN_REGISTRY.iter()
        .filter(|p| p.data_consumed.to_lowercase().contains(&keyword.to_lowercase()))
        .collect()
}

// ---------- 测试 ----------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_contains_key_plugins() {
        // OsmAnd 最核心的 5 个插件必须存在
        assert!(find_plugin("osmand.srtm").is_some());
        assert!(find_plugin("osmand.weather").is_some());
        assert!(find_plugin("osmand.externalsensors").is_some());
        assert!(find_plugin("osmand.trips").is_some());
        assert!(find_plugin("osmand.parkinsondog").is_some());
    }

    #[test]
    fn unknown_plugin_returns_none() {
        assert!(find_plugin("osmand.not_exist").is_none());
        assert!(find_plugin("").is_none());
    }

    #[test]
    fn list_by_category_returns_correct_subset() {
        let maps = list_by_category(PluginCategory::Maps);
        assert!(maps.iter().all(|p| p.category == PluginCategory::Maps));
        // Maps 类至少包含 srtm 和 skimaps
        assert!(maps.iter().any(|p| p.id == "osmand.srtm"));
        assert!(maps.iter().any(|p| p.id == "osmand.skimaps"));
    }

    #[test]
    fn count_and_default_enabled_consistent() {
        assert_eq!(count(), PLUGIN_REGISTRY.len());
        // 默认启用的（trips）
        assert!(count_default_enabled() >= 1);
        assert!(count_default_enabled() < count());
    }

    #[test]
    fn all_plugin_ids_have_basic_metadata() {
        for p in PLUGIN_REGISTRY {
            assert!(!p.id.is_empty(), "插件 ID 为空");
            assert!(p.id.starts_with("osmand."), "插件 ID 应以 osmand. 开头: {}", p.id);
            assert!(!p.name.is_empty(), "插件 {} 名称为空", p.id);
            assert!(!p.description.is_empty(), "插件 {} 描述为空", p.id);
        }
    }

    /// P1 #60：插件数据消费字段测试
    #[test]
    fn plugin_data_consumed_field() {
        // SRTM 消费 SRTM DEM 高程栅格
        let srtm = find_plugin("osmand.srtm").unwrap();
        assert!(srtm.data_consumed.contains("SRTM"));
        // 天气消费 OpenWeatherMap API
        let weather = find_plugin("osmand.weather").unwrap();
        assert!(weather.data_consumed.contains("OpenWeather"));
        // 外部传感器消费 BLE/ANT+
        let sensors = find_plugin("osmand.externalsensors").unwrap();
        assert!(sensors.data_consumed.contains("BLE"));
        // Parkinson 模式无外部数据
        let parkinson = find_plugin("osmand.parkinsondog").unwrap();
        assert!(parkinson.data_consumed.is_empty());
    }

    #[test]
    fn plugin_summary_and_consuming() {
        let summary = plugin_summary();
        assert!(summary.contains("插件"));
        assert!(summary.contains("10"));
        // 搜索 "SRTM" 应返回 srtm 插件
        let srtm_plugins = plugins_consuming("SRTM");
        assert_eq!(srtm_plugins.len(), 1);
        assert_eq!(srtm_plugins[0].id, "osmand.srtm");
        // 搜索 "BLE" 应返回 externalsensors
        let ble_plugins = plugins_consuming("BLE");
        assert!(ble_plugins.iter().any(|p| p.id == "osmand.externalsensors"));
    }
}
