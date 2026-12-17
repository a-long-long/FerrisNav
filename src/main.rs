// FerrisNav - Rust 离线车载导航（CLI / 核心库入口）
// 数据: OsmAnd OBF | GPS: NMEA(TCP/串口/模拟) | 路由: A* | 语音: TTS
// UI 已移除；核心逻辑在 lib.rs（手机端复用）

use ferrisnav::map::obf::{MapObject, ObfFile};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    // 诊断子命令：probe-obf <file.obf> —— 验证 OBF 解析
    if args.get(1).map(|s| s.as_str()) == Some("probe-obf") {
        probe_obf(args.get(2).map(|s| s.as_str()));
        return Ok(());
    }
    if args.get(1).map(|s| s.as_str()) == Some("probe-frame") {
        probe_frame(&args[2..]);
        return Ok(());
    }
    if args.get(1).map(|s| s.as_str()) == Some("probe-simplify") {
        probe_simplify(&args[2..]);
        return Ok(());
    }
    if args.get(1).map(|s| s.as_str()) == Some("probe-obf-write") {
        probe_obf_write(&args[2..]);
        return Ok(());
    }
    if args.get(1).map(|s| s.as_str()) == Some("probe-icon-export") {
        probe_icon_export(&args[2..]);
        return Ok(());
    }
    if args.get(1).map(|s| s.as_str()) == Some("probe-route") {
        probe_route(args.get(2).map(|s| s.as_str()));
        return Ok(());
    }
    if args.get(1).map(|s| s.as_str()) == Some("test-astar") {
        test_astar(args.get(2).map(|s| s.as_str()));
        return Ok(());
    }
    if args.get(1).map(|s| s.as_str()) == Some("probe-poi") {
        probe_poi(args.get(2).map(|s| s.as_str()));
        return Ok(());
    }
    if args.get(1).map(|s| s.as_str()) == Some("probe-tts") {
        probe_tts();
        return Ok(());
    }
    if args.get(1).map(|s| s.as_str()) == Some("probe-nav") {
        probe_nav();
        return Ok(());
    }
    if args.get(1).map(|s| s.as_str()) == Some("probe-data") {
        probe_data(args.get(2).map(|s| s.as_str()));
        return Ok(());
    }
    if args.get(1).map(|s| s.as_str()) == Some("probe-tiles") {
        probe_tiles();
        return Ok(());
    }
    if args.get(1).map(|s| s.as_str()) == Some("probe-track") {
        probe_track(args.get(2).map(|s| s.as_str()));
        return Ok(());
    }
    if args.get(1).map(|s| s.as_str()) == Some("probe-address") {
        probe_address(args.get(2).map(|s| s.as_str()));
        return Ok(());
    }
    if args.get(1).map(|s| s.as_str()) == Some("probe-transport") {
        probe_transport(args.get(2).map(|s| s.as_str()));
        return Ok(());
    }
    if args.get(1).map(|s| s.as_str()) == Some("speak") {
        // 直接播报一句话：ferrisnav speak "前方300米右转"
        let text = args.get(2).cloned().unwrap_or_else(|| "语音测试".into());
        let p = ferrisnav::voice::tts::VoicePlayer::new();
        p.say(&text);
        std::thread::sleep(std::time::Duration::from_secs(3));
        return Ok(());
    }

    eprintln!("用法: ferrisnav <probe-obf|probe-frame|probe-simplify|probe-obf-write|probe-route|test-astar|probe-poi|probe-tts|probe-nav|probe-data|probe-tiles|probe-track|probe-address|probe-transport|speak> [参数]");
    Ok(())
}

#[cfg(test)]
#[derive(Clone, Debug)]
struct SearchHit {
    label: String,
    lat: f64,
    lon: f64,
    source: String,
    /// P1 #7：距搜索中心的距离（米），用于排序
    distance_m: f64,
    /// P1 #7：匹配分数（越高越相关）
    score: u32,
}

/// 自动探测到期且仍无有效 fix 时，才回退模拟源（有 fix 不抢用户硬件）
#[cfg(test)]
fn gps_fallback_due(deadline: Option<std::time::Instant>, now: std::time::Instant, valid: bool) -> bool {
    deadline.map(|d| now >= d && !valid).unwrap_or(false)
}

/// 按当前 tile zoom 选择 OBF mapIndex 的 zoom level root。
/// 优先命中 zoom 区间；未命中时取最接近的 level，保证离屏渲染帧始终有底层矢量可用。
fn select_map_root(indexes: &[ferrisnav::map::obf::MapIndexInfo], zoom: f64) -> Option<(usize, usize)> {
    let z = zoom.round().max(0.0).min(22.0) as i32;
    let mut best: Option<(i32, i32, usize, usize)> = None;
    for (map_idx, index) in indexes.iter().enumerate() {
        for (level_idx, root) in index.roots.iter().enumerate() {
            let distance = if z < root.min_zoom {
                root.min_zoom - z
            } else if z > root.max_zoom {
                z - root.max_zoom
            } else {
                0
            };
            let score = (distance, -root.max_zoom, map_idx, level_idx);
            if best.map_or(true, |b| score < b) {
                best = Some(score);
            }
        }
    }
    best.map(|(_, _, map_idx, level_idx)| (map_idx, level_idx))
}

/// 只把与当前视野相交的对象交给渲染管线，避免整幅 OBF 每帧重画
fn visible_map_objects(
    objects: &[MapObject],
    lat: f64,
    lon: f64,
    zoom: f64,
    width: u32,
    height: u32,
) -> Vec<MapObject> {
    use ferrisnav::model::proj::{lat_to_y31, lon_to_x31};

    let k = 2f64.powf(zoom) * 256.0 / 2147483648.0;
    if k <= 0.0 || width == 0 || height == 0 {
        return Vec::new();
    }
    let cx = lon_to_x31(lon);
    let cy = lat_to_y31(lat);
    let hx = width as f64 / (2.0 * k);
    let hy = height as f64 / (2.0 * k);
    let (min_x, max_x) = (cx - hx, cx + hx);
    let (min_y, max_y) = (cy - hy, cy + hy);

    objects
        .iter()
        .filter(|obj| {
            let (mut ox0, mut oy0, mut ox1, mut oy1) =
                (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for &(la, lo) in &obj.points {
                let x = lon_to_x31(lo);
                let y = lat_to_y31(la);
                ox0 = ox0.min(x);
                ox1 = ox1.max(x);
                oy0 = oy0.min(y);
                oy1 = oy1.max(y);
            }
            ox0 <= max_x && ox1 >= min_x && oy0 <= max_y && oy1 >= min_y
        })
        .cloned()
        .collect()
}

/// 关键词搜索结果评分辅助（仅单测使用）
/// P1 #7：Haversine 距离（米）
#[cfg(test)]
fn haversine_m(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let r = 6371000.0;
    let dlat = (lat2 - lat1).to_radians();
    let dlon = (lon2 - lon1).to_radians();
    let a = (dlat / 2.0).sin().powi(2)
        + lat1.to_radians().cos() * lat2.to_radians().cos() * (dlon / 2.0).sin().powi(2);
    2.0 * r * a.sqrt().asin()
}

/// P1 #7：名称匹配分数（越高越相关）
#[cfg(test)]
fn score_match(label: &str, query: &str) -> u32 {
    let label_lower = label.to_lowercase();
    let query_lower = query.to_lowercase();
    if label_lower == query_lower { return 100; }
    if label_lower.starts_with(&query_lower) { return 80; }
    if label_lower.contains(&query_lower) { return 60; }
    // 逐字包含
    let query_chars: Vec<char> = query_lower.chars().collect();
    let mut score = 0;
    for c in &query_chars {
        if label_lower.contains(*c as char) { score += 5; }
    }
    score
}

/// P1 #8：按来源类型加权（POI > 地址 > 公交 > 在线）
#[cfg(test)]
fn source_priority(source: &str) -> u32 {
    match source {
        "POI" => 100,
        "城市" | "街道" | "房子" => 80,
        "公交站" => 60,
        s if s.starts_with("公交") => 50,
        "在线" => 30,
        _ => 40,
    }
}

/// P1 #8：计算综合排名分（匹配分 + 来源权重 - 距离惩罚）
#[cfg(test)]
fn combined_score(hit: &SearchHit) -> u32 {
    let priority = source_priority(&hit.source);
    // 距离惩罚：每公里减 1 分，最多减 50 分
    let dist_penalty = (hit.distance_m / 1000.0).min(50.0) as u32;
    hit.score + priority - dist_penalty
}

fn probe_transport(path: Option<&str>) {
    use ferrisnav::map::obf_transport::read_transport_index;
    let path = match path {
        Some(p) => p,
        None => { eprintln!("用法: ferrisnav probe-transport <file.obf> [关键词]"); return; }
    };
    let f = match ObfFile::open(path) {
        Ok(f) => f,
        Err(e) => { eprintln!("打开失败: {}", e); return; }
    };
    let t0 = std::time::Instant::now();
    match read_transport_index(&f, None) {
        Ok(idx) => {
            println!("公交索引: {} 区域={:?} 站点={} 线路={} 跨分块={} / {:?}",
                     path, idx.name, idx.stops.len(), idx.routes.len(),
                     idx.incomplete_routes.len(), t0.elapsed());
            for s in idx.stops.iter().take(8) {
                println!("    站 {:6} {:20} ({:.5},{:.5}) 线路偏移 {:?}",
                         s.id, s.name, s.lat, s.lon, s.route_offsets.len());
            }
            for r in idx.routes.iter().take(5) {
                println!("    线 {:>8} {:20} {:12} 站点={} 距离={}m",
                         r.ref_no, r.name, r.route_type, r.stops.len(), r.distance);
            }
            let kw = args_keyword();
            if !kw.is_empty() {
                let stops = idx.search_stops(&kw, 10);
                let routes = idx.search_routes(&kw, 10);
                println!("  搜索 {:?}: 站点 {} / 线路 {}", kw, stops.len(), routes.len());
                for s in stops { println!("    站 {:6} {:20} ({:.5},{:.5})", s.id, s.name, s.lat, s.lon); }
                for r in routes { println!("    线 {:>8} {:20} {:12} 站点={}", r.ref_no, r.name, r.route_type, r.stops.len()); }
            }
        }
        Err(e) => eprintln!("公交索引解析失败: {}", e),
    }
}

fn probe_address(path: Option<&str>) {
    use ferrisnav::map::obf_address::{read_address_index, AddrKind};
    let path = match path {
        Some(p) => p,
        None => { eprintln!("用法: ferrisnav probe-address <file.obf> [关键词]"); return; }
    };
    let f = match ObfFile::open(path) {
        Ok(f) => f,
        Err(e) => { eprintln!("打开失败: {}", e); return; }
    };
    let t0 = std::time::Instant::now();
    match read_address_index(&f, None) {
        Ok(idx) => {
            println!("地址索引: {} 区域={:?} 记录={} / {:?}", path, idx.name, idx.entries.len(), t0.elapsed());
            for k in [AddrKind::City, AddrKind::Town, AddrKind::Village, AddrKind::Postcode,
                      AddrKind::Street, AddrKind::Building] {
                let n = idx.entries.iter().filter(|e| e.kind == k).count();
                if n > 0 { println!("  {}: {}", k.label(), n); }
            }
            for e in idx.entries.iter().take(10) {
                println!("    {:6} {:24} ({:.5},{:.5}) 城市={} 街道={}",
                         e.kind.label(), e.name, e.lat, e.lon, e.city, e.street);
            }
            let kw = args_keyword();
            if !kw.is_empty() {
                let r = idx.search(&kw, 15);
                println!("  搜索 {:?}: {} 结果", kw, r.len());
                for e in r {
                    println!("    {:6} {:24} ({:.5},{:.5})", e.kind.label(), e.name, e.lat, e.lon);
                }
            }
        }
        Err(e) => eprintln!("地址索引解析失败: {}", e),
    }

    // nameIndex（后缀词典位集）解析验证
    let t1 = std::time::Instant::now();
    use ferrisnav::map::obf_nameindex::read_address_name_index;
    match read_address_name_index(&f) {
        Ok(ni) => {
            println!("  nameIndex: 名称={} 常见词={} / {:?}", ni.entries.len(), ni.common_words.len(), t1.elapsed());
            for e in ni.entries.iter().take(8) {
                println!("    [{}] {:24} prefix={:?} shift={}", e.kind, e.name, e.prefix, e.shift);
            }
            let kw = args_keyword();
            if !kw.is_empty() {
                let r = ni.search(&kw, 10);
                println!("    nameIndex 搜索 {:?}: {} 结果", kw, r.len());
                for e in r { println!("      [{}] {} (前缀={})", e.kind, e.name, e.prefix); }
            }
        }
        Err(e) => eprintln!("  nameIndex 解析失败: {}", e),
    }
}

fn probe_track(path: Option<&str>) {
    use ferrisnav::data::gpx::GpxFile;
    use ferrisnav::gps::track::fix_to_nmea;
    use ferrisnav::gps::{parse_nmea, GpsInfo, TrackTimeline};

    let path = match path {
        Some(p) => p,
        None => { eprintln!("用法: ferrisnav probe-track <file.gpx>"); return; }
    };
    let g = match GpxFile::load(path) {
        Ok(g) => g,
        Err(e) => { eprintln!("加载 GPX 失败: {}", e); return; }
    };
    let tl = TrackTimeline::new(&g.points);
    println!("轨迹回放诊断: {}", path);
    println!("  点数={} 距离={:.0}m 原始时长={:.0}s 播放时间轴={:.0}s",
             g.points.len(), g.stats.distance, g.stats.duration, tl.duration);
    println!("  {:>8} {:>12} {:>12} {:>10} {:>9} {:>8}", "t(s)", "lat", "lon", "速度m/s", "航向°", "高程m");
    for &frac in &[0.0, 0.1, 0.25, 0.5, 0.75, 0.9, 1.0] {
        let t = tl.duration * frac;
        if let Some(f) = tl.at(t) {
            println!("  {:>8.1} {:>12.6} {:>12.6} {:>10.2} {:>9.1} {:>8.1}",
                     t, f.lat, f.lon, f.speed_mps, f.bearing_deg, f.ele);
        }
    }
    let t = tl.duration * 0.5;
    if let Some(f) = tl.at(t) {
        let mut gps = GpsInfo::default();
        for line in fix_to_nmea(&f, tl.unix_at(t)) { parse_nmea(&line, &mut gps); }
        println!("  NMEA 往返: fix={} lat={:.6} lon={:.6} speed={:.1}km/h track={:.1}°",
                 gps.fix_valid, gps.latitude, gps.longitude, gps.speed_kmh, gps.track_deg);
    }
}

fn probe_tiles() {
    use ferrisnav::map::terrain::{self, Terrain};
    use ferrisnav::map::tiles::{self, Downloader, TileCache};

    let (lat, lon, z) = (31.2304, 121.4737, 12u32);
    let x = tiles::lon_to_tile_x(lon, z).floor() as u32;
    let y = tiles::lat_to_tile_y(lat, z).floor() as u32;
    println!("在线图层冒烟：中心 ({:.4},{:.4}) → z{}/{}/{}", lat, lon, z, x, y);
    println!("  往返校验: lon {:.6} lat {:.6}",
             tiles::tile_x_to_lon(x as f64 + 0.5, z), tiles::tile_y_to_lat(y as f64 + 0.5, z));

    // 探针写入临时目录，不污染用户瓦片缓存
    let probe_dir = std::env::temp_dir().join("ferrisnav-probe-tiles");
    let _ = std::fs::remove_dir_all(&probe_dir);
    let mut cache = TileCache::new();
    cache.dir = probe_dir.join("tiles");

    // 1. 内置源可用性扫描（诊断命令允许阻塞；GUI 路径走后台 Downloader）
    println!("  内置源可用性（z{}/{}/{}）:", z, x, y);
    let mut first_ok = None;
    for s in tiles::builtin() {
        let t0 = std::time::Instant::now();
        match cache.get(&s.id, z, x, y) {
            Some(png) => {
                let note = if png.len() < 5000 { " ← 疑似占位/错误图" } else { "" };
                println!("    {:12} OK {:>7} bytes / {:?}{}", s.id, png.len(), t0.elapsed(), note);
                if png.len() >= 5000 && first_ok.is_none() { first_ok = Some(s.id.clone()); }
            }
            None => println!("    {:12} 失败 / {:?}", s.id, t0.elapsed()),
        }
    }

    // 2. Terrarium 高程瓦片 → Hillshade / 等高线
    let mut terrain = Terrain::new();
    terrain.cache.dir = probe_dir.join("terrain");
    let tz = Terrain::tile_zoom(z as f64);
    let tx = tiles::lon_to_tile_x(lon, tz).floor() as u32;
    let ty = tiles::lat_to_tile_y(lat, tz).floor() as u32;
    let t0 = std::time::Instant::now();
    match terrain.tile(tz, tx, ty) {
        Some(grid) => {
            let min = grid.iter().cloned().fold(f32::INFINITY, f32::min);
            let max = grid.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
            println!("  地形瓦片: {} 点, 高程 {:.1}..{:.1}m / {:?}", grid.len(), min, max, t0.elapsed());
            let shade = terrain::hillshade(&grid, 20.0, 1.0, 1.0);
            let flat = shade.iter().filter(|&&v| v == 0.0).count();
            let lit = shade.iter().filter(|&&v| v > 0.0).count();
            let dark = shade.iter().filter(|&&v| v < 0.0).count();
            println!("    Hillshade: 平坦 {} / 阳坡 {} / 阴坡 {}", flat, lit, dark);
            let (minor, major) = terrain::contour_interval(z as f64);
            let segs = terrain::contour_segments(&grid, (min as f64 / minor).ceil() * minor);
            println!("    等高线: 间隔 {}/{}m, 首层 {} 段", minor, major, segs.len());
        }
        None => println!("  地形瓦片下载失败（网络不可达时属预期）"),
    }

    // 3. 后台下载器入队 + 落盘（不阻塞主线程）
    if let Some(src_id) = first_ok {
        let mut dl = Downloader::new();
        let src = tiles::builtin().into_iter().find(|s| s.id == src_id).unwrap();
        let path = probe_dir.join("__probe__").join(format!("{}.png", src_id));
        dl.request(src.tile_url(z, x, y), path.clone());
        let t0 = std::time::Instant::now();
        while dl.done_count() == 0 && t0.elapsed() < std::time::Duration::from_secs(12) {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        println!("  后台下载({}): 完成 {} / 落盘 {} / {:?}", src_id, dl.done_count(), path.exists(), t0.elapsed());
    }
    let _ = std::fs::remove_dir_all(&probe_dir);
}

fn probe_data(path: Option<&str>) {
    use ferrisnav::data::favorites::Favorites;
    use ferrisnav::data::gpx::GpxFile;
    let path = match path {
        Some(p) => p,
        None => { eprintln!("用法: ferrisnav probe-data <file.gpx>"); return; }
    };
    // 先当 GPX 轨迹解析（trk/rte/wpt）
    let g = GpxFile::load(path).unwrap_or_default();
    println!("GPX: {} 轨迹点={} 航点={} 距离={:.0}m 时长={:.0}s 爬升={:.0}m",
             path, g.points.len(), g.waypoints.len(), g.stats.distance, g.stats.duration, g.stats.ascent);
    for p in g.points.iter().take(5) {
        println!("  pt {:.5},{:.5} ele={:.1} t={}", p.lat, p.lon, p.ele, p.time);
    }
    // 再当 OsmAnd 收藏解析（从临时路径读取）
    let s = std::fs::read_to_string(path).unwrap_or_default();
    let f = Favorites::default();
    // 用公开的从字符串解析（通过写临时文件绕开私有方法）— 直接测 to_gpx 往返在单元测试里
    println!("  收藏格式检测: {} 个 <wpt>", s.matches("<wpt").count());
    let _ = &f;
}

fn probe_nav() {
    use ferrisnav::model::route::{Maneuver, Route};
    use ferrisnav::route::navigator;
    // 构造一条 1000m 直线：纬度 39.0→39.009（≈1000m），转向在 800m
    let mut r = Route::new(2, 1000.0, 100.0);
    r.points = vec![(39.0, 117.0), (39.009, 117.0)];
    r.cum = vec![0.0, 1000.0];
    r.speeds = vec![20.0, 20.0];
    r.maneuvers = vec![Maneuver {
        turn_type: "right".into(), street: "测试路".into(), dist_from_start: 800.0, ..Default::default()
    }];
    println!(" Navigator 进度验证（路线 1000m，转向 800m，限速 72km/h）");
    println!(" {:<10} {:<10} {:<10} {:<8} {:<8} {:<8}", "进度m", "距转向m", "剩余m", "ETA秒", "偏航", "超速");
    for frac in [0.0, 0.2, 0.5, 0.75, 0.9, 1.0] {
        let along = frac * 1000.0;
        let lat = 39.0 + frac * 0.009;
        let st = navigator::update(&r, lat, 117.0, 25.0);
        println!(" {:<10.0} {:<10.0} {:<10.0} {:<8.0} {:<8} {:<8}",
                 st.along_dist, st.dist_to_next, st.dist_remaining, st.eta_sec,
                 if st.off_route { "是" } else { "否" }, if st.over_speed { "是" } else { "否" });
        let _ = along;
    }
    // 分级播报触发点验证：distToTurn 依次跨过 800/350/120/70
    let stages = [800.0, 350.0, 120.0, 70.0];
    for &th in stages.iter() {
        let lat = 39.0 + ((800.0 - th) / 1000.0) * 0.009;
        let st = navigator::update(&r, lat, 117.0, 25.0);
        let reached = ferrisnav::voice::router::action_cn("right", 0);
        println!(" 距转向 {:>4.0}m → 触发「前方{}{}」", st.dist_to_next, th, reached);
    }
    // 偏航
    let st = navigator::update(&r, 39.0045, 117.002, 25.0);
    println!(" 偏航检测：垂距 {:.0}m → {}（阈值 45m）", st.dist_to_route, if st.off_route { "偏航" } else { "正常" });
}

fn probe_tts() {
    use ferrisnav::voice::router::{action_cn, alarm_phrase};
    use ferrisnav::core::units::Units;
    let player = ferrisnav::voice::tts::VoicePlayer::new();
    println!("TTS 后端: {} (可用={})", player.backend_name(), player.usable());
    println!("播报文案样例:");
    for t in ["straight", "left", "right", "roundabout", "uturn"] {
        println!("  转向 {}: 前方300米{}", t, action_cn(t, 2));
    }
    let a = ferrisnav::model::route::Alarm {
        alarm_type: "speed_camera".into(), dist_from_start: 500.0, end_dist_from_start: -1.0,
        dist_to: 0.0,
    };
    println!("  告警: {}", alarm_phrase(&a, Units::Metric));
    println!("  限速: 前方限速 60 公里每小时");
    println!("  超速: 您已超速，当前限速 60 公里每小时");
    println!("  偏航: 已偏离路线，正在重新规划");
    println!("  到达: 您已到达目的地附近，导航结束");
}

fn probe_poi(path: Option<&str>) {
    use ferrisnav::map::obf_poi::read_poi_index;
    let path = match path {
        Some(p) => p,
        None => { eprintln!("用法: ferrisnav probe-poi <file.obf> [关键词]"); return; }
    };
    let kw = args_keyword();
    let f = match ferrisnav::map::obf::ObfFile::open(path) { Ok(f) => f, Err(e) => { eprintln!("打开失败: {}", e); return; } };
    match read_poi_index(&f, None) {
        Ok(idx) => {
            println!("POI: {} name={:?} categories={} pois={}", path, idx.name, idx.categories.len(), idx.pois.len());
            for (i, cat) in idx.categories.iter().take(10).enumerate() {
                println!("  cat[{}] {}={:?}", i, cat.tag, cat.subcategories.iter().take(5).collect::<Vec<_>>());
            }
            let named = idx.pois.iter().filter(|p| !p.display_name().is_empty()).count();
            println!("  有名称的 POI: {}", named);
            let (mut real_tags, mut fallback_tags) = (0usize, 0usize);
            let mut key_samples: Vec<String> = Vec::new();
            for p in &idx.pois {
                for (k, _) in &p.tags {
                    if k.starts_with("text_") { fallback_tags += 1; }
                    else {
                        real_tags += 1;
                        if key_samples.len() < 8 && !key_samples.contains(k) { key_samples.push(k.clone()); }
                    }
                }
            }
            println!("  tags: 真实键={} text_N 兜底={} subtypes={} 样例={:?}",
                     real_tags, fallback_tags, idx.subtypes_count, key_samples);
            let shown: Vec<_> = if kw.is_empty() {
                idx.pois.iter().filter(|p| !p.display_name().is_empty()).take(15)
                    .chain(idx.pois.iter().take(3)).collect()
            } else {
                idx.pois.iter().filter(|p| p.display_name().to_lowercase().contains(&kw.to_lowercase())).take(15).collect()
            };
            for p in shown {
                println!("  POI {:.5},{:.5} name={:?} kind={}/{:?} id={}",
                         p.lat, p.lon, p.display_name(), p.category, p.subcategory, p.id);
            }
        }
        Err(e) => eprintln!("POI 解析失败: {}", e),
    }
}

fn args_keyword() -> String {
    std::env::args().nth(3).unwrap_or_default()
}

fn test_astar(path: Option<&str>) {
    use ferrisnav::map::obf_routing::read_routing_index;
    use ferrisnav::route::astar::RoadGraph;
    let path = match path {
        Some(p) => p,
        None => { eprintln!("用法: ferrisnav test-astar <file.obf>"); return; }
    };
    let f = match ferrisnav::map::obf::ObfFile::open(path) { Ok(f) => f, Err(e) => { eprintln!("打开失败: {}", e); return; } };
    let idx = match read_routing_index(&f, None) { Ok(i) => i, Err(e) => { eprintln!("路由索引失败: {}", e); return; } };
    println!("路网: {} 条道路", idx.roads.len());
    let graph = RoadGraph::build(&idx.roads);
    println!("图: {} 节点", graph.node_count());
    if idx.roads.len() < 2 { return; }
    // 用第一条路的首点和最后一条路的末点作为起终点
    let a = idx.roads[0].latlon(0);
    let b = idx.roads[idx.roads.len() - 1].latlon(idx.roads[idx.roads.len() - 1].points_x.len() - 1);
    println!("起终点: ({:.5},{:.5}) → ({:.5},{:.5})", a.0, a.1, b.0, b.1);
    match graph.plan(a, b) {
        Some(r) => {
            // P1 #46：输出距离/时间/平均速度/点数 4 项统计
            let avg_speed_kmh = if r.total_time > 0.1 {
                r.total_distance / r.total_time * 3.6
            } else {
                0.0
            };
            println!("✓ 路径找到: {} 点, {:.1} m, {:.1} s, 均速 {:.1} km/h",
                r.points.len(), r.total_distance, r.total_time, avg_speed_kmh);
            for (i, &p) in r.points.iter().enumerate().take(5) {
                println!("  [{}] ({:.5},{:.5})", i, p.0, p.1);
            }
        }
        None => println!("✗ 未找到路径（路网可能不连通）"),
    }
}

fn probe_route(path: Option<&str>) {
    use ferrisnav::map::obf_routing::read_routing_index;
    let path = match path {
        Some(p) => p,
        None => { eprintln!("用法: ferrisnav probe-route <file.obf>"); return; }
    };
    match ferrisnav::map::obf::ObfFile::open(path) {
        Ok(f) => match read_routing_index(&f, None) {
            Ok(idx) => {
                println!("ROUTE: {} rules={} roads={}", path, idx.rules.len(), idx.roads.len());
                for (id, tag, value) in idx.rules.iter().take(12) {
                    println!("  rule[{}] {}={}", id, tag, value);
                }
                for r in idx.roads.iter().take(5) {
                    println!("  road id={} pts={} oneway={} speed={:.1}m/s types={:?} name={:?}",
                             r.id, r.points_x.len(), r.oneway, r.maxspeed, r.types, r.name());
                    if let Some((lat, lon)) = r.points_x.first().map(|&x| (r.points_y[0], x))
                        .map(|(y, x)| (ferrisnav::model::proj::y31_to_lat(y as f64), ferrisnav::model::proj::x31_to_lon(x as f64))) {
                        println!("    first=({:.5},{:.5})", lat, lon);
                    }
                }
                // 网格空间索引统计与最近节点查询吞吐
                let t0 = std::time::Instant::now();
                let g = ferrisnav::route::astar::RoadGraph::build(&idx.roads);
                println!("  建图: 节点={} 网格={} / {:?}",
                         g.node_count(), g.grid_cell_count(), t0.elapsed());
                let t1 = std::time::Instant::now();
                let n = 1000;
                for i in 0..n {
                    let lat = 39.0 + (i % 100) as f64 * 0.001;
                    let lon = 117.0 + (i / 100) as f64 * 0.001;
                    let _ = g.nearest_node(lat, lon);
                }
                println!("  最近节点查询 {} 次: {:?} ({:.1}µs/次)",
                         n, t1.elapsed(), t1.elapsed().as_micros() as f64 / n as f64);
            }
            Err(e) => eprintln!("路由索引解析失败: {}", e),
        },
        Err(e) => eprintln!("打开失败: {}", e),
    }
}

/// OBF 渲染探针：用核心库离屏管线渲染指定视野，输出可复现统计与 PNG。
/// 用法: ferrisnav probe-frame <file.obf> <lat> <lon> <zoom> <output.png> [width] [height]
fn probe_frame(args: &[String]) {
    if args.len() < 5 {
        eprintln!("用法: ferrisnav probe-frame <file.obf> <lat> <lon> <zoom> <output.png> [width] [height]");
        return;
    }
    let path = &args[0];
    let lat = match args[1].parse::<f64>() {
        Ok(v) => v,
        Err(e) => { eprintln!("lat 解析失败: {}", e); return; }
    };
    let lon = match args[2].parse::<f64>() {
        Ok(v) => v,
        Err(e) => { eprintln!("lon 解析失败: {}", e); return; }
    };
    let zoom = match args[3].parse::<f64>() {
        Ok(v) => v,
        Err(e) => { eprintln!("zoom 解析失败: {}", e); return; }
    };
    let png = &args[4];
    let width = args.get(5).and_then(|s| s.parse::<u32>().ok()).unwrap_or(480);
    let height = args.get(6).and_then(|s| s.parse::<u32>().ok()).unwrap_or(800);

    let file = match ObfFile::open(path) {
        Ok(f) => f,
        Err(e) => { eprintln!("打开 OBF 失败: {}", e); return; }
    };
    let key = match select_map_root(&file.map_indexes, zoom) {
        Some(k) => k,
        None => { eprintln!("OBF 中没有可选 mapIndex level"); return; }
    };
    let objects = match file.read_objects(key.0, key.1) {
        Ok(o) => o,
        Err(e) => { eprintln!("读取 mapIndex 对象失败: {}", e); return; }
    };
    let visible = visible_map_objects(&objects, lat, lon, zoom, width, height);

    let style_path = ferrisnav::map::style_engine::RenderStyle::builtin_dir()
        .join("default.render.xml");
    let style = match ferrisnav::map::style_engine::RenderStyle::open(&style_path) {
        Ok(s) => s,
        Err(e) => { eprintln!("加载默认样式失败: {}", e); return; }
    };
    let mut style_ctx = ferrisnav::map::style_engine::RenderContext::default();
    style_ctx.road_style = "default".into();
    style_ctx.app_mode = "car".into();

    let input = ferrisnav::core::offscreen_map::OffscreenMapInput {
        view_lat: lat,
        view_lon: lon,
        zoom,
        width,
        height,
        obf_file: Some(&file),
        obf_objects: &visible,
        gps_lat: None,
        gps_lon: None,
        route_points: &[],
        tiles: &[],
        terrain_tiles: &[],
        terrain_view_zoom: zoom,
        layers: None,
        style: Some(&style),
        style_ctx,
        night: false,
        mbtiles_bounds: None,
    };
    let image = match ferrisnav::core::offscreen_map::render_to_image(&input) {
        Ok(img) => img,
        Err(e) => { eprintln!("渲染失败: {}", e); return; }
    };

    let bg = (242u8, 239u8, 232u8);
    let mut drawn = 0usize;
    for (x, y, p) in image.enumerate_pixels() {
        let _ = x;
        if y == 0 || y == height - 1 { continue; }
        if p[0] != bg.0 || p[1] != bg.1 || p[2] != bg.2 { drawn += 1; }
    }

    if let Some(parent) = std::path::Path::new(png).parent() {
        if !parent.as_os_str().is_empty() {
            if let Err(e) = std::fs::create_dir_all(parent) {
                eprintln!("创建输出目录失败: {}", e);
                return;
            }
        }
    }
    if let Err(e) = image.save(png) {
        eprintln!("保存 PNG 失败: {}", e);
        return;
    }

    println!("OBF 帧探针: {}", file.path);
    println!("  version={} date={}", file.version, file.date_created);
    println!("  map_indexes={}", file.map_indexes.len());
    if let Some(root) = file.map_indexes.get(key.0).and_then(|m| m.roots.get(key.1)) {
        println!("  selected root=({},{}) zoom={}..{} blocks={} rules={}",
                 key.0, key.1, root.min_zoom, root.max_zoom, root.blocks.len(),
                 file.map_indexes[key.0].rules.len());
    }
    println!("  objects total={} visible={}", objects.len(), visible.len());
    let unique_features = ferrisnav::map::text::unique_feature_indices(&visible).len();
    println!("  labels: unique_features={} (跨瓦片去重，重复 {})",
             unique_features, visible.len().saturating_sub(unique_features));
    println!("  style={} rules={}", style.name, style.rules.len());
    let total_px = (width as usize) * (height as usize);
    println!("  image={}x{} obf_pixels={} ratio={:.4}%",
             width, height, drawn, drawn as f64 * 100.0 / total_px as f64);
    println!("  png={}", png);
}

/// 用法: ferrisnav probe-simplify <file.obf> <zoom> [min_points]
/// 验证逐级化简：对指定 zoom 层的矢量对象做 Visvalingam-Whyatt 化简，
/// 报告压缩率，并检查拓扑保持后跨线共享节点仍然存在。
fn probe_simplify(args: &[String]) {
    use ferrisnav::map::simplify::{
        lod_is_smooth, simplify_lineset_topology, simplify_objects, SimplifyConfig,
    };
    if args.len() < 2 {
        eprintln!("用法: ferrisnav probe-simplify <file.obf> <zoom> [min_points]");
        return;
    }
    let path = &args[0];
    let zoom = match args[1].parse::<f64>() {
        Ok(v) => v,
        Err(e) => { eprintln!("zoom 解析失败: {}", e); return; }
    };
    let min_points = args.get(2).and_then(|s| s.parse::<usize>().ok()).unwrap_or(4);

    let file = match ObfFile::open(path) {
        Ok(f) => f,
        Err(e) => { eprintln!("打开 OBF 失败: {}", e); return; }
    };
    let key = match select_map_root(&file.map_indexes, zoom) {
        Some(k) => k,
        None => { eprintln!("OBF 中没有可选 mapIndex level"); return; }
    };
    let objects = match file.read_objects(key.0, key.1) {
        Ok(o) => o,
        Err(e) => { eprintln!("读取 mapIndex 对象失败: {}", e); return; }
    };

    let cfg = SimplifyConfig { min_points, min_area: 0.0 };
    let original_pts: usize = objects.iter().map(|o| o.points.len()).sum();
    let lines = objects.iter().filter(|o| o.points.len() >= 2).count();
    let areas = objects.iter().filter(|o| o.area).count();

    // 单对象化简
    let simplified = simplify_objects(&objects, cfg);
    let new_pts: usize = simplified.iter().map(|o| o.points.len()).sum();

    // 拓扑保持：对全部折线协同化简，并校验共享节点一致
    let polylines: Vec<Vec<ferrisnav::map::simplify::Pt>> =
        objects.iter().map(|o| o.points.clone()).collect();
    let topo = simplify_lineset_topology(&polylines, cfg);
    let topo_pts: usize = topo.iter().map(|l| l.len()).sum();

    // 共享节点校验：量化后出现 >=2 次的节点，在化简结果中应仍然存在
    use std::collections::{HashMap, HashSet};
    let qkey = |p: (f64, f64)| ((p.0 * 1e6).round() as i64, (p.1 * 1e6).round() as i64);
    let mut freq: HashMap<(i64, i64), usize> = HashMap::new();
    for line in &polylines {
        for &p in line {
            *freq.entry(qkey(p)).or_insert(0) += 1;
        }
    }
    let shared: HashSet<(i64, i64)> = freq.iter().filter(|(_, &c)| c > 1).map(|(k, _)| *k).collect();
    let mut violations = 0usize;
    for (orig, simp) in polylines.iter().zip(topo.iter()) {
        let orig_shared: HashSet<(i64, i64)> = orig
            .iter()
            .map(|&p| qkey(p))
            .filter(|k| shared.contains(k))
            .collect();
        let kept: HashSet<(i64, i64)> = simp.iter().map(|&p| qkey(p)).collect();
        for k in orig_shared {
            if !kept.contains(&k) {
                violations += 1;
            }
        }
    }

    // 子集式 LOD 平滑性：在最大一条折线上构造 [fine, coarse]
    let smooth = polylines
        .iter()
        .max_by_key(|l| l.len())
        .map(|l| {
            let fine = ferrisnav::map::simplify::simplify(l, SimplifyConfig { min_points: l.len().min(64), min_area: 0.0 });
            let coarse = ferrisnav::map::simplify::simplify(l, SimplifyConfig { min_points: min_points.max(2), min_area: 0.0 });
            lod_is_smooth(&[fine, coarse], 100.0)
        })
        .unwrap_or(true);

    println!("简化探针: {}", file.path);
    println!("  root=({},{}) zoom={}..{}", key.0, key.1,
             file.map_indexes[key.0].roots[key.1].min_zoom,
             file.map_indexes[key.0].roots[key.1].max_zoom);
    println!("  objects={} (线/面 {} / 面积 {}) 原始点={}", objects.len(), lines, areas, original_pts);
    println!("  单对象化简(min_points={}): 点={} 压缩={:.1}%", min_points, new_pts,
             (1.0 - new_pts as f64 / original_pts.max(1) as f64) * 100.0);
    println!("  拓扑保持化简: 点={} 压缩={:.1}% 共享节点={} 违反={}",
             topo_pts,
             (1.0 - topo_pts as f64 / original_pts.max(1) as f64) * 100.0,
             shared.len(), violations);
    println!("  子集式 LOD 平滑={}", smooth);
}

/// 用法: ferrisnav probe-obf-write <src.obf> <zoom> <out.obf> [max_objects]
/// 端到端验证：读源 OBF → simplify 逐级泛化 → ObfWriter 写出 → 再读回。
fn probe_obf_write(args: &[String]) {
    use ferrisnav::mapgen::{MapBuilder, ObfWriter};
    if args.len() < 3 {
        eprintln!("用法: ferrisnav probe-obf-write <src.obf> <zoom> <out.obf> [max_objects]");
        return;
    }
    let src_path = &args[0];
    let zoom = match args[1].parse::<f64>() {
        Ok(v) => v,
        Err(e) => { eprintln!("zoom 解析失败: {}", e); return; }
    };
    let out = &args[2];
    let max_objects = args.get(3).and_then(|s| s.parse::<usize>().ok()).unwrap_or(2000);

    let src = match ObfFile::open(src_path) {
        Ok(f) => f,
        Err(e) => { eprintln!("打开源 OBF 失败: {}", e); return; }
    };
    let key = match select_map_root(&src.map_indexes, zoom) {
        Some(k) => k,
        None => { eprintln!("无可用 map root"); return; }
    };
    let objects = match src.read_objects(key.0, key.1) {
        Ok(o) => o,
        Err(e) => { eprintln!("读取对象失败: {}", e); return; }
    };
    let base: Vec<MapObject> = objects.iter().take(max_objects).cloned().collect();
    if base.is_empty() { eprintln!("源对象为空"); return; }
    let original_pts: usize = base.iter().map(|o| o.points.len()).sum();

    // simplify 逐级泛化 → 三个 zoom 层
    let builder = MapBuilder::new(base.clone());
    let zooms = [(8, 10), (11, 13), (14, 16)];
    let keep = [8usize, 24, 64];
    let layers = builder.build(&zooms, &keep);

    let mut w = ObfWriter::new(2, 0);
    w.name = "FerrisNav probe".into();
    // 复制源索引的编码规则表：官方 reader 靠 "name" 规则定位名称 stag，
    // 缺失规则时 getName() 恒为空（types 也依赖规则 id 才有语义）
    if let Some(mi) = src.map_indexes.get(key.0) {
        for r in &mi.rules {
            w.add_rule(ferrisnav::mapgen::EncodingRuleOut {
                id: r.id,
                tag: r.tag.clone(),
                value: r.value.clone(),
                min_zoom: r.min_zoom,
                type_flags: r.type_flags,
            });
        }
    }
    for l in layers {
        w.add_layer(l);
    }
    if let Err(e) = w.write_to(out) {
        eprintln!("写 OBF 失败: {}", e);
        return;
    }

    // 读回验证
    let f = match ObfFile::open(out) {
        Ok(f) => f,
        Err(e) => { eprintln!("读回失败: {}", e); return; }
    };
    println!("OBF 写读回合探针: {}", out);
    println!("  源: {} root=({},{}) 源对象={} 采用={} 原始点={}",
             src_path, key.0, key.1, objects.len(), base.len(), original_pts);
    if let Some(mi) = f.map_indexes.first() {
        println!("  读回: map_indexes={} name={} roots={}", f.map_indexes.len(), mi.name, mi.roots.len());
        for (i, root) in mi.roots.iter().enumerate() {
            match f.read_objects(0, i) {
                Ok(objs) => {
                    let pts: usize = objs.iter().map(|o| o.points.len()).sum();
                    let sample = objs.first().map(|o| {
                        (o.names.first().map(|n| n.1.clone()).unwrap_or_default(),
                         o.points.first().copied())
                    });
                    println!("  level[{}] zoom={}..{} objects={} points={} sample={:?}",
                             i, root.min_zoom, root.max_zoom, objs.len(), pts, sample);
                }
                Err(e) => println!("  level[{}] 读回失败: {}", i, e),
            }
        }
    }
}

fn probe_obf(path: Option<&str>) {
    let path = match path {
        Some(p) => p,
        None => { eprintln!("用法: ferrisnav probe-obf <file.obf>"); return; }
    };
    match ObfFile::open(path) {
        Ok(f) => {
            println!("OBF: {}", f.path);
            println!("  version={} date={}", f.version, f.date_created);
            println!("  map indexes: {}", f.map_indexes.len());
            for (i, mi) in f.map_indexes.iter().enumerate() {
                println!("  [{}] name={} rules={} roots={}", i, mi.name, mi.rules.len(), mi.roots.len());
                for (j, r) in mi.roots.iter().enumerate() {
                    println!("      root[{}] zoom={}..{} bounds=({},{})-({},{}) blocks={}",
                             j, r.min_zoom, r.max_zoom, r.left, r.top, r.right, r.bottom, r.blocks.len());
                }
            }
            // 读第一个有数据的 root 的对象数与样例
            if let Some(r) = f.map_indexes.first().and_then(|m| m.roots.first()) {
                if let Some(&(off, l, t, rgt, b)) = r.blocks.first() {
                    let bytes: Vec<u8> = f.debug_bytes(off, 12);
                    println!("  首个 block: off={} bounds=({},{})-({},{}) bytes={:02x?}", off, l, t, rgt, b, bytes);
                }
            }
            'outer: for (i, mi) in f.map_indexes.iter().enumerate() {
                for (j, _) in mi.roots.iter().enumerate() {
                    match f.read_objects(i, j) {
                        Ok(objs) => {
                            println!("  读取: map[{}] root[{}] 对象数={}", i, j, objs.len());
                            if !objs.is_empty() {
                                let mut mnl = f64::MAX; let mut mxl = f64::MIN; let mut mna = f64::MAX; let mut mxa = f64::MIN;
                                for o in &objs { for &(la, lo) in &o.points { mna=mna.min(la); mxa=mxa.max(la); mnl=mnl.min(lo); mxl=mxl.max(lo); } }
                                println!("  bounds: lat={:.4}..{:.4} lon={:.4}..{:.4}", mna, mxa, mnl, mxl);
                                let rules = &f.map_indexes[0].rules;
                                println!("  rules sample: {:?}", rules.iter().take(8).map(|r| (r.id, r.tag.as_str(), r.value.as_str(), r.min_zoom, r.type_flags)).collect::<Vec<_>>());
                                if let Some(o) = objs.first() {
                                    println!("  obj types={:?} matched rules: {:?}", o.types,
                                        o.types.iter().map(|t| rules.iter().find(|r| r.id == *t).map(|r| (r.tag.as_str(), r.value.as_str()))).collect::<Vec<_>>());
                                }
                                for o in objs.iter().take(3) {
                                    println!("    points={} types={:?} names={:?} id={}",
                                             o.points.len(), o.types, o.names, o.id);
                                    if let Some(&(lat, lon)) = o.points.first() {
                                        println!("      first=({:.5},{:.5})", lat, lon);
                                    }
                                }
                                break 'outer;
                            }
                        }
                        Err(e) => println!("  读取失败: map[{}] root[{}]: {}", i, j, e),
                    }
                }
            }
        }
        Err(e) => eprintln!("解析失败: {}", e),
    }
}

/// 用法: ferrisnav probe-icon-export <svg_dir> <png_dir> [size]
/// 把生成器从 OsmAnd vector drawable 导出的 SVG 批量栅格化为 Slint 可用的 PNG。
fn probe_icon_export(args: &[String]) {
    use ferrisnav::map::svg_icons::SvgIcons;
    if args.len() < 2 {
        eprintln!("用法: ferrisnav probe-icon-export <svg_dir> <png_dir> [size]");
        return;
    }
    let src = std::path::Path::new(&args[0]);
    let dst = std::path::Path::new(&args[1]);
    let size: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(32);
    if let Err(e) = std::fs::create_dir_all(dst) {
        eprintln!("创建输出目录失败: {}", e);
        return;
    }
    let mut ok = 0;
    let mut failed = Vec::new();
    let files: Vec<_> = match std::fs::read_dir(src) {
        Ok(rd) => rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().map(|x| x == "svg").unwrap_or(false)).collect(),
        Err(e) => { eprintln!("读取 SVG 目录失败: {}", e); return; }
    };
    for path in files {
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        match SvgIcons::rasterize(&path, size) {
            Some(icon) => {
                let out = dst.join(format!("{}.png", name));
                match image::ImageBuffer::from_raw(icon.width, icon.height, icon.rgba)
                    .map(image::DynamicImage::ImageRgba8)
                    .and_then(|img| img.save(&out).ok())
                {
                    Some(_) => ok += 1,
                    None => failed.push(name.to_string()),
                }
            }
            None => failed.push(name.to_string()),
        }
    }
    println!("图标栅格化: {} 个成功, {} 个失败 -> {}", ok, failed.len(), dst.display());
    if !failed.is_empty() {
        println!("失败: {}", failed.join(", "));
    }
}

#[cfg(test)]
mod tests {
    use ferrisnav::gps::connection::GpsEvent;
    use ferrisnav::gps::nmea::{parse_nmea, GpsInfo};
    use std::time::{Duration, Instant};

    /// P1 #7：Haversine 距离计算正确性
    #[test]
    fn haversine_distance_known_points() {
        // 上海外滩 (~31.24, 121.49) → 上海人民广场 (~31.23, 121.47) ≈ 2.2km
        let d = super::haversine_m(31.24, 121.49, 31.23, 121.47);
        assert!(d > 1500.0 && d < 3000.0, "外滩→人民广场应约 2km，实际 {:.0}m", d);
        // 同一点距离为 0
        let d0 = super::haversine_m(31.24, 121.49, 31.24, 121.49);
        assert!(d0.abs() < 1.0);
    }

    /// P1 #7：匹配分数：精确匹配 > 前缀 > 包含 > 模糊
    #[test]
    fn score_match_ranking() {
        assert_eq!(super::score_match("麦当劳", "麦当劳"), 100);
        assert!(super::score_match("麦当劳甜品站", "麦当劳") > super::score_match("北京麦当劳", "麦当劳"));
        assert!(super::score_match("北京麦当劳", "麦当劳") > super::score_match("M记", "麦当劳"));
    }

    /// P1 #8：来源优先级加权（POI > 地址 > 公交 > 在线）
    #[test]
    fn source_priority_weighting() {
        assert!(super::source_priority("POI") > super::source_priority("城市"));
        assert!(super::source_priority("城市") > super::source_priority("公交站"));
        assert!(super::source_priority("公交站") > super::source_priority("在线"));
    }

    /// P1 #8：综合分数 = 匹配分 + 来源权重 - 距离惩罚
    #[test]
    fn combined_score_ranking() {
        // POI 近距 vs 在线远距，POI 应排前
        let poi = super::SearchHit {
            label: "麦当劳".into(), lat: 31.24, lon: 121.49, source: "POI".into(),
            distance_m: 500.0, score: 60,
        };
        let online = super::SearchHit {
            label: "麦当劳".into(), lat: 31.20, lon: 121.40, source: "在线".into(),
            distance_m: 5000.0, score: 100,
        };
        // POI: 60 + 100 - 0 = 160; 在线: 100 + 30 - 5 = 125
        assert!(super::combined_score(&poi) > super::combined_score(&online),
            "POI: {} vs 在线: {}", super::combined_score(&poi), super::combined_score(&online));
    }

    /// P1 #9：区域树导航：index_of/node/children 访问
    #[test]
    fn region_tree_navigation() {
        // 构造一个迷你树：world → asia → china → shanghai
        use ferrisnav::map::region_tree::{RegionNode, RegionTree};
        let mut tree = RegionTree::default();
        let world = tree.push(RegionNode {
            key: "world".into(), name_zh: "世界".into(), name_en: "World".into(),
            ..Default::default()
        });
        let asia = tree.push(RegionNode {
            key: "asia".into(), name_zh: "亚洲".into(), name_en: "Asia".into(),
            parent: "world".into(), ..Default::default()
        });
        let china = tree.push(RegionNode {
            key: "china".into(), name_zh: "中国".into(), name_en: "China".into(),
            parent: "asia".into(), ..Default::default()
        });
        tree.nodes[world].children = vec![asia];
        tree.nodes[asia].children = vec![china];

        // 验证导航
        assert_eq!(tree.index_of("world"), Some(world));
        assert_eq!(tree.node(world).unwrap().children.len(), 1);
        assert_eq!(tree.node(asia).unwrap().name_zh, "亚洲");
        assert_eq!(tree.node(china).unwrap().parent, "asia");
    }

    /// P1 #7：去重逻辑
    #[test]
    fn search_hit_dedup() {
        let mut hits = vec![
            super::SearchHit { label: "A".into(), lat: 31.24, lon: 121.49, source: "POI".into(), distance_m: 100.0, score: 60 },
            super::SearchHit { label: "A副本".into(), lat: 31.2401, lon: 121.4901, source: "地址".into(), distance_m: 120.0, score: 80 },
            super::SearchHit { label: "B".into(), lat: 31.30, lon: 121.55, source: "POI".into(), distance_m: 5000.0, score: 30 },
        ];
        // 模拟去重：先按分数排序，保留高分数
        hits.sort_by(|a, b| b.score.cmp(&a.score));
        let mut deduped = Vec::new();
        for h in hits {
            let dup = deduped.iter().any(|d: &super::SearchHit| (d.lat - h.lat).abs() < 0.001 && (d.lon - h.lon).abs() < 0.001);
            if !dup { deduped.push(h); }
        }
        assert_eq!(deduped.len(), 2, "A 和 A副本 应去重为一个");
        assert_eq!(deduped[0].label, "A副本", "应保留分数高者");
    }

    #[test]
    fn simulated_gps_stream_produces_valid_fix() {
        let reader = ferrisnav::gps::connection::start_simulated();
        let mut info = GpsInfo::default();
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline && !(info.fix_valid && info.latitude != 0.0) {
            for ev in reader.try_drain() {
                if let GpsEvent::Line(line) = ev {
                    parse_nmea(&line, &mut info);
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(info.fix_valid, "RMC 应给出有效定位");
        assert!((info.latitude - 31.2397).abs() < 0.01);
        assert!((info.longitude - 121.4998).abs() < 0.01);
        assert!(info.speed_kmh > 0.0);
    }

    #[test]
    fn gps_auto_probe_falls_back_only_without_fix() {
        use super::gps_fallback_due;

        let now = Instant::now();
        assert!(!gps_fallback_due(None, now, false));
        assert!(!gps_fallback_due(Some(now + Duration::from_secs(1)), now, false));
        assert!(!gps_fallback_due(Some(now), now, true));
        assert!(gps_fallback_due(Some(now), now, false));
    }

    /// P2 #7：probe 回退时长可配置（非法值兜底 6s，下限 1s）
    #[test]
    fn gps_probe_seconds_parsed_with_defaults() {
        // 模拟 settings.get(...).parse() 的解析逻辑
        let parse = |s: &str| s.parse::<u64>().unwrap_or(6).max(1);
        assert_eq!(parse("6"), 6);
        assert_eq!(parse("30"), 30);
        assert_eq!(parse(""), 6);       // 空串 → 默认 6
        assert_eq!(parse("abc"), 6);    // 非法 → 默认 6
        assert_eq!(parse("0"), 1);       // 下限 1
        assert_eq!(parse("-5"), 6);       // 负数 parse 失败 → 默认 6
    }

    #[test]
    fn map_frame_selects_obf_zoom_level() {
        use ferrisnav::map::obf::{MapIndexInfo, MapRoot};

        let root = |min_zoom, max_zoom| MapRoot {
            min_zoom,
            max_zoom,
            left: 0,
            right: 0,
            top: 0,
            bottom: 0,
            blocks: Vec::new(),
        };
        let indexes = vec![MapIndexInfo {
            name: "test".into(),
            rules: Vec::new(),
            roots: vec![root(0, 8), root(9, 14)],
        }];

        assert_eq!(super::select_map_root(&indexes, 5.0), Some((0, 0)));
        assert_eq!(super::select_map_root(&indexes, 11.0), Some((0, 1)));
        assert_eq!(super::select_map_root(&indexes, 30.0), Some((0, 1)));
        assert_eq!(super::select_map_root(&[], 11.0), None);
    }

    #[test]
    fn map_frame_clips_obf_objects_to_viewport() {
        use ferrisnav::map::obf::MapObject;

        let object = |id, points: &[(f64, f64)]| MapObject {
            points: points.to_vec(),
            types: Vec::new(),
            additional_types: Vec::new(),
            names: Vec::new(),
            area: false,
            id,
        };
        let objects = vec![
            object(1, &[(31.2397, 121.4998)]),
            object(2, &[(32.5, 122.0)]),
            object(3, &[(31.0, 121.0), (31.5, 122.0)]),
        ];

        let visible = super::visible_map_objects(&objects, 31.2397, 121.4998, 12.0, 480, 800);
        assert_eq!(visible.len(), 2);
        assert!(visible.iter().any(|o| o.id == 1));
        assert!(visible.iter().any(|o| o.id == 3));
        assert!(!visible.iter().any(|o| o.id == 2));
    }
}
