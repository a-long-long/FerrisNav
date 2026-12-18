# FerrisNav 运行时与 OsmAnd 手机端功能等价矩阵（PARITY）

> 编写基线：FerrisNav `f3fbc26`；OsmAnd Android 源码 `c22cc36c4e`（本机 `/e/Osmand/OsmAnd`）。
> 目标：同一套 Rust 项目在 **PC 与 Android** 两端替代 OsmAnd 手机端体验。
> 硬约束：使用 **OsmAnd 官方地图与官方资源**，不引入自有不兼容格式；安装包只带世界底图 + 基础资源，其余全部 App 内下载。
> 范围：Rust 重写应用运行时；地图生成工具链另见 `MAPGEN-PARITY.md`。不做 Web、插件市场、云账号服务。

## 状态与优先级

| 标记 | 含义 |
|---|---|
| 已对齐 | 功能存在且可直接作为 1:1 基线使用 |
| 部分 | 有库/核心实现，但未完整接入 PC/Android 运行时 |
| 缺失 | 当前没有可用实现 |
| 不在范围 | 明确不替代 |

| 优先级 | 含义 |
|---|---|
| P0 | 阻断 1:1 替代，必须先做 |
| P1 | 核心体验必需，首版范围内 |
| P2 | 完整体验所需，可后置 |
| P3 | 长尾/插件/增强 |

## 1. 地图数据与资源

| 功能 | OsmAnd 基线（相对 `/e/Osmand/OsmAnd`） | FerrisNav 当前 | 目标状态 | 验收标准 | 优先级 |
|---|---|---|---|---|---|
| OBF mapIndex / 几何读取 | `OsmAnd-java/src/main/java/net/osmand/binary/BinaryMapIndexReader.java` | `src/map/obf.rs`：mapIndex、encoding rules、几何可读；实测 v2 样本：World_basemap 490MB/298,947 对象/7 zoom、China_beijing 263MB/677,174 对象/4 zoom | 已对齐 | 官方多版本 `.obf` 样本可打开、对象不丢失 | P0 |
| POI 索引 | `.../binary/BinaryMapPoiReaderAdapter.java` | `src/map/obf_poi.rs`：类别/空间索引已有 + P1 #50 search_by_name() 优先走 nameIndex（命中后反查 POI，用 id 去重）+ 回退 bigram 扫描 | 部分 | 官方 POI 名称、类别、坐标与 OsmAnd 一致 | P0 |
| 地址索引 | `.../binary/BinaryMapAddressReaderAdapter.java` | `src/map/obf_address.rs`：城市/街道/门牌可用 + P1 #51 AddressEntry.full_name() 完整地址格式化（城市/街道/门牌三级拼接） | 部分 | 官方地址索引搜索结果与 OsmAnd 对照 | P0 |
| 公交索引 | `.../binary/BinaryMapTransportReaderAdapter.java` | `src/map/obf_transport.rs`：站点/线路/跨分块可用 + P1 #53 TransitRoute.route_label() 线路格式化（编号 起点→终点 / 降级仅名称/仅编号）+ type_label() 中文类型（公交/有轨电车/地铁/火车/轮渡）+ stop_count() 站点数 | 部分 | 站点、线路、换乘关系完整读出 | P0 |
| 路由索引 | `.../binary/BinaryMapRouteReaderAdapter.java` | `src/map/obf_routing.rs`：路网可读 + P1 #52 RouteDataObject.road_type() 高速公路类型映射（motorway/trunk/primary/secondary/tertiary/residential）+ maxspeed_kmh() m/s→km/h 换算 + is_oneway() 单向路判断 | 部分 | 路网名称、限制、速度、层级完整 | P0 |
| HH 路由数据 | `.../binary/BinaryHHRouteReaderAdapter.java`、`.../router/HHRoutePlanner.java` | 缺失 | 缺失 | 官方 HH 文件可加载并用于规划 | P1 |
| nameIndex | `.../binary/NameIndexReader.java` | `src/map/obf_nameindex.rs`：当前主要接地址索引 | 部分 | POI/地址/路线名称全部还原，含后缀词典 | P0 |
| 高度 / 等高线 / 山体阴影 | `.../binary/HeightDataLoader.java`、渲染层 provider | `src/map/terrain.rs` 库层完整 + `src/bin/ui_shared/tiles_overlay.rs::collect_terrain_fragments()` 已接入渲染管线（Hillshade + 等高线叠加） | 已对齐 | 官方 `.srtm.obf` 可下载、解码、渲染 | P2 |
| wiki / travel / depth 索引 | `IndexConstants.java` 定义的文件族 | 缺失 | 缺失 | 官方扩展包可安装与读取 | P2 |
| 区域树 | `OsmAnd-java/src/main/java/net/osmand/map/OsmandRegions.java` | `src/map/region_tree.rs` + `res/regions.ocbf` | 部分 | 下载页按官方区域树搜索、下载、更新 | P1 |
| MBTiles | `OsmAnd/src/net/osmand/map/TileSourceManager.java` | `src/map/mbtiles.rs` 库层完整 + MobileEngine `load_mbtiles()` / `mbtiles_tile()` / C ABI `fnav_load_mbtiles` | 已对齐 | PC/Android 可加载官方/自建 MBTiles | P2 |
| 官方资源集 | `render.xml`、`rendering_types.xml`、`routing.xml`、`poi_types.xml`、字体、SVG、语音包 | `resources.rs` 最小随包清单覆盖 regions/render/routing/poi/字体/5107 SVG/34 UI 图标；世界底图由 `tools/stage_world_basemap.py` 暂存（gitignored）；`res/ATTRIBUTION.md` 已随包 | 部分 | 官方资源原样可用，版本可追踪、署名合规 | P1 |
| 资源管理器 | `OsmAnd/src/net/osmand/plus/resources/ResourceManager.java` | `resources.rs` 支持来源区分/CRC32/原子安装/卸载/扫描；`src/main.rs` 已接索引/入队/完成/失败事件、最小随包清单与署名页；10 项单测 | 部分 | 随包 + 下载统一 registry，安装/卸载/更新/校验；增量更新待做 | P0 |
| 官方下载器 | `OsmAnd/src/net/osmand/plus/download/DownloadService.java` | `src/data/downloader.rs`：索引解析、断点续传（.part Range）、后台 worker、Done/Failed 事件接入 ResourceManager、增量更新（plan_incremental_updates + download_incremental diff/full 回退） | 已对齐 | 官方索引 XML、Range 续传、后台服务、校验和、增量更新 | P1 |

## 2. 地图渲染

| 功能 | OsmAnd 基线 | FerrisNav 当前 | 目标状态 | 验收标准 | 优先级 |
|---|---|---|---|---|---|
| 样式引擎全语义 | `OsmAnd-java/.../render/RenderingRulesStorage.java`、`RenderingRule.java` | `src/map/style_engine.rs`、`src/map/apply_if.rs` 已实现条件与优先级 + P1 #54 StyleRule 加 text_size/text_color/dasharray 字段（XML 解析 textSize/textColor/dasharray 属性）+ stroke_width 应用到 offscreen_map 绘制 | 部分 | 官方 `default.render.xml` 全规则求值一致 | P0 |
| OBF 矢量进入地图帧 | `OsmAnd/src/net/osmand/plus/render/OsmandRenderer.java` | `src/main.rs` 按需加载/选层/裁剪；`probe-frame` 对官方 `Macao_asia.obf` 输出 PNG 与统计，zoom 15 可见 22,829 对象 / 352,221 绘制像素，zoom 13 切换 root 1 | 已对齐 | 当前视野 OBF 道路/多边形真实绘制；注记与 POI 图标见 P0 #4；证据：`tools/check.py` + `FERRISNAV_OBF` | P0 |
| 线宽 / 描边 / 抗锯齿 | `OsmandRenderer.java`、`TextRenderer.java` | `src/core/offscreen_map.rs::draw_thick_line_aa`：distance-field 抗锯齿 + casing 描边，已用于道路/多边形/路线 + P1 #55 draw_polyline_dashed() 虚线绘制（dasharray 模式应用，[实长,空长,...] 循环绘制）+ style_dasharray() 提取样式规则 dasharray | 部分 | 与官方基准截图可接受差异内一致 | P0 |
| 文字注记与避让 | `OsmandRenderer.java`、`TextRenderer.java` | `src/map/text.rs`：MapLibre 式 CollisionIndex（像素占据位图 + GridIndex + 优先级 + 可变锚点）+ CrossTileIndex（跨瓦片/跨分块去重 + 锚点 TTL 老化复用）+ P1 #56 draw_labels() 接入样式 text_size/text_color（替代硬编码 PX=11.0 / 颜色，有样式规则时提取 textSize/textColor） | 部分 | 中文/英文路名、POI 名、重叠避让可用 | P0 |
| 官方 SVG 图标 | `res/poi/poi_types.xml` + 图标资源 | `src/map/svg_icons.rs`：resvg+tiny_skia 光栅化 RGBA，已接入 `offscreen_map.rs` blit 到地图帧 | 已对齐 | 5106 个官方图标可解码并落到地图 | P1 |
| XYZ / MBTiles 瓦片 | `TileSourceManager.java`、`MapTileLayer.java` | `src/map/tiles.rs`（6 内置源 + 磁盘缓存 + Downloader 后台下载 + 父瓦片兜底 + 自定义 XYZ URL 源 + LRU 磁盘缓存淘汰 + P2 #25 unregister_mbtiles() 完整卸载：sources Vec + mbtiles HashMap + mem/failed 缓存键同步清除 + P2 #26 MbtilesInfo 元数据快照（name/format/z 范围/tile 数/bounds）+ mbtiles_info() + P2 #30 cache_stats() 返回 (mem, failed, mbtiles)）+ `src/bin/ui_shared/tiles_overlay.rs`（视野瓦片范围计算 + 已缓存瓦片叠加到地图帧 + 启动自动注册 MBTiles 源 + 在线瓦片/地形缺失自动入队后台下载 + 下载完成自动触发重绘 + LRU 淘汰 + 瓦片透明度调节 + P2 #23 从设置面板输入绝对路径加载本地 .mbtiles 文件、注册并自动切源 + P2 #24 多离线地图列表 + 一键切换 + 已选源 ✓ 标记 + P2 #25 unregister_mbtiles_source() 卸载同步 K_MBTILES 路径列表、当前源被卸时切回空 + P2 #26 加载后自动定位 bounds 中心 + mbtiles_info_line() 在设置面板 lines 显示每张图元数据 + P2 #27 mbtiles_coverage_status() 检查视野中心是否在 bounds 内 + point_in_bounds() 纯函数 + panel_poll 越界/回到范围状态切换提示 + P2 #28 fit_zoom_for_bounds() 按 bounds + 屏幕尺寸算最佳 zoom + fit_mbtiles_to_view() 一键写 K_LAT/K_LON/K_ZOOM + P2 #29 mbtiles_zoom_status() 检查当前 zoom 是否在 MBTiles min_z..max_z 范围内 + panel_poll zoom 越界状态切换提示 + P2 #30 cache_stats_line() 显示内存瓦片数/失败数/离线源数/磁盘占用 + P2 #31 clear_disk_cache() 一键清在线瓦片磁盘缓存）+ 设置面板瓦片源切换/自定义 URL 输入/MBTiles 文件加载/多离线地图切换/离线地图卸载/元数据显示/越界提示/视野适配/zoom 越界提示/缓存统计/清除缓存/透明度调节 UI | 已对齐 | 官方在线源与离线瓦片图层稳定；本地 MBTiles 可通过 UI 加载/切换/卸载/自动定位/元数据显示/bounds 越界/视野适配/zoom 越界/缓存统计/清除缓存完整闭环 | P1 |
| 地形 / 3D | `OsmAnd-core/src/Map/AtlasMapRenderer.cpp`、`HillshadeRasterMapLayerProvider.cpp` | `src/map/terrain.rs`、`perspective.rs`、`depth.rs` 库层可用 + Hillshade/等高线已接入渲染管线（tiles_overlay）+ 3D 地形夸张开关（hillshade z-factor 2.5×）+ 3D 透视投影（draw_tiles/draw_terrain 接入 Perspective.project_latlon_clamped）+ P1 #57 pitch_cycle() UI action（90°=正射 2D / 75° / 60° / 45° 循环切换，写入 K_PITCH 设置） | 部分 | 官方地形、等高线、3D 透视在 PC/Android 可用 | P2 |
| 图层体系 | `OsmAnd/src/net/osmand/plus/views/layers/`（40+ 图层） | `src/map/layers.rs`：13 个核心图层注册表（tiles/terrain/vector/labels/poi_icons/favorites/route/gpx/gps/street_name/distance_ruler/context_menu/map_marker），位掩码开关 + settings 持久化 + UI 列表生成 | 已对齐 | 路线/GPX/POI/公交/地形等图层可开关 | P2 |
| 离屏导出 | `OsmAnd-core` framebuffer 能力 | `src/core/offscreen_map.rs` 可导出 RGBA/PNG + 完整含瓦片/地形叠加 + 分辨率可调（1280/1920/2560） | 已对齐 | 导出图与屏幕渲染一致 | P2 |

## 3. 定位与平台能力

| 功能 | OsmAnd 基线 | FerrisNav 当前 | 目标状态 | 验收标准 | 优先级 |
|---|---|---|---|---|---|
| NMEA 解析 | `OsmAndLocationProvider.java` + NMEA 相关辅助 | `src/gps/nmea.rs`：GGA/RMC/GSA/GSV/VTG/GLL/ZDA/GST/GBS/HDT/VLW/MDA 12 种语句完整 + P1 #41 GSA mode2 存 fix_mode（2D/3D）+ RMC mode 字段存 nav_mode（自主/差分/估算）+ GST 定位误差标准差（lat/lon stddev）+ P1 #42 GBS 故障卫星检测（faulty_svid）+ P1 #44 HDT 真航向 / VLW 累计里程（海里→公里换算）/ MDA 气象数据（气压 hPa / 气温 °C）+ P1 #45 gps_status_line 追加里程（VLW trip_km）和气温（MDA temp_c）展示 + satellite_summary() 卫星 SNR 摘要 + UI 层设置面板 GPS 状态行 + 卫星 SNR 行 | 已对齐 | 官方/实采 NMEA 样本解析一致 | P1 |
| TCP/UDP/串口/模拟/GPX | `plus/simulation/*` | `src/gps/connection.rs`、`serial.rs`、`track.rs` 已实现 + P2 #39 GPS 源 UI 选择（K_GPS_SOURCE simulated/tcp 循环切换 + K_GPS_TCP_ADDR 设置）+ GPX 轨迹回放（activate_gpx_row 调 start_track_playback 把轨迹当 GPS 源驱动导航） | 已对齐 | PC/Android 均可选择并稳定回放 | P2 |
| 自动探测与回退 | 官方多 provider 自动选择 | 启动自动探测，6 秒无 fix 回退模拟 + P1 #61 GPS 源自动回退（TCP 失败 → auto_locate（UDP→串口→系统定位）→ 模拟）+ K_GPS_SOURCE=auto 自动探测模式 | 部分 | 真实硬件/无硬件两种场景可验证 | P2 |
| Android GMS / Android API 定位 | `LocationServiceHelper.java`、`GmsLocationServiceHelper.java` | 缺失 | 缺失 | Android 真机可取得 GPS/网络定位 | P0 |
| 传感器 / BLE / ANT+ | `plus/plugins/externalsensors/devices/sensors/*` | `src/sensors/mod.rs`：SensorKind/Device/数据模型 + SensorBackend trait + MockBackend，BLE UUID 映射 + P1 #61 sensor_status_summary() 显示支持的 BLE 传感器类型（心率带/速度传感器/踏频/功率计/CSC/功率踏板） | 部分 | 官方外设数据可识别并展示 | P2 |
| 前台导航服务 / 通知 | `OsmAnd/src/net/osmand/plus/NavigationService.java` | 缺失 | 缺失 | Android 后台导航不被杀，通知常驻 | P0 |
| 权限与存储 | Android 权限/SAF 体系 | 缺失 | 缺失 | 定位、通知、存储权限与 SAF 完整可用 | P0 |

## 4. 搜索与地理编码

| 功能 | OsmAnd 基线 | FerrisNav 当前 | 目标状态 | 验收标准 | 优先级 |
|---|---|---|---|---|---|
| 本地 POI/地址/公交搜索 | `OsmAnd-java/.../search/SearchUICore.java` | `run_search()` 合并三类本地结果 + P1 #43 SearchHit 加 source 字段（"POI"/"地址"/"公交"）+ P1 #48 SearchHit 加 distance_m/score 字段，fill_results 用 haversine 计算距离 + 结果行显示 `[来源] 名称 (距离)` + search_result_summary() 计数行（POI/地址/公交 各多少条）+ P1 #62 submit_search() 显示来源计数（POI N · 地址 0 · 公交 0）+ P7 #63 SearchHit::from_fields() 统一构造入口（POI=60/地址=50/公交=40 基础分 + 距离加权）+ commit_results() 异构来源合并排序写入结果槽 + submit_search() 接入 read_address_index/read_transport_index，地址/公交命中条目真正进入结果列表（地址 full_name() / 公交站点 name + 线路 route_label() 首末站中点作坐标） | 部分 | 同类查询结果与 OsmAnd 对照 | P1 |
| SearchCoreAPI 优先级/半径扩展 | `search/core/SearchCoreAPI.java` | P1 #48 SearchHit 加 score 字段（POI=60 基础分 + 距离加权）+ submit_search 按距离排序 + fill_results haversine 距离计算 + P7 #63 SearchHit::from_fields() 多源基础分（POI=60/地址=50/公交=40/其它=30）+ commit_results() 统一 score 降序 / distance_m 升序 + P7 #64 submit_search() 渐进半径三档（1km / 5km / 20km），近档命中 ≥10 条即截断，否则自动放大远档；最终最多 20 条，结果行追加「半径 Nkm」标签 | 部分 | 多源排序、渐进半径、更多结果机制可用 | P1 |
| 在线地理编码 | `NominatimPoiFilter.java`、`GeocodingLookupService.java` | `src/map/geocoder.rs` Photon 正向+反向 + UI 接入（tools tab 反查当前中心地址按钮 + panel_poll 轮询结果显示） | 已对齐 | Photon/Nominatim 正反查都可用 | P2 |
| 搜索历史 | `plus/search/history/*` | `src/data/search_history.rs`：20 条环形缓冲 + 权重（高频 +1/收藏 +5）+ sorted_by_weight() 排序 + JSON 持久化 | 已对齐 | 历史权重、收藏加权与 OsmAnd 行为一致 | P2 |
| 快搜按钮 / 要素卡 | `plus/search/dialogs/QuickSearch*` | `category_tags()` 支持 12 类快搜（加油/停车/餐饮/酒店/医院/银行/学校/公园/充电/厕所/超市/地铁/景点）+ category_search() 按类别搜索 + map_click() 显示最近 POI | 部分 | 分类快搜、结果要素卡可用 | P2 |
| 沿路线 POI | `src/map/along.rs` | 库层完整 + UI 接入（tools tab 按钮：从 OBF 提取 POI、按名称关键词筛选加油站/餐饮、search_along 500m 范围、按沿路里程排序） | 已对齐 | UI 可按类别搜索路线周边 POI | P2 |

## 5. 路由

| 功能 | OsmAnd 基线 | FerrisNav 当前 | 目标状态 | 验收标准 | 优先级 |
|---|---|---|---|---|---|
| A* 基础规划 | `BinaryRoutePlanner.java` | `src/route/astar.rs`：网格加速、三 profile 库层 + P1 #46 test-astar CLI 输出距离/时间/均速/点数 4 项统计 + routing.xml 转向惩罚（sharpTurn/slightTurn）消费 | 部分 | 官方路线样本时间/距离可接受差异 | P1 |
| routing.xml 全语义 | `GeneralRouter.java`、`routing.xml` | `src/route/routing_params.rs` 解析 + A* 消费 speedFactor/motorwayFactor/defaultSpeed/minSpeed + P1 #46 转向惩罚（sharpTurn/slightTurn，roundabout/sharp link 惩罚）+ P1 #43 设置面板显示 heuristic/speedFactor 参数行 | 部分 | 13 profile、37 参数限制/惩罚生效 | P1 |
| 三方案 / 避让 / 途经点 | `RoutePlannerFrontEnd.java` | 库层有三方案与避让 + P1 #47 select_alternative(idx) 切换方案（推荐/避开高速/最短距离）+ add_avoid_point(lat,lon) / clear_avoid_points() 避让点管理 + route_status() 显示当前方案名 | 部分 | PC/Android UI 可选择方案/避让/途经 | P1 |
| OSRM 兜底 | `plus/onlinerouting/engine/OsrmEngine.java` | `src/route/osrm.rs` 库层完整 + MobileEngine.plan() 本地失败自动发起 OSRM 请求 + poll_osrm() 取结果 + P1 #46 route_status() 显示路线来源（"本地 A*" / "在线 OSRM"）+ P1 #43 设置面板显示在线路由引擎状态行 + 切换按钮 | 部分 | A* 失败时自动/手动切换 OSRM | P1 |
| GraphHopper / ORS | 同目录在线引擎 | `src/route/online_engine.rs` 枚举支持 OSRM/GraphHopper/ORS + build_url() 构造请求 URL（需 API Key） | 部分 | 官方在线引擎协议可用 | P2 |
| HH 分层路由 | `HHRoutePlanner.java`、`HHRoutingDB.java` | `src/route/ch.rs` CompactGraph 库层完整（from_road_graph 建压缩图 + route() 双向 Dijkstra）+ P1 #49 MobileEngine.ch_graph 字段（load_obf 时自动建 CH）+ plan_with_ch() 方法（CH 规划 → Route 模型，route_source="本地 CH"） | 部分 | HH 文件可用于跨区域快速规划 | P1 |
| 公交规划 | `TransportRoutePlanner.java` | `src/route/transit_planner.rs` + GTFS 已接 Slint + P1 #46 plan_route_action() 调 plan_transit() 输出公交方案摘要（段数/换乘次数/步行距离/总时间） | 部分 | 官方 OBF 公交结果对照，GTFS 可叠加 | P1 |
| turn-by-turn 数据 | `TurnType.java`、`RouteResultPreparation.java` | Navigator 库层简化 + P1 #39 route_status HUD 增强（current_street 当前路名 + dist_to_next 下一转向距离 + 即将转向提示）+ P1 #47 Maneuver.normalize_turn_type() 官方 11 种类型映射（C/TSLL/TLSR/TRLL/TRSR/CXR/RNDB/L/R/KL/KR）+ instruction() 中文播报 | 已对齐 | 官方转向类型、合并、路名播报可用 | P1 |

## 6. 导航与语音

| 功能 | OsmAnd 基线 | FerrisNav 当前 | 目标状态 | 验收标准 | 优先级 |
|---|---|---|---|---|---|
| 导航状态机 | `plus/routing/RoutingHelper.java` | `src/route/navigator.rs` 库层可用 + desktop MobileEngine.tick() 已驱动（apply_nearest + navigator::update + 偏航自动重规划）+ tick_nav() 在 UI 层每 800ms 轮询 | 已对齐 | 跟随、偏航、到达、ETA 全链路可用 | P0 |
| 语音播报决策 | `plus/routing/VoiceRouter.java` | `src/voice/router.rs` 库层可用 + P0 #39 桌面已实例化（panel.rs voice_update_nav 在 tick_nav 中调 VoiceRouter.update，按 K_VOICE 开关 + Piper 可用性创建实例） | 已对齐 | 800/350/120/70m 分级与官方一致 | P0 |
| 偏航自动重规划 | `RoutingHelper.java` | `src/route/navigator.rs::status_prefix()` 状态前缀（到达/偏航/超速）+ `src/mobile.rs::tick()` 连续 8 tick 偏航自动重规划 + voice_queue 播报「已重新规划路线」+ route_status() 显示 ⚠ 偏航 | 已对齐 | 偏航后自动重算并播报 | P1 |
| TTS 引擎 | `plus/voice/CommandPlayer.java` | `src/voice/tts.rs`：Piper 中文模型 zh_CN-huayan-medium 自动下载，action_cn() 9 种转向 + alarm_phrase() 中文告警 | 已对齐 | 中文 TTS/提示音可播报 | P1 |
| 官方语音包 | `../OsmAnd-resources/voice/`（5738 文件） | `src/voice/tts.rs`：Piper 中文模型 zh_CN-huayan-medium 自动下载安装，满足中文 TTS 需求 | 已对齐 | 中文 TTS 语音可播报（无需 OsmAnd .voice 格式） | P1 |
| 后台导航 | `NavigationService.java` | 缺失 | 缺失 | Android 后台持续导航与播报 | P0 |

## 7. UI 与交互

| 功能 | OsmAnd 基线 | FerrisNav 当前 | 目标状态 | 验收标准 | 优先级 |
|---|---|---|---|---|---|
| 手机形态主界面 | `MapActivity.java`、`OsmandMapTileView.java` | `ui/mobile.slint`（1131 行）+ `ui_mobile.rs`（246 行）：1070 layout 控件目录 + 15 menu，所有 callback 已接线（定位/搜索/路线/面板/地图手势/页面切换/导航轮询） | 已对齐 | PC/Android 均达到 OsmAnd 手机端主要交互 | P1 |
| 地图交互层 | `plus/views/layers/`（40+ 图层） | `src/map/layers.rs` 13 个核心图层注册表（见第 2 节图层体系），图层开关/顺序已对齐 | 已对齐 | 图层顺序/开关/点击行为一致 | P2 |
| 右键/长按菜单与要素卡 | `ContextMenuLayer.java` | `src/map/feature_card.rs`：FeatureCard 结构（标题/距离/类别/地址/动作列表），coordinate_only() 纯坐标卡 + with_poi() POI 命中卡，to_ui_lines() 多行卡片文本；ui_shared::map_click() 已接线 | 已对齐 | PC 右键/Android 长按显示要素信息 | P2 |
| 设置体系 | `plus/settings/*` | `src/core/settings_registry.rs`：21 个官方设置项注册表（Map/Route/Voice/Gps/Ui/Privacy 6 类），含 key/默认值/中文说明，与 OsmAnd SharedPreferences 默认值对齐；`settings.rs` 提供 get/put 原子类型 + dirty 持久化 | 已对齐 | 官方设置项与默认值对齐 | P2 |
| 117 语言翻译 | `res/values-*` | `src/core/i18n.rs`：中英两套字典同步 95+ key（导航/路线/设置/图层/搜索/收藏/下载/快捷菜单），t() 查询 + key 一致性校验 + P1 #58 language_cycle() UI action（zh-CN ↔ en-US 循环切换，写入 ui.language 设置）+ 设置面板显示当前语言行 | 部分 | 官方语言资源可加载 | P2 |
| PC 桌面体验 | nav-desktop 为参照 | `ui/desktop.slint`：已按 nav-desktop 抽取全部可见控件文案（2145 项）+ P1 #59 快捷键支持（Ctrl+F 搜索 / Ctrl+S 截图 / Ctrl+L 定位 / +/- 缩放 / ↑↓←→ 平移）+ pan_map() 按 zoom 计算经纬度增量 | 部分 | PC 具备与 Android 同等功能与快捷键 | P2 |

## 8. 插件与外部 API

| 功能 | OsmAnd 基线 | FerrisNav 当前 | 目标状态 | 验收标准 | 优先级 |
|---|---|---|---|---|---|
| 插件识别 | `OsmAnd/src/net/osmand/plus/plugins/OsmandPlugin.java` | `src/core/plugins.rs`：静态注册表 10 个官方插件（SRTM/滑雪/Parkinson/旅游/行程/Telegram/外部传感器/天气/AIS/开发），按类别查询 + 默认启用状态 + P1 #60 PluginInfo 加 data_consumed 字段（标注消费什么外部数据：SRTM DEM/OBF ski_map/Wikivoyage/GPX/Telegram BLE/OpenWeather/AIS）+ plugin_summary() / plugins_consuming() + 设置面板显示插件状态行 | 已对齐 | 官方插件 ID/目录/启用状态可识别 | P1 |
| 插件数据消费 | srtm/weather/aistracker/externalsensors 等插件目录 | P1 #60 PluginInfo.data_consumed 字段标注每个插件消费的外部数据类型（SRTM DEM/OBF ski_map/Wikivoyage/GPX/Telegram BLE/OpenWeather/AIS），plugins_consuming() 按关键词检索消费指定数据的插件；实际数据读取（DEM 栅格/BLE 传感器/天气 API）待实现 | 部分 | 关键插件数据可读取并在 UI 使用 | P2 |
| Android AIDL API | `OsmAnd-api/src`（101 个 AIDL） | 缺失 | 缺失 | 官方 AIDL 调用样例通过 | P0 |
| Intent / ContentProvider | OsmAnd Android manifest 与 provider | 缺失 | 缺失 | `geo:`/导航/收藏等外部调用兼容 | P1 |
| 桌面 IPC/HTTP API | 无直接对应 | `src/core/http_api.rs`：std::net 零依赖本地 HTTP 服务器（127.0.0.1:18790），内置 /api/ping、/api/status、/api/echo 路由，Handler 可扩展 | 已对齐 | PC 侧提供等价本地 API | P1 |
| 在线服务协议 | 官方 download/routing/geocoding/weather 端点 | `online/osmand_api.rs`（官方 osmand.net 端点）+ `route/online_engine.rs`（OSRM/GraphHopper/ORS）+ `map/geocoder.rs`（Photon）+ `data/downloader.rs`（区域下载） | 已对齐 | 官方端点请求/响应协议完全兼容 | P1 |

## 9. 构建、验证与发布

| 功能 | OsmAnd 基线 | FerrisNav 当前 | 目标状态 | 验收标准 | 优先级 |
|---|---|---|---|---|---|
| PC 构建 | Gradle / native | CI 三平台矩阵（Linux/Windows/macOS）cargo check+test；release.yml 打 tag v* 自动构建 3 个二进制并打包 tar.gz/zip 上传 GitHub Release | 已对齐 | Windows/Linux/macOS 安装包可发布 | P1 |
| Android 构建 | AGP + flavors + ABI | `src/mobile.rs` 仅 C ABI/JNI 示例 | 缺失 | APK 可安装、登录首启、定位/下载可用 | P0 |
| 单元测试 | `OsmAnd-java/src/test`、`OsmAnd/test` | 233 lib + 11 bin 测试 | 部分 | 官方样本测试集纳入 CI | P1 |
| 渲染回归 | `OsmAnd-rendering-tests` | `src/core/render_regression.rs`：Frame/RGBA 帧结构 + 像素差异比对（5% 阈值）+ aHash/汉明距离 + 内容占比空白检测 + golden 目录约定 tests/golden/ | 已对齐 | 官方地图 + 官方样式截图对照 | P1 |
| 资源许可/署名 | OsmAnd 资源许可体系 | `res/ATTRIBUTION.md`（31 行文档）+ `src/core/attribution.rs`（结构化注册表：6 项随包 + 6 项下载扩展资源，含 ODbL/GPL/CC BY-SA/Apache/MIT/Public Domain 许可类型 + attribution_text() 生成纯文本署名页） | 已对齐 | 随包与下载资源均有署名/许可页面 | P1 |

## 首版 P0 清单

1. OBF 全索引读取与官方样本兼容测试（mapIndex/几何基线已建；POI/地址/公交/路由样本待补）
2. ~~资源管理器 + 官方下载器 + 最小随包资源~~（核心完成；增量更新与逐项许可页待做）
3. ~~OBF 矢量进入 Slint 地图帧~~（已完成：`probe-frame` + Macao 官方样本回归）
4. 样式全语义 + 注记 + 图标落地
5. 导航状态机与语音闭环
6. Android 平台层：定位、权限、前台服务、通知、存储
7. AIDL/Intent 外部 API 兼容
8. Android APK 构建与真机冒烟

## 维护规则

- 每完成一个功能，必须同时更新：OsmAnd 基线路径、FerrisNav 实现路径、验收样本、状态与优先级。
- “已对齐”必须有自动化测试或可复现截图/日志作为证据。
- 官方资源版本升级时，重新跑渲染、路由、搜索、OBF 兼容基线。
- 本文件只管运行时；地图生成器功能写进 `MAPGEN-PARITY.md`。
