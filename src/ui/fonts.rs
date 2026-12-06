// 字体加载：使用 OsmAnd 官方字体（与 nav-desktop / OsmAnd-resources 一致）
//   - Roboto-Regular.ttf      UI 主字体（OsmAnd-resources/fonts/）
//   - DroidSansFallback.ttf   中文/Emoji 回退字体（OsmAnd-resources/rendering_styles/fonts/）
// 二者已拷入 res/fonts/，随应用分发（PC/手机一致，不依赖系统字体）。

use eframe::egui;

const ROBOTO: &str = "res/fonts/Roboto-Regular.ttf";
const CJK_FALLBACK: &str = "res/fonts/DroidSansFallback.ttf";

/// 安装 OsmAnd 字体到 egui Context。
/// 返回 (主字体路径, 中文回退字体路径) 供诊断。
pub fn install(ctx: &egui::Context) -> (Option<String>, Option<String>) {
    let mut fonts = egui::FontDefinitions::default();

    // 1. Roboto 作为 Proportional/Monospace 主字体（替换 egui 默认字体）
    let roboto = load_font(ROBOTO).or_else(|| load_font_from_env("FERRISNAV_FONT"));
    if let Some(data) = roboto {
        let font_data = match std::panic::catch_unwind(|| egui::FontData::from_owned(data)) {
            Ok(d) => d,
            Err(_) => {
                // 字体损坏则保留默认
                ctx.set_fonts(fonts);
                return (None, None);
            }
        };
        fonts.font_data.insert("Roboto".to_string(), font_data);
        fonts.families.insert(egui::FontFamily::Proportional, vec!["Roboto".to_string()]);
        fonts.families.insert(egui::FontFamily::Monospace, vec!["Roboto".to_string()]);
    }

    // 2. DroidSansFallback 作为中文回退（追加到 family 列表末尾）
    let cjk = load_font(CJK_FALLBACK).or_else(|| load_font_from_env("FERRISNAV_CJK_FONT"));
    let cjk_loaded = if let Some(data) = cjk {
        let font_data = match std::panic::catch_unwind(|| egui::FontData::from_owned(data)) {
            Ok(d) => d,
            Err(_) => { ctx.set_fonts(fonts); return (Some(ROBOTO.to_string()), None); }
        };
        fonts.font_data.insert("DroidSansFallback".to_string(), font_data);
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            fonts.families.entry(family).or_default().push("DroidSansFallback".to_string());
        }
        true
    } else { false };

    let roboto_loaded = fonts.font_data.contains_key("Roboto");
    ctx.set_fonts(fonts);
    (
        if roboto_loaded { Some(ROBOTO.to_string()) } else { None },
        if cjk_loaded { Some(CJK_FALLBACK.to_string()) } else { None },
    )
}

fn load_font(path: &str) -> Option<Vec<u8>> {
    let d = std::fs::read(path).ok()?;
    if d.is_empty() { None } else { Some(d) }
}

fn load_font_from_env(key: &str) -> Option<Vec<u8>> {
    let p = std::env::var(key).ok()?;
    if p.is_empty() { return None; }
    let d = std::fs::read(&p).ok()?;
    if d.is_empty() { None } else { Some(d) }
}
