# FerrisNav 今日工作进度（2026-12-06）

> 目标：用 Rust 重构导航应用，功能与 OsmAnd 对齐，PC 端体验向 OsmAnd 手机版靠近。
> 今日提交 49 个，测试 51 → 141，编译告警 51 → 0。所有提交已推送至 `git@github.com:a-long-long/FerrisNav.git`。

## 阶段一：OBF 索引补全 + 移动端骨架（起点 → `dde961e`）

- GPX 轨迹精确插值回放定位
- OBF 地址索引 / 公交索引 / nameIndex 后缀词典
- 路网与 POI 空间索引优化
- 跨 OBF 分块公交线 `incompleteRoutes`
- Android JNI / iOS staticlib C ABI 薄封装（`mobile/mobile.h`、`mobile/android-jni.c`）
- 测试 51 通过

## 阶段二：交互功能补齐（`be4d682` → `a543526`）

- 自定义 XYZ 在线瓦片源 + 瓦片/地形缓存清理
- 昼夜模式应用到地图渲染
- POI 类别快搜按钮接线
- 收藏添加对话框真正保存 + 收藏分组创建
- 距离/面积测量工具
- 搜索历史（类别栏最近 8 项）
- OSRM 在线路由兜底（后台请求 + 过期结果过滤）
- 导航自动缩放（按速度 4 档）
- 途经点规划（PickVia / ClearVias / ViaDialog）
- 测试 83 通过

## 阶段三：3D 地形 + MBTiles（`34aec73` → `2ff03c9`）

- 针孔透视相机（`map/perspective.rs`）：俯仰角 10–85°、高程夸张 0.1–5×、逆投影拾取
- 按瓦片切 16×16 高程网格 + `egui::Mesh` 透视纹理映射
- 路线/GPX/POI/收藏/定位/OBF 矢量统一透视投影贴合地形
- Shift+拖动调俯仰角
- MBTiles 只读 SQLite（`map/mbtiles.rs`）：metadata/tiles 表、TMS/XYZ 行号、注册为普通瓦片源、设置面板路径输入
- 测试 92 通过，红色 PNG 测试库 GUI 冒烟验证

## 阶段四：对照 nav-desktop 全面重构第一轮（`8dfb1d3` → `23b1f1f`）

资源落位：26 套官方 render.xml、5107 个 SVG 图标、regions.ocbf、routing.xml。

- GPS 定位源：UDP/串口/Windows 系统定位 + 自动探测
- 导航闭环：偏航自动重规划 + 三方案路线 + 避让点
- 地图渲染：render.xml 样式引擎 + 地图文字注记 + 官方 SVG POI 图标
- 搜索与路线：Photon 正反向地理编码、沿路线 POI、公交 Dijkstra 规划
- 数据与交互：地图标记、停车点、按坐标定位、复制坐标、PNG 导出
- 下载器：get_indexes.php 索引 + Range 断点续传 + zip 解压 + 安装记录
- 核心：NOAA 日出日落、磁偏角、README 同步
- 测试 112 通过

## 阶段五：告警清零 + 第二轮重构（`d373cc8` → `b227845`）

- 51 个编译告警全部清零（`cargo fix` 36 处 + 手工 15 处）
- `<apply>` 属性展开延迟到 `End(case)`，官方 `poi_types.xml` 1218 条映射接入 5106 个 SVG
- UTM / CGCS2000 高斯 3°/6° 投影（Krüger 级数约 1m 精度）
- 地图右键上下文菜单 7 项操作 + POI 要素信息卡
- 3D Ctrl+拖动旋转（yaw 投影/逆投影对称）、Gouraud 顶点光照、注记贴地+深度遮挡
- routing.xml 13 profile / 32 参数驱动 A* 策略；公交按 route_type 估算班次
- `regions.ocbf` 区域树解析接入下载面板
- WMM2025 12 阶球谐磁偏角（NOAA 测试点误差 <0.05°）+ 窗口裁剪 PNG 导出
- 样式 nightMode/roadStyle/appMode 条件分支 + GTFS 静态时刻表 + 像素级深度缓冲 + 离屏地形图导出
- `tools/check.py` CI 门禁（编译 + 0 告警 + 135 测试下限）
- 测试 135 通过，0 告警

## 阶段六：PC 端体验向 OsmAnd 手机版对齐（`2193d0f` → `83705e9`）

从 OsmAnd Android 官方源码逐维度对比后，确认最大差距是「形态与交互」而非功能。

- `ui/theme.rs`：抄入 OsmAnd 官方日夜色板 + 6 套配置文件强调色，每帧注入 egui visuals
- `tools/vectordrawable_to_svg.py`：34 个官方 VectorDrawable (`ic_*.xml`) → SVG
- `ui/icons.rs`：resvg 渲染 + egui 纹理缓存，HUD 全部替换为官方图标
- 四角 HUD 布局（`ui.hudLayout`，默认 `phone`，`desktop` 可回退）
- 左侧抽屉主菜单（280dp）+ 顶部 6 个配置文件切换
- 卡片式 Bottom Sheet 三态（8%/45%/92%）+ 把手循环
- Esc 分层返回栈（对话框→仪表板→抽屉→搜索→右键菜单→结果卡）
- 长按 500ms 弹地图上下文菜单
- `ui/dashboard.rs` 8 张卡片网格（官方图标 + 统计）+ 菜单快捷操作行
- 测试 141 通过，0 告警，GUI 冒烟正常

## 最终状态

| 项目 | 数值 |
|---|---|
| 今日提交 | 49 |
| 测试 | 141 passed / 0 failed |
| 编译告警 | 0 |
| CI 门禁 | `python tools/check.py` PASS |
| 远端 | `origin/main` == `HEAD` (`83705e9`) |
| 工作区 | 干净 |

## 仍存差距（README 第 13 条）— 已全部清零（2026-12-07）

- ~~设置页仍是单模态多折叠组~~ → `ui/settings.rs` 8 类子页导航（`07007e9`）
- ~~QuickActions 是菜单行~~ → `ui/quickactions.rs` 长按轮盘 6 按钮（`e27a806`）
- ~~样式引擎 `<apply_if>` 条件表达式~~ → `map/apply_if.rs` Eq/Greater/Less/Has/NightMode（`8c00834`）
- ~~GTFS 静态时刻表~~ → 补全 calendar/calendar_dates/transfers.txt（`c4714ba`）
- ~~窗口地图 PNG 导出仍是屏幕快照~~ → `core/offscreen_map.rs` 离屏矢量渲染（`a78e504`）
- ~~141 个 Rust 测试 + 轻量门禁~~ → `.github/workflows/ci.yml` 跨平台矩阵（`ffb5610`）

测试：141 → 169 passed / 0 failed。

## 未来路径（评估留档，非当前任务）

### ① walkers TileSource 抽象：在线瓦片兜底

现状：地图层是 OBF 矢量直画（`ui/panels.rs::map_canvas`），无在线能力。
观察 [walkers](https://crates.io/crates/walkers)（egui Leaflet 等价物）的 `TileSource` trait 模式：
- `trait TileSource { fn tile(&self, x: u32, y: u32, z: u8) -> Result<Bytes>; }`
- 离线实现 `PMTilesSource` / `MBTilesSource`
- 在线实现 `OpenStreetMapSource` / `CustomTileServerSource`

借鉴价值（不引入 walkers 依赖）：
- 抽一个 `map/tilesource.rs` trait，将来"OBF 无路网时自动回落在线瓦片"走这个接口
- 已有的 [MBTiles 接入](Cargo.toml) 正好是离线 tilesource 实现
- 与现有 OBF 矢量渲染共存：矢量优先，瓦片兜底

触发条件：OBF 缺失 + 用户开启"在线地图兜底"开关。

### ② Vello：离屏地图渲染升级路径

现状：[core/offscreen_map.rs](src/core/offscreen_map.rs) 手写 Bresenham + scanline 光栅化，矢量密集时慢、抗锯齿差。

观察 [Vello](https://github.com/linebender/vello)（当前 v0.12.0）：
- **GPU 后端**：wgpu + compute shader，MSAA16 抗锯齿
- **CPU 后端**：[vello_cpu](https://crates.io/crates/vello_cpu)（alpha）专为无 GPU 设备设计，SIMD 加速
- 输入：`vello::Scene`（fill/stroke/layer，PostScript 风格）
- 输出：渲染到 wgpu Texture → 转 `image::RgbaImage`

**升级架构**（双后端并行）：

```
OffscreenMapInput (不变)
    ↓
Scene 构造层（新增，把 OBF 矢量 / 路线 / GPS 点 转 Scene）
    ↓
┌────────────────────┬─────────────────────┐
│ vello::Renderer   │ vello_cpu::Renderer  │
│ (桌面，wgpu)      │ (车载 ARM，纯 CPU)   │
│ MSAA16 抗锯齿     │ spatial 抗锯齿       │
└────────────────────┴─────────────────────┘
    ↓
image::RgbaImage → PNG 文件
```

**触发条件**（任一）：
1. 离屏导出 4096×4096 时手写光栅 > 1 秒
2. 1024×1024 输出道路边缘锯齿肉眼可见
3. 要在导出图里画中文路名（手写不支持文字）
4. 要做"导出 PDF 矢量图"（Vello Scene 可序列化）

**升级工作量预估**：
- OBF 矢量 → Scene 转换层：1 天
- 接入 vello::Renderer（桌面）：0.5 天
- 接入 vello_cpu::Renderer（车载）：0.5 天
- 双后端 cfg feature 切换：0.5 天
- 测试 + 性能对比：0.5 天
- **总计约 3 天**

**分阶段路径**：
- 短期（本周）：保持手写光栅，1024×1024 够用
- 中期（遇到瓶颈）：先引入 `vello_cpu`（无 GPU 依赖），抽出 Scene 构造层
- 长期：桌面再加 `vello` GPU 后端做性能优化

**当前不升级的理由**：手写光栅 < 100ms 够用 + 引入 vello/vello_cpu 会让二进制 +10MB、依赖 +5-10 个 crate。

### ③ Xilem / Slint：仅当遇到 egui 天花板时再评估

#### Xilem

已评估留档：[Xilem](https://github.com/linebender/xilem) 是 experimental，MSRV 1.96，生态薄；当前 egui 已打磨到 OsmAnd 级别，重写 ROI 为负。

#### Slint 复刻 OsmAnd 界面效果评估（2026-12-07）

**结论：UI 外壳能复刻且天生对味；地图画布 Slint 帮不上忙。不值得现在换。**

逐组件对比：

| OsmAnd 界面元素 | 当前 egui 实现 | Slint 可行性 |
|---|---|---|
| 圆角卡片 + 阴影 | 已做（egui Frame） | ✅ 原生内置：border-radius + box-shadow + blur 是 .slint 一等公民 |
| Bottom Sheet 三态吸附 | 已做（手写拖动） | ⚠️ Flickable 能做，三态吸附状态机要自己写 |
| 左侧抽屉 280dp | 已做 | ✅ `states` + 滑动动画一行声明 |
| 四角 HUD 图标按钮 | 已做（resvg + 官方 SVG） | ✅ Slint 原生支持 SVG |
| Dashboard 8 卡网格 | 已做 | ✅ GridLayout + Flickable |
| 长按轮盘 | 已做（painter 画圆） | ⚠️ 要用 rendering 回调自己画，约 150 行 |
| **地图画布（OBF 矢量直画）** | 自己画 OBF（1000+ 行） | ❌ Slint 没有地图 widget，还是把渲染帧当 texture 喂进去 |
| 平滑过渡动画 | egui 基本没有 | ✅ Slint `animate` 曲线声明式，缩放/旋转过渡更顺 |

**关键判断**：
- Slint 的设计目标就是车载 HMI（官方示例：电动车仪表盘、充电桩界面），OsmAnd 那种深色底图 + 大卡片 + 手势的气质正是它的菜
- 但 OsmAnd 90% 的视觉重量在地图上——OBF 矢量实时渲染这部分两边都一样要自己写，Slint 只是"贴一张图"
- 迁移成本：UI 层 ~3000-4000 行 egui 翻成 .slint + Rust glue 约 2-3 天，功能不会变多，只是"看起来更顺"

**真要换 Slint 的唯一时机**：将来上 ARM 车载板子（无 GPU），Slint 软件渲染器是纯 Rust 依赖最轻的方案——那时把 UI 层整体迁过去，地图渲染层不动。

---

## 2026-12-07 续篇：Slint 迁移后的功能回填

> 背景：另一台机器在远端把 UI 从 egui 全量迁移到 Slint 1.19（`9fcb0b0`），本机快进合并后继续推进。
> 迁移初态是骨架：地图帧是纯色+红点（`let _ = input` 丢弃真实渲染输入），按钮多为「待接入」占位，
> egui 版已实现的抽屉/Bottom Sheet/Dashboard 全部丢失。本轮回填最大的三处缺口。

### 1. 真实离屏地图渲染接入（`8e805d4`）

- `core/offscreen_map.rs`：把 `render_to_png` 的渲染核心抽成 `render_to_image`，
  新增 `render_to_rgba` 直接返回 RGBA 字节，Slint `SharedPixelBuffer` 零 PNG 往返消费。
- `main.rs::render_map_frame`：从纯色+红点占位改为调用真实管线，输入当前视野 / 缩放 / 中心 GPS / 昼夜。
- `ui/main.slint`：加 `night` 属性与昼夜按钮，切换时重渲染地图帧。
- 顺手清掉迁移遗留告警：`offscreen_map.rs` 未用导入、`gtfs.rs` 未用变量、`Cargo.toml` 未用 tokio/futures。
- 测试 151 → 152（`renders_rgba_for_gui`），0 告警。

### 2. 官方 SVG 图标替换 emoji（`cb1887c`）

- 用 Slint `@image-url("../res/icons/ui/ic_*.svg")` 加载 9 个 OsmAnd 官方图标，
  替换菜单/定位/导航/缩放/搜索/路线卡的 ☰🎯🧭🔍 emoji 与 +/- 文本。
- `colorize` 按日夜主题着色，保持 OsmAnd 色板一致。

### 3. 抽屉 / Bottom Sheet / Dashboard 重建（`b4fa1e5`）

- 左侧抽屉 300px：`animate x` 200ms 滑入，配置文件切换行（汽车/自行车/步行/公交），
  8 项菜单带官方图标。
- Bottom Sheet 三态：56px（折叠）/ 360px（半屏）/ 736px（全屏），把手点击循环，
  `animate height/y` 220ms ease-out——比 egui 手写更贴近手机版手感。
- Dashboard 8 卡网格（GridLayout），独立覆盖层 + 关闭按钮。
- 新增 `vehicle-changed` / `dashboard-pressed` 回调，Rust 侧写回 hint。

### 验证

| 项目 | 结果 |
|---|---|
| `cargo test --lib` | 152 passed / 0 failed |
| `cargo check` | 0 warning |
| GUI 冒烟 | 进程存活（Slint 窗口正常渲染） |
| 远端 | `origin/main` == `b4fa1e5` |
| 工作区 | 干净 |

### 4. 业务回填与 QuickActions 轮盘（本轮）

- `ui/main.slint`：Bottom Sheet 改为四页签（路线/收藏/轨迹/设置）。收藏行点选为目的地、右侧 × 删除；
  GPX 行点选载入地图；设置页做二级导航（配置文件/单位制/地图/语音）并可返回。
- `src/main.rs`：新增 `AppState`（收藏/设置/轨迹/路线/路网图/测量点），`refresh_business_text`
  把业务数据同步成 Slint 字符串模型；收藏与标记写入 OsmAnd GPX，设置写入 `settings.properties`。
- 导航按钮不再只写 hint：从地图中心用本地 OBF 路网 A* 规划到选中收藏点，路线折线经
  `render_map_frame` 喂给离屏渲染；无路网时给出明确提示。GPX 轨迹载入后显示点数/里程/爬升并绘制轨迹线。
- 长按地图中心 550ms 弹六向 QuickActions 轮盘（导航/收藏/测量/定位/标记/昼夜），
  形态对齐 egui 版 `ui/quickactions.rs`；测量工具按两次中心点计算距离并画折线。
- 顺手清掉远端 GTFS 测试里的未用变量告警，让 `tools/check.py` 门禁恢复 PASS。

### 验证

| 项目 | 结果 |
|---|---|
| `cargo check --message-format short` | 0 error / 0 warning |
| `python tools/check.py` | PASS（152 passed / 0 failed，0 告警） |
| GUI 冒烟 | 进程存活 8s，窗口正常渲染 |
| 远端 | 本轮提交推送至 `origin/main` |

### 5. 实时定位与本地搜索（本轮）

- `ui/main.slint`：设置页新增第五类「定位」，可选自动探测（UDP 10110 / 串口 / Windows 系统定位）、
  模拟定位、TCP 主机端口、GPX 轨迹回放、停止与跟随开关；顶部新增定位状态条。
- Bottom Sheet 增为五页签，`搜索` 页展示本地结果；顶部搜索栏换成 `TextInput`，回车或点「搜索」触发。
- `src/main.rs`：200ms Slint Timer → `poll_gps()` 非阻塞 `try_drain()` NMEA 行，
  `GpsInfo` 驱动地图红点（替代“视野中心即定位点”）、HUD 坐标/速度/卫星数；
  定位按钮与快捷轮盘的「定位」把视野移到真实坐标。
- `ensure_search_indexes()` 首次搜索时加载并缓存 OBF POI/地址/公交索引；`run_search()` 合并三类结果，
  结果行点击后定位地图中心。路网图和索引都按需加载，不拖慢启动。
- 新增 bin 测试 `simulated_gps_stream_produces_valid_fix`，验证模拟源后台 NMEA 能解出有效坐标与速度。

### 验证

| 项目 | 结果 |
|---|---|
| `python tools/check.py` | PASS（152 passed / 0 failed，0 告警） |
| `cargo test --bin ferrisnav` | 1 passed / 0 failed |
| GUI 冒烟 | 进程存活 8s，窗口正常渲染 |
| 远端 | 本轮提交推送至 `origin/main` |

### 6. 搜索规划、在线兜底与图层下载（本轮）

- 搜索结果行新增「规划」按钮：`src/main.rs` 的 `route_target` 让任意 POI/地址/公交/在线结果直接作为
  A* 目的地；起点优先用有效 GPS 坐标，否则回退地图中心。`plan_route()` 不再限定收藏点。
- `run_search()` 在本地结果不足 8 条时异步调用 Photon 在线地理编码；`poll_online_search()` 由
  200ms 定时器非阻塞取回并合并结果，搜索页可一键开关在线补齐。
- 设置页新增第六类「图层」：内置 6 个 XYZ 源列表、自定义 XYZ 模板校验、瓦片/地形缓存清理，
  写入 `tile.source` / `tile.custom.*`。
- 设置页新增第七类「下载」：后台拉取 `get_indexes.php`，只显示 map 类型并支持下载入队；
  `poll_downloads()` 非阻塞回显进度/完成/失败，复用 `DownloadManager` 的断点续传与 zip 解压。

### 验证

| 项目 | 结果 |
|---|---|
| `python tools/check.py` | PASS（152 passed / 0 failed，0 告警） |
| `cargo test --bin ferrisnav` | 1 passed / 0 failed |
| GUI 冒烟 | 进程存活 8s，窗口正常渲染 |
| 远端 | 本轮提交推送至 `origin/main` |

### 7. 瓦片合成、样式条件 / GTFS 暴露与 GPS 自动回退（本轮）

- `core/offscreen_map.rs` 新增 `TileFragment`：离屏帧在 OBF/路线/GPS 之前按 `Proj` 投影解码并叠加当前视野
  5×5 缓存瓦片，夜间统一压暗；UI 线程只读缓存，缺失瓦片交给 4 线程 `Downloader`，`done_count` 变化时
  200ms 定时器自动重绘。新增合成单测用红色 PNG 验证瓦片真实覆盖到画布中心。
- `map/style_engine.rs` 让 `RenderContext` 携带 apply_if 开关与 OBF 编码规则还原的对象标签；修正
  `<apply_if tag="...">` 影子规则误把条件标签覆盖主标签的缺陷，tag/equals/greater/less 条件现在能命中，
  关闭开关则整体剔除影子规则。离屏 OBF 绘制同步消费 `RenderStyle`/`RenderContext`。
- Slint 地图设置页新增「条件样式 `<apply_if>`」「GTFS 公交时刻表」「GTFS 数据源」入口：
  支持 zip/解压目录载入、状态回显；配置文件切到「公交」后 `plan_route()` 走 OBF 公交索引 +
  `plan_with_gtfs()`，按真实日历/下一班时间估算候车，未配置 GTFS 时回退固定间隔。
- 启动时自动执行 `auto_locate()`（UDP 10110 → Linux 串口 → Windows 系统定位）；若 6 秒内没有
  有效 NMEA fix，则自动切换到模拟定位源，不再停在“等待定位”。用户手动选源会取消自动回退。

### 验证

| 项目 | 结果 |
|---|---|
| `RUSTC_WRAPPER= python tools/check.py` | PASS（153 passed / 0 failed，0 告警） |
| `RUSTC_WRAPPER= cargo test --bin ferrisnav` | 2 passed / 0 failed |
| `RUSTC_WRAPPER= cargo build` | 成功；仅 Cargo 已知 `ferrisnav.pdb` 文件名冲突提示 |
| GUI 冒烟 | 进程存活 8s（`ALIVE=True`） |
| 远端 | 本轮提交推送至 `origin/main` |

### 8. Slint 地图帧 OBF 矢量接线（本轮）

- `src/main.rs`：`AppState` 新增 `obf_file` 与按 `(map index, zoom level)` 缓存的 `map_objects`；首次渲染按需打开本地 OBF，后续帧复用句柄。
- `select_map_root()` 按 tile zoom 命中 OBF mapIndex level（未命中取最近层）；`visible_map_objects()` 用 31 级坐标算视野包围盒，只把相交对象交给离屏渲染，避免整幅 OBF 每帧重画。
- `render_map_frame()` 不再固定传 `obf_file: None` / `obf_objects: &[]`：道路、多边形与 POI 几何现在进入 Slint 地图帧，与瓦片底图、路线、GPS、昼夜共用同一离屏管线；无 OBF 时行为不变。
- bin 测试新增 `slint_map_frame_selects_obf_zoom_level` 与 `slint_map_frame_clips_obf_objects_to_viewport`，无需真实 OBF 文件即可回归选层与裁剪。

#### 验证

| 项目 | 结果 |
|---|---|
| `RUSTC_WRAPPER= cargo check --message-format short` | 0 error / 0 warning |
| `RUSTC_WRAPPER= python tools/check.py` | PASS（153 passed / 0 failed，0 告警） |
| `RUSTC_WRAPPER= cargo test --bin ferrisnav` | 4 passed / 0 failed（新增 2 项） |
| `RUSTC_WRAPPER= cargo build` | 成功；仅已知 `ferrisnav.pdb` 文件名冲突提示 |
| GUI 冒烟 | 进程存活 10s，无异常输出 |
| 工作区 | 本轮改动未提交 |

### 9. 官方 OBF 样本渲染基线（本轮）

- 使用本机 OsmAnd 官方数据目录 `F:\net.osmand.plus\files`，选中 `Macao_asia.obf`（14 MB，v2）。
- `probe-obf`：1 个 mapIndex / 924 条规则 / 4 个 zoom root；zoom 15..22 root 读出 47,905 对象，中文、葡文名称与编码规则完整。
- `src/main.rs` 新增 `probe-frame` 子命令：用 Slint 帧同源的离屏管线渲染指定视野，输出选层、对象数、绘制像素数与 PNG。
- 真实样本证据：
  - zoom 15：root (0,0) zoom 15..22，视野内 22,829 对象，`obf_pixels=352221`（480×800），截图中道路网与多边形清晰；
  - zoom 13：root (0,1) zoom 13..14，视野内 11,518 对象，`obf_pixels=228020`，验证跨 zoom level 选层。
- `tools/check.py`：设置 `FERRISNAV_OBF` 后自动运行该回归（可用 `FERRISNAV_OBF_LAT` / `FERRISNAV_OBF_LON` / `FERRISNAV_OBF_ZOOM` 改样本中心），断言 `visible > 0` 且 `obf_pixels >= 1000`；未设置则跳过，不阻断普通 CI。

#### 验证

| 项目 | 结果 |
|---|---|
| `RUSTC_WRAPPER= cargo check --message-format short` | 0 error / 0 warning |
| `FERRISNAV_OBF=F:/net.osmand.plus/files/Macao_asia.obf RUSTC_WRAPPER= python tools/check.py` | PASS；153 库测试 + OBF 帧回归（visible=22829 / obf_pixels=352221） |
| `RUSTC_WRAPPER= cargo build` | 成功；仅已知 `ferrisnav.pdb` 文件名冲突提示 |
| 截图 | 手工验证截图已清理；门禁输出改为 `target/check-obf-frame.png`（`target/` 已忽略） |
| 工作区 | 本轮改动未提交 |

### 10. P0 #2 第一步：资源清单与状态机（本轮）

- 新增 `src/data/resources.rs`：定义 17 类官方资源、7 态状态机，以及 `ResourceRecord` / `ResourceManifest` / `ResourceManager`。
- 清单以 `resources.json` 持久化在资源根目录；JSON 写入走临时文件 + 改名，避免半写。
- CRC32 自实现（`checksum_file()` / `checksum_bytes()`，无新依赖）；`verify_file()` 按大小 + 校验和双重验证，官方索引无校验和时退化为大小校验。
- `install_downloaded()` 先校验临时文件再安装；重复安装幂等，校验失败标 `Corrupt` 且不落盘。`remove()` 只删注册记录指向的文件，状态保留 `Removed`。
- `scan_installed()` 扫描根目录与 `srtm` / `roads` / `nautical`，按 OsmAnd 命名约定分类并补登记；`available_from_download_items()` 把 `get_indexes.php` 项转成 `Available` 记录且不覆盖已安装记录的校验信息。
- 本轮不改 Slint UI，下载线程尚未接入 `ResourceManager`。

#### 验证

| 项目 | 结果 |
|---|---|
| `RUSTC_WRAPPER= cargo test --lib data::resources` | 7 passed / 0 failed |
| `FERRISNAV_OBF=F:/net.osmand.plus/files/Macao_asia.obf RUSTC_WRAPPER= python tools/check.py` | PASS；160 库测试 + OBF 帧回归（visible=22829 / obf_pixels=352221） |
| 工作区 | 本轮改动未提交 |

### 11. P0 #2 第二步：下载事件接线 + 最小随包清单（本轮）

- `AppState` 持有 `ResourceManager`：索引加载 → `upsert_available_items()`；入队 → `mark_downloading()`；Done → `adopt_installed()`（含 `.zip` 解压后的 `.obf`，校验失败标 `Corrupt`）；Failed → `mark_corrupt()`。
- `ResourceRecord` 新增 `origin`（bundled/download/local），`ResourceManager` 增加 `bundle_dir`：随包文件从 `res/` 解析路径，卸载只删下载/本地资源，不误删随包文件。
- 最小随包清单：8 个必需/官方文件（`regions.ocbf`、`default.render.xml`、`rendering_types.xml`、`routing.xml`、`poi_types.xml`、2 个字体、世界底图）+ 2 个资源集合（5107 个 SVG 图标、34 个 UI 图标），启动时登记并在下载页状态栏显示汇总。
- 世界底图 `res/world/World_basemap.obf` 当前仓库缺失，状态栏会显示“缺失必需 1 项”；许可/署名页仍待做。

#### 验证

| 项目 | 结果 |
|---|---|
| `RUSTC_WRAPPER= cargo test --lib data::resources` | 10 passed / 0 failed |
| `FERRISNAV_OBF=F:/net.osmand.plus/files/Macao_asia.obf RUSTC_WRAPPER= python tools/check.py` | PASS；163 库测试 + OBF 帧回归（visible=22829 / obf_pixels=352221） |
| `RUSTC_WRAPPER= cargo test --bin ferrisnav` | 4 passed / 0 failed |
| GUI 冒烟 | 进程存活 13s，无异常输出 |
| 工作区 | 本轮改动未提交 |

### 12. P0 #2 收尾：世界底图暂存 + 许可署名页（本轮）

- 新增 `tools/stage_world_basemap.py`：把官方 `World_basemap.obf` 原子复制到 `res/world/`，支持 `--source` / `--dest` / `--force` / `--check-only`，输出 SHA-256。
- `.gitignore` 忽略 `res/world/World_basemap.obf`（约 490 MB），不入库；已从 `F:\net.osmand.plus\files\World_basemap.obf` 实际暂存，SHA-256 `054c477ad4c3b2a770b6d60955c12c9b9ff2fd8b80db7567f4830bf15e6bb1de`。
- 新增 `res/ATTRIBUTION.md`：汇总 OSM ODbL、OsmAnd GPLv3、默认样式贡献者、OpenSVGMap Icons / Icons8 / Flaticon 图标、Apache 2.0 字体等许可与署名，并纳入最小随包清单。
- `ui/main.slint` 设置页新增第 8 页「许可署名」；`src/main.rs` 启动时读取 `res/ATTRIBUTION.md` 并注入 UI。

#### 验证

| 项目 | 结果 |
|---|---|
| `python tools/stage_world_basemap.py --source README.md --dest target/stage-test/World_basemap.obf --force` | 复制 + SHA-256 输出正常 |
| `python tools/stage_world_basemap.py --force` | 官方世界底图已暂存到 `res/world/World_basemap.obf` |
| `FERRISNAV_OBF=F:/net.osmand.plus/files/Macao_asia.obf RUSTC_WRAPPER= python tools/check.py` | PASS；163 库测试 + OBF 帧回归 |
| GUI 冒烟 | 进程存活 13s，490 MB 世界底图登记未卡住 |
| 工作区 | 本轮改动未提交 |

## 2026-12-09：Slint 双形态界面复刻（nav-desktop + OsmAnd Android）

> 背景：本轮先按要求移除全部 Slint UI（`ui/main.slint` / `build.rs` 一并删除，`src/main.rs` 收敛为 CLI-only），
> 随后改用 Slint 并逐控件抄写 `E:\Osmand` 的界面布局，桌面端与手机端各做一份，最后由用户二选一。
> 本节记录的是「从零加回 Slint」之后的最终形态。

### 1. 架构调整：CLI 与 UI 彻底分离

- `src/main.rs` 保持 CLI-only：只保留 `probe-obf` / `probe-frame` / `probe-route` / `test-astar` /
  `probe-poi` / `probe-tts` / `probe-nav` / `probe-data` / `probe-tiles` / `probe-track` /
  `probe-address` / `probe-transport` / `speak` 等诊断子命令。
- 新增两个独立二进制：`ferrisnav-ui-desktop`（`src/bin/ui_desktop.rs`）与
  `ferrisnav-ui-mobile`（`src/bin/ui_mobile.rs`），共用 `src/bin/ui_shared/mod.rs` 的动作分发。
- `ui/all.slint` 聚合导出两个组件；`build.rs` 只做一次 `slint_build::compile("ui/all.slint")`。
  原因：`slint-build` 多次 `compile()` 会覆盖 `SLINT_INCLUDE_GENERATED`，导致
  `include_modules!()` 只看到最后一个 UI（首次实现时 `DesktopApp` 找不到即由此而来）。
- 旧单窗口 UI `ui/main.slint`（1344 行）删除。

### 2. 桌面端：nav-desktop 逐控件抽取（`ui/desktop.slint`）

- 来源：`E:/Osmand/nav-desktop/src/main/**/*.java`；扫描全部中文字符串字面量并去重，共 2145 项。
- 类型判定：动作类文案 → `Button`（464 个），开关类 → `CheckBox`（52 个），其余 → `Text`；
  顶部保留「我的位置」入口、离屏地图帧 `Image` 与搜索框 `LineEdit`。
- 输出按 Java 源文件分组，保留来源可追溯性（主菜单 13 段、14 个浮层、20+ 对话框的文案均在内）。
- 已知差距：这是「控件目录 + 文案」级移植，尚未还原 `FxShell` 的 14 岛像素布局与每个 Java 回调。

### 3. 手机端：OsmAnd Android 逐控件抽取（`ui/mobile.slint`）

- 来源：`E:/Osmand/OsmAnd/OsmAnd/res`：1070 个 `layout*/*.xml` + 15 个 `menu*/*.xml`；
  官方实测 9318 个元素、5695 个 id、904 个不同 `@string` 名。
- 提取器 `tools/gen_ui_from_osmand.py`：`<include>` 递归展开（栈防环 + 深度上限 6），
  `@string/xxx` 解析为简体中文（`values-zh-rCN` 优先，缺失回退 `values` 英文），
  `tools:text` 仅作设计期兜底；`visibility="gone"` 的控件保留为注释不占位。
- 生成结果 39758 行：437 `Button` / 30 `LineEdit` / 6 `CheckBox` / 1 `ComboBox` / 3 `Slider`，
  控件层级按 XML 父子关系还原；15 个菜单的 30 个 item 单列一段。
- 可重复生成：`python tools/gen_ui_from_osmand.py`（只读 `E:\Osmand`，不写源目录）。

### 4. 控件接线：统一回调 → 核心库

- 所有 `Button` / `CheckBox` 触发 `control-activated(string)`，`src/bin/ui_shared/mod.rs` 按文案分派：
  收藏 → `Favorites::load()`；历史 → `SearchHistory::load()`；图层 → `LayerSet::from_settings().ui_lines()`；
  昼夜 → 写 `Settings.daynight` 并落盘；搜索 → `SearchHistory::record()`；
  路线 / 语音 / 下载 → 指向 `RoadGraph::plan`、`VoiceRouter`、`ResourceManager` 的入口提示。
- 两个 UI 启动时用 `core/offscreen_map::render_to_rgba()` 渲染一张 240×400 离屏地图帧显示。

### 5. 已知差距（下一轮）

- 桌面端未做像素级布局还原；手机端未接 Java 运行时动态文案（`setText`）、`styles.xml` 与 drawable 图标。
- 业务闭环未完成：路线规划缺起终点输入，下载页未接 `ResourceManager` 轮询。
- 两份 UI 并存，等用户二选一后再把保留的那份推进到逐屏行为对齐。

#### 验证

| 项目 | 结果 |
|---|---|
| `RUSTC_WRAPPER= cargo check --bins --message-format short` | 0 error / 0 warning（Slint 生成量大，编译约 9 分钟） |
| `FERRISNAV_OBF=F:/net.osmand.plus/files/Macao_asia.obf RUSTC_WRAPPER= python tools/check.py` | PASS；233 库测试 + OBF 帧回归（visible=22829 / obf_pixels=378670，较上轮 378669 差 1 像素，因依赖锁刷新） |
| `RUSTC_WRAPPER= cargo test --bin ferrisnav` | 11 passed / 0 failed |
| `git diff --check` | 干净（仅 LF→CRLF 提示） |
| 提交 | `3cca2e3` feat(ui): 用 Slint 复刻 nav-desktop 与 OsmAnd Android 两套界面（已推送 origin/main） |

## 2026-12-13：地图加载与渲染算法落地（注记避让 + 逐级化简）

> 背景：检索地图加载/渲染算法论文后，评估并落地两项高 ROI 项；MLT/PMTiles 格式换代与 GPU compute 渲染因与「必须用官方 OBF + 无 GPU 车载端」约束冲突，仅留档不实现。

### 1. 注记避让升级（MapLibre 式 CollisionIndex）

- 重写 `src/map/text.rs`：像素级 `OccupancyBitmap`（1-bit 占据，O(1) 冲突裁决）+ `GridIndex`（48px 网格分桶）+ `CollisionIndex`（位图裁决 + 包围盒邻近查询）。
- `LabelPlacer`：按优先级（道路 10 / 面 20，短名次级）排序，支持 5 个可变锚点（center/above/below/left/right），记住上一帧每个稳定 key 的锚点并优先复用，配合「已放置标签 -1 加权」，缩放/平移不再闪烁。
- 稳定 key 由地理锚点（1e-6 度量化）+ 名称 FNV 派生，跨帧/跨缩放恒定；全局 `OnceLock<Mutex<LabelPlacer>>` 让 `draw_labels` 接口不变即获得跨帧稳定。
- 新增 7 个测试：位图检测、网格邻近、优先级抢占中心、可变锚点同点双标签、跨帧锚点复用、稳定 key、字体测得/绘制。

### 2. 生成器逐级化简（Visvalingam-Whyatt + 拓扑保持）

- 新增 `src/map/simplify.rs`：`visvalingam_whyatt_indices`（有效面积、双向链表、结果保证输入子集）、`build_lod`（子集式多级 LOD）、`lod_is_smooth`（CH/Z 9011 平滑度自检）、`simplify_lineset_topology`（共享节点量化后锁定不删、协同化简）、`simplify_objects`（面积环闭合化简、POI 原样）。
- 新增 CLI `probe-simplify <obf> <zoom> [min_points]`。澳门官方样本 zoom15：原始 283,373 点 → 单对象 125,621（55.7%）/ 拓扑保持 171,511（39.5%）；共享节点 52,474、违背 0；子集 LOD 平滑 true。
- 新增 7 个测试：端点保留、min_points、子集性、LOD 嵌套子集、平滑度、拓扑共享端点、面积环闭合。

### 3. 注记跨瓦片一致性（CrossTileIndex）

- 把 `LabelPlacer` 的裸 `HashMap` 升级为显式 `CrossTileIndex`：记录「稳定要素标识 → 上次锚点 + 最后可见帧」，离开超 `ttl`（60 帧）的条目老化清理，防止长浏览无限增长。
- `feature_key`：名称 + 类型 + 几何指纹（首/中/末点量化 1e-6）派生要素身份——同一要素跨 OBF 分块 / 跨 zoom root 身份一致；同名道路被切多段时指纹不同、各标各的。
- `unique_feature_indices`：相邻分块在边界重复的要素只标一次（`draw_labels` 已接线）。
- 覆盖三种「跨瓦片」场景：相邻分块边界重复、切换 zoom root 身份保持、要素移出/移回视口锚点恢复。
- 新增 5 个测试：跨分块重复同 key、同名异段异 key、去重、移出再移回复用锚点、超 TTL 老化清理。

### 4. OBF writer 骨架 + simplify 接线（mapgen）

- 新增 `src/mapgen/`：`writer.rs` 实现最小可读 OBF writer（OsmAndStructure → MapIndex → MapRoot → MapDataBox → MapDataBlock，编码原语 varint/sint32/sint64/obf_len），几何按 32 单位量化 + zigzag delta 编码，与 `src/map/obf.rs` reader 严格对称；`builder.rs` 的 `MapBuilder` 用 `map::simplify` 逐级泛化生成多 `MapLayer`。
- MapDataBlock 置于 MapIndex 内（field100），box 的 shiftToMapData 用 8 字节占位回填为相对偏移（data_start 抵消，无需绝对偏移）。
- 新增 CLI `probe-obf-write <src.obf> <zoom> <out.obf> [max]`：真实 OBF → 三 zoom 层泛化 → 写出 → 再读回。
- 新增 7 个测试：varint/obf_len 往返、坐标转换往返、最小 OBF 写读回（含名称/类型/坐标）、多 level + 面积、LOD 嵌套子集、短要素保留。

### 验证

| 项目 | 结果 |
|---|---|
| `cargo test --lib` | 257 passed / 0 failed（233 → 257，text/simplify/mapgen 新增） |
| `python tools/check.py` | PASS（257 测试 / 0 告警 / 门禁下限 135） |
| `probe-simplify`（澳门） | 压缩 55.7% / 39.5%，拓扑违背 0 |
| `probe-frame`（澳门，跨瓦片去重） | visible=22829 → unique_features=22822（重复 7） |
| `probe-obf-write`（澳门，写读回合） | 2000 对象 → 三层 LOD 点数 7534/11115/14915 递增，名称/坐标正确读回 |

### 5. 官方 OsmAnd Java reader 打开验证（G0 收口）

- 环境：本机 JDK 22 + nav-desktop 的官方 jar（`OsmAnd-java` / `OsmAnd-shared-jvm` / `gnu-trove-osmand` / `icu4j-49_1_patched` / `OsmAndMapCreatorUtilities`，运行期另需 `xmlpull`、`kxml2`、`commons-logging`）。
- 验证程序 `target/jverify/VerifyObf.java`：`new BinaryMapIndexReader(new RandomAccessFile(f,"r"), f)` → `getVersion()` / `getMapIndexes()` / `MapRoot` 边界 → `buildSearchRequest(root 四边界, root.minZoom, null)` + `searchMapIndex`。
- 结果：`version=2`、1 个 MapIndex、3 个 MapRoot 边界正确；每层读出 2000 个 `BinaryMapDataObject`（共 6000），首个面对象点数 7/23/63 随 LOD 递增，`getName()` = “珠江口”，`getTypes()` 有 id，`getPoint31XTile/YTile` 坐标正常。
- 修掉两处官方语义偏差（均新增回归单测）：
  1. `MapDataBox` 必须显式写 field1..4 四边界 delta（官方 `MapTree` 边界默认 0、不继承父级）；此前 `trees` 能读出但被查询框全部跳过，表现为 `objects=0`、`readSubtrees=0`。
  2. 主类型写 `MapData.TYPES = field7`（field6 是 `additionalTypes`），否则官方 `getTypes()` 恒空。
- 名称：官方 `getName()` 依赖 `nameEncodingType`（tag == "name" 的规则 id），`probe-obf-write` 现已从源 `MapIndexInfo.rules` 复制整张规则表；不复制时 official 只得到空名称（stags 无规则映射）。
- 仍未做：每层单 tree/单 block（无空间分块递归）、无 POI/address/routing 等索引、规则表由探针复制而非 writer 内建、未跑官方渲染链路（`MapRenderingTypes`）对照。

### 验证（官方 reader）

| 项目 | 结果 |
|---|---|
| `cargo test --lib mapgen` | 9 passed / 0 failed（新增 box 边界、types field7 两个不变量测试） |
| `python tools/check.py` | PASS（259 测试 / 0 告警 / 门禁下限 135） |
| `VerifyObf target/verify.obf`（官方 Java reader） | 打开成功；6000 对象（2000×3 层），名称/类型/坐标/LOD 点数均正确 |
