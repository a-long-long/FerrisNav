// 在线 XYZ 瓦片：对齐 nav-desktop data/Tiles.java + render/TileLayer.java
// 内置 6 源（osm/topo/esri/carto_light/carto_dark/cycle）、{z}/{x}/{y}/{s} 模板、
// 磁盘缓存 ~/.navdesktop/tiles/<id>/<z>/<x>_<y>.png、父瓦片兜底、失败会话内不重试。

use super::mbtiles::Mbtiles;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};

/// 瓦片源（对齐 Tiles.Source）
#[derive(Clone, Debug)]
pub struct Source {
    pub id: String,
    pub name: String,
    pub url: String,
    pub min_z: u8,
    pub max_z: u8,
    pub subs: Vec<String>, // {s} 子域
    pub tms_y: bool,       // TMS Y 翻转
    pub mbtiles: Option<String>, // 本地 MBTiles 文件路径（Some 时不走网络）
}

impl Source {
    pub fn tile_url(&self, z: u32, x: u32, y: u32) -> String {
        let sy = if self.tms_y { (1u64 << z) - 1 - y as u64 } else { y as u64 };
        let sub = if self.subs.is_empty() { String::new() }
                  else { self.subs[((x + y) as usize) % self.subs.len()].clone() };
        // P2 #37：{q} 四象限（quadkey，Bing Maps 风格）：z 级四象限编号
        // x/y 每级取 2 位 → 每象限 0/1/2/3，从高到低拼成四进制字符串
        let q = quadkey(z, x, y);
        self.url.replace("{z}", &z.to_string())
            .replace("{x}", &x.to_string())
            .replace("{y}", &sy.to_string())
            .replace("{s}", &sub)
            .replace("{q}", &q)
    }

    /// 用户自定义 XYZ 源：URL 必须含 {z}/{x}/{y}，{s} 可选子域
    pub fn custom(url: &str) -> Option<Self> {
        if !(url.contains("{z}") && url.contains("{x}") && url.contains("{y}")) { return None; }
        let subs = if url.contains("{s}") {
            vec!["a".into(), "b".into(), "c".into()]
        } else { Vec::new() };
        Some(Self {
            id: "custom".into(), name: "自定义 XYZ".into(), url: url.into(),
            min_z: 0, max_z: 19, subs, tms_y: false, mbtiles: None,
        })
    }
}

/// 内置瓦片源（对齐 Tiles.builtin()）
pub fn builtin() -> Vec<Source> {
    // 顺序即菜单顺序：probe-tiles 实测 esri 可用；carto 需 API Key，osm/topo/cycle 在部分网络不可达
    vec![
        Source { id: "esri".into(), name: "Esri 卫星影像".into(),
                 url: "https://server.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer/tile/{z}/{y}/{x}".into(),
                 min_z: 0, max_z: 19, subs: vec![], tms_y: false, mbtiles: None },
        Source { id: "osm".into(), name: "OpenStreetMap".into(),
                 url: "https://tile.openstreetmap.org/{z}/{x}/{y}.png".into(),
                 min_z: 0, max_z: 19, subs: vec![], tms_y: false, mbtiles: None },
        Source { id: "topo".into(), name: "OpenTopoMap".into(),
                 url: "https://{s}.tile.opentopomap.org/{z}/{x}/{y}.png".into(),
                 min_z: 0, max_z: 17, subs: vec!["a".into(), "b".into(), "c".into()], tms_y: false, mbtiles: None },
        Source { id: "carto_light".into(), name: "Carto 浅色（需 API Key）".into(),
                 url: "https://{s}.basemaps.cartocdn.com/light_all/{z}/{x}/{y}.png".into(),
                 min_z: 0, max_z: 19, subs: vec!["a".into(), "b".into(), "c".into(), "d".into()], tms_y: false, mbtiles: None },
        Source { id: "carto_dark".into(), name: "Carto 深色（需 API Key）".into(),
                 url: "https://{s}.basemaps.cartocdn.com/dark_all/{z}/{x}/{y}.png".into(),
                 min_z: 0, max_z: 19, subs: vec!["a".into(), "b".into(), "c".into(), "d".into()], tms_y: false, mbtiles: None },
        Source { id: "cycle".into(), name: "CycleOSM（需 API Key）".into(),
                 url: "https://{s}.tile.thunderforest.com/cycle/{z}/{x}/{y}.png".into(),
                 min_z: 0, max_z: 19, subs: vec!["a".into(), "b".into(), "c".into()], tms_y: false, mbtiles: None },
    ]
}

/// P2 #37：Bing Maps quadkey——把 z/x/y 编码为 z 位四进制字符串。
/// 每级从最高位取 x/y 的一位拼成 0/1/2/3（0=左上, 1=右上, 2=左下, 3=右下），
/// 从 zoom=z 到 zoom=1 逐级拼。z=0 时返回空串。
pub fn quadkey(z: u32, x: u32, y: u32) -> String {
    let mut q = String::with_capacity(z as usize);
    for i in (0..z).rev() {
        let mask = 1u32 << i;
        let dx = if x & mask != 0 { 1 } else { 0 };
        let dy = if y & mask != 0 { 1 } else { 0 };
        let digit = dx + dy * 2; // 0=00左上, 1=10右上, 2=01左下, 3=11右下
        q.push((b'0' + digit) as char);
    }
    q
}

/// P2 #26：MBTiles 源的元数据快照（用于 UI 显示与自动定位）。
#[derive(Clone, Debug, Default)]
pub struct MbtilesInfo {
    pub name: String,
    pub format: String,
    pub min_z: u8,
    pub max_z: u8,
    pub tile_count: i64,
    /// (west, south, east, north) 度数边界
    pub bounds: Option<(f64, f64, f64, f64)>,
}

/// 瓦片缓存与下载（对齐 Tiles）
pub struct TileCache {
    pub dir: PathBuf,
    pub sources: Vec<Source>,
    pub mbtiles: HashMap<String, Mbtiles>, // source id → 只读 MBTiles 连接
    mem: HashMap<(String, u32, u32, u32), Vec<u8>>,
    failed: HashSet<(String, u32, u32, u32)>,
}

/// 应用缓存根目录（跨平台：Windows 用 USERPROFILE，其它用 HOME）
pub fn cache_root() -> PathBuf {
    let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".navdesktop")
}

/// 递归统计目录下的文件数
pub fn count_cache_files(dir: &std::path::Path) -> usize {
    let mut n = 0usize;
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            if e.path().is_dir() { n += count_cache_files(&e.path()); }
            else { n += 1; }
        }
    }
    n
}

/// P2 #12：递归收集目录下所有文件路径及其修改时间
fn collect_files_recursive(
    dir: &std::path::Path,
    out: &mut Vec<(PathBuf, std::time::SystemTime)>,
) {
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                collect_files_recursive(&p, out);
            } else if p.is_file() {
                if let Ok(meta) = p.metadata() {
                    if let Ok(modified) = meta.modified() {
                        out.push((p, modified));
                    }
                }
            }
        }
    }
}

/// 清空目录内容（保留目录本身），返回删除的文件数
pub fn clear_cache_dir(dir: &std::path::Path) -> usize {
    let n = count_cache_files(dir);
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            let _ = if p.is_dir() { fs::remove_dir_all(&p) } else { fs::remove_file(&p) };
        }
    }
    n
}

/// 清除在线瓦片缓存，返回删除的文件数
pub fn clear_tile_cache() -> usize { clear_cache_dir(&cache_root().join("tiles")) }

/// 清除地形高程缓存，返回删除的文件数
pub fn clear_terrain_cache() -> usize { clear_cache_dir(&cache_root().join("terrain")) }

impl TileCache {
    pub fn new() -> Self {
        let dir = cache_root().join("tiles");
        let _ = fs::create_dir_all(&dir);
        Self { dir, sources: builtin(), mbtiles: HashMap::new(), mem: HashMap::new(), failed: HashSet::new() }
    }

    pub fn source(&self, id: &str) -> Option<&Source> { self.sources.iter().find(|s| s.id == id) }

    /// 注册本地 MBTiles 文件为瓦片源，返回生成的源 id / 名称
    pub fn register_mbtiles(&mut self, path: &str) -> Result<Source, String> {
        let mb = Mbtiles::open(path)?;
        if !mb.raster_supported() {
            return Err(format!("不支持的瓦片格式: {}（仅 PNG/JPG/WebP）", mb.format));
        }
        let stem = Path::new(path).file_stem()
            .map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "mb".into());
        let base: String = stem.chars()
            .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
            .collect();
        let mut id = format!("mb_{}", base);
        let mut seq = 2;
        while self.source(&id).is_some() {
            id = format!("mb_{}_{}", base, seq);
            seq += 1;
        }
        let src = Source {
            id: id.clone(),
            name: format!("MBTiles · {}", mb.name),
            url: String::new(),
            min_z: mb.min_z,
            max_z: mb.max_z.min(22),
            subs: Vec::new(),
            tms_y: false,
            mbtiles: Some(path.to_string()),
        };
        self.sources.push(src.clone());
        self.mbtiles.insert(id, mb);
        Ok(src)
    }

    /// 注入/更新用户自定义 XYZ 源（替换已有 custom 项）
    pub fn set_custom_source(&mut self, url: &str) -> bool {
        let src = match Source::custom(url) { Some(s) => s, None => return false };
        if let Some(i) = self.sources.iter().position(|s| s.id == "custom") {
            self.sources[i] = src;
        } else {
            self.sources.push(src);
        }
        true
    }

    /// P2 #25：按源 id 卸载已注册的 MBTiles 源。
    /// 从 sources Vec + mbtiles HashMap + mem 缓存里同时清除该源；
    /// 返回被卸载源的 `(id, name, path)` 以便调用方同步 K_MBTILES。
    /// 非 MBTiles 源 / 未知 id 会返回 None。
    pub fn unregister_mbtiles(&mut self, src_id: &str) -> Option<(String, String, String)> {
        let idx = self.sources.iter().position(|s| s.id == src_id)?;
        let src = self.sources.remove(idx);
        if src.mbtiles.is_none() {
            // 不是 MBTiles 源，回滚：把源插回原处（保持顺序）
            self.sources.insert(idx, src);
            return None;
        }
        self.mbtiles.remove(src_id);
        // 同时清掉该源在 mem / failed 里的缓存键
        self.mem.retain(|(k, _, _, _), _| k != src_id);
        self.failed.retain(|(k, _, _, _)| k != src_id);
        Some((src.id, src.name, src.mbtiles.unwrap_or_default()))
    }

    /// P2 #26：读取某 MBTiles 源的元数据快照（name/format/z 范围/tile 数/bounds）。
    /// 非 MBTiles 源 / 未知 id 返回 None。
    pub fn mbtiles_info(&self, src_id: &str) -> Option<MbtilesInfo> {
        let mb = self.mbtiles.get(src_id)?;
        Some(MbtilesInfo {
            name: mb.name.clone(),
            format: mb.format.clone(),
            min_z: mb.min_z,
            max_z: mb.max_z,
            tile_count: mb.tile_count,
            bounds: mb.bounds,
        })
    }

    /// P2 #30：返回缓存统计 `(mem_tiles, failed_tiles, mbtiles_sources)`。
    /// mem_tiles = 内存中已缓存的瓦片数；failed_tiles = 失败标记数；mbtiles_sources = 已注册 MBTiles 源数。
    pub fn cache_stats(&self) -> (usize, usize, usize) {
        (self.mem.len(), self.failed.len(), self.mbtiles.len())
    }

    /// P2 #32：清空内存瓦片缓存（不清磁盘、不清 MBTiles 源）。
    /// 返回清空前的内存瓦片数。
    pub fn clear_mem(&mut self) -> usize {
        let n = self.mem.len();
        self.mem.clear();
        self.failed.clear();
        n
    }

    fn cache_path(&self, src: &str, z: u32, x: u32, y: u32) -> PathBuf {
        self.dir.join(src).join(z.to_string()).join(format!("{}_{}.png", x, y))
    }

    /// 取瓦片 PNG 字节：内存 → 磁盘 → 下载 → 父瓦片兜底
    pub fn get(&mut self, src: &str, z: u32, x: u32, y: u32) -> Option<Vec<u8>> {
        let key = (src.to_string(), z, x, y);
        if let Some(d) = self.mem.get(&key) { return Some(d.clone()); }
        if self.failed.contains(&key) { return None; }
        if self.source(src).map(|s| s.mbtiles.is_some()).unwrap_or(false) {
            let d = self.mbtiles.get(src)?.tile(z, x, y)?;
            self.mem.insert(key, d.clone());
            return Some(d);
        }
        let path = self.cache_path(src, z, x, y);
        if let Ok(d) = fs::read(&path) {
            self.mem.insert(key, d.clone());
            return Some(d);
        }
        let source = self.source(src)?.clone();
        if z < source.min_z as u32 || z > source.max_z as u32 {
            self.failed.insert(key);
            return None;
        }
        let url = source.tile_url(z, x, y);
        match download(&url) {
            Some(d) => {
                if let Some(p) = path.parent() { let _ = fs::create_dir_all(p); }
                let tmp = path.with_extension("png.tmp");
                if fs::write(&tmp, &d).is_ok() {
                    let _ = fs::remove_file(&path);
                    let _ = fs::rename(&tmp, &path);
                }
                self.mem.insert(key, d.clone());
                Some(d)
            }
            None => {
                self.failed.insert(key);
                // 父瓦片兜底（最多 4 级）
                self.get_parent(src, z, x, y, 0)
            }
        }
    }

    fn get_parent(&mut self, src: &str, z: u32, x: u32, y: u32, depth: u32) -> Option<Vec<u8>> {
        if depth >= 4 || z == 0 { return None; }
        let px = x / 2; let py = y / 2;
        let key = (src.to_string(), z - 1, px, py);
        let path = self.cache_path(src, z - 1, px, py);
        let data = if let Ok(d) = fs::read(&path) { Some(d) }
                   else if let Some(d) = self.mem.get(&key) { Some(d.clone()) }
                   else { None };
        data
    }

    /// 只读缓存（UI 线程专用），绝不触发网络 IO
    pub fn get_cached(&mut self, src: &str, z: u32, x: u32, y: u32) -> Option<Vec<u8>> {
        let key = (src.to_string(), z, x, y);
        if let Some(d) = self.mem.get(&key) { return Some(d.clone()); }
        let d = if self.source(src).map(|s| s.mbtiles.is_some()).unwrap_or(false) {
            self.mbtiles.get(src)?.tile(z, x, y)?
        } else {
            fs::read(self.cache_path(src, z, x, y)).ok()?
        };
        self.mem.insert(key, d.clone());
        Some(d)
    }

    /// 父瓦片兜底：返回已缓存的上级瓦片及其坐标（最多上溯 4 级，对齐 Tiles.getParentTile）
    pub fn parent_cached(&mut self, src: &str, z: u32, x: u32, y: u32) -> Option<(Vec<u8>, u32, u32, u32)> {
        for d in 1..=4u32 {
            if z < d { break; }
            let (pz, px, py) = (z - d, x >> d, y >> d);
            if let Some(b) = self.get_cached(src, pz, px, py) {
                return Some((b, pz, px, py));
            }
        }
        None
    }

    /// 把下载请求交给后台线程池（UI 线程专用）
    pub fn queue(&self, dl: &mut Downloader, src: &str, z: u32, x: u32, y: u32) {
        let source = match self.source(src) { Some(s) => s, None => return };
        if source.mbtiles.is_some() { return; } // 本地库无需下载
        if z < source.min_z as u32 || z > source.max_z as u32 { return; }
        dl.request(source.tile_url(z, x, y), self.cache_path(src, z, x, y));
    }

    pub fn peek(&self, src: &str, z: u32, x: u32, y: u32) -> Option<&[u8]> {
        self.mem.get(&(src.to_string(), z, x, y)).map(|v| v.as_slice())
    }

    pub fn clear_disk(&self, src: &str) -> Result<(), String> {
        let d = self.dir.join(src);
        if d.exists() { fs::remove_dir_all(&d).map_err(|e| e.to_string())?; }
        Ok(())
    }

    /// P2 #12：磁盘缓存 LRU 淘汰——超过 max_files 时按修改时间删最旧的文件。
    /// 通常在后台下载完成后调用，避免缓存无限增长。
    /// 返回删除的文件数。
    pub fn evict_disk_cache(&self, max_files: usize) -> usize {
        // 递归收集所有文件及其修改时间
        let mut files: Vec<(PathBuf, std::time::SystemTime)> = Vec::new();
        collect_files_recursive(&self.dir, &mut files);

        if files.len() <= max_files {
            return 0;
        }
        // 按修改时间升序（最旧的在前）
        files.sort_by(|a, b| a.1.cmp(&b.1));
        let to_delete = files.len() - max_files;
        let mut deleted = 0;
        for (path, _) in files.iter().take(to_delete) {
            if fs::remove_file(path).is_ok() {
                deleted += 1;
            }
        }
        deleted
    }

    /// P2 #16：递归计算磁盘缓存总大小（字节）
    pub fn disk_cache_size(&self) -> u64 {
        dir_size_recursive(&self.dir)
    }

    /// P2 #16：列出所有已注册的瓦片源名称
    pub fn source_names(&self) -> Vec<String> {
        self.sources.iter().map(|s| s.name.clone()).collect()
    }
}

/// P2 #16：递归计算目录大小（字节）
fn dir_size_recursive(dir: &std::path::Path) -> u64 {
    let mut total = 0u64;
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                total += dir_size_recursive(&p);
            } else if let Ok(meta) = p.metadata() {
                total += meta.len();
            }
        }
    }
    total
}

impl Default for TileCache { fn default() -> Self { Self::new() } }

/// 后台下载任务：URL + 落盘路径（瓦片与地形共用）
#[derive(Clone, Debug)]
pub struct DownloadTask {
    pub url: String,
    pub path: PathBuf,
}

/// 后台下载器：4 个 worker 并行下载并原子落盘；UI 线程只入队，不阻塞。
/// 同一路径只入队一次；下载失败的瓦片本次会话不再重试。
pub struct Downloader {
    tx: mpsc::Sender<DownloadTask>,
    done: Arc<AtomicUsize>,
    queued: HashSet<PathBuf>,
}

impl Downloader {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel::<DownloadTask>();
        let rx = Arc::new(std::sync::Mutex::new(rx));
        let done = Arc::new(AtomicUsize::new(0));
        for _ in 0..4 {
            let rx = rx.clone();
            let done = done.clone();
            std::thread::spawn(move || loop {
                let task = match rx.lock().unwrap().recv() { Ok(t) => t, Err(_) => break };
                if let Some(bytes) = download(&task.url) {
                    if let Some(p) = task.path.parent() { let _ = fs::create_dir_all(p); }
                    let tmp = task.path.with_extension("png.tmp");
                    if fs::write(&tmp, &bytes).is_ok() {
                        let _ = fs::remove_file(&task.path);
                        if fs::rename(&tmp, &task.path).is_ok() {
                            done.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                }
            });
        }
        Self { tx, done, queued: HashSet::new() }
    }

    pub fn request(&mut self, url: String, path: PathBuf) {
        if self.queued.contains(&path) { return; }
        self.queued.insert(path.clone());
        let _ = self.tx.send(DownloadTask { url, path });
    }

    /// 已完成下载数（UI 据此触发 repaint）
    pub fn done_count(&self) -> usize { self.done.load(Ordering::Relaxed) }

    /// P2 #14：已排队（等待下载）的任务数
    pub fn queued_count(&self) -> usize { self.queued.len() }

    /// 清空去重表，允许重试失败瓦片
    pub fn reset(&mut self) { self.queued.clear(); }
}

impl Default for Downloader { fn default() -> Self { Self::new() } }

pub(crate) fn download(url: &str) -> Option<Vec<u8>> {
    let resp = ureq::get(url)
        .set("User-Agent", "FerrisNav/0.1 (Rust offline navigator)")
        .timeout(std::time::Duration::from_secs(8))
        .call().ok()?;
    let mut buf = Vec::new();
    use std::io::Read;
    resp.into_reader().take(2_000_000).read_to_end(&mut buf).ok()?;
    if buf.is_empty() { None } else { Some(buf) }
}

/// 屏幕像素 → XYZ 瓦片坐标（Web Mercator 01 空间）
pub fn lon_to_tile_x(lon: f64, z: u32) -> f64 { (lon + 180.0) / 360.0 * (1u64 << z) as f64 }
pub fn lat_to_tile_y(lat: f64, z: u32) -> f64 {
    let lat = lat.max(-85.0511).min(85.0511).to_radians();
    let t = (lat.tan() + 1.0 / lat.cos()).ln(); // ln(tan + sec)
    (0.5 - t / (2.0 * std::f64::consts::PI)) * (1u64 << z) as f64
}
pub fn tile_x_to_lon(x: f64, z: u32) -> f64 { x / (1u64 << z) as f64 * 360.0 - 180.0 }
pub fn tile_y_to_lat(y: f64, z: u32) -> f64 {
    let n = std::f64::consts::PI * (1.0 - 2.0 * y / (1u64 << z) as f64);
    n.sinh().atan() * 180.0 / std::f64::consts::PI
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn builtin_sources() {
        let b = builtin();
        assert_eq!(b.len(), 6);
        assert!(b.iter().any(|s| s.id == "osm"));
        assert!(b.iter().any(|s| s.id == "esri"));
    }
    #[test]
    fn cache_clear_keeps_root_directory() {
        let dir = std::env::temp_dir().join("ferrisnav-cache-clear-test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("esri").join("12")).unwrap();
        fs::write(dir.join("esri").join("12").join("1_2.png"), b"x").unwrap();
        fs::write(dir.join("loose.png"), b"y").unwrap();
        assert_eq!(count_cache_files(&dir), 2);
        assert_eq!(clear_cache_dir(&dir), 2);
        assert_eq!(count_cache_files(&dir), 0);
        assert!(dir.exists(), "缓存根目录应保留");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn mbtiles_source_serves_tiles_without_network() {
        use rusqlite::{params, Connection};
        let mut p = std::env::temp_dir();
        p.push(format!("ferrisnav-cache-mb-{}.mbtiles", std::process::id()));
        let _ = fs::remove_file(&p);
        {
            let conn = Connection::open(&p).unwrap();
            conn.execute_batch(
                "CREATE TABLE metadata (name TEXT, value TEXT);
                 CREATE TABLE tiles (zoom_level INTEGER, tile_column INTEGER, tile_row INTEGER, tile_data BLOB,
                                     PRIMARY KEY (zoom_level, tile_column, tile_row));"
            ).unwrap();
            conn.execute("INSERT INTO metadata VALUES ('name','测试MB'),('format','png'),('minzoom','1'),('maxzoom','3')", []).unwrap();
            // z=1, y=0 → TMS row=1
            conn.execute("INSERT INTO tiles VALUES (1,1,1,?1)", params![vec![1u8, 2, 3]]).unwrap();
        }
        let mut cache = TileCache::new();
        let src = cache.register_mbtiles(p.to_str().unwrap()).unwrap();
        assert!(src.id.starts_with("mb_"));
        assert!(src.name.contains("测试MB"));
        assert_eq!(cache.get_cached(&src.id, 1, 1, 0), Some(vec![1, 2, 3]));
        assert_eq!(cache.get(&src.id, 1, 1, 0), Some(vec![1, 2, 3]));
        assert_eq!(cache.get_cached(&src.id, 1, 1, 1), None);
        drop(cache);
        let _ = fs::remove_file(&p);
    }

    #[test]
    fn custom_source_validation() {
        assert!(Source::custom("https://example.com/{z}/{x}/{y}.png").is_some());
        assert!(Source::custom("https://example.com/{z}/{x}.png").is_none());
        let s = Source::custom("https://{s}.example.com/{z}/{x}/{y}.png").unwrap();
        assert_eq!(s.subs.len(), 3);
        assert!(s.tile_url(3, 1, 2).contains("/3/1/2.png"));
        let mut cache = TileCache::new();
        assert!(cache.set_custom_source("https://x/{z}/{x}/{y}.png"));
        assert!(cache.source("custom").is_some());
        assert!(!cache.set_custom_source("bad-url"));
        assert_eq!(cache.source("custom").unwrap().id, "custom"); // 非法 URL 不覆盖已有源
    }

    #[test]
    fn url_template() {
        let mut s = builtin().into_iter().find(|s| s.id == "osm").unwrap();
        assert!(s.tile_url(3, 1, 2).contains("/3/1/2.png"));
        s.url = "https://{s}.example.com/{z}/{x}/{y}.png".into();
        s.subs = vec!["a".into(), "b".into()];
        assert!(s.tile_url(1, 0, 1).contains("//b.example.com/")); // (x+y)%2 = 1
    }
    #[test]
    fn tile_coords_roundtrip() {
        let z = 10;
        let x = lon_to_tile_x(117.0, z);
        let y = lat_to_tile_y(39.0, z);
        assert!((tile_x_to_lon(x, z) - 117.0).abs() < 1e-6);
        assert!((tile_y_to_lat(y, z) - 39.0).abs() < 1e-6);
    }

    #[test]
    fn evict_disk_cache_removes_old_files() {
        let dir = std::env::temp_dir().join("ferrisnav-evict-test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("esri").join("12")).unwrap();
        // 造 3 个文件，间隔 10ms 确保修改时间不同
        for i in 0..3 {
            fs::write(dir.join("esri").join("12").join(format!("{}_0.png", i)), b"x").unwrap();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let mut cache = TileCache::new();
        cache.dir = dir.clone();
        // 限制 2 个文件 → 应删除 1 个最旧的
        let deleted = cache.evict_disk_cache(2);
        assert_eq!(deleted, 1, "应删除 1 个文件");
        assert_eq!(count_cache_files(&dir), 2, "应剩 2 个文件");
        // 不超限时不删除
        let deleted2 = cache.evict_disk_cache(10);
        assert_eq!(deleted2, 0);
        let _ = fs::remove_dir_all(&dir);
    }
}
