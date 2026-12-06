// 单位换算与格式化：对齐 nav-desktop core/Units.java
// 单位制：METRIC / IMPERIAL / NAUTICAL

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Units { Metric, Imperial, Nautical }

impl Units {
    pub fn from_str(s: &str) -> Self {
        match s {
            "IMPERIAL" => Units::Imperial,
            "NAUTICAL" => Units::Nautical,
            _ => Units::Metric,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self { Units::Metric => "METRIC", Units::Imperial => "IMPERIAL", Units::Nautical => "NAUTICAL" }
    }
}

pub fn format_distance(meters: f64, u: Units) -> String {
    match u {
        Units::Metric => if meters < 1000.0 {
            format!("{:.0} m", meters)
        } else {
            format!("{:.1} km", meters / 1000.0)
        },
        Units::Imperial => {
            let ft = meters * 3.28084;
            if ft < 5280.0 { format!("{:.0} ft", ft) } else { format!("{:.1} mi", ft / 5280.0) }
        }
        Units::Nautical => {
            let nm = meters / 1852.0;
            if nm < 1.0 { format!("{:.0} m", meters) } else { format!("{:.1} nm", nm) }
        }
    }
}

pub fn format_speed(mps: f64, u: Units) -> String {
    match u {
        Units::Metric => format!("{:.0} km/h", mps * 3.6),
        Units::Imperial => format!("{:.0} mph", mps * 2.23694),
        Units::Nautical => format!("{:.0} kn", mps * 1.94384),
    }
}

/// 语音播报用的距离文案（对齐 Units.spoken 的简化版）
pub fn spoken_distance(meters: f64, u: Units) -> String {
    match u {
        Units::Metric => if meters < 1000.0 {
            format!("{} 米", meters.round() as i32)
        } else {
            format!("{} 公里", (meters / 1000.0).round() as i32)
        },
        Units::Imperial => {
            let ft = meters * 3.28084;
            if ft < 5280.0 { format!("{} 英尺", ft.round() as i32) } else { format!("{} 英里", (ft / 5280.0).round() as i32) }
        }
        Units::Nautical => format!("{} 海里", (meters / 1852.0).round() as i32),
    }
}
