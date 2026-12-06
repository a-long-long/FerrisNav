// 昼夜模式判定：auto 按本地时间（UTC + 可配置时区）18:00–06:00 视为夜间。
// 对齐 nav-desktop 的 DayNightMode，但用简化时段代替精确日出日落计算。

use std::time::{SystemTime, UNIX_EPOCH};

/// 当前本地小时（0..24），按配置时区偏移
pub fn local_hour(tz_offset_hours: i32) -> u32 {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH)
        .unwrap_or_default().as_secs();
    (((secs / 3600) as i64 + tz_offset_hours as i64).rem_euclid(24)) as u32
}

/// 该小时是否夜间
pub fn is_night_hour(hour: u32) -> bool { hour >= 18 || hour < 6 }

/// 按设置判定是否夜间：day/night 强制，auto 按真日出日落
pub fn is_night(setting: &str, tz_offset_hours: i32) -> bool {
    match setting {
        "day" => false,
        "night" => true,
        _ => is_night_at(lat_hint(), tz_offset_hours, local_hour(tz_offset_hours)),
    }
}

/// 进程内可由 UI 写入的纬度提示（用于日出日落计算；默认北京纬度）
static LAT_HINT: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(39_9040);
pub fn set_lat(lat: f64) { LAT_HINT.store((lat * 1000.0) as i32, std::sync::atomic::Ordering::Relaxed); }
fn lat_hint() -> f64 { LAT_HINT.load(std::sync::atomic::Ordering::Relaxed) as f64 / 1000.0 }

/// NOAA 简化日出日落：返回本地小时 [0,24)，极昼/极夜回退到 6/18
pub fn sunrise_sunset_hours(lat_deg: f64, day_of_year: u32, tz_offset_hours: i32) -> (f64, f64) {
    let lat = lat_deg.to_radians();
    let decl = 23.44f64.to_radians() * (360.0 * (day_of_year as f64 - 81.0) / 365.0).to_radians().sin();
    let cos_h = (-0.833f64.to_radians().sin() - lat.sin() * decl.sin()) / (lat.cos() * decl.cos()).max(1e-6);
    if cos_h <= -1.0 { return (0.0, 24.0); } // 极昼
    if cos_h >= 1.0 { return (12.0, 12.0); } // 极夜
    let hour_angle = cos_h.acos().to_degrees() / 15.0;
    let noon_utc = 12.0 - lon_to_tz_offset(tz_offset_hours) as f64 / 15.0;
    let sunrise = (noon_utc - hour_angle + tz_offset_hours as f64).rem_euclid(24.0);
    let sunset = (noon_utc + hour_angle + tz_offset_hours as f64).rem_euclid(24.0);
    (sunrise, sunset)
}

/// 时区偏移 → 该时区中央经线（近似，用 tz 作为经度中心）
fn lon_to_tz_offset(tz: i32) -> i32 { tz * 15 }

/// 当前时刻是否夜间（自动模式核心）
pub fn is_night_at(lat: f64, tz: i32, hour: u32) -> bool {
    let doy = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default().as_secs() / 86400 % 365 + 1;
    let (rise, set) = sunrise_sunset_hours(lat, doy as u32, tz);
    let h = hour as f64;
    if rise < set { h < rise || h >= set } else { h < rise && h >= set }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hour_thresholds() {
        assert!(is_night_hour(0));
        assert!(is_night_hour(5));
        assert!(!is_night_hour(6));
        assert!(!is_night_hour(17));
        assert!(is_night_hour(18));
        assert!(is_night_hour(23));
    }

    #[test]
    fn explicit_modes() {
        assert!(!is_night("day", 8));
        assert!(is_night("night", 8));
    }

    #[test]
    fn sunrise_sunset_seasonal() {
        // 北京（40°N）夏季昼长 > 冬季；UTC+8
        let (sr, ss) = sunrise_sunset_hours(39.9, 172, 8); // 6月21日
        let daylen_summer = if ss > sr { ss - sr } else { 24.0 - sr + ss };
        let (sr2, ss2) = sunrise_sunset_hours(39.9, 355, 8); // 12月21日
        let daylen_winter = if ss2 > sr2 { ss2 - sr2 } else { 24.0 - sr2 + ss2 };
        assert!(daylen_summer > daylen_winter + 3.0,
            "夏 {}h 冬 {}h", daylen_summer, daylen_winter);
        assert!(daylen_summer > 13.0 && daylen_summer < 17.0);
        assert!(daylen_winter > 8.0 && daylen_winter < 12.0);
    }

    #[test]
    fn polar_day_night() {
        let (sr, ss) = sunrise_sunset_hours(80.0, 172, 0);
        assert_eq!((sr, ss), (0.0, 24.0)); // 极昼
        let (sr, ss) = sunrise_sunset_hours(80.0, 355, 0);
        assert_eq!((sr, ss), (12.0, 12.0)); // 极夜
    }

    #[test]
    fn local_hour_range() {
        for tz in [-12, 0, 8, 14] {
            let h = local_hour(tz);
            assert!(h < 24);
        }
    }
}
