// 设计令牌：对齐 nav-desktop core/Ui.java
// ACCENT 橙 #FF8F00 / NAV 深蓝 #143A5C / BLUE #1E88E5 / CARD 白 / CARD_GLASS 半透明

use eframe::egui::Color32;

pub const ACCENT: Color32 = Color32::from_rgb(0xFF, 0x8F, 0x00);
pub const NAV: Color32 = Color32::from_rgb(0x14, 0x3A, 0x5C);
pub const BLUE: Color32 = Color32::from_rgb(0x1E, 0x88, 0xE5);
pub const CARD: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
pub const CARD_GLASS: Color32 = Color32::from_rgba_premultiplied(0xFF, 0xFF, 0xFF, 0xE6);
pub const TEXT: Color32 = Color32::from_rgb(0x2B, 0x2B, 0x2B);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x9A, 0x9A, 0x9A);
pub const BORDER: Color32 = Color32::from_rgb(0xE3, 0xE3, 0xE3);
pub const GREEN: Color32 = Color32::from_rgb(0x2E, 0x7D, 0x32);
pub const RED: Color32 = Color32::from_rgb(0xD3, 0x2F, 0x2F);

/// 按 OsmAnd 主题色板生成卡片 Frame
pub fn themed_card_frame(p: &crate::ui::theme::Palette) -> egui::Frame {
    egui::Frame {
        inner_margin: egui::Margin::same(8.0),
        outer_margin: egui::Margin::ZERO,
        rounding: egui::Rounding::same(8.0),
        fill: p.card_glass,
        stroke: egui::Stroke::new(0.5_f32, p.border),
        ..Default::default()
    }
}

/// 圆角卡片 Frame（对齐 skin.css .topbar-card）
pub fn card_frame(_ui: &egui::Ui) -> egui::Frame {
    egui::Frame {
        inner_margin: egui::Margin::same(8.0),
        outer_margin: egui::Margin::ZERO,
        rounding: egui::Rounding::same(8.0),
        fill: CARD_GLASS,
        stroke: egui::Stroke::new(0.5_f32, BORDER),
        ..Default::default()
    }
}
