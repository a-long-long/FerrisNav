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

## 仍存差距（README 第 13 条）

- 设置页仍是单模态多折叠组，非手机版多子页导航
- QuickActions 是菜单行而非长按轮盘
- 样式引擎 `<apply_if>` 条件表达式与 appMode 取值有限
- GTFS 为静态时刻表，无实时车辆位置/延误
- 窗口地图 PNG 导出仍是屏幕快照（地形图已离屏）
- 141 个 Rust 测试 + 轻量门禁，尚无 GitHub Actions 云端 CI
