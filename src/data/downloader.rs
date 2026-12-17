// 地图下载器（对齐 nav-desktop MapDownloader + MapUpdater）：
// 在线索引 get_indexes.php → 区域/类型列表；HTTP Range 断点续传到 .part；
// zip 解压到地图目录；3 次重试；安装记录 map.installed（增量更新依据）。

use quick_xml::events::Event;
use quick_xml::reader::Reader;
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

use crate::data::resources::IncrementalPlan;

pub const INDEX_URL: &str = "https://download.osmand.net/get_indexes.php";
pub const FILE_URL: &str = "https://download.osmand.net/download?standard=yes&file=";

#[derive(Clone, Debug, PartialEq)]
pub struct DownloadItem {
    pub name: String,
    pub size_mb: f64,
    pub date: String,
    pub description: String,
    pub kind: String,
}

impl DownloadItem {
    /// 按官方下载名推断所属国家/地区（与 MapDownloader.Item.country() 对齐）
    pub fn country(&self) -> String {
        let mut it = self.name.split('_');
        let first = it.next().unwrap_or("").to_string();
        let second = it.next().unwrap_or("").to_string();
        if second.is_empty() || second == "asia" || second == "europe" || second == "africa"
            || second == "america" || second == "australia" || second == "oceania" {
            first
        } else { format!("{}_{}", first, second) }
    }

    pub fn display_name(&self) -> String {
        if self.description.is_empty() { self.name.clone() }
        else { format!("{} · {}", self.description, self.name) }
    }

    pub fn download_url(&self) -> String {
        // 对齐 OsmAnd DownloadUrlParam：不同 type 用不同 query 参数
        let kind = match self.kind.as_str() {
            "slope" => "slope=yes",
            "hillshade" => "hillshade=yes",
            "geotiff" => "geotiff=yes",
            "weather" => "weather=yes",
            "srtm" => "srtm=yes",
            "wiki" => "wiki=yes",
            "travel" => "travel=yes",
            "depth" => "srtm=yes",
            _ => "standard=yes",
        };
        format!("https://download.osmand.net/download?{}&file={}", kind, self.name)
    }
}

/// 解析 OsmAnd get_indexes.php XML（自闭合 <region .../> 元素）
pub fn parse_index_xml(xml: &str) -> Result<Vec<DownloadItem>, String> {
    let mut reader = Reader::from_str(xml);
    reader.trim_text(true);
    let mut out = Vec::new();
    loop {
        match reader.read_event().map_err(|e| format!("索引 XML 解析失败: {}", e))? {
            Event::Start(e) | Event::Empty(e) => {
                if e.local_name().as_ref() != b"region" { continue; }
                let mut attrs = HashMap::new();
                for a in e.attributes().with_checks(false).flatten() {
                    let k = String::from_utf8_lossy(a.key.as_ref()).to_string();
                    let v = String::from_utf8_lossy(&a.value).to_string();
                    attrs.insert(k, v);
                }
                let name = attrs.get("name").cloned().unwrap_or_default();
                if name.is_empty() { continue; }
                out.push(DownloadItem {
                    name,
                    size_mb: attrs.get("size").and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0)
                        / 1024.0 / 1024.0,
                    date: attrs.get("date").cloned().unwrap_or_default(),
                    description: attrs.get("description").cloned().unwrap_or_default(),
                    kind: attrs.get("type").cloned().unwrap_or_else(|| "map".into()),
                });
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(out)
}

#[derive(Clone, Debug)]
pub enum DownloadEvent {
    Progress { name: String, done: u64, total: u64 },
    Done { name: String, path: PathBuf },
    Failed { name: String, error: String },
}

enum WorkerJob {
    Item(DownloadItem),
    Incremental(IncrementalPlan),
}

pub struct DownloadManager {
    tx: Sender<WorkerJob>,
    rx: Receiver<DownloadEvent>,
    dir: PathBuf,
}

impl DownloadManager {
    /// 默认地图目录：~/.navdesktop/maps
    pub fn default_dir() -> PathBuf {
        let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME"))
            .unwrap_or_else(|_| ".".into());
        std::path::Path::new(&home).join(".navdesktop").join("maps")
    }

    pub fn new(map_dir: PathBuf) -> Self {
        let (tx_req, rx_req) = mpsc::channel::<WorkerJob>();
        let (tx_ev, rx_ev) = mpsc::channel::<DownloadEvent>();
        let worker_dir = map_dir.clone();
        thread::spawn(move || {
            for job in rx_req {
                match job {
                    WorkerJob::Item(item) => {
                        match download_item(&item, &worker_dir, &tx_ev) {
                            Ok(p) => { let _ = tx_ev.send(DownloadEvent::Done { name: item.name.clone(), path: p }); }
                            Err(e) => { let _ = tx_ev.send(DownloadEvent::Failed { name: item.name.clone(), error: e }); }
                        }
                    }
                    WorkerJob::Incremental(plan) => {
                        match download_incremental(&plan, &worker_dir, &tx_ev) {
                            Ok((_url, p)) => { let _ = tx_ev.send(DownloadEvent::Done { name: plan.id.clone(), path: p }); }
                            Err(e) => { let _ = tx_ev.send(DownloadEvent::Failed { name: plan.id.clone(), error: e }); }
                        }
                    }
                }
            }
        });
        Self { tx: tx_req, rx: rx_ev, dir: map_dir }
    }

    pub fn download(&self, item: DownloadItem) { let _ = self.tx.send(WorkerJob::Item(item)); }

    /// P2 增量更新：把一个 IncrementalPlan 投递到后台 worker
    pub fn download_update(&self, plan: IncrementalPlan) { let _ = self.tx.send(WorkerJob::Incremental(plan)); }
    pub fn poll(&self) -> Option<DownloadEvent> { self.rx.try_recv().ok() }
    pub fn dir(&self) -> &Path { &self.dir }
}

fn download_item(item: &DownloadItem, dir: &Path, ev: &Sender<DownloadEvent>) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let part = dir.join(format!("{}.part", item.name));
    let mut have = part.metadata().map(|m| m.len()).unwrap_or(0);
    let mut last_report = std::time::Instant::now();

    for attempt in 0..3 {
        let url = item.download_url();
        let req = ureq::get(&url);
        let req = if have > 0 { req.set("Range", &format!("bytes={}-", have)) } else { req };
        match req.call() {
            Ok(resp) => {
                let resume = resp.status() == 206 && have > 0;
                if !resume { have = 0; }
                let mut file = OpenOptions::new()
                    .create(true).write(true)
                    .truncate(!resume).append(resume)
                    .open(&part).map_err(|e| format!("打开 .part 失败: {}", e))?;
                if resume { file.seek(SeekFrom::End(0)).ok(); }
                let total = if resume {
                    have + resp.header("Content-Length").and_then(|v| v.parse().ok()).unwrap_or(0)
                } else {
                    resp.header("Content-Length").and_then(|v| v.parse().ok()).unwrap_or(0)
                };
                let mut reader = resp.into_reader();
                let mut buf = [0u8; 64 * 1024];
                loop {
                    let n = reader.read(&mut buf).map_err(|e| format!("下载读取失败: {}", e))?;
                    if n == 0 { break; }
                    file.write_all(&buf[..n]).map_err(|e| format!("写文件失败: {}", e))?;
                    have += n as u64;
                    if last_report.elapsed() >= Duration::from_millis(200) {
                        let _ = ev.send(DownloadEvent::Progress {
                            name: item.name.clone(), done: have, total,
                        });
                        last_report = std::time::Instant::now();
                    }
                }
                file.flush().ok();
                drop(file);
                // zip 解压（.zip 后缀），其它文件直接 rename
                let installed = if item.name.ends_with(".zip") {
                    unzip_to_dir(&part, dir)?;
                    let _ = fs::remove_file(&part);
                    dir.join(item.name.trim_end_matches(".zip"))
                } else {
                    let target = dir.join(&item.name);
                    fs::rename(&part, &target).map_err(|e| format!("安装失败: {}", e))?;
                    target
                };
                mark_installed(dir, item);
                return Ok(installed);
            }
            Err(e) => {
                // P0-8：残留的完整 .part 会发出不可满足的 Range（bytes=<full>-），
                // 服务端持续返回 416，重试永远不会成功。出错且有续传数据时清掉 .part 从头下。
                if have > 0 {
                    have = 0;
                    let _ = fs::remove_file(&part);
                }
                if attempt < 2 { thread::sleep(Duration::from_secs(2)); }
                else { return Err(format!("下载失败（重试 3 次）: {}", e)); }
            }
        }
    }
    Err("下载失败".into())
}

// ---- P2 资源增量更新 ----

/// HEAD 探测 diff_url 是否可用（200/206 视为可用）
pub fn head_available(url: &str) -> bool {
    match ureq::head(url)
        .set("User-Agent", "FerrisNav/0.1")
        .timeout(std::time::Duration::from_secs(8))
        .call()
    {
        Ok(resp) => resp.status() >= 200 && resp.status() < 300,
        // ureq 把 4xx/5xx 当 Err 抛出，HEAD 404 表示 diff 不存在
        Err(_) => false,
    }
}

/// 下载增量更新：先试 diff_url，404/网络失败回退 full_url。
/// 返回实际用的 URL（便于上层记录走了哪条路径）和下载到的本地路径。
pub fn download_incremental(
    plan: &IncrementalPlan,
    dir: &Path,
    ev: &Sender<DownloadEvent>,
) -> Result<(String, PathBuf), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;

    // 选择 URL：HEAD 探测 diff_url，失败回退 full_url
    let use_diff = head_available(&plan.diff_url);
    let chosen_url = if use_diff { plan.diff_url.clone() } else { plan.full_url.clone() };
    let strategy = if use_diff { "diff" } else { "full" };

    // 用与 download_item 同样的下载流程：.part 续传 → unzip/rename
    let part = dir.join(format!("{}.{}.part", plan.id, strategy));
    // 从已存在的 .part 文件恢复断点
    let mut have = part.metadata().map(|m| m.len()).unwrap_or(0);
    let mut last_report = std::time::Instant::now();

    for attempt in 0..3 {
        let req = ureq::get(&chosen_url);
        let req = if have > 0 { req.set("Range", &format!("bytes={}-", have)) } else { req };
        match req
            .set("User-Agent", "FerrisNav/0.1")
            .timeout(std::time::Duration::from_secs(30))
            .call()
        {
            Ok(resp) => {
                let resume = resp.status() == 206 && have > 0;
                if !resume { have = 0; }
                let mut file = OpenOptions::new()
                    .create(true).write(true)
                    .truncate(!resume).append(resume)
                    .open(&part).map_err(|e| format!("打开 .part 失败: {}", e))?;
                let total = resp.header("Content-Length")
                    .and_then(|v| v.parse().ok()).unwrap_or(0);
                let mut reader = resp.into_reader();
                let mut buf = [0u8; 64 * 1024];
                loop {
                    let n = reader.read(&mut buf).map_err(|e| format!("下载读取失败: {}", e))?;
                    if n == 0 { break; }
                    file.write_all(&buf[..n]).map_err(|e| format!("写文件失败: {}", e))?;
                    have += n as u64;
                    if last_report.elapsed() >= Duration::from_millis(200) {
                        let _ = ev.send(DownloadEvent::Progress {
                            name: format!("{} ({})", plan.id, strategy),
                            done: have, total,
                        });
                        last_report = std::time::Instant::now();
                    }
                }
                file.flush().ok();
                drop(file);

                // 假设 diff 包内容与 full 包一致（都是 .obf.zip，包含完整新 .obf）
                // 直接 unzip 到 dir，等同于安装新文件
                if chosen_url.ends_with(".zip") || part_name_matches_zip(&part) {
                    unzip_to_dir(&part, dir)?;
                    let _ = fs::remove_file(&part);
                } else {
                    let target = dir.join(format!("{}.obf", plan.id));
                    fs::rename(&part, &target).map_err(|e| format!("安装失败: {}", e))?;
                }
                return Ok((chosen_url, dir.join(&plan.id)));
            }
            Err(e) => {
                // P0-8：同 download_item——残留 .part 导致 Range 越界持续 416，清掉续传位点。
                if have > 0 {
                    have = 0;
                    let _ = fs::remove_file(&part);
                }
                if attempt < 2 { thread::sleep(Duration::from_secs(2)); }
                else { return Err(format!("{} 下载失败（重试 3 次）: {}", strategy, e)); }
            }
        }
    }
    Err("增量下载失败".into())
}

fn part_name_matches_zip(path: &Path) -> bool {
    path.file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.contains(".zip"))
        .unwrap_or(false)
}

/// 解压 zip 到目录根（不建子目录，对齐 MapDownloader.unzip）
fn unzip_to_dir(zip: &Path, dir: &Path) -> Result<(), String> {
    let file = File::open(zip).map_err(|e| format!("打开 zip 失败: {}", e))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("zip 格式错误: {}", e))?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = match safe_zip_entry_name(entry.name())? {
            Some(n) => n,
            None => continue,
        };
        let out = dir.join(&name);
        let mut f = File::create(&out).map_err(|e| format!("创建 {} 失败: {}", name, e))?;
        std::io::copy(&mut entry, &mut f).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// 校验 zip 条目名并提取安全文件名：拒绝绝对路径、盘符、`..` 路径穿越；
/// 目录条目返回 Ok(None)（跳过），普通条目返回最后一段文件名。
fn safe_zip_entry_name(raw: &str) -> Result<Option<String>, String> {
    if raw.is_empty() {
        return Ok(None);
    }
    let normalized = raw.replace('\\', "/");
    if normalized.starts_with('/') || normalized.contains(':') {
        return Err(format!("非法 zip 条目路径: {}", raw));
    }
    if normalized.ends_with('/') {
        return Ok(None); // 目录条目
    }
    let mut name: Option<&str> = None;
    for comp in normalized.split('/') {
        if comp.is_empty() || comp == "." {
            continue;
        }
        if comp == ".." {
            return Err(format!("非法 zip 条目路径: {}", raw));
        }
        name = Some(comp);
    }
    Ok(name.map(|s| s.to_string()))
}

/// 安装记录：base -> dd.MM.yyyy|sizeMb（对齐 MapUpdater.markInstalled）
fn mark_installed(dir: &Path, item: &DownloadItem) {
    let path = dir.join("map.installed");
    let mut lines: Vec<String> = fs::read_to_string(&path).unwrap_or_default()
        .lines().map(|s| s.to_string()).collect();
    lines.retain(|l| !l.starts_with(&format!("{}=", item.name)));
    let day = item.date.chars().take(10).collect::<String>().replace('-', ".");
    lines.push(format!("{}={}|{:.1}", item.name, day, item.size_mb));
    let _ = fs::write(path, lines.join("\n"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_index_xml() {
        let xml = r##"<?xml version="1.0"?><index>
          <region name="China_beijing_asia.obf.zip" size="10485760" date="2026-11-20" description="北京" type="map"/>
          <region name="World_hillshade" size="2097152" date="2026-10-01" description="地形" type="hillshade"/>
        </index>"##;
        let items = parse_index_xml(xml).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].name, "China_beijing_asia.obf.zip");
        assert_eq!(items[0].size_mb, 10.0);
        assert_eq!(items[0].country(), "China_beijing");
        assert!(items[0].download_url().contains("standard=yes"));
        assert!(items[1].download_url().contains("hillshade=yes"));
    }

    /// P2 #2：扩展包 type 的下载 URL 参数
    #[test]
    fn extension_pack_download_urls() {
        let make = |kind: &str| DownloadItem {
            name: format!("Region_{}.obf.zip", kind),
            size_mb: 1.0, date: String::new(), description: String::new(),
            kind: kind.into(),
        };
        assert!(make("wiki").download_url().contains("wiki=yes"));
        assert!(make("travel").download_url().contains("travel=yes"));
        assert!(make("srtm").download_url().contains("srtm=yes"));
        // depth 是 srtm 的旧称，URL 参数归一到 srtm
        assert!(make("depth").download_url().contains("srtm=yes"));
        // 未知 type 走 standard
        assert!(make("custom").download_url().contains("standard=yes"));
    }

    #[test]
    fn zip_entry_names_reject_traversal_and_absolute_paths() {
        assert!(safe_zip_entry_name("../evil.obf").is_err());
        assert!(safe_zip_entry_name("..\\evil.obf").is_err());
        assert!(safe_zip_entry_name("a/../../evil.obf").is_err());
        assert!(safe_zip_entry_name("/etc/passwd").is_err());
        assert!(safe_zip_entry_name("C:\\Windows\\evil.dll").is_err());
        assert!(safe_zip_entry_name("C:/Windows/evil.dll").is_err());
        assert_eq!(safe_zip_entry_name("sub/dir/file.obf").unwrap().as_deref(), Some("file.obf"));
        assert_eq!(safe_zip_entry_name("a\\b\\c.txt").unwrap().as_deref(), Some("c.txt"));
        assert_eq!(safe_zip_entry_name("dir/").unwrap(), None);
        assert_eq!(safe_zip_entry_name("").unwrap(), None);
    }

    #[test]
    fn indexes_and_install_marks() {
        let dir = std::env::temp_dir().join(format!("ferrisnav-dl-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let item = DownloadItem {
            name: "Test_map.obf.zip".into(), size_mb: 5.0,
            date: "2026-12-01".into(), description: String::new(), kind: "map".into(),
        };
        mark_installed(&dir, &item);
        let txt = fs::read_to_string(dir.join("map.installed")).unwrap();
        assert!(txt.contains("Test_map.obf.zip=2026.12.01|5.0"));
        let _ = fs::remove_dir_all(&dir);
    }

    // ---- P2 资源增量更新 ----

    #[test]
    fn head_available_invalid_url_returns_false() {
        // 不可达的 URL 应返回 false（不 panic）
        assert!(!head_available("http://127.0.0.1:1/nonexistent"));
    }

    #[test]
    fn plan_incremental_downloader_dry_runs_without_network() {
        // 构造一个 plan，验证 download_incremental 在 HEAD 失败时回退 full_url 的路径
        // 本测试不真的下载（避免依赖网络），只验证函数签名和 plan 字段拼装
        use crate::data::resources::IncrementalPlan;
        let plan = IncrementalPlan {
            id: "China East".into(),
            new_version: "2026-12-09".into(),
            diff_url: "http://127.0.0.1:1/diff.zip".into(),
            full_url: "http://127.0.0.1:1/full.zip".into(),
        };
        // HEAD 探测在 127.0.0.1:1 上必然失败
        assert!(!head_available(&plan.diff_url));
        // download_incremental 会回退到 full_url，但 full_url 也连不上 → 应返回 Err
        let dir = std::env::temp_dir().join(format!("ferrisnav-inc-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (tx, _rx) = mpsc::channel();
        let result = download_incremental(&plan, &dir, &tx);
        assert!(result.is_err(), "连不上的 URL 应返回 Err: {:?}", result);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn part_name_matches_zip_detects() {
        use std::path::Path;
        // 只有文件名包含 ".zip" 才视为 zip
        assert!(part_name_matches_zip(Path::new("China.full.zip.part")));
        assert!(part_name_matches_zip(Path::new("X.diff.zip")));
        assert!(!part_name_matches_zip(Path::new("China.diff.part")));
        assert!(!part_name_matches_zip(Path::new("data.part")));
    }
}
