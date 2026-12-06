// 路由模块: A* 算法
// 参考 skedaddle 的双向加权 A* + ALT 地标加速

pub mod astar;
pub mod navigator;
pub mod osrm;

pub use astar::{RoadGraph, Router};
pub use navigator::{update as navigator_update, apply_nearest, bearing, OFF_ROUTE_M, ARRIVE_M};
