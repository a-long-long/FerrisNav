// 蓝牙 SPP / TCP 连接管理
// 复用 nmea_reader 的 bluer + tokio 实现

pub enum ConnMode {
    Bluetooth,
    Tcp,
}

pub async fn connect_bt(_addr: &str, _channel: u8) -> Result<(), String> {
    // TODO: 复用 nmea_reader 的蓝牙连接
    Ok(())
}

pub async fn connect_tcp(_host: &str, _port: u16) -> Result<(), String> {
    // TODO: 复用 nmea_reader 的 TCP 连接
    Ok(())
}
