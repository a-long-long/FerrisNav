// FerrisNav 核心库：跨平台（PC / 手机共用）
// 桌面入口 src/main.rs、移动端入口（后续 crate）都依赖本库。

pub mod coords;
pub mod core;
pub mod data;
pub mod gps;
pub mod map;
/// 地图生成侧（写 OBF）实验模块。运行时（渲染/路由/UI/移动端）禁止反向依赖；
/// 仅经 CLI `probe-simplify` / `probe-obf-write` 显式调用，不参与默认加载路径。
pub mod mapgen;
pub mod model;
pub mod mobile;
pub mod online;
pub mod route;
pub mod sensors;
pub mod voice;
