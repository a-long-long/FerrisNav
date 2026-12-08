// OsmAnd 官方 SVG POI 图标路径解析（不依赖 GUI 框架）。
// 图标解析严格对齐 nav-desktop PoiIcons.resolve：
//   poi_types.xml (tag,value) → icon + category → CAT_DIR → icons/svg/<dir>/<icon>.svg
// 再走别名、前缀拆分、全局短名兜底。

use quick_xml::events::Event;
use quick_xml::reader::Reader;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// P1 #5：光栅化后的图标位图（RGBA）
pub struct RasterIcon {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

const CAT_DIR: &[(&str, &str)] = &[
    ("shop", "shopping"), ("sustenance", "food"), ("finance", "money"),
    ("healthcare", "health"), ("tourism", "tourist"), ("service", "amenity"),
    ("transportation", "transport"), ("administrative", "office"),
    ("entertainment", "entertainment"), ("education", "education"),
    ("emergency", "emergency"), ("man_made", "amenity"), ("natural", "landuse"),
];

const ALIAS: &[(&str, &str)] = &[
    ("emergency/fire_station", "emergency/firestation3"),
    ("transportation/railway_station", "transport/train_station"),
    ("shop/shop_books", "shopping/book"),
    ("tourism/place_of_worship", "place_of_worship/unknown"),
    ("transportation/bus_stop", "transport/bus_stop"),
    ("service/post_office", "office/post_office"),
];

#[derive(Clone, Debug)]
pub struct PoiIconDef {
    pub icon: String,
    pub category: String,
}

pub struct SvgIcons {
    by_name: HashMap<String, PathBuf>,
    by_dir_name: HashMap<String, PathBuf>,
    poi_types: HashMap<(String, String), PoiIconDef>,
}

impl SvgIcons {
    pub fn new() -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("res/icons/svg");
        let mut by_name = HashMap::new();
        let mut by_dir_name = HashMap::new();
        if let Ok(rd) = std::fs::read_dir(&root) {
            for dir in rd.flatten().filter(|e| e.path().is_dir()) {
                let dir_name = dir.file_name().to_string_lossy().to_string();
                if let Ok(files) = std::fs::read_dir(dir.path()) {
                    for f in files.flatten() {
                        let p = f.path();
                        if p.extension().and_then(|e| e.to_str()) != Some("svg") { continue; }
                        if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                            by_name.entry(stem.to_string()).or_insert_with(|| p.clone());
                            by_dir_name.insert(format!("{}/{}", dir_name, stem), p.clone());
                        }
                    }
                }
            }
        }
        let poi_types = Self::load_poi_types();
        Self { by_name, by_dir_name, poi_types }
    }

    /// 解析官方 poi_types.xml：parent <poi_category name> + <poi_type name/tag/value/icon>
    fn load_poi_types() -> HashMap<(String, String), PoiIconDef> {
        let mut out = HashMap::new();
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("res/poi/poi_types.xml");
        let xml = match std::fs::read_to_string(&path) { Ok(s) => s, Err(_) => return out };
        let mut reader = Reader::from_str(&xml);
        reader.trim_text(true);
        let mut category = String::new();
        loop {
            match reader.read_event() {
                Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => {
                    let tag = String::from_utf8_lossy(e.local_name().as_ref()).to_string();
                    if tag == "poi_category" {
                        category = e.attributes().with_checks(false).flatten()
                            .find(|a| a.key.as_ref() == b"name")
                            .map(|a| String::from_utf8_lossy(&a.value).to_string())
                            .unwrap_or_default();
                    } else if tag == "poi_type" {
                        let attrs: HashMap<String, String> = e.attributes().with_checks(false).flatten()
                            .map(|a| (String::from_utf8_lossy(a.key.as_ref()).to_string(),
                                      String::from_utf8_lossy(&a.value).to_string())).collect();
                        if let (Some(t), Some(v)) = (attrs.get("tag"), attrs.get("value")) {
                            let icon = attrs.get("icon").cloned()
                                .or_else(|| attrs.get("name").cloned()).unwrap_or_default();
                            out.insert((t.clone(), v.clone()), PoiIconDef {
                                icon, category: category.clone(),
                            });
                        }
                    }
                }
                Ok(Event::End(ref e)) => {
                    if e.local_name().as_ref() == b"poi_category" { category.clear(); }
                }
                Ok(Event::Eof) | Err(_) => break,
                _ => {}
            }
        }
        out
    }

    pub fn count(&self) -> usize { self.by_name.len() }
    pub fn poi_type_count(&self) -> usize { self.poi_types.len() }

    /// 按 (tag,value) 查官方 POI 类型定义
    pub fn poi_type(&self, tag: &str, value: &str) -> Option<&PoiIconDef> {
        self.poi_types.get(&(tag.to_string(), value.to_string()))
    }

    fn cat_dir(&self, cat: &str) -> String {
        CAT_DIR.iter().find(|(c, _)| *c == cat).map(|(_, d)| d.to_string())
            .unwrap_or_else(|| cat.to_string())
    }

    /// 按 PoiIcons.resolve 的优先级解析图标路径
    pub fn resolve_icon(&self, icon: &str, category: &str) -> Option<&PathBuf> {
        let icon = icon.trim().to_ascii_lowercase().replace(' ', "_");
        let dir = self.cat_dir(&category.to_ascii_lowercase());
        let key = format!("{}/{}", dir, icon);
        if let Some(p) = self.by_dir_name.get(&key) { return Some(p); }
        // icon 形如 a_b：优先 <CAT_DIR[a]>/<b>.svg，再 <a>/<b>.svg
        if let Some((a, b)) = icon.split_once('_') {
            let k = format!("{}/{}", self.cat_dir(a), b);
            if let Some(p) = self.by_dir_name.get(&k) { return Some(p); }
            let k2 = format!("{}/{}", a, b);
            if let Some(p) = self.by_dir_name.get(&k2) { return Some(p); }
        }
        if let Some(rest) = icon.strip_prefix("shop_") {
            if let Some(p) = self.by_dir_name.get(&format!("shopping/{}", rest)) { return Some(p); }
        }
        if let Some(p) = self.by_name.get(&icon) { return Some(p); }
        if let Some((_, b)) = icon.split_once('_') {
            if let Some(p) = self.by_name.get(b) { return Some(p); }
        }
        for (from, to) in ALIAS {
            let (_, needle) = to.split_once('/').unwrap_or(("", *to));
            if key == *from || icon == needle {
                if let Some(p) = self.by_dir_name.get(*to) { return Some(p); }
            }
        }
        None
    }

    /// 兼容旧接口：按 POI 类别名（type 或中文类别）解析
    pub fn resolve(&self, category: &str) -> Option<&PathBuf> {
        // icon_key 生成的 "cat/icon" 复合键
        if let Some((dir, icon)) = category.split_once('/') {
            if let Some(p) = self.by_dir_name.get(&format!("{}/{}", dir, icon)) { return Some(p); }
        }
        if let Some(def) = self.poi_type(category, "*") {
            if let Some(p) = self.resolve_icon(&def.icon, &def.category) { return Some(p); }
        }
        let key = category.trim().to_ascii_lowercase().replace(' ', "_");
        if let Some(p) = self.resolve_icon(&key, "service") { return Some(p); }
        for (name, p) in &self.by_name {
            if name.contains(&key) || key.contains(name) { return Some(p); }
        }
        None
    }

    /// 按 POI 的 (tag,value) 查官方图标键（cat/icon），供纹理缓存复用
    pub fn icon_key(&self, tag: &str, value: &str) -> Option<String> {
        let def = self.poi_type(tag, value)?;
        let dir = self.cat_dir(&def.category);
        if self.resolve_icon(&def.icon, &def.category).is_some() {
            Some(format!("{}/{}", dir, def.icon))
        } else { None }
    }

    /// P1 #5：光栅化 SVG 文件为 RGBA 位图（默认 24×24 显示尺寸）
    pub fn rasterize(path: &Path, display_size: u32) -> Option<RasterIcon> {
        use resvg::{tiny_skia, usvg};
        let svg_data = std::fs::read(path).ok()?;
        let opt = usvg::Options::default();
        let tree = usvg::Tree::from_data(&svg_data, &opt).ok()?;
        // 按 viewBox 等比缩放到 display_size
        let size = tree.size();
        let scale = display_size as f32 / size.width().max(size.height());
        let w = (size.width() * scale).round() as u32;
        let h = (size.height() * scale).round() as u32;
        let mut pixmap = tiny_skia::Pixmap::new(w.max(1), h.max(1))?;
        let ts = tiny_skia::Transform::from_scale(scale as f32, scale as f32);
        resvg::render(&tree, ts, &mut pixmap.as_mut());
        Some(RasterIcon { width: w.max(1), height: h.max(1), rgba: pixmap.data().to_vec() })
    }

    /// P1 #5：按 POI (tag,value) 直接光栅化图标（快捷方式）
    pub fn rasterize_poi(&self, tag: &str, value: &str, size: u32) -> Option<RasterIcon> {
        let def = self.poi_type(tag, value)?;
        let path = self.resolve_icon(&def.icon, &def.category)?;
        Self::rasterize(path, size)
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
    fn loads_official_icon_set_and_poi_types() {
        let set = SvgIcons::new();
        assert!(set.count() > 1000, "图标数={}", set.count());
        assert!(set.poi_type_count() > 1000, "POI 类型数={}", set.poi_type_count());
        // 官方映射：amenity/restaurant → food/restaurant.svg
        let r = set.poi_type("amenity", "restaurant").expect("restaurant 类型");
        assert_eq!(r.icon, "restaurant");
        assert_eq!(r.category, "sustenance");
        let p = set.resolve_icon(&r.icon, &r.category).expect("restaurant 图标");
        assert!(p.to_string_lossy().contains("restaurant.svg"));
        // shop=convenience → shopping/shop_convenience.svg
        let c = set.poi_type("shop", "convenience").expect("convenience 类型");
        let p = set.resolve_icon(&c.icon, &c.category).expect("convenience 图标");
        assert!(p.to_string_lossy().contains("convenience"), "{}", p.display());
        assert!(set.resolve("fuel").is_some());
    }

    /// P1 #5：SVG 光栅化产出非空 RGBA 位图
    #[test]
    fn rasterize_restaurant_icon() {
        let set = SvgIcons::new();
        let icon = set.rasterize_poi("amenity", "restaurant", 20)
            .expect("restaurant 图标应可光栅化");
        assert!(icon.width > 0 && icon.height > 0);
        assert!(icon.rgba.len() >= (icon.width * icon.height * 4) as usize);
        // 白色餐厅图标应该有非透明像素
        let non_transparent = icon.rgba.chunks(4).filter(|c| c[3] > 0).count();
        assert!(non_transparent > 10, "应有非透明像素，实际 {}", non_transparent);
    }
}
