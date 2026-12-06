// OsmAnd 手机版 UI 图标（VectorDrawable → SVG，由 tools/vectordrawable_to_svg.py 生成）：
// 复用 resvg 渲染 + egui 纹理缓存，供 HUD 按钮 / 菜单项使用。

use eframe::egui::{self, Color32, Image, Rect, Sense, TextureId, Ui, Vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UiIcon {
    Search, Menu, Navigate, Layers, Compass, MyLocation,
    Settings, Download, Plus, Close, Save, TwoD, ThreeD,
    Favorite, Waypoint, Bearing, Speed, Alert, Stop,
    ArrowUp, ArrowDown, Help, FolderFavorite, FolderTracks, Flag,
    Dashboard, TrackRecording, PlanRoute, ConfigureScreen, ZoomIn, ZoomOut,
}

impl UiIcon {
    pub fn file_name(self) -> &'static str {
        match self {
            UiIcon::Search => "ic_action_search_dark",
            UiIcon::Menu => "ic_navigation_drawer",
            UiIcon::Navigate => "ic_action_gdirections_dark",
            UiIcon::Layers => "ic_action_layers",
            UiIcon::Compass => "ic_action_compass",
            UiIcon::MyLocation => "ic_action_my_location",
            UiIcon::Settings => "ic_action_settings",
            UiIcon::Download => "ic_action_download",
            UiIcon::Plus => "ic_action_plus",
            UiIcon::Close => "ic_action_close",
            UiIcon::Save => "ic_action_save",
            UiIcon::TwoD => "ic_action_2d",
            UiIcon::ThreeD => "ic_action_3d",
            UiIcon::Favorite => "ic_action_favorite",
            UiIcon::Waypoint => "ic_action_waypoint",
            UiIcon::Bearing => "ic_action_bearing",
            UiIcon::Speed => "ic_action_speed",
            UiIcon::Alert => "ic_action_alert",
            UiIcon::Stop => "ic_action_stop",
            UiIcon::ArrowUp => "ic_action_arrow_up",
            UiIcon::ArrowDown => "ic_action_arrow_down",
            UiIcon::Help => "ic_action_help",
            UiIcon::FolderFavorite => "ic_action_folder_favorites",
            UiIcon::FolderTracks => "ic_action_folder_tracks",
            UiIcon::Flag => "ic_action_flag",
            UiIcon::Dashboard => "ic_dashboard",
            UiIcon::TrackRecording => "ic_action_track_recordable",
            UiIcon::PlanRoute => "ic_action_plan_route",
            UiIcon::ConfigureScreen => "ic_configure_screen_dark",
            UiIcon::ZoomIn => "ic_zoom_in",
            UiIcon::ZoomOut => "ic_zoom_out",
        }
    }
}

pub struct UiIcons {
    paths: HashMap<UiIcon, PathBuf>,
    textures: HashMap<(UiIcon, u32, u32), TextureId>,
}

impl UiIcons {
    pub fn new() -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("res/icons/ui");
        let all = [
            UiIcon::Search, UiIcon::Menu, UiIcon::Navigate, UiIcon::Layers, UiIcon::Compass,
            UiIcon::MyLocation, UiIcon::Settings, UiIcon::Download, UiIcon::Plus, UiIcon::Close,
            UiIcon::Save, UiIcon::TwoD, UiIcon::ThreeD, UiIcon::Favorite, UiIcon::Waypoint,
            UiIcon::Bearing, UiIcon::Speed, UiIcon::Alert, UiIcon::Stop, UiIcon::ArrowUp,
            UiIcon::ArrowDown, UiIcon::Help, UiIcon::FolderFavorite, UiIcon::FolderTracks,
            UiIcon::Flag, UiIcon::Dashboard, UiIcon::TrackRecording, UiIcon::PlanRoute,
            UiIcon::ConfigureScreen, UiIcon::ZoomIn, UiIcon::ZoomOut,
        ];
        let mut paths = HashMap::new();
        for icon in all {
            let p = root.join(format!("{}.svg", icon.file_name()));
            if p.is_file() { paths.insert(icon, p); }
        }
        Self { paths, textures: HashMap::new() }
    }

    /// 渲染为 egui 纹理并按 (图标,尺寸,颜色) 缓存
    pub fn texture(&mut self, ctx: &egui::Context, icon: UiIcon, size: u32, tint: Color32) -> Option<TextureId> {
        let key = (icon, size,
            ((tint.r() as u32) << 24) | ((tint.g() as u32) << 16) | ((tint.b() as u32) << 8) | (tint.a() as u32));
        if let Some(id) = self.textures.get(&key) { return Some(*id); }
        let path = self.paths.get(&icon)?;
        let svg = std::fs::read_to_string(path).ok()?;
        // 强制白色填充以便运行时着色
        let svg = svg.replace("#FFFFFF", "#FFFFFF");
        let opt = resvg::usvg::Options::default();
        let fontdb = resvg::usvg::fontdb::Database::new();
        let tree = resvg::usvg::Tree::from_data(svg.as_bytes(), &opt, &fontdb).ok()?;
        let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size)?;
        let ts = tree.size();
        let scale = (size as f32 / ts.width()).min(size as f32 / ts.height());
        resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
        let data = pixmap.data();
        let colored: Vec<u8> = data.chunks_exact(4).flat_map(|p| {
            let a = p[3] as f32 / 255.0;
            [tint.r(), tint.g(), tint.b(), (tint.a() as f32 * a) as u8]
        }).collect();
        let image = egui::ColorImage::from_rgba_unmultiplied([size as usize, size as usize], &colored);
        let id = ctx.load_texture(format!("uiicon:{:?}:{}:{:?}", icon, size, tint), image,
            egui::TextureOptions::LINEAR).id();
        self.textures.insert(key, id);
        Some(id)
    }

    /// 绘制一个 24dp 风格的图标按钮
    pub fn button(&mut self, ui: &mut Ui, ctx: &egui::Context, icon: UiIcon, size: f32,
                  tint: Color32) -> bool {
        let sid = match self.texture(ctx, icon, 24, tint) { Some(id) => id, None => return false };
        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
        let img = Image::new((sid, Vec2::splat(24.0))).fit_to_exact_size(Vec2::splat(size));
        img.paint_at(ui, Rect::from_center_size(rect.center(), Vec2::splat(size)));
        resp.clicked()
    }

    pub fn count(&self) -> usize { self.paths.len() }
}

impl Default for UiIcons { fn default() -> Self { Self::new() } }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_official_ui_icons() {
        let icons = UiIcons::new();
        assert!(icons.count() >= 30, "UI 图标数={}", icons.count());
        assert_eq!(UiIcon::Search.file_name(), "ic_action_search_dark");
        assert_eq!(UiIcon::Menu.file_name(), "ic_navigation_drawer");
    }
}
