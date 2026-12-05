// GPS 模块: NMEA 解析 + 蓝牙SPP/TCP 连接
// 复用 nmea_reader 的解析逻辑

pub mod nmea;
pub mod connection;

pub use nmea::{parse_nmea, GpsInfo, Satellite};
