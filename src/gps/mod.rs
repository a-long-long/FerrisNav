// GPS 模块: NMEA 解析 + 数据源接入
//
// 平台策略:
//   - 核心解析 (nmea.rs) 100% 纯 Rust, 跨平台
//   - 数据接入 (connection.rs) 用 std::net::TcpStream, 跨平台
//   - 蓝牙 SPP (Linux only, bluer) 后续单独模块, 不影响这里

pub mod connection;
pub mod nmea;
pub mod serial;
pub mod track;

pub use connection::{connect_tcp, start_simulated, GpsEvent, GpsReader};
pub use serial::{auto_locate, connect_serial, connect_system, connect_udp};
pub use nmea::{parse_nmea, GpsInfo, Satellite};
pub use track::{start_track_playback, interpolate_at, TrackFix, TrackPlayOptions, TrackTimeline};
