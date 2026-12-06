// OsmAnd 手机版配色与主题（对齐 OsmAnd/res/values/colors.xml + values-night）：
// 全局 UI 主题（日/夜）+ 配置文件强调色，替代原来固定的白色玻璃卡片。

use eframe::egui::Color32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme { Light, Dark }

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub theme: Theme,
    pub background: Color32,
    pub card: Color32,
    pub card_glass: Color32,
    pub text: Color32,
    pub text_muted: Color32,
    pub border: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub divider: Color32,
    pub button: Color32,
    pub button_text: Color32,
}

fn c(hex: u32) -> Color32 {
    Color32::from_rgb(((hex >> 16) & 0xFF) as u8, ((hex >> 8) & 0xFF) as u8, (hex & 0xFF) as u8)
}

impl Palette {
    pub fn light(accent: Accent) -> Self {
        Self {
            theme: Theme::Light,
            background: c(0xF0F0F0),
            card: c(0xFFFFFF),
            card_glass: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 0xE6),
            text: c(0x1A1A1A),
            text_muted: c(0x666666),
            border: c(0xE0E0E0),
            accent: accent.light(),
            accent_soft: accent.light_soft(),
            divider: c(0xE8E8E8),
            button: c(0xFFFFFF),
            button_text: c(0x727272),
        }
    }

    pub fn dark(accent: Accent) -> Self {
        Self {
            theme: Theme::Dark,
            background: c(0x0D0D0D),
            card: c(0x222526),
            card_glass: Color32::from_rgba_unmultiplied(0x22, 0x25, 0x26, 0xEE),
            text: c(0xE6E6E6),
            text_muted: c(0x8C8C8C),
            border: c(0x3A3D3E),
            accent: accent.dark(),
            accent_soft: accent.dark_soft(),
            divider: c(0x333637),
            button: c(0x000000),
            button_text: c(0xCCCCCC),
        }
    }

    pub fn for_mode(theme: Theme, accent: Accent) -> Self {
        match theme {
            Theme::Light => Self::light(accent),
            Theme::Dark => Self::dark(accent),
        }
    }
}

/// 配置文件强调色（对齐 OsmAnd appMode 图标色）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accent {
    Default,    // 橙 #FF8800
    Car,        // 蓝 #237BFF
    Bicycle,    // 绿 #16C866
    Pedestrian, // 紫 #ab47bc
    Truck,      // 深蓝 #143A5C
    Boat,       // 青 #00ACC1
}

impl Accent {
    pub fn from_vehicle(v: &str) -> Self {
        match v {
            "car" => Accent::Car,
            "bicycle" => Accent::Bicycle,
            "pedestrian" => Accent::Pedestrian,
            "truck" => Accent::Truck,
            "boat" => Accent::Boat,
            _ => Accent::Default,
        }
    }

    pub fn light(self) -> Color32 {
        match self {
            Accent::Default => c(0xFF8800),
            Accent::Car => c(0x237BFF),
            Accent::Bicycle => c(0x16C866),
            Accent::Pedestrian => c(0xAB47BC),
            Accent::Truck => c(0x143A5C),
            Accent::Boat => c(0x00ACC1),
        }
    }

    pub fn light_soft(self) -> Color32 {
        match self {
            Accent::Default => c(0xFFE0B2),
            Accent::Car => c(0xDEEBFF),
            Accent::Bicycle => c(0xDFF5E7),
            Accent::Pedestrian => c(0xF3E0F7),
            Accent::Truck => c(0xD6E2EC),
            Accent::Boat => c(0xD4F0F4),
        }
    }

    pub fn dark(self) -> Color32 {
        match self {
            Accent::Default => c(0xD28521),
            Accent::Car => c(0x5B9DFF),
            Accent::Bicycle => c(0x4CD98A),
            Accent::Pedestrian => c(0xC77AD6),
            Accent::Truck => c(0x7FA8CC),
            Accent::Boat => c(0x4DD0E1),
        }
    }

    pub fn dark_soft(self) -> Color32 {
        match self {
            Accent::Default => c(0x4D300E),
            Accent::Car => c(0x0E3A7C),
            Accent::Bicycle => c(0x154A2E),
            Accent::Pedestrian => c(0x3E1D47),
            Accent::Truck => c(0x1E3242),
            Accent::Boat => c(0x123C42),
        }
    }
}

/// egui 全局视觉样式：把 OsmAnd 色板注入 widgets
pub fn install(ctx: &eframe::egui::Context, p: &Palette) {
    let mut style = (*ctx.style()).clone();
    style.visuals.widgets.noninteractive.bg_fill = p.card;
    style.visuals.widgets.inactive.bg_fill = p.button;
    style.visuals.widgets.hovered.bg_fill = p.accent_soft;
    style.visuals.widgets.active.bg_fill = p.accent_soft;
    style.visuals.widgets.noninteractive.fg_stroke.color = p.text_muted;
    style.visuals.widgets.inactive.fg_stroke.color = p.button_text;
    style.visuals.widgets.hovered.fg_stroke.color = p.text;
    style.visuals.widgets.active.fg_stroke.color = p.text;
    style.visuals.selection.bg_fill = p.accent;
    style.visuals.selection.stroke.color = p.accent;
    style.visuals.extreme_bg_color = p.background;
    style.visuals.panel_fill = p.card;
    style.visuals.window_fill = p.card_glass;
    style.visuals.window_stroke.color = p.border;
    ctx.set_style(style);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn official_palette_values() {
        let l = Palette::light(Accent::Default);
        assert_eq!(l.background, c(0xF0F0F0));
        assert_eq!(l.card, Color32::WHITE);
        assert_eq!(l.text, c(0x1A1A1A));
        assert_eq!(l.accent, c(0xFF8800));
        let d = Palette::dark(Accent::Default);
        assert_eq!(d.background, c(0x0D0D0D));
        assert_eq!(d.card, c(0x222526));
        assert_eq!(d.text, c(0xE6E6E6));
        assert_eq!(d.button_text, c(0xCCCCCC));
    }

    #[test]
    fn profile_accent_alignment() {
        assert_eq!(Accent::from_vehicle("car").light(), c(0x237BFF));
        assert_eq!(Accent::from_vehicle("bicycle").light(), c(0x16C866));
        assert_eq!(Accent::from_vehicle("pedestrian").light(), c(0xAB47BC));
        assert_eq!(Accent::from_vehicle("unknown"), Accent::Default);
        assert_ne!(Accent::Car.light(), Accent::Car.dark());
    }
}
