// FerrisNav 颜色类型（替代 egui::Color32）
// 纯 Rust，跨平台，不依赖任何 GUI 框架。

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const fn from_rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }
    pub const fn from_rgba_premultiplied(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }
    pub const fn from_gray(v: u8) -> Self {
        Self { r: v, g: v, b: v, a: 255 }
    }
}

impl Default for Color {
    fn default() -> Self { Self::from_rgb(0xEB, 0xE7, 0xE4) }
}
