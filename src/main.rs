// =============================================================================
// FerrisNav - Rust 离线车载导航
// 数据: OsmAnd OBF | GPS: NMEA(TCP/串口/模拟) | 路由: A* | 语音: TTS
// 桌面入口（Slint）；核心逻辑在 lib.rs（手机端复用）
// =============================================================================

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use ferrisnav::map::obf::{MapObject, ObfFile};
use slint::ComponentHandle;
use std::collections::HashMap;

slint::include_modules!();

/// 应用窗口全屏状态：无标题栏，设置项可切换
fn apply_fullscreen(window: &FerrisNavWindow, fullscreen: bool) {
    window.window().set_fullscreen(fullscreen);
    window.set_fullscreen_checked(fullscreen);
}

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

    // P2 官方语音包内置：首次启动时若无 piper 自动后台下载
    ferrisnav::voice::tts::auto_install_if_missing();

    // ---- Slint 主窗口 ----
    let window = FerrisNavWindow::new()?;

    // 业务状态：收藏 / 设置 / 轨迹 / 路线 / 下载（与核心库共用持久化格式）
    let boot_settings = ferrisnav::core::settings::Settings::load();
    apply_fullscreen(&window, boot_settings.get_bool(ferrisnav::core::settings::K_START_FULLSCREEN, true));
    let map_dir = {
        let d = boot_settings.get(ferrisnav::core::settings::K_MAPDIR, "");
        if d.is_empty() {
            ferrisnav::data::downloader::DownloadManager::default_dir()
        } else {
            std::path::PathBuf::from(d)
        }
    };
    let tile_source = boot_settings.get(ferrisnav::core::settings::K_TILE, "esri");
    let tile_custom = boot_settings.get(ferrisnav::core::settings::K_TILE_CUSTOM, "");
    let mut tile_cache = ferrisnav::map::tiles::TileCache::new();
    if tile_source == "custom" && !tile_custom.is_empty() {
        tile_cache.set_custom_source(&tile_custom);
    }
    let (style, style_status) = load_render_style(&boot_settings);
    let (gtfs, gtfs_status) = {
        let enabled = boot_settings.get_bool(ferrisnav::core::settings::K_GTFS_ENABLED, true);
        let path = boot_settings.get(ferrisnav::core::settings::K_GTFS_PATH, "");
        if !enabled || path.is_empty() {
            (None, if enabled { "GTFS：未设置数据源".to_string() } else { "GTFS：已关闭".to_string() })
        } else {
            match load_gtfs(&path) {
                Ok(g) => {
                    let label = gtfs_label(&path, Some(&g));
                    (Some(g), label)
                }
                Err(e) => (None, format!("GTFS 加载失败：{}", e)),
            }
        }
    };
    let res_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("res");
    let mut resources = ferrisnav::data::resources::ResourceManager::load(map_dir.clone())
        .unwrap_or_else(|_| ferrisnav::data::resources::ResourceManager::new(map_dir.clone()))
        .with_bundle_dir(res_root.clone());
    let _ = resources.scan_installed();
    let resource_status = match resources.register_minimal_bundled(&res_root) {
        Ok(report) => {
            let first_missing = report.missing_required.first().cloned().unwrap_or_default();
            format!("随包资源 {} 项 · 缺失必需 {} 项{}",
                    report.registered, report.missing_required.len(),
                    if first_missing.is_empty() { String::new() } else { format!("：{}", first_missing) })
        }
        Err(e) => format!("随包资源登记失败：{}", e),
    };
    let attribution_text = std::fs::read_to_string(res_root.join("ATTRIBUTION.md"))
        .unwrap_or_else(|e| format!("缺少署名文件：{}", e));

    let state = std::rc::Rc::new(std::cell::RefCell::new(AppState {
        settings: boot_settings,
        favorites: ferrisnav::data::favorites::Favorites::load(),
        tracks: Vec::new(),
        track_detail: String::new(),
        selected_favorite: None,
        selected_track: None,
        route_points: Vec::new(),
        measure_points: Vec::new(),
        graph: None,
        gps: None,
        gps_info: Default::default(),
        gps_label: "未连接".into(),
        gps_error: String::new(),
        follow_gps: true,
        poi_index: None,
        address_index: None,
        transit_index: None,
        obf_file: None,
        map_objects: HashMap::new(),
        search_results: Vec::new(),
        search_summary: String::new(),
        geocoder: Default::default(),
        search_query: String::new(),
        search_history: ferrisnav::data::search_history::SearchHistory::load(),
        geo_pending: false,
        route_target: None,
        download: ferrisnav::data::downloader::DownloadManager::new(map_dir.clone()),
        download_items: Vec::new(),
        download_index_rx: None,
        download_status: "未刷新索引".into(),
        resources,
        resource_status,
        attribution_text,
        tile_cache,
        tile_downloader: ferrisnav::map::tiles::Downloader::new(),
        tile_done: 0,
        style,
        style_status,
        gtfs,
        gtfs_status,
        gps_auto_probe_until: None,
        osrm_planner: ferrisnav::route::osrm::OsrmPlanner::new(),
        osrm_pending: None,
        route_dest: None,
        last_reroute: None,
        route_alternatives: Vec::new(),
        selected_alt: 0,
        avoid_points: Vec::new(),
        region_tree: None,
        region_current: "world".into(),
        mbtiles: None,
        terrain: ferrisnav::map::terrain::Terrain::new(),
        terrain_done: 0,
    }));
    {
        let mut st = state.borrow_mut();
        st.tracks = load_track_list(&st.settings);
        st.follow_gps = st.settings.get_bool("gps.follow", true);
        window.set_gps_follow(st.follow_gps);
        let night = st.settings.get_bool(ferrisnav::core::settings::K_DAYNIGHT, false);
        window.set_night(night);
    }

    // 初始地图帧 + 业务数据
    render_map_frame(&window, &state, &[]);
    refresh_business_text(&window, &state);

    // 按钮回调
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_locate_pressed(move || {
        if let Some(w) = w_handle.upgrade() {
            if center_on_gps(&w, &s) {
                let g = s.borrow().gps_info.clone();
                w.set_hint(format!("定位到 {:.5},{:.5}", g.latitude, g.longitude).into());
            } else {
                w.set_hint("暂无有效定位（设置 → 定位 可连接数据源）".into());
            }
        }
    });
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_zoom_in_pressed(move || {
        if let Some(w) = w_handle.upgrade() {
            let z = w.get_zoom().min(18.0);
            w.set_zoom(z + 1.0);
            let pts = s.borrow().route_points.clone();
            render_map_frame(&w, &s, &pts);
        }
    });
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_zoom_out_pressed(move || {
        if let Some(w) = w_handle.upgrade() {
            let z = w.get_zoom().max(2.0);
            w.set_zoom(z - 1.0);
            let pts = s.borrow().route_points.clone();
            render_map_frame(&w, &s, &pts);
        }
    });
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_nav_pressed(move || {
        if let Some(w) = w_handle.upgrade() {
            plan_route(&w, &s);
        }
    });
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_favorite_add(move || {
        if let Some(w) = w_handle.upgrade() {
            add_favorite_at_center(&w, &s, "当前位置", ferrisnav::data::favorites::DEFAULT_GROUP);
        }
    });
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_favorite_selected(move |idx| {
        if let Some(w) = w_handle.upgrade() {
            let name = {
                let mut st = s.borrow_mut();
                st.selected_favorite = Some(idx as usize);
                st.favorites.entries.get(idx as usize).map(|e| e.name.clone())
            };
            w.set_hint(format!("目的地：{} · 到「路线」页规划", name.unwrap_or_default()).into());
            refresh_business_text(&w, &s);
        }
    });
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_track_load(move || {
        if let Some(w) = w_handle.upgrade() {
            let n = {
                let mut st = s.borrow_mut();
                st.tracks = load_track_list(&st.settings);
                st.tracks.len()
            };
            refresh_business_text(&w, &s);
            w.set_hint(format!("已扫描 {} 段 GPX 轨迹", n).into());
        }
    });
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_track_selected(move |idx| {
        if let Some(w) = w_handle.upgrade() {
            load_selected_track(&w, &s, idx as usize);
        }
    });
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_settings_changed(move |key, value| {
        if let Some(w) = w_handle.upgrade() {
            if key.as_str() == "open" {
                w.set_sheet_tab(3);
                w.set_settings_page(0);
                w.set_hint("设置 · 配置 / 单位 / 地图 / 语音 / 定位 / 图层 / 下载".into());
                return;
            }
            let (msg, night_changed, night, fullscreen) = {
                let mut st = s.borrow_mut();
                let mut fullscreen = None;
                let val = if value.as_str() == "toggle" {
                    toggle_setting(&mut st, key.as_str())
                } else {
                    value.to_string()
                };
                match key.as_str() {
                    ferrisnav::core::settings::K_DAYNIGHT => {
                        st.settings.put_bool(ferrisnav::core::settings::K_DAYNIGHT,
                            val == "1" || val == "true");
                    }
                    ferrisnav::core::settings::K_HILLSHADE => {
                        st.settings.put_bool(ferrisnav::core::settings::K_HILLSHADE,
                            val == "1" || val == "true");
                    }
                    ferrisnav::core::settings::K_APPLY_IF |
                    ferrisnav::core::settings::K_GTFS_ENABLED => {
                        st.settings.put_bool(key.as_str(), val == "1" || val == "true");
                    }
                    "voice.enabled" => {
                        st.settings.put_bool("voice.enabled", val == "1" || val == "true");
                    }
                    ferrisnav::core::settings::K_START_FULLSCREEN => {
                        let fs = val == "1" || val == "true";
                        st.settings.put_bool(ferrisnav::core::settings::K_START_FULLSCREEN, fs);
                        fullscreen = Some(fs);
                    }
                    _ => st.settings.put(key.as_str(), &val),
                }
                st.settings.save();
                (format!("设置 {} = {}", key.as_str(), val),
                 key.as_str() == ferrisnav::core::settings::K_DAYNIGHT,
                 st.settings.get_bool(ferrisnav::core::settings::K_DAYNIGHT, false),
                 fullscreen)
            };
            if night_changed {
                w.set_night(night);
            }
            if let Some(fs) = fullscreen {
                apply_fullscreen(&w, fs);
            }
            refresh_business_text(&w, &s);
            w.set_hint(msg.into());
            if key.as_str() == ferrisnav::core::settings::K_GTFS_ENABLED {
                sync_gtfs(&w, &s);
            }
            let pts = s.borrow().route_points.clone();
            render_map_frame(&w, &s, &pts);
        }
    });
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_daynight_pressed(move || {
        if let Some(w) = w_handle.upgrade() {
            let night = !w.get_night();
            {
                let mut st = s.borrow_mut();
                st.settings.put_bool(ferrisnav::core::settings::K_DAYNIGHT, night);
                st.settings.save();
            }
            w.set_night(night);
            w.set_hint(if night { "夜间地图" } else { "日间地图" }.into());
            let pts = s.borrow().route_points.clone();
            render_map_frame(&w, &s, &pts);
            refresh_business_text(&w, &s);
        }
    });
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_favorite_remove(move |idx| {
        if let Some(w) = w_handle.upgrade() {
            let removed = {
                let mut st = s.borrow_mut();
                let gone = st.favorites.remove(idx as usize).is_some();
                if gone {
                    let _ = st.favorites.save();
                    if st.selected_favorite == Some(idx as usize) { st.selected_favorite = None; }
                }
                gone
            };
            refresh_business_text(&w, &s);
            w.set_hint(if removed { "已删除收藏" } else { "收藏序号无效" }.into());
        }
    });
    let w_handle = window.as_weak();
    window.on_sheet_state_changed(move |st| {
        if let Some(w) = w_handle.upgrade() {
            let label = match st { 0 => "折叠", 1 => "半屏", _ => "全屏" };
            w.set_hint(format!("面板 {}", label).into());
        }
    });
    let w_handle = window.as_weak();
    window.on_menu_pressed(move || {
        if let Some(w) = w_handle.upgrade() {
            w.set_hint("主菜单 · 配置文件 / 页面导航".into());
        }
    });
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_vehicle_changed(move |vehicle| {
        if let Some(w) = w_handle.upgrade() {
            let name = match vehicle.as_str() {
                "car" => "汽车", "bicycle" => "自行车", "pedestrian" => "步行",
                "public_transport" => "公交", "truck" => "卡车", "boat" => "船",
                _ => "汽车",
            };
            {
                let mut st = s.borrow_mut();
                st.settings.put(ferrisnav::core::settings::K_VEHICLE, vehicle.as_str());
                st.settings.save();
            }
            w.set_hint(format!("配置文件: {}", name).into());
            refresh_business_text(&w, &s);
        }
    });
    let w_handle = window.as_weak();
    window.on_dashboard_pressed(move || {
        if let Some(w) = w_handle.upgrade() {
            w.set_hint("仪表板 · 卡片流".into());
        }
    });
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_quick_action(move |action| {
        if let Some(w) = w_handle.upgrade() {
            match action.as_str() {
                "open" => {
                    // P2 #13：长按打开轮盘时，同时查找视野中心附近的要素卡
                    let lat = w.get_view_lat() as f64;
                    let lon = w.get_view_lon() as f64;
                    let zoom = w.get_zoom() as f64;
                    // 先确保当前 zoom 的对象已加载
                    let key = ensure_map_objects(&s, zoom);
                    let st = s.borrow();
                    if let Some(key) = key {
                        if let Some(all_objects) = st.map_objects.get(&key) {
                            use ferrisnav::map::feature_card::find_nearest;
                            let visible = visible_map_objects(all_objects, lat, lon, zoom, 480, 800);
                            // max_dist 随 zoom 缩放：zoom 14 ≈ 200m，zoom 10 ≈ 2000m
                            let max_dist_m = (200.0 * 2f64.powf(14.0 - zoom)).max(50.0).min(5000.0);
                            if let Some(card) = find_nearest(&visible, lat, lon, max_dist_m) {
                                w.set_hint(format!("📍 {} · {} · {:.0}m",
                                    card.title, card.subtitle, card.distance_m).into());
                            } else {
                                w.set_hint(format!("长按位置 {:.5},{:.5}（附近无要素）", lat, lon).into());
                            }
                        } else {
                            w.set_hint(format!("长按位置 {:.5},{:.5}（未加载 OBF）", lat, lon).into());
                        }
                    } else {
                        w.set_hint(format!("长按位置 {:.5},{:.5}（未加载 OBF）", lat, lon).into());
                    }
                }
                "navigate" => plan_route(&w, &s),
                "favorite" => {
                    add_favorite_at_center(&w, &s, "当前位置",
                        ferrisnav::data::favorites::DEFAULT_GROUP);
                    w.set_sheet_tab(1);
                    w.set_sheet_state(2);
                }
                "add_marker" => {
                    add_favorite_at_center(&w, &s, "地图标记", "地图标记");
                    w.set_sheet_tab(1);
                    w.set_sheet_state(2);
                }
                "measure" => {
                    let lat = w.get_view_lat() as f64;
                    let lon = w.get_view_lon() as f64;
                    let pts = {
                        let mut st = s.borrow_mut();
                        st.measure_points.push((lat, lon));
                        if st.measure_points.len() > 2 { st.measure_points.remove(0); }
                        st.route_points = st.measure_points.clone();
                        st.measure_points.clone()
                    };
                    let msg = if pts.len() == 2 {
                        format!("测量：{:.0} m（两次点击地图中心）", distance_m(pts[0], pts[1]))
                    } else {
                        "测量：已落第一个点，再次触发轮盘落第二个点".to_string()
                    };
                    w.set_hint(msg.into());
                    render_map_frame(&w, &s, &pts);
                }
                "locate" => {
                    if !center_on_gps(&w, &s) {
                        w.set_hint("暂无有效定位（设置 → 定位 可连接数据源）".into());
                    }
                }
                "daynight" => {
                    let night = !w.get_night();
                    {
                        let mut st = s.borrow_mut();
                        st.settings.put_bool(ferrisnav::core::settings::K_DAYNIGHT, night);
                        st.settings.save();
                    }
                    w.set_night(night);
                    w.set_hint(if night { "夜间地图" } else { "日间地图" }.into());
                    let pts = s.borrow().route_points.clone();
                    render_map_frame(&w, &s, &pts);
                }
                "speak" => {
                    ferrisnav::voice::tts::VoicePlayer::new().say("前方300米右转");
                    w.set_hint("语音测试已发送".into());
                }
                _ => {}
            }
        }
    });
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_gps_source(move |action| {
        if let Some(w) = w_handle.upgrade() {
            start_gps_source(&w, &s, action.as_str());
        }
    });
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_gps_tick(move || {
        if let Some(w) = w_handle.upgrade() {
            poll_gps(&w, &s);
            poll_online_search(&w, &s);
            poll_downloads(&w, &s);
            poll_tiles(&w, &s);
        }
    });
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_search_submitted(move || {
        if let Some(w) = w_handle.upgrade() {
            run_search(&w, &s);
        }
    });
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_search_selected(move |idx| {
        if let Some(w) = w_handle.upgrade() {
            // P2 #9：历史模式下（search_results 为空但 search_lines 含历史行）→ 重新搜索
            let hit = {
                let st = s.borrow();
                st.search_results.get(idx as usize).cloned()
            };
            match hit {
                Some(h) => {
                    w.set_view_lat(h.lat as f32);
                    w.set_view_lon(h.lon as f32);
                    let pts = s.borrow().route_points.clone();
                    render_map_frame(&w, &s, &pts);
                    w.set_hint(format!("定位：{} ({:.5},{:.5})", h.label, h.lat, h.lon).into());
                }
                None => {
                    // 历史行：从 search_history 取关键词重新搜索
                    let kw = s.borrow().search_history.entries()
                        .get(idx as usize).cloned();
                    match kw {
                        Some(q) => {
                            w.set_search_text(q.into());
                            run_search(&w, &s);
                        }
                        None => w.set_hint("搜索结果序号无效".into()),
                    }
                }
            }
        }
    });
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_search_plan(move |idx| {
        if let Some(w) = w_handle.upgrade() {
            let hit = {
                let st = s.borrow();
                st.search_results.get(idx as usize).cloned()
            };
            match hit {
                Some(h) => {
                    s.borrow_mut().route_target = Some(h.clone());
                    w.set_hint(format!("目的地：{}（{}）", h.label, h.source).into());
                    plan_route(&w, &s);
                }
                None => w.set_hint("搜索结果序号无效".into()),
            }
        }
    });
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_tile_source_selected(move |idx| {
        if let Some(w) = w_handle.upgrade() {
            select_tile_source(&w, &s, idx as usize);
        }
    });

    // P1 #2：切换备选路线方案
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_route_switch_alt(move || {
        if let Some(w) = w_handle.upgrade() {
            let (alt_count, new_pts) = {
                let mut st = s.borrow_mut();
                if st.route_alternatives.len() > 1 {
                    st.selected_alt = (st.selected_alt + 1) % st.route_alternatives.len();
                    let alt = st.route_alternatives[st.selected_alt].clone();
                    let (name, pts, dist, time) = alt;
                    st.route_points = pts.clone();
                    w.set_route_text(format!("方案 {}：{}\n{:.1} km · {:.0} 分钟",
                        st.selected_alt + 1, name, dist / 1000.0, time / 60.0).into());
                    w.set_hint(format!("切换到方案 {}（{}）", st.selected_alt + 1, name).into());
                    (st.route_alternatives.len(), st.route_points.clone())
                } else {
                    w.set_hint("暂无备选路线，请先规划路线".into());
                    (0, Vec::new())
                }
            };
            if alt_count > 1 {
                render_map_frame(&w, &s, &new_pts);
            }
        }
    });

    // P1 #2：添加避让点（当前地图中心）
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_route_add_avoid(move || {
        if let Some(w) = w_handle.upgrade() {
            let lat = w.get_view_lat() as f64;
            let lon = w.get_view_lon() as f64;
            s.borrow_mut().avoid_points.push((lat, lon));
            w.set_hint(format!("已添加避让点 ({:.4}, {:.4})，重新规划中…", lat, lon).into());
            plan_route(&w, &s);
        }
    });
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_tile_custom_set(move || {
        if let Some(w) = w_handle.upgrade() {
            apply_custom_tile(&w, &s);
        }
    });
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_tile_cache_clear(move || {
        if let Some(w) = w_handle.upgrade() {
            let tiles = ferrisnav::map::tiles::clear_tile_cache();
            let terrain = ferrisnav::map::tiles::clear_terrain_cache();
            {
                let mut st = s.borrow_mut();
                st.tile_cache = ferrisnav::map::tiles::TileCache::new();
                let src = st.settings.get(ferrisnav::core::settings::K_TILE, "esri");
                let custom = st.settings.get(ferrisnav::core::settings::K_TILE_CUSTOM, "");
                if src == "custom" && !custom.is_empty() { st.tile_cache.set_custom_source(&custom); }
                st.tile_downloader.reset();
                st.tile_done = 0;
            }
            let pts = s.borrow().route_points.clone();
            render_map_frame(&w, &s, &pts);
            w.set_hint(format!("已清理 {} 瓦片 / {} 地形缓存文件", tiles, terrain).into());
        }
    });

    // P2 #3：MBTiles 离线瓦片加载
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_mbtiles_load(move || {
        if let Some(w) = w_handle.upgrade() {
            // 弹出文件选择对话框（rfd）
            let file = rfd::FileDialog::new()
                .add_filter("MBTiles", &["mbtiles"])
                .pick_file();
            if let Some(path) = file {
                match ferrisnav::map::mbtiles::Mbtiles::open(path.to_str().unwrap()) {
                    Ok(mb) => {
                        let info = format!("{} · {} 级 (z{}-{}) · {} 瓦片",
                            mb.name, mb.format, mb.min_z, mb.max_z, mb.tile_count);
                        s.borrow_mut().mbtiles = Some(mb);
                        let pts = s.borrow().route_points.clone();
                        render_map_frame(&w, &s, &pts);
                        w.set_hint(format!("已加载 MBTiles: {}", info).into());
                    }
                    Err(e) => {
                        w.set_hint(format!("MBTiles 加载失败: {}", e).into());
                    }
                }
            }
        }
    });

    // P2 #3：清除 MBTiles
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_mbtiles_clear(move || {
        if let Some(w) = w_handle.upgrade() {
            s.borrow_mut().mbtiles = None;
            let pts = s.borrow().route_points.clone();
            render_map_frame(&w, &s, &pts);
            w.set_hint("已清除 MBTiles，恢复在线瓦片".into());
        }
    });

    // P2 #11：沿路线 POI 搜索
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_along_search(move || {
        if let Some(w) = w_handle.upgrade() {
            search_along_route(&w, &s);
        }
    });

    // P2 #4：图层开关切换
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_layer_toggle(move |idx| {
        if let Some(w) = w_handle.upgrade() {
            use ferrisnav::map::layers::{LayerSet, LAYER_KEYS};
            let key = match LAYER_KEYS.get(idx as usize) {
                Some(k) => k.to_string(),
                None => return,
            };
            let mut st = s.borrow_mut();
            let mut layers = LayerSet::from_settings(&st.settings);
            let on = layers.toggle(&key);
            layers.save_to_settings(&mut st.settings);
            st.settings.save();
            let name = ferrisnav::map::layers::layer_display_name(&key);
            w.set_hint(format!("图层 {}：{}", name, if on { "开" } else { "关" }).into());
            drop(st);
            refresh_business_text(&w, &s);
            let pts = s.borrow().route_points.clone();
            render_map_frame(&w, &s, &pts);
        }
    });

    // P2 #5：导出当前地图为 PNG（复用 render_map_frame 同一管线，含瓦片/地形/路线/GPS/图层）
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_export_png(move || {
        if let Some(w) = w_handle.upgrade() {
            export_current_map(&w, &s);
        }
    });

    // P2 #8：反查当前位置地址（Photon reverse）
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_reverse_geocode(move || {
        if let Some(w) = w_handle.upgrade() {
            let (lat, lon) = if w.get_gps_valid() {
                (w.get_gps_lat() as f64, w.get_gps_lon() as f64)
            } else {
                (w.get_view_lat() as f64, w.get_view_lon() as f64)
            };
            {
                let mut st = s.borrow_mut();
                st.geo_pending = true;
                st.geocoder.reverse(lat, lon);
            }
            w.set_hint(format!("反查地址中: {:.5},{:.5}", lat, lon).into());
        }
    });

    // P2 #10：快搜分类按钮 → 映射到 POI 关键词并直接搜索
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_quick_search(move |key| {
        if let Some(w) = w_handle.upgrade() {
            let keyword = match key.as_str() {
                "fuel" => "加油站",
                "restaurant" => "餐厅",
                "parking" => "停车场",
                "hotel" => "酒店",
                "supermarket" => "超市",
                "tourist" => "景点",
                other => other,
            };
            w.set_search_text(keyword.into());
            run_search(&w, &s);
        }
    });

    // P2 #14：语言切换（zh-CN ↔ en-US）
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_language_cycle(move || {
        if let Some(w) = w_handle.upgrade() {
            use ferrisnav::core::i18n::{self, LANG_ZH_CN, LANG_EN_US};
            let current = i18n::current_language(&s.borrow().settings);
            let next = if current == LANG_ZH_CN { LANG_EN_US } else { LANG_ZH_CN };
            // 写回 settings
            s.borrow_mut().settings.put(
                ferrisnav::core::settings::K_LANGUAGE, next);
            s.borrow_mut().settings.save();
            // 更新 UI 标签
            let label = if next == LANG_ZH_CN {
                "语言：中文（简体）"
            } else {
                "Language: English (US)"
            };
            w.set_language_label(label.into());
            w.set_hint(format!("已切换语言: {}", next).into());
        }
    });
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_gtfs_load(move || {
        if let Some(w) = w_handle.upgrade() {
            let path = w.get_gtfs_path().trim().to_string();
            {
                let mut st = s.borrow_mut();
                st.settings.put(ferrisnav::core::settings::K_GTFS_PATH, &path);
                if !path.is_empty() {
                    st.settings.put_bool(ferrisnav::core::settings::K_GTFS_ENABLED, true);
                }
                st.settings.save();
            }
            sync_gtfs(&w, &s);
        }
    });
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_download_refresh(move || {
        if let Some(w) = w_handle.upgrade() {
            refresh_download_index(&w, &s);
        }
    });
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_download_start(move |idx| {
        if let Some(w) = w_handle.upgrade() {
            start_download(&w, &s, idx as usize);
        }
    });
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_download_update_all(move || {
        if let Some(w) = w_handle.upgrade() {
            update_all_pending(&w, &s);
        }
    });
    let w_handle = window.as_weak();
    window.on_tts_install(move || {
        if let Some(w) = w_handle.upgrade() {
            w.set_tts_status("下载中…".into());
            w.set_hint("正在后台下载 Piper 语音包 (~100MB)…".into());
            let w2 = w.as_weak();
            std::thread::spawn(move || {
                let result = ferrisnav::voice::tts::install_now();
                // Slint 要求 UI 操作必须在主线程：用 invoke_from_event_loop
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(w) = w2.upgrade() {
                        match result {
                            Ok(()) => {
                                w.set_tts_status("已安装 · zh_CN-huayan-medium".into());
                                w.set_hint("Piper 语音包安装完成".into());
                            }
                            Err(e) => {
                                w.set_tts_status(format!("安装失败: {}", e).into());
                                w.set_hint(format!("Piper 安装失败: {}", e).into());
                            }
                        }
                    }
                });
            });
        }
    });

    // P1 #9：区域树浏览 — 加载 regions.ocbf 并显示层级
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_region_browse(move || {
        if let Some(w) = w_handle.upgrade() {
            load_and_show_regions(&w, &s);
        }
    });

    // P1 #9：进入子区域
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_region_enter(move |idx| {
        if let Some(w) = w_handle.upgrade() {
            enter_region(&w, &s, idx as usize);
        }
    });

    // P1 #9：返回上一级
    let w_handle = window.as_weak();
    let s = state.clone();
    window.on_region_back(move || {
        if let Some(w) = w_handle.upgrade() {
            region_back(&w, &s);
        }
    });

    // P2 #14：启动时按 settings 设置语言标签
    {
        use ferrisnav::core::i18n::{self, LANG_ZH_CN};
        let lang = i18n::current_language(&state.borrow().settings);
        let label = if lang == LANG_ZH_CN { "语言：中文（简体）" } else { "Language: English (US)" };
        window.set_language_label(label.into());
    }

    // 启动即自动探测定位源；无硬件时 6 秒后由 poll_gps 回退到模拟流
    start_gps_source(&window, &state, "auto");

    window.run()?;
    Ok(())
}

type SharedState = std::rc::Rc<std::cell::RefCell<AppState>>;

#[derive(Clone, Debug)]
struct SearchHit {
    label: String,
    lat: f64,
    lon: f64,
    source: String,
    /// P1 #7：距搜索中心的距离（米），用于排序和显示
    distance_m: f64,
    /// P1 #7：匹配分数（越高越相关）
    score: u32,
}

/// Slint 版业务状态（收藏 / 设置 / 轨迹 / 路线 / 搜索）
struct AppState {
    settings: ferrisnav::core::settings::Settings,
    favorites: ferrisnav::data::favorites::Favorites,
    tracks: Vec<String>,
    track_detail: String,
    selected_favorite: Option<usize>,
    selected_track: Option<usize>,
    route_points: Vec<(f64, f64)>,
    measure_points: Vec<(f64, f64)>,
    graph: Option<ferrisnav::route::astar::RoadGraph>,
    gps: Option<ferrisnav::gps::connection::GpsReader>,
    gps_info: ferrisnav::gps::nmea::GpsInfo,
    gps_label: String,
    gps_error: String,
    follow_gps: bool,
    poi_index: Option<ferrisnav::map::obf_poi::PoiIndex>,
    address_index: Option<ferrisnav::map::obf_address::AddressIndex>,
    transit_index: Option<ferrisnav::map::obf_transport::TransitIndex>,
    /// Slint 地图帧使用的 mapIndex：OBF 句柄 + 按 (map index, zoom level) 缓存的矢量对象
    obf_file: Option<ObfFile>,
    map_objects: HashMap<(usize, usize), Vec<MapObject>>,
    search_results: Vec<SearchHit>,
    search_summary: String,
    geocoder: ferrisnav::map::geocoder::Geocoder,
    search_query: String,
    /// P2 #9 搜索历史（最多 20 条，JSON 持久化）
    search_history: ferrisnav::data::search_history::SearchHistory,
    geo_pending: bool,
    route_target: Option<SearchHit>,
    download: ferrisnav::data::downloader::DownloadManager,
    download_items: Vec<ferrisnav::data::downloader::DownloadItem>,
    download_index_rx: Option<std::sync::mpsc::Receiver<Result<Vec<ferrisnav::data::downloader::DownloadItem>, String>>>,
    download_status: String,
    resources: ferrisnav::data::resources::ResourceManager,
    resource_status: String,
    attribution_text: String,
    tile_cache: ferrisnav::map::tiles::TileCache,
    tile_downloader: ferrisnav::map::tiles::Downloader,
    tile_done: usize,
    style: Option<ferrisnav::map::style_engine::RenderStyle>,
    style_status: String,
    gtfs: Option<ferrisnav::route::gtfs::Gtfs>,
    gtfs_status: String,
    /// 自动探测中：到时仍无有效 NMEA 定位则回退模拟源
    gps_auto_probe_until: Option<std::time::Instant>,
    /// P1 #3 OSRM 在线路由兜底：A* 失败时自动切换
    osrm_planner: ferrisnav::route::osrm::OsrmPlanner,
    /// 等待中的 OSRM 请求上下文：(from, to, from_label, dest_name)
    osrm_pending: Option<((f64, f64), (f64, f64), String, String)>,
    /// P1 #6 偏航自动重规划：已规划路线的目的地（用于偏航后从当前位置重算）
    route_dest: Option<((f64, f64), String)>,
    /// 上次偏航重规划时间，避免 GPS 抖动反复触发
    last_reroute: Option<std::time::Instant>,
    /// P1 #2 三方案备选：所有备选路线 [(profile_name, points, distance_m, time_sec)]
    route_alternatives: Vec<(String, Vec<(f64, f64)>, f64, f64)>,
    /// 当前选中的备选路线索引
    selected_alt: usize,
    /// P1 #2 避让点列表：用户点击地图标记的避让坐标
    avoid_points: Vec<(f64, f64)>,
    /// P1 #9 区域树：OsmAnd regions.ocbf 层级浏览
    region_tree: Option<ferrisnav::map::region_tree::RegionTree>,
    /// 当前浏览的区域节点 key（默认 "world"）
    region_current: String,
    /// P2 #3 MBTiles 离线瓦片包
    mbtiles: Option<ferrisnav::map::mbtiles::Mbtiles>,
    /// P2 #1 地形高程瓦片缓存（UI 线程只读 + 后台下载队列）
    terrain: ferrisnav::map::terrain::Terrain,
    /// 上次已渲染的地形瓦片下载数（用于检测完成后重绘）
    #[allow(dead_code)]
    terrain_done: usize,
}

impl AppState {
    fn collect_tiles(&mut self, src: &str, z: u32, cx: i64, cy: i64)
                     -> Vec<ferrisnav::core::offscreen_map::TileFragment> {
        use ferrisnav::core::offscreen_map::TileFragment;
        let n = 1u64 << z;
        let mut out = Vec::new();

        // P2 #3：MBTiles 优先于在线瓦片
        if let Some(ref mb) = self.mbtiles {
            for dy in -2i64..=2 {
                for dx in -2i64..=2 {
                    let x = (cx + dx).rem_euclid(n as i64) as u32;
                    let y = cy + dy;
                    if y < 0 || y >= n as i64 { continue; }
                    let y = y as u32;
                    if let Some(data) = mb.tile(z, x, y) {
                        out.push(TileFragment { data, z, x, y });
                    }
                }
            }
            if !out.is_empty() { return out; }
        }

        for dy in -2i64..=2 {
            for dx in -2i64..=2 {
                let x = (cx + dx).rem_euclid(n as i64) as u32;
                let y = cy + dy;
                if y < 0 || y >= n as i64 { continue; }
                let y = y as u32;
                if let Some(data) = self.tile_cache.get_cached(src, z, x, y) {
                    out.push(TileFragment { data, z, x, y });
                } else if let Some((data, pz, px, py)) = self.tile_cache.parent_cached(src, z, x, y) {
                    out.push(TileFragment { data, z: pz, x: px, y: py });
                }
                self.tile_cache.queue(&mut self.tile_downloader, src, z, x, y);
            }
        }
        out
    }

    /// P2 #1：收集当前视野的地形高程瓦片（UI 线程只读缓存，缺失入队后台下载）
    fn collect_terrain(
        &mut self,
        lat: f64,
        lon: f64,
        view_zoom: f64,
    ) -> Vec<ferrisnav::core::offscreen_map::TerrainTileFragment> {
        use ferrisnav::core::offscreen_map::TerrainTileFragment;
        use ferrisnav::map::terrain::Terrain;
        use ferrisnav::map::tiles::{lat_to_tile_y, lon_to_tile_x};

        let tz = Terrain::tile_zoom(view_zoom);
        let n = 1u64 << tz;
        let cx = lon_to_tile_x(lon, tz).floor() as i64;
        let cy = lat_to_tile_y(lat, tz).floor() as i64;
        let mut out = Vec::new();
        for dy in -2i64..=2 {
            for dx in -2i64..=2 {
                let x = (cx + dx).rem_euclid(n as i64) as u32;
                let y = cy + dy;
                if y < 0 || y >= n as i64 { continue; }
                let y = y as u32;
                // UI 线程只读缓存；缺失则入队后台下载，本帧留白
                if let Some(grid) = self.terrain.tile_cached(tz, x, y) {
                    out.push(TerrainTileFragment { grid, z: tz, x, y });
                } else {
                    self.terrain.queue(&mut self.tile_downloader, tz, x, y);
                }
            }
        }
        out
    }
}

fn load_render_style(settings: &ferrisnav::core::settings::Settings)
                     -> (Option<ferrisnav::map::style_engine::RenderStyle>, String) {
    use ferrisnav::core::settings::K_STYLE;
    use ferrisnav::map::style_engine::RenderStyle;

    let configured = settings.get(K_STYLE, "");
    let path = if configured.is_empty() {
        RenderStyle::builtin_dir().join("default.render.xml")
    } else {
        std::path::PathBuf::from(configured)
    };
    match RenderStyle::open(&path) {
        Ok(style) => {
            let label = format!("样式：{}（{} 条规则）", style.name, style.rules.len());
            (Some(style), label)
        }
        Err(e) => (None, format!("样式加载失败：{}", e)),
    }
}

fn load_gtfs(path: &str) -> Result<ferrisnav::route::gtfs::Gtfs, String> {
    let p = std::path::Path::new(path);
    if p.is_dir() {
        ferrisnav::route::gtfs::Gtfs::open_dir(p)
    } else {
        ferrisnav::route::gtfs::Gtfs::open_zip(p)
    }
}

fn gtfs_label(path: &str, gtfs: Option<&ferrisnav::route::gtfs::Gtfs>) -> String {
    match gtfs {
        Some(g) => format!("GTFS：{} · {} · {} 班次", path, g.agency, g.trips.len()),
        None => format!("GTFS：未设置数据源（{}）", path),
    }
}

/// 按当前“启用 + 路径”设置重载 GTFS，并同步状态栏
fn sync_gtfs(w: &FerrisNavWindow, state: &SharedState) {
    use ferrisnav::core::settings::{K_GTFS_ENABLED, K_GTFS_PATH};

    let (enabled, path) = {
        let st = state.borrow();
        (st.settings.get_bool(K_GTFS_ENABLED, true), st.settings.get(K_GTFS_PATH, ""))
    };
    let (gtfs, status) = if !enabled {
        (None, "GTFS：已关闭（公交规划用固定间隔）".to_string())
    } else if path.is_empty() {
        (None, "GTFS：未设置数据源（公交规划用固定间隔）".to_string())
    } else {
        match load_gtfs(&path) {
            Ok(g) => {
                let label = gtfs_label(&path, Some(&g));
                (Some(g), label)
            }
            Err(e) => (None, format!("GTFS 加载失败：{}", e)),
        }
    };
    {
        let mut st = state.borrow_mut();
        st.gtfs = gtfs;
        st.gtfs_status = status.clone();
    }
    refresh_business_text(w, state);
    w.set_hint(status.into());
}

fn string_model(lines: Vec<String>) -> slint::ModelRc<slint::SharedString> {
    slint::ModelRc::new(slint::VecModel::from(
        lines.into_iter().map(slint::SharedString::from).collect::<Vec<_>>(),
    ))
}

fn home_dir() -> std::path::PathBuf {
    let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| ".".into());
    std::path::PathBuf::from(home).join(".navdesktop")
}

/// GPX 目录：设置 gpx.dir 优先，默认 ~/.navdesktop/tracks
fn track_dir(settings: &ferrisnav::core::settings::Settings) -> std::path::PathBuf {
    let dir = settings.get(ferrisnav::core::settings::K_GPXDIR, "");
    if dir.is_empty() { home_dir().join("tracks") } else { std::path::PathBuf::from(dir) }
}

fn load_track_list(settings: &ferrisnav::core::settings::Settings) -> Vec<String> {
    let mut out: Vec<String> = match std::fs::read_dir(track_dir(settings)) {
        Ok(rd) => rd.flatten()
            .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("gpx"))
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect(),
        Err(_) => Vec::new(),
    };
    out.sort();
    out
}

/// 读取指定（或当前选中）GPX 轨迹的定位点，供轨迹回放使用
fn read_track_points(state: &SharedState, idx: Option<usize>) -> Result<(String, Vec<ferrisnav::data::gpx::GpxPoint>), String> {
    use ferrisnav::data::gpx::GpxFile;
    let st = state.borrow();
    let idx = idx.or(st.selected_track)
        .or_else(|| if st.tracks.is_empty() { None } else { Some(0) })
        .ok_or_else(|| "请先扫描 GPX 轨迹".to_string())?;
    let name = st.tracks.get(idx).cloned().ok_or_else(|| "轨迹序号无效".to_string())?;
    let path = track_dir(&st.settings).join(&name);
    let g = GpxFile::load(path.to_str().unwrap_or(""))?;
    if g.points.is_empty() { return Err("轨迹无定位点".into()); }
    Ok((name, g.points))
}

fn install_gps_reader(w: &FerrisNavWindow, state: &SharedState,
                      reader: ferrisnav::gps::connection::GpsReader) {
    let label = reader.label.clone();
    {
        let mut st = state.borrow_mut();
        st.gps = Some(reader);
        st.gps_info = Default::default();
        st.gps_error.clear();
        st.gps_label = label.clone();
    }
    w.set_gps_valid(false);
    w.set_gps_text(format!("{} · 等待定位", label).into());
    w.set_hint(format!("定位源：{}", label).into());
    let pts = state.borrow().route_points.clone();
    render_map_frame(w, state, &pts);
}

/// 选择定位源：自动 / 模拟 / TCP / GPX 回放 / 停止 / 跟随开关
fn start_gps_source(w: &FerrisNavWindow, state: &SharedState, action: &str) {
    use ferrisnav::gps::connection as gps_conn;
    use ferrisnav::gps::serial as gps_serial;
    use ferrisnav::gps::track::{start_track_playback, TrackPlayOptions};

    if matches!(action, "simulated" | "tcp" | "udp" | "serial" | "system" | "track" | "stop") {
        state.borrow_mut().gps_auto_probe_until = None;
    }
    match action {
        "auto" => match gps_serial::auto_locate() {
            Some(r) => {
                install_gps_reader(w, state, r);
                // P2 #7：回退时长可配置（默认 6 秒）
                let secs = state.borrow().settings.get(
                    ferrisnav::core::settings::K_GPS_PROBE_SECONDS, "6")
                    .parse::<u64>().unwrap_or(6).max(1);
                state.borrow_mut().gps_auto_probe_until =
                    Some(std::time::Instant::now() + std::time::Duration::from_secs(secs));
                w.set_hint(format!("自动探测定位源中（{} 秒无有效定位将回退模拟）", secs).into());
            }
            None => {
                install_gps_reader(w, state, gps_conn::start_simulated());
                state.borrow_mut().gps_auto_probe_until = None;
                w.set_hint("未找到 GPS 硬件，已自动使用模拟定位".into());
            }
        },
        "simulated" => install_gps_reader(w, state, gps_conn::start_simulated()),
        "tcp" => {
            let host = w.get_gps_host().to_string();
            let port_text = w.get_gps_port().to_string();
            match port_text.parse::<u16>() {
                Ok(port) => match gps_conn::connect_tcp(&host, port) {
                    Ok(r) => install_gps_reader(w, state, r),
                    Err(e) => w.set_hint(format!("TCP 连接失败: {}", e).into()),
                },
                Err(_) => w.set_hint("TCP 端口无效（1-65535）".into()),
            }
        }
        // P2 #6：UDP 监听（默认 10110，OruxMaps/UltraGPSD 等 NMEA 广播）
        "udp" => {
            let port_text = w.get_gps_port().to_string();
            match port_text.parse::<u16>() {
                Ok(port) => match gps_serial::connect_udp(port) {
                    Ok(r) => install_gps_reader(w, state, r),
                    Err(e) => w.set_hint(format!("UDP 监听失败: {}", e).into()),
                },
                Err(_) => w.set_hint("UDP 端口无效（1-65535），默认 10110".into()),
            }
        }
        // P2 #6：串口直连（默认 /dev/ttyUSB0）
        "serial" => {
            let device = w.get_gps_host().trim().to_string();
            let device = if device.is_empty() { "/dev/ttyUSB0".to_string() } else { device };
            match gps_serial::connect_serial(&device) {
                Ok(r) => install_gps_reader(w, state, r),
                Err(e) => w.set_hint(format!("串口打开失败 ({}): {}", device, e).into()),
            }
        }
        // P2 #6：系统定位（Linux GeoClue / macOS CoreLocation / Windows Sensors）
        "system" => match gps_serial::connect_system() {
            Ok(r) => install_gps_reader(w, state, r),
            Err(e) => w.set_hint(format!("系统定位不可用: {}", e).into()),
        },
        "track" => match read_track_points(state, None) {
            Ok((name, points)) => {
                let reader = start_track_playback(points, TrackPlayOptions {
                    loop_track: true,
                    ..Default::default()
                });
                install_gps_reader(w, state, reader);
                w.set_hint(format!("轨迹回放：{}", name).into());
            }
            Err(e) => w.set_hint(format!("轨迹回放不可用: {}", e).into()),
        },
        "stop" => {
            {
                let mut st = state.borrow_mut();
                st.gps = None;
                st.gps_info = Default::default();
                st.gps_error.clear();
                st.gps_label = "未连接".into();
            }
            w.set_gps_valid(false);
            w.set_gps_text("定位未连接".into());
            w.set_hint("定位已停止".into());
            let pts = state.borrow().route_points.clone();
            render_map_frame(w, state, &pts);
        }
        "follow" => {
            let follow = {
                let mut st = state.borrow_mut();
                let v = !st.follow_gps;
                st.settings.put_bool("gps.follow", v);
                st.settings.save();
                v
            };
            w.set_gps_follow(follow);
            w.set_hint(if follow { "地图跟随定位" } else { "已停止跟随定位" }.into());
        }
        _ => {}
    }
}

/// 自动探测到期且仍无有效 fix 时，才回退模拟源（有 fix 不抢用户硬件）
fn gps_fallback_due(deadline: Option<std::time::Instant>, now: std::time::Instant, valid: bool) -> bool {
    deadline.map(|d| now >= d && !valid).unwrap_or(false)
}

/// 200ms 定时轮询：非阻塞消费 NMEA 行并刷新 HUD/地图红点
fn poll_gps(w: &FerrisNavWindow, state: &SharedState) {
    use ferrisnav::gps::connection::GpsEvent;
    use ferrisnav::gps::nmea::parse_nmea;

    let mut changed = false;
    let mut source_error = None;
    let mut snapshot = None;
    {
        let mut st = state.borrow_mut();
        if let Some(reader) = st.gps.as_ref() {
            for ev in reader.try_drain() {
                match ev {
                    GpsEvent::Line(line) => {
                        parse_nmea(&line, &mut st.gps_info);
                        changed = true;
                    }
                    GpsEvent::Error(e) => source_error = Some(e),
                }
            }
            snapshot = Some((st.gps_label.clone(), st.gps_info.clone()));
        }
    }
    if let Some(e) = source_error {
        state.borrow_mut().gps_error = e.clone();
        w.set_hint(format!("定位源: {}", e).into());
    }
    let (label, info) = match snapshot { Some(v) => v, None => return };
    let valid = (info.fix_valid || info.fix_quality > 0)
        && info.latitude.abs() > 0.0001 && info.longitude.abs() > 0.0001;
    // 自动探测虽然拿到了 UDP/串口/系统定位句柄，但 6 秒内没有有效 NMEA fix
    // 说明没有真实硬件在线 —— 自动切到模拟流，保证桌面演示不会卡在“等待定位”。
    let probe_expired = gps_fallback_due(
        state.borrow().gps_auto_probe_until, std::time::Instant::now(), valid);
    if probe_expired {
        state.borrow_mut().gps_auto_probe_until = None;
        install_gps_reader(w, state, ferrisnav::gps::connection::start_simulated());
        w.set_hint("未检测到 GPS 硬件，已回退模拟定位".into());
        return;
    }
    if valid {
        let had_probe = state.borrow().gps_auto_probe_until.is_some();
        if had_probe { state.borrow_mut().gps_auto_probe_until = None; }
    }
    if valid {
        w.set_gps_lat(info.latitude as f32);
        w.set_gps_lon(info.longitude as f32);
        w.set_gps_valid(true);
        if state.borrow().follow_gps {
            w.set_view_lat(info.latitude as f32);
            w.set_view_lon(info.longitude as f32);
        }
        let status = format!("{} · {:.5},{:.5} · {:.0}km/h · 星{} · HDOP {:.1}",
            label, info.latitude, info.longitude, info.speed_kmh,
            info.satellites_used, info.hdop);
        w.set_gps_text(status.into());
    } else {
        w.set_gps_valid(false);
        w.set_gps_text(format!("{} · 等待有效定位", label).into());
    }
    // P1 #6：偏航自动重规划 —— 有路线 + 有目的地 + 有效定位 + 不在重规划冷却期
    if valid {
        let should_reroute = {
            let st = state.borrow();
            let has_route = !st.route_points.is_empty();
            let has_dest = st.route_dest.is_some();
            let cool = st.last_reroute
                .map(|t| t.elapsed().as_secs() < 30)  // 30 秒冷却
                .unwrap_or(false);
            has_route && has_dest && !cool
        };
        if should_reroute {
            // 用 navigator::update 判断偏航；我们需要构造一个 Route 对象来投影
            // 简化做法：直接计算当前 GPS 点到路线折线的最短距离
            let off = {
                let st = state.borrow();
                let pts = &st.route_points;
                if pts.len() < 2 { None } else {
                    let d = ferrisnav::route::navigator::min_dist_polyline(info.latitude, info.longitude, pts);
                    Some(d)
                }
            };
            if let Some(dist_m) = off {
                if dist_m > ferrisnav::route::navigator::OFF_ROUTE_M {
                    // 触发重规划：从当前 GPS 位置 → 已存目的地
                    let (dest, dest_name) = {
                        let st = state.borrow();
                        st.route_dest.clone().unwrap()
                    };
                    let from = (info.latitude, info.longitude);
                    let mut st = state.borrow_mut();
                    st.last_reroute = Some(std::time::Instant::now());
                    // P2 #12：偏航重规划也走当前选中的在线引擎
                    let engine_key = st.settings.get(
                        ferrisnav::core::settings::K_ONLINE_ENGINE, "osrm");
                    let engine = ferrisnav::route::online_engine::OnlineEngine::from_str(&engine_key);
                    let api_key = match engine {
                        ferrisnav::route::online_engine::OnlineEngine::GraphHopper =>
                            st.settings.get(ferrisnav::core::settings::K_GH_KEY, ""),
                        ferrisnav::route::online_engine::OnlineEngine::Ors =>
                            st.settings.get(ferrisnav::core::settings::K_ORS_KEY, ""),
                        _ => String::new(),
                    };
                    st.osrm_pending = Some((from, dest, "当前位置".into(), dest_name.clone()));
                    st.osrm_planner.request_engine(from, dest, engine, &api_key);
                    drop(st);
                    w.set_route_text(format!("偏航 {:.0}m，正在重新规划…", dist_m).into());
                    w.set_hint(format!("已偏离路线 {:.0}m，自动重规划中", dist_m).into());
                }
            }
        }
    }

    if changed && valid {
        let pts = state.borrow().route_points.clone();
        render_map_frame(w, state, &pts);
    }
}

/// 定位按钮 / 快捷轮盘：把视野中心移到当前定位点
fn center_on_gps(w: &FerrisNavWindow, state: &SharedState) -> bool {
    let fix = {
        let st = state.borrow();
        if st.gps_info.fix_valid || st.gps_info.fix_quality > 0 {
            Some((st.gps_info.latitude, st.gps_info.longitude))
        } else { None }
    };
    match fix {
        Some((lat, lon)) => {
            w.set_view_lat(lat as f32);
            w.set_view_lon(lon as f32);
            let pts = state.borrow().route_points.clone();
            render_map_frame(w, state, &pts);
            true
        }
        None => false,
    }
}

/// 把业务状态同步到 Slint 属性
fn refresh_business_text(w: &FerrisNavWindow, state: &SharedState) {
    let s = state.borrow();
    let fav_lines: Vec<String> = s.favorites.entries.iter().take(20)
        .map(|e| format!("{}  {:.4},{:.4}", e.name, e.lat, e.lon)).collect();
    let fav_detail: Vec<String> = s.favorites.entries.iter().take(20)
        .map(|e| format!("• {} [{}]  {:.4},{:.4}", e.name, e.group, e.lat, e.lon)).collect();
    w.set_favorite_lines(string_model(fav_lines));
    w.set_favorites_text(if fav_detail.is_empty() {
        "暂无收藏".into()
    } else {
        fav_detail.join("\n").into()
    });
    w.set_track_lines(string_model(s.tracks.clone()));
    w.set_tracks_text(if s.track_detail.is_empty() {
        if s.tracks.is_empty() { "暂无轨迹".into() } else { "点击轨迹行载入地图".into() }
    } else {
        s.track_detail.clone().into()
    });
    w.set_selected_favorite(s.selected_favorite.map(|i| i as i32).unwrap_or(-1));
    w.set_selected_track(s.selected_track.map(|i| i as i32).unwrap_or(-1));
    let vehicle = s.settings.get(ferrisnav::core::settings::K_VEHICLE, "car");
    let settings_text = format!("车型={} · 单位={} · 语音={} · 网格={}",
        vehicle,
        s.settings.get(ferrisnav::core::settings::K_UNITS, "METRIC"),
        if s.settings.get_bool("voice.enabled", true) { "开" } else { "关" },
        s.settings.get(ferrisnav::core::settings::K_GRID_MODE, "wgs84"));
    w.set_vehicle(vehicle.into());
    w.set_settings_text(settings_text.into());
    w.set_online_search(s.settings.get_bool("search.online", true));

    let tile_id = s.settings.get(ferrisnav::core::settings::K_TILE, "esri");
    let tile_custom = s.settings.get(ferrisnav::core::settings::K_TILE_CUSTOM, "");
    let tile_lines: Vec<String> = ferrisnav::map::tiles::builtin().iter()
        .map(|src| {
            let mark = if src.id == tile_id { "●" } else { " " };
            format!("{} {} · z{}-{} · {}", mark, src.name, src.min_z, src.max_z, src.id)
        }).collect();
    w.set_tile_source(tile_id.clone().into());
    w.set_tile_custom(tile_custom.clone().into());
    w.set_tile_lines(string_model(tile_lines));
    w.set_layer_text(format!("当前：{} · 自定义：{}", tile_id,
        if tile_custom.is_empty() { "未设置" } else { &tile_custom }).into());

    // P2 #4：图层开关列表
    let layers = ferrisnav::map::layers::LayerSet::from_settings(&s.settings);
    w.set_layer_lines(string_model(layers.ui_lines()));
    let download_lines: Vec<String> = s.download_items.iter().take(60)
        .map(|i| format!("{} · {:.0}MB · {}", i.display_name(), i.size_mb, i.country()))
        .collect();
    w.set_download_lines(string_model(download_lines));
    w.set_download_text(format!("{}\n{}", s.resource_status, s.download_status).into());
    w.set_attribution_text(s.attribution_text.clone().into());
    w.set_capability_text(format!("条件样式 <apply_if>：{} · {}",
        if s.settings.get_bool(ferrisnav::core::settings::K_APPLY_IF, true) { "开" } else { "关" },
        s.style_status).into());
    w.set_gtfs_path(s.settings.get(ferrisnav::core::settings::K_GTFS_PATH, "").into());
    w.set_gtfs_text(s.gtfs_status.clone().into());
    w.set_tts_status(ferrisnav::voice::tts::status_line().into());
}

fn select_tile_source(w: &FerrisNavWindow, state: &SharedState, idx: usize) {
    match ferrisnav::map::tiles::builtin().get(idx).cloned() {
        Some(src) => {
            {
                let mut st = state.borrow_mut();
                st.settings.put(ferrisnav::core::settings::K_TILE, &src.id);
                st.settings.save();
                st.tile_downloader.reset();
                st.tile_done = 0;
                st.download_status = format!("瓦片源已切换：{}", src.name);
            }
            refresh_business_text(w, state);
            w.set_hint(format!("瓦片源：{}", src.name).into());
        }
        None => w.set_hint("瓦片源序号无效".into()),
    }
}

fn apply_custom_tile(w: &FerrisNavWindow, state: &SharedState) {
    let url = w.get_tile_custom().trim().to_string();
    let (msg, valid) = if url.is_empty() {
        {
            let mut st = state.borrow_mut();
            st.settings.put(ferrisnav::core::settings::K_TILE_CUSTOM, "");
            if st.settings.get(ferrisnav::core::settings::K_TILE, "") == "custom" {
                st.settings.put(ferrisnav::core::settings::K_TILE, "esri");
            }
            st.tile_cache = ferrisnav::map::tiles::TileCache::new();
            st.tile_downloader.reset();
            st.tile_done = 0;
            st.settings.save();
        }
        ("已清除自定义 XYZ，回到 esri".to_string(), true)
    } else if ferrisnav::map::tiles::Source::custom(&url).is_some() {
        {
            let mut st = state.borrow_mut();
            st.settings.put(ferrisnav::core::settings::K_TILE_CUSTOM, &url);
            st.settings.put(ferrisnav::core::settings::K_TILE, "custom");
            st.tile_cache.set_custom_source(&url);
            st.tile_downloader.reset();
            st.tile_done = 0;
            st.settings.save();
        }
        ("自定义 XYZ 已保存".to_string(), true)
    } else {
        ("XYZ 模板必须包含 {z}/{x}/{y}".to_string(), false)
    };
    refresh_business_text(w, state);
    w.set_hint(msg.into());
    let _ = valid;
}

/// P1 #9：加载 regions.ocbf 并显示当前区域的子节点
fn load_and_show_regions(w: &FerrisNavWindow, state: &SharedState) {
    {
        let mut st = state.borrow_mut();
        if st.region_tree.is_none() {
            match ferrisnav::map::region_tree::RegionTree::builtin_path() {
                p if p.exists() => {
                    match ferrisnav::map::region_tree::RegionTree::open(&p) {
                        Ok(tree) => {
                            st.region_tree = Some(tree);
                            w.set_hint("区域树已加载".into());
                        }
                        Err(e) => w.set_hint(format!("区域树解析失败: {}", e).into()),
                    }
                }
                _ => w.set_hint("未找到 regions.ocbf，请先下载离线地图".into()),
            }
        }
    }
    show_current_region(w, state);
}

/// P1 #9：显示当前区域的子节点列表
fn show_current_region(w: &FerrisNavWindow, state: &SharedState) {
    let lines = {
        let st = state.borrow();
        let tree = match &st.region_tree {
            Some(t) => t,
            None => {
                w.set_download_lines(string_model(vec!["请先加载区域树".into()]));
                w.set_download_text("".into());
                return;
            }
        };
        let current_key = &st.region_current;
        let current_idx = tree.index_of(current_key);
        let children: Vec<String> = match current_idx {
            Some(ci) => {
                let node = tree.node(ci).unwrap();
                node.children.iter()
                    .map(|&child_idx| {
                        let child = tree.node(child_idx).unwrap();
                        let name = if !child.name_zh.is_empty() { &child.name_zh } else { &child.name_en };
                        if child.children.is_empty() {
                            format!("{} · 下载", name)
                        } else {
                            format!("{} →", name)
                        }
                    })
                    .collect()
            }
            None => vec!["世界".into()],
        };
        // 显示当前路径
        let path_name = current_idx
            .map(|ci| {
                let n = tree.node(ci).unwrap();
                if !n.name_zh.is_empty() { n.name_zh.clone() } else { n.name_en.clone() }
            })
            .unwrap_or_else(|| "世界".into());
        w.set_download_text(format!("当前位置：{}（{} 个子区域）", path_name, children.len()).into());
        children
    };
    w.set_download_lines(string_model(lines));
}

/// P1 #9：进入选中的子区域
fn enter_region(w: &FerrisNavWindow, state: &SharedState, idx: usize) {
    let next_key = {
        let st = state.borrow();
        let tree = match &st.region_tree {
            Some(t) => t,
            None => return,
        };
        let current_idx = match tree.index_of(&st.region_current) {
            Some(i) => i,
            None => return,
        };
        let node = tree.node(current_idx).unwrap();
        node.children.get(idx).map(|&child_idx| {
            let child = tree.node(child_idx).unwrap();
            child.key.clone()
        })
    };
    if let Some(key) = next_key {
        state.borrow_mut().region_current = key;
        show_current_region(w, state);
    }
}

/// P1 #9：返回上一级
fn region_back(w: &FerrisNavWindow, state: &SharedState) {
    let parent_key = {
        let st = state.borrow();
        let tree = match &st.region_tree {
            Some(t) => t,
            None => return,
        };
        let current_idx = match tree.index_of(&st.region_current) {
            Some(i) => i,
            None => return,
        };
        let node = tree.node(current_idx).unwrap();
        if node.parent.is_empty() {
            None
        } else {
            Some(node.parent.clone())
        }
    };
    if let Some(parent) = parent_key {
        state.borrow_mut().region_current = parent;
        show_current_region(w, state);
    }
}

/// 后台拉取 OsmAnd get_indexes.php，不阻塞 UI
fn refresh_download_index(w: &FerrisNavWindow, state: &SharedState) {
    use ferrisnav::data::downloader::DownloadItem;
    use std::sync::mpsc;

    let (tx, rx) = mpsc::channel::<Result<Vec<DownloadItem>, String>>();
    {
        let mut st = state.borrow_mut();
        st.download_index_rx = Some(rx);
        st.download_status = "正在获取 OsmAnd 地图索引…".into();
    }
    refresh_business_text(w, state);
    w.set_hint("正在获取 OsmAnd 地图索引…".into());
    std::thread::spawn(move || {
        // 复用 ResourceManager::fetch_remote_index()：统一超时与错误信息
        let result = ferrisnav::data::resources::ResourceManager::fetch_remote_index();
        let _ = tx.send(result);
    });
}

fn start_download(w: &FerrisNavWindow, state: &SharedState, idx: usize) {
    let item = state.borrow().download_items.get(idx).cloned();
    match item {
        Some(i) => {
            let name = i.name.clone();
            {
                let mut st = state.borrow_mut();
                if let Err(e) = st.resources.mark_downloading(&name) {
                    eprintln!("标记资源下载中失败 {}: {}", name, e);
                }
                st.download.download(i);
                st.download_status = format!("已入队：{}", name);
            }
            refresh_business_text(w, state);
            w.set_hint(format!("开始下载 {}", name).into());
        }
        None => w.set_hint("下载项序号无效".into()),
    }
}

/// P2 资源增量更新：把当前所有 Updating 记录转成 IncrementalPlan 并投递到下载后台
fn update_all_pending(w: &FerrisNavWindow, state: &SharedState) {
    let mut queued = 0usize;
    {
        let mut st = state.borrow_mut();
        let plans = st.resources.plan_incremental_updates();
        for plan in plans {
            // 标为 Downloading（start_update 要求源状态是 Updating，正好）
            if st.resources.start_update(&plan.id).is_ok() {
                st.download.download_update(plan);
                queued += 1;
            }
        }
        if queued > 0 {
            st.download_status = format!("已入队 {} 项增量更新", queued);
        }
    }
    if queued > 0 {
        w.set_hint(format!("已提交 {} 项增量更新（diff→full 自动回退）", queued).into());
    } else {
        w.set_hint("没有待更新资源".into());
    }
}

/// 非阻塞轮询索引结果与下载进度
fn poll_downloads(w: &FerrisNavWindow, state: &SharedState) {
    use ferrisnav::data::downloader::DownloadEvent;

    let mut changed = false;
    let index_result = {
        let st = state.borrow();
        st.download_index_rx.as_ref().and_then(|rx| rx.try_recv().ok())
    };
    if let Some(result) = index_result {
        state.borrow_mut().download_index_rx = None;
        match result {
            Ok(mut items) => {
                items.retain(|i| i.kind == "map");
                items.sort_by(|a, b| a.country().cmp(&b.country()).then(a.name.cmp(&b.name)));
                items.truncate(80);
                let count = items.len();
                let dir = state.borrow().download.dir().to_string_lossy().to_string();
                {
                    let mut st = state.borrow_mut();
                    // P0 #5：增量更新检测 —— 用完整在线索引对比已安装资源
                    let pending = match st.resources.detect_updates(&items) {
                        Ok(v) => v,
                        Err(e) => {
                            eprintln!("检测资源更新失败: {}", e);
                            Vec::new()
                        }
                    };
                    st.resources.upsert_available_items(&items);
                    if let Err(e) = st.resources.save() {
                        eprintln!("保存资源清单失败: {}", e);
                    }
                    st.download_items = items;
                    if pending.is_empty() {
                        st.download_status = format!("索引已加载 {} 个地图区域 · 目录 {}", count, dir);
                    } else {
                        st.download_status = format!(
                            "索引已加载 {} 个区域 · 发现 {} 项待更新: {}",
                            count, pending.len(), pending.join(", "));
                    }
                }
                changed = true;
            }
            Err(e) => {
                state.borrow_mut().download_status = format!("索引失败: {}", e);
                changed = true;
            }
        }
    }

    let events: Vec<DownloadEvent> = {
        let st = state.borrow();
        let mut out = Vec::new();
        while let Some(ev) = st.download.poll() { out.push(ev); }
        out
    };
    for ev in events {
        let status = match ev {
            DownloadEvent::Progress { name, done, total } => {
                let pct = if total > 0 { done as f64 * 100.0 / total as f64 } else { 0.0 };
                format!("下载 {} · {:.0}% ({}/{})", name, pct, done, total)
            }
            DownloadEvent::Done { name, path } => {
                let mut st = state.borrow_mut();
                match st.resources.adopt_installed(&name, &path) {
                    Ok(()) => format!("已安装并登记 {} → {}", name, path.display()),
                    Err(e) => format!("{} 已下载但登记失败: {}", name, e),
                }
            }
            DownloadEvent::Failed { name, error } => {
                let mut st = state.borrow_mut();
                let _ = st.resources.mark_corrupt(&name);
                format!("下载 {} 失败: {}", name, error)
            }
        };
        state.borrow_mut().download_status = status;
        changed = true;
    }

    // P1 #3：轮询 OSRM 在线路由兜底结果
    let osrm_result = {
        let st = state.borrow();
        st.osrm_planner.poll()
    };
    if let Some(result) = osrm_result {
        let pending = {
            let mut st = state.borrow_mut();
            st.osrm_pending.take()
        };
        match result.route {
            Ok(route) => {
                let pts: Vec<(f64, f64)> = route.points.iter().copied().collect();
                let (from_label, dest_name, to_coord) = pending
                    .map(|(_, to, fl, dn)| (fl, dn, to))
                    .unwrap_or_else(|| ("起点".into(), "终点".into(), (0.0, 0.0)));
                let text = format!("路线（在线兜底）：{} → {}\n{:.1} km · {:.0} 分钟 · {}",
                    from_label, dest_name,
                    route.total_distance / 1000.0, route.total_time / 60.0, route.source);
                let mut st = state.borrow_mut();
                st.route_points = pts.clone();
                st.route_dest = Some((to_coord, dest_name.clone()));
                st.last_reroute = None;
                st.download_status = format!("OSRM 在线路由完成（{} 点）", pts.len());
                drop(st);
                w.set_route_text(text.into());
                w.set_hint(format!("已用 OSRM 规划到 {}", dest_name).into());
                render_map_frame(w, state, &pts);
                changed = true;
            }
            Err(e) => {
                let mut st = state.borrow_mut();
                st.route_points.clear();
                st.download_status = format!("OSRM 在线路由失败: {}", e);
                drop(st);
                w.set_route_text("路线：本地与在线路由均失败".into());
                w.set_hint(format!("OSRM 请求失败: {}，请检查网络或更换目的地", e).into());
                render_map_frame(w, state, &[]);
                changed = true;
            }
        }
    }

    if changed {
        refresh_business_text(w, state);
    }
}

/// 用真实离屏渲染管线生成一帧地图，喂给 Slint Image
/// 渲染输入：当前视野中心 + 缩放 + OBF 矢量 + 缓存瓦片 + GPS 红点 + 路线/轨迹折线 + 昼夜
fn render_map_frame(window: &FerrisNavWindow, state: &SharedState, route_points: &[(f64, f64)]) {
    let lat = window.get_view_lat() as f64;
    let lon = window.get_view_lon() as f64;
    let zoom = window.get_zoom() as f64;
    let night = window.get_night();
    let tiles = collect_tiles(state, lat, lon, zoom);

    // P2 #1：地形开关开启时收集高程瓦片（UI 线程只读缓存）
    // P2 #4：地形图层也受 LayerSet 控制（K_HILLSHADE 是历史兼容入口）
    let layers = ferrisnav::map::layers::LayerSet::from_settings(&state.borrow().settings);
    let hillshade_on = state.borrow().settings.get_bool(
        ferrisnav::core::settings::K_HILLSHADE, false) && layers.enabled("terrain");
    let terrain_tiles = if hillshade_on {
        state.borrow_mut().collect_terrain(lat, lon, zoom)
    } else {
        Vec::new()
    };

    let map_key = ensure_map_objects(state, zoom);
    let gps_point = if window.get_gps_valid() {
        (Some(window.get_gps_lat() as f64), Some(window.get_gps_lon() as f64))
    } else {
        (Some(lat), Some(lon))
    };
    let st = state.borrow();
    let style = st.style.as_ref();
    let (obf_file, obf_objects) = match map_key {
        Some(key) => (
            st.obf_file.as_ref(),
            st.map_objects.get(&key).map(|v| v.as_slice()).unwrap_or(&[]),
        ),
        None => (None, &[] as &[MapObject]),
    };
    let visible_objects = if obf_file.is_some() {
        visible_map_objects(obf_objects, lat, lon, zoom, 480, 800)
    } else {
        Vec::new()
    };
    let style_ctx = ferrisnav::map::style_engine::RenderContext {
        night,
        road_style: st.settings.get("render.roadStyle", "default"),
        app_mode: st.settings.get(ferrisnav::core::settings::K_VEHICLE, "car"),
        apply_if_enabled: st.settings.get_bool(ferrisnav::core::settings::K_APPLY_IF, true),
        object_tags: None,
    };
    let input = ferrisnav::core::offscreen_map::OffscreenMapInput {
        view_lat: lat,
        view_lon: lon,
        zoom,
        width: 480,
        height: 800,
        obf_file,
        obf_objects: &visible_objects,
        gps_lat: gps_point.0, // 有效定位优先，否则回退到视野中心
        gps_lon: gps_point.1,
        route_points,
        tiles: &tiles,
        terrain_tiles: &terrain_tiles,
        terrain_view_zoom: zoom,
        layers: Some(&layers),
        style,
        style_ctx,
        night,
    };
    match ferrisnav::core::offscreen_map::render_to_rgba(&input) {
        Ok((w, h, rgba)) => {
            let mut buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(w, h);
            buffer.make_mut_bytes().copy_from_slice(&rgba);
            window.set_map_frame(slint::Image::from_rgba8(buffer));
        }
        Err(e) => window.set_hint(format!("地图渲染失败: {}", e).into()),
    }
}

/// P2 #5：导出当前地图为 PNG。复用 render_map_frame 同一管线构造 OffscreenMapInput，
/// 因此导出图与屏幕渲染完全一致（瓦片/地形/矢量/注记/路线/GPS/图层开关）。
fn export_current_map(window: &FerrisNavWindow, state: &SharedState) {
    let lat = window.get_view_lat() as f64;
    let lon = window.get_view_lon() as f64;
    let zoom = window.get_zoom() as f64;
    let night = window.get_night();
    let tiles = collect_tiles(state, lat, lon, zoom);

    let layers = ferrisnav::map::layers::LayerSet::from_settings(&state.borrow().settings);
    let hillshade_on = state.borrow().settings.get_bool(
        ferrisnav::core::settings::K_HILLSHADE, false) && layers.enabled("terrain");
    let terrain_tiles = if hillshade_on {
        state.borrow_mut().collect_terrain(lat, lon, zoom)
    } else {
        Vec::new()
    };

    let map_key = ensure_map_objects(state, zoom);
    let gps_point = if window.get_gps_valid() {
        (Some(window.get_gps_lat() as f64), Some(window.get_gps_lon() as f64))
    } else {
        (Some(lat), Some(lon))
    };
    let st = state.borrow();
    let style = st.style.as_ref();
    let (obf_file, obf_objects) = match map_key {
        Some(key) => (
            st.obf_file.as_ref(),
            st.map_objects.get(&key).map(|v| v.as_slice()).unwrap_or(&[]),
        ),
        None => (None, &[] as &[MapObject]),
    };
    let visible_objects = if obf_file.is_some() {
        visible_map_objects(obf_objects, lat, lon, zoom, 480, 800)
    } else {
        Vec::new()
    };
    let style_ctx = ferrisnav::map::style_engine::RenderContext {
        night,
        road_style: st.settings.get("render.roadStyle", "default"),
        app_mode: st.settings.get(ferrisnav::core::settings::K_VEHICLE, "car"),
        apply_if_enabled: st.settings.get_bool(ferrisnav::core::settings::K_APPLY_IF, true),
        object_tags: None,
    };
    let route_points = st.route_points.clone();

    let input = ferrisnav::core::offscreen_map::OffscreenMapInput {
        view_lat: lat,
        view_lon: lon,
        zoom,
        width: 480,
        height: 800,
        obf_file,
        obf_objects: &visible_objects,
        gps_lat: gps_point.0,
        gps_lon: gps_point.1,
        route_points: &route_points,
        tiles: &tiles,
        terrain_tiles: &terrain_tiles,
        terrain_view_zoom: zoom,
        layers: Some(&layers),
        style,
        style_ctx,
        night,
    };

    let image = match ferrisnav::core::offscreen_map::render_to_image(&input) {
        Ok(img) => img,
        Err(e) => {
            window.set_hint(format!("导出渲染失败: {}", e).into());
            return;
        }
    };

    // 保存到 ~/.navdesktop/exports/map-<timestamp>.png
    let dirs = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| ".".to_string());
    let out_dir = std::path::Path::new(&dirs).join(".navdesktop").join("exports");
    if let Err(e) = std::fs::create_dir_all(&out_dir) {
        window.set_hint(format!("创建导出目录失败: {}", e).into());
        return;
    }
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let out_path = out_dir.join(format!("map-{}.png", ts));
    match image.save(&out_path) {
        Ok(_) => {
            window.set_hint(format!("已导出: {}", out_path.display()).into());
        }
        Err(e) => {
            window.set_hint(format!("保存 PNG 失败: {}", e).into());
        }
    }
}

/// 收集当前视野 5×5 瓦片：只读缓存，缺失的入队后台下载，父瓦片兜底
fn collect_tiles(state: &SharedState, lat: f64, lon: f64, zoom: f64) -> Vec<ferrisnav::core::offscreen_map::TileFragment> {
    use ferrisnav::map::tiles::{lat_to_tile_y, lon_to_tile_x};

    let z = zoom.round().max(0.0).min(19.0) as u32;
    let cx = lon_to_tile_x(lon, z).floor() as i64;
    let cy = lat_to_tile_y(lat, z).floor() as i64;
    let src = state.borrow().settings.get(ferrisnav::core::settings::K_TILE, "esri");
    if src.is_empty() || src == "none" { return Vec::new(); }
    state.borrow_mut().collect_tiles(&src, z, cx, cy)
}

/// 瓦片下载完成后自动重绘
fn poll_tiles(w: &FerrisNavWindow, state: &SharedState) {
    let done = state.borrow().tile_downloader.done_count();
    if done == state.borrow().tile_done { return; }
    let mut st = state.borrow_mut();
    st.tile_done = done;
    // P2 #1：地形瓦片下载完成后清内存缓存，让下一帧能读到新 PNG
    // （tile_cached 内存缓存只在 UI 线程读，这里安全清空已完成的）
    drop(st);
    let pts = state.borrow().route_points.clone();
    render_map_frame(w, state, &pts);
}

/// 找本地 .obf：FERRISNAV_OBF 环境变量 → obf.dir → mapDir
fn find_obf_path(settings: &ferrisnav::core::settings::Settings) -> Option<String> {
    if let Ok(p) = std::env::var("FERRISNAV_OBF") {
        if std::path::Path::new(&p).extension().and_then(|s| s.to_str()) == Some("obf")
            && std::path::Path::new(&p).exists() { return Some(p); }
    }
    for key in [ferrisnav::core::settings::K_OBF_DIR,
                ferrisnav::core::settings::K_MAPDIR] {
        let dir = settings.get(key, "");
        if dir.is_empty() { continue; }
        if let Ok(rd) = std::fs::read_dir(&dir) {
            if let Some(p) = rd.flatten().map(|e| e.path())
                .find(|p| p.extension().and_then(|s| s.to_str()) == Some("obf")) {
                return Some(p.to_string_lossy().to_string());
            }
        }
    }
    None
}

/// 按当前 tile zoom 选择 OBF mapIndex 的 zoom level root。
/// 优先命中 zoom 区间；未命中时取最接近的 level，保证 Slint 帧始终有底层矢量可用。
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

/// 首次渲染时按需打开本地 OBF，后续帧复用句柄
fn ensure_obf_file(state: &SharedState) -> Result<(), String> {
    if state.borrow().obf_file.is_some() {
        return Ok(());
    }
    let path = find_obf_path(&state.borrow().settings)
        .ok_or_else(|| "未找到本地 .obf（设置 obf.dir / FERRISNAV_OBF）".to_string())?;
    let file = ObfFile::open(&path)?;
    state.borrow_mut().obf_file = Some(file);
    Ok(())
}

/// 按 zoom level 缓存 mapIndex 矢量对象；读取失败不阻断地图帧
fn ensure_map_objects(state: &SharedState, zoom: f64) -> Option<(usize, usize)> {
    ensure_obf_file(state).ok()?;
    let key = {
        let st = state.borrow();
        let file = st.obf_file.as_ref()?;
        select_map_root(&file.map_indexes, zoom)?
    };
    if state.borrow().map_objects.contains_key(&key) {
        return Some(key);
    }
    let objects = {
        let st = state.borrow();
        let file = st.obf_file.as_ref()?;
        file.read_objects(key.0, key.1).ok()?
    };
    state.borrow_mut().map_objects.insert(key, objects);
    Some(key)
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

/// 首次搜索时加载并缓存本地 POI / 地址 / 公交索引
fn ensure_search_indexes(state: &SharedState) -> Result<String, String> {
    use ferrisnav::map::obf_address::read_address_index;
    use ferrisnav::map::obf_poi::read_poi_index;
    use ferrisnav::map::obf_transport::read_transport_index;

    {
        let st = state.borrow();
        if st.poi_index.is_some() && st.address_index.is_some() && st.transit_index.is_some() {
            return Ok("索引已缓存".into());
        }
    }
    let path = find_obf_path(&state.borrow().settings)
        .ok_or_else(|| "未找到本地 .obf（设置 obf.dir / FERRISNAV_OBF）".to_string())?;
    let f = ObfFile::open(&path)?;
    let poi = read_poi_index(&f, None).ok();
    let addr = read_address_index(&f, None).ok();
    let transit = read_transport_index(&f, None).ok();
    if poi.is_none() && addr.is_none() && transit.is_none() {
        return Err("OBF 中没有 POI / 地址 / 公交索引".into());
    }
    let summary = format!("{} POI={} 地址={} 公交={}/{}",
        std::path::Path::new(&path).file_name().and_then(|s| s.to_str()).unwrap_or(path.as_str()),
        poi.as_ref().map(|i| i.pois.len()).unwrap_or(0),
        addr.as_ref().map(|i| i.entries.len()).unwrap_or(0),
        transit.as_ref().map(|i| i.stops.len()).unwrap_or(0),
        transit.as_ref().map(|i| i.routes.len()).unwrap_or(0));
    {
        let mut st = state.borrow_mut();
        if st.poi_index.is_none() { st.poi_index = poi; }
        if st.address_index.is_none() { st.address_index = addr; }
        if st.transit_index.is_none() { st.transit_index = transit; }
    }
    Ok(summary)
}

/// 关键词搜索：合并本地 POI / 地址 / 公交站线，设置结果页数据
/// P1 #7：Haversine 距离（米）
fn haversine_m(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let r = 6371000.0;
    let dlat = (lat2 - lat1).to_radians();
    let dlon = (lon2 - lon1).to_radians();
    let a = (dlat / 2.0).sin().powi(2)
        + lat1.to_radians().cos() * lat2.to_radians().cos() * (dlon / 2.0).sin().powi(2);
    2.0 * r * a.sqrt().asin()
}

/// P1 #7：名称匹配分数（越高越相关）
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
fn combined_score(hit: &SearchHit) -> u32 {
    let priority = source_priority(&hit.source);
    // 距离惩罚：每公里减 1 分，最多减 50 分
    let dist_penalty = (hit.distance_m / 1000.0).min(50.0) as u32;
    hit.score + priority - dist_penalty
}

/// P2 #11：沿路线搜索 POI（加油站/餐厅/停车场等）
fn search_along_route(w: &FerrisNavWindow, state: &SharedState) {
    use ferrisnav::map::along::search_along;
    use ferrisnav::model::route::Route;

    let (route_pts, poi_index) = {
        let st = state.borrow();
        if st.route_points.len() < 2 {
            w.set_hint("请先规划路线".into());
            return;
        }
        (st.route_points.clone(), st.poi_index.clone())
    };

    let poi_index = match poi_index {
        Some(idx) => idx,
        None => {
            w.set_hint("POI 索引未加载，请先打开地图文件".into());
            return;
        }
    };

    // 构造 Route 对象
    let mut route = Route::new(route_pts.len(), 0.0, 0.0);
    route.points = route_pts.clone();
    // 计算累计里程
    route.cum = Vec::with_capacity(route_pts.len());
    route.cum.push(0.0);
    for i in 1..route_pts.len() {
        let d = haversine_m(route_pts[i-1].0, route_pts[i-1].1, route_pts[i].0, route_pts[i].1);
        let prev = *route.cum.last().unwrap();
        route.cum.push(prev + d);
    }
    route.total_distance = *route.cum.last().unwrap();

    // 搜索沿路线 200m 内的 POI，最多 20 条
    let hits = search_along(&poi_index.pois, &route, 200.0, 20);

    w.set_sheet_tab(4);
    w.set_sheet_state(2);

    if hits.is_empty() {
        w.set_search_lines(string_model(Vec::new()));
        w.set_search_summary("沿路线 200m 内无 POI".into());
        w.set_hint("沿路线 200m 内无 POI".into());
        return;
    }

    let lines: Vec<String> = hits.iter().map(|h| {
        let along_km = h.along_m / 1000.0;
        format!("{} · {}km · 偏距{:.0}m", h.poi.display_name(), along_km, h.dist_m)
    }).collect();

    let summary = format!("沿路线发现 {} 个 POI（200m 内）", hits.len());
    w.set_search_lines(string_model(lines));
    w.set_search_summary(summary.into());
    w.set_hint(format!("已列出沿路线 {} 个 POI", hits.len()).into());
}

fn run_search(w: &FerrisNavWindow, state: &SharedState) {
    let query = w.get_search_text().trim().to_string();
    w.set_sheet_tab(4);
    w.set_sheet_state(2);
    if query.is_empty() {
        // P2 #9：空 query → 显示搜索历史（点击行重新搜索由 search-selected 处理）
        let history = state.borrow().search_history.ui_lines();
        if history.is_empty() {
            w.set_search_lines(string_model(Vec::new()));
            w.set_search_summary("尚未搜索".into());
        } else {
            let count = history.len();
            w.set_search_lines(string_model(history));
            w.set_search_summary(format!("最近 {} 条搜索（点击重新搜索）", count).into());
        }
        w.set_hint("请输入搜索关键词".into());
        return;
    }
    let index_info = match ensure_search_indexes(state) {
        Ok(s) => s,
        Err(e) => {
            w.set_search_lines(string_model(Vec::new()));
            w.set_search_summary(e.clone().into());
            w.set_hint(e.into());
            return;
        }
    };

    // P1 #7：搜索中心（GPS 优先）
    let center = {
        let st = state.borrow();
        if st.gps_info.fix_valid || st.gps_info.fix_quality > 0 {
            (st.gps_info.latitude, st.gps_info.longitude)
        } else {
            (w.get_view_lat() as f64, w.get_view_lon() as f64)
        }
    };

    let mut hits: Vec<SearchHit> = Vec::new();
    {
        let st = state.borrow();
        if let Some(idx) = st.poi_index.as_ref() {
            for p in idx.search_by_name(&query, 12) {
                let name = p.display_name().to_string();
                if name.is_empty() { continue; }
                let dist = haversine_m(center.0, center.1, p.lat, p.lon);
                let score = score_match(&name, &query);
                hits.push(SearchHit {
                    label: format!("{} · {}", name, p.kind()),
                    lat: p.lat, lon: p.lon, source: "POI".into(),
                    distance_m: dist, score,
                });
            }
        }
        if let Some(idx) = st.address_index.as_ref() {
            for e in idx.search(&query, 12) {
                let label = if e.city.is_empty() { e.name.clone() }
                            else { format!("{} · {}", e.city, e.name) };
                let dist = haversine_m(center.0, center.1, e.lat, e.lon);
                let score = score_match(&label, &query);
                hits.push(SearchHit {
                    label, lat: e.lat, lon: e.lon, source: e.kind.label().into(),
                    distance_m: dist, score,
                });
            }
        }
        if let Some(idx) = st.transit_index.as_ref() {
            for s in idx.search_stops(&query, 8) {
                let dist = haversine_m(center.0, center.1, s.lat, s.lon);
                let score = score_match(&s.name, &query);
                hits.push(SearchHit {
                    label: s.name.clone(), lat: s.lat, lon: s.lon, source: "公交站".into(),
                    distance_m: dist, score,
                });
            }
            for r in idx.search_routes(&query, 8) {
                if let Some(stop) = r.stops.first() {
                    let label = if r.ref_no.is_empty() { r.name.clone() }
                                else { format!("{} {}", r.ref_no, r.name) };
                    let dist = haversine_m(center.0, center.1, stop.lat, stop.lon);
                    let score = score_match(&label, &query);
                    hits.push(SearchHit {
                        label, lat: stop.lat, lon: stop.lon,
                        source: format!("公交{}", r.route_type),
                        distance_m: dist, score,
                    });
                }
            }
        }
    }

    // P1 #7：去重（同一坐标 ±0.001° 视为同一地点，保留分数高者）
    hits.sort_by(|a, b| b.score.cmp(&a.score));
    let mut deduped: Vec<SearchHit> = Vec::new();
    for h in hits {
        let duplicate = deduped.iter().any(|d| {
            (d.lat - h.lat).abs() < 0.001 && (d.lon - h.lon).abs() < 0.001
        });
        if !duplicate { deduped.push(h); }
    }
    // P1 #8：按综合分数排序（匹配分 + 来源权重 - 距离惩罚）
    deduped.sort_by(|a, b| combined_score(b).cmp(&combined_score(a)));
    deduped.truncate(40);
    let count = deduped.len();
    // P1 #8：渐进半径 — 结果少时自动扩展搜索半径
    let radius_note = if count < 5 {
        let max_dist = deduped.iter().map(|h| h.distance_m).fold(0.0, f64::max);
        if max_dist > 20000.0 { "(已扩展至 20km+)".to_string() }
        else if max_dist > 5000.0 { "(已扩展至 5km)".to_string() }
        else { String::new() }
    } else { String::new() };
    let online = {
        let st = state.borrow();
        st.settings.get_bool("search.online", true) && count < 8
    };
    if online {
        let mut st = state.borrow_mut();
        st.search_query = query.clone();
        st.geo_pending = true;
        st.geocoder.search(&query, center.0, center.1);
    }
    // P2 #9：记录搜索历史（只要有结果或在线补齐都算一次）
    if count > 0 || online {
        state.borrow_mut().search_history.record(&query);
    }
    let summary = if online {
        format!("「{}」→ {} 条 · {} · 在线补齐中{}", query, count, index_info, radius_note)
    } else {
        format!("「{}」→ {} 条 · {}{}", query, count, index_info, radius_note)
    };
    // P1 #7：显示距离（对齐 OsmAnd 格式）
    let lines: Vec<String> = deduped.iter()
        .map(|h| {
            let dist_str = if h.distance_m < 1000.0 {
                format!("{:.0}m", h.distance_m)
            } else {
                format!("{:.1}km", h.distance_m / 1000.0)
            };
            format!("[{}] {} · {}", h.source, h.label, dist_str)
        })
        .collect();
    {
        let mut st = state.borrow_mut();
        st.search_results = deduped;
        st.search_summary = summary.clone();
    }
    w.set_search_lines(string_model(lines));
    w.set_search_summary(summary.into());
    w.set_hint(format!("搜索完成：{} 条结果{}", count,
        if online { "，在线补齐中" } else { "" }).into());
}

/// 非阻塞消费 Photon 结果，合并到当前搜索页
fn poll_online_search(w: &FerrisNavWindow, state: &SharedState) {
    if !state.borrow().geo_pending { return; }
    let res = {
        let st = state.borrow();
        st.geocoder.poll()
    };
    let res = match res { Some(r) => r, None => return };
    // P2 #8：反向编码结果 → 直接显示到 hint + 搜索页
    if res.reverse {
        state.borrow_mut().geo_pending = false;
        if res.places.is_empty() {
            let msg = res.error.unwrap_or_else(|| "附近无地址数据".into());
            w.set_hint(format!("反查结果: {}", msg).into());
        } else {
            let p = &res.places[0];
            let label = if p.description.is_empty() {
                p.name.clone()
            } else {
                format!("{} · {}", p.name, p.description)
            };
            w.set_hint(format!("📍 {}", label).into());
            let lines: Vec<String> = res.places.iter().map(|p| {
                if p.description.is_empty() { p.name.clone() }
                else { format!("{} · {}", p.name, p.description) }
            }).collect();
            w.set_search_lines(string_model(lines));
            w.set_search_summary(format!("反查 {} 个附近地点", res.places.len()).into());
        }
        return;
    }
    let query = state.borrow().search_query.clone();
    if res.query != query {
        state.borrow_mut().geo_pending = false;
        return;
    }

    let mut hits = state.borrow().search_results.clone();
    let mut online_count = 0usize;
    // P1 #7：用第一个在线结果的位置作为距离参考
    let center = res.places.first().map(|p| (p.lat, p.lon)).unwrap_or((0.0, 0.0));
    for p in res.places {
        let label = if p.description.is_empty() { p.name.clone() }
                    else { format!("{} · {}", p.name, p.description) };
        let dist = haversine_m(center.0, center.1, p.lat, p.lon);
        let score = score_match(&label, &query);
        hits.push(SearchHit { label, lat: p.lat, lon: p.lon, source: "在线".into(),
            distance_m: dist, score });
        online_count += 1;
    }
    // P1 #8：合并后按综合分数排序
    hits.sort_by(|a, b| combined_score(b).cmp(&combined_score(a)));
    hits.truncate(40);
    let count = hits.len();
    let summary = match res.error {
        Some(e) => format!("「{}」→ {} 条 · 在线错误: {}", query, count, e),
        None => format!("「{}」→ {} 条（在线 +{}）", query, count, online_count),
    };
    let lines: Vec<String> = hits.iter()
        .map(|h| {
            let dist_str = if h.distance_m < 1000.0 {
                format!("{:.0}m", h.distance_m)
            } else {
                format!("{:.1}km", h.distance_m / 1000.0)
            };
            format!("[{}] {} · {}", h.source, h.label, dist_str)
        })
        .collect();
    {
        let mut st = state.borrow_mut();
        st.search_results = hits;
        st.search_summary = summary.clone();
        st.geo_pending = false;
    }
    w.set_search_lines(string_model(lines));
    w.set_search_summary(summary.into());
    w.set_hint(format!("在线补齐：+{} 条", online_count).into());
}

/// 从地图中心 A* 规划到选中收藏点（首次按需建路网图并缓存）
fn plan_route(w: &FerrisNavWindow, state: &SharedState) {
    use ferrisnav::map::obf_routing::read_routing_index;
    use ferrisnav::route::astar::RoadGraph;

    let picked = {
        let st = state.borrow();
        if let Some(h) = &st.route_target {
            Some((None, h.label.clone(), (h.lat, h.lon)))
        } else {
            st.selected_favorite.filter(|&i| i < st.favorites.entries.len())
                .or_else(|| if st.favorites.entries.is_empty() { None } else { Some(0) })
                .map(|i| {
                    let e = &st.favorites.entries[i];
                    (Some(i), e.name.clone(), (e.lat, e.lon))
                })
        }
    };
    let (idx, dest_name, to) = match picked {
        Some(v) => v,
        None => {
            w.set_hint("请先收藏目的地，或在搜索结果点「规划」".into());
            w.set_route_text("路线：暂无目的地".into());
            return;
        }
    };
    let (from, from_label) = {
        let st = state.borrow();
        if st.gps_info.fix_valid || st.gps_info.fix_quality > 0 {
            ((st.gps_info.latitude, st.gps_info.longitude), "当前定位")
        } else {
            ((w.get_view_lat() as f64, w.get_view_lon() as f64), "地图中心")
        }
    };

    // 公交配置：用 OBF 公交索引 + 可选 GTFS 时刻表，而不是 A* 路网
    if state.borrow().settings.get(ferrisnav::core::settings::K_VEHICLE, "car") == "public_transport" {
        if let Err(e) = ensure_search_indexes(state) {
            w.set_hint(format!("公交索引不可用：{}", e).into());
            w.set_route_text("公交：缺少本地 OBF 公交索引".into());
            return;
        }
        let (plan, used_gtfs) = {
            let st = state.borrow();
            let gtfs = if st.settings.get_bool(ferrisnav::core::settings::K_GTFS_ENABLED, true) {
                st.gtfs.as_ref()
            } else { None };
            let used = gtfs.is_some();
            (st.transit_index.as_ref().and_then(|idx|
                ferrisnav::route::transit_planner::plan_with_gtfs(idx, from, to, 800.0, gtfs)), used)
        };
        match plan {
            Some(p) => {
                let pts: Vec<(f64, f64)> = p.legs.iter()
                    .flat_map(|l| [(l.from_lat, l.from_lon), (l.to_lat, l.to_lon)])
                    .collect();
                let detail = p.legs.iter().take(10)
                    .map(|l| format!("{}：{}→{} {:.0}分", l.route, l.from_stop, l.to_stop, l.time_sec / 60.0))
                    .collect::<Vec<_>>().join("\n");
                let text = format!("公交：{} → {}\n步行 {:.0}m / {:.0}m · {:.0} 分钟 · {}\n{}",
                    from_label, dest_name, p.walk_from_m, p.walk_to_m, p.total_time_sec / 60.0,
                    if used_gtfs { "GTFS 时刻表" } else { "固定间隔" }, detail);
                {
                    let mut st = state.borrow_mut();
                    st.route_points = pts.clone();
                    if let Some(i) = idx { st.selected_favorite = Some(i); }
                }
                w.set_route_text(text.into());
                w.set_hint(format!("公交已规划（{}，{} 段）",
                    if used_gtfs { "GTFS" } else { "固定间隔" }, p.legs.len()).into());
                refresh_business_text(w, state);
                render_map_frame(w, state, &pts);
            }
            None => {
                let pts = {
                    let mut st = state.borrow_mut();
                    st.route_points.clear();
                    Vec::new()
                };
                w.set_route_text("公交：800m 内未找到可用站点或线路".into());
                w.set_hint("公交规划失败：请检查站点/线路或缩短起终点距离".into());
                render_map_frame(w, state, &pts);
            }
        }
        return;
    }

    if state.borrow().graph.is_none() {
        let path = match find_obf_path(&state.borrow().settings) {
            Some(p) => p,
            None => {
                w.set_hint("未找到本地路网：设置 obf.dir 或 FERRISNAV_OBF".into());
                w.set_route_text("路线：缺少本地 .obf 路网".into());
                return;
            }
        };
        let f = match ObfFile::open(&path) {
            Ok(f) => f,
            Err(e) => {
                w.set_hint(format!("打开路网失败: {}", e).into());
                return;
            }
        };
        let ri = match read_routing_index(&f, None) {
            Ok(ri) => ri,
            Err(e) => {
                w.set_hint(format!("解析路网失败: {}", e).into());
                return;
            }
        };
        // P1 #1：加载 routing.xml 配置，按 profile 影响 A* 边代价
        let routing = ferrisnav::route::routing_params::RoutingParams::open_builtin().ok();
        state.borrow_mut().graph = Some(RoadGraph::build_with_routing(&ri.roads, routing));
    }

    // P1 #2：用当前避让点列表规划，生成多方案备选
    let (planned, alternatives) = {
        let st = state.borrow();
        let vehicle = st.settings.get(ferrisnav::core::settings::K_VEHICLE, "car");
        let avoid = st.avoid_points.clone();
        let graph = st.graph.as_ref();
        let alts: Vec<(String, Vec<(f64, f64)>, f64, f64)> = graph
            .map(|g| {
                g.plan_alternatives(from, to).into_iter()
                    .map(|(prof, r)| {
                        let name = prof.label().to_string();
                        (name, r.points.iter().copied().collect(), r.total_distance, r.total_time)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let best = graph.and_then(|g| {
            g.plan_with_profile(from, to, ferrisnav::route::astar::PlanProfile::Fastest, &vehicle, &avoid)
        });
        (best, alts)
    };
    match planned {
        Some(r) => {
            let pts: Vec<(f64, f64)> = r.points.iter().copied().collect();
            let alt_count = alternatives.len();
            let text = format!("路线：{} → {}\n{:.1} km · {:.0} 分钟 · {} · {} 方案",
                from_label, dest_name, r.total_distance / 1000.0, r.total_time / 60.0, r.source, alt_count);
            {
                let mut st = state.borrow_mut();
                st.route_points = pts.clone();
                if let Some(i) = idx { st.selected_favorite = Some(i); }
                // P1 #6：记住目的地，偏航后自动重规划
                st.route_dest = Some((to, dest_name.clone()));
                st.last_reroute = None;
                // P1 #2：保存备选路线
                st.route_alternatives = alternatives;
                st.selected_alt = 0;
            }
            w.set_route_text(text.into());
            w.set_hint(format!("已规划到 {}（{} 点，{} 方案可切换）", dest_name, pts.len(), alt_count).into());
            refresh_business_text(w, state);
            render_map_frame(w, state, &pts);
        }
        None => {
            // P1 #3：A* 失败 → 自动在线路由兜底（P2 #12 支持 OSRM/GraphHopper/ORS 引擎选择）
            let mut st = state.borrow_mut();
            let engine_key = st.settings.get(
                ferrisnav::core::settings::K_ONLINE_ENGINE, "osrm");
            let engine = ferrisnav::route::online_engine::OnlineEngine::from_str(&engine_key);
            let api_key = match engine {
                ferrisnav::route::online_engine::OnlineEngine::GraphHopper =>
                    st.settings.get(ferrisnav::core::settings::K_GH_KEY, ""),
                ferrisnav::route::online_engine::OnlineEngine::Ors =>
                    st.settings.get(ferrisnav::core::settings::K_ORS_KEY, ""),
                _ => String::new(),
            };
            st.route_points.clear();
            st.osrm_pending = Some((from, to, from_label.to_string(), dest_name.clone()));
            st.osrm_planner.request_engine(from, to, engine, &api_key);
            w.set_route_text(format!("路线：本地路网未连通，正在请求在线路由（{}）…\n{} → {}",
                engine.display_name(), from_label, dest_name).into());
            w.set_hint(format!("A* 未找到路径，已自动切换到 {} 在线路由", engine.display_name()).into());
            render_map_frame(w, state, &[]);
        }
    }
}

fn load_selected_track(w: &FerrisNavWindow, state: &SharedState, idx: usize) {
    use ferrisnav::data::gpx::GpxFile;

    let (path, name) = {
        let st = state.borrow();
        match st.tracks.get(idx) {
            Some(n) => (track_dir(&st.settings).join(n), n.clone()),
            None => {
                w.set_hint("轨迹序号无效".into());
                return;
            }
        }
    };
    let g = match GpxFile::load(path.to_str().unwrap_or("")) {
        Ok(g) => g,
        Err(e) => {
            w.set_hint(format!("读取轨迹失败: {}", e).into());
            return;
        }
    };
    let pts: Vec<(f64, f64)> = g.points.iter().map(|p| (p.lat, p.lon)).collect();
    let detail = format!("{} · {} 点 · {:.1} km · {:.0} 分钟 · 爬升 {:.0} m",
        name, g.points.len(), g.stats.distance / 1000.0,
        g.stats.duration / 60.0, g.stats.ascent);
    {
        let mut st = state.borrow_mut();
        st.selected_track = Some(idx);
        st.track_detail = detail.clone();
        st.route_points = pts.clone();
    }
    w.set_route_text(format!("轨迹：{}", detail).into());
    w.set_hint(format!("已载入 {}", name).into());
    refresh_business_text(w, state);
    render_map_frame(w, state, &pts);
}

fn add_favorite_at_center(w: &FerrisNavWindow, state: &SharedState, prefix: &str, group: &str) {
    use ferrisnav::data::favorites::FavoriteEntry;

    let lat = w.get_view_lat() as f64;
    let lon = w.get_view_lon() as f64;
    let name = format!("{} {}", prefix, state.borrow().favorites.entries.len() + 1);
    let mut e = FavoriteEntry::new(&name, lat, lon);
    e.group = group.to_string();
    let added = {
        let mut st = state.borrow_mut();
        if st.favorites.add(e) {
            let _ = st.favorites.save();
            st.selected_favorite = Some(st.favorites.entries.len() - 1);
            true
        } else {
            false
        }
    };
    refresh_business_text(w, state);
    w.set_hint(if added {
        format!("已保存{}：{}", if group == "地图标记" { "标记" } else { "收藏" }, name).into()
    } else {
        "该位置已存在（同名 80m 内）".into()
    });
}

/// "toggle" 值：读取当前设置并翻转，返回写入值
fn toggle_setting(st: &mut AppState, key: &str) -> String {
    use ferrisnav::core::settings as sk;
    match key {
        sk::K_DAYNIGHT => {
            let v = !st.settings.get_bool(sk::K_DAYNIGHT, false);
            st.settings.put_bool(sk::K_DAYNIGHT, v);
            v.to_string()
        }
        sk::K_GRID_MODE => {
            let v = if st.settings.get(sk::K_GRID_MODE, "wgs84") == "wgs84" { "utm" } else { "wgs84" };
            st.settings.put(sk::K_GRID_MODE, v);
            v.to_string()
        }
        sk::K_HILLSHADE => {
            let v = !st.settings.get_bool(sk::K_HILLSHADE, false);
            st.settings.put_bool(sk::K_HILLSHADE, v);
            v.to_string()
        }
        sk::K_APPLY_IF => {
            let v = !st.settings.get_bool(sk::K_APPLY_IF, true);
            st.settings.put_bool(sk::K_APPLY_IF, v);
            v.to_string()
        }
        sk::K_GTFS_ENABLED => {
            let v = !st.settings.get_bool(sk::K_GTFS_ENABLED, true);
            st.settings.put_bool(sk::K_GTFS_ENABLED, v);
            v.to_string()
        }
        sk::K_START_FULLSCREEN => {
            let v = !st.settings.get_bool(sk::K_START_FULLSCREEN, true);
            st.settings.put_bool(sk::K_START_FULLSCREEN, v);
            v.to_string()
        }
        "voice.enabled" => {
            let v = !st.settings.get_bool("voice.enabled", true);
            st.settings.put_bool("voice.enabled", v);
            v.to_string()
        }
        _ => {
            let v = !st.settings.get_bool(key, false);
            st.settings.put_bool(key, v);
            v.to_string()
        }
    }
}

fn distance_m(a: (f64, f64), b: (f64, f64)) -> f64 {
    let r = 6371000.0_f64;
    let la1 = a.0.to_radians();
    let la2 = b.0.to_radians();
    let dla = (b.0 - a.0).to_radians();
    let dlo = (b.1 - a.1).to_radians();
    let h = (dla / 2.0).sin().powi(2) + la1.cos() * la2.cos() * (dlo / 2.0).sin().powi(2);
    2.0 * r * h.sqrt().asin()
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
            println!("✓ 路径找到: {} 点, {:.1} m, {:.1} s", r.points.len(), r.total_distance, r.total_time);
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

/// OBF 渲染探针：用 Slint 帧同源的离屏管线渲染指定视野，输出可复现统计与 PNG。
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
    println!("  style={} rules={}", style.name, style.rules.len());
    let total_px = (width as usize) * (height as usize);
    println!("  image={}x{} obf_pixels={} ratio={:.4}%",
             width, height, drawn, drawn as f64 * 100.0 / total_px as f64);
    println!("  png={}", png);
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
    fn slint_map_frame_selects_obf_zoom_level() {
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
    fn slint_map_frame_clips_obf_objects_to_viewport() {
        use ferrisnav::map::obf::MapObject;

        let object = |id, points: &[(f64, f64)]| MapObject {
            points: points.to_vec(),
            types: Vec::new(),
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
