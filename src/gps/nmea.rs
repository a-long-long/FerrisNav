// NMEA 0183 语句解析
//
// 支持语句:
//   - GGA: 定位质量、卫星数、HDOP、海拔
//   - RMC: 时间、经纬度、速度(节)、航向、日期、导航模式
//   - GSA: 参与解算的卫星列表 (svid)、PDOP/HDOP/VDOP、2D/3D 模式
//   - GSV: 卫星详细信息 (仰角/方位角/SNR)
//   - VTG: 真北/磁北航向、地面速度
//   - GLL: 地理定位 + UTC 时间 + A/V 状态
//   - ZDA: UTC 日期时间
//   - GST: 定位误差标准差 (lat/lon)
//   - GBS: GNSS 故障检测 (可疑故障卫星 svid)
//   - HDT: 真航向
//   - VLW: 累计里程
//   - MDA: 气象数据 (气压/气温)

#[derive(Clone, Default, Debug)]
pub struct GpsInfo {
    pub time: String,
    pub date: String,
    pub latitude: f64,        // WGS84 度 (正北为正)
    pub longitude: f64,       // WGS84 度 (正东为正)
    pub altitude: f64,       // 米
    pub speed_kmh: f64,       // km/h
    pub track_deg: f64,       // 真北航向角
    pub fix_quality: u32,     // GGA: 0=无效,1=GPS,2=DGPS
    pub fix_valid: bool,      // RMC A/V
    pub satellites_used: u32, // GGA
    pub satellites_in_view: u32, // GSV
    pub hdop: f64,
    pub pdop: f64,
    pub vdop: f64,
    pub mag_var_deg: f64,      // VTG/RMC: 磁偏角（真北 vs 磁北）
    pub fix_mode: u32,         // GSA mode2: 1=无定位, 2=2D, 3=3D
    pub nav_mode: String,      // RMC/VTG mode: A=自主, D=差分, E=估算, N=无效
    pub lat_stddev: f64,       // GST: 纬度标准差（米）
    pub lon_stddev: f64,       // GST: 经度标准差（米）
    pub faulty_svid: u32,      // GBS: 可疑故障卫星 svid（0=无故障）
    pub trip_km: f64,           // VLW: 累计里程（公里）
    pub temp_c: f64,           // MDA: 气温（摄氏度）
    pub pressure_hpa: f64,     // MDA: 气压（百帕）
    /// 参与解算的卫星 svid 列表 (来自 GSA)
    pub used_sats: Vec<u32>,
    /// 视野内所有卫星详细信息 (来自 GSV)
    pub sats: Vec<Satellite>,
}

#[derive(Clone, Default, Debug)]
pub struct Satellite {
    pub svid: u32,
    pub elevation: f32, // 度
    pub azimuth: f32,   // 度
    pub snr: f32,        // dBHz
}

// ---------------------------------------------------------------------------
// 公共入口
// ---------------------------------------------------------------------------

/// 解析一整行 NMEA 语句 (含 `\r\n` 可接受)，解析结果并入 `gps`。
/// 不匹配的语句、校验失败的语句会被静默忽略。
pub fn parse_nmea(line: &str, gps: &mut GpsInfo) {
    let line = line.trim_end_matches(&['\r', '\n'][..]);
    if line.is_empty() {
        return;
    }

    // 拆分 '$...*HH' 主体
    let body = match line.strip_prefix('$').or_else(|| line.strip_prefix('!')) {
        Some(b) => b,
        None => return,
    };

    // 校验位
    let (content, checksum) = match body.rsplit_once('*') {
        Some((c, s)) => (c, Some(s)),
        None => (body, None),
    };

    if let Some(cs) = checksum {
        let expected = match u8::from_str_radix(cs.trim(), 16) {
            Ok(v) => v,
            Err(_) => return,
        };
        let calc: u8 = content.bytes().fold(0u8, |a, b| a ^ b);
        if calc != expected {
            return;
        }
    }

    let mut fields = content.split(',');
    let sentence_id = match fields.next() {
        Some(s) => s.to_string(),
        None => return,
    };

    // 语句类型: 最后三个字母是核心 (GGA/RMC/GSA/GSV)
    let kind = if sentence_id.len() >= 3 {
        &sentence_id[sentence_id.len() - 3..]
    } else {
        return;
    };

    match kind {
        "GGA" => parse_gga(fields, gps),
        "RMC" => parse_rmc(fields, gps),
        "GSA" => parse_gsa(fields, gps),
        "GSV" => parse_gsv(fields, gps),
        "VTG" => parse_vtg(fields, gps),
        "GLL" => parse_gll(fields, gps),
        "ZDA" => parse_zda(fields, gps),
        "GST" => parse_gst(fields, gps),
        "GBS" => parse_gbs(fields, gps),
        "HDT" => parse_hdt(fields, gps),
        "VLW" => parse_vlw(fields, gps),
        "MDA" => parse_mda(fields, gps),
        _ => { /* 忽略其它语句 */ }
    }
}

// ---------------------------------------------------------------------------
// 字段工具
// ---------------------------------------------------------------------------

fn next_f64<'a>(it: &mut impl Iterator<Item = &'a str>) -> Option<f64> {
    it.next().and_then(|s| if s.is_empty() { None } else { s.parse().ok() })
}

fn next_u32<'a>(it: &mut impl Iterator<Item = &'a str>) -> Option<u32> {
    it.next().and_then(|s| if s.is_empty() { None } else { s.parse().ok() })
}

fn next_str<'a>(it: &mut impl Iterator<Item = &'a str>) -> &'a str {
    it.next().unwrap_or("")
}

/// 把「数值,单位字母」交替的字段流规整为逐值序列（标准 NMEA 数值后常跟单位字母，
/// 如 VLW 的 N、MDA 的 I/B/C；无单位的旧格式同样适用）。
/// 空字段表示缺省值占一个值位，纯字母字段视为单位跳过。
fn value_stream<'a>(it: impl Iterator<Item = &'a str>) -> Vec<Option<f64>> {
    let mut out = Vec::new();
    for s in it {
        let t = s.trim();
        if t.is_empty() {
            out.push(None);
        } else if let Ok(v) = t.parse::<f64>() {
            out.push(Some(v));
        }
    }
    out
}

/// NMEA 经纬度转换: ddmm.mmmm (纬度) / dddmm.mmmm (经度)
///  hemisphere: 'N'/'S' 或 'E'/'W'
fn nmea_latlon(raw: &str, hemisphere: &str) -> Option<f64> {
    if raw.is_empty() {
        return None;
    }
    let dot = raw.find('.')?;
    // dd 长度 = dot - 2 (mm 的整数部分是 2 位)
    let deg_len = if dot >= 2 { dot - 2 } else { return None };
    let (deg_s, min_s) = raw.split_at(deg_len);
    let deg: f64 = deg_s.parse().ok()?;
    let min: f64 = min_s.parse().ok()?;
    let mut val = deg + min / 60.0;
    let hemi = hemisphere.chars().next().unwrap_or('N');
    if hemi == 'S' || hemi == 'W' {
        val = -val;
    }
    Some(val)
}

// ---------------------------------------------------------------------------
// GGA: $..GGA,time,lat,N,lon,E,fixq,numsat,hdop,alt,M,geoid,M,age,ref*cs
// ---------------------------------------------------------------------------

fn parse_gga<'a>(mut it: impl Iterator<Item = &'a str>, gps: &mut GpsInfo) {
    let time = next_str(&mut it);
    let lat_raw = next_str(&mut it);
    let lat_ns = next_str(&mut it);
    let lon_raw = next_str(&mut it);
    let lon_ew = next_str(&mut it);
    let fixq = next_u32(&mut it).unwrap_or(0);
    let sat_used = next_u32(&mut it).unwrap_or(0);
    let hdop = next_f64(&mut it).unwrap_or(0.0);
    let alt = next_f64(&mut it).unwrap_or(0.0);

    if !time.is_empty() {
        gps.time = time.to_string();
    }
    if let Some(lat) = nmea_latlon(lat_raw, lat_ns) {
        gps.latitude = lat;
    }
    if let Some(lon) = nmea_latlon(lon_raw, lon_ew) {
        gps.longitude = lon;
    }
    gps.fix_quality = fixq;
    gps.satellites_used = sat_used;
    gps.hdop = hdop;
    gps.altitude = alt;
}

// ---------------------------------------------------------------------------
// RMC: $..RMC,time,status,lat,N,lon,E,speed_knots,track,date,magvar,EW*cs
// ---------------------------------------------------------------------------

fn parse_rmc<'a>(mut it: impl Iterator<Item = &'a str>, gps: &mut GpsInfo) {
    let time = next_str(&mut it);
    let status = next_str(&mut it); // A=有效, V=无效
    let lat_raw = next_str(&mut it);
    let lat_ns = next_str(&mut it);
    let lon_raw = next_str(&mut it);
    let lon_ew = next_str(&mut it);
    let speed_knots = next_f64(&mut it).unwrap_or(0.0);
    let track = next_f64(&mut it).unwrap_or(0.0);
    let date = next_str(&mut it);

    if !time.is_empty() {
        gps.time = time.to_string();
    }
    gps.fix_valid = status == "A";
    if let Some(lat) = nmea_latlon(lat_raw, lat_ns) {
        gps.latitude = lat;
    }
    if let Some(lon) = nmea_latlon(lon_raw, lon_ew) {
        gps.longitude = lon;
    }
    gps.speed_kmh = speed_knots * 1.852; // 节 -> km/h
    gps.track_deg = track;
    if !date.is_empty() {
        gps.date = date.to_string();
    }
    // P1 #41：RMC 末尾 mode 字段（A=自主, D=差分, E=估算, N=无效）
    let _magvar = next_f64(&mut it);
    let _magvar_ew = next_str(&mut it);
    let mode = next_str(&mut it);
    if !mode.is_empty() && mode != "A" {
        gps.nav_mode = mode.to_string();
    } else if mode == "A" {
        gps.nav_mode = "A".into();
    }
}

// ---------------------------------------------------------------------------
// GSA: $..GSA,mode1,mode2,sat1..sat12,pdop,hdop,vdop*cs
// ---------------------------------------------------------------------------

fn parse_gsa<'a>(mut it: impl Iterator<Item = &'a str>, gps: &mut GpsInfo) {
    let _mode1 = next_str(&mut it);
    let mode2 = next_str(&mut it); // 1=无, 2=2D, 3=3D
    gps.fix_mode = match mode2 {
        "2" => 2,
        "3" => 3,
        _ => 1,
    };

    let mut sats = Vec::with_capacity(12);
    for _ in 0..12 {
        if let Some(v) = next_u32(&mut it) {
            sats.push(v);
        }
    }
    gps.used_sats = sats;

    gps.pdop = next_f64(&mut it).unwrap_or(gps.pdop);
    gps.hdop = next_f64(&mut it).unwrap_or(gps.hdop);
    gps.vdop = next_f64(&mut it).unwrap_or(gps.vdop);
}

// ---------------------------------------------------------------------------
// GSV: $..GSV,total_msgs,msg_num,sats_in_view,sat1_elev,azim,SNR,...,*cs
// ---------------------------------------------------------------------------

fn parse_gsv<'a>(mut it: impl Iterator<Item = &'a str>, gps: &mut GpsInfo) {
    let _total = next_u32(&mut it);
    let msg_num = next_u32(&mut it).unwrap_or(1);
    let sats_in_view = next_u32(&mut it).unwrap_or(0);

    if msg_num == 1 {
        gps.sats.clear();
    }
    gps.satellites_in_view = sats_in_view;

    // 每条语句最多 4 颗卫星
    for _ in 0..4 {
        let svid = match next_u32(&mut it) {
            Some(v) => v,
            None => break,
        };
        let elev = next_f64(&mut it).unwrap_or(0.0) as f32;
        let azim = next_f64(&mut it).unwrap_or(0.0) as f32;
        let snr = next_f64(&mut it).unwrap_or(0.0) as f32;
        gps.sats.push(Satellite {
            svid,
            elevation: elev,
            azimuth: azim,
            snr,
        });
    }
}

// VTG: $..VTG,track_t,track_m,speed_knots,speed_kmh,mode*cs
// 真北航向 / 磁北航向 / 地面速度（节）/ 地面速度（km/h）
fn parse_vtg<'a>(mut it: impl Iterator<Item = &'a str>, gps: &mut GpsInfo) {
    let track_t = next_f64(&mut it); // 真北航向
    let _t_label = next_str(&mut it); // "T"
    let track_m = next_f64(&mut it); // 磁北航向
    let _m_label = next_str(&mut it); // "M"
    let speed_knots = next_f64(&mut it); // 节
    let _n_label = next_str(&mut it); // "N"
    let speed_kmh_field = next_f64(&mut it); // km/h
    let _k_label = next_str(&mut it); // "K"

    if let Some(t) = track_t { gps.track_deg = t; }
    if let Some(s) = speed_kmh_field {
        gps.speed_kmh = s;
    } else if let Some(knots) = speed_knots {
        gps.speed_kmh = knots * 1.852;
    }
    // track_m 暂存到磁偏角字段（VTG 的磁航向 vs 真航向差值 ≈ 磁偏角）
    if let (Some(t), Some(m)) = (track_t, track_m) {
        gps.mag_var_deg = t - m;
    }
}

// GLL: $..GLL,lat,N,lon,E,time,status,mode*cs
// 地理定位 + UTC 时间 + 定位状态（A=有效, V=预警）
fn parse_gll<'a>(mut it: impl Iterator<Item = &'a str>, gps: &mut GpsInfo) {
    let raw_lat = it.next().unwrap_or("");
    let lat_ns = next_str(&mut it);
    let raw_lon = it.next().unwrap_or("");
    let lon_ew = next_str(&mut it);
    let time = next_str(&mut it);
    let status = next_str(&mut it); // A=有效, V=预警

    if let Some(lat) = nmea_latlon(raw_lat, lat_ns) { gps.latitude = lat; }
    if let Some(lon) = nmea_latlon(raw_lon, lon_ew) { gps.longitude = lon; }
    if !time.is_empty() { gps.time = time.to_string(); }
    gps.fix_valid = status == "A";
}

// ZDA: $..ZDA,time,day,month,year,tz_hour,tz_min*cs
// UTC 日期时间 + 本地时区偏移
fn parse_zda<'a>(mut it: impl Iterator<Item = &'a str>, gps: &mut GpsInfo) {
    let time = next_str(&mut it);
    let day = next_str(&mut it);
    let month = next_str(&mut it);
    let year = next_str(&mut it);
    if !time.is_empty() { gps.time = time.to_string(); }
    if !day.is_empty() && !month.is_empty() && !year.is_empty() {
        gps.date = format!("{}-{}-{}", year, month, day);
    }
}

// GST: $..GST,time,rms,semiaxis_major,semiaxis_minor,orientation,lat_stddev,lon_stddev,alt_stddev*cs
// 定位误差统计（标准差）
fn parse_gst<'a>(mut it: impl Iterator<Item = &'a str>, gps: &mut GpsInfo) {
    let _time = next_str(&mut it);
    let _rms = next_f64(&mut it);
    let _major = next_f64(&mut it);
    let _minor = next_f64(&mut it);
    let _orientation = next_f64(&mut it);
    gps.lat_stddev = next_f64(&mut it).unwrap_or(0.0);
    gps.lon_stddev = next_f64(&mut it).unwrap_or(0.0);
    // alt_stddev 暂不存（GpsInfo 无此字段）
}

// GBS: $..GBS,time,lat_err,lon_err,alt_err,svid,prob,est_bias,est_bias_dev*cs
// GNSS 故障检测——报告可疑故障卫星 svid
fn parse_gbs<'a>(mut it: impl Iterator<Item = &'a str>, gps: &mut GpsInfo) {
    let _time = next_str(&mut it);
    let _lat_err = next_f64(&mut it);
    let _lon_err = next_f64(&mut it);
    let _alt_err = next_f64(&mut it);
    gps.faulty_svid = next_u32(&mut it).unwrap_or(0);
}

// HDT: $..HDT,heading,T*cs
// 真航向（degrees True）
fn parse_hdt<'a>(mut it: impl Iterator<Item = &'a str>, gps: &mut GpsInfo) {
    if let Some(h) = next_f64(&mut it) {
        gps.track_deg = h;
    }
}

// VLW: $..VLW,water_total_nm,N,ground_total_nm,N,water_reset_nm,N,ground_reset_nm,N*cs
// 累计里程（全海里，ground_total 优先，water_total 兜底；1 nm = 1.852 km）
// 标准语句每值后跟单位 N；兼容无单位旧格式
fn parse_vlw<'a>(it: impl Iterator<Item = &'a str>, gps: &mut GpsInfo) {
    let vals = value_stream(it);
    let water_total_nm = vals.first().copied().flatten();
    let ground_total_nm = vals.get(1).copied().flatten();
    // 优先地面累计里程，其次水面累计里程
    let total_nm = ground_total_nm.or(water_total_nm);
    if let Some(nm) = total_nm {
        gps.trip_km = nm * 1.852;
    }
}

// MDA: $..MDA,pressure_inHg,I,pressure_bar,B,air_temp_C,C,water_temp_C,C,...*cs
// 气象数据——气压 + 气温；标准语句每值后跟单位字母（I/B/C），兼容无单位旧格式
fn parse_mda<'a>(it: impl Iterator<Item = &'a str>, gps: &mut GpsInfo) {
    let vals = value_stream(it);
    let pressure_inhg = vals.first().copied().flatten();
    let pressure_bar = vals.get(1).copied().flatten();
    let air_temp = vals.get(2).copied().flatten();
    if let Some(p) = pressure_bar {
        // bar → hPa（1 bar = 1000 hPa）
        gps.pressure_hpa = p * 1000.0;
    } else if let Some(inhg) = pressure_inhg {
        // inHg → hPa（1 inHg = 33.8639 hPa）
        gps.pressure_hpa = inhg * 33.8639;
    }
    if let Some(t) = air_temp {
        gps.temp_c = t;
    }
}

/// P1 #38：GPS 状态摘要——一行文本，供设置/GPS 面板显示。
/// 形如：`GPS：DGPS · 8 卫星 · HDOP 0.9 · 41.5m · 12.5 km/h · 45°`
pub fn gps_status_line(gps: &GpsInfo) -> String {
    let fix = match gps.fix_quality {
        0 => "无定位",
        1 => "GPS",
        2 => "DGPS",
        4 => "RTK Fix",
        5 => "RTK Float",
        _ => "未知",
    };
    // P1 #42：2D/3D 定位模式（来自 GSA mode2）
    let mode = match gps.fix_mode {
        2 => "2D",
        3 => "3D",
        _ => "",
    };
    let mode_str = if !mode.is_empty() {
        format!(" {}", mode)
    } else {
        String::new()
    };
    // P1 #42：导航模式（自主/差分/估算）
    let nav = match gps.nav_mode.as_str() {
        "A" => "自主",
        "D" => "差分",
        "E" => "估算",
        "N" => "无效",
        _ => "",
    };
    let nav_str = if !nav.is_empty() {
        format!(" · {}", nav)
    } else {
        String::new()
    };
    let sat_used = if gps.satellites_used > 0 {
        format!("{} 卫星", gps.satellites_used)
    } else {
        "无卫星".into()
    };
    let hdop = if gps.hdop > 0.0 {
        format!("HDOP {:.1}", gps.hdop)
    } else {
        "HDOP —".into()
    };
    // P1 #40：追加 PDOP/VDOP（来自 GSA）
    let pdop = if gps.pdop > 0.0 {
        format!(" · PDOP {:.1}", gps.pdop)
    } else {
        String::new()
    };
    let vdop = if gps.vdop > 0.0 {
        format!(" · VDOP {:.1}", gps.vdop)
    } else {
        String::new()
    };
    // P1 #42：定位误差标准差（来自 GST）
    let stddev = if gps.lat_stddev > 0.0 && gps.lon_stddev > 0.0 {
        format!(" · 误差 ±{:.1}m", gps.lat_stddev.max(gps.lon_stddev))
    } else {
        String::new()
    };
    let alt = if gps.altitude != 0.0 {
        format!("{:.0}m", gps.altitude)
    } else {
        "海拔 —".into()
    };
    let speed = if gps.speed_kmh > 0.1 {
        format!("{:.1} km/h", gps.speed_kmh)
    } else {
        "静止".into()
    };
    let track = if gps.track_deg > 0.0 {
        format!("{:.0}°", gps.track_deg)
    } else {
        "—".into()
    };
    // P1 #45：累计里程（VLW）
    let trip = if gps.trip_km > 0.0 {
        format!(" · 里程 {:.1} km", gps.trip_km)
    } else {
        String::new()
    };
    // P1 #45：气温（MDA）——排除默认 0 和明显异常值
    let temp = if gps.temp_c != 0.0 && gps.temp_c > -50.0 && gps.temp_c < 60.0 {
        format!(" · {:.0}°C", gps.temp_c)
    } else {
        String::new()
    };
    format!(
        "GPS：{}{}{} · {}{}{}{}{} · {} · {} · {}{}{}",
        fix, mode_str, nav_str, sat_used, hdop, pdop, vdop, stddev, alt, speed, track, trip, temp
    )
}

/// P1 #40：卫星 SNR 摘要——一行文本，供设置面板显示。
/// 形如：`卫星：8/12 视野 · 5 颗 SNR>30 · 3 颗 SNR>40`
pub fn satellite_summary(gps: &GpsInfo) -> String {
    if gps.sats.is_empty() && gps.satellites_in_view == 0 {
        return "无卫星数据".into();
    }
    let view = if gps.sats.is_empty() {
        format!("{} 视野", gps.satellites_in_view)
    } else {
        format!("{}/{} 视野", gps.used_sats.len(), gps.sats.len())
    };
    let snr30 = gps.sats.iter().filter(|s| s.snr >= 30.0).count();
    let snr40 = gps.sats.iter().filter(|s| s.snr >= 40.0).count();
    format!("卫星：{} · {} 颗 SNR>30 · {} 颗 SNR>40", view, snr30, snr40)
}

// ---------------------------------------------------------------------------
// 测试
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_gga_basic() {
        // 经纬度: 31°10.100' N, 121°30.500' E
        let line = "$GPGGA,123519,3110.100,N,12130.500,E,1,08,0.9,41.5,M,10.0,M,,*79\r\n";
        let mut gps = GpsInfo::default();
        parse_nmea(line, &mut gps);

        assert_eq!(gps.time, "123519");
        assert!((gps.latitude - 31.168333).abs() < 1e-5, "lat={}", gps.latitude);
        assert!((gps.longitude - 121.508333).abs() < 1e-5, "lon={}", gps.longitude);
        assert_eq!(gps.fix_quality, 1);
        assert_eq!(gps.satellites_used, 8);
        assert!((gps.hdop - 0.9).abs() < 1e-6);
        assert!((gps.altitude - 41.5).abs() < 1e-6);
    }

    #[test]
    fn test_gga_bad_checksum_ignored() {
        let line = "$GPGGA,123519,3110.100,N,12130.500,E,1,08,0.9,41.5,M,10.0,M,,*00\r\n";
        let mut gps = GpsInfo::default();
        parse_nmea(line, &mut gps);
        assert_eq!(gps.latitude, 0.0, "bad checksum should be ignored");
    }

    #[test]
    fn test_rmc_speed_and_valid() {
        // speed 5.5 knots -> 10.186 km/h
        let line = "$GPRMC,123519.00,A,3110.100,N,12130.500,E,5.5,45.0,051226,,,A*66\r\n";
        let mut gps = GpsInfo::default();
        parse_nmea(line, &mut gps);
        assert!(gps.fix_valid);
        assert!((gps.speed_kmh - 5.5 * 1.852).abs() < 1e-6);
        assert!((gps.track_deg - 45.0).abs() < 1e-6);
        assert_eq!(gps.date, "051226");
    }

    #[test]
    fn test_rmc_invalid_status() {
        let line = "$GPRMC,123519.00,V,3110.100,N,12130.500,E,5.5,45.0,051226,,,A*66\r\n";
        let mut gps = GpsInfo::default();
        parse_nmea(line, &mut gps);
        assert!(!gps.fix_valid);
    }

    #[test]
    fn test_gsa_used_sats() {
        let line = "$GPGSA,A,3,01,02,03,04,05,06,07,08,09,10,11,12,1.8,0.9,1.5*35\r\n";
        let mut gps = GpsInfo::default();
        parse_nmea(line, &mut gps);
        assert_eq!(gps.used_sats.len(), 12);
        assert_eq!(gps.used_sats[0], 1);
        assert_eq!(gps.used_sats[11], 12);
        assert!((gps.pdop - 1.8).abs() < 1e-6);
        assert!((gps.hdop - 0.9).abs() < 1e-6);
        assert!((gps.vdop - 1.5).abs() < 1e-6);
    }

    #[test]
    fn test_gsv_multiline() {
        // 总共 2 条消息, 共 8 颗卫星; 第一条消息 4 颗
        let msg1 = "$GPGSV,2,1,08,01,40,083,42,02,17,309,43,03,50,180,41,04,30,270,40*7F\r\n";
        let msg2 = "$GPGSV,2,2,08,05,10,120,35,06,22,200,38,07,33,300,30,08,45,40,45*44\r\n";
        let mut gps = GpsInfo::default();
        parse_nmea(msg1, &mut gps);
        parse_nmea(msg2, &mut gps);
        assert_eq!(gps.satellites_in_view, 8);
        assert_eq!(gps.sats.len(), 8);
        assert_eq!(gps.sats[0].svid, 1);
        assert_eq!(gps.sats[0].snr, 42.0);
        assert_eq!(gps.sats[7].svid, 8);
    }

    #[test]
    fn test_south_west_negative() {
        // 南半球 / 西经: -31.168333, -121.508333
        let line = "$GPGGA,123519,3110.100,S,12130.500,W,1,08,0.9,41.5,M,10.0,M,,*76\r\n";
        let mut gps = GpsInfo::default();
        parse_nmea(&line, &mut gps);
        assert!(gps.latitude < 0.0);
        assert!(gps.longitude < 0.0);
    }

    /// P1 #10：多星座 talker ID（GN/GA/GL）应正确识别语句类型
    #[test]
    fn test_multi_constellation_talker_ids() {
        // GN = 混合星座 (GPS+GLONASS+Galileo)
        let line = "$GNGGA,123519,3110.100,N,12130.500,E,1,08,0.9,41.5,M,10.0,M,,*67\r\n";
        let mut gps = GpsInfo::default();
        parse_nmea(line, &mut gps);
        assert_eq!(gps.time, "123519");
        assert_eq!(gps.fix_quality, 1);

        // GA = Galileo
        let line = "$GAGGA,123519,3110.100,N,12130.500,E,2,12,0.7,50.0,M,10.0,M,,*6B\r\n";
        parse_nmea(line, &mut gps);
        assert_eq!(gps.fix_quality, 2); // DGPS
        assert_eq!(gps.satellites_used, 12);
    }

    /// P1 #10：无定位（fix_quality=0）不应报错，经纬度保持旧值
    #[test]
    fn test_gga_no_fix() {
        // fix_quality=0 表示无效定位
        let line = "$GNGGA,123519,,,,,0,00,99.0,,,,,,,*47\r\n";
        let mut gps = GpsInfo::default();
        gps.latitude = 31.1; // 旧值
        gps.longitude = 121.5;
        parse_nmea(line, &mut gps);
        assert_eq!(gps.fix_quality, 0);
        assert_eq!(gps.satellites_used, 0);
        // 无 fix 时空经纬度字段，不应覆盖旧值
        assert!((gps.latitude - 31.1).abs() < 1e-9);
        assert!((gps.longitude - 121.5).abs() < 1e-9);
    }

    /// P1 #10：RMC 空速度（静止）应解析为 0，不 panic
    #[test]
    fn test_rmc_empty_speed() {
        // 静止状态：速度和航向为空
        let line = "$GNRMC,123519.00,A,3110.100,N,12130.500,E,,,051226,,,A*49\r\n";
        let mut gps = GpsInfo::default();
        parse_nmea(line, &mut gps);
        assert!(gps.fix_valid);
        assert_eq!(gps.speed_kmh, 0.0, "空速度应为 0");
        assert_eq!(gps.track_deg, 0.0);
    }

    /// P1 #10：GSV 中 SNR 为空（卫星不可用）应解析为 0
    #[test]
    fn test_gsv_empty_snr() {
        // 某些卫星 SNR 为空（刚进入视野）
        let line = "$GNGSV,1,1,03,01,40,083,,02,17,309,43,03,50,180,41*59\r\n";
        let mut gps = GpsInfo::default();
        parse_nmea(line, &mut gps);
        assert_eq!(gps.sats.len(), 3);
        assert_eq!(gps.sats[0].svid, 1);
        assert_eq!(gps.sats[0].snr, 0.0, "空 SNR 应为 0");
        assert_eq!(gps.sats[1].snr, 43.0);
    }

    /// P1 #38：VTG 语句解析——真航向/磁航向/地面速度
    #[test]
    fn test_vtg_basic() {
        // 无校验位后缀，parse_nmea 跳过校验
        let line = "$GNVTG,45.0,T,43.5,M,5.0,N,9.26,K,A\r\n";
        let mut gps = GpsInfo::default();
        parse_nmea(line, &mut gps);
        assert!((gps.track_deg - 45.0).abs() < 1e-6, "真航向应为 45°");
        assert!((gps.speed_kmh - 9.26).abs() < 1e-6, "km/h 字段优先");
        assert!((gps.mag_var_deg - 1.5).abs() < 1e-6, "磁偏角 = 45.0 - 43.5 = 1.5°");
    }

    /// P1 #38：VTG 无 km/h 字段时，用节 * 1.852 换算
    #[test]
    fn test_vtg_knots_fallback() {
        let line = "$GNVTG,90.0,T,88.0,M,10.0,N,,A\r\n";
        let mut gps = GpsInfo::default();
        parse_nmea(line, &mut gps);
        assert!((gps.track_deg - 90.0).abs() < 1e-6);
        assert!((gps.speed_kmh - 18.52).abs() < 1e-6, "10 节 * 1.852 = 18.52 km/h");
    }

    /// P1 #38：GPS 状态摘要行格式化
    #[test]
    fn test_gps_status_line() {
        let mut gps = GpsInfo::default();
        gps.fix_quality = 2; // DGPS
        gps.satellites_used = 8;
        gps.hdop = 0.9;
        gps.altitude = 41.5;
        gps.speed_kmh = 12.5;
        gps.track_deg = 45.0;
        let line = gps_status_line(&gps);
        assert!(line.contains("DGPS"), "应含 DGPS: {}", line);
        assert!(line.contains("8 卫星"), "应含卫星数: {}", line);
        assert!(line.contains("HDOP 0.9"), "应含 HDOP: {}", line);
        assert!(line.contains("42"), "应含海拔(41.5→42m): {}", line);
        assert!(line.contains("12.5"), "应含速度: {}", line);
        assert!(line.contains("45°"), "应含航向: {}", line);
    }

    /// P1 #38：无定位时状态摘要行应显示「无定位」
    #[test]
    fn test_gps_status_line_no_fix() {
        let gps = GpsInfo::default();
        let line = gps_status_line(&gps);
        assert!(line.contains("无定位"), "应含无定位: {}", line);
        assert!(line.contains("无卫星"), "应含无卫星: {}", line);
    }

    /// P1 #40：GLL 语句解析
    #[test]
    fn test_gll_basic() {
        let line = "$GNGLL,3110.100,N,12130.500,E,123519,A\r\n";
        let mut gps = GpsInfo::default();
        parse_nmea(line, &mut gps);
        assert!((gps.latitude - 31.168333).abs() < 1e-5, "lat={}", gps.latitude);
        assert!((gps.longitude - 121.508333).abs() < 1e-5, "lon={}", gps.longitude);
        assert!(gps.fix_valid, "GLL A 状态应有效");
        assert_eq!(gps.time, "123519");
    }

    /// P1 #40：GLL 预警状态应设 fix_valid=false
    #[test]
    fn test_gll_warning_status() {
        let line = "$GNGLL,3110.100,N,12130.500,E,123519,V\r\n";
        let mut gps = GpsInfo::default();
        gps.fix_valid = true; // 旧值
        parse_nmea(line, &mut gps);
        assert!(!gps.fix_valid, "GLL V 状态应预警");
    }

    /// P1 #40：ZDA 语句解析日期
    #[test]
    fn test_zda_basic() {
        let line = "$GNZDA,123519.00,05,12,2026,08,00\r\n";
        let mut gps = GpsInfo::default();
        parse_nmea(line, &mut gps);
        assert_eq!(gps.time, "123519.00");
        assert_eq!(gps.date, "2026-12-05");
    }

    /// P1 #40：卫星 SNR 摘要格式化
    #[test]
    fn test_satellite_summary() {
        let mut gps = GpsInfo::default();
        gps.used_sats = vec![1, 2, 3];
        gps.sats = vec![
            Satellite { svid: 1, elevation: 40.0, azimuth: 83.0, snr: 45.0 },
            Satellite { svid: 2, elevation: 17.0, azimuth: 309.0, snr: 35.0 },
            Satellite { svid: 3, elevation: 50.0, azimuth: 180.0, snr: 25.0 },
        ];
        let summary = satellite_summary(&gps);
        assert!(summary.contains("3/3 视野"), "应含 used/view: {}", summary);
        assert!(summary.contains("2 颗 SNR>30"), "应含 SNR>30 计数: {}", summary);
        assert!(summary.contains("1 颗 SNR>40"), "应含 SNR>40 计数: {}", summary);
    }

    /// P1 #40：无卫星时摘要行应显示「无卫星数据」
    #[test]
    fn test_satellite_summary_empty() {
        let gps = GpsInfo::default();
        let summary = satellite_summary(&gps);
        assert!(summary.contains("无卫星数据"), "应含无卫星数据: {}", summary);
    }

    /// P1 #41：GSA 3D 定位模式
    #[test]
    fn test_gsa_3d_mode() {
        let line = "$GNGSA,A,3,01,02,03,04,05,06,07,08,09,10,11,12,1.2,0.9,0.8\r\n";
        let mut gps = GpsInfo::default();
        parse_nmea(line, &mut gps);
        assert_eq!(gps.fix_mode, 3, "mode2=3 应为 3D");
        assert_eq!(gps.used_sats.len(), 12);
        assert!((gps.pdop - 1.2).abs() < 1e-6);
    }

    /// P1 #41：RMC mode 字段（差分模式）
    #[test]
    fn test_rmc_dgps_mode() {
        let line = "$GNRMC,123519.00,A,3110.100,N,12130.500,E,5.5,45.0,051226,,,D\r\n";
        let mut gps = GpsInfo::default();
        parse_nmea(line, &mut gps);
        assert_eq!(gps.nav_mode, "D", "mode=D 应为差分");
    }

    /// P1 #41：GST 定位误差统计
    #[test]
    fn test_gst_basic() {
        let line = "$GNGST,123519.00,1.2,1.5,1.0,30.0,0.8,0.6,1.0\r\n";
        let mut gps = GpsInfo::default();
        parse_nmea(line, &mut gps);
        assert!((gps.lat_stddev - 0.8).abs() < 1e-6, "lat_stddev=0.8m");
        assert!((gps.lon_stddev - 0.6).abs() < 1e-6, "lon_stddev=0.6m");
    }

    /// P1 #10：完整 NMEA 句子流（GGA+RMC+GSA+GSV 组合）应正确合并
    #[test]
    fn test_full_sentence_stream() {
        let gga = "$GNGGA,092500.00,3110.100,N,12130.500,E,1,08,0.9,41.5,M,10.0,M,,*4A\r\n";
        let rmc = "$GNRMC,092500.00,A,3110.100,N,12130.500,E,5.5,45.0,051226,,,A*7B\r\n";
        let gsa = "$GNGSA,A,3,01,02,03,04,05,06,07,08,,,,,1.8,0.9,1.5*20\r\n";
        let gsv = "$GNGSV,1,1,08,01,40,083,42,02,17,309,43,03,50,180,41,04,30,270,40*62\r\n";
        let mut gps = GpsInfo::default();
        for line in [gga, rmc, gsa, gsv] {
            parse_nmea(line, &mut gps);
        }
        // GGA
        assert_eq!(gps.fix_quality, 1);
        assert_eq!(gps.satellites_used, 8);
        // RMC
        assert!(gps.fix_valid);
        assert!((gps.speed_kmh - 5.5 * 1.852).abs() < 1e-6);
        // GSA
        assert_eq!(gps.used_sats.len(), 8);
        assert!((gps.pdop - 1.8).abs() < 1e-6);
        // GSV
        assert_eq!(gps.satellites_in_view, 8);
        assert_eq!(gps.sats.len(), 4);
    }

    /// P1 #42：GBS 语句解析——可疑故障卫星 svid
    #[test]
    fn test_gbs_basic() {
        let line = "$GNGBS,123519.00,0.8,0.6,1.0,03,0.00,1.5,0.5\r\n";
        let mut gps = GpsInfo::default();
        parse_nmea(line, &mut gps);
        assert_eq!(gps.faulty_svid, 3, "svid=03 应为 3");
    }

    /// P1 #42：GBS svid 为空时保持默认 0
    #[test]
    fn test_gbs_empty_svid() {
        let line = "$GNGBS,123519.00,0.8,0.6,1.0,,0.00,1.5,0.5\r\n";
        let mut gps = GpsInfo::default();
        gps.faulty_svid = 5; // 旧值
        parse_nmea(line, &mut gps);
        assert_eq!(gps.faulty_svid, 0, "空 svid 应重置为 0");
    }

    /// P1 #42：gps_status_line 增强版——2D/3D + 导航模式 + 定位误差
    #[test]
    fn test_gps_status_line_full() {
        let mut gps = GpsInfo::default();
        gps.fix_quality = 2; // DGPS
        gps.fix_mode = 3;    // 3D
        gps.nav_mode = "D".into(); // 差分
        gps.lat_stddev = 0.8;
        gps.lon_stddev = 0.6;
        gps.satellites_used = 8;
        gps.hdop = 0.9;
        gps.pdop = 1.2;
        gps.vdop = 0.8;
        gps.altitude = 41.5;
        gps.speed_kmh = 12.5;
        gps.track_deg = 45.0;
        let line = gps_status_line(&gps);
        assert!(line.contains("3D"), "应含 3D 定位模式: {}", line);
        assert!(line.contains("差分"), "应含差分导航模式: {}", line);
        assert!(line.contains("误差 ±0.8m"), "应含定位误差: {}", line);
        assert!(line.contains("PDOP 1.2"), "应含 PDOP: {}", line);
        assert!(line.contains("VDOP 0.8"), "应含 VDOP: {}", line);
    }

    /// P1 #44：HDT 真航向语句解析
    #[test]
    fn test_hdt_basic() {
        let line = "$GNHDT,45.0,T\r\n";
        let mut gps = GpsInfo::default();
        parse_nmea(line, &mut gps);
        assert!((gps.track_deg - 45.0).abs() < 1e-6, "真航向应为 45°");
    }

    /// P1 #44：VLW 累计里程（标准单位格式：water_total,N,ground_total,N,...）
    #[test]
    fn test_vlw_basic() {
        let line = "$GNVLW,0.5,N,10.0,N,0.2,N,0.3,N\r\n";
        let mut gps = GpsInfo::default();
        parse_nmea(line, &mut gps);
        assert!((gps.trip_km - 10.0 * 1.852).abs() < 1e-6, "10 海里 = 18.52 km");
    }

    /// P1 #44：VLW ground_total 为空时用 water_total 兜底
    #[test]
    fn test_vlw_water_fallback() {
        let line = "$GNVLW,10.0,N,,N,,N,,N\r\n";
        let mut gps = GpsInfo::default();
        parse_nmea(line, &mut gps);
        assert!((gps.trip_km - 10.0 * 1.852).abs() < 1e-6, "water_total 兜底");
    }

    /// P2：VLW 无单位旧格式仍兼容
    #[test]
    fn test_vlw_legacy_without_units() {
        let line = "$GNVLW,0.5,8.0,0.5,10.0\r\n";
        let mut gps = GpsInfo::default();
        parse_nmea(line, &mut gps);
        assert!((gps.trip_km - 8.0 * 1.852).abs() < 1e-6, "ground_total 8 海里");
    }

    /// P1 #44：MDA 气象数据——标准单位格式（pressure_inHg,I,pressure_bar,B,air_temp_C,C）
    #[test]
    fn test_mda_basic() {
        let line = "$GNMDA,29.92,I,1.013,B,25.0,C,,,,,,,,,,,,,,,\r\n";
        let mut gps = GpsInfo::default();
        parse_nmea(line, &mut gps);
        assert!((gps.pressure_hpa - 1013.0).abs() < 1.0, "气压应为 1013 hPa");
        assert!((gps.temp_c - 25.0).abs() < 1e-6, "气温应为 25°C");
    }

    /// P1 #44：MDA 无 bar 字段时用 inHg 换算（bar 字段空但保留单位 B）
    #[test]
    fn test_mda_inhg_fallback() {
        let line = "$GNMDA,29.92,I,,B,25.0,C,,,,,,,,,,,,,,,\r\n";
        let mut gps = GpsInfo::default();
        parse_nmea(line, &mut gps);
        assert!((gps.pressure_hpa - 29.92 * 33.8639).abs() < 1.0, "inHg → hPa 换算");
        assert!((gps.temp_c - 25.0).abs() < 1e-6);
    }

    /// P2：MDA 无单位旧格式仍兼容
    #[test]
    fn test_mda_legacy_without_units() {
        let line = "$GNMDA,29.92,1.013,25.0,,,,,,,\r\n";
        let mut gps = GpsInfo::default();
        parse_nmea(line, &mut gps);
        assert!((gps.pressure_hpa - 1013.0).abs() < 1.0);
        assert!((gps.temp_c - 25.0).abs() < 1e-6);
    }

    /// P1 #45：gps_status_line 显示里程和气温
    #[test]
    fn test_gps_status_line_trip_temp() {
        let mut gps = GpsInfo::default();
        gps.fix_quality = 1; // GPS
        gps.satellites_used = 8;
        gps.hdop = 0.9;
        gps.altitude = 41.5;
        gps.speed_kmh = 12.5;
        gps.track_deg = 45.0;
        gps.trip_km = 18.52;  // VLW
        gps.temp_c = 25.0;     // MDA
        let line = gps_status_line(&gps);
        assert!(line.contains("里程 18.5 km"), "应含里程: {}", line);
        assert!(line.contains("25°C"), "应含气温: {}", line);
    }

    /// P1 #45：gps_status_line 无里程/气温时不显示
    #[test]
    fn test_gps_status_line_no_trip_temp() {
        let mut gps = GpsInfo::default();
        gps.fix_quality = 1;
        gps.satellites_used = 8;
        gps.hdop = 0.9;
        gps.altitude = 41.5;
        gps.speed_kmh = 12.5;
        gps.track_deg = 45.0;
        // trip_km = 0, temp_c = 0（默认）
        let line = gps_status_line(&gps);
        assert!(!line.contains("里程"), "不应含里程: {}", line);
        assert!(!line.contains("°C"), "不应含气温: {}", line);
    }
}
