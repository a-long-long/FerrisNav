// P2 #14 多语言：zh-CN / en-US 键值字典。
// 对齐 OsmAnd 117 语言资源的子集（核心 UI 文案 80+ key，后续按需扩展）。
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

/// 取翻译。找不到 key 时返回 "(missing)" 占位符
pub fn t(key: &str, lang: &str) -> &'static str {
    let dict = if lang == LANG_EN_US { EN_DICT } else { ZH_DICT };
    match dict.iter().find(|(k, _)| *k == key) {
        Some((_, v)) => v,
        None => "(missing)",
    }
}

/// zh-CN 字典（核心 UI 文案）
const ZH_DICT: &[(&str, &str)] = &[
    // ---- 应用 ----
    ("app.title", "FerrisNav 离线导航"),
    ("app.version", "版本"),
    ("app.ok", "确定"),
    ("app.cancel", "取消"),
    ("app.close", "关闭"),
    ("app.retry", "重试"),
    ("app.delete", "删除"),
    ("app.save", "保存"),
    ("app.share", "分享"),

    // ---- 搜索 ----
    ("search.placeholder", "搜索地点 / POI"),
    ("search.button", "搜索"),
    ("search.history.empty", "尚未搜索"),
    ("search.history.clear", "清空历史"),
    ("search.no_result", "未找到结果"),
    ("search.category.all", "全部"),
    ("search.category.food", "餐饮"),
    ("search.category.fuel", "加油站"),
    ("search.category.hotel", "住宿"),
    ("search.category.parking", "停车场"),
    ("search.category.transit", "交通"),

    // ---- 地图图层 ----
    ("layers.tiles", "瓦片底图"),
    ("layers.terrain", "地形阴影"),
    ("layers.vector", "OBF 矢量"),
    ("layers.labels", "文字注记"),
    ("layers.poi_icons", "POI 图标"),
    ("layers.route", "路线"),
    ("layers.gps", "GPS 位置"),
    ("layers.gpx", "GPX 轨迹"),
    ("layers.favorites", "收藏夹"),
    ("layers.grid", "坐标网格"),

    // ---- 导航 ----
    ("nav.start", "开始导航"),
    ("nav.stop", "停止导航"),
    ("nav.resume", "继续导航"),
    ("nav.arrived", "已到达目的地"),
    ("nav.off_route", "已偏离路线，正在重新规划"),
    ("nav.eta", "预计到达"),
    ("nav.distance", "剩余距离"),
    ("nav.speed", "当前速度"),
    ("nav.speed_limit", "限速"),
    ("nav.next_turn", "下一转向"),
    ("nav.turn_left", "左转"),
    ("nav.turn_right", "右转"),
    ("nav.turn_straight", "直行"),
    ("nav.turn_u_turn", "掉头"),
    ("nav.keep_left", "靠左"),
    ("nav.keep_right", "靠右"),
    ("nav.merge_left", "左侧汇入"),
    ("nav.merge_right", "右侧汇入"),
    ("nav.roundabout", "进入环岛"),

    // ---- 路线规划 ----
    ("route.planning", "正在规划路线…"),
    ("route.failed", "路线规划失败"),
    ("route.from", "起点"),
    ("route.to", "终点"),
    ("route.alternative", "备选路线"),
    ("route.avoid_tolls", "避开收费"),
    ("route.avoid_highways", "避开高速"),
    ("route.avoid_ferries", "避开轮渡"),
    ("route.vehicle.car", "汽车"),
    ("route.vehicle.bicycle", "自行车"),
    ("route.vehicle.pedestrian", "步行"),

    // ---- 设置 ----
    ("settings.title", "设置"),
    ("settings.map", "地图"),
    ("settings.gps", "定位"),
    ("settings.route", "路线"),
    ("settings.voice", "语音播报"),
    ("settings.ui", "界面"),
    ("settings.privacy", "隐私"),
    ("settings.language", "语言"),
    ("settings.daynight", "日夜模式"),
    ("settings.daynight.auto", "自动"),
    ("settings.daynight.day", "白天"),
    ("settings.daynight.night", "夜晚"),

    // ---- 提示 ----
    ("hint.gps.waiting", "正在搜索 GPS 信号…"),
    ("hint.gps.no_fix", "无 GPS 信号"),
    ("hint.loading", "加载中…"),
    ("hint.offline", "离线模式"),
    ("hint.online", "在线模式"),

    // ---- 快捷菜单 ----
    ("quick.open", "长按打开快捷菜单"),
    ("quick.navigate", "导航"),
    ("quick.favorite", "加收藏"),
    ("quick.measure", "测距"),
    ("quick.nearby", "周边搜索"),
    ("quick.share_location", "分享位置"),

    // ---- 收藏夹 ----
    ("favorites.title", "收藏夹"),
    ("favorites.empty", "暂无收藏"),
    ("favorites.add", "添加收藏"),
    ("favorites.remove", "取消收藏"),

    // ---- 下载/资源 ----
    ("download.title", "下载地图"),
    ("download.progress", "下载中"),
    ("download.complete", "下载完成"),
    ("download.failed", "下载失败"),
    ("download.pause", "暂停"),
    ("download.resume", "继续"),
    ("resources.title", "已安装资源"),
    ("resources.update", "更新"),

    // ---- 对话框（P1 复用面板确认浮层）----
    ("dialog.ok", "确定"),
    ("dialog.cancel", "取消"),
    ("dialog.exit", "退出确认"),
    ("dialog.clear_favorites", "删除收藏确认"),
    ("dialog.download_view", "下载当前视野确认"),
    ("dialog.locate_coord", "按坐标定位"),
    ("dialog.route_params", "路线参数"),

    // ---- 菜单 / 面板页签（P1/P2 新增）----
    ("menu.settings", "设置"),
    ("menu.tools", "工具与缓存"),
    ("menu.layers", "图层开关"),
    ("menu.downloads", "下载与区域管理"),
    ("menu.voice", "语音播报"),
    ("menu.favorites", "收藏管理"),
    ("menu.history", "搜索历史"),

    // ---- 地图要素卡 / 右键菜单（P2）----
    ("context.title", "地点详情"),
    ("context.set_destination", "设为终点"),
    ("context.set_origin", "设为起点"),
    ("context.search_nearby", "搜索附近"),
    ("context.favorite", "收藏"),
    ("context.avoid_road", "避开此处道路"),
    ("context.details", "查看详情"),

    // ---- 设置项切换（P0 注册表驱动）----
    ("settings.poi_show", "显示 POI"),
    ("settings.grid", "显示网格"),
    ("settings.voice", "语音播报"),
    ("settings.units", "距离单位"),
    ("settings.hud_layout", "HUD 布局"),

    // ---- 对话框正文 / 辅助（P4 接线）----
    ("dialog.exit_body", "退出后将关闭窗口，确定继续？"),
    ("dialog.clear_favorites_body", "将删除全部收藏点，此操作不可撤销。"),
    ("dialog.download_view_body", "将当前视野 zoom 10-15 瓦片加入下载队列。"),
    ("dialog.locate_coord_body", "在输入框填写「纬度,经度」（如 22.1987,113.5439）。"),
    ("dialog.route_params_body", "显示当前 routing.xml 的出行参数摘要。"),
    ("dialog.current_page", "当前页"),
    ("dialog.latlon", "纬度,经度"),

    // ---- 页签标题补齐（P4 接线）----
    ("menu.markers", "地图标记"),
    ("menu.parking", "停车记录"),
    ("menu.gpx", "GPX 轨迹"),
    ("menu.panel", "管理面板"),

    // ---- 可编辑设置行（P4 接线：name + value）----
    ("settings.toggle", "[切换]"),
    ("settings.favorites_show", "显示收藏夹"),
    ("settings.gpx_show", "显示 GPX 轨迹"),
    ("settings.vehicle", "交通工具"),
    ("value.on", "开"),
    ("value.off", "关"),
    ("route.vehicle.public_transport", "公共交通"),
    ("route.vehicle.truck", "卡车"),
    ("settings.hud_layout.phone", "手机四角"),
    ("settings.hud_layout.desktop", "桌面竖排"),
    ("settings.unit.metric", "公制"),
    ("settings.unit.imperial", "英制"),
    ("settings.map_lang.zh_cn", "中文"),
    ("settings.map_lang.en", "英文"),
    ("settings.map_lang.auto", "自动"),
];

/// en-US 字典（与 ZH_DICT key 一一对应）
const EN_DICT: &[(&str, &str)] = &[
    // ---- App ----
    ("app.title", "FerrisNav Offline Navigation"),
    ("app.version", "Version"),
    ("app.ok", "OK"),
    ("app.cancel", "Cancel"),
    ("app.close", "Close"),
    ("app.retry", "Retry"),
    ("app.delete", "Delete"),
    ("app.save", "Save"),
    ("app.share", "Share"),

    // ---- Search ----
    ("search.placeholder", "Search places / POI"),
    ("search.button", "Search"),
    ("search.history.empty", "No searches yet"),
    ("search.history.clear", "Clear history"),
    ("search.no_result", "No results found"),
    ("search.category.all", "All"),
    ("search.category.food", "Food"),
    ("search.category.fuel", "Fuel"),
    ("search.category.hotel", "Lodging"),
    ("search.category.parking", "Parking"),
    ("search.category.transit", "Transit"),

    // ---- Map layers ----
    ("layers.tiles", "Tile basemap"),
    ("layers.terrain", "Hillshade"),
    ("layers.vector", "OBF vector"),
    ("layers.labels", "Labels"),
    ("layers.poi_icons", "POI icons"),
    ("layers.route", "Route"),
    ("layers.gps", "GPS location"),
    ("layers.gpx", "GPX track"),
    ("layers.favorites", "Favorites"),
    ("layers.grid", "Grid"),

    // ---- Navigation ----
    ("nav.start", "Start navigation"),
    ("nav.stop", "Stop navigation"),
    ("nav.resume", "Resume navigation"),
    ("nav.arrived", "Arrived at destination"),
    ("nav.off_route", "Off route, recalculating"),
    ("nav.eta", "ETA"),
    ("nav.distance", "Distance remaining"),
    ("nav.speed", "Speed"),
    ("nav.speed_limit", "Speed limit"),
    ("nav.next_turn", "Next turn"),
    ("nav.turn_left", "Turn left"),
    ("nav.turn_right", "Turn right"),
    ("nav.turn_straight", "Go straight"),
    ("nav.turn_u_turn", "U-turn"),
    ("nav.keep_left", "Keep left"),
    ("nav.keep_right", "Keep right"),
    ("nav.merge_left", "Merge left"),
    ("nav.merge_right", "Merge right"),
    ("nav.roundabout", "Enter roundabout"),

    // ---- Route planning ----
    ("route.planning", "Planning route…"),
    ("route.failed", "Route planning failed"),
    ("route.from", "From"),
    ("route.to", "To"),
    ("route.alternative", "Alternative route"),
    ("route.avoid_tolls", "Avoid tolls"),
    ("route.avoid_highways", "Avoid highways"),
    ("route.avoid_ferries", "Avoid ferries"),
    ("route.vehicle.car", "Car"),
    ("route.vehicle.bicycle", "Bicycle"),
    ("route.vehicle.pedestrian", "Pedestrian"),

    // ---- Settings ----
    ("settings.title", "Settings"),
    ("settings.map", "Map"),
    ("settings.gps", "GPS"),
    ("settings.route", "Route"),
    ("settings.voice", "Voice guidance"),
    ("settings.ui", "Interface"),
    ("settings.privacy", "Privacy"),
    ("settings.language", "Language"),
    ("settings.daynight", "Day/Night mode"),
    ("settings.daynight.auto", "Auto"),
    ("settings.daynight.day", "Day"),
    ("settings.daynight.night", "Night"),

    // ---- Hints ----
    ("hint.gps.waiting", "Searching for GPS signal…"),
    ("hint.gps.no_fix", "No GPS fix"),
    ("hint.loading", "Loading…"),
    ("hint.offline", "Offline mode"),
    ("hint.online", "Online mode"),

    // ---- Quick actions ----
    ("quick.open", "Long-press for quick actions"),
    ("quick.navigate", "Navigate"),
    ("quick.favorite", "Add favorite"),
    ("quick.measure", "Measure"),
    ("quick.nearby", "Search nearby"),
    ("quick.share_location", "Share location"),

    // ---- Favorites ----
    ("favorites.title", "Favorites"),
    ("favorites.empty", "No favorites yet"),
    ("favorites.add", "Add favorite"),
    ("favorites.remove", "Remove favorite"),

    // ---- Downloads/Resources ----
    ("download.title", "Download maps"),
    ("download.progress", "Downloading"),
    ("download.complete", "Download complete"),
    ("download.failed", "Download failed"),
    ("download.pause", "Pause"),
    ("download.resume", "Resume"),
    ("resources.title", "Installed resources"),
    ("resources.update", "Update"),

    // ---- Dialogs (P1 panel confirm overlay) ----
    ("dialog.ok", "OK"),
    ("dialog.cancel", "Cancel"),
    ("dialog.exit", "Exit confirmation"),
    ("dialog.clear_favorites", "Delete favorites"),
    ("dialog.download_view", "Download current view"),
    ("dialog.locate_coord", "Locate by coordinates"),
    ("dialog.route_params", "Route parameters"),

    // ---- Menu / panel tabs (P1/P2) ----
    ("menu.settings", "Settings"),
    ("menu.tools", "Tools & cache"),
    ("menu.layers", "Map layers"),
    ("menu.downloads", "Downloads & regions"),
    ("menu.voice", "Voice guidance"),
    ("menu.favorites", "Favorites"),
    ("menu.history", "Search history"),

    // ---- Map feature card / context menu (P2) ----
    ("context.title", "Place details"),
    ("context.set_destination", "Set as destination"),
    ("context.set_origin", "Set as origin"),
    ("context.search_nearby", "Search nearby"),
    ("context.favorite", "Favorite"),
    ("context.avoid_road", "Avoid road here"),
    ("context.details", "View details"),

    // ---- Editable settings (P0 registry-driven) ----
    ("settings.poi_show", "Show POI"),
    ("settings.grid", "Show grid"),
    ("settings.voice", "Voice guidance"),
    ("settings.units", "Distance units"),
    ("settings.hud_layout", "HUD layout"),

    // ---- Dialog bodies / helpers (P4 wiring) ----
    ("dialog.exit_body", "Exit will close the window. Continue?"),
    ("dialog.clear_favorites_body", "All favorites will be deleted. This cannot be undone."),
    ("dialog.download_view_body", "Queue zoom 10-15 tiles of the current view for download."),
    ("dialog.locate_coord_body", "Enter \"lat,lon\" in the input (e.g. 22.1987,113.5439)."),
    ("dialog.route_params_body", "Show a summary of routing parameters from routing.xml."),
    ("dialog.current_page", "Current tab"),
    ("dialog.latlon", "lat,lon"),

    // ---- Remaining tab titles (P4 wiring) ----
    ("menu.markers", "Map markers"),
    ("menu.parking", "Parking log"),
    ("menu.gpx", "GPX tracks"),
    ("menu.panel", "Management panel"),

    // ---- Editable settings rows (P4 wiring: name + value) ----
    ("settings.toggle", "[Toggle]"),
    ("settings.favorites_show", "Show favorites"),
    ("settings.gpx_show", "Show GPX tracks"),
    ("settings.vehicle", "Vehicle"),
    ("value.on", "On"),
    ("value.off", "Off"),
    ("route.vehicle.public_transport", "Public transport"),
    ("route.vehicle.truck", "Truck"),
    ("settings.hud_layout.phone", "Phone corners"),
    ("settings.hud_layout.desktop", "Desktop vertical"),
    ("settings.unit.metric", "Metric"),
    ("settings.unit.imperial", "Imperial"),
    ("settings.map_lang.zh_cn", "Chinese"),
    ("settings.map_lang.en", "English"),
    ("settings.map_lang.auto", "Auto"),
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

    #[test]
    fn core_keys_present() {
        // 验证核心 key 数量达到 80+
        assert!(ZH_DICT.len() >= 80, "核心 key 数量不足: {}", ZH_DICT.len());
        // 验证关键导航 key 存在
        assert!(ZH_DICT.iter().any(|(k, _)| *k == "nav.arrived"));
        assert!(ZH_DICT.iter().any(|(k, _)| *k == "route.avoid_tolls"));
        assert!(ZH_DICT.iter().any(|(k, _)| *k == "download.title"));
    }

    #[test]
    fn nav_turn_types_translated() {
        // 验证所有转向类型都有翻译
        for key in &["nav.turn_left", "nav.turn_right", "nav.turn_straight", "nav.turn_u_turn"] {
            assert_ne!(t(key, LANG_ZH_CN), "(missing)", "ZH missing: {}", key);
            assert_ne!(t(key, LANG_EN_US), "(missing)", "EN missing: {}", key);
        }
    }

    #[test]
    fn dialog_and_menu_keys_translated() {
        // P3：P1/P2 新增的对话框、菜单、要素卡 key 必须在两种语言都有译文。
        for key in &[
            "dialog.ok", "dialog.cancel", "dialog.exit", "dialog.clear_favorites",
            "menu.settings", "menu.tools", "context.title", "context.avoid_road",
            "settings.poi_show", "settings.units", "settings.hud_layout",
        ] {
            assert_ne!(t(key, LANG_ZH_CN), "(missing)", "ZH missing: {}", key);
            assert_ne!(t(key, LANG_EN_US), "(missing)", "EN missing: {}", key);
        }
        assert_eq!(t("dialog.ok", LANG_ZH_CN), "确定");
        assert_eq!(t("dialog.ok", LANG_EN_US), "OK");
    }

    #[test]
    fn p4_display_keys_translated() {
        // P4：页签标题与对话框正文的 key 必须在两种语言都有译文，且中英不同（真正可切换）。
        for key in &[
            "menu.favorites", "menu.history", "menu.markers", "menu.parking", "menu.gpx",
            "menu.layers", "menu.settings", "menu.downloads", "menu.voice", "menu.tools",
            "menu.panel", "context.title",
            "dialog.exit", "dialog.clear_favorites", "dialog.download_view",
            "dialog.locate_coord", "dialog.route_params",
            "dialog.exit_body", "dialog.clear_favorites_body", "dialog.download_view_body",
            "dialog.locate_coord_body", "dialog.route_params_body",
            "dialog.current_page", "dialog.latlon",
            "settings.toggle", "settings.favorites_show", "settings.gpx_show", "settings.vehicle",
            "value.on", "value.off", "route.vehicle.public_transport", "route.vehicle.truck",
            "settings.hud_layout.phone", "settings.hud_layout.desktop",
            "settings.unit.metric", "settings.unit.imperial",
            "settings.map_lang.zh_cn", "settings.map_lang.en", "settings.map_lang.auto",
        ] {
            let zh = t(key, LANG_ZH_CN);
            let en = t(key, LANG_EN_US);
            assert_ne!(zh, "(missing)", "ZH missing: {}", key);
            assert_ne!(en, "(missing)", "EN missing: {}", key);
            assert_ne!(zh, en, "key not localized: {}", key);
        }
    }
}
