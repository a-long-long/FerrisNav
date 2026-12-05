# FerrisNav

Rust 离线车载导航：PBF 地图 + NMEA GPS + A* 路由 + TTS 语音。

## 当前状态（2026-12-05）

| 模块 | 状态 |
|---|---|
| GPS 解析（NMEA 0183） | ✅ 完成：GGA/RMC/GSA/GSV，校验位验证，7 个单元测试全绿 |
| GPS 数据源 | ✅ 完成：TCP（跨平台 std::net）+ 内置模拟源（上海陆家嘴绕圈） |
| UI | ✅ 骨架：egui 窗口，左侧天顶图 + GPS 信息卡，中央地图占位 |
| PBF 地图 | ⬜ 空骨架，待做 |
| 地图渲染 | ⬜ 空骨架，待做 |
| A* 路由 | ⬜ 空骨架，待做 |
| TTS 语音 | ⬜ 空骨架，待做 |

## 明天（Windows 机器）从这里继续

推荐第一步：**PBF 最小环**

1. `cargo add osmpbf`
2. 在 [src/map/pbf.rs](src/map/pbf.rs) 里读出所有 `highway=*` way
3. 在 [src/map/render.rs](src/map/render.rs) 实现简单墨卡托投影（lat/lon → 屏幕 px）
4. 在 [src/ui/panels.rs](src/ui/panels.rs) 的 `map_panel` 里把路画出来

跑通标准：加载一个上海 PBF 文件，屏幕上能看到路。

## 关键决策（不要反悔）

- **UI 框架选 egui/eframe**：暂不换 Slint/Tauri。理由：地图渲染的瓶颈不在框架，先画出来再说
- **跨平台优先**：TCP 数据源用 std::net，不引入 tokio 阻塞核心路径
- **蓝牙 SPP（bluer）延后**：Linux-only，等核心链路通了再单独模块 `#[cfg(target_os = "linux")]` 隔离
- **不抄 skedaddle 的 C 渲染栈**：只参考它的"钉死结论"（路名候选缓冲量级、Wayland alpha 坑等），代码全 Rust 重写

## 已知问题

- UI 当前是"开发期布局"（左侧信息栏占 260px），**不是**车载产品布局。后续要改成地图全屏 + bottom sheet 转向卡片
- 中文显示依赖 egui 默认字体，可能方块，需要时塞 .ttf
- `Cargo.toml` 里 `bluer`/`crossbeam-channel`/`egui_plot` 暂时没用到（预留），编译会有 warning

## 构建

```
cargo build
cargo test
cargo run
```
