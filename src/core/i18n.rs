// P2 #14 多语言：zh-CN / en-US 键值字典。
// 对齐 OsmAnd 117 语言资源的子集（先做核心 UI 文案，后续按需扩展）。
// 用法：t("search.placeholder") 返回当前语言对应字符串。

use crate::core::settings::Settings;

/// 支持的语言代码
pub const LANG_ZH_CN: &str = "zh-CN";
pub const LANG_EN_US: &str = "en-US";

/// 全部支持的语言（用于 UI 下拉）
pub fn available_languages() -> &'static [(&'static str, &'static str)] {
    &[(LANG_ZH_CN, "中文（简体）"), (LANG_EN_US, "English (US)")]
}

/// 当前语言（从 settings 读取，默认 zh-CN）
pub fn current_language(settings: &Settings) -> String {
    let s = settings.get("ui.language", LANG_ZH_CN);
    if available_languages().iter().any(|(code, _)| *code == s.as_str()) {
        s
    } else {
        LANG_ZH_CN.to_string()
    }
}

/// 取翻译。找不到 key 时返回 key 本身（便于排查）
pub fn t(key: &str, lang: &str) -> &'static str {
    let dict = if lang == LANG_EN_US { EN_DICT } else { ZH_DICT };
    match dict.iter().find(|(k, _)| *k == key) {
        Some((_, v)) => v,
        None => {
            // 找不到时返回一个静态占位符；调用方需自行处理
            "(missing)"
        }
    }
}

/// zh-CN 字典（核心 UI 文案）
const ZH_DICT: &[(&str, &str)] = &[
    ("app.title", "FerrisNav 离线导航"),
    ("search.placeholder", "搜索地点 / POI"),
    ("search.button", "搜索"),
    ("search.history.empty", "尚未搜索"),
    ("settings.title", "设置"),
    ("settings.map", "地图"),
    ("settings.gps", "定位"),
    ("settings.route", "路线"),
    ("layers.tiles", "瓦片底图"),
    ("layers.terrain", "地形阴影"),
    ("layers.vector", "OBF 矢量"),
    ("layers.labels", "文字注记"),
    ("layers.poi_icons", "POI 图标"),
    ("layers.route", "路线"),
    ("layers.gps", "GPS 位置"),
    ("layers.gpx", "GPX 轨迹"),
    ("hint.gps.waiting", "正在搜索 GPS 信号…"),
    ("hint.gps.no_fix", "无 GPS 信号"),
    ("hint.route.planning", "正在规划路线…"),
    ("hint.route.failed", "路线规划失败"),
    ("quick.open", "长按打开快捷菜单"),
    ("quick.navigate", "导航"),
    ("quick.favorite", "加收藏"),
    ("quick.measure", "测距"),
];

/// en-US 字典
const EN_DICT: &[(&str, &str)] = &[
    ("app.title", "FerrisNav Offline Navigation"),
    ("search.placeholder", "Search places / POI"),
    ("search.button", "Search"),
    ("search.history.empty", "No searches yet"),
    ("settings.title", "Settings"),
    ("settings.map", "Map"),
    ("settings.gps", "GPS"),
    ("settings.route", "Route"),
    ("layers.tiles", "Tile basemap"),
    ("layers.terrain", "Hillshade"),
    ("layers.vector", "OBF vector"),
    ("layers.labels", "Labels"),
    ("layers.poi_icons", "POI icons"),
    ("layers.route", "Route"),
    ("layers.gps", "GPS location"),
    ("layers.gpx", "GPX track"),
    ("hint.gps.waiting", "Searching for GPS signal…"),
    ("hint.gps.no_fix", "No GPS fix"),
    ("hint.route.planning", "Planning route…"),
    ("hint.route.failed", "Route planning failed"),
    ("quick.open", "Long-press for quick actions"),
    ("quick.navigate", "Navigate"),
    ("quick.favorite", "Add favorite"),
    ("quick.measure", "Measure"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zh_default() {
        assert_eq!(t("search.button", LANG_ZH_CN), "搜索");
        assert_eq!(t("layers.terrain", LANG_ZH_CN), "地形阴影");
    }

    #[test]
    fn en_lookup() {
        assert_eq!(t("search.button", LANG_EN_US), "Search");
        assert_eq!(t("layers.terrain", LANG_EN_US), "Hillshade");
    }

    #[test]
    fn unknown_key_returns_placeholder() {
        assert_eq!(t("nonexistent.key", LANG_ZH_CN), "(missing)");
    }

    #[test]
    fn all_available_languages_have_two_entries() {
        assert!(available_languages().len() >= 2);
    }

    #[test]
    fn zh_and_en_have_same_keys() {
        // 保证 zh/en 字典 key 数量一致（避免漏翻）
        assert_eq!(ZH_DICT.len(), EN_DICT.len());
        for (k, _) in ZH_DICT {
            assert!(EN_DICT.iter().any(|(ek, _)| ek == k), "EN missing key: {}", k);
        }
    }
}
