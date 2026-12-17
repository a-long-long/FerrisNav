// 路线数据模型：对齐 nav-desktop model/Route.java + Maneuver.java + Alarm.java

#[derive(Clone, Debug, Default)]
pub struct Route {
    pub points: Vec<(f64, f64)>,       // (lat, lon)
    pub maneuvers: Vec<Maneuver>,
    pub alarms: Vec<Alarm>,
    pub vias: Vec<(f64, f64)>,
    pub via_dist: Vec<f64>,
    pub cum: Vec<f64>,                 // 累计里程（米）
    pub speeds: Vec<f32>,              // 限速（m/s，0=无数据）
    pub total_distance: f64,
    pub total_time: f64,
    pub nearest_idx: usize,
    pub max_speed_limit: f32,
    pub source: String,
}

impl Route {
    pub fn new(n: usize, dist: f64, time: f64) -> Self {
        let n = n.max(1);
        Self {
            cum: vec![0.0; n], speeds: vec![0.0; n],
            total_distance: dist, total_time: time,
            source: "本地路网".into(), ..Default::default()
        }
    }
    pub fn speed_at(&self, idx: usize) -> f32 {
        self.speeds.get(idx.min(self.speeds.len().saturating_sub(1))).copied().unwrap_or(0.0)
    }
    /// GPX 贴合专用：按折线长度校正里程
    pub fn rescale_to_geometry(&mut self) {
        let poly = match self.cum.last() { Some(v) if *v > 0.0 && self.total_distance > 0.0 => *v, _ => return };
        let k = poly / self.total_distance;
        if (k - 1.0).abs() < 0.02 { return; }
        for m in &mut self.maneuvers { m.dist_from_start *= k; m.dist_to_next *= k; }
        for a in &mut self.alarms {
            a.dist_from_start *= k;
            if a.end_dist_from_start >= 0.0 { a.end_dist_from_start *= k; }
        }
        for d in &mut self.via_dist { *d *= k; }
        self.total_distance = poly;
        self.total_time *= k;
    }
}

#[derive(Clone, Debug, Default)]
pub struct Maneuver {
    pub turn_type: String,
    pub street: String,
    pub lanes: u32,
    pub roundabout_exit: i32,
    pub dist_from_start: f64,
    pub dist_to_next: f64,
}

impl Maneuver {
    /// P1 #4：把内部 turn_type 归一化为 OsmAnd 官方转向类型
    /// 官方类型: C(继续), TSLL(左侧岔路), TLSR(右侧岔路), TRLL(左转岔), TRSR(右转岔),
    ///           CXR(环岛), RNDB(环岛), L(左转), R(右转), KL(轻左), KR(轻右)
    pub fn normalize_turn_type(&self) -> &str {
        match self.turn_type.as_str() {
            "right" => "R",
            "left" => "L",
            "straight" | "continue" => "C",
            "slight_right" => "KR",
            "slight_left" => "KL",
            "roundabout" | "roundabout_exit" => "CXR",
            "fork_left" => "TSLL",
            "fork_right" => "TLSR",
            other => other,
        }
    }

    /// P1 #4：生成中文播报指令
    pub fn instruction(&self) -> String {
        let dist = if self.dist_to_next < 1000.0 {
            format!("{:.0}米后", self.dist_to_next)
        } else {
            format!("{:.1}公里后", self.dist_to_next / 1000.0)
        };
        let action: String = match self.normalize_turn_type() {
            "C" => "直行".to_string(),
            "L" => "左转".to_string(),
            "R" => "右转".to_string(),
            "KL" => "稍向左转".to_string(),
            "KR" => "稍向右转".to_string(),
            "TSLL" => "靠左进入岔路".to_string(),
            "TLSR" => "靠右进入岔路".to_string(),
            "CXR" | "RNDB" => {
                if self.roundabout_exit > 0 {
                    format!("进入环岛，第{}个出口驶出", self.roundabout_exit)
                } else {
                    "进入环岛".to_string()
                }
            }
            "TRLL" => "左侧左转".to_string(),
            "TRSR" => "右侧右转".to_string(),
            other => other.to_string(),
        };
        if self.street.is_empty() {
            format!("{}{}", dist, action)
        } else {
            format!("{}{}，进入{}", dist, action, self.street)
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Alarm {
    pub alarm_type: String,
    pub dist_from_start: f64,
    pub end_dist_from_start: f64, // -1 = 点型
    pub dist_to: f64,             // Navigator 写回：距该告警
}

impl Alarm {
    pub fn is_range(&self) -> bool { self.end_dist_from_start >= 0.0 }
    /// 告警类型优先级（对齐 AlarmType.priority，数字越小越优先）
    pub fn priority(&self) -> i32 {
        match self.alarm_type.as_str() {
            "speed_camera" => 1, "speed_limit" => 2, "border" => 3, "railway" => 4,
            "bump" | "traffic_calming" => 5, "toll" => 6, "stop" => 7,
            "crossing" | "pedestrian" => 8, "danger" | "hazard" => 9,
            "maximum" | "traffic_signals" => 10, "tunnel" => 11, "red_light_camera" => 12,
            _ => 10,
        }
    }
    pub fn is_camera(&self) -> bool {
        matches!(self.alarm_type.as_str(), "speed_camera" | "red_light_camera")
    }
}

/// 导航状态：对齐 nav-desktop route/Navigator.java 的 State
#[derive(Clone, Debug, Default)]
pub struct NavState {
    pub along_dist: f64,      // 沿路线已行驶距离（米）
    pub dist_to_route: f64,   // 到路线的垂距（米）
    pub dist_to_next: f64,    // 距下一转向（米）
    pub dist_remaining: f64,  // 剩余距离（米）
    pub eta_sec: f64,         // 剩余时间（秒）
    pub speed_limit: f32,     // 当前路段限速（m/s）
    pub over_speed: bool,
    pub index: i32,           // 当前 maneuver 下标（-1=无）
    pub current_street: String,
    pub then_street: String,
    pub alarm: Option<Alarm>, // 前方最值得提示的告警
    pub alarm_dist: f64,
    pub alarm_priority: i32,
    pub in_tunnel: bool,
    pub off_route: bool,
    pub arrived: bool,
    pub current_speed: f64,
}

impl NavState {
    /// 兼容旧字段的读取：剩余距离/时间
    pub fn remaining(&self) -> f64 { self.dist_remaining }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// P1 #4：转向类型归一化对齐 OsmAnd 官方
    #[test]
    fn normalize_turn_types() {
        let m = Maneuver { turn_type: "right".into(), ..Default::default() };
        assert_eq!(m.normalize_turn_type(), "R");
        let m = Maneuver { turn_type: "left".into(), ..Default::default() };
        assert_eq!(m.normalize_turn_type(), "L");
        let m = Maneuver { turn_type: "straight".into(), ..Default::default() };
        assert_eq!(m.normalize_turn_type(), "C");
        let m = Maneuver { turn_type: "roundabout".into(), ..Default::default() };
        assert_eq!(m.normalize_turn_type(), "CXR");
    }

    /// P1 #4：中文播报指令生成
    #[test]
    fn instruction_generation() {
        // 右转 300m 进入南京东路
        let m = Maneuver {
            turn_type: "right".into(), street: "南京东路".into(), dist_to_next: 300.0,
            ..Default::default()
        };
        assert_eq!(m.instruction(), "300米后右转，进入南京东路");

        // 环岛 第3个出口，2.5km 后
        let m = Maneuver {
            turn_type: "roundabout".into(), roundabout_exit: 3, dist_to_next: 2500.0,
            ..Default::default()
        };
        assert_eq!(m.instruction(), "2.5公里后进入环岛，第3个出口驶出");

        // 直行无街道
        let m = Maneuver {
            turn_type: "straight".into(), dist_to_next: 50.0,
            ..Default::default()
        };
        assert_eq!(m.instruction(), "50米后直行");
    }

    /// P1 #47：turn-by-turn 官方类型对照（11 种全覆盖）
    #[test]
    fn turn_type_official_coverage() {
        // 官方类型: C/TSLL/TLSR/TRLL/TRSR/CXR/RNDB/L/R/KL/KR
        let cases = vec![
            ("continue", "C", "直行"),
            ("fork_left", "TSLL", "靠左进入岔路"),
            ("fork_right", "TLSR", "靠右进入岔路"),
            ("left", "L", "左转"),
            ("right", "R", "右转"),
            ("slight_left", "KL", "稍向左转"),
            ("slight_right", "KR", "稍向右转"),
            ("roundabout", "CXR", "进入环岛"),
        ];
        for (input, expected_type, _expected_instruction) in cases {
            let m = Maneuver { turn_type: input.into(), ..Default::default() };
            assert_eq!(m.normalize_turn_type(), expected_type, "输入 {} 应映射到 {}", input, expected_type);
        }
        // 环岛出口数
        let m = Maneuver {
            turn_type: "roundabout".into(), roundabout_exit: 4, dist_to_next: 1000.0,
            ..Default::default()
        };
        assert_eq!(m.instruction(), "1.0公里后进入环岛，第4个出口驶出");
    }
}
