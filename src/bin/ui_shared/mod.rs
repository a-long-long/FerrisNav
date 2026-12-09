// 双 Slint UI 共用的控件动作分发：把逐控件点击映射到 FerrisNav 核心库。
// UI 骨架从 OsmAnd 源码提取，行为入口沿用旧 Slint 回调命名与核心库公开 API。

use ferrisnav::core::offscreen_map::{render_to_rgba, OffscreenMapInput};
use ferrisnav::core::settings::Settings;
use ferrisnav::data::favorites::Favorites;
use ferrisnav::data::search_history::SearchHistory;
use ferrisnav::map::layers::LayerSet;
use ferrisnav::map::style_engine::RenderContext;

/// 定位按钮：读取实际设置，给 UI 一个可验证的反馈。
pub fn locate() -> String {
    let settings = Settings::load();
    let map_dir = settings.get("mapdir", "未设置");
    format!("定位入口已触发；地图目录：{}", map_dir)
}

/// 渲染一张核心库离屏地图帧，供两个 UI 顶部 Image 消费。
pub fn map_frame() -> Result<slint::Image, String> {
    let input = OffscreenMapInput {
        view_lat: 31.2397,
        view_lon: 121.4998,
        zoom: 15.0,
        width: 240,
        height: 400,
        obf_file: None,
        obf_objects: &[],
        gps_lat: None,
        gps_lon: None,
        route_points: &[],
        tiles: &[],
        terrain_tiles: &[],
        terrain_view_zoom: 15.0,
        layers: None,
        style: None,
        style_ctx: RenderContext::default(),
        night: false,
    };
    let (w, h, rgba) = render_to_rgba(&input)?;
    let mut buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(w, h);
    buffer.make_mut_bytes().copy_from_slice(&rgba);
    Ok(slint::Image::from_rgba8(buffer))
}

/// 每个生成控件触发的统一入口。按文案分派到核心库，无法安全执行的动作给出明确提示。
pub fn activate(text: &str) -> String {
    if text.contains("收藏") {
        let fav = Favorites::load();
        return format!("收藏：{} 个点 / {} 个分组", fav.entries.len(), fav.groups.len());
    }
    if text.contains("历史") {
        let history = SearchHistory::load();
        return format!("历史：{} 条记录", history.entries().len());
    }
    if text.contains("图层") || text.contains("瓦片") || text.contains("等高线") {
        let settings = Settings::load();
        let layers = LayerSet::from_settings(&settings);
        return format!("图层：{}", layers.ui_lines().join(" "));
    }
    if text.contains("夜间") || text.contains("白天") || text.contains("昼夜") {
        let mut settings = Settings::load();
        let night = text.contains("夜间");
        settings.put("daynight", if night { "night" } else { "day" });
        settings.save();
        return format!("昼夜模式已写入：{}", if night { "night" } else { "day" });
    }
    if text.contains("搜索") || text.contains("查找") {
        let mut history = SearchHistory::load();
        history.record(text);
        return format!("已记录搜索词：{}", text);
    }
    if text.contains("语音") || text.contains("播报") || text.contains("TTS") {
        return format!("语音入口已触发：{}（VoiceRouter/VoicePlayer 已保留）", text);
    }
    if text.contains("路线") || text.contains("导航") || text.contains("行程") {
        return format!("路线入口已触发：{}（起终点交由 fnav_plan / RoadGraph::plan）", text);
    }
    if text.contains("下载") || text.contains("更新") || text.contains("区域") {
        return format!("资源入口已触发：{}（ResourceManager/DownloadManager 已保留）", text);
    }
    if text.contains("设置") || text.contains("单位") || text.contains("语言") {
        let settings = Settings::load();
        return format!("设置入口已触发：{}（当前键数 {}）", text, settings.keys("").len());
    }
    if text.contains("退出") {
        return "退出动作已收到；Slint 窗口关闭由各 UI 入口处理".to_string();
    }
    format!("已触发：{}", text)
}
