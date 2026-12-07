# FerrisNav Map Creator 与 OsmAndMapCreator / java-tools / obf-generation 等价矩阵

> 编写基线：OsmAnd 源码 `c22cc36c4e`，本机 `/e/Osmand/OsmAnd` 与 `/e/Osmand/OsmAnd-tools`。
> 目标：把 OsmAndMapCreator、地图生成工具、java-tools、obf-generation 用 Rust 重写成**可独立运行的窗口程序 + CLI**。
> 硬约束：输入/输出使用 OsmAnd 官方地图格式与资源；生成的 OBF 必须能被官方 OsmAnd App 和 FerrisNav 运行时同时读取；Java 工具只作为参考实现与输出对照 oracle。
> 运行时功能见 `PARITY.md`。本文件只管地图生产链。

## 状态与优先级

| 标记 | 含义 |
|---|---|
| 已对齐 | Rust 生成器可独立产出官方兼容结果 |
| 部分 | 有读取/解析基础，但没有生成能力 |
| 缺失 | 当前没有可用实现 |
| 不在范围 | 明确不重写 |

| 优先级 | 含义 |
|---|---|
| P0 | 阻断官方 OBF 生成，必须先做 |
| P1 | 核心索引，首版生成器必须有 |
| P2 | 扩展索引与体验增强 |
| P3 | 长尾/高级 |

## 目标架构（建议）

这些路径是规划中的模块，尚未创建：

```text
ferrisnav-obf/           # 官方 OBF schema / reader / writer / 版本兼容
ferrisnav-mapgen-core/   # 索引构建核心，无 UI 依赖
ferrisnav-mapgen-cli/    # 批处理/CI 命令行入口
ferrisnav-mapgen-ui/     # 独立 Slint 窗口程序
ferrisnav-mapgen-test/   # 官方 Java 工具输出对照 oracle
```

运行时只依赖 `ferrisnav-obf` 的 reader；生成器依赖 writer 与 builders。两端共享 schema、版本定义和兼容测试。

## 输入与输出契约

| 契约 | 内容 |
|---|---|
| 输入 | OSM `.pbf` / `.xml`、区域边界/bbox、`rendering_types.xml`、`poi_types.xml`、`routing.xml`、SRTM/高程源、官方区域树 |
| 输出 | 官方 `.obf` 与全系列变体：map / POI / address / transport / routing / HH / height / wiki / travel / depth / basemap |
| 命名 | 遵循 OsmAnd 文件命名与安装注册约定，如 `*.obf`、`*.road.obf`、`*.srtm.obf`、`regions.ocbf` |
| 兼容 | 输出必须被官方 OsmAnd App 读取；不要求与 Java 工具字节完全一致，但索引语义必须一致 |

## 1. 数据导入与 OBF 写出

| 功能 | OsmAnd 基线（相对 `/e/Osmand/OsmAnd-tools`） | FerrisNav 当前 | Rust 目标模块 | 验收标准 | 优先级 |
|---|---|---|---|---|---|
| OSM PBF/XML 解析 | `java-tools/OsmAndMapCreatorUtilities/.../preparation/IndexCreator.java` | `src/map/pbf.rs` 仅占位：`import_hint()` | `ferrisnav-mapgen-core::input` | 官方 OSM PBF 样本可解析为节点/way/relation | P0 |
| 区域裁剪 / bbox | OsmAndMapCreator 区域选择/裁剪流程 | 缺失 | `ferrisnav-mapgen-core::clip` | 按国家/bbox 生成与官方范围一致的 OBF | P1 |
| OBF schema / 版本 | `../OsmAnd/OsmAnd-java/.../binary/OsmandOdb.java`、`ObfConstants.java` | `src/map/obf.rs` 只有 reader 子集 | `ferrisnav-obf::schema` | schema 字段、版本、ID 位约定与官方一致 | P0 |
| OBF writer | `IndexCreator.java` | 缺失 | `ferrisnav-obf::writer` | 输出 `.obf` 可被官方 OsmAnd 打开 | P0 |
| 索引注册 / 文件命名 | OsmAnd 文件族约定 | `src/data/downloader.rs` 有安装基础 | `ferrisnav-mapgen-core::package` | 安装到官方目录结构后立即可读 | P1 |

## 2. 核心索引构建

| 功能 | OsmAnd 基线 | FerrisNav 当前 | Rust 目标模块 | 验收标准 | 优先级 |
|---|---|---|---|---|---|
| 地图矢量索引 | `.../preparation/IndexVectorMapCreator.java` | `src/map/obf.rs` 可读 mapIndex，不能生成 | `builders::map` | 道路/多边形/encoding rules 与官方生成结果语义一致 | P0 |
| POI 索引 | `.../preparation/IndexPoiCreator.java` | `src/map/obf_poi.rs` 可读，POI nameIndex 仍缺 | `builders::poi` | POI 名称、类别、坐标、nameIndex 完整 | P0 |
| 地址索引 | `.../preparation/IndexAddressCreator.java` | `src/map/obf_address.rs` 可读 | `builders::address` | 城市/街道/门牌搜索与官方结果一致 | P0 |
| 公交索引 | `.../preparation/IndexTransportCreator.java` | `src/map/obf_transport.rs` 可读，跨分块可读 | `builders::transport` | 站点、线路、routeRef、缺站合并语义一致 | P1 |
| 路由索引 | `.../preparation/IndexRouteCreator.java` | `src/map/obf_routing.rs` 可读，names 占位 | `builders::routing` | 路网拓扑、速度、限制、名称完整 | P0 |
| nameIndex | `IndexCreator.java` 与官方 `NameIndexReader.java` 对照 | `src/map/obf_nameindex.rs` 可读地址 nameIndex | `builders::nameindex` | POI/地址/路线名称还原与官方一致 | P0 |
| HH 路由数据 | `obf-generation/hh-routing` | 缺失 | `builders::hh` | 官方 HH reader 可加载 Rust 生成文件 | P1 |

## 3. 扩展索引

| 功能 | OsmAnd 基线 | FerrisNav 当前 | Rust 目标模块 | 验收标准 | 优先级 |
|---|---|---|---|---|---|
| basemap | `obf-generation/basemap` | 运行时可读基础底图，生成器缺失 | `builders::basemap` | 官方世界底图可被 Rust 重建并互认 | P2 |
| 高度数据 | `.../preparation/IndexHeightData.java` | `src/map/terrain.rs` 可解码 Terrarium | `builders::height` | `.srtm.obf` 生成后官方与 Rust 均可读 | P2 |
| 等高线 | `obf-generation/contours` | `src/map/terrain.rs` 有 marching squares | `builders::contours` | 等高线层级与官方一致 | P2 |
| 山体阴影 | `obf-generation/hillshade` | `src/map/terrain.rs` 有 Horn 算法 | `builders::hillshade` | 阴影图与官方生成结果视觉一致 | P2 |
| wiki 数据 | `obf-generation/wiki` | 缺失 | `builders::wiki` | 官方 wiki OBF 可读、可生成 | P2 |
| travel / depth | `../OsmAnd/OsmAnd-java/.../binary/IndexConstants.java` 定义文件族 | 缺失 | `builders::travel`、`builders::depth` | 扩展包安装后运行时可识别 | P3 |
| traffic 数据 | `obf-generation/traffic` | 缺失 | `builders::traffic` | 官方交通事件格式兼容 | P3 |

## 4. GUI 与 CLI

| 功能 | OsmAnd 基线 | FerrisNav 当前 | Rust 目标 | 验收标准 | 优先级 |
|---|---|---|---|---|---|
| 独立窗口程序 | OsmAndMapCreator 桌面 GUI | 缺失 | `ferrisnav-mapgen-ui`（Slint） | 可独立启动，无 Java 运行时依赖 | P1 |
| 数据源选择 | OsmAndMapCreator 文件选择 | 缺失 | 数据源页 | 选择 PBF/XML、资源、输出目录 | P1 |
| 区域/国家选择 | OsmAndMapCreator 区域树 | `src/map/region_tree.rs` 可读 | 区域页 | 复用 `regions.ocbf`，支持搜索/bbox | P1 |
| 生成预设 | OsmAndMapCreator 配置 | 缺失 | preset 配置 | car/bicycle/pedestrian/transport/terrain 等预设可选 | P2 |
| 进度与日志 | OsmAndMapCreator 进度输出 | 缺失 | 任务面板 | 分阶段进度、取消、错误定位、日志保存 | P1 |
| 结果预览 | OsmAndMapCreator 地图预览 | 缺失 | 预览页 | 生成后加载 OBF 显示地图/POI/路网 | P2 |
| CLI 批处理 | java-tools 命令行 | 缺失 | `ferrisnav-mapgen-cli` | 无界面 CI 可生成官方兼容 OBF | P1 |
| 校验与诊断 | 官方 reader 兼容测试 | 缺失 | `ferrisnav-mapgen-test` | 输出校验和索引统计报告 | P1 |

## 5. 官方工具 Oracle 流程

每个索引构建器必须通过以下流程：

1. 选定同一份官方 OSM PBF / 区域样本。
2. 用 Java 工具生成 golden OBF。
3. 用 Rust 生成器生成 candidate OBF。
4. 用官方 OsmAnd reader 和 FerrisNav reader 分别打开 candidate。
5. 对比索引语义：对象数量、名称、坐标、类别、路线拓扑、版本字段。
6. 渲染对照：同一 `render.xml`、同一视野截图。
7. 路由对照：同一组起终点的路线距离/时间/转向序列。

不要求字节级完全相同；要求**官方与 Rust 运行时都能读，且语义等价**。

## 里程碑

| 阶段 | 内容 | 完成判据 |
|---|---|---|
| G0 | `ferrisnav-obf` schema/reader/writer 骨架 | 官方 OBF 可读，最小 OBF 可写且官方 reader 可读 |
| G1 | PBF 导入 + map/POI/address 索引 | 小区域地图生成并对照通过 |
| G2 | routing/transport/nameIndex/HH | 路线与公交查询对照通过 |
| G3 | height/contours/hillshade/basemap/wiki/travel/depth | 扩展包官方可读、运行时可消费 |
| G4 | CLI + GUI | 独立窗口可完成全流程生成 |
| G5 | Oracle/CI 固化 | 官方样本回归进入 CI |

## Definition of Done

一个生成器功能只有同时满足以下条件才算完成：

- Rust 代码可独立运行，不调用 Java 工具
- 生成结果被官方 OsmAnd App 打开且功能正确
- 生成结果被 FerrisNav 运行时直接读取
- 有官方 Java 工具输出对照测试
- GUI 与 CLI 都能触发该功能
- 日志、错误码、进度、取消行为可验证
- 资源许可与署名处理完成
