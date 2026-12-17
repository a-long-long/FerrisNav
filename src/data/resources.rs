// 官方资源管理器（P0 #2 第一步）：
// 统一登记「随包资源 + 在线下载资源」，提供状态机、完整性校验、原子安装与卸载。
// 本模块不依赖 GUI / 网络线程，PC 与 Android 共用；下载仍由 data::downloader 完成。
//
// P0 #5 增量更新：detect_updates() 拉取官方 get_indexes.php，对比本地已安装记录的
// 版本日期 / 大小 / 校验和，将有更新的资源状态从 Installed 转成 Updating，再复用
// mark_downloading → install_downloaded / adopt_installed 完成替换安装。

use crate::data::downloader::{parse_index_xml, DownloadItem, INDEX_URL};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const MANIFEST_NAME: &str = "resources.json";

/// 远程索引拉取超时（秒）：短超时避免后台线程卡 UI
const REMOTE_INDEX_TIMEOUT_SECS: u64 = 15;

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
    Font,
    Icon,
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
            Self::Font => "font",
            Self::Icon => "icon",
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
            "font" => Self::Font,
            "icon" => Self::Icon,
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
    /// 命名约定（对齐 IndexConstants.java）：
    ///   <Region>_wiki.obf       → Wiki 离线百科
    ///   <Region>_travel.obf     → Travel 旅游指南
    ///   <Region>_srtm.obf       → SRTM 海拔（旧版 depth）
    ///   <Region>_hillshade.obf / _hillshade.zip → 山体阴影
    ///   <Region>_slope.obf / _slope.zip           → 坡度
    ///   <Region>_roads.obf      → 路由路网
    ///   <Region>.obf            → 通用地图
    pub fn from_file_name(name: &str) -> Self {
        let lower = name.to_ascii_lowercase();
        if lower.contains("_wiki") && (lower.ends_with(".obf") || lower.ends_with(".zip")) {
            return Self::Wiki;
        }
        if lower.contains("_travel") && (lower.ends_with(".obf") || lower.ends_with(".zip")) {
            return Self::Travel;
        }
        if lower.ends_with(".srtm.obf") || lower.contains("_srtm") {
            return Self::Srtm;
        }
        if lower.ends_with(".road.obf") || lower.contains("_roads") {
            return Self::Road;
        }
        if lower.contains("hillshade") {
            return Self::Hillshade;
        }
        if lower.contains("slope") {
            return Self::Slope;
        }
        if lower.ends_with(".basemap.obf") || lower.contains("basemap") { return Self::Basemap; }
        if lower.ends_with(".obf") { return Self::Map; }
        if lower.ends_with(".ocbf") { return Self::Regions; }
        if lower.contains("render") && lower.ends_with(".xml") { return Self::Render; }
        if lower.contains("routing") && lower.ends_with(".xml") { return Self::Routing; }
        if lower.contains("poi_types") && lower.ends_with(".xml") { return Self::Poi; }
        if lower.ends_with(".wav") || lower.ends_with(".ogg") { return Self::Voice; }
        if lower.ends_with(".ttf") || lower.ends_with(".otf") { return Self::Font; }
        if lower.ends_with(".svg") { return Self::Icon; }
        Self::Other
    }
}

/// 随包资源清单项：官方资源路径相对 res/ 根目录
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BundledFile {
    pub path: &'static str,
    pub kind: ResourceKind,
    pub required: bool,
}

/// 随包资源集合：图标等数量大、命名有规律的资源按目录登记
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BundledSet {
    pub dir: &'static str,
    pub kind: ResourceKind,
    pub extensions: &'static [&'static str],
    pub required_min: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BundledReport {
    pub registered: usize,
    pub missing_required: Vec<String>,
}

/// 最小随包资源：世界底图 + 基础官方资源；其余区域/扩展包一律 App 内下载。
/// 注意：World_basemap.obf 是官方世界底图，当前仓库尚未放入 res/world/，
/// 登记时会作为缺失必需项报出，不静默跳过。
pub fn minimal_bundled_files() -> &'static [BundledFile] {
    &[
        BundledFile { path: "world/World_basemap.obf", kind: ResourceKind::Basemap, required: true },
        BundledFile { path: "ATTRIBUTION.md", kind: ResourceKind::Other, required: true },
        BundledFile { path: "regions.ocbf", kind: ResourceKind::Regions, required: true },
        BundledFile { path: "styles/net/osmand/render/default.render.xml", kind: ResourceKind::Render, required: true },
        BundledFile { path: "xml/rendering_types.xml", kind: ResourceKind::Render, required: true },
        BundledFile { path: "routing/routing.xml", kind: ResourceKind::Routing, required: true },
        BundledFile { path: "poi/poi_types.xml", kind: ResourceKind::Poi, required: true },
        BundledFile { path: "fonts/Roboto-Regular.ttf", kind: ResourceKind::Font, required: true },
        BundledFile { path: "fonts/DroidSansFallback.ttf", kind: ResourceKind::Font, required: true },
    ]
}

pub fn minimal_bundled_sets() -> &'static [BundledSet] {
    &[
        BundledSet { dir: "icons/ui", kind: ResourceKind::Icon, extensions: &["svg"], required_min: 30 },
        BundledSet { dir: "icons/svg", kind: ResourceKind::Icon, extensions: &["svg"], required_min: 5000 },
    ]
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

/// 资源来源：随包资源在 bundle_dir，下载/本地资源在资源根目录
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ResourceOrigin {
    Bundled,
    Download,
    Local,
}

impl Default for ResourceOrigin {
    fn default() -> Self { Self::Local }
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
    /// 相对来源根目录的路径，便于整体搬迁
    pub file_name: String,
    #[serde(default)]
    pub origin: ResourceOrigin,
    pub state: ResourceState,
    /// 官方下载 URL；随包资源为空
    pub source_url: String,
}

impl ResourceRecord {
    pub fn file_path(&self, dir: &Path) -> PathBuf { dir.join(&self.file_name) }
}

/// P2 资源增量更新规划条目
#[derive(Clone, Debug, PartialEq)]
pub struct IncrementalPlan {
    pub id: String,
    pub new_version: String,
    /// 约定的 diff URL（服务器不一定有，需要 HEAD 探测）
    pub diff_url: String,
    /// 全量下载 URL（diff 不存在时回退）
    pub full_url: String,
}

/// 由全量 URL 派生 diff URL。
/// OsmAnd 服务器约定：把 `file=<name>.obf.zip` 改成 `file=<name>.<old>.diff.<new>.obf.zip`。
/// 这里我们没有 old_version（detect_updates 后 rec.version 已是 new），所以构造出的是占位 URL，
/// 由调用方决定是否真的探测；本函数只保证输出仍是合法的 URL（不是 panic）。
fn derive_diff_url(full_url: &str, new_version: &str) -> String {
    // 找不到 file= 参数时原样返回
    let Some(pos) = full_url.find("file=") else { return full_url.to_string() };
    let after = &full_url[pos + 5..];
    // file 参数值到下一个 & 或结尾
    let end = after.find('&').unwrap_or(after.len());
    let file_value = &after[..end];
    // 在 .obf / .zip 之前插入 .diff.<new>
    // 例如: China+East.obf.zip → China+East.diff.2026-12-07.obf.zip
    let insert_at = file_value.find(".obf").unwrap_or(file_value.len());
    let new_file_value = format!(
        "{}.diff.{}{}",
        &file_value[..insert_at],
        new_version,
        &file_value[insert_at..]
    );
    format!(
        "{}file={}{}",
        &full_url[..pos],
        new_file_value,
        &after[end..]
    )
}

/// P0-7：待更新目标（与已安装记录的 version/size/checksum 隔离）。
/// detect_updates 把目标版本/地址写到这里，而不是直接覆盖已安装记录；
/// 只有下载安装成功后才提交到 ResourceRecord，失败回滚不会把旧文件标成新版本。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PendingUpdate {
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub source_url: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResourceManifest {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub entries: Vec<ResourceRecord>,
    #[serde(default)]
    pub pending_updates: std::collections::HashMap<String, PendingUpdate>,
}

impl Default for ResourceManifest {
    fn default() -> Self { Self::new() }
}

impl ResourceManifest {
    pub fn new() -> Self {
        Self { version: 1, entries: Vec::new(), pending_updates: std::collections::HashMap::new() }
    }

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
    pub bundle_dir: Option<PathBuf>,
    pub manifest_path: PathBuf,
    pub manifest: ResourceManifest,
}

impl ResourceManager {
    pub fn new(dir: PathBuf) -> Self {
        let manifest_path = dir.join(MANIFEST_NAME);
        Self { dir, bundle_dir: None, manifest_path, manifest: ResourceManifest::new() }
    }

    pub fn with_bundle_dir(mut self, bundle_dir: PathBuf) -> Self {
        self.bundle_dir = Some(bundle_dir);
        self
    }

    pub fn load(dir: PathBuf) -> Result<Self, String> {
        let manifest_path = dir.join(MANIFEST_NAME);
        let manifest = ResourceManifest::load(&manifest_path)?;
        Ok(Self { dir, bundle_dir: None, manifest_path, manifest })
    }

    pub fn save(&self) -> Result<(), String> { self.manifest.save(&self.manifest_path) }

    pub fn get(&self, id: &str) -> Option<&ResourceRecord> { self.manifest.get(id) }

    pub fn list(&self) -> &[ResourceRecord] { &self.manifest.entries }

    /// 按资源来源解析实际路径：随包资源在 bundle_dir，其余在资源根目录
    pub fn record_path(&self, record: &ResourceRecord) -> PathBuf {
        if record.origin == ResourceOrigin::Bundled {
            if let Some(root) = &self.bundle_dir {
                return root.join(&record.file_name);
            }
        }
        self.dir.join(&record.file_name)
    }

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
            origin: ResourceOrigin::Download,
            state: ResourceState::Available,
            source_url: item.download_url(),
        }).collect()
    }

    pub fn upsert_available_items(&mut self, items: &[DownloadItem]) {
        for record in Self::available_from_download_items(items) {
            self.manifest.upsert_available(record);
        }
    }

    /// 扫描本地已安装资源（根目录 + 各类型子目录），补齐随包资源登记
    /// 子目录约定（对齐 IndexConstants.java）：
    ///   srtm/    海拔 DEM（旧称 depth）
    ///   roads/   路由路网
    ///   wiki/    离线百科
    ///   travel/  旅游指南
    ///   hillshade/ 山体阴影栅格
    ///   slope/   坡度栅格
    ///   nautical/ 海图
    pub fn scan_installed(&mut self) -> Result<usize, String> {
        fs::create_dir_all(&self.dir)
            .map_err(|e| format!("创建资源目录失败: {}", e))?;
        let mut candidates = Vec::new();
        for sub in ["", "srtm", "roads", "wiki", "travel", "hillshade", "slope", "nautical"] {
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
                origin: ResourceOrigin::Local,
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

    fn register_bundled_unsaved(
        &mut self,
        source_root: &Path,
        file_name: &str,
        kind: ResourceKind,
    ) -> Result<(), String> {
        let path = source_root.join(file_name);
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
            origin: ResourceOrigin::Bundled,
            state: ResourceState::Installed,
            source_url: String::new(),
        });
        Ok(())
    }

    /// 注册资源目录下的随包文件；已存在则刷新校验信息
    pub fn register_bundled(&mut self, file_name: &str, kind: ResourceKind) -> Result<(), String> {
        let root = self.dir.clone();
        self.register_bundled_unsaved(&root, file_name, kind)?;
        self.save()
    }

    /// 注册仓库/安装包中的随包文件，清单里仍记录相对资源根目录的路径
    pub fn register_bundled_from(
        &mut self,
        source_root: &Path,
        file_name: &str,
        kind: ResourceKind,
    ) -> Result<(), String> {
        self.register_bundled_unsaved(source_root, file_name, kind)?;
        self.save()
    }

    /// 按最小随包清单登记官方资源；缺失的必需项显式返回，不静默跳过
    pub fn register_minimal_bundled(&mut self, source_root: &Path) -> Result<BundledReport, String> {
        let mut report = BundledReport::default();
        for item in minimal_bundled_files() {
            if !source_root.join(item.path).is_file() {
                if item.required { report.missing_required.push(item.path.to_string()); }
                continue;
            }
            self.register_bundled_unsaved(source_root, item.path, item.kind)?;
            report.registered += 1;
        }
        for set in minimal_bundled_sets() {
            let dir = source_root.join(set.dir);
            let mut count = 0usize;
            if let Ok(rd) = fs::read_dir(&dir) {
                for entry in rd.flatten() {
                    let path = entry.path();
                    if !path.is_file() { continue; }
                    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
                    if !set.extensions.iter().any(|e| e.eq_ignore_ascii_case(ext)) { continue; }
                    let name = match path.file_name().and_then(|s| s.to_str()) {
                        Some(n) => n,
                        None => continue,
                    };
                    let rel = format!("{}/{}", set.dir, name);
                    self.register_bundled_unsaved(source_root, &rel, set.kind)?;
                    count += 1;
                    report.registered += 1;
                }
            }
            if count < set.required_min {
                report.missing_required.push(
                    format!("{} ({} < {})", set.dir, count, set.required_min));
            }
        }
        self.save()?;
        Ok(report)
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
        // P0-7：待更新资源的新文件不能用旧记录的 size/checksum 校验（二者属于旧文件）。
        let pending = self.manifest.pending_updates.get(id).cloned();
        if pending.is_none() {
            if let Err(e) = Self::verify_file(temp, record.size, &record.checksum) {
                let _ = self.mark_corrupt(id);
                return Err(e);
            }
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
        let mut installed = ResourceRecord {
            state: ResourceState::Installed,
            ..record
        };
        if let Some(p) = pending {
            // P0-7：安装成功才提交待更新目标版本，并按实际文件刷新 size/checksum。
            installed.version = p.version;
            if !p.source_url.is_empty() { installed.source_url = p.source_url; }
            installed.size = fs::metadata(&target).map(|m| m.len()).unwrap_or(installed.size);
            installed.checksum = Self::checksum_file(&target).unwrap_or_default();
            self.manifest.pending_updates.remove(id);
        }
        self.manifest.upsert(installed);
        self.save()
    }

    /// 登记下载器已完成安装的文件（DownloadManager 负责 .part → 最终路径 / zip 解压）。
    /// .zip 下载项以解压后的 .obf 为登记目标；校验失败标 Corrupt。
    pub fn adopt_installed(&mut self, id: &str, path: &Path) -> Result<(), String> {
        let existing = self.manifest.get(id).cloned();
        let target = if path.is_file() {
            path.to_path_buf()
        } else {
            let file_name = existing.as_ref().map(|r| r.file_name.as_str()).unwrap_or(id);
            let installed_name = file_name.strip_suffix(".zip").unwrap_or(file_name);
            self.dir.join(installed_name)
        };
        if !target.is_file() {
            let _ = self.mark_corrupt(id);
            return Err(format!("已下载文件不存在: {}", target.display()));
        }
        let size = fs::metadata(&target).map_err(|e| e.to_string())?.len();
        let checksum = Self::checksum_file(&target)?;
        // P0-7：待更新资源的新文件与旧记录的 size/checksum 天然不同，跳过旧值校验。
        let pending = self.manifest.pending_updates.get(id).cloned();
        if pending.is_none() {
            if let Some(rec) = existing.as_ref() {
                if rec.size > 0 && rec.size != size {
                    let _ = self.mark_corrupt(id);
                    return Err(format!("已下载文件大小不符: 期望 {}，实际 {}", rec.size, size));
                }
                if !rec.checksum.is_empty() && !checksum.eq_ignore_ascii_case(&rec.checksum) {
                    let _ = self.mark_corrupt(id);
                    return Err(format!("已下载文件校验和不符: {} / {}", rec.checksum, checksum));
                }
            }
        }
        let file_name = target.strip_prefix(&self.dir)
            .unwrap_or(&target)
            .to_string_lossy().replace('\\', "/");
        let kind = ResourceKind::from_file_name(&file_name);
        let prior = existing.as_ref();
        let (version, source_url) = match pending.as_ref() {
            Some(p) => (
                p.version.clone(),
                if p.source_url.is_empty() {
                    prior.map(|r| r.source_url.clone()).unwrap_or_default()
                } else { p.source_url.clone() },
            ),
            None => (
                prior.map(|r| r.version.clone()).unwrap_or_default(),
                prior.map(|r| r.source_url.clone()).unwrap_or_default(),
            ),
        };
        let record = ResourceRecord {
            id: id.to_string(),
            kind: if kind == ResourceKind::Other {
                prior.map(|r| r.kind).unwrap_or(ResourceKind::Map)
            } else { kind },
            region: prior.map(|r| r.region.clone()).unwrap_or_default(),
            version,
            size,
            checksum,
            file_name,
            origin: ResourceOrigin::Download,
            state: ResourceState::Installed,
            source_url,
        };
        if pending.is_some() {
            self.manifest.pending_updates.remove(id);
        }
        self.manifest.upsert(record);
        self.save()
    }

    /// P0-7：下载 Done 事件的统一落账入口。
    /// - 待更新资源：提交 pending 目标版本，按实际安装文件刷新 size/checksum；
    /// - 其它资源：沿用 scan_installed 补齐/刷新登记。
    pub fn complete_download(&mut self, id: &str, path: &Path) -> Result<(), String> {
        if let Some(p) = self.manifest.pending_updates.remove(id) {
            let target = if path.is_file() {
                path.to_path_buf()
            } else {
                let file_name = self.manifest.get(id)
                    .map(|r| r.file_name.clone())
                    .unwrap_or_else(|| id.to_string());
                let installed_name = file_name.strip_suffix(".zip").unwrap_or(&file_name);
                self.dir.join(installed_name)
            };
            if target.is_file() {
                let size = fs::metadata(&target).map(|m| m.len()).unwrap_or(0);
                let checksum = Self::checksum_file(&target).unwrap_or_default();
                let rel = target.strip_prefix(&self.dir)
                    .unwrap_or(&target)
                    .to_string_lossy().replace('\\', "/");
                if let Some(rec) = self.manifest.get_mut(id) {
                    rec.version = p.version;
                    if !p.source_url.is_empty() { rec.source_url = p.source_url; }
                    rec.size = size;
                    rec.checksum = checksum;
                    if rec.file_name.ends_with(".zip") {
                        rec.file_name = rel;
                    }
                    rec.state = ResourceState::Installed;
                }
            } else {
                // 文件未落盘：不提交目标版本，恢复为已安装（旧文件仍有效）。
                if let Some(rec) = self.manifest.get_mut(id) {
                    if rec.state == ResourceState::Updating || rec.state == ResourceState::Downloading {
                        rec.state = ResourceState::Installed;
                    }
                }
            }
            self.save()?;
        }
        self.scan_installed()?;
        Ok(())
    }

    /// P0-7：更新下载失败/取消时回滚：丢弃待更新目标，记录恢复为已安装（旧版本仍有效）。
    pub fn abort_update(&mut self, id: &str) -> Result<(), String> {
        if self.manifest.pending_updates.remove(id).is_none() {
            return Ok(());
        }
        if let Some(rec) = self.manifest.get_mut(id) {
            if rec.state == ResourceState::Updating || rec.state == ResourceState::Downloading {
                rec.state = ResourceState::Installed;
            }
        }
        self.save()
    }

    /// 拉取官方在线索引（get_indexes.php），返回 DownloadItem 列表。
    /// 网络失败时返回 Err；调用方应在后台线程执行，避免阻塞 UI。
    pub fn fetch_remote_index() -> Result<Vec<DownloadItem>, String> {
        let resp = ureq::get(INDEX_URL)
            .timeout(std::time::Duration::from_secs(REMOTE_INDEX_TIMEOUT_SECS))
            .call()
            .map_err(|e| format!("拉取在线索引失败: {}", e))?;
        let body = resp.into_string()
            .map_err(|e| format!("读取索引响应失败: {}", e))?;
        parse_index_xml(&body)
    }

    /// 根据远程索引检测已安装资源的更新；将有更新的 Installed 记录状态转为 Updating。
    /// 返回本次标记为「待更新」的资源 id 列表。
    ///
    /// 对比规则（任一命中即认为有更新）：
    /// - 版本日期不同（双方都有非空 version）
    /// - 文件大小不同（双方都有非零 size）
    /// - 校验和不同（双方都有非空 checksum）
    /// - 本地记录无版本但远程有版本（老数据补齐）
    pub fn detect_updates(&mut self, remote_items: &[DownloadItem]) -> Result<Vec<String>, String> {
        // 建立远程索引查找表：key 可能是「原名」或「去掉 .zip 后的名字」
        let mut remote_map: std::collections::HashMap<String, &DownloadItem> = std::collections::HashMap::new();
        for item in remote_items {
            remote_map.insert(item.name.clone(), item);
            if let Some(stripped) = item.name.strip_suffix(".zip") {
                remote_map.insert(stripped.to_string(), item);
            }
        }

        let mut updated: Vec<String> = Vec::new();
        let mut touched: Vec<(String, String, u64, String)> = Vec::new();
        // (id, new_version, new_size, new_source_url)

        for rec in &self.manifest.entries {
            // 只检查已安装的非随包资源
            if rec.state != ResourceState::Installed { continue; }
            if rec.origin == ResourceOrigin::Bundled { continue; }
            let Some(remote) = remote_map.get(&rec.file_name).copied() else { continue };

            let remote_size = (remote.size_mb * 1024.0 * 1024.0).round().max(0.0) as u64;
            // 版本日期是权威信号：官方索引按发布日期区分版本。
            // 远程 size 是 MB 级近似值，只在双方都缺日期时作辅助判断。
            let needs_update = if !rec.version.is_empty() && !remote.date.is_empty() {
                // 双方都有日期：日期不同才更新
                rec.version != remote.date
            } else if rec.version.is_empty() && !remote.date.is_empty() {
                // 本地老数据无日期、远程有日期 → 需要更新（补齐版本信息）
                true
            } else if !rec.version.is_empty() && remote.date.is_empty() {
                // 本地有日期、远程无日期 → 无法判断，保守不更新
                false
            } else {
                // 双方都无日期：用大小差异作辅助信号
                rec.size > 0 && remote_size > 0 && rec.size != remote_size
            };

            if needs_update {
                touched.push((
                    rec.id.clone(),
                    remote.date.clone(),
                    remote_size,
                    remote.download_url(),
                ));
            }
        }

        for (id, new_version, new_size, new_url) in &touched {
            // P0-7：不得在安装成功前改写已安装记录的 version/size/source_url——
            // 否则更新失败会把磁盘上的旧文件标成新版本，旧 checksum/size 还会误拒新文件。
            // 目标元数据写入 pending_updates，成功由 complete_download/adopt_installed 提交，
            // 失败由 abort_update 丢弃。
            self.manifest.pending_updates.insert(id.clone(), PendingUpdate {
                version: new_version.clone(),
                source_url: new_url.clone(),
                size: *new_size,
            });
            if let Some(rec) = self.manifest.get_mut(id) {
                rec.state = ResourceState::Updating;
                updated.push(id.clone());
            } else {
                self.manifest.pending_updates.remove(id);
            }
        }
        if !updated.is_empty() { self.save()?; }
        Ok(updated)
    }

    /// P2 资源增量更新规划：对每个待更新资源，构造增量补丁 URL。
    /// OsmAnd 服务器约定：`<base>/<name>.<old_ver>.diff.<new_ver>.obf.zip`。
    /// 返回 (id, old_version, new_version, diff_url, full_url) 列表。
    /// 调用方（下载器）负责 HEAD 探测 diff URL 是否存在；404 则回退 full_url。
    pub fn plan_incremental_updates(&self) -> Vec<IncrementalPlan> {
        let mut plans = Vec::new();
        for rec in &self.manifest.entries {
            if rec.state != ResourceState::Updating { continue; }
            // P0-7：优先从 pending_updates 取目标版本/地址；无 pending 时回退到记录自身字段
            // （兼容旧清单与手工构造的 Updating 记录）。
            let pending = self.manifest.pending_updates.get(&rec.id);
            let new_version = pending.map(|p| p.version.clone())
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| rec.version.clone());
            let full_url = pending.map(|p| p.source_url.clone())
                .filter(|u| !u.is_empty())
                .unwrap_or_else(|| rec.source_url.clone());
            if new_version.is_empty() || full_url.is_empty() { continue; }
            // source_url 是全量 URL，例如:
            //   https://download.osmand.net/download?standard=yes&file=China+East.obf.zip
            // diff URL 约定（基于 base + 文件名）：
            //   .../China+East.2026-11-01.diff.2026-12-07.obf.zip
            // 这里我们不假设服务器真的支持，只构造出约定 URL，由 downloader 探测。
            let diff_url = derive_diff_url(&full_url, &new_version);
            plans.push(IncrementalPlan {
                id: rec.id.clone(),
                new_version,
                diff_url,
                full_url,
            });
        }
        plans
    }

    /// 列出当前处于 Updating（待更新）状态的资源。
    pub fn pending_updates(&self) -> Vec<&ResourceRecord> {
        self.manifest.entries.iter()
            .filter(|r| r.state == ResourceState::Updating)
            .collect()
    }

    /// 开始更新：将某条 Updating 记录转为 Downloading，随后走现有下载/安装流水线。
    /// 记录必须已在 detect_updates() 中被标记为 Updating。
    pub fn start_update(&mut self, id: &str) -> Result<(), String> {
        let rec = self.manifest.get(id)
            .ok_or_else(|| format!("资源未登记: {}", id))?;
        if rec.state != ResourceState::Updating {
            return Err(format!("资源 {} 不处于待更新状态（当前: {}）", id, rec.state.as_str()));
        }
        let has_url = self.manifest.pending_updates.get(id)
            .map(|p| !p.source_url.is_empty()).unwrap_or(false)
            || !rec.source_url.is_empty();
        if !has_url {
            return Err(format!("资源 {} 缺少下载地址，无法更新", id));
        }
        self.mark_downloading(id)
    }

    /// 卸载只删除注册记录指向的文件，状态保留为 Removed 便于审计
    pub fn remove(&mut self, id: &str) -> Result<(), String> {
        let record = self.manifest.get(id)
            .cloned()
            .ok_or_else(|| format!("资源未登记: {}", id))?;
        if record.origin != ResourceOrigin::Bundled {
            let path = self.record_path(&record);
            if path.is_file() {
                fs::remove_file(&path)
                    .map_err(|e| format!("删除资源失败 {}: {}", path.display(), e))?;
            }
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
            origin: ResourceOrigin::Local,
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
            origin: ResourceOrigin::Download,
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
            origin: ResourceOrigin::Download,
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

    #[test]
    fn adopt_installed_registers_zip_extracted_obf() {
        let dir = temp_dir("adopt");
        fs::write(dir.join("Macao_asia.obf"), b"mapdata").unwrap();
        let mut mgr = ResourceManager::new(dir.clone());
        mgr.manifest.upsert(ResourceRecord {
            id: "Macao_asia.obf.zip".into(),
            kind: ResourceKind::Map,
            region: "Macao".into(),
            version: "2026-12-07".into(),
            size: 0,
            checksum: String::new(),
            file_name: "Macao_asia.obf.zip".into(),
            origin: ResourceOrigin::Download,
            state: ResourceState::Downloading,
            source_url: "https://example.test/Macao_asia.obf.zip".into(),
        });

        mgr.adopt_installed("Macao_asia.obf.zip", &dir).unwrap();
        let rec = mgr.get("Macao_asia.obf.zip").unwrap();
        assert_eq!(rec.state, ResourceState::Installed);
        assert_eq!(rec.file_name, "Macao_asia.obf");
        assert_eq!(rec.kind, ResourceKind::Map);
        assert_eq!(rec.size, 7);
        assert!(!rec.checksum.is_empty());
        assert_eq!(rec.region, "Macao");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn adopt_installed_rejects_size_mismatch() {
        let dir = temp_dir("adopt-bad");
        fs::write(dir.join("Test.obf"), b"actual").unwrap();
        let mut mgr = ResourceManager::new(dir.clone());
        mgr.manifest.upsert(ResourceRecord {
            id: "Test.obf".into(),
            kind: ResourceKind::Map,
            region: String::new(),
            version: String::new(),
            size: 99,
            checksum: String::new(),
            file_name: "Test.obf".into(),
            origin: ResourceOrigin::Download,
            state: ResourceState::Downloading,
            source_url: String::new(),
        });

        let err = mgr.adopt_installed("Test.obf", &dir).unwrap_err();
        assert!(err.contains("大小不符"), "错误信息: {}", err);
        assert_eq!(mgr.get("Test.obf").unwrap().state, ResourceState::Corrupt);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn minimal_bundled_manifest_defines_required_resources() {
        let files = minimal_bundled_files();
        assert!(files.iter().any(|f| f.path == "world/World_basemap.obf"
            && f.required && f.kind == ResourceKind::Basemap));
        assert!(files.iter().any(|f| f.path == "regions.ocbf" && f.required));
        assert!(files.iter().any(|f| f.path == "ATTRIBUTION.md" && f.required));
        assert!(files.iter().any(|f| f.path == "styles/net/osmand/render/default.render.xml"));
        assert!(files.iter().any(|f| f.path == "xml/rendering_types.xml"));
        assert!(files.iter().any(|f| f.path == "routing/routing.xml"));
        assert!(files.iter().any(|f| f.path == "poi/poi_types.xml"));
        assert!(minimal_bundled_sets().iter().any(|s| s.dir == "icons/svg"
            && s.required_min >= 5000));

        let dir = temp_dir("bundled-missing");
        let mut mgr = ResourceManager::new(dir.clone());
        let report = mgr.register_minimal_bundled(&dir).unwrap();
        assert_eq!(report.registered, 0);
        assert!(report.missing_required.iter().any(|s| s.starts_with("world/World_basemap.obf")));

        let _ = fs::remove_dir_all(&dir);
    }

    fn remote_xml() -> &'static str {
        r##"<?xml version="1.0"?><index>
          <region name="Macao_asia.obf.zip" size="20971520" date="2026-12-15" description="澳门" type="map"/>
          <region name="Beijing_asia.obf.zip" size="41943040" date="2026-12-10" description="北京" type="map"/>
        </index>"##
    }

    #[test]
    fn detect_updates_flags_outdated_installed_by_date() {
        let dir = temp_dir("update-date");
        fs::write(dir.join("Macao_asia.obf"), b"oldmap").unwrap();
        let mut mgr = ResourceManager::new(dir.clone());
        mgr.manifest.upsert(ResourceRecord {
            id: "Macao_asia.obf".into(),
            kind: ResourceKind::Map,
            region: "Macao".into(),
            version: "2026-11-01".into(), // 旧版本日期
            size: 6,
            checksum: String::new(),
            file_name: "Macao_asia.obf".into(),
            origin: ResourceOrigin::Download,
            state: ResourceState::Installed,
            source_url: String::new(),
        });

        let items = parse_index_xml(remote_xml()).unwrap();
        let updated = mgr.detect_updates(&items).unwrap();
        assert_eq!(updated, vec!["Macao_asia.obf".to_string()]);
        let rec = mgr.get("Macao_asia.obf").unwrap();
        assert_eq!(rec.state, ResourceState::Updating);
        // P0-7：安装成功前不污染已安装记录的版本/地址，目标写入 pending_updates。
        assert_eq!(rec.version, "2026-11-01");
        let pending = mgr.manifest.pending_updates.get("Macao_asia.obf").unwrap();
        assert_eq!(pending.version, "2026-12-15");
        assert!(!pending.source_url.is_empty());

        // 已持久化
        let loaded = ResourceManager::load(dir.clone()).unwrap();
        assert_eq!(loaded.get("Macao_asia.obf").unwrap().state, ResourceState::Updating);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn detect_updates_skips_unchanged_and_bundled() {
        let dir = temp_dir("update-skip");
        fs::write(dir.join("Beijing_asia.obf"), b"newmap").unwrap();
        fs::write(dir.join("World_basemap.obf"), b"basemap").unwrap();
        let mut mgr = ResourceManager::new(dir.clone());
        // 北京已是最新日期 → 不应该被标记
        mgr.manifest.upsert(ResourceRecord {
            id: "Beijing_asia.obf".into(),
            kind: ResourceKind::Map,
            region: "Beijing".into(),
            version: "2026-12-10".into(),
            size: 6,
            checksum: String::new(),
            file_name: "Beijing_asia.obf".into(),
            origin: ResourceOrigin::Download,
            state: ResourceState::Installed,
            source_url: String::new(),
        });
        // 随包资源永远不更新
        mgr.manifest.upsert(ResourceRecord {
            id: "World_basemap.obf".into(),
            kind: ResourceKind::Basemap,
            region: String::new(),
            version: "2020-01-01".into(),
            size: 7,
            checksum: String::new(),
            file_name: "World_basemap.obf".into(),
            origin: ResourceOrigin::Bundled,
            state: ResourceState::Installed,
            source_url: String::new(),
        });

        let items = parse_index_xml(remote_xml()).unwrap();
        let updated = mgr.detect_updates(&items).unwrap();
        assert!(updated.is_empty(), "不应该有更新: {:?}", updated);
        assert_eq!(mgr.get("Beijing_asia.obf").unwrap().state, ResourceState::Installed);
        assert_eq!(mgr.get("World_basemap.obf").unwrap().state, ResourceState::Installed);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn detect_updates_fills_missing_version_for_legacy_records() {
        let dir = temp_dir("update-legacy");
        fs::write(dir.join("Macao_asia.obf"), b"legacy").unwrap();
        let mut mgr = ResourceManager::new(dir.clone());
        // 老数据：scan_installed() 生成的，version 为空
        mgr.manifest.upsert(ResourceRecord {
            id: "Macao_asia.obf".into(),
            kind: ResourceKind::Map,
            region: "Macao".into(),
            version: String::new(),
            size: 6,
            checksum: checksum_bytes(b"legacy"),
            file_name: "Macao_asia.obf".into(),
            origin: ResourceOrigin::Local,
            state: ResourceState::Installed,
            source_url: String::new(),
        });

        let items = parse_index_xml(remote_xml()).unwrap();
        let updated = mgr.detect_updates(&items).unwrap();
        assert_eq!(updated.len(), 1);
        let rec = mgr.get("Macao_asia.obf").unwrap();
        assert_eq!(rec.state, ResourceState::Updating);
        // P0-7：旧记录 version 保持为空，目标版本在 pending_updates。
        assert_eq!(rec.version, "");
        let pending = mgr.manifest.pending_updates.get("Macao_asia.obf").unwrap();
        assert_eq!(pending.version, "2026-12-15");
        // 本地 size 已存在 → 远程近似 size 不覆盖
        assert_eq!(rec.size, 6);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn start_update_transitions_updating_to_downloading() {
        let dir = temp_dir("update-start");
        let mut mgr = ResourceManager::new(dir.clone());
        mgr.manifest.upsert(ResourceRecord {
            id: "Macao_asia.obf".into(),
            kind: ResourceKind::Map,
            region: "Macao".into(),
            version: "2026-12-15".into(),
            size: 0,
            checksum: String::new(),
            file_name: "Macao_asia.obf".into(),
            origin: ResourceOrigin::Download,
            state: ResourceState::Updating,
            source_url: "https://download.osmand.net/download?standard=yes&file=Macao_asia.obf.zip".into(),
        });

        mgr.start_update("Macao_asia.obf").unwrap();
        assert_eq!(mgr.get("Macao_asia.obf").unwrap().state, ResourceState::Downloading);

        // 未处于 Updating 状态的记录不能 start_update
        let err = mgr.start_update("Macao_asia.obf").unwrap_err();
        assert!(err.contains("待更新"), "错误: {}", err);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pending_updates_lists_only_updating_state() {
        let dir = temp_dir("update-pending");
        let mut mgr = ResourceManager::new(dir.clone());
        mgr.manifest.upsert(ResourceRecord {
            id: "a.obf".into(), kind: ResourceKind::Map, region: "".into(),
            version: "".into(), size: 0, checksum: String::new(),
            file_name: "a.obf".into(), origin: ResourceOrigin::Download,
            state: ResourceState::Updating, source_url: "http://x".into(),
        });
        mgr.manifest.upsert(ResourceRecord {
            id: "b.obf".into(), kind: ResourceKind::Map, region: "".into(),
            version: "".into(), size: 0, checksum: String::new(),
            file_name: "b.obf".into(), origin: ResourceOrigin::Download,
            state: ResourceState::Installed, source_url: "".into(),
        });
        let pending = mgr.pending_updates();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].id, "a.obf");
    }

    /// P2 #2：官方扩展包文件名分类（wiki/travel/srtm/hillshade/slope）
    #[test]
    fn classifies_extension_pack_file_names() {
        assert_eq!(ResourceKind::from_file_name("China_wiki.obf"), ResourceKind::Wiki);
        assert_eq!(ResourceKind::from_file_name("China_wiki.zip"), ResourceKind::Wiki);
        assert_eq!(ResourceKind::from_file_name("Europe_travel.obf"), ResourceKind::Travel);
        assert_eq!(ResourceKind::from_file_name("Europe_travel.zip"), ResourceKind::Travel);
        assert_eq!(ResourceKind::from_file_name("US_srtm.obf"), ResourceKind::Srtm);
        assert_eq!(ResourceKind::from_file_name("France_roads.obf"), ResourceKind::Road);
        assert_eq!(ResourceKind::from_file_name("World_hillshade.obf"), ResourceKind::Hillshade);
        assert_eq!(ResourceKind::from_file_name("World_hillshade.zip"), ResourceKind::Hillshade);
        assert_eq!(ResourceKind::from_file_name("Alps_slope.obf"), ResourceKind::Slope);
        assert_eq!(ResourceKind::from_file_name("Germany.obf"), ResourceKind::Map);
        // 兜底：未知文件仍归 Other
        assert_eq!(ResourceKind::from_file_name("notes.txt"), ResourceKind::Other);
    }

    /// P2 #2：scan_installed 扫到 wiki/travel 等子目录
    #[test]
    fn scan_installed_finds_extension_pack_subdirs() {
        let dir = temp_dir("scan-ext");
        // 建子目录并放文件
        for sub in ["wiki", "travel", "srtm"] {
            std::fs::create_dir_all(dir.join(sub)).unwrap();
            std::fs::write(dir.join(sub).join(format!("Test_{}.obf", sub)), b"data").unwrap();
        }
        // 根目录放一个普通地图
        std::fs::write(dir.join("Test_Map.obf"), b"data").unwrap();

        let mut mgr = ResourceManager::new(dir.clone());
        let added = mgr.scan_installed().unwrap();
        assert!(added >= 4, "应扫到 4 个文件: added={}", added);

        // 分类断言
        let wiki = mgr.list().iter().find(|r| r.kind == ResourceKind::Wiki);
        let travel = mgr.list().iter().find(|r| r.kind == ResourceKind::Travel);
        let srtm = mgr.list().iter().find(|r| r.kind == ResourceKind::Srtm);
        assert!(wiki.is_some(), "应有 Wiki 记录");
        assert!(travel.is_some(), "应有 Travel 记录");
        assert!(srtm.is_some(), "应有 Srtm 记录");

        let _ = fs::remove_dir_all(&dir);
    }

    // ---- P2 资源增量更新 ----

    #[test]
    fn derive_diff_url_inserts_diff_marker() {
        let full = "https://download.osmand.net/download?standard=yes&file=China+East.obf.zip";
        let diff = super::derive_diff_url(full, "2026-12-07");
        assert_eq!(
            diff,
            "https://download.osmand.net/download?standard=yes&file=China+East.diff.2026-12-07.obf.zip"
        );
    }

    #[test]
    fn derive_diff_url_handles_travel_extension() {
        // P2 #2 wiki/travel 扩展包
        let full = "https://download.osmand.net/download?file=China+East_wiki.obf.zip&other=1";
        let diff = super::derive_diff_url(full, "2026-11-15");
        assert!(diff.contains("China+East_wiki.diff.2026-11-15.obf.zip"));
        assert!(diff.contains("&other=1"), "保留后续 query 参数");
    }

    #[test]
    fn derive_diff_url_without_file_param_returns_original() {
        // 找不到 file= 时原样返回（不 panic）
        let url = "https://example.com/index";
        assert_eq!(super::derive_diff_url(url, "v1"), url);
    }

    #[test]
    fn plan_incremental_updates_lists_updating_records() {
        let dir = temp_dir("plan-inc");
        let mut mgr = ResourceManager::new(dir.clone());
        // 手工塞两条记录：一条 Updating + source_url，一条 Installed（应被忽略）
        mgr.manifest.entries.push(ResourceRecord {
            id: "China East".into(),
            kind: ResourceKind::Map,
            region: "China".into(),
            version: "2026-12-07".into(),
            size: 100_000_000,
            checksum: String::new(),
            file_name: "China+East.obf.zip".into(),
            state: ResourceState::Updating,
            origin: ResourceOrigin::Download,
            source_url: "https://download.osmand.net/download?file=China+East.obf.zip".into(),
        });
        mgr.manifest.entries.push(ResourceRecord {
            id: "Installed Already".into(),
            kind: ResourceKind::Map,
            region: "X".into(),
            version: "2026-12-01".into(),
            size: 100,
            checksum: String::new(),
            file_name: "X.obf.zip".into(),
            state: ResourceState::Installed,
            origin: ResourceOrigin::Download,
            source_url: "https://example.com/X.obf.zip".into(),
        });
        let plans = mgr.plan_incremental_updates();
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].id, "China East");
        assert_eq!(plans[0].new_version, "2026-12-07");
        assert!(plans[0].diff_url.contains(".diff.2026-12-07."));
        assert!(plans[0].full_url.contains("China+East.obf.zip"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_update_keeps_old_installed_version() {
        // P0-7：更新失败不得把磁盘上的旧文件标成新版本。
        let dir = temp_dir("p0-7-abort");
        fs::write(dir.join("Macao_asia.obf"), b"oldmap").unwrap();
        let mut mgr = ResourceManager::new(dir.clone());
        mgr.manifest.upsert(ResourceRecord {
            id: "Macao_asia.obf".into(), kind: ResourceKind::Map, region: "Macao".into(),
            version: "2026-11-01".into(), size: 6, checksum: checksum_bytes(b"oldmap"),
            file_name: "Macao_asia.obf".into(), origin: ResourceOrigin::Download,
            state: ResourceState::Installed, source_url: "https://old.test/x".into(),
        });
        let items = parse_index_xml(remote_xml()).unwrap();
        mgr.detect_updates(&items).unwrap();
        assert_eq!(mgr.get("Macao_asia.obf").unwrap().state, ResourceState::Updating);
        // 模拟下载失败 → 回滚
        mgr.abort_update("Macao_asia.obf").unwrap();
        let rec = mgr.get("Macao_asia.obf").unwrap();
        assert_eq!(rec.state, ResourceState::Installed);
        assert_eq!(rec.version, "2026-11-01");
        assert!(mgr.manifest.pending_updates.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn update_completes_and_commits_pending_version() {
        // P0-7：成功落盘才提交目标版本，并刷新实际 size/checksum。
        let dir = temp_dir("p0-7-complete");
        fs::write(dir.join("Macao_asia.obf"), b"oldmap").unwrap();
        let mut mgr = ResourceManager::new(dir.clone());
        mgr.manifest.upsert(ResourceRecord {
            id: "Macao_asia.obf".into(), kind: ResourceKind::Map, region: "Macao".into(),
            version: "2026-11-01".into(), size: 6, checksum: checksum_bytes(b"oldmap"),
            file_name: "Macao_asia.obf".into(), origin: ResourceOrigin::Download,
            state: ResourceState::Installed, source_url: "https://old.test/x".into(),
        });
        let items = parse_index_xml(remote_xml()).unwrap();
        mgr.detect_updates(&items).unwrap();
        // 下载器已把新文件替换到磁盘
        fs::write(dir.join("Macao_asia.obf"), b"newmap-content").unwrap();
        mgr.complete_download("Macao_asia.obf", &dir.join("Macao_asia.obf")).unwrap();
        let rec = mgr.get("Macao_asia.obf").unwrap();
        assert_eq!(rec.state, ResourceState::Installed);
        assert_eq!(rec.version, "2026-12-15");
        assert_eq!(rec.size, b"newmap-content".len() as u64);
        assert_eq!(rec.checksum, checksum_bytes(b"newmap-content"));
        assert!(mgr.manifest.pending_updates.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn adopt_installed_for_update_skips_old_checksum() {
        // P0-7：更新文件不能用旧记录的 checksum/size 校验。
        let dir = temp_dir("p0-7-adopt");
        let mut mgr = ResourceManager::new(dir.clone());
        mgr.manifest.upsert(ResourceRecord {
            id: "Macao_asia.obf".into(), kind: ResourceKind::Map, region: "Macao".into(),
            version: "2026-11-01".into(), size: 999, checksum: "deadbeef".into(),
            file_name: "Macao_asia.obf".into(), origin: ResourceOrigin::Download,
            state: ResourceState::Updating, source_url: String::new(),
        });
        mgr.manifest.pending_updates.insert("Macao_asia.obf".into(), PendingUpdate {
            version: "2026-12-15".into(), source_url: "https://new.test/x".into(), size: 10,
        });
        fs::write(dir.join("Macao_asia.obf"), b"newcontent").unwrap();
        mgr.adopt_installed("Macao_asia.obf", &dir.join("Macao_asia.obf")).unwrap();
        let rec = mgr.get("Macao_asia.obf").unwrap();
        assert_eq!(rec.state, ResourceState::Installed);
        assert_eq!(rec.version, "2026-12-15");
        assert_eq!(rec.size, 10);
        assert_eq!(rec.checksum, checksum_bytes(b"newcontent"));
        assert!(mgr.manifest.pending_updates.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }
}
