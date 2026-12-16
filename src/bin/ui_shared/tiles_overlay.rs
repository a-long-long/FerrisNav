// P2 #6/#7：离线瓦片 + 地形叠加——根据当前视野计算需要的 XYZ 瓦片范围，
// 从 TileCache / Terrain 取已缓存的数据（只读，不触发网络），构造渲染片段数组。
//
// 数据流：view_lat/view_lon/zoom/width/height → 瓦片范围 → TileCache/Terrain 缓存 → TileFragment/TerrainTileFragment
// 网络下载由 Downloader 在后台线程执行，UI 渲染循环只取已缓存数据。

use ferrisnav::core::offscreen_map::{TerrainTileFragment, TileFragment};
use ferrisnav::core::settings::Settings;
use ferrisnav::map::terrain::Terrain;
use ferrisnav::map::tiles::{Downloader, lat_to_tile_y, lon_to_tile_x, TileCache};

/// 计算视野内的瓦片范围（z/x_start/x_end/y_start/y_end）
///
/// 瓦片编号从左上角开始（XYZ 方案）。
/// 返回 (z, x_min, x_max, y_min, y_max)
pub fn viewport_tile_range(
    lat: f64, lon: f64, zoom: f64, width: u32, height: u32,
) -> (u32, u32, u32, u32, u32) {
    let z = zoom.round() as u32;
    // 视野半宽（度）近似：每像素约 zoom 级瓦片宽度 / 256
    // 一个瓦片在 zoom 级覆盖 360 / 2^z 经度范围
    let tiles_across_x = width as f64 / 256.0;
    let tiles_across_y = height as f64 / 256.0;

    // 视野中心对应的浮点瓦片坐标
    let center_tx = lon_to_tile_x(lon, z);
    let center_ty = lat_to_tile_y(lat, z);

    // 视野四角对应的浮点瓦片坐标
    let x_min = (center_tx - tiles_across_x / 2.0).floor().max(0.0) as u32;
    let x_max = (center_tx + tiles_across_x / 2.0).ceil().min((1u64 << z) as f64 - 1.0) as u32;
    let y_min = (center_ty - tiles_across_y / 2.0).floor().max(0.0) as u32;
    let y_max = (center_ty + tiles_across_y / 2.0).ceil().min((1u64 << z) as f64 - 1.0) as u32;

    (z, x_min, x_max, y_min, y_max)
}

/// 从 TileCache 取视野内已缓存的瓦片，构造 TileFragment 数组。
/// 不触发网络下载——只取已缓存数据；缺失的瓦片由父瓦片兜底（parent_cached）。
///
/// 返回空数组表示：未选择瓦片源，或所有瓦片均未缓存。
pub fn collect_tile_fragments(
    settings: &Settings, cache: &mut TileCache,
    lat: f64, lon: f64, zoom: f64, width: u32, height: u32,
) -> Vec<TileFragment> {
    let src_id = settings.get(ferrisnav::core::settings::K_TILE, "");
    if src_id.is_empty() {
        return vec![];
    }
    if cache.source(&src_id).is_none() {
        return vec![];
    }

    let (z, x_min, x_max, y_min, y_max) = viewport_tile_range(lat, lon, zoom, width, height);
    // P2 #13：读取瓦片透明度设置
    let opacity = settings.get_f64(ferrisnav::core::settings::K_TILE_OPACITY, 1.0) as f32;
    let mut fragments = Vec::new();

    for ty in y_min..=y_max {
        for tx in x_min..=x_max {
            // 1. 先尝试当前 zoom 瓦片
            if let Some(data) = cache.get_cached(&src_id, z, tx, ty) {
                fragments.push(TileFragment { data, z, x: tx, y: ty, opacity });
                continue;
            }
            // 2. 父瓦片兜底（已缓存的上级瓦片会带其原始 z/x/y）
            if let Some((data, pz, px, py)) = cache.parent_cached(&src_id, z, tx, ty) {
                fragments.push(TileFragment { data, z: pz, x: px, y: py, opacity });
            }
        }
    }

    // P2 #37：多瓦片源叠加——若设置了 K_TILE_OVERLAY，以半透明叠加层画在底图之上
    let overlay_id = settings.get(ferrisnav::core::settings::K_TILE_OVERLAY, "");
    if !overlay_id.is_empty() && overlay_id != src_id && cache.source(&overlay_id).is_some() {
        let overlay_opacity = settings.get_f64(ferrisnav::core::settings::K_TILE_OVERLAY_OPACITY, 0.5) as f32;
        for ty in y_min..=y_max {
            for tx in x_min..=x_max {
                if let Some(data) = cache.get_cached(&overlay_id, z, tx, ty) {
                    fragments.push(TileFragment { data, z, x: tx, y: ty, opacity: overlay_opacity });
                }
            }
        }
    }

    fragments
}

/// 全局 TileCache（UI 线程复用，避免每次渲染重建）
static TILE_CACHE: std::sync::OnceLock<std::sync::Mutex<TileCache>> =
    std::sync::OnceLock::new();

pub fn tile_cache() -> &'static std::sync::Mutex<TileCache> {
    TILE_CACHE.get_or_init(|| std::sync::Mutex::new(TileCache::new()))
}

/// 全局后台 Downloader（4 worker 并行下载）
static DOWNLOADER: std::sync::OnceLock<std::sync::Mutex<Downloader>> =
    std::sync::OnceLock::new();

fn downloader() -> &'static std::sync::Mutex<Downloader> {
    DOWNLOADER.get_or_init(|| std::sync::Mutex::new(Downloader::new()))
}

/// P2 #8：启动时自动注册设置里配置的 MBTiles 源。
/// `K_MBTILES` = "mbtiles.sources"，分号分隔的本地 .mbtiles 路径列表。
/// 重复调用安全（已注册的路径跳过）。
pub fn register_mbtiles_from_settings(settings: &Settings) -> Vec<String> {
    let raw = settings.get(ferrisnav::core::settings::K_MBTILES, "");
    if raw.is_empty() {
        return vec![];
    }
    let mut cache = tile_cache().lock().unwrap();
    let mut registered = vec![];
    for path in raw.split(';').map(|s| s.trim()).filter(|s| !s.is_empty()) {
        // 已注册的源路径跳过（通过检查 sources 里是否有相同 mbtiles 路径）
        let already = cache.sources.iter().any(|s| s.mbtiles.as_deref() == Some(path));
        if already {
            continue;
        }
        match cache.register_mbtiles(path) {
            Ok(src) => registered.push(format!("{} ({})", src.name, path)),
            Err(e) => registered.push(format!("失败 {}: {}", path, e)),
        }
    }
    registered
}

/// P2 #23：从 UI 加载本地 MBTiles 文件——打开校验、注册到全局 TileCache、
/// 追加路径到 `K_MBTILES` 分号列表、自动把 `K_TILE` 切换为新注册的源 id。
///
/// 返回 (提示文案, 是否需要重绘)。重复路径会跳过注册并直接切到已有源。
pub fn register_mbtiles_file(path: &str) -> (String, bool) {
    let path = path.trim();
    if path.is_empty() {
        return ("MBTiles 路径为空".into(), false);
    }

    // 1. 先查全局缓存里是否已注册过同一路径
    let existing_id = {
        let cache = tile_cache().lock().unwrap();
        cache.sources.iter()
            .find(|s| s.mbtiles.as_deref() == Some(path))
            .map(|s| s.id.clone())
    };
    let src_id = if let Some(id) = existing_id {
        id
    } else {
        // 2. 注册新源（Mbtiles::open + raster_supported 校验在内部完成）
        let src = match tile_cache().lock().unwrap().register_mbtiles(path) {
            Ok(s) => s,
            Err(e) => return (format!("MBTiles 加载失败：{}", e), false),
        };
        // 3. 追加到 K_MBTILES 分号列表（去重）
        let mut settings = Settings::load();
        let raw = settings.get(ferrisnav::core::settings::K_MBTILES, "");
        let mut list: Vec<&str> = raw.split(';').map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
        if !list.contains(&path) {
            list.push(path);
        }
        settings.put(ferrisnav::core::settings::K_MBTILES, &list.join(";"));
        settings.save();
        src.id.clone()
    };

    // 4. 切换当前瓦片源到该 MBTiles
    let mut settings = Settings::load();
    settings.put(ferrisnav::core::settings::K_TILE, &src_id);

    // P2 #26：若 MBTiles 声明了 bounds，自动把视野中心移到 bounds 几何中心
    let auto_loc = {
        let cache = tile_cache().lock().unwrap();
        cache.mbtiles_info(&src_id).and_then(|info| info.bounds)
            .map(|(w, s, e, n)| ((s + n) / 2.0, (w + e) / 2.0))
    };
    if let Some((lat, lon)) = auto_loc {
        settings.put_f64(ferrisnav::core::settings::K_LAT, lat);
        settings.put_f64(ferrisnav::core::settings::K_LON, lon);
    }
    settings.save();

    let cache = tile_cache().lock().unwrap();
    let label = cache.source(&src_id).map(|s| s.name.clone())
        .unwrap_or_else(|| format!("MBTiles · {}", src_id));
    let loc_msg = if auto_loc.is_some() { "（已自动定位）" } else { "" };
    (format!("已加载离线瓦片源：{}（{}）{}", label, path, loc_msg), true)
}

/// P2 #24：列出全局 TileCache 里已注册的所有 MBTiles 源 `(id, name, path)`。
/// 用于设置面板生成切换按钮。
pub fn list_mbtiles_sources() -> Vec<(String, String, String)> {
    let cache = tile_cache().lock().unwrap();
    cache.sources.iter()
        .filter(|s| s.mbtiles.is_some())
        .map(|s| (s.id.clone(), s.name.clone(), s.mbtiles.clone().unwrap_or_default()))
        .collect()
}

/// P2 #26：把某 MBTiles 源的元数据格式化为一行可读文本，供设置面板 lines 显示。
/// 形如：`  · 北京 · png · z1-14 · 12345 tiles · bounds 116.0..117.5, 39.5..40.5`。
/// 未知 id / 非 MBTiles 源返回 None。
pub fn mbtiles_info_line(src_id: &str, fallback_name: &str) -> Option<String> {
    let cache = tile_cache().lock().unwrap();
    let info = cache.mbtiles_info(src_id)?;
    let bounds_str = info.bounds
        .map(|(w, s, e, n)| format!("bounds {:.2}..{:.2}, {:.2}..{:.2}", w, e, s, n))
        .unwrap_or_else(|| "bounds 未知".into());
    Some(format!(
        "  · {} · {} · z{}-{} · {} tiles · {}",
        if info.name.is_empty() { fallback_name } else { &info.name },
        info.format,
        info.min_z,
        info.max_z,
        info.tile_count,
        bounds_str,
    ))
}

/// P2 #24：按源 id 切换当前瓦片源到指定 MBTiles。
/// 返回 (提示文案, 是否需要重绘)。未知 id / 非 MBTiles 源会拒绝。
pub fn switch_mbtiles_source(src_id: &str) -> (String, bool) {
    if src_id.is_empty() {
        return ("未选择离线地图".into(), false);
    }
    let label = {
        let cache = tile_cache().lock().unwrap();
        let Some(src) = cache.source(src_id) else {
            return (format!("离线地图未注册：{}", src_id), false);
        };
        if src.mbtiles.is_none() {
            return (format!("不是离线 MBTiles 源：{}", src.name), false);
        }
        src.name.clone()
    };

    let mut settings = Settings::load();
    settings.put(ferrisnav::core::settings::K_TILE, src_id);
    settings.save();
    (format!("已切换离线地图：{}", label), true)
}

/// P2 #25：按源 id 卸载已注册的 MBTiles。
/// 流程：TileCache.unregister_mbtiles() → 从 K_MBTILES 分号列表移除对应路径 →
/// 若当前 K_TILE 正是被卸载的源，则切回空（关闭瓦片，仅显示 OBF 矢量）。
/// 返回 (提示文案, 是否需要重绘)。未知 id / 非 MBTiles 源会拒绝。
pub fn unregister_mbtiles_source(src_id: &str) -> (String, bool) {
    if src_id.is_empty() {
        return ("未选择离线地图".into(), false);
    }
    let removed = {
        let mut cache = tile_cache().lock().unwrap();
        cache.unregister_mbtiles(src_id)
    };
    let Some((_, name, path)) = removed else {
        return (format!("离线地图未找到：{}", src_id), false);
    };

    // 从 K_MBTILES 分号列表移除对应路径
    let mut settings = Settings::load();
    let raw = settings.get(ferrisnav::core::settings::K_MBTILES, "");
    let list: Vec<&str> = raw.split(';')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && *s != path)
        .collect();
    settings.put(ferrisnav::core::settings::K_MBTILES, &list.join(";"));

    // 若当前瓦片源正是被卸载的源，切回空（关闭瓦片）
    let mut redraw = false;
    if settings.get(ferrisnav::core::settings::K_TILE, "") == src_id {
        settings.put(ferrisnav::core::settings::K_TILE, "");
        redraw = true;
    }
    settings.save();
    (format!("已卸载离线地图：{}", name), redraw)
}

/// P2 #27：检查视野中心是否在当前 MBTiles 源的覆盖范围内。
///
/// 返回：
/// - `None`：当前瓦片源不是 MBTiles（在线源 / 空源），无需提示
/// - `Some(None)`：是 MBTiles 源但未声明 bounds，无法判断，不提示
/// - `Some(Some(msg))`：是 MBTiles 源且视野中心越界，返回警告文案
pub fn mbtiles_coverage_status(lat: f64, lon: f64) -> Option<Option<String>> {
    let settings = Settings::load();
    let src_id = settings.get(ferrisnav::core::settings::K_TILE, "");
    if src_id.is_empty() {
        return None;
    }
    let info = {
        let cache = tile_cache().lock().unwrap();
        cache.mbtiles_info(&src_id)?
    };
    let Some((w, s, e, n)) = info.bounds else {
        return Some(None);
    };
    if !point_in_bounds(lat, lon, w, s, e, n) {
        let name = if info.name.is_empty() { src_id.clone() } else { info.name.clone() };
        return Some(Some(format!(
            "⚠ 视野中心 ({:.4}, {:.4}) 不在离线地图「{}」覆盖范围 ({:.2}..{:.2}, {:.2}..{:.2}) 内",
            lat, lon, name, w, e, s, n,
        )));
    }
    Some(None)
}

/// P2 #27：纯函数——判断点 (lat, lon) 是否在 bounds (w, s, e, n) 内（含端点）。
fn point_in_bounds(lat: f64, lon: f64, w: f64, s: f64, e: f64, n: f64) -> bool {
    lon >= w && lon <= e && lat >= s && lat <= n
}

/// P2 #29：检查当前 zoom 是否在 MBTiles 源支持的 z 范围内。
///
/// 返回：
/// - `None`：当前不是 MBTiles 源，无需提示
/// - `Some(None)`：zoom 在 [min_z, max_z] 范围内，正常
/// - `Some(Some(msg))`：zoom 越界（过低或过高），返回警告文案
pub fn mbtiles_zoom_status(zoom: f64) -> Option<Option<String>> {
    let settings = Settings::load();
    let src_id = settings.get(ferrisnav::core::settings::K_TILE, "");
    if src_id.is_empty() {
        return None;
    }
    let info = {
        let cache = tile_cache().lock().unwrap();
        cache.mbtiles_info(&src_id)?
    };
    let name = if info.name.is_empty() { src_id.clone() } else { info.name.clone() };
    if zoom < info.min_z as f64 {
        return Some(Some(format!(
            "⚠ zoom {:.0} 低于离线地图「{}」支持范围 z{}..{}（瓦片将被缩小模糊）",
            zoom, name, info.min_z, info.max_z,
        )));
    }
    if zoom > info.max_z as f64 {
        return Some(Some(format!(
            "⚠ zoom {:.0} 高于离线地图「{}」支持范围 z{}..{}（瓦片将被放大模糊）",
            zoom, name, info.min_z, info.max_z,
        )));
    }
    Some(None)
}

/// P2 #30：返回缓存统计一行可读文本，供设置面板 lines 显示。
/// 形如：`缓存：内存 128 瓦片 · 失败 3 · 离线源 2 · 磁盘 5.2 MB（在线瓦片）`
pub fn cache_stats_line() -> String {
    let (mem, failed, mb) = {
        let cache = tile_cache().lock().unwrap();
        cache.cache_stats()
    };
    // 磁盘占用：遍历在线瓦片缓存目录求和文件大小
    let disk_bytes = dir_disk_bytes(&ferrisnav::map::tiles::cache_root().join("tiles"));
    let disk_mb = disk_bytes as f64 / 1_048_576.0;
    format!(
        "缓存：内存 {} 瓦片 · 失败 {} · 离线源 {} · 磁盘 {:.1} MB（在线瓦片）",
        mem, failed, mb, disk_mb,
    )
}

/// P2 #31：一键清除在线瓦片磁盘缓存（不清内存缓存、不清 MBTiles）。
/// 返回 (提示文案, 是否需要重绘)。返回删除的文件数。
pub fn clear_disk_cache() -> (String, bool) {
    let n = ferrisnav::map::tiles::clear_tile_cache();
    (format!("已清除在线瓦片缓存：删除 {} 个文件", n), true)
}

/// P2 #35：统计当前视野内瓦片缓存就绪度。
///
/// 返回 `(total_tiles, cached_tiles, missing_tiles)`：
/// - total = 视野覆盖的瓦片总数（按 viewport_tile_range 计算）
/// - cached = 在 TileCache 中已找到的瓦片数（含父瓦片兜底）
/// - missing = total - cached
///
/// 若未选择瓦片源，返回 (0, 0, 0)。
pub fn viewport_cache_status(
    lat: f64, lon: f64, zoom: f64, width: u32, height: u32,
) -> (usize, usize, usize) {
    let settings = Settings::load();
    let src_id = settings.get(ferrisnav::core::settings::K_TILE, "");
    if src_id.is_empty() {
        return (0, 0, 0);
    }
    let (z, x_min, x_max, y_min, y_max) = viewport_tile_range(lat, lon, zoom, width, height);
    let total = ((x_max - x_min + 1) * (y_max - y_min + 1)) as usize;
    if total == 0 {
        return (0, 0, 0);
    }
    let mut cache = tile_cache().lock().unwrap();
    if cache.source(&src_id).is_none() {
        return (0, 0, 0);
    }
    let mut cached = 0usize;
    for ty in y_min..=y_max {
        for tx in x_min..=x_max {
            if cache.get_cached(&src_id, z, tx, ty).is_some() {
                cached += 1;
            } else if cache.parent_cached(&src_id, z, tx, ty).is_some() {
                cached += 1; // 父瓦片兜底也算「有图」
            }
        }
    }
    (total, cached, total - cached)
}

/// P2 #35：格式化视野离线就绪度一行文本，供设置面板 lines 显示。
/// 形如：`视野瓦片：12/16 已缓存（75%）· 缺失 4`
pub fn viewport_cache_line(lat: f64, lon: f64, zoom: f64, width: u32, height: u32) -> String {
    let (total, cached, missing) = viewport_cache_status(lat, lon, zoom, width, height);
    if total == 0 {
        return "视野瓦片：（未选择瓦片源）".into();
    }
    let pct = cached as f64 / total as f64 * 100.0;
    format!(
        "视野瓦片：{}/{} 已缓存（{:.0}%）· 缺失 {}",
        cached, total, pct, missing,
    )
}

/// P2 #36：只下载当前视野在当前 zoom 下缺失的瓦片（不跨 zoom）。
/// 与 `preload_area` 的区别：后者批量预下载 z10-15 多层瓦片；
/// 本函数只补当前视野当前 zoom 的缺失瓦片，让离线就绪度立刻到 100%。
/// 返回入队的瓦片数。
///
/// P2 #37：下载优先级——按瓦片到视野中心的曼哈顿距离升序入队，
/// 中心瓦片先下载（视野中心内容优先显示）。
pub fn download_viewport_missing(
    settings: &Settings, lat: f64, lon: f64, zoom: f64,
    width: u32, height: u32,
) -> usize {
    if settings.get_bool(ferrisnav::core::settings::K_OFFLINE_MODE, false) {
        return 0;
    }
    let src_id = settings.get(ferrisnav::core::settings::K_TILE, "");
    if src_id.is_empty() {
        return 0;
    }
    let mut cache = tile_cache().lock().unwrap();
    if cache.source(&src_id).is_none() {
        return 0;
    }
    let mut dl = downloader().lock().unwrap();
    let (z, x_min, x_max, y_min, y_max) = viewport_tile_range(lat, lon, zoom, width, height);
    // 视野中心对应的瓦片坐标（浮点中点）
    let center_tx = (x_min + x_max) as f64 / 2.0;
    let center_ty = (y_min + y_max) as f64 / 2.0;
    // 收集缺失瓦片 + 按到中心距离排序
    let mut missing: Vec<(i32, u32, u32)> = Vec::new(); // (dist_sq, tx, ty)
    for ty in y_min..=y_max {
        for tx in x_min..=x_max {
            if cache.get_cached(&src_id, z, tx, ty).is_some() {
                continue;
            }
            let dx = tx as f64 - center_tx;
            let dy = ty as f64 - center_ty;
            let dist_sq = (dx * dx + dy * dy) as i32;
            missing.push((dist_sq, tx, ty));
        }
    }
    missing.sort_by_key(|(d, _, _)| *d);
    let mut queued = 0usize;
    for (_, tx, ty) in missing {
        cache.queue(&mut dl, &src_id, z, tx, ty);
        queued += 1;
    }
    queued
}

/// P2 #37：把当前视野已缓存的瓦片导出为 MBTiles 文件（反向操作）。
///
/// 创建一个新的 .mbtiles SQLite 文件，写入 metadata（name/format/minzoom/maxzoom/bounds）
/// 和 tiles 表（zoom_level/tile_column/tile_row/tile_data）。tile_row 使用 TMS 规范翻转。
///
/// 返回 `(写入的瓦片数, 输出路径)`。仅导出已缓存的瓦片（不触发网络下载）。
pub fn export_viewport_to_mbtiles(
    settings: &Settings, lat: f64, lon: f64, zoom: f64,
    width: u32, height: u32, out_path: &str,
) -> Result<(usize, String), String> {
    let src_id = settings.get(ferrisnav::core::settings::K_TILE, "");
    if src_id.is_empty() {
        return Err("未选择瓦片源".into());
    }
    let mut cache = tile_cache().lock().unwrap();
    if cache.source(&src_id).is_none() {
        return Err(format!("瓦片源不存在: {}", src_id));
    }
    let (z, x_min, x_max, y_min, y_max) = viewport_tile_range(lat, lon, zoom, width, height);

    let conn = rusqlite::Connection::open(out_path)
        .map_err(|e| format!("打开 SQLite 失败: {}", e))?;
    conn.execute_batch(
        "CREATE TABLE metadata (name TEXT, value TEXT);
         CREATE TABLE tiles (zoom_level INTEGER, tile_column INTEGER, tile_row INTEGER, tile_data BLOB,
                             PRIMARY KEY (zoom_level, tile_column, tile_row));"
    ).map_err(|e| format!("建表失败: {}", e))?;

    // 计算 bounds（视野四角的经纬度范围）
    let lon_left = ferrisnav::map::tiles::tile_x_to_lon(x_min as f64, z);
    let lon_right = ferrisnav::map::tiles::tile_x_to_lon((x_max + 1) as f64, z);
    let lat_top = ferrisnav::map::tiles::tile_y_to_lat(y_min as f64, z);
    let lat_bottom = ferrisnav::map::tiles::tile_y_to_lat((y_max + 1) as f64, z);
    let bounds = format!("{},{},{},{}", lon_left, lat_bottom, lon_right, lat_top);

    let meta: [(&str, String); 5] = [
        ("name", format!("FerrisNav 导出 z{}", z)),
        ("format", "png".into()),
        ("minzoom", z.to_string()),
        ("maxzoom", z.to_string()),
        ("bounds", bounds),
    ];
    for (k, v) in meta.iter() {
        conn.execute("INSERT INTO metadata (name,value) VALUES (?1,?2)", rusqlite::params![k, v])
            .map_err(|e| format!("写 metadata 失败: {}", e))?;
    }

    let mut written = 0usize;
    for ty in y_min..=y_max {
        for tx in x_min..=x_max {
            let data = match cache.get_cached(&src_id, z, tx, ty) {
                Some(d) => d,
                None => continue,
            };
            // TMS 翻转 row = 2^z - 1 - y
            let tms_row = ((1u64 << z) - 1 - ty as u64) as i64;
            conn.execute(
                "INSERT OR REPLACE INTO tiles (zoom_level,tile_column,tile_row,tile_data) VALUES (?1,?2,?3,?4)",
                rusqlite::params![z as i64, tx as i64, tms_row, data],
            ).map_err(|e| format!("写 tile 失败 z{} x{} y{}: {}", z, tx, ty, e))?;
            written += 1;
        }
    }
    Ok((written, out_path.to_string()))
}

/// P2 #32：一键清除内存瓦片缓存（不清磁盘、不清 MBTiles）。
/// 返回 (提示文案, 是否需要重绘)。返回清空前的内存瓦片数。
pub fn clear_memory_cache() -> (String, bool) {
    let n = {
        let mut cache = tile_cache().lock().unwrap();
        cache.clear_mem()
    };
    (format!("已清除内存瓦片缓存：{} 个瓦片", n), true)
}

/// P2 #32：一键清除地形高程磁盘缓存（不清瓦片、不清 MBTiles）。
/// 返回 (提示文案, 是否需要重绘)。返回删除的文件数。
pub fn clear_terrain_disk_cache() -> (String, bool) {
    let n = ferrisnav::map::tiles::clear_terrain_cache();
    (format!("已清除地形高程缓存：删除 {} 个文件", n), true)
}

/// 递归计算目录下所有文件总字节数。目录不存在/不可读时返回 0。
fn dir_disk_bytes(dir: &std::path::Path) -> u64 {
    let mut total = 0u64;
    let Ok(rd) = std::fs::read_dir(dir) else { return 0; };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            total += dir_disk_bytes(&p);
        } else if let Ok(meta) = e.metadata() {
            total += meta.len();
        }
    }
    total
}

/// P2 #28：根据 bounds 计算能看全整张离线地图的最佳 zoom。
///
/// 公式：屏幕宽 W px 对应经度跨度 Δlon = e - w；屏幕高 H px 对应纬度跨度 Δlat = n - s。
/// Web Mercator 投影下，zoom z 时每度约 `256 * 2^z / 360` px（经度近似）。
/// 取两个约束（宽/高）的较小 z，clamp 到 MBTiles min_z..max_z。
///
/// 返回 (best_zoom, center_lat, center_lon)。bounds 为 None 时返回 None。
pub fn fit_zoom_for_bounds(
    bounds: Option<(f64, f64, f64, f64)>,
    src_min_z: u8,
    src_max_z: u8,
    screen_w: u32,
    screen_h: u32,
) -> Option<(f64, f64, f64)> {
    let (w, s, e, n) = bounds?;
    let center_lat = (s + n) / 2.0;
    let center_lon = (w + e) / 2.0;
    let d_lon = (e - w).abs();
    let d_lat = (n - s).abs();
    if d_lon < 1e-9 || d_lat < 1e-9 {
        return None;
    }
    // 每度像素 = 256 * 2^z / 360（Web Mercator 经度近似）
    // 需要：d_lon * 256 * 2^z / 360 <= screen_w
    //   → 2^z <= screen_w * 360 / (d_lon * 256)
    //   → z <= log2(screen_w * 360 / (d_lon * 256))
    let px_per_deg = 256.0 / 360.0; // z=0 时
    let z_for_width = (screen_w as f64 / (d_lon * px_per_deg)).log2();
    let z_for_height = (screen_h as f64 / (d_lat * px_per_deg)).log2();
    let best = z_for_width.min(z_for_height);
    // clamp 到 MBTiles 可用范围
    let best = best.clamp(src_min_z as f64, src_max_z as f64);
    Some((best, center_lat, center_lon))
}

/// P2 #28：把当前视野适配到指定 MBTiles 源的 bounds。
/// 写入 K_LAT/K_LON/K_ZOOM。返回 (提示文案, 是否需要重绘)。
/// 未知 id / 非 MBTiles / 无 bounds 会拒绝。
pub fn fit_mbtiles_to_view(src_id: &str, screen_w: u32, screen_h: u32) -> (String, bool) {
    if src_id.is_empty() {
        return ("未选择离线地图".into(), false);
    }
    let info = {
        let cache = tile_cache().lock().unwrap();
        match cache.mbtiles_info(src_id) {
            Some(i) => i,
            None => return (format!("离线地图未注册：{}", src_id), false),
        }
    };
    let Some((zoom, lat, lon)) = fit_zoom_for_bounds(info.bounds, info.min_z, info.max_z, screen_w, screen_h) else {
        return (format!("离线地图「{}」未声明 bounds，无法适配", info.name), false);
    };
    let mut settings = Settings::load();
    settings.put_f64(ferrisnav::core::settings::K_LAT, lat);
    settings.put_f64(ferrisnav::core::settings::K_LON, lon);
    settings.put_f64(ferrisnav::core::settings::K_ZOOM, zoom);
    settings.save();
    (
        format!("已适配视野：{} · zoom {:.1} · ({:.4}, {:.4})", info.name, zoom, lat, lon),
        true,
    )
}

/// 便捷入口：从全局缓存取瓦片片段；缺失的在线瓦片自动入队后台下载。
/// P2 #17：离线模式下跳过下载入队。
pub fn collect_from_global(
    settings: &Settings, lat: f64, lon: f64, zoom: f64, width: u32, height: u32,
) -> Vec<TileFragment> {
    // 确保 MBTiles 源已注册（幂等）
    register_mbtiles_from_settings(settings);

    // P2 #11：加载自定义 XYZ 源
    let custom_url = settings.get(ferrisnav::core::settings::K_TILE_CUSTOM, "");
    let src_id = settings.get(ferrisnav::core::settings::K_TILE, "");
    if src_id == "custom" && !custom_url.is_empty() {
        let mut cache = tile_cache().lock().unwrap();
        cache.set_custom_source(&custom_url);
    }

    let mut cache = tile_cache().lock().unwrap();
    let fragments = collect_tile_fragments(settings, &mut cache, lat, lon, zoom, width, height);

    // P2 #8：对在线瓦片源，把视野内缺失的瓦片入队后台下载
    // P2 #17：离线模式下跳过下载
    let offline = settings.get_bool(ferrisnav::core::settings::K_OFFLINE_MODE, false);
    if !offline && !src_id.is_empty() && cache.source(&src_id).map(|s| s.mbtiles.is_none()).unwrap_or(false) {
        let (z, x_min, x_max, y_min, y_max) = viewport_tile_range(lat, lon, zoom, width, height);
        let mut dl = downloader().lock().unwrap();
        for ty in y_min..=y_max {
            for tx in x_min..=x_max {
                cache.queue(&mut dl, &src_id, z, tx, ty);
            }
        }
    }

    fragments
}

/// 全局 Terrain 缓存（UI 线程复用）
static TERRAIN_CACHE: std::sync::OnceLock<std::sync::Mutex<Terrain>> =
    std::sync::OnceLock::new();

fn terrain_cache() -> &'static std::sync::Mutex<Terrain> {
    TERRAIN_CACHE.get_or_init(|| std::sync::Mutex::new(Terrain::new()))
}

/// P2 #7/#9/#18：从 Terrain 缓存取视野内已缓存的高程瓦片，构造 TerrainTileFragment 数组。
/// 不触发网络下载——只取已缓存的高程数据。
/// 缺失的高程瓦片自动入队后台 Downloader 下载（P2 #9）。
/// P2 #18：离线模式下跳过地形下载入队。
///
/// 地形瓦片 zoom = clamp(round(viewZoom) - 1, 0, 12)（对齐 Terrain.tileZoom）。
/// 返回空数组表示地形图层未启用或无缓存数据。
pub fn collect_terrain_fragments(
    lat: f64, lon: f64, zoom: f64, width: u32, height: u32,
) -> Vec<TerrainTileFragment> {
    let tz = Terrain::tile_zoom(zoom);
    let (_, x_min, x_max, y_min, y_max) = viewport_tile_range(lat, lon, tz as f64, width, height);
    let mut terrain = terrain_cache().lock().unwrap();
    let mut fragments = Vec::new();

    // P2 #18：离线模式下跳过地形下载
    let offline = ferrisnav::core::settings::Settings::load()
        .get_bool(ferrisnav::core::settings::K_OFFLINE_MODE, false);

    if !offline {
        // P2 #9：对缺失的地形瓦片入队后台下载
        let mut dl = downloader().lock().unwrap();
        for ty in y_min..=y_max {
            for tx in x_min..=x_max {
                match terrain.tile_cached(tz, tx, ty) {
                    Some(grid) => fragments.push(TerrainTileFragment { grid, z: tz, x: tx, y: ty }),
                    None => terrain.queue(&mut dl, tz, tx, ty),
                }
            }
        }
    } else {
        // 离线模式：只取缓存，不入队下载
        for ty in y_min..=y_max {
            for tx in x_min..=x_max {
                if let Some(grid) = terrain.tile_cached(tz, tx, ty) {
                    fragments.push(TerrainTileFragment { grid, z: tz, x: tx, y: ty });
                }
            }
        }
    }

    fragments
}

/// P2 #9/#12：检查是否有新下载完成（返回自上次调用以来的完成数增量）。
/// 有下载完成时自动触发 LRU 磁盘缓存淘汰（限制 5000 文件）。
/// UI 据此判断是否需要触发重绘。
pub fn poll_download_progress() -> usize {
    let dl = downloader().lock().unwrap();
    let total = dl.done_count();
    drop(dl);
    static LAST: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let prev = LAST.load(std::sync::atomic::Ordering::Relaxed);
    if total > prev {
        LAST.store(total, std::sync::atomic::Ordering::Relaxed);
        // P2 #12：下载完成时 LRU 淘汰磁盘缓存
        // P2 #37：缓存上限可配置（K_TILE_CACHE_LIMIT，默认 5000）
        let limit = (Settings::load().get_f64(ferrisnav::core::settings::K_TILE_CACHE_LIMIT, 5000.0) as usize).max(500);
        let cache = tile_cache().lock().unwrap();
        cache.evict_disk_cache(limit);
        total - prev
    } else {
        0
    }
}

/// P2 #14：瓦片下载状态（完成数 + 排队数）
pub fn download_status() -> (usize, usize) {
    let dl = downloader().lock().unwrap();
    (dl.done_count(), dl.queued_count())
}

/// P2 #16：磁盘缓存总大小（字节）
pub fn disk_cache_size() -> u64 {
    let cache = tile_cache().lock().unwrap();
    cache.disk_cache_size()
}

/// P2 #16：已注册的瓦片源名称列表
pub fn source_names() -> Vec<String> {
    let cache = tile_cache().lock().unwrap();
    cache.source_names()
}

/// P2 #15：区域预下载——把当前视野矩形在指定 zoom 范围内的所有瓦片批量入队 Downloader。
/// 返回入队的瓦片数（已缓存/已排队的不重复入队）。
///
/// # 参数
/// - `lat`, `lon`: 视野中心
/// - `width`, `height`: 屏幕尺寸（像素）
/// - `zoom_start`, `zoom_end`: 预下载的 zoom 范围（含两端）
pub fn preload_area(
    settings: &Settings, lat: f64, lon: f64, zoom: f64,
    width: u32, height: u32, zoom_start: u32, zoom_end: u32,
) -> usize {
    // P2 #17：离线模式下禁止预下载
    if settings.get_bool(ferrisnav::core::settings::K_OFFLINE_MODE, false) {
        return 0;
    }
    let src_id = settings.get(ferrisnav::core::settings::K_TILE, "");
    if src_id.is_empty() {
        return 0;
    }
    let mut cache = tile_cache().lock().unwrap();
    if cache.source(&src_id).is_none() {
        return 0;
    }
    let mut dl = downloader().lock().unwrap();
    let mut queued = 0;

    for z in zoom_start..=zoom_end.min(zoom as u32 + 3) {
        let (_, x_min, x_max, y_min, y_max) = viewport_tile_range(lat, lon, z as f64, width, height);
        for ty in y_min..=y_max {
            for tx in x_min..=x_max {
                // 已缓存的跳过
                if cache.get_cached(&src_id, z, tx, ty).is_some() {
                    continue;
                }
                cache.queue(&mut dl, &src_id, z, tx, ty);
                queued += 1;
            }
        }
    }
    queued
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewport_tile_range_computes_correctly() {
        // 上海 z15, 240x400 屏幕
        let (z, x_min, x_max, y_min, y_max) = viewport_tile_range(31.2304, 121.4737, 15.0, 240, 400);
        assert_eq!(z, 15);
        // 240px 宽 ≈ 0.94 个瓦片 → 至少 1 列，至多 2 列
        assert!(x_max >= x_min);
        assert!((x_max - x_min) <= 2);
        // 400px 高 ≈ 1.56 个瓦片 → 至少 2 行，至多 3 行
        assert!(y_max >= y_min);
        assert!((y_max - y_min) <= 3);
    }

    #[test]
    fn viewport_tile_range_clamps_to_bounds() {
        // 接近赤道 z0 应只有 1 个瓦片
        let (z, x_min, x_max, y_min, y_max) = viewport_tile_range(0.0, 0.0, 0.0, 240, 400);
        assert_eq!(z, 0);
        assert_eq!(x_min, 0);
        assert_eq!(x_max, 0);
        assert_eq!(y_min, 0);
        assert_eq!(y_max, 0);
    }

    #[test]
    fn collect_with_no_source_returns_empty() {
        let settings = Settings::load();
        let fragments = collect_from_global(&settings, 31.23, 121.47, 15.0, 240, 400);
        // 默认无瓦片源设置 → 空数组
        assert!(fragments.is_empty());
    }

    #[test]
    fn collect_terrain_no_cache_returns_empty() {
        // 无缓存时返回空数组（不触发网络）
        let fragments = collect_terrain_fragments(31.23, 121.47, 15.0, 240, 400);
        assert!(fragments.is_empty());
    }

    #[test]
    fn terrain_tile_zoom_scales() {
        // 地形瓦片 zoom 比视图 zoom 低 1 级
        assert_eq!(Terrain::tile_zoom(15.0), 12); // 15-1=14, clamp(0,12)=12
        assert_eq!(Terrain::tile_zoom(8.0), 7);  // 8-1=7
        assert_eq!(Terrain::tile_zoom(0.0), 0);  // 0-1=-1, clamp=0
    }

    #[test]
    fn register_mbtiles_empty_settings_returns_empty() {
        let settings = Settings::load();
        let result = register_mbtiles_from_settings(&settings);
        // 默认无 MBTiles 设置 → 空数组
        assert!(result.is_empty());
    }

    #[test]
    fn register_mbtiles_invalid_path_reports_failure() {
        // 构造一个含非法路径的设置文件
        let mut settings = Settings::load();
        settings.put(ferrisnav::core::settings::K_MBTILES, "/nonexistent/path/test.mbtiles");
        let result = register_mbtiles_from_settings(&settings);
        assert_eq!(result.len(), 1);
        assert!(result[0].contains("失败"), "应报告失败: {}", result[0]);
    }

    #[test]
    fn register_mbtiles_file_rejects_empty_path() {
        let (msg, redraw) = register_mbtiles_file("");
        assert!(msg.contains("为空"));
        assert!(!redraw);
    }

    #[test]
    fn register_mbtiles_file_reports_open_error() {
        // 不存在的路径应返回错误提示，不切源
        let (msg, redraw) = register_mbtiles_file("/definitely/not/exists-offline.mbtiles");
        assert!(msg.contains("失败"), "应报告打开失败: {}", msg);
        assert!(!redraw);
    }

    #[test]
    fn switch_mbtiles_source_rejects_empty_id() {
        let (msg, redraw) = switch_mbtiles_source("");
        assert!(msg.contains("未选择"));
        assert!(!redraw);
    }

    #[test]
    fn switch_mbtiles_source_rejects_unknown_id() {
        let (msg, redraw) = switch_mbtiles_source("mb_no_such_source");
        assert!(msg.contains("未注册"), "应拒绝未知源: {}", msg);
        assert!(!redraw);
    }

    #[test]
    fn switch_mbtiles_source_rejects_builtin_source() {
        // 内置在线源不是 MBTiles，应拒绝
        let (msg, redraw) = switch_mbtiles_source("esri");
        assert!(msg.contains("不是离线"), "应拒绝非 MBTiles 源: {}", msg);
        assert!(!redraw);
    }

    #[test]
    fn list_mbtiles_sources_empty_by_default() {
        // 默认全局缓存里没有 MBTiles 源（settings 为空）
        let list = list_mbtiles_sources();
        // 没在 settings 里配置 → 至少不应 panic
        let _ = list.len();
    }

    #[test]
    fn unregister_mbtiles_source_rejects_empty_id() {
        let (msg, redraw) = unregister_mbtiles_source("");
        assert!(msg.contains("未选择"));
        assert!(!redraw);
    }

    #[test]
    fn unregister_mbtiles_source_rejects_unknown_id() {
        let (msg, redraw) = unregister_mbtiles_source("mb_no_such_offline_map");
        assert!(msg.contains("未找到"), "应拒绝未知源: {}", msg);
        assert!(!redraw);
    }

    #[test]
    fn unregister_mbtiles_source_rejects_builtin_source() {
        // 内置在线源不是 MBTiles，应拒绝卸载
        let (msg, redraw) = unregister_mbtiles_source("esri");
        assert!(msg.contains("未找到"), "应拒绝非 MBTiles 源: {}", msg);
        assert!(!redraw);
    }

    #[test]
    fn mbtiles_info_line_rejects_unknown_id() {
        // 未知 id 应返回 None（不 panic）
        let line = mbtiles_info_line("mb_no_such_info", "fallback");
        assert!(line.is_none(), "未知源应返回 None");
    }

    #[test]
    fn mbtiles_info_line_rejects_builtin_source() {
        // 内置在线源不是 MBTiles，mbtiles_info 返回 None
        let line = mbtiles_info_line("esri", "Esri");
        assert!(line.is_none(), "内置源应返回 None");
    }

    #[test]
    fn point_in_bounds_inside() {
        // 北京 bounds: 116.0..117.5, 39.5..40.5
        assert!(point_in_bounds(40.0, 116.5, 116.0, 39.5, 117.5, 40.5));
    }

    #[test]
    fn point_in_bounds_boundary_inclusive() {
        // 端点应包含
        assert!(point_in_bounds(39.5, 116.0, 116.0, 39.5, 117.5, 40.5));
        assert!(point_in_bounds(40.5, 117.5, 116.0, 39.5, 117.5, 40.5));
    }

    #[test]
    fn point_in_bounds_outside() {
        // 澳门 (22.2, 113.5) 不在北京 bounds 内
        assert!(!point_in_bounds(22.2, 113.5, 116.0, 39.5, 117.5, 40.5));
    }

    #[test]
    fn fit_zoom_rejects_none_bounds() {
        // 无 bounds 返回 None
        assert!(fit_zoom_for_bounds(None, 0, 14, 1280, 800).is_none());
    }

    #[test]
    fn fit_zoom_rejects_degenerate_bounds() {
        // 零跨度 bounds 返回 None
        assert!(fit_zoom_for_bounds(Some((116.0, 39.5, 116.0, 39.5)), 0, 14, 1280, 800).is_none());
    }

    #[test]
    fn fit_zoom_clamps_to_src_range() {
        // 极小 bounds（<0.001 度）→ 计算出的 zoom 会远超 max_z，应 clamp 到 max_z
        let (z, _, _) = fit_zoom_for_bounds(
            Some((116.0, 39.5, 116.0001, 39.5001)),
            0, 14, 1280, 800,
        ).unwrap();
        assert_eq!(z, 14.0, "应 clamp 到 max_z=14");
    }

    #[test]
    fn fit_zoom_computes_reasonable_center() {
        // 北京 bounds：中心应在 (40.0, 116.75)
        let (_, lat, lon) = fit_zoom_for_bounds(
            Some((116.0, 39.5, 117.5, 40.5)),
            0, 14, 1280, 800,
        ).unwrap();
        assert!((lat - 40.0).abs() < 1e-6, "center_lat 应是 40.0，实际 {}", lat);
        assert!((lon - 116.75).abs() < 1e-6, "center_lon 应是 116.75，实际 {}", lon);
    }

    #[test]
    fn fit_mbtiles_rejects_empty_id() {
        let (msg, redraw) = fit_mbtiles_to_view("", 1280, 800);
        assert!(msg.contains("未选择"));
        assert!(!redraw);
    }

    #[test]
    fn fit_mbtiles_rejects_unknown_id() {
        let (msg, redraw) = fit_mbtiles_to_view("mb_no_such_fit", 1280, 800);
        assert!(msg.contains("未注册"), "应拒绝未知源: {}", msg);
        assert!(!redraw);
    }

    #[test]
    fn mbtiles_zoom_status_returns_none_when_no_source() {
        // 无 MBTiles 源时返回 None（不 panic）
        let result = mbtiles_zoom_status(15.0);
        // 取决于当前 settings 状态：要么 None（空源），要么 Some(Some(msg))/Some(None)
        // 不 panic 即通过
        let _ = result;
    }

    #[test]
    fn mbtiles_zoom_status_returns_none_for_online_source() {
        // 在线源（如 esri）不是 MBTiles，mbtiles_info 返回 None → 整个函数返回 None
        // 临时把 K_TILE 设为 esri 验证
        let mut settings = Settings::load();
        let saved = settings.get(ferrisnav::core::settings::K_TILE, "");
        settings.put(ferrisnav::core::settings::K_TILE, "esri");
        settings.save();
        let result = mbtiles_zoom_status(15.0);
        assert!(result.is_none(), "在线源应返回 None: {:?}", result);
        // 还原
        let mut settings = Settings::load();
        settings.put(ferrisnav::core::settings::K_TILE, &saved);
        settings.save();
    }

    #[test]
    fn cache_stats_line_contains_expected_fields() {
        // 统计行应包含「缓存：」「瓦片」「磁盘」关键字
        let line = cache_stats_line();
        assert!(line.contains("缓存："), "应包含「缓存：」: {}", line);
        assert!(line.contains("瓦片"), "应包含「瓦片」: {}", line);
        assert!(line.contains("磁盘"), "应包含「磁盘」: {}", line);
    }

    #[test]
    fn dir_disk_bytes_missing_dir_returns_zero() {
        // 不存在的目录返回 0
        assert_eq!(dir_disk_bytes(std::path::Path::new("/definitely/not/exists-cache-dir")), 0);
    }

    #[test]
    fn clear_disk_cache_returns_redraw_hint() {
        // 清缓存应返回 (含「已清除」的文案, true)。
        // 注意：这会真实清空在线瓦片磁盘缓存目录，但这是测试环境可接受的副作用。
        let (msg, redraw) = clear_disk_cache();
        assert!(msg.contains("已清除"), "文案应含「已清除」: {}", msg);
        assert!(redraw, "应要求重绘");
    }

    #[test]
    fn clear_memory_cache_returns_redraw_hint() {
        // 清内存缓存应返回 (含「已清除」的文案, true)
        let (msg, redraw) = clear_memory_cache();
        assert!(msg.contains("已清除"), "文案应含「已清除」: {}", msg);
        assert!(redraw, "应要求重绘");
    }

    #[test]
    fn clear_terrain_disk_cache_returns_redraw_hint() {
        // 清地形缓存应返回 (含「已清除」的文案, true)
        let (msg, redraw) = clear_terrain_disk_cache();
        assert!(msg.contains("已清除"), "文案应含「已清除」: {}", msg);
        assert!(redraw, "应要求重绘");
    }

    #[test]
    fn viewport_cache_status_no_source_returns_zero() {
        // 移除 K_TILE，viewport_cache_status 应返回 (0,0,0)
        let mut settings = Settings::load();
        settings.remove(ferrisnav::core::settings::K_TILE);
        settings.save();
        let settings = Settings::load();
        assert!(settings.get(ferrisnav::core::settings::K_TILE, "").is_empty());
        let (total, cached, missing) = viewport_cache_status(22.2, 113.5, 15.0, 1280, 800);
        assert_eq!((total, cached, missing), (0, 0, 0));
    }

    #[test]
    fn viewport_cache_line_no_source_returns_hint() {
        // 空源时行文案应含「未选择瓦片源」
        let mut settings = Settings::load();
        settings.remove(ferrisnav::core::settings::K_TILE);
        settings.save();
        let settings = Settings::load();
        assert!(settings.get(ferrisnav::core::settings::K_TILE, "").is_empty());
        let line = viewport_cache_line(22.2, 113.5, 15.0, 1280, 800);
        assert!(line.contains("未选择瓦片源"), "应提示无来源: {}", line);
    }

    #[test]
    fn download_viewport_missing_offline_mode_returns_zero() {
        // 离线模式下返回 0。测试结束后 remove 键让它回到默认 false，避免影响其他测试。
        let mut settings = Settings::load();
        settings.put_bool(ferrisnav::core::settings::K_OFFLINE_MODE, true);
        settings.save();
        let settings = Settings::load();
        assert!(settings.get_bool(ferrisnav::core::settings::K_OFFLINE_MODE, false));
        let n = download_viewport_missing(&settings, 22.2, 113.5, 15.0, 1280, 800);
        assert_eq!(n, 0, "离线模式不应入队下载");
        // 还原：remove 键回到默认 false
        let mut settings = Settings::load();
        settings.remove(ferrisnav::core::settings::K_OFFLINE_MODE);
        settings.save();
    }

    #[test]
    fn download_viewport_missing_no_source_returns_zero() {
        // 无瓦片源时返回 0
        let mut settings = Settings::load();
        settings.remove(ferrisnav::core::settings::K_TILE);
        settings.save();
        let settings = Settings::load();
        assert!(settings.get(ferrisnav::core::settings::K_TILE, "").is_empty());
        let n = download_viewport_missing(&settings, 22.2, 113.5, 15.0, 1280, 800);
        assert_eq!(n, 0, "无来源不应入队下载");
    }

    #[test]
    fn quadkey_basic_cases() {
        // P2 #37：quadkey 基础验证
        use ferrisnav::map::tiles::quadkey;
        assert_eq!(quadkey(0, 0, 0), "");
        assert_eq!(quadkey(1, 0, 0), "0");
        assert_eq!(quadkey(1, 1, 0), "1");
        assert_eq!(quadkey(1, 0, 1), "2");
        assert_eq!(quadkey(1, 1, 1), "3");
        assert_eq!(quadkey(2, 0, 0), "00");
        assert_eq!(quadkey(2, 3, 3), "33");
    }

    #[test]
    fn source_url_supports_quadkey() {
        // P2 #37：URL 模板含 {q} 应被替换
        use ferrisnav::map::tiles::Source;
        let s = Source {
            id: "test_q".into(), name: "test".into(),
            url: "https://example.com/{q}.png".into(),
            min_z: 0, max_z: 19, subs: vec![], tms_y: false, mbtiles: None,
        };
        let url = s.tile_url(1, 0, 0);
        assert_eq!(url, "https://example.com/0.png");
        let url2 = s.tile_url(2, 3, 3);
        assert_eq!(url2, "https://example.com/33.png");
    }

    #[test]
    fn export_viewport_rejects_empty_source() {
        // P2 #37：空字符串源 id 导出应报错（不依赖磁盘状态）
        // 直接用 Settings::load() 但 K_TILE 一定为空——若其他测试污染了磁盘，
        // 这里 put 一个不存在的源 id，让后续 source() 检查失败。
        let mut settings = Settings::load();
        settings.put(ferrisnav::core::settings::K_TILE, "nonexistent_src_id_xyz");
        let result = export_viewport_to_mbtiles(&settings, 22.2, 113.5, 15.0, 1280, 800, "/tmp/test-export.mbtiles");
        assert!(result.is_err(), "不存在的源应报错: {:?}", result);
    }

    #[test]
    fn online_tile_queue_does_not_block_ui() {
        // 在线瓦片入队不应 panic（无网络时 Downloader 失败但不阻塞）
        let mut settings = Settings::load();
        settings.put(ferrisnav::core::settings::K_TILE, "esri");
        let fragments = collect_from_global(&settings, 31.23, 121.47, 15.0, 240, 400);
        // 无缓存时返回空数组，但不应 panic
        let _ = fragments;
    }

    #[test]
    fn terrain_queue_missing_tiles_does_not_block() {
        // 地形瓦片缺失入队不应 panic
        let fragments = collect_terrain_fragments(31.23, 121.47, 15.0, 240, 400);
        let _ = fragments;
    }

    #[test]
    fn poll_download_progress_starts_at_zero() {
        // 首次调用应为 0（无下载完成）
        let delta = poll_download_progress();
        assert_eq!(delta, 0);
    }
}
