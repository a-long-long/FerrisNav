// 地图生成工具链（mapgen）骨架
//
// 目标：用 Rust 重写 OsmAndMapCreator 的生成管线（见 MAPGEN-PARITY.md）。
// 当前落地最小可读 OBF writer 骨架 + simplify 逐级泛化接线；
// 各索引 builder（POI/address/routing…）后续在同一命名空间下扩展。
//
// 边界（硬约束）：本目录只做「生成」，不进入运行时。渲染、路由、搜索、UI、
// 移动端均不得依赖本模块；对外只暴露 CLI `probe-obf-write` 等显式入口。
// writer 的演进不得改动 `src/map/obf.rs` 等 reader 的既有语义（reader 以官方
// OBF 为准），双向兼容由 `writer.rs` 的写读回合测试与本模块外的官方 Java
// reader 验证共同保证。

pub mod builder;
pub mod writer;

pub use builder::MapBuilder;
pub use writer::{EncodingRuleOut, MapLayer, ObfWriter};
