// 收藏系统：对齐 nav-desktop data/Favorites.java
// 持久化格式：OsmAnd 官方 GPX（~/.navdesktop/favorites.gpx），wpt + extensions(points_groups)

use crate::model::proj::{lat_to_y31, lon_to_x31};
use std::fs;
use std::path::PathBuf;

pub const DEFAULT_GROUP: &str = "我的收藏";
pub const DEFAULT_COLOR: u32 = 0xFFFDD835; // 黄

/// 收藏点（对齐 Favorites.Entry）
#[derive(Clone, Debug)]
pub struct FavoriteEntry {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub kind: String,   // 类别/副标题 → wpt <comment>
    pub group: String,  // 分组名 → wpt <type>
    pub color: u32,     // 0=跟随分组色
    pub desc: String,   // 备注 → wpt <desc>
    pub time: i64,      // Unix 秒
    pub ele: f64,       // NaN=无
}

impl FavoriteEntry {
    pub fn new(name: &str, lat: f64, lon: f64) -> Self {
        Self {
            name: name.to_string(), lat, lon,
            kind: String::new(), group: DEFAULT_GROUP.to_string(),
            color: 0, desc: String::new(),
            time: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64).unwrap_or(0),
            ele: f64::NAN,
        }
    }
}

/// 收藏分组（对齐 Favorites.Group）
#[derive(Clone, Debug)]
pub struct Group {
    pub name: String,
    pub color: u32,
    pub hidden: bool,
}

/// 调色板（对齐 Favorites.PALETTE）
pub const PALETTE: &[u32] = &[
    0xFFE4572E, 0xFFFF8F00, 0xFFFFD835, 0xFF37B24D, 0xFF12B5A5,
    0xFF1E88E5, 0xFF3F51B5, 0xFF9C27B0, 0xFFE83E8C, 0xFF795548, 0xFF607D8B,
];
pub const PALETTE_NAMES: &[&str] = &["红", "橙", "黄", "绿", "青", "蓝", "靛", "紫", "粉", "棕", "蓝灰"];

/// 收藏集（对齐 Favorites）
#[derive(Clone, Debug, Default)]
pub struct Favorites {
    pub entries: Vec<FavoriteEntry>,
    pub groups: Vec<Group>,
    path: PathBuf,
}

impl Favorites {
    pub fn path() -> PathBuf {
        let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME"))
            .unwrap_or_else(|_| ".".to_string());
        PathBuf::from(home).join(".navdesktop").join("favorites.gpx")
    }

    /// 对齐 Favorites.load()
    pub fn load() -> Self {
        let path = Self::path();
        let mut fav = Self { entries: Vec::new(), groups: vec![Group {
            name: DEFAULT_GROUP.to_string(), color: DEFAULT_COLOR, hidden: false,
        }], path };
        if !fav.path.exists() { return fav; }
        match fs::read_to_string(&fav.path) {
            Ok(s) => fav.parse_gpx(&s),
            Err(_) => {}
        }
        fav
    }

    /// 对齐 Favorites.color()：点色优先，否则分组色，兜底黄
    pub fn color_of(&self, e: &FavoriteEntry) -> u32 {
        if e.color != 0 { return e.color; }
        self.groups.iter().find(|g| g.name == e.group).map(|g| g.color)
            .unwrap_or(DEFAULT_COLOR)
    }

    /// 对齐 Favorites.exists()：同名 + 距离 < 80m
    pub fn exists(&self, name: &str, lat: f64, lon: f64) -> bool {
        self.entries.iter().any(|e| {
            if e.name != name { return false; }
            let d = dist_m(e.lat, e.lon, lat, lon);
            d < 80.0
        })
    }

    /// 对齐 addFavorite：返回是否新增（重复则不增）
    pub fn add(&mut self, e: FavoriteEntry) -> bool {
        if self.exists(&e.name, e.lat, e.lon) { return false; }
        if !self.groups.iter().any(|g| g.name == e.group) {
            self.groups.push(Group { name: e.group.clone(), color: self.next_color(), hidden: false });
        }
        self.entries.push(e);
        true
    }

    pub fn remove(&mut self, idx: usize) -> Option<FavoriteEntry> {
        if idx < self.entries.len() { Some(self.entries.remove(idx)) } else { None }
    }

    pub fn rename_group(&mut self, old: &str, new: &str) {
        if let Some(g) = self.groups.iter_mut().find(|g| g.name == old) { g.name = new.to_string(); }
        for e in &mut self.entries { if e.group == old { e.group = new.to_string(); } }
    }

    pub fn next_color(&self) -> u32 {
        for &c in PALETTE { if !self.groups.iter().any(|g| g.color == c) { return c; } }
        DEFAULT_COLOR
    }

    pub fn group_visible(&self, name: &str) -> bool {
        self.groups.iter().find(|g| g.name == name).map(|g| !g.hidden).unwrap_or(true)
    }

    /// 对齐 Favorites.save()：tmp + rename 原子写
    pub fn save(&self) -> Result<(), String> {
        let xml = self.to_gpx();
        let tmp = self.path.with_extension("gpx.tmp");
        fs::write(&tmp, xml).map_err(|e| format!("写收藏失败: {}", e))?;
        if self.path.exists() { fs::remove_file(&self.path).map_err(|e| e.to_string())?; }
        fs::rename(&tmp, &self.path).map_err(|e| format!("替换收藏失败: {}", e))
    }

    /// 解析 OsmAnd GPX：wpt 字段 + points_groups 分组扩展
    fn parse_gpx(&mut self, s: &str) {
        self.parse_gpx_text_fallback(s);
    }

    /// 用字符串切片解析 wpt 块与 group 表（对齐 Favorites.readGpxInto 的字段映射）
    fn parse_gpx_text_fallback(&mut self, s: &str) {
        for block in s.split("<wpt").skip(1) {
            let block = block.split("</wpt>").next().unwrap_or("");
            let at = block.split('>').next().unwrap_or("");
            let lat = attr(at, "lat").and_then(|v| v.parse().ok()).unwrap_or(0.0);
            let lon = attr(at, "lon").and_then(|v| v.parse().ok()).unwrap_or(0.0);
            let mut e = FavoriteEntry::new("", lat, lon);
            e.name = tag(block, "name");
            e.desc = tag(block, "desc");
            e.kind = tag(block, "comment");
            e.group = tag(block, "type");
            if e.group.is_empty() { e.group = DEFAULT_GROUP.to_string(); }
            if e.name.is_empty() { e.name = "未命名收藏".into(); }
            e.ele = tag(block, "ele").parse().unwrap_or(f64::NAN);
            e.time = parse_time(&tag(block, "time"));
            if let Some(c) = tag_opt(block, "color") { e.color = parse_color(&c); }
            self.entries.push(e);
        }
        // 分组表
        for block in s.split("<group ").skip(1) {
            let block = block.split("/>").next().or_else(|| block.split("</group>").next()).unwrap_or("");
            let name = attr(block, "name").unwrap_or_default();
            if name.is_empty() { continue; }
            let color = attr(block, "color").map(|c| parse_color(c)).unwrap_or(DEFAULT_COLOR);
            let hidden = attr(block, "hidden").map(|h| h == "true").unwrap_or(false);
            if !self.groups.iter().any(|g| g.name == name) {
                self.groups.push(Group { name: name.to_string(), color, hidden });
            }
        }
    }

    /// 生成 OsmAnd GPX（收藏点 wpt + points_groups 分组扩展）
    fn to_gpx(&self) -> String {
        let mut x = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<gpx version=\"1.1\" creator=\"FerrisNav\" xmlns=\"http://www.topografix.com/GPX/1/1\">\n");
        for e in &self.entries {
            x.push_str(&format!("<wpt lat=\"{}\" lon=\"{}\">\n", e.lat, e.lon));
            x.push_str(&format!("  <name>{}</name>\n", xml_escape(&e.name)));
            if !e.desc.is_empty() { x.push_str(&format!("  <desc>{}</desc>\n", xml_escape(&e.desc))); }
            if !e.kind.is_empty() { x.push_str(&format!("  <comment>{}</comment>\n", xml_escape(&e.kind))); }
            if !e.group.is_empty() { x.push_str(&format!("  <type>{}</type>\n", xml_escape(&e.group))); }
            if e.ele.is_finite() { x.push_str(&format!("  <ele>{}</ele>\n", e.ele)); }
            if e.time > 0 { x.push_str(&format!("  <time>{}</time>\n", format_time(e.time))); }
            let color = self.color_of(e);
            x.push_str(&format!("  <extensions><color>#{:06X}</color></extensions>\n", color & 0xFFFFFF));
            x.push_str("</wpt>\n");
        }
        x.push_str("  <extensions><points_groups>\n");
        for g in &self.groups {
            x.push_str(&format!("    <group name=\"{}\" color=\"#{:06X}\" hidden=\"{}\"/>\n",
                xml_escape(&g.name), g.color & 0xFFFFFF, g.hidden));
        }
        x.push_str("  </points_groups></extensions>\n</gpx>\n");
        x
    }

    /// 导出指定分组为普通 GPX（供其他导航仪用）
    pub fn export_group(&self, group: &str) -> String {
        let mut x = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<gpx version=\"1.1\" creator=\"FerrisNav\">\n");
        for e in self.entries.iter().filter(|e| e.group == group) {
            x.push_str(&format!("<wpt lat=\"{}\" lon=\"{}\"><name>{}</name><desc>{}</desc></wpt>\n",
                e.lat, e.lon, xml_escape(&e.name), xml_escape(&e.desc)));
        }
        x.push_str("</gpx>\n");
        x
    }
}

fn dist_m(a_lat: f64, a_lon: f64, b_lat: f64, b_lon: f64) -> f64 {
    let dx = (lon_to_x31(b_lon) - lon_to_x31(a_lon)) * 40075016.0 / 2147483648.0;
    let dy = (lat_to_y31(b_lat) - lat_to_y31(a_lat)) * 40075016.0 / 2147483648.0;
    dx.hypot(dy)
}

fn parse_color(s: &str) -> u32 {
    let h = s.trim().trim_start_matches('#');
    u32::from_str_radix(h, 16).map(|v| v | 0xFF000000).unwrap_or(DEFAULT_COLOR)
}
pub(crate) fn parse_time(s: &str) -> i64 {
    // ISO8601: 2026-12-06T12:34:56Z —— 用 std 手写：仅取数字部分做粗略秒（够用）
    // P0-9：下方按字节下标切片，非 ASCII 文本（如中文 <time> 标签内容）可能切在
    // 多字节字符中间导致 panic；合法时间戳必为 ASCII，非 ASCII 直接视为无效。
    if !s.is_ascii() || s.len() < 19 { return 0; }
    let y: i64 = s[0..4].parse().unwrap_or(1970);
    let mo: i64 = s[5..7].parse().unwrap_or(1);
    let d: i64 = s[8..10].parse().unwrap_or(1);
    let h: i64 = s[11..13].parse().unwrap_or(0);
    let mi: i64 = s[14..16].parse().unwrap_or(0);
    let se: i64 = s[17..19].parse().unwrap_or(0);
    // days from civil (Howard Hinnant)
    let y = y - if mo <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = mo + if mo > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146097 + doe - 719468) * 86400 + h * 3600 + mi * 60 + se
}
pub(crate) fn format_time(ts: i64) -> String {
    // 简化的 UTC 格式化（够用于收藏时间显示）
    let days = ts.div_euclid(86400);
    let sod = ts.rem_euclid(86400);
    let (y, mo, d) = civil_from_days(days);
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", y, mo, d,
            sod / 3600, (sod % 3600) / 60, sod % 60)
}
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = mp + if mp < 10 { 3 } else { -9 };
    (y + if mo <= 2 { 1 } else { 0 }, mo, d)
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
     .replace('"', "&quot;").replace('\'', "&apos;")
}
fn attr<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("{}=\"", key);
    let i = s.find(&needle)? + needle.len();
    let end = s[i..].find('"')? + i;
    Some(&s[i..end])
}
fn tag(block: &str, name: &str) -> String { tag_opt(block, name).unwrap_or_default() }
fn tag_opt(block: &str, name: &str) -> Option<String> {
    let open = format!("<{}>", name);
    let i = block.find(&open)? + open.len();
    let end = block[i..].find(&format!("</{}>", name))? + i;
    Some(block[i..end].replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">")
              .replace("&quot;", "\"").replace("&apos;", "'"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn add_and_dedup() {
        let mut f = Favorites::default();
        let mut e = FavoriteEntry::new("家", 39.0, 117.0);
        e.group = "家".into();
        assert!(f.add(e.clone()));
        assert!(!f.add(e)); // 同名同位置 → 去重
        assert_eq!(f.entries.len(), 1);
    }
    #[test]
    fn gpx_roundtrip() {
        let mut f = Favorites::default();
        let mut e = FavoriteEntry::new("公司", 39.1, 117.2);
        e.desc = "测试".into(); e.kind = "办公".into();
        f.groups.push(Group { name: "工作".into(), color: 0xFF1E88E5, hidden: false });
        e.group = "工作".into();
        f.add(e);
        let xml = f.to_gpx();
        assert!(xml.contains("<name>公司</name>"));
        assert!(xml.contains("<type>工作</type>"));
        assert!(xml.contains("points_groups"));
        let mut g = Favorites::default();
        g.parse_gpx_text_fallback(&xml);
        assert_eq!(g.entries.len(), 1);
        assert_eq!(g.entries[0].name, "公司");
        assert_eq!(g.entries[0].desc, "测试");
        assert_eq!(g.entries[0].kind, "办公");
        assert_eq!(g.entries[0].group, "工作");
    }
    #[test]
    fn parse_colors() {
        assert_eq!(parse_color("#FF8F00"), 0xFFFF8F00);
        assert_eq!(parse_color("1E88E5"), 0xFF1E88E5);
    }
}
