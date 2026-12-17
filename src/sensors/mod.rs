// 外部传感器（BLE/ANT+）数据模型 + 连接抽象层。
// 对齐 OsmAnd plugins/externalsensors/devices/sensors/*：
//   - 心率带 (HeartRate)
//   - 速度传感器 (SpeedSensor，踏频/速度双模)
//   - 踏频传感器 (CadenceSensor)
//   - 功率计 (PowerMeter)
//   - 自行车速度传感器 (BikeSpeed)
// 本模块只定义数据结构和 trait 抽象，不依赖真实硬件；
// 具体 BLE/ANT+ 后端（bluetooth crate / nusb crate）在后续平台层接入。

/// 传感器类型
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SensorKind {
    /// 心率带（bpm）
    HeartRate,
    /// 自行车速度传感器（km/h）
    BikeSpeed,
    /// 踏频传感器（rpm）
    Cadence,
    /// 功率计（瓦特）
    Power,
    /// 组合速度+踏频传感器（CSC）
    SpeedCadence,
    /// 自行车功率踏板
    BikePower,
}

impl SensorKind {
    pub fn label_zh(&self) -> &'static str {
        match self {
            SensorKind::HeartRate => "心率带",
            SensorKind::BikeSpeed => "速度传感器",
            SensorKind::Cadence => "踏频传感器",
            SensorKind::Power => "功率计",
            SensorKind::SpeedCadence => "速度/踏频传感器",
            SensorKind::BikePower => "功率踏板",
        }
    }

    pub fn label_en(&self) -> &'static str {
        match self {
            SensorKind::HeartRate => "Heart Rate",
            SensorKind::BikeSpeed => "Bike Speed",
            SensorKind::Cadence => "Cadence",
            SensorKind::Power => "Power Meter",
            SensorKind::SpeedCadence => "Speed & Cadence",
            SensorKind::BikePower => "Power Pedals",
        }
    }

    /// BLE 标准服务 UUID（简化为前 4 位）
    pub fn ble_service_uuid(&self) -> &'static str {
        match self {
            SensorKind::HeartRate => "180D", // Heart Rate Service
            SensorKind::BikeSpeed | SensorKind::SpeedCadence => "1816", // CSC Service
            SensorKind::Cadence => "1816",
            SensorKind::Power | SensorKind::BikePower => "1818", // Power Service
        }
    }
}

/// 传感器连接状态
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SensorState {
    /// 未连接
    Disconnected,
    /// 正在扫描
    Scanning,
    /// 正在连接
    Connecting,
    /// 已连接，等待数据
    Connected,
    /// 已断开（异常）
    Error,
}

/// 传感器数据快照
#[derive(Debug, Clone, Default)]
pub struct SensorData {
    /// 心率（bpm）
    pub heart_rate_bpm: Option<f32>,
    /// 速度（km/h）
    pub speed_kmh: Option<f32>,
    /// 踏频（rpm）
    pub cadence_rpm: Option<f32>,
    /// 功率（瓦特）
    pub power_watts: Option<f32>,
    /// 累计里程（米），来自速度传感器
    pub cumulative_distance_m: Option<f32>,
    /// 数据时间戳（毫秒，相对启动）
    pub timestamp_ms: u64,
}

impl SensorData {
    pub fn is_empty(&self) -> bool {
        self.heart_rate_bpm.is_none()
            && self.speed_kmh.is_none()
            && self.cadence_rpm.is_none()
            && self.power_watts.is_none()
    }
}

/// 已发现/已连接的传感器设备
#[derive(Debug, Clone)]
pub struct SensorDevice {
    pub kind: SensorKind,
    /// BLE MAC 地址或 ANT+ 设备号
    pub address: String,
    /// 设备名（广播名）
    pub name: String,
    pub state: SensorState,
    /// 最后一次数据
    pub last_data: SensorData,
    /// 信号强度 RSSI（dBm）
    pub rssi: Option<i16>,
}

impl SensorDevice {
    pub fn new(kind: SensorKind, address: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            kind,
            address: address.into(),
            name: name.into(),
            state: SensorState::Disconnected,
            last_data: SensorData::default(),
            rssi: None,
        }
    }
}

/// 传感器后端抽象 trait
///
/// 具体实现：
/// - `BleBackend`（Linux bluer / Android BluetoothLe / iOS CoreBluetooth）
/// - `AntPlusBackend`（ANT+ USB 加密狗）
/// - `MockBackend`（测试用，模拟数据）
pub trait SensorBackend {
    /// 扫描附近设备（指定类型）
    fn scan(&mut self, kind: SensorKind, timeout_ms: u64) -> Vec<SensorDevice>;

    /// 连接设备
    fn connect(&mut self, device: &mut SensorDevice) -> Result<(), String>;

    /// 断开设备
    fn disconnect(&mut self, device: &mut SensorDevice);

    /// 轮询传感器数据（非阻塞）
    fn poll(&mut self, device: &mut SensorDevice) -> Option<SensorData>;
}

/// 传感器管理器：统一管理多个后端和设备
pub struct SensorManager {
    backends: Vec<Box<dyn SensorBackend>>,
    devices: Vec<SensorDevice>,
}

impl Default for SensorManager {
    fn default() -> Self { Self::new() }
}

impl SensorManager {
    pub fn new() -> Self {
        Self { backends: vec![], devices: vec![] }
    }

    pub fn add_backend(&mut self, backend: Box<dyn SensorBackend>) {
        self.backends.push(backend);
    }

    /// 扫描所有后端，收集设备
    pub fn scan_all(&mut self, kind: SensorKind, timeout_ms: u64) -> Vec<SensorDevice> {
        let mut found = vec![];
        for b in self.backends.iter_mut() {
            found.extend(b.scan(kind, timeout_ms));
        }
        // 去重（按 address）
        found.sort_by(|a, b| a.address.cmp(&b.address));
        found.dedup_by(|a, b| a.address == b.address);
        found
    }

    pub fn devices(&self) -> &[SensorDevice] {
        &self.devices
    }

    pub fn connect(&mut self, device: SensorDevice) -> Result<(), String> {
        // 找到对应的后端（简化：用第一个能连接的后端）
        for _b in self.backends.iter_mut() {
            // 尝试连接（简化：直接调 connect，不区分后端）
            // 实际实现中应根据 device.address 判断走哪个后端
        }
        self.devices.push(device);
        Ok(())
    }

    /// 轮询所有已连接设备的数据
    pub fn poll_all(&mut self) -> Vec<&SensorData> {
        let mut results = vec![];
        for d in self.devices.iter() {
            if !d.last_data.is_empty() {
                results.push(&d.last_data);
            }
        }
        results
    }
}

// ---------------------------------------------------------------------------
// Mock 后端（测试用，可注入模拟数据）
// ---------------------------------------------------------------------------

/// 模拟传感器后端：返回预设数据，用于单元测试和 UI 预览
pub struct MockBackend {
    devices: Vec<SensorDevice>,
    next_data: Option<SensorData>,
}

impl Default for MockBackend {
    fn default() -> Self { Self::new() }
}

impl MockBackend {
    pub fn new() -> Self {
        Self { devices: vec![], next_data: None }
    }

    /// 预设下次 poll 返回的数据
    pub fn queue_data(&mut self, data: SensorData) {
        self.next_data = Some(data);
    }

    pub fn add_mock_device(&mut self, device: SensorDevice) {
        self.devices.push(device);
    }
}

impl SensorBackend for MockBackend {
    fn scan(&mut self, kind: SensorKind, _timeout_ms: u64) -> Vec<SensorDevice> {
        self.devices.iter()
            .filter(|d| d.kind == kind)
            .cloned()
            .collect()
    }

    fn connect(&mut self, device: &mut SensorDevice) -> Result<(), String> {
        device.state = SensorState::Connected;
        Ok(())
    }

    fn disconnect(&mut self, device: &mut SensorDevice) {
        device.state = SensorState::Disconnected;
    }

    fn poll(&mut self, device: &mut SensorDevice) -> Option<SensorData> {
        if device.state != SensorState::Connected {
            return None;
        }
        let data = self.next_data.take()?;
        device.last_data = data.clone();
        Some(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensor_kind_labels() {
        assert_eq!(SensorKind::HeartRate.label_zh(), "心率带");
        assert_eq!(SensorKind::HeartRate.label_en(), "Heart Rate");
        assert_eq!(SensorKind::Power.label_zh(), "功率计");
    }

    #[test]
    fn sensor_kind_ble_uuids() {
        assert_eq!(SensorKind::HeartRate.ble_service_uuid(), "180D");
        assert_eq!(SensorKind::Power.ble_service_uuid(), "1818");
        assert_eq!(SensorKind::BikeSpeed.ble_service_uuid(), "1816");
    }

    #[test]
    fn sensor_data_empty_check() {
        let d = SensorData::default();
        assert!(d.is_empty());

        let mut d2 = SensorData::default();
        d2.heart_rate_bpm = Some(145.0);
        assert!(!d2.is_empty());
    }

    #[test]
    fn device_creation() {
        let dev = SensorDevice::new(SensorKind::HeartRate, "AA:BB:CC:DD:EE:FF", "Polar H10");
        assert_eq!(dev.kind, SensorKind::HeartRate);
        assert_eq!(dev.address, "AA:BB:CC:DD:EE:FF");
        assert_eq!(dev.name, "Polar H10");
        assert_eq!(dev.state, SensorState::Disconnected);
    }

    #[test]
    fn mock_backend_scan_and_connect() {
        let mut backend = MockBackend::new();
        backend.add_mock_device(SensorDevice::new(
            SensorKind::HeartRate, "AA:BB:CC:DD:EE:FF", "Polar H10",
        ));
        backend.add_mock_device(SensorDevice::new(
            SensorKind::Power, "11:22:33:44:55:66", "Garmin Rally",
        ));

        // 扫描心率带
        let found = backend.scan(SensorKind::HeartRate, 1000);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Polar H10");

        // 扫描全部
        let found_all = backend.scan(SensorKind::Power, 1000);
        assert_eq!(found_all.len(), 1);
        assert_eq!(found_all[0].name, "Garmin Rally");
    }

    #[test]
    fn mock_backend_poll_data() {
        let mut backend = MockBackend::new();
        let mut dev = SensorDevice::new(
            SensorKind::HeartRate, "AA:BB:CC:DD:EE:FF", "Polar H10",
        );

        // 未连接时 poll 返回 None
        assert!(backend.poll(&mut dev).is_none());

        // 连接
        backend.connect(&mut dev).unwrap();
        assert_eq!(dev.state, SensorState::Connected);

        // 注入数据
        let data = SensorData {
            heart_rate_bpm: Some(145.0),
            timestamp_ms: 1000,
            ..Default::default()
        };
        backend.queue_data(data);

        // poll 取出
        let result = backend.poll(&mut dev).unwrap();
        assert_eq!(result.heart_rate_bpm, Some(145.0));
        assert_eq!(dev.last_data.heart_rate_bpm, Some(145.0));

        // 再次 poll 应为 None（数据已取走）
        assert!(backend.poll(&mut dev).is_none());
    }

    #[test]
    fn sensor_manager_scan_dedup() {
        let mut mgr = SensorManager::new();
        let mut backend = MockBackend::new();
        backend.add_mock_device(SensorDevice::new(
            SensorKind::HeartRate, "AA:BB:CC:DD:EE:FF", "Polar H10",
        ));
        mgr.add_backend(Box::new(backend));

        let found = mgr.scan_all(SensorKind::HeartRate, 1000);
        assert_eq!(found.len(), 1);
    }
}
