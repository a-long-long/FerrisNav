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

/// 按设置判定是否夜间：day/night 强制，auto 按本地时间
pub fn is_night(setting: &str, tz_offset_hours: i32) -> bool {
    match setting {
        "day" => false,
        "night" => true,
        _ => is_night_hour(local_hour(tz_offset_hours)),
    }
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
    fn local_hour_range() {
        for tz in [-12, 0, 8, 14] {
            let h = local_hour(tz);
            assert!(h < 24);
        }
    }
}
