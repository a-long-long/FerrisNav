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

pub struct DownloadManager {
    tx: Sender<DownloadItem>,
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
        let (tx_req, rx_req) = mpsc::channel::<DownloadItem>();
        let (tx_ev, rx_ev) = mpsc::channel::<DownloadEvent>();
        let worker_dir = map_dir.clone();
        thread::spawn(move || {
            for item in rx_req {
                match download_item(&item, &worker_dir, &tx_ev) {
                    Ok(p) => { let _ = tx_ev.send(DownloadEvent::Done { name: item.name.clone(), path: p }); }
                    Err(e) => { let _ = tx_ev.send(DownloadEvent::Failed { name: item.name.clone(), error: e }); }
                }
            }
        });
        Self { tx: tx_req, rx: rx_ev, dir: map_dir }
    }

    pub fn download(&self, item: DownloadItem) { let _ = self.tx.send(item); }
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
                if attempt < 2 { thread::sleep(Duration::from_secs(2)); }
                else { return Err(format!("下载失败（重试 3 次）: {}", e)); }
            }
        }
    }
    Err("下载失败".into())
}

/// 解压 zip 到目录根（不建子目录，对齐 MapDownloader.unzip）
fn unzip_to_dir(zip: &Path, dir: &Path) -> Result<(), String> {
    let file = File::open(zip).map_err(|e| format!("打开 zip 失败: {}", e))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("zip 格式错误: {}", e))?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name().rsplit('/').next().unwrap_or("");
        if name.is_empty() { continue; }
        let out = dir.join(name);
        let mut f = File::create(&out).map_err(|e| format!("创建 {} 失败: {}", name, e))?;
        std::io::copy(&mut entry, &mut f).map_err(|e| e.to_string())?;
    }
    Ok(())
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
}
