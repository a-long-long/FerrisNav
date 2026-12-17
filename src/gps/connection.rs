// 跨平台 GPS 数据源
//
// 抽象: 任意能吐 NMEA 行的源都能接进来。
// 内置:
//   - TcpSource: 连到 host:port 的 TCP (常见: gpsd 的 raw 输出 / 蓝牙 SPP 经串口- TCP 转发)
//   - SimulatedSource: 无硬件时的模拟数据流, 跑一圈上海周边坐标, 让 UI 也能演示
//
// 蓝牙 SPP (bluer) 留到后续模块单独实现, 不影响本接口。

use std::io::{BufRead, BufReader, ErrorKind};
use std::net::TcpStream;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

/// 数据源事件
pub enum GpsEvent {
    /// 收到一行完整 NMEA (不含 \r\n)
    Line(String),
    /// 数据源断开 / 出错, 附带描述
    Error(String),
}

/// 后台读取句柄: UI 主线程通过 recv() 拉事件
pub struct GpsReader {
    pub rx: Receiver<GpsEvent>,
    /// 用于 UI 展示当前源的描述
    pub label: String,
    /// 内部线程 join handle (drop 时不用主动 join, 通道断开会自动退出)
    _worker: Option<thread::JoinHandle<()>>,
}

impl GpsReader {
    /// 由自定义数据源（轨迹回放等）构造读取句柄
    pub(crate) fn new(rx: Receiver<GpsEvent>, label: String, worker: thread::JoinHandle<()>) -> Self {
        Self { rx, label, _worker: Some(worker) }
    }

    /// 非阻塞拉取所有可获得的事件; 没有就返回空 vec
    pub fn try_drain(&self) -> Vec<GpsEvent> {
        let mut out = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            out.push(ev);
        }
        out
    }
}

/// 读取超时错误（Windows 为 TimedOut，Unix 常为 WouldBlock）
fn is_read_timeout(e: &std::io::Error) -> bool {
    matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut)
}

/// 连接到 TCP GPS 流 (例: gpsd 裸模式 / 蓝牙串口转发的 TCP)
pub fn connect_tcp(host: &str, port: u16) -> Result<GpsReader, String> {
    let addr = format!("{}:{}", host, port);
    let stream = TcpStream::connect(&addr).map_err(|e| format!("TCP 连接 {} 失败: {}", addr, e))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .map_err(|e| format!("设置超时失败: {}", e))?;

    let (tx, rx) = mpsc::channel::<GpsEvent>();
    let label = format!("TCP {}", addr);

    let worker = thread::spawn(move || {
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        loop {
            match reader.read_line(&mut line) {
                Ok(0) => {
                    let _ = tx.send(GpsEvent::Error("TCP 流已结束".into()));
                    break;
                }
                Ok(_) => {
                    let l = line.trim_end_matches(&['\r', '\n'][..]).to_string();
                    line.clear();
                    if l.is_empty() {
                        continue;
                    }
                    if tx.send(GpsEvent::Line(l)).is_err() {
                        break; // UI 已退出
                    }
                }
                // 读超时空等不应视为连接断开：保留已读到的半行继续等待下一条数据
                Err(ref e) if e.kind() == ErrorKind::Interrupted || is_read_timeout(e) => continue,
                Err(e) => {
                    let _ = tx.send(GpsEvent::Error(format!("读取错误: {}", e)));
                    break;
                }
            }
        }
    });

    Ok(GpsReader {
        rx,
        label,
        _worker: Some(worker),
    })
}

/// 启动一个内置模拟 GPS 流: 围绕上海陆家嘴走一段矩形路径, 速度 30 km/h
/// 每秒输出一组 GGA + RMC, 用于没硬件时演示 UI。
pub fn start_simulated() -> GpsReader {
    let (tx, rx) = mpsc::channel::<GpsEvent>();
    let label = "Simulated (上海陆家嘴)".to_string();

    // 绕一圈路径点 (lat, lon), 单位度
    let track: [(f64, f64); 4] = [
        (31.2397, 121.4998), // 东方明珠
        (31.2405, 121.5050), // 向东
        (31.2370, 121.5060), // 向南
        (31.2365, 121.5005), // 向西
    ];

    let worker = thread::spawn(move || {
        let mut step: usize = 0;
        let mut sub: f64 = 0.0; // 0..1 在两个路径点之间
        let speed_kn = 16.2; // ~30 km/h
        loop {
            let (a, b) = (track[step], track[(step + 1) % track.len()]);
            let lat = a.0 + (b.0 - a.0) * sub;
            let lon = a.1 + (b.1 - a.1) * sub;

            // 简化时间: 从 120000 起每秒 +1s
            let secs = step as f64 * 10.0 + sub * 10.0; // 每段 10 秒走完
            let hh = (12 + (secs as u32) / 3600) % 24;
            let mm = ((secs as u32) % 3600) / 60;
            let ss = (secs as u32) % 60;
            let time = format!("{:02}{:02}{:02}.00", hh, mm, ss);

            // 转 NMEA ddmm.mmmm / dddmm.mmmm
            let (lat_nmea, lat_ns) = to_nmea_latlon(lat);
            let (lon_nmea, lon_ew) = to_nmea_latlon(lon);

            let gga = format!(
                "GPGGA,{},{},{},{},{},1,08,0.9,41.5,M,10.0,M,,",
                time, lat_nmea, lat_ns, lon_nmea, lon_ew
            );
            let rmc = format!(
                "GPRMC,{},A,{},{},{},{},{:.1},45.0,051226,,,A",
                time, lat_nmea, lat_ns, lon_nmea, lon_ew, speed_kn
            );

            for body in [gga, rmc] {
                let cs: u8 = body.bytes().fold(0u8, |a, b| a ^ b);
                let line = format!("${}*{:02X}", body, cs);
                if tx.send(GpsEvent::Line(line)).is_err() {
                    return;
                }
            }

            sub += 0.1; // 每秒走 1/10 段 -> 10s 一段
            if sub >= 1.0 {
                sub = 0.0;
                step = (step + 1) % track.len();
            }
            thread::sleep(Duration::from_millis(1000));
        }
    });

    GpsReader {
        rx,
        label,
        _worker: Some(worker),
    }
}

fn to_nmea_latlon(v: f64) -> (String, &'static str) {
    let hemi = if v >= 0.0 { "N" } else { "S" };
    let abs = v.abs();
    let deg = abs.floor();
    let min = (abs - deg) * 60.0;
    // 纬度 ddmm.mmmm, 经度 dddmm.mmmm —— 这里统一按纬度处理 (2 位度)
    (format!("{:02}{:07.4}", deg as u32, min), hemi)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_timeout_kinds_are_not_fatal() {
        assert!(is_read_timeout(&std::io::Error::new(ErrorKind::TimedOut, "timeout")));
        assert!(is_read_timeout(&std::io::Error::new(ErrorKind::WouldBlock, "wouldblock")));
        assert!(!is_read_timeout(&std::io::Error::new(ErrorKind::ConnectionReset, "reset")));
    }
}
