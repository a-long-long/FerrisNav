// OsmAnd 官方 SVG POI 图标：resvg 渲染 → egui 纹理，按 (名称, 尺寸) 缓存。
// 图标目录 res/icons/svg/<category>/<name>.svg；按文件名全目录索引，支持模糊匹配。

use eframe::egui;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub struct SvgIcons {
    paths: HashMap<String, PathBuf>,
    textures: HashMap<(String, u32), egui::TextureId>,
}

impl SvgIcons {
    pub fn new() -> Self {
        let mut paths = HashMap::new();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("res/icons/svg");
        if let Ok(rd) = std::fs::read_dir(&root) {
            for dir in rd.flatten().filter(|e| e.path().is_dir()) {
                if let Ok(files) = std::fs::read_dir(dir.path()) {
                    for f in files.flatten() {
                        let p = f.path();
                        if p.extension().and_then(|e| e.to_str()) == Some("svg") {
                            if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                                paths.entry(stem.to_string()).or_insert(p.clone());
                            }
                        }
                    }
                }
            }
        }
        Self { paths, textures: HashMap::new() }
    }

    /// 图标总数（测试用）
    pub fn count(&self) -> usize { self.paths.len() }

    /// 解析 POI 类别名 → 图标文件名（优先精确，再包含匹配）
    pub fn resolve(&self, category: &str) -> Option<&PathBuf> {
        let key = category.trim().to_ascii_lowercase();
        if let Some(p) = self.paths.get(&key) { return Some(p); }
        for (name, p) in &self.paths {
            if name.contains(&key) || key.contains(name) { return Some(p); }
        }
        None
    }

    /// 取得（或首次渲染）图标纹理
    pub fn texture(&mut self, ctx: &egui::Context, name: &str, size: u32) -> Option<egui::TextureId> {
        let key = (name.to_string(), size);
        if let Some(id) = self.textures.get(&key) { return Some(*id); }
        let path = self.resolve(name)?.clone();
        let svg = std::fs::read(&path).ok()?;
        let opt = resvg::usvg::Options::default();
        let fontdb = resvg::usvg::fontdb::Database::new();
        let tree = resvg::usvg::Tree::from_data(&svg, &opt, &fontdb).ok()?;
        let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size)?;
        let ts = tree.size();
        let scale = (size as f32 / ts.width()).min(size as f32 / ts.height());
        let transform = resvg::tiny_skia::Transform::from_scale(scale, scale);
        resvg::render(&tree, transform, &mut pixmap.as_mut());
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [size as usize, size as usize], pixmap.data());
        let id = ctx.load_texture(format!("svg:{}:{}", name, size), image, egui::TextureOptions::LINEAR).id();
        self.textures.insert(key, id);
        Some(id)
    }
}

impl Default for SvgIcons { fn default() -> Self { Self::new() } }

static ICONS: std::sync::OnceLock<Mutex<SvgIcons>> = std::sync::OnceLock::new();

/// 全局图标缓存（UI 线程专用）
pub fn icons() -> &'static Mutex<SvgIcons> {
    ICONS.get_or_init(|| Mutex::new(SvgIcons::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_official_icon_set() {
        let set = SvgIcons::new();
        assert!(set.count() > 1000, "图标数={}", set.count());
        assert!(set.resolve("restaurant").is_some());
        assert!(set.resolve("fuel").is_some());
    }
}
