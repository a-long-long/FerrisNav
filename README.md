# FerrisNav

Rust 离线车载导航：**直接读取 OsmAnd OBF 地图** + NMEA GPS + 路由 + TTS 语音。
目标：用 Rust 重写 nav-desktop（OsmAnd 桌面版）的程序逻辑，同一套核心库既可在 PC 运行，也可复用到手机端。

## 架构（2026-12-06 起）

```
src/
  lib.rs            # 核心库（跨平台共用）：coords/core/data/gps/map/model/mobile/route/voice
  main.rs           # CLI 入口（诊断子命令：probe-* / test-astar / speak）
  bin/
    ui_desktop.rs   # Slint 桌面 UI 入口（nav-desktop 复刻）
    ui_mobile.rs    # Slint 手机 UI 入口（OsmAnd Android 复刻）
    ui_shared/      # 两个 UI 共用的控件动作分发 → 核心库
  core/             # 对齐 nav-desktop core/：设置、单位、样式令牌
  model/            # 对齐 nav-desktop model/：ChromeLayout、Proj、Route
  map/
    obf.rs          # ★ OBF 二进制读取器（自研，不依赖 Java 引擎）
    obf_poi.rs      # OBF POI 索引（分类表/box 树/PoiData）
    obf_routing.rs  # OBF 路由索引（规则表/空间树/RouteData）
    render.rs       # 矢量渲染（render.xml 样式 + 内置 encoding rules 兜底 + 地图注记）
    style_engine.rs # OsmAnd render.xml 变量/规则解析器（26 套官方样式）
    svg_icons.rs    # 5107 个官方 SVG POI 图标（resvg 渲染 → egui 纹理缓存）
    geocoder.rs     # Photon 在线正/反向地理编码
    along.rs        # 沿路线 POI 搜索
    tiles.rs        # 在线 XYZ 瓦片源 + 后台下载/缓存 + MBTiles 源注册
    mbtiles.rs      # MBTiles 只读 SQLite（metadata/tiles 表、TMS/XYZ 行号）
    terrain.rs      # Terrarium 高程 / Hillshade / 等高线
    perspective.rs  # 3D 透视相机：针孔投影 / 高程抬升 / 逆投影拾取
    layers.rs       # egui 瓦片与地形渲染层（含 3D Mesh 地形）
  data/             # 收藏 / GPX / 下载器（断点续传+zip）/ 地图标记 / 停车点
  ui/               # egui 界面：主菜单15段、对话框、浮层岛、右侧圆钮列、OsmAnd 字体
  gps/              # NMEA 解析 + TCP/UDP/串口/Windows 系统定位/模拟/GPX 回放
  route/            # A*（三方案/避让点）+ OSRM + 公交行程规划 + Navigator + 语音路由
  core/             # 设置、单位、样式、日出日落、磁偏角、PNG 导出
res/fonts/          # OsmAnd 官方字体：Roboto-Regular + DroidSansFallback（中文回退）
res/styles/         # 26 套 OsmAnd 官方 render.xml（从 jar 提取）
res/icons/svg/      # 5107 个 OsmAnd 官方 SVG POI 图标
res/regions.ocbf    # OsmAnd 区域树数据（7.15MB）
res/routing/        # OsmAnd routing.xml（32 项路线参数参考）
```

**数据格式**：与 nav-desktop 完全一致，用 OsmAnd `.obf`（不是 PBF）。OBF 是变体 protobuf
（索引块 wire-type=6 + `readInt()` 长度），格式依据 `E:/Osmand/OsmAnd-resources/protos/OBF.proto`
与官方 `BinaryMapIndexReader.java`。

## 当前状态

| 模块 | 状态 |
|---|---|
| OBF 读取器 | ✅ 可用：文件头/OsmAndStructure、MapIndex、encoding rules（defaultId++）、MapRoot/Box 树、MapDataBlock、几何解码；legend.obf 实测读出 1362 要素，坐标正确 |
| 矢量渲染 | ✅ 官方 render.xml 样式引擎：26 套 OsmAnd 原生样式可切换，解析 renderingConstant/Attribute 变量与 line/polygon/text/point 规则，命中 tag/value/zoom 覆盖颜色/线宽/填充/zorder；内置 encoding rules 兜底线宽；地图文字注记（白底深字、按 zorder 优先、160 条封顶） |
| GPS | ✅ NMEA 0183（GGA/RMC/GSA/GSV）+ TCP + **UDP 10110 + 串口 SPP + Windows 系统定位 + 启动自动探测** + 模拟源 + GPX 轨迹回放 |
| UI | ✅ egui：全屏地图 + ChromeLayout 浮层岛 + 右侧8圆钮 + 15段主菜单 + 设置/路线参数/地图源等对话框 + 快捷键 |
| 设置持久化 | ✅ `~/.navdesktop/settings.properties`，键名与 nav-desktop 一致（K_* 70+ 键） |
| 跨平台 | ✅ 核心在 lib.rs；bluer 依赖隔离为 Linux-only；桌面 main 入口 |
| OBF 路由索引 | ✅ 可用：`map/obf_routing.rs` 解析 OsmAndRoutingIndex（规则表/空间树/RouteData）；Routing_test_100 实测读出 975 路 |
| 在线路由兜底 | ✅ `route/osrm.rs`：本地无路网或规划失败时可切换 OSRM（设置 `route.osrm=1`），后台线程请求 GeoJSON 并解析坐标/里程/时长为 Route，UI 轮询结果且校验终点防过期；3 个解析/非阻塞测试 |
| A* 路由引擎 | ✅ 可用：`route/astar.rs` 基于共享坐标点建图、时间最优 A*；**三方案（推荐/避开高速/最短距离）**、**避让点（150m 半径 100× 惩罚）**；实测算出 209 点/11.8km/19min 路径 |
| 偏航自动重规划 | ✅ 连续 8 tick（约 1.6s）偏离且距上次 >8s 自动从当前位置重算并重置语音路由 |
| 公交行程规划 | ✅ `route/transit_planner.rs`：站点×线路图 + Dijkstra，同线路 RUN / 同站换乘 TRANSFER（5 分钟），输出逐段明细（线路名/上下车站/耗时）；800m 步行圈，无班次表按 travel_time 或 2 分钟/站估算 |
| 在线地理编码 | ✅ `map/geocoder.rs`：Photon 正/反向，本地结果 <8 条自动补齐在线地名，结果列表可点击定位 |
| 沿路线 POI | ✅ `map/along.rs`：把 POI 投影到路线各段，按 300m 垂距过滤 + 沿路里程排序，菜单提供加油站/充电站/餐饮/停车场四类 |
| 地图标记/停车点 | ✅ `data/markers.rs`/`parking.rs`：中心加标记（30m 去重）、列表/清空、橙色菱形绘制；停车点记录（蓝色 P + 已停分钟），JSON 持久化 |
| 地图下载器 | ✅ `data/downloader.rs`：get_indexes.php 在线索引（XML 解析）、`Range: bytes=n-` 断点续传到 `.part`、3 次重试、zip 解压到地图目录、`map.installed` 安装记录；菜单可搜索/下载 40 项，进度条回显 |
| 坐标/导出 | ✅ 按坐标定位（纬度,经度输入）、复制中心坐标到剪贴板、导出地图 PNG（Windows PowerShell / Linux ImageMagick） |
| 昼夜/磁偏角 | ✅ `core/daynight.rs` NOAA 简化日出日落（季节性/极昼极夜）、`core/magnetic.rs` WMM2025 12 阶球谐（NOAA 测试点 <0.05°，HDG 磁北→真北修正） |
| 官方 POI 图标 | ✅ `map/svg_icons.rs` 解析官方 `poi_types.xml`（1218 条 (tag,value)→icon/category），按 nav-desktop `PoiIcons.resolve` 优先级命中 5106 个官方 SVG，`resvg` 渲染缓存 |
| 坐标网格 | ✅ `core/grid.rs` WGS84/UTM(6°)/CGCS2000 高斯 3°/6°，Krüger 级数约 1m 精度，带号+公里网读数，右栏「格」右键循环 |
| 右键菜单/要素卡 | ✅ 地图右键设起终点/途经/收藏/以此为中心/复制坐标/要素信息/从此搜索，左键 150m 内 POI 弹信息卡 |
| routing.xml 参数 | ✅ `route/routing_params.rs` 解析官方 13 profile / 32 项参数，`motorwayFactor`/`speedFactor` 驱动 A* 策略；公交按 route_type 估算发车间隔与站间耗时 |
| 区域树 | ✅ `map/region_tree.rs` 从 `regions.ocbf` 构建世界→洲→国家层级（中文名/下载名/边界），下载面板搜索联动 |
| 3D 增强 | ✅ Ctrl+拖动旋转（yaw 投影/逆投影对称）、Gouraud 顶点光照（中心差分+Lambert）、POI/收藏注记逐字贴地+深度遮挡 |
| 路由 UI | ✅ 主菜单选起终点（地图点击拾取）、路线绘制（深蓝底+亮蓝线）、地图拖拽平移、开始/停止导航、反向路线 |
| OBF POI 索引 | ✅ 可用：`map/obf_poi.rs` 解析 poiIndex（分类表/box 树/PoiData/textValues）；天津地图实测 72577 POI、46495 个有中文名 |
| POI 搜索 UI | ✅ 搜索框实时联想 + Enter、9 个类别快搜按钮、结果列表点击定位、地图紫色标记；`FERRISNAV_SEARCH=酒店` 实测 87 结果 |
| TTS 引擎 | ✅ `voice/tts.rs`：Windows PowerShell + System.Speech(SAPI) 常驻会话（失败回退单句进程），Linux/macOS 命令链（spd-say/espeak/pico2wave/festival），后台队列串行播放不重叠；`probe-tts`/`speak` 诊断命令可用 |
| 播报逻辑 | ✅ `voice/router.rs`：分级转向（普通 800/350/120m、快速路 2000/1000/400/120m、70m"现在"）、限速/超速/告警/偏航/到达，冷却+去重；中文文案对齐 nav-desktop（修正"前方前方"瑕疵）；主菜单语音段 + 右栏开关 + 导航联动；12 个测试全绿 |
| 路线途经点 | ✅ 主菜单「添加途经点」后地图点击拾取，列表可查看/清空；A* 按途经点分段规划并拼接（`route::append_leg` 平移累计里程、机动点与告警），地图橙色「途」标记 |
| 交互增强 | ✅ 导航自动缩放（按速度档位平滑调整 zoom）、搜索历史（最近 8 条，类别条一键重搜）、坐标网格开关、昼夜模式实际作用于底图/网格、POI 类别快搜按钮、收藏添加与分组创建、瓦片/地形缓存一键清理、自定义 XYZ 源输入 |
| 测量工具 | ✅ `map/measure.rs`：菜单/快捷键切换距离/面积模式，地图点击落点，实时画折线与结果标签；距离用 Haversine 累加、面积用球面多边形公式，4 个算法测试 |
| Navigator 进度 | ✅ `route/navigator.rs`：把定位点投影到路线，算沿路里程/距下一转向/剩余距离/ETA/偏航(45m)/到达(25m)/限速超速/前方告警优先级；导航中每 200ms 推进，播报用真实 distToTurn 精确触发分级；顶栏/底栏显示真实数据；`probe-nav` 验证进度序列与 800/350/120/70m 触发点；17 个测试全绿 |
| 收藏 | ✅ `data/favorites.rs`：收藏点/分组/11色调色板、去重(同名+80m)、OsmAnd GPX 持久化（`~/.navdesktop/favorites.gpx`，wpt+points_groups）、导入导出；主菜单加收藏/列表(点击定位/删除)/导出；地图五角星标记(分组色, zoom≥15显名)；23 个测试全绿 |
| GPX 轨迹 | ✅ `data/gpx.rs`：GPX 解析(trk/rte/wpt)+统计(距离/爬升/均速)、轨迹记录(5m/2s 采样+速度封顶)、轨迹 GPX 保存、路线三段式导出(trk/rte/wpt)；导入/清除/信息菜单、地图红线、沿轨迹导航、GPS 回调喂点；真实 OsmAnd favorites.gpx 实测 7 点正确 |
| 地址索引 | ✅ `map/obf_address.rs`：解析 addressIndex（cities fixed32 块 → CityIndex → 街道/门牌 varint 块），城市/城镇/村庄/街道/门牌直接 UTF-8 名 + 24 zoom delta 坐标，名称搜索（精确/前缀/包含）+ 最近地址 + 门牌插值；天津地图实测 18030 条（14213 街道/437 门牌），中文名正确；搜索结果与 POI 并列显示、点击定位 |
| 公交索引 | ✅ `map/obf_transport.rs`：解析 transportIndex（站点树 24 zoom delta 递归 + baseId、字符串表、线路负偏移关联、站点 delta 链），站名/线路搜索 + 附近站点 + 经过站点的线路；天津地图实测 9783 站点 / 947 线路（地铁/公交类型与中文名正确） |
| 沿轨迹精确回放 | ✅ `gps/track.rs`：按 GPX `<time>` 二分定位航段、段内线性插值经纬度/高程/速度、航段真实方位角；无时间戳时按距离+点速度推进；200ms 输出 NMEA GGA/RMC 喂入现有定位链路，UI「沿轨迹精确回放定位」一键启动；修复原模拟源 `Route.cum` 全零导致导航进度钳死；`probe-track` 验证插值与 NMEA 往返 |
| 空间索引优化 | ✅ 路网 `RoadGraph` 加 31 位均匀网格（2^16 ≈ 610m）逐环扩展最近节点查询 + 稀疏兜底，天津 73.5 万节点 1000 次查询 1.5ms（1.5µs/次）；POI 加名称 bigram / 类别 / 空间网格索引 + 全扫描回退，51 个测试全绿 |
| 在线瓦片/地形 | ✅ `map/tiles.rs`+`terrain.rs`+`layers.rs`：6 个内置 XYZ 源 + 自定义 XYZ（设置面板输入 URL 模板，校验 `{z}/{x}/{y}`、可选 `{s}`，持久化后注入缓存与图层菜单）、`{z}/{x}/{y}/{s}` 模板、4 线程后台下载 + 磁盘/内存缓存 + 父瓦片兜底 + 一键清理；Web Mercator 与 `Proj` 对齐（非整数 zoom 回归测试）；Terrarium 高程解码、Horn 1981 阴影（平坦透明）、marching squares 等高线（几何缓存避免每帧重算）；主菜单图层/地形段切换源与强度；`probe-tiles` 实测 Esri 可用、Carto 需 API Key；32 个测试全绿 |
| MBTiles 本地瓦片 | ✅ `map/mbtiles.rs`+`tiles.rs`：bundled SQLite 只读打开 `.mbtiles`，解析 `metadata`（name/format/minzoom/maxzoom/bounds/scheme）与 `tiles` 表，按规范 TMS 行号（`2^z-1-y`）映射 XYZ，`scheme=xyz` 显式兼容；注册为普通瓦片源（菜单可选、启动从设置恢复、不触发网络下载），支持 PNG/JPG/WebP 栅格瓦片（PBF 矢量暂不支持）；设置面板「打开 MBTiles…」输入路径即可加载；4 个测试（metadata/TMS/XYZ/缓存集成）全绿，GUI 冒烟用红色 PNG 瓦片库验证正确渲染 |
| 3D 地形透视 | ✅ `map/perspective.rs`+`layers.rs`：针孔相机（俯仰角 10–85°、高程夸张 0.1–5×、俯视 90° 退化为 2D 正射），按底图瓦片切 16×16 高程网格，用 `egui::Mesh` 做透视纹理映射（无纹理时按高程色带着色），从远到近绘制近似遮挡；路线/GPX/POI/收藏/定位/OBF 矢量统一经透视投影贴合地形，点击拾取走逆投影；设置面板可开关 3D、底图纹理、线框、俯仰角、夸张系数，Shift+拖动地图调俯仰角；5 个投影测试（俯视退化/中心不动/远近压缩/高地抬升/逆投影往返）全绿 |
| nameIndex 后缀词典 | ✅ `map/obf_nameindex.rs`：解析 IndexedStringTable（key/val 走 OBF readInt 大端、父 key 作前缀）+ 后缀 delta 字典（U+E100 公共前缀 / U+E000 转义）+ atom 位集（偶数为词典索引、奇数为数字），还原名称并过滤 `altnamecommon*` 标记、按名称+类型去重；天津地图实测还原 48133 个名称、`probe-address` 搜索「天津」命中天津大道/天津出口加工区等 |
| 跨分块公交线 | ✅ `map/obf_transport.rs`：解析 `incompleteRoutes` 的 routeRef / missingStops / 字符串表编号，提供 `search_incomplete`；天津单文件地图实测 0 条（符合预期），单元测试覆盖解析 |
| 移动端入口 | ✅ `src/mobile.rs` C ABI（`mobile/mobile.h`）：`fnav_init/load_obf/plan/tick/state_json/poll_voice/free`，无 GUI、无平台 TTS，播报走文本队列交宿主；`Cargo.toml` 桌面默认只产 rlib，移动端用 `cargo rustc --lib --crate-type cdylib/staticlib --target <triple>` 产出，`mobile/android-jni.c` 为 Android JNI 桥接示例；本机 `cargo build` 三类库产物均已生成，6 个 FFI 测试通过；目标平台真机未编译（本机无 NDK/iOS SDK） |
| Slint 桌面补齐 | ✅ `core/offscreen_map.rs` 合成当前视野 5×5 缓存瓦片（父瓦片兜底、后台下载完成自动重绘），不再只有网格/GPS/路线；`ui/main.slint` 地图设置页暴露 `<apply_if>` 条件样式开关、GTFS 启用与 zip/目录数据源载入，`plan_route()` 在公交配置文件下调用 `plan_with_gtfs()` 按真实日历与下一班时间估算候车；启动时自动探测 GPS，无有效 fix 6 秒后回退模拟源；153 个库测试 + 2 个入口测试全绿 |
| Slint 双形态复刻 | ✅ 2026-12-09 起：`ui/desktop.slint`（nav-desktop 2145 项控件与文案）+ `ui/mobile.slint`（OsmAnd Android 1070 layout + 15 menu，`@string` 已解析简体中文），两个独立二进制 `ferrisnav-ui-desktop` / `ferrisnav-ui-mobile`；`tools/gen_ui_from_osmand.py` 可重复生成；旧 `ui/main.slint` 已删除 |
| 矢量逐级化简 | ✅ `map/simplify.rs`：Visvalingam-Whyatt 子集式 LOD + 共享点拓扑保持 + 平滑度自检；澳门官方样本实测单对象压缩 55.7% / 拓扑保持 39.5%、共享节点违背 0，`probe-simplify` 可复现；对应 MAPGEN-PARITY 生成器几何泛化 |
| OBF writer 骨架 | ✅ `mapgen/`：`ObfWriter` 写出 OsmAndStructure→MapIndex→MapRoot→MapDataBox→MapDataBlock 最小可读 OBF，`MapBuilder` 用 simplify 逐级泛化；`probe-obf-write` 澳门样本三层点数 7534/11115/14915 递增、写读回合通过；**官方 Java `BinaryMapIndexReader` 实测可打开，3 层各读出 2000 对象、名称/类型/坐标/LOD 正确**（2026-12-13） |

## 运行

```powershell
# 启动（可选自动加载 OBF）
$env:FERRISNAV_OBF = "E:/Osmand/map_data/China_beijing_asia_2.obf"
cargo run

# 启动 Slint 桌面 UI（nav-desktop 复刻）
cargo run --bin ferrisnav-ui-desktop

# 启动 Slint 手机 UI（OsmAnd Android 复刻）
cargo run --bin ferrisnav-ui-mobile

# 诊断 OBF 解析（打印索引/规则/几何）
cargo run -- probe-obf "E:/Osmand/nav-desktop/build/selfcheck-obf/legend.obf"

# 诊断路由索引（规则表/道路/限速）
cargo run -- probe-route "E:/Osmand/nav-desktop/conf/res/test-resources/routing/Routing_test_100_private_delivery.obf"

# A* 冒烟测试（首末路网点算路）
cargo run -- test-astar "E:/Osmand/nav-desktop/conf/res/test-resources/routing/Routing_test_100_private_delivery.obf"

# 诊断 POI 索引（分类/POI/名称，可带关键词过滤）
cargo run -- probe-poi "E:/Osmand/nav-desktop/build/navdesktop-win/map_data/China_tianjin_asia_2.obf" 酒店

# 诊断 TTS 后端与播报文案 / 直接播报一句
cargo run -- probe-tts
cargo run -- speak "前方300米右转"

# 诊断导航进度（沿路线推进的里程/距转向/ETA/偏航 + 分级播报触发点）
cargo run -- probe-nav

# 诊断 GPX/收藏解析（真实 OsmAnd favorites.gpx）
cargo run -- probe-data "E:/Osmand/nav-desktop/build/favprobe/favorites.gpx"

# 诊断在线瓦片/地形（扫描 6 个内置源可用性 + Terrarium 解码 + 后台下载落盘）
cargo run -- probe-tiles

# 诊断沿轨迹插值定位（时间轴/经纬度/高程/航向/速度 + NMEA 往返）
cargo run -- probe-track path/to/track.gpx

# 诊断地址索引（城市/街道/门牌 + 关键词搜索）
cargo run -- probe-address "E:/Osmand/nav-desktop/build/navdesktop-win/map_data/China_tianjin_asia_2.obf" 天津

# 诊断公交索引（站点/线路 + 名称搜索）
cargo run -- probe-transport "E:/Osmand/nav-desktop/build/navdesktop-win/map_data/China_tianjin_asia_2.obf" 地铁
```

主菜单 →「定位来源」→ 加载地图目录 → 输入 .obf 路径也可加载。

## 与 nav-desktop 的映射关系

| nav-desktop (Java) | FerrisNav (Rust) |
|---|---|
| BinaryMapIndexReader（官方 jar） | `map/obf.rs`（自研解析器） |
| Settings.java | `core/settings.rs`（同键名） |
| ChromeLayout.java | `model/chrome.rs`（纯函数布局） |
| Proj.java | `model/proj.rs`（31级墨卡托） |
| MainMenuFx.java（15段） | `ui/menu.rs` |
| *DialogFx.java | `ui/dialogs.rs` |
| MapView/LegacyBasemap | `ui/panels.rs::map_canvas` + `map/render.rs` |
| Tiles.java / Terrain*.java / TileLayer.java | `map/tiles.rs` + `map/terrain.rs` + `map/layers.rs` |
| AddressIndexReader / TransportIndexReader / BinaryMapAddressReaderAdapter | `map/obf_address.rs` + `map/obf_transport.rs` |
| LocationProvider/Nmea / 轨迹回放 | `gps/` + `gps/track.rs` |
| 移动端 JNI / AppDelegate 桥接 | `src/mobile.rs` + `mobile/android-jni.c` + `mobile/mobile.h` |

## 关键决策（不要反悔）

- **数据用 OBF，不用 PBF**：与 OsmAnd 生态兼容，用户可直接用下载好的 `.obf`
- **不依赖 Java 引擎**：OBF 解析用纯 Rust 重写（GPL 引擎 jar 只作格式参考）
- **核心库跨平台**：业务逻辑在 lib.rs，桌面/手机入口各自薄封装
- **蓝牙 SPP**：Linux-only（`bluer` 目标依赖隔离），Windows 走串口/system 定位
- **UI 框架 Slint 1.19**：UI 独立成两个二进制（`ui/desktop.slint` 抄 nav-desktop、`ui/mobile.slint` 抄 OsmAnd Android），`src/main.rs` 保持 CLI-only；核心库与地图渲染层保持框架无关

## 已知问题 / 下一步

1. OBF 已解析 mapIndex/poiIndex/routingIndex/addressIndex/transportIndex；addressIndex 的 nameIndex 后缀词典已实现并还原中文名；POI 的 nameIndex 未接（POI 名称仍走直接字段 + textValues 兜底，实测可用）
2. ~~encoding rules 的 minZoom/type 标志未完全利用，样式选择是简化版~~ 已修复：`map/obf.rs` 解析 minZoom(9)/type(10)，`map/render.rs` 按当前 zoom 过滤规则并跳过 additional/属性规则（实测天津地图 name/ref 为 type=2、highway 为 type=0），全不匹配时回退首个规则避免要素消失；2 个新测试覆盖过滤逻辑
3. stringTable 名称回填对部分对象未生效（显示索引数字）
4. ~~fit-bounds 用全部要素（含异常点），个别地图 zoom 偏低~~ 已修复：`map/fit.rs` 用中位数 + 5×MAD 剔除远离主体的异常点（含非法坐标），再按跨度算 zoom；5 个测试覆盖异常点/大范围地图/点数不足
5. 路由/语音/Navigator/收藏/GPX/在线瓦片地形/地址/公交/沿轨迹精确回放均已通；无 GPS 时沿路线模拟推进（便于验证分级播报），有 GPS 时用真实定位投影，有 GPX 轨迹时用「沿轨迹精确回放定位」（按 time 插值 + 真实方位角）；在线源实测仅 Esri 影像可用（Carto 需 API Key，OSM/topo/cycle 在本网络不可达），地形阴影在平原按设计保持透明
6. POI 名称通过 name 字段 + textValues 兜底（POI 的 nameIndex 后缀词典未接，部分纯 nameIndex 名称的 POI 会无名）；subtypesTable 未解析，标签显示为 text_N
7. nearest_node / POI 搜索已加空间索引（网格 + bigram/类别，含全扫描回退）；incompleteRoutes 已解析，`map/obf_transport.rs::merge_incomplete_routes` 可按 routeId 合并多个 OBF 分块并按 routeRef 偏移拼接站点（线路记录文件偏移），单文件地图无分块）；手机端 C ABI + JNI 骨架已就绪，Android/iOS 真机编译需相应 SDK（本机未验证）
8. ~~egui 默认字体不含中文字形~~ 已修复：使用 OsmAnd 官方 Roboto + DroidSansFallback（`res/fonts/`，随包分发）；~~少数特殊符号（◎➤☰）字体不含显示为 `?`~~ 已修复：右栏按钮与导航图标改用字体覆盖的 ASCII/汉字（定/路/格/夜/昼/自/音/静/单/转），保留 hover 提示
9. **对照 nav-desktop 二轮重构已消除的差距**（测试 83 → 124）：
   - ~~`<apply>` 不展开~~ 已修复：规则生成延迟到 `End(case)`，让 `<apply>` 属性先合并进父 case 栈帧（含颜色/线宽覆盖测试）；
   - ~~SVG 图标模糊匹配~~ 已修复：复制官方 `res/poi/poi_types.xml`（1218 条 (tag,value)→icon/category），按 nav-desktop `PoiIcons.resolve` 优先级（CAT_DIR 13 类→前缀拆分→别名→全局短名）命中 `res/icons/svg` 5106 个图标；
   - ~~坐标网格仅 WGS84~~ 已修复：`core/grid.rs` 实现 UTM（6°带）、CGCS2000 高斯 3°/6°（Krüger 级数，精度约 1m），右栏「格」按钮右键循环 4 模式，底栏显示带号+公里网读数；
   - ~~无右键菜单/要素卡~~ 已修复：地图右键提供设起终点/途经/收藏/以此为中心/复制坐标/要素信息/从此搜索，左键 150m 内 POI 弹信息卡；
   - ~~3D 无旋转/光照/贴地注记~~ 已修复：`Perspective` 加 yaw（Ctrl+拖动旋转，投影/逆投影对称），地形 Gouraud 顶点光照（中心差分法向+Lambert），POI/收藏注记逐字贴地+简单深度遮挡；
   - ~~routing.xml 32 项参数占位~~ 已修复：`route/routing_params.rs` 解析官方 routing.xml（13 profile），`motorwayFactor`/`speedFactor` 映射为 A* 三策略；公交按 route_type 估算发车间隔（地铁 5min/公交 10min/渡轮 20min）与站间耗时；
   - ~~regions.ocbf 未解析~~ 已修复：`map/region_tree.rs` 复用自研 OBF reader 读区域多边形/标签，构建世界→洲→国家层级，下载面板按中文/英文/下载名搜索；
   - ~~偶极磁偏角 ±3°~~ 已修复：抄入 nav-desktop WMM2025 12 阶球谐系数（4×169 表），NOAA 官方测试点（80°N/赤道/南极）误差 <0.05°，北京 -7.49° 逐年西漂；PNG 导出改为优先裁剪应用窗口而非整屏；
10. **三轮重构已消除的剩余差距**（测试 124 → 135）：
    - ~~样式引擎不按条件分支~~ 已修复：`RenderContext` + `nightMode`/`roadStyle`/`appMode` 条件规则，条件命中优先于通用规则，App 每帧同步昼夜/出行方式；
    - ~~公交无班次数据~~ 已修复：`route/gtfs.rs` 解析 GTFS feed（agency/routes/trips/stops/stop_times），`next_departure` 查下一班（支持跨午夜），TransitPlanner 按 150m 匹配站点后优先用真实班次替换发车间隔估算；
    - ~~3D 采样遮挡~~ 已修复：`map/depth.rs` 像素级深度缓冲（重心坐标三角形栅格化 + 近覆盖远），地形每帧写入，`Perspective::depth_latlon` 提供沿视线深度，注记逐字查深度决定遮挡；
    - ~~PNG 仅屏幕快照~~ 已补充：`map/terrain_export.rs` 离屏高程图导出（Hillshade/高程色带，`image` 直接编码 PNG，不依赖窗口），菜单「导出地形高程图 PNG…」；
    - ~~无 CI 门禁~~ 已补齐：`tools/check.py`（编译 + 0 告警 + 135 测试下限），本机实跑 PASS；
12. **四轮手机端体验对齐**（测试 135 → 141）：
    - ~~UI 无整体明暗主题~~ 已修复：`ui/theme.rs` 抄入 OsmAnd 官方色板（日 `#f0f0f0`/夜 `#0D0D0D`、卡片 `#fff`/`#222526`、橙 `#ff8800`、蓝 `#237bff`），6 套配置文件强调色（car 蓝/bicycle 绿/pedestrian 紫等），每帧注入 egui visuals；
    - ~~汉字按钮无官方图标~~ 已修复：`tools/vectordrawable_to_svg.py` 把 34 个 VectorDrawable (`ic_*.xml`) 转 SVG，`ui/icons.rs` 用 resvg 渲染 + egui 纹理缓存，HUD 全部替换官方图标；
    - ~~右侧竖排≠手机版四角~~ 已修复：`ui.hudLayout` 设置（默认 `phone`）四角布局（左上配置/搜索/罗盘、左下菜单/导航、右下定位/3D/缩放），`desktop` 回退旧竖排；
    - ~~弹出菜单≠抽屉~~ 已修复：手机布局下主菜单从左侧 280dp 滑入，顶部配置文件切换行（汽车/自行车/步行/卡车/船/公交），带强调色；
    - ~~模态窗口≠Bottom Sheet~~ 已修复：`ui/sheet.rs` 三态（折叠 8%/半屏 45%/全屏 92%）+ 把手循环，搜索结果卡改为底部吸附；
    - ~~无返回栈/长按~~ 已修复：Esc 分层拦截（对话框→仪表板→抽屉→搜索→右键菜单→结果卡），长按 >500ms 弹上下文菜单；
    - ~~无 Dashboard/快捷操作~~ 已修复：`ui/dashboard.rs` 8 张卡片网格（带官方图标+统计），主菜单「仪表板」入口 + 快捷操作行（导航/收藏/测量/定位）；
13. **UI 已从 egui 全量迁移到 Slint 1.19**（另一台机器完成骨架，本机继续推进）：
    - `src/main.rs` 桌面入口改用 `FerrisNavWindow`（`ui/main.slint`），`src/ui/*` 的 egui UI 层已删除，核心库 `src/lib.rs` 与全部业务模块不变；
    - `core/offscreen_map.rs` 抽出 `render_to_image` / `render_to_rgba`，Slint 的 `map-frame` 直接消费真实离屏地图帧（不再是纯色+红点占位）；昼夜按钮触发重渲染；
    - `ui/main.slint` 用 `@image-url` 加载 9 个 OsmAnd 官方 SVG 图标替换 emoji/ASCII；
    - 交互按手机版重建：左侧抽屉（`animate x` 200ms 滑入 + 配置文件切换）、Bottom Sheet 三态（56/360/736px，`animate height/y` 220ms）、Dashboard 8 卡网格、四角 HUD；
    - 测试 141 → 152，0 告警；`.github/workflows/ci.yml` 跨平台 CI 已接入；
14. **Slint 版业务与体验回填**：抽屉/Bottom Sheet/Dashboard 的导航、收藏、轨迹、设置已接回真实业务——Bottom Sheet 五页签可点选/删除收藏、载入 GPX 轨迹、二级设置写回 `settings.properties`；导航从地图中心用本地 OBF 路网 A* 规划到选中收藏并把折线喂给离屏渲染；长按地图中心弹六向 QuickActions 轮盘。实时定位已接入：设置页第五类可选自动探测/模拟/TCP/GPX 回放，200ms 定时器非阻塞消费 NMEA，地图红点、HUD 状态与跟随开关使用真实坐标（无定位时回退视野中心）。本地搜索复用 OBF POI/地址/公交索引缓存，关键词少于 8 条结果时异步用 Photon 补齐，行点击定位、「规划」按钮直接把结果作为 A* 目的地，起点优先取有效定位。设置页新增「图层」（内置瓦片源切换、自定义 XYZ、缓存清理）与「下载」（OsmAnd 索引 + 断点续传/解压），均走后台线程非阻塞轮询。瓦片图层合成、`<apply_if>` / GTFS 开关、OBF 矢量接线均已接入 Slint 地图帧；153 个库测试 + 4 个 bin 测试 + CI 门禁。
15. **Slint 双形态界面复刻（2026-12-09）**：先按要求移除全部 UI（`ui/main.slint` + `build.rs` 删除，`src/main.rs` 收敛为 CLI-only 诊断入口），随后改为重新引入 Slint 并逐控件抄写 `E:\Osmand` 的界面：桌面端按 `nav-desktop` 的 Java 源文件抽取全部可见控件与文案（2145 项，覆盖主菜单 13 段 / 14 个浮层 / 20+ 对话框），手机端解析 OsmAnd Android 的 1070 个 layout + 15 个 menu（`<include>` 递归展开、`@string` 解析为简体中文），生成 `ui/desktop.slint` 与 `ui/mobile.slint` 两份独立 UI（`ferrisnav-ui-desktop` / `ferrisnav-ui-mobile`）；所有控件统一经 `control-activated` 回调分派到收藏 / 历史 / 图层 / 昼夜 / 搜索等核心库能力，启动时用 `render_to_rgba` 渲染离屏地图帧；生成器 `tools/gen_ui_from_osmand.py` 可重复执行。逐屏像素布局与 Java 运行时动态文案尚未移植，两份 UI 待二选一。

## 构建

```
cargo build
cargo test
```

### 移动端入口（Android / iOS）

`src/mobile.rs` 提供无 GUI、无平台 TTS 的 C ABI 状态机（`mobile/mobile.h`）：`fnav_init` / `fnav_load_obf` / `fnav_plan` / `fnav_tick` / `fnav_state_json` / `fnav_poll_voice` / `fnav_free`。所有 `fnav_*` 返回的字符串必须由宿主调用 `fnav_free` 释放。播报不直接发声，而是进入文本队列，由宿主系统 TTS 播放。核心业务（OBF 索引、A*、Navigator、播报文案）与桌面端完全共用。

Android（cargo-ndk）：

```
cargo install cargo-ndk
rustup target add aarch64-linux-android armv7-linux-androideabi
cargo ndk -t arm64-v8a -o mobile/android/jniLibs build --release
```

`mobile/android-jni.c` 是 JNI 桥接示例（Java 类 `com.ferrisnav.MobileEngine`，方法签名见文件），与 `libferrisnav.so` 一起打包到 `jniLibs/<abi>/`。

iOS（Xcode）：

```
rustup target add aarch64-apple-ios
cargo build --release --target aarch64-apple-ios
```

把 `target/aarch64-apple-ios/release/libferrisnav.a` 加入 Xcode 工程，在 Bridging Header 中 `#include "mobile/mobile.h"` 即可从 Swift 调用；用 0.2 秒定时器喂 `fnav_tick` 并读 `fnav_state_json` / `fnav_poll_voice`。

当前环境未安装 Android NDK / iOS SDK，目标平台产物未做真机编译；C ABI 层已在本机 `cargo test` 下通过 6 个单元测试。
