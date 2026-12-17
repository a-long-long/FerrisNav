// 设置持久化：对齐 nav-desktop core/Settings.java
// 落盘到 ~/.navdesktop/settings.properties（Java Properties 格式的子集：key=value）

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

pub struct Settings {
    p: HashMap<String, String>,
    removed: HashSet<String>,
    file: PathBuf,
    dirty: bool,
}

impl Settings {
    /// 对齐 Settings.load()：读取 ~/.navdesktop/settings.properties
    pub fn load() -> Self {
        let home = std::env::var("USERPROFILE")
            .or_else(|_| std::env::var("HOME"))
            .unwrap_or_else(|_| ".".to_string());
        let dir = PathBuf::from(home).join(".navdesktop");
        let _ = fs::create_dir_all(&dir);
        let file = dir.join("settings.properties");
        let mut p = HashMap::new();
        if let Ok(text) = fs::read_to_string(&file) {
            for line in text.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
                    continue;
                }
                if let Some((k, v)) = line.split_once('=') {
                    p.insert(k.trim().to_string(), unescape(v.trim()));
                }
            }
        }
        Self { p, removed: HashSet::new(), file, dirty: false }
    }

    /// 创建内存中的空 Settings（测试用；save() 会尝试写默认路径，测试里别调）
    pub fn new_in_memory() -> Self {
        Self {
            p: HashMap::new(),
            removed: HashSet::new(),
            file: PathBuf::from("/tmp/ferrisnav-test-settings.properties"),
            dirty: false,
        }
    }

    /// 对齐 Settings.save()：合并写 + 原子替换
    pub fn save(&self) {
        let mut old: HashMap<String, String> = HashMap::new();
        if let Ok(text) = fs::read_to_string(&self.file) {
            for line in text.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
                    continue;
                }
                if let Some((k, v)) = line.split_once('=') {
                    old.insert(k.trim().to_string(), v.trim().to_string());
                }
            }
        }
        old.extend(self.p.iter().map(|(k, v)| (k.clone(), escape(v))));
        for k in &self.removed {
            old.remove(k);
        }
        let mut keys: Vec<_> = old.keys().collect();
        keys.sort();
        let mut text = String::from("# nav-desktop settings (FerrisNav Rust port)\n");
        for k in keys {
            text.push_str(&format!("{}={}\n", k, old[k]));
        }
        let tmp = self.file.with_extension("properties.tmp");
        if fs::write(&tmp, text).is_ok() {
            let _ = fs::remove_file(&self.file);
            let _ = fs::rename(&tmp, &self.file);
        }
    }

    pub fn touch(&mut self) { self.dirty = true; }
    pub fn is_dirty(&self) -> bool { self.dirty }
    pub fn clear_dirty(&mut self) { self.dirty = false; }

    pub fn get(&self, k: &str, def: &str) -> String {
        self.p.get(k).cloned().unwrap_or_else(|| def.to_string())
    }
    pub fn put(&mut self, k: &str, v: &str) {
        if v.is_empty() {
            self.p.remove(k);
        } else {
            self.p.insert(k.to_string(), v.to_string());
        }
        self.removed.remove(k);
        self.touch();
    }
    pub fn get_bool(&self, k: &str, def: bool) -> bool {
        match self.p.get(k).map(|s| s.as_str()) {
            None => def,
            Some("1") | Some("true") | Some("TRUE") | Some("True") => true,
            Some("0") | Some("false") | Some("FALSE") | Some("False") => false,
            Some(_) => def,
        }
    }
    pub fn put_bool(&mut self, k: &str, b: bool) { self.put(k, if b { "1" } else { "0" }); }
    pub fn get_int(&self, k: &str, def: i32) -> i32 {
        self.p.get(k).and_then(|s| s.trim().parse().ok()).unwrap_or(def)
    }
    pub fn put_int(&mut self, k: &str, v: i32) { self.put(k, &v.to_string()); }
    pub fn get_f64(&self, k: &str, def: f64) -> f64 {
        self.p.get(k).and_then(|s| s.trim().parse().ok()).unwrap_or(def)
    }
    pub fn put_f64(&mut self, k: &str, v: f64) { self.put(k, &v.to_string()); }

    /// 列出指定前缀的键（已去掉前缀）
    pub fn keys(&self, prefix: &str) -> Vec<String> {
        let mut out: Vec<String> = self.p.keys()
            .filter_map(|k| k.strip_prefix(prefix).map(|s| s.to_string()))
            .collect();
        out.sort();
        out
    }
    pub fn remove(&mut self, k: &str) {
        self.p.remove(k);
        self.removed.insert(k.to_string());
        self.touch();
    }
}

fn escape(s: &str) -> String { s.replace('\\', "\\\\").replace('\n', "\\n").replace('=', "\\=") }
/// P0-5：单遍扫描反转义。链式 replace 会把 `\\n`（转义反斜杠 + 字面 n）误判为换行，
/// 破坏 Windows 路径如 `C:\new`。按 `\\` / `\n` / `\=` 顺序一次消费，保证转义往返无损。
fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(ch) = it.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match it.peek() {
            Some('\\') => { it.next(); out.push('\\'); }
            Some('n') => { it.next(); out.push('\n'); }
            Some('=') => { it.next(); out.push('='); }
            _ => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_unescape_roundtrip() {
        // P0-5：反斜杠 + 字面 'n' 不能被当作换行。
        for raw in ["C:\\new", "a\\b\\c", "k=v", "line1\nline2", "\\=", "\\\\n", ""] {
            assert_eq!(unescape(&escape(raw)), raw, "roundtrip failed for {:?}", raw);
        }
    }
}

// ------------------------------------------------------------ 键名（对齐 Settings.java:145-210）
pub const K_VEHICLE: &str = "vehicle";
pub const K_GRID: &str = "grid";
pub const K_SHOW_POI: &str = "poi.show";
pub const K_VOICE: &str = "voice";
pub const K_AUTOSCALE: &str = "autoZoom";
pub const K_MAPDIR: &str = "mapDir";
pub const K_MAPLANG: &str = "map.lang";
pub const K_WIN_X: &str = "win.x";
pub const K_WIN_Y: &str = "win.y";
pub const K_WIN_W: &str = "win.w";
pub const K_WIN_H: &str = "win.h";
pub const K_LAT: &str = "view.lat";
pub const K_LON: &str = "view.lon";
pub const K_ZOOM: &str = "view.zoom";
pub const K_PARAM: &str = "routeParam.";
pub const K_ALARM: &str = "alarm.";
pub const K_TILE: &str = "tile.source";
pub const K_TILE_CUSTOM: &str = "tile.custom.";
pub const K_TILE_OPACITY: &str = "tile.opacity"; // 0.3-1.0，默认 1.0
pub const K_TILE_CACHE_LIMIT: &str = "tile.cacheLimit"; // P2 #37：磁盘缓存最大文件数，默认 5000
pub const K_TILE_OVERLAY: &str = "tile.overlay"; // P2 #37：叠加瓦片源 id（空=无叠加）
pub const K_TILE_OVERLAY_OPACITY: &str = "tile.overlayOpacity"; // 叠加层透明度 0.0-1.0，默认 0.5
pub const K_OFFLINE_MODE: &str = "offline.mode"; // true=飞行模式，禁止所有网络请求
pub const K_TERRAIN_3D: &str = "terrain.3d"; // true=3D 地形夸张（Hillshade 强度 ×2）
pub const K_PITCH: &str = "view.pitch"; // 3D 倾斜角度（度），90=正射 2D，60=明显倾斜
pub const K_MBTILES: &str = "mbtiles.sources"; // 分号分隔的本地 MBTiles 路径
pub const K_HUD_LAYOUT: &str = "ui.hudLayout"; // "phone"（四角）或 "desktop"（右侧竖排）
pub const K_GRID_MODE: &str = "map.gridMode"; // wgs84/utm/gk3/gk6
pub const K_AVOID: &str = "avoid.";
pub const K_GPXDIR: &str = "gpx.dir";
pub const K_PNGDIR: &str = "png.dir";
pub const K_STYLE: &str = "render.style";
pub const K_STYLE_ADDONS: &str = "render.addons";
pub const K_STYLE_OPT: &str = "render.opt.";
pub const K_APPLY_IF: &str = "render.opt.apply_if"; // 条件样式 <apply_if> 开关
pub const K_GTFS_ENABLED: &str = "gtfs.enabled";    // 公交规划使用 GTFS 静态时刻表
pub const K_GTFS_PATH: &str = "gtfs.path";          // GTFS zip 文件或解压目录
pub const K_ICONS_DIR: &str = "icons.dir";
pub const K_POI_ICONS: &str = "poi.icons";
pub const K_UNITS: &str = "units";
pub const K_UISEARCH: &str = "search.core";
pub const K_ONLINESEARCH: &str = "search.online";
pub const K_HILLSHADE: &str = "map.hillshade";
pub const K_GPS_PROBE_SECONDS: &str = "gps.probeSeconds"; // P2 #7：自动探测回退时长（秒），默认 6
pub const K_GPS_SOURCE: &str = "gps.source"; // P2 #39：GPS 源 simulated/tcp，默认 simulated
pub const K_GPS_TCP_ADDR: &str = "gps.tcpAddr"; // P2 #39：TCP GPS 地址 host:port
// P2 #12 在线路由引擎选择（osrm/graphhopper/ors）+ API Key
pub const K_ONLINE_ENGINE: &str = "routing.onlineEngine";
pub const K_GH_KEY: &str = "routing.graphhopperKey";
pub const K_ORS_KEY: &str = "routing.orsKey";
// P2 #14 语言（zh-CN / en-US）
pub const K_LANGUAGE: &str = "ui.language";
pub const K_CONTOURS: &str = "map.contours";
pub const K_HILL_STRENGTH: &str = "map.hillStrength";
pub const K_HILL_Z: &str = "map.hillZ";
pub const K_CONTOUR_LABELS: &str = "map.contourLabels";
pub const K_DAYNIGHT: &str = "map.daynight";
pub const K_FAV_SHOW: &str = "fav.show";
pub const K_SHOW_SCALE: &str = "map.scalebar";
pub const K_SHOW_COORD: &str = "map.coord";
pub const K_LABEL_PLACE: &str = "map.labels.place";
pub const K_LABEL_HOUSENUM: &str = "map.labels.housenum";
pub const K_LABEL_BUILDING: &str = "map.labels.building";
pub const K_LABEL_WATER: &str = "map.labels.water";
pub const K_ONEWAY: &str = "map.oneway";
pub const K_START_FULLSCREEN: &str = "win.full";
pub const K_NET_PROXY: &str = "net.proxy";
pub const K_GPX_SHOW: &str = "track.show";
pub const K_MARKERS_SHOW: &str = "markers.show";
pub const K_SHOW_BOUNDS: &str = "map.bounds";
pub const K_COORD_FORMAT: &str = "coord.format";
pub const K_ROUTE_COLOR: &str = "route.color";
pub const K_OBF_TYPES: &str = "obf.types";
pub const K_OBF_DIR: &str = "obf.dir";
pub const K_OBF_MAP: &str = "obf.map";
pub const K_OBF_POI: &str = "obf.poi";
pub const K_OBF_ADDR: &str = "obf.address";
pub const K_OBF_ROUTE: &str = "obf.routing";
pub const K_OBF_TRANS: &str = "obf.transport";
pub const K_3D: &str = "map.terrain3d";
pub const K_3D_PITCH: &str = "map.pitch";
pub const K_3D_EXAG: &str = "map.exag";
pub const K_3D_WIRE: &str = "map.wireframe";
pub const K_3D_TEXTURE: &str = "map.tex3d";
pub const K_WEATHER: &str = "map.weather";
