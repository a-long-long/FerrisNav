// NMEA 0183 语句解析
// 复用 nmea_reader 的完整解析器

#[derive(Clone, Default)]
pub struct GpsInfo {
    pub time: String,
    pub latitude: f64,
    pub longitude: f64,
    pub altitude: f64,
    pub satellites_used: u32,
    pub speed_kmh: f64,
    pub track_deg: f64,
    pub fix_quality: u32,
    pub hdop: f64,
    pub sats: Vec<Satellite>,
}

#[derive(Clone, Default)]
pub struct Satellite {
    pub svid: u32,
    pub elevation: f32,
    pub azimuth: f32,
    pub snr: f32,
}

pub fn parse_nmea(_line: &str, _gps: &mut GpsInfo) {
    // TODO: 复用 nmea_reader 的 parse_nmea 完整实现
}
