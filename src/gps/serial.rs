// NMEA 定位源：UDP / 串口(SPP) / Windows 系统定位（PowerShell 子进程）
// 对齐 nav-desktop 的 LocationProvider + AutoLocate，但 Rust 侧只产出 NMEA 行，
// 解析统一交给 nmea.rs；各平台没有对应能力时返回 Err，由 UI 显示提示。

use super::connection::{GpsEvent, GpsReader};
use std::io::{BufRead, BufReader};
use std::net::UdpSocket;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

/// NMEA over UDP：绑定端口，逐数据报拆行（对齐 LocationProvider.NmeaUdpProvider）
pub fn connect_udp(port: u16) -> Result<GpsReader, String> {
    let sock = UdpSocket::bind(("0.0.0.0", port))
        .map_err(|e| format!("绑定 UDP {} 失败: {}", port, e))?;
    sock.set_read_timeout(Some(Duration::from_millis(500))).ok();
    let (tx, rx) = mpsc::channel::<GpsEvent>();
    let label = format!("UDP {}", port);
    let worker = thread::spawn(move || {
        let mut buf = [0u8; 8192];
        loop {
            match sock.recv(&mut buf) {
                Ok(n) => {
                    let text = String::from_utf8_lossy(&buf[..n]);
                    for line in text.lines() {
                        let line = line.trim();
                        if line.starts_with('$') && tx.send(GpsEvent::Line(line.to_string())).is_err() {
                            return;
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock
                      || e.kind() == std::io::ErrorKind::TimedOut => continue,
                Err(e) => {
                    let _ = tx.send(GpsEvent::Error(format!("UDP 读取错误: {}", e)));
                    return;
                }
            }
        }
    });
    Ok(GpsReader::new(rx, label, worker))
}

/// 串口 GPS：用系统命令桥接（Windows `mode`/PowerShell 读 COM，Linux `stty` + /dev/tty*）
/// 不引入串口 crate，避免交叉编译负担；通过 `cmd /c type` 不适用流，故 PowerShell/.NET 读字节。
pub fn connect_serial(device: &str) -> Result<GpsReader, String> {
    if device.trim().is_empty() { return Err("串口设备为空".into()); }
    let (tx, rx) = mpsc::channel::<GpsEvent>();
    let label = format!("串口 {}", device);
    let dev = device.to_string();

    let worker = thread::spawn(move || {
        #[cfg(windows)]
        {
            // PowerShell 打开串口，逐行输出 NMEA
            let ps = format!(
                "$p=New-Object System.IO.Ports.SerialPort('{}',4800,[System.IO.Ports.Parity]::None,8,[System.IO.Ports.StopBits]::One);$p.Open();try{{while($true){{$l=$p.ReadLine();if($l){{Write-Output $l}}}}}}finally{{$p.Close()}}",
                dev.replace('\'', "''")
            );
            match Command::new("powershell").args(["-NoProfile", "-Command", &ps])
                .stdout(Stdio::piped()).stderr(Stdio::null()).spawn()
            {
                Ok(mut child) => {
                    if let Some(out) = child.stdout.take() {
                        for line in BufReader::new(out).lines().map_while(Result::ok) {
                            if line.starts_with('$') && tx.send(GpsEvent::Line(line)).is_err() { break; }
                        }
                    }
                    let _ = child.kill();
                    let _ = tx.send(GpsEvent::Error("串口流已结束".into()));
                }
                Err(e) => { let _ = tx.send(GpsEvent::Error(format!("打开串口失败: {}", e))); }
            }
        }
        #[cfg(not(windows))]
        {
            match std::fs::File::open(&dev) {
                Ok(file) => {
                    for line in BufReader::new(file).lines().map_while(Result::ok) {
                        if line.starts_with('$') && tx.send(GpsEvent::Line(line)).is_err() { break; }
                    }
                    let _ = tx.send(GpsEvent::Error("串口流已结束".into()));
                }
                Err(e) => { let _ = tx.send(GpsEvent::Error(format!("打开 {} 失败: {}", dev, e))); }
            }
        }
    });
    Ok(GpsReader::new(rx, label, worker))
}

/// Windows 系统定位：调用 nav-desktop 同款 win-loc.ps1，输出 NMEA 行
pub fn connect_system() -> Result<GpsReader, String> {
    #[cfg(not(windows))]
    { Err("系统定位仅 Windows 可用".into()) }
    #[cfg(windows)]
    {
        let candidates = [
            std::path::PathBuf::from("tools/win-loc.ps1"),
            std::path::PathBuf::from(r"E:\Osmand\nav-desktop\tools\win-loc.ps1"),
        ];
        let script = candidates.iter().find(|p| p.is_file())
            .ok_or_else(|| "未找到 tools/win-loc.ps1".to_string())?.clone();
        let (tx, rx) = mpsc::channel::<GpsEvent>();
        let worker = thread::spawn(move || {
            match Command::new("powershell").args(["-NoProfile", "-ExecutionPolicy", "Bypass",
                    "-File", script.to_string_lossy().as_ref()])
                .stdout(Stdio::piped()).stderr(Stdio::null()).spawn()
            {
                Ok(mut child) => {
                    if let Some(out) = child.stdout.take() {
                        for line in BufReader::new(out).lines().map_while(Result::ok) {
                            if line.starts_with('$') && tx.send(GpsEvent::Line(line)).is_err() { break; }
                        }
                    }
                    let _ = child.kill();
                    let _ = tx.send(GpsEvent::Error("系统定位已结束".into()));
                }
                Err(e) => { let _ = tx.send(GpsEvent::Error(format!("系统定位启动失败: {}", e))); }
            }
        });
        Ok(GpsReader::new(rx, "Windows 系统定位".into(), worker))
    }
}

/// 自动探测：UDP 10110 → Linux 常见串口（先查存在）→ Windows 系统定位
pub fn auto_locate() -> Option<GpsReader> {
    if let Ok(r) = connect_udp(10110) { return Some(r); }
    #[cfg(not(windows))]
    for dev in ["/dev/ttyUSB0", "/dev/ttyACM0"] {
        if std::path::Path::new(dev).exists() {
            if let Ok(r) = connect_serial(dev) { return Some(r); }
        }
    }
    connect_system().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn udp_bind_and_receive() {
        let reader = connect_udp(0).expect("端口 0 应可绑定");
        assert!(reader.label.starts_with("UDP "));
        // UDP 端口 0 是系统分配，无法从外部发；只验证构造不 panic
    }

    #[test]
    fn empty_serial_rejected() {
        assert!(connect_serial("").is_err());
    }
}
