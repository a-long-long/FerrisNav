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
