// 官方资源管理器（P0 #2 第一步）：
// 统一登记「随包资源 + 在线下载资源」，提供状态机、完整性校验、原子安装与卸载。
// 本模块不依赖 GUI / 网络线程，PC 与 Android 共用；下载仍由 data::downloader 完成。

use crate::data::downloader::DownloadItem;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const MANIFEST_NAME: &str = "resources.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ResourceKind {
    Map,
    Road,
    Srtm,
    Basemap,
    Regions,
    Render,
    Routing,
    Poi,
    Voice,
    Wiki,
    Travel,
    Depth,
    Hillshade,
    Slope,
    Geotiff,
    Weather,
    Other,
}

impl ResourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Map => "map",
            Self::Road => "road",
            Self::Srtm => "srtm",
            Self::Basemap => "basemap",
            Self::Regions => "regions",
            Self::Render => "render",
            Self::Routing => "routing",
            Self::Poi => "poi",
            Self::Voice => "voice",
            Self::Wiki => "wiki",
            Self::Travel => "travel",
            Self::Depth => "depth",
            Self::Hillshade => "hillshade",
            Self::Slope => "slope",
            Self::Geotiff => "geotiff",
            Self::Weather => "weather",
            Self::Other => "other",
        }
    }

    /// 官方 get_indexes.php 的 type 字段
    pub fn from_download_kind(kind: &str) -> Self {
        match kind {
            "map" => Self::Map,
            "roads" | "road" => Self::Road,
            "srtm" => Self::Srtm,
            "basemap" => Self::Basemap,
            "regions" => Self::Regions,
            "render" => Self::Render,
            "routing" => Self::Routing,
            "poi" => Self::Poi,
            "voice" => Self::Voice,
            "wiki" => Self::Wiki,
            "travel" => Self::Travel,
            "depth" => Self::Depth,
            "hillshade" => Self::Hillshade,
            "slope" => Self::Slope,
            "geotiff" => Self::Geotiff,
            "weather" => Self::Weather,
            _ => Self::Other,
        }
    }

    /// 按 OsmAnd 官方文件命名约定分类
    pub fn from_file_name(name: &str) -> Self {
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".srtm.obf") { return Self::Srtm; }
        if lower.ends_with(".road.obf") { return Self::Road; }
        if lower.ends_with(".basemap.obf") || lower.contains("basemap") { return Self::Basemap; }
        if lower.ends_with(".obf") { return Self::Map; }
        if lower.ends_with(".ocbf") { return Self::Regions; }
        if lower.contains("render") && lower.ends_with(".xml") { return Self::Render; }
        if lower.contains("routing") && lower.ends_with(".xml") { return Self::Routing; }
        if lower.contains("poi_types") && lower.ends_with(".xml") { return Self::Poi; }
        if lower.ends_with(".wav") || lower.ends_with(".ogg") { return Self::Voice; }
        Self::Other
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ResourceState {
    Available,
    Downloading,
    Verifying,
    Installed,
    Updating,
    Corrupt,
    Removed,
}

impl ResourceState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::Downloading => "downloading",
            Self::Verifying => "verifying",
            Self::Installed => "installed",
            Self::Updating => "updating",
            Self::Corrupt => "corrupt",
            Self::Removed => "removed",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResourceRecord {
    /// 官方下载名或资源文件名，作为唯一 ID
    pub id: String,
    pub kind: ResourceKind,
    /// 国家/地区，来自 DownloadItem::country()
    pub region: String,
    /// 官方索引日期或资源版本
    pub version: String,
    /// 期望字节数；0 表示未知（校验时跳过）
    pub size: u64,
    /// CRC32（8 位十六进制）；空串表示未知（校验时跳过）
    pub checksum: String,
    /// 相对资源根目录的路径，便于随包整体搬迁
    pub file_name: String,
    pub state: ResourceState,
    /// 官方下载 URL；随包资源为空
    pub source_url: String,
}

impl ResourceRecord {
    pub fn file_path(&self, dir: &Path) -> PathBuf { dir.join(&self.file_name) }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResourceManifest {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub entries: Vec<ResourceRecord>,
}

impl Default for ResourceManifest {
    fn default() -> Self { Self::new() }
}

impl ResourceManifest {
    pub fn new() -> Self { Self { version: 1, entries: Vec::new() } }

    pub fn load(path: &Path) -> Result<Self, String> {
        if !path.exists() { return Ok(Self::new()); }
        let text = fs::read_to_string(path)
            .map_err(|e| format!("读取资源清单失败 {}: {}", path.display(), e))?;
        serde_json::from_str(&text)
            .map_err(|e| format!("解析资源清单失败 {}: {}", path.display(), e))
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("序列化资源清单失败: {}", e))?;
        atomic_write(path, json.as_bytes())
    }

    pub fn get(&self, id: &str) -> Option<&ResourceRecord> {
        self.entries.iter().find(|r| r.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut ResourceRecord> {
        self.entries.iter_mut().find(|r| r.id == id)
    }

    pub fn upsert(&mut self, record: ResourceRecord) {
        if let Some(existing) = self.get_mut(&record.id) {
            *existing = record;
        } else {
            self.entries.push(record);
        }
    }

    /// 新版本可下载项不应覆盖已安装状态的校验信息
    pub fn upsert_available(&mut self, record: ResourceRecord) {
        match self.get_mut(&record.id) {
            Some(existing) if existing.state == ResourceState::Available => *existing = record,
            Some(_) => {}
            None => self.entries.push(record),
        }
    }
}

pub struct ResourceManager {
    pub dir: PathBuf,
    pub manifest_path: PathBuf,
    pub manifest: ResourceManifest,
}

impl ResourceManager {
    pub fn new(dir: PathBuf) -> Self {
        let manifest_path = dir.join(MANIFEST_NAME);
        Self { dir, manifest_path, manifest: ResourceManifest::new() }
    }

    pub fn load(dir: PathBuf) -> Result<Self, String> {
        let manifest_path = dir.join(MANIFEST_NAME);
        let manifest = ResourceManifest::load(&manifest_path)?;
        Ok(Self { dir, manifest_path, manifest })
    }

    pub fn save(&self) -> Result<(), String> { self.manifest.save(&self.manifest_path) }

    pub fn get(&self, id: &str) -> Option<&ResourceRecord> { self.manifest.get(id) }

    pub fn list(&self) -> &[ResourceRecord] { &self.manifest.entries }

    /// 把官方下载索引转换成 Available 记录；官方索引不提供校验和，size 为近似值
    pub fn available_from_download_items(items: &[DownloadItem]) -> Vec<ResourceRecord> {
        items.iter().map(|item| ResourceRecord {
            id: item.name.clone(),
            kind: ResourceKind::from_download_kind(&item.kind),
            region: item.country(),
            version: item.date.clone(),
            size: (item.size_mb * 1024.0 * 1024.0).round().max(0.0) as u64,
            checksum: String::new(),
            file_name: item.name.clone(),
            state: ResourceState::Available,
            source_url: item.download_url(),
        }).collect()
    }

    pub fn upsert_available_items(&mut self, items: &[DownloadItem]) {
        for record in Self::available_from_download_items(items) {
            self.manifest.upsert_available(record);
        }
    }

    /// 扫描本地已安装资源（根目录 + srtm/roads/nautical），补齐随包资源登记
    pub fn scan_installed(&mut self) -> Result<usize, String> {
        fs::create_dir_all(&self.dir)
            .map_err(|e| format!("创建资源目录失败: {}", e))?;
        let mut candidates = Vec::new();
        for sub in ["", "srtm", "roads", "nautical"] {
            let dir = if sub.is_empty() { self.dir.clone() } else { self.dir.join(sub) };
            if let Ok(rd) = fs::read_dir(&dir) {
                for entry in rd.flatten() {
                    if entry.path().is_file() { candidates.push(entry.path()); }
                }
            }
        }
        let mut added = 0;
        for path in candidates {
            let name = match path.file_name().and_then(|s| s.to_str()) {
                Some(n) => n,
                None => continue,
            };
            if name == MANIFEST_NAME || name.ends_with(".part")
                || name == "map.installed" || name.starts_with('.') {
                continue;
            }
            let kind = ResourceKind::from_file_name(name);
            if kind == ResourceKind::Other { continue; }
            let file_name = path.strip_prefix(&self.dir)
                .unwrap_or(&path)
                .to_string_lossy().replace('\\', "/");
            let size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            let checksum = Self::checksum_file(&path).unwrap_or_default();
            let record = ResourceRecord {
                id: file_name.clone(),
                kind,
                region: name.split('_').next().unwrap_or("").to_string(),
                version: String::new(),
                size,
                checksum,
                file_name,
                state: ResourceState::Installed,
                source_url: String::new(),
            };
            match self.manifest.get_mut(&record.id) {
                Some(existing) => {
                    existing.state = ResourceState::Installed;
                    existing.size = record.size;
                    existing.checksum = record.checksum;
                }
                None => { self.manifest.entries.push(record); added += 1; }
            }
        }
        self.save()?;
        Ok(added)
    }

    /// 注册一个随包文件；已存在则刷新校验信息
    pub fn register_bundled(&mut self, file_name: &str, kind: ResourceKind) -> Result<(), String> {
        let path = self.dir.join(file_name);
        let size = fs::metadata(&path)
            .map_err(|e| format!("随包资源不存在 {}: {}", path.display(), e))?.len();
        let checksum = Self::checksum_file(&path)?;
        self.manifest.upsert(ResourceRecord {
            id: file_name.to_string(),
            kind,
            region: String::new(),
            version: String::new(),
            size,
            checksum,
            file_name: file_name.to_string(),
            state: ResourceState::Installed,
            source_url: String::new(),
        });
        self.save()
    }

    pub fn mark_downloading(&mut self, id: &str) -> Result<(), String> {
        let rec = self.manifest.get_mut(id)
            .ok_or_else(|| format!("资源未登记: {}", id))?;
        rec.state = ResourceState::Downloading;
        self.save()
    }

    pub fn mark_corrupt(&mut self, id: &str) -> Result<(), String> {
        let rec = self.manifest.get_mut(id)
            .ok_or_else(|| format!("资源未登记: {}", id))?;
        rec.state = ResourceState::Corrupt;
        self.save()
    }

    /// 校验临时文件并原子安装到资源目录；重复安装幂等
    pub fn install_downloaded(&mut self, id: &str, temp: &Path) -> Result<(), String> {
        let record = self.manifest.get(id)
            .cloned()
            .ok_or_else(|| format!("资源未登记: {}", id))?;
        fs::create_dir_all(&self.dir)
            .map_err(|e| format!("创建资源目录失败: {}", e))?;
        if let Err(e) = Self::verify_file(temp, record.size, &record.checksum) {
            let _ = self.mark_corrupt(id);
            return Err(e);
        }
        let target = record.file_path(&self.dir);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("创建安装目录失败: {}", e))?;
        }
        if target.exists() {
            if target.is_dir() {
                return Err(format!("安装目标已是目录: {}", target.display()));
            }
            fs::remove_file(&target)
                .map_err(|e| format!("替换已安装资源失败: {}", e))?;
        }
        fs::rename(temp, &target)
            .map_err(|e| format!("安装资源失败: {}", e))?;
        let installed = ResourceRecord {
            state: ResourceState::Installed,
            ..record
        };
        self.manifest.upsert(installed);
        self.save()
    }

    /// 卸载只删除注册记录指向的文件，状态保留为 Removed 便于审计
    pub fn remove(&mut self, id: &str) -> Result<(), String> {
        let record = self.manifest.get(id)
            .cloned()
            .ok_or_else(|| format!("资源未登记: {}", id))?;
        let path = record.file_path(&self.dir);
        if path.is_file() {
            fs::remove_file(&path)
                .map_err(|e| format!("删除资源失败 {}: {}", path.display(), e))?;
        }
        let removed = ResourceRecord {
            state: ResourceState::Removed,
            ..record
        };
        self.manifest.upsert(removed);
        self.save()
    }

    pub fn verify_file(path: &Path, expected_size: u64, expected_checksum: &str) -> Result<(), String> {
        if !path.is_file() {
            return Err(format!("待校验文件不存在: {}", path.display()));
        }
        if expected_size > 0 {
            let actual = fs::metadata(path).map(|m| m.len())
                .map_err(|e| format!("读取文件大小失败: {}", e))?;
            if actual != expected_size {
                return Err(format!("文件大小不符: 期望 {}，实际 {}", expected_size, actual));
            }
        }
        if !expected_checksum.is_empty() {
            let actual = Self::checksum_file(path)?;
            if !actual.eq_ignore_ascii_case(expected_checksum) {
                return Err(format!("校验和不符: 期望 {}，实际 {}", expected_checksum, actual));
            }
        }
        Ok(())
    }

    pub fn checksum_file(path: &Path) -> Result<String, String> {
        let mut file = File::open(path)
            .map_err(|e| format!("读取文件失败 {}: {}", path.display(), e))?;
        let table = crc32_table();
        let mut crc = 0xFFFF_FFFFu32;
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = file.read(&mut buf)
                .map_err(|e| format!("校验读取失败: {}", e))?;
            if n == 0 { break; }
            for &byte in &buf[..n] {
                crc = table[(crc as u8 ^ byte) as usize] ^ (crc >> 8);
            }
        }
        Ok(format!("{:08x}", !crc))
    }
}

/// 计算字节序列的 CRC32（用于测试与随包清单生成）
pub fn checksum_bytes(bytes: &[u8]) -> String {
    let table = crc32_table();
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in bytes {
        crc = table[(crc as u8 ^ byte) as usize] ^ (crc >> 8);
    }
    format!("{:08x}", !crc)
}

fn crc32_table() -> &'static [u32; 256] {
    static TABLE: OnceLock<[u32; 256]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = [0u32; 256];
        for i in 0..256usize {
            let mut value = i as u32;
            for _ in 0..8 {
                value = if value & 1 != 0 {
                    0xEDB8_8320 ^ (value >> 1)
                } else {
                    value >> 1
                };
            }
            table[i] = value;
        }
        table
    })
}

fn atomic_write(path: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("创建目录失败 {}: {}", parent.display(), e))?;
        }
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, data)
        .map_err(|e| format!("写入临时文件失败: {}", e))?;
    match fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(_) if path.exists() => {
            fs::remove_file(path)
                .map_err(|e| format!("替换旧清单失败: {}", e))?;
            fs::rename(&tmp, path)
                .map_err(|e| format!("安装新清单失败: {}", e))
        }
        Err(e) => Err(format!("保存清单失败: {}", e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ferrisnav-res-{}-{}", std::process::id(), name));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn record(id: &str, kind: ResourceKind, state: ResourceState, bytes: &[u8]) -> ResourceRecord {
        ResourceRecord {
            id: id.to_string(),
            kind,
            region: "Test".into(),
            version: "2026-12-07".into(),
            size: bytes.len() as u64,
            checksum: checksum_bytes(bytes),
            file_name: id.to_string(),
            state,
            source_url: String::new(),
        }
    }

    #[test]
    fn manifest_roundtrip() {
        let dir = temp_dir("manifest");
        let mut mgr = ResourceManager::new(dir.clone());
        mgr.manifest.upsert(record("default.render.xml", ResourceKind::Render,
                                  ResourceState::Installed, b"<render/>"));

        mgr.save().unwrap();
        let loaded = ResourceManager::load(dir.clone()).unwrap();
        assert_eq!(loaded.manifest, mgr.manifest);
        assert_eq!(loaded.get("default.render.xml").unwrap().kind, ResourceKind::Render);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn crc32_detects_corruption() {
        let dir = temp_dir("checksum");
        let a = dir.join("a.bin");
        let b = dir.join("b.bin");
        fs::write(&a, b"hello").unwrap();
        fs::write(&b, b"world").unwrap();
        let ca = ResourceManager::checksum_file(&a).unwrap();
        let cb = ResourceManager::checksum_file(&b).unwrap();
        assert_eq!(ca.len(), 8);
        assert_ne!(ca, cb);
        assert_eq!(ca, checksum_bytes(b"hello"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_downloaded_is_idempotent() {
        let dir = temp_dir("install");
        let tmp = dir.join("Test.obf.part");
        fs::write(&tmp, b"obfdata").unwrap();
        let checksum = ResourceManager::checksum_file(&tmp).unwrap();
        let mut mgr = ResourceManager::new(dir.clone());
        mgr.manifest.upsert(ResourceRecord {
            id: "Test.obf".into(),
            kind: ResourceKind::Map,
            region: "Test".into(),
            version: "2026-12-07".into(),
            size: 7,
            checksum,
            file_name: "Test.obf".into(),
            state: ResourceState::Available,
            source_url: "https://example.test/Test.obf".into(),
        });

        mgr.install_downloaded("Test.obf", &tmp).unwrap();
        assert!(dir.join("Test.obf").is_file());
        assert!(!tmp.exists());
        assert_eq!(mgr.get("Test.obf").unwrap().state, ResourceState::Installed);

        let tmp2 = dir.join("Test.obf.part2");
        fs::write(&tmp2, b"obfdata").unwrap();
        mgr.install_downloaded("Test.obf", &tmp2).unwrap();
        assert_eq!(fs::read(dir.join("Test.obf")).unwrap(), b"obfdata");
        assert_eq!(mgr.list().len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn checksum_mismatch_marks_corrupt_without_installing() {
        let dir = temp_dir("bad");
        let tmp = dir.join("bad.part");
        fs::write(&tmp, b"bad").unwrap();
        let mut mgr = ResourceManager::new(dir.clone());
        mgr.manifest.upsert(ResourceRecord {
            id: "Bad.obf".into(),
            kind: ResourceKind::Map,
            region: String::new(),
            version: String::new(),
            size: 3,
            checksum: "deadbeef".into(),
            file_name: "Bad.obf".into(),
            state: ResourceState::Downloading,
            source_url: String::new(),
        });

        let err = mgr.install_downloaded("Bad.obf", &tmp).unwrap_err();
        assert!(err.contains("校验"), "错误信息: {}", err);
        assert_eq!(mgr.get("Bad.obf").unwrap().state, ResourceState::Corrupt);
        assert!(tmp.is_file());
        assert!(!dir.join("Bad.obf").exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn remove_deletes_only_registered_file() {
        let dir = temp_dir("remove");
        fs::write(dir.join("registered.obf"), b"a").unwrap();
        fs::write(dir.join("unrelated.txt"), b"b").unwrap();
        let mut mgr = ResourceManager::new(dir.clone());
        mgr.manifest.upsert(record("registered.obf", ResourceKind::Map,
                                   ResourceState::Installed, b"a"));

        mgr.remove("registered.obf").unwrap();
        assert!(!dir.join("registered.obf").exists());
        assert!(dir.join("unrelated.txt").is_file());
        assert_eq!(mgr.get("registered.obf").unwrap().state, ResourceState::Removed);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_installed_classifies_official_names() {
        let dir = temp_dir("scan");
        fs::write(dir.join("Macao_asia.obf"), b"map").unwrap();
        fs::create_dir_all(dir.join("srtm")).unwrap();
        fs::write(dir.join("srtm/Macao_asia.srtm.obf"), b"srtm").unwrap();
        fs::write(dir.join("regions.ocbf"), b"regions").unwrap();
        fs::write(dir.join("default.render.xml"), b"<render/>").unwrap();
        fs::write(dir.join("notes.txt"), b"skip").unwrap();

        let mut mgr = ResourceManager::new(dir.clone());
        let added = mgr.scan_installed().unwrap();
        assert_eq!(added, 4);
        assert_eq!(mgr.get("Macao_asia.obf").unwrap().kind, ResourceKind::Map);
        assert_eq!(mgr.get("srtm/Macao_asia.srtm.obf").unwrap().kind, ResourceKind::Srtm);
        assert_eq!(mgr.get("regions.ocbf").unwrap().kind, ResourceKind::Regions);
        assert_eq!(mgr.get("default.render.xml").unwrap().kind, ResourceKind::Render);
        assert!(mgr.get("notes.txt").is_none());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn available_items_come_from_official_index() {
        let xml = r##"<?xml version="1.0"?><index>
          <region name="China_beijing_asia.obf.zip" size="10485760" date="2026-11-20" description="北京" type="map"/>
          <region name="World_hillshade" size="2097152" date="2026-10-01" description="地形" type="hillshade"/>
        </index>"##;
        let items = crate::data::downloader::parse_index_xml(xml).unwrap();
        let records = ResourceManager::available_from_download_items(&items);
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].kind, ResourceKind::Map);
        assert_eq!(records[0].region, "China_beijing");
        assert_eq!(records[0].state, ResourceState::Available);
        assert_eq!(records[1].kind, ResourceKind::Hillshade);
        assert!(records[1].source_url.contains("hillshade=yes"));
    }
}
