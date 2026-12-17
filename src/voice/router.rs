// 导航播报逻辑：对齐 nav-desktop route/VoiceRouter.java
// 分级转向提示、限速/超速、告警、偏航、到达，含冷却与去重。

use crate::core::units::{spoken_distance, Units};
use crate::model::route::{Alarm, Maneuver, NavState, Route};
use crate::voice::tts::VoicePlayer;
use std::collections::HashMap;
use std::time::Instant;

const NEAR: &[f64] = &[800.0, 350.0, 120.0];       // 普通道路分级（米）
const FAST: &[f64] = &[2000.0, 1000.0, 400.0, 120.0]; // 快速路分级
const NOW_M: f64 = 70.0;                            // "现在"阈值
const ARRIVE_ANNOUNCE_M: f64 = 200.0;               // 即将到达提示
const COOLDOWN_LIMIT: u64 = 60;                     // 限速冷却秒
const COOLDOWN_OVERSPEED: u64 = 45;                 // 超速冷却秒
const COOLDOWN_ARRIVAL: u64 = 60;                   // 到达冷却秒
const DEDUP_SEC: u64 = 15;                          // 同文案去重秒

pub struct VoiceRouter {
    player: VoicePlayer,
    units: Units,
    last_stage: usize,
    last_maneuver_idx: usize,
    last_limit: u32,
    last_limit_at: Option<Instant>,
    last_overspeed_at: Option<Instant>,
    last_arrival_at: Option<Instant>,
    alarm_stages: HashMap<usize, usize>,
    last_say: HashMap<String, Instant>,
    last_say_at: Option<Instant>,
    off_ticks: u32,
    last_recalc_at: Option<Instant>,
}

impl VoiceRouter {
    pub fn new(player: VoicePlayer, units: Units) -> Self {
        Self {
            player, units,
            last_stage: 0, last_maneuver_idx: usize::MAX,
            last_limit: 0, last_limit_at: None, last_overspeed_at: None, last_arrival_at: None,
            alarm_stages: HashMap::new(), last_say: HashMap::new(), last_say_at: None,
            off_ticks: 0, last_recalc_at: None,
        }
    }

    /// 去重播报（对齐 VoiceRouter.say）
    fn say(&mut self, text: &str) {
        let now = Instant::now();
        if let Some(t) = self.last_say.get(text) {
            if now.duration_since(*t).as_secs() < DEDUP_SEC { return; }
        }
        self.last_say.insert(text.to_string(), now);
        self.last_say_at = Some(now);
        self.player.say(text);
    }

    /// 每 tick 调用（对齐 VoiceRouter.update）
    pub fn update(&mut self, route: &Route, state: &NavState, remaining: f64, speed_mps: f64) {
        if !self.player.is_enabled() { return; }

        // 1. 转向提示：按 NavState.index 取下一转向（默认 0 兼容未推进状态）
        let next_idx = if state.index >= 0 { state.index as usize } else { 0 };
        if let Some(m) = route.maneuvers.get(next_idx).or_else(|| route.maneuvers.first()) {
            let idx = next_idx;
            if idx != self.last_maneuver_idx {
                self.last_maneuver_idx = idx;
                self.last_stage = 0;
            }
            let stages = if is_fast(state, m) { FAST } else { NEAR };
            let dist = state.dist_to_next;
            let mut reached = 0;
            for (i, &t) in stages.iter().enumerate() {
                if dist <= t { reached = i + 1; }
            }
            if reached > self.last_stage && reached > 0 {
                self.last_stage = reached;
                let after = route.maneuvers.get(idx + 1);
                let text = self.turn_phrase(m, dist, after);
                self.say(&text);
            }
        }

        // 2. 限速 / 超速
        let limit_kmh = (state.speed_limit * 3.6).round() as u32;
        if limit_kmh > 0 {
            let rounded = (limit_kmh / 5) * 5;
            let elapsed = self.last_limit_at.map(|t| t.elapsed().as_secs()).unwrap_or(u64::MAX);
            if self.last_limit == 0 {
                self.last_limit = rounded; // 首次只记录不播
            } else if rounded != self.last_limit && elapsed >= COOLDOWN_LIMIT {
                self.last_limit = rounded;
                self.last_limit_at = Some(Instant::now());
                self.say(&format!("前方限速 {} 公里每小时", rounded));
            }
            if speed_mps > state.speed_limit as f64 + 10.0 / 3.6 {
                let can = self.last_overspeed_at.map(|t| t.elapsed().as_secs() >= COOLDOWN_OVERSPEED).unwrap_or(true);
                if can {
                    self.last_overspeed_at = Some(Instant::now());
                    self.say(&format!("您已超速，当前限速 {} 公里每小时", rounded));
                }
            }
        }

        // 3. 告警（对齐 VoiceRouter.alarm）：按距当前位置的距离分级，通过后重置状态
        for (i, a) in route.alarms.iter().enumerate() {
            let dist = a.dist_from_start - state.along_dist;
            if dist < 0.0 || dist > 1500.0 {
                // 已通过或超出播报范围：清除阶段记忆，避免再次接近时无法播报
                self.alarm_stages.remove(&i);
                continue;
            }
            let stage = if dist <= NOW_M { 2 } else { 1 };
            let prev = self.alarm_stages.get(&i).copied().unwrap_or(0);
            if stage > prev {
                self.alarm_stages.insert(i, stage);
                let text = alarm_phrase_at(a, dist, self.units);
                self.say(&text);
            }
        }

        // 4. 即将到达
        if remaining > 0.0 && remaining < ARRIVE_ANNOUNCE_M {
            let can = self.last_arrival_at.map(|t| t.elapsed().as_secs() >= COOLDOWN_ARRIVAL).unwrap_or(true);
            if can {
                self.last_arrival_at = Some(Instant::now());
                self.say("前方即将到达目的地");
            }
        }

        // 5. 偏航（对齐 needRecalc：连续 8 tick + 8s 冷却）
        if state.off_route {
            self.off_ticks += 1;
            let can = self.last_recalc_at.map(|t| t.elapsed().as_secs() >= 8).unwrap_or(true);
            if self.off_ticks >= 8 && can {
                self.last_recalc_at = Some(Instant::now());
                self.say("已偏离路线，正在重新规划");
            }
        } else {
            self.off_ticks = 0;
        }
    }

    /// 到达目的地播报
    pub fn arrived(&mut self) { self.say("您已到达目的地附近，导航结束"); }

    /// 途经点播报
    pub fn announce_via(&mut self, n: usize) { self.say(&format!("已到达途经点 {}", n)); }

    /// 开始导航
    pub fn start(&mut self) { self.say("开始导航"); }

    /// 重新规划完成：清播报记忆
    pub fn reset(&mut self) {
        self.last_stage = 0;
        self.last_maneuver_idx = usize::MAX;
        self.alarm_stages.clear();
        self.off_ticks = 0;
    }

    /// 转向文案（对齐 VoiceRouter.turnPhrase）
    fn turn_phrase(&self, m: &Maneuver, dist: f64, after: Option<&Maneuver>) -> String {
        turn_phrase_with(self.units, m, dist, after)
    }
}

fn turn_phrase_with(units: Units, m: &Maneuver, dist: f64, after: Option<&Maneuver>) -> String {
    let action = action_cn(&m.turn_type, m.roundabout_exit);
    let d = spoken_distance(dist, units);
    let mut text = if dist <= NOW_M {
        format!("现在{}", action)
    } else {
        format!("前方{}{}", d, action)
    };
    if !m.street.is_empty() {
        text.push_str(&format!("，进入{}", m.street));
    }
    if let Some(a) = after {
        // 两转向之间的实际间距（而非后一转向自身到终点的剩余距离）
        if (a.dist_from_start - m.dist_from_start).abs() < 150.0 {
            text.push_str(&format!("，然后紧接着{}", action_cn(&a.turn_type, a.roundabout_exit)));
        }
    }
    text
}

fn is_fast(state: &NavState, _m: &Maneuver) -> bool {
    state.current_speed > 16.0 || state.speed_limit >= 80.0 / 3.6
}

/// 转向动作中文映射（对齐 VoiceRouter.action）
pub fn action_cn(turn_type: &str, exit: i32) -> String {
    match turn_type {
        "straight" => "沿当前道路直行".into(),
        "left" => "左转".into(),
        "right" => "右转".into(),
        "slight_left" => "稍向左转".into(),
        "slight_right" => "稍向右转".into(),
        "sharp_left" => "急向左转".into(),
        "sharp_right" => "急向右转".into(),
        "keep_left" => "靠左行驶".into(),
        "keep_right" => "靠右行驶".into(),
        "uturn" => "掉头".into(),
        "exit" => "驶离主路".into(),
        "roundabout" => if exit > 0 { format!("进入环岛，从第 {} 个出口驶出", exit) } else { "进入环岛".into() },
        _ => "按路线行驶".into(),
    }
}

/// 告警文案（对齐 AlarmType.cn / Alarm.phrase，修正 nav-desktop 的"前方前方"瑕疵）
pub fn alarm_phrase(a: &Alarm, units: Units) -> String {
    alarm_phrase_at(a, a.dist_from_start, units)
}

/// 按距当前位置的距离 dist 生成告警文案（阈值与转向「现在」一致用 NOW_M）
pub fn alarm_phrase_at(a: &Alarm, dist: f64, units: Units) -> String {
    let say = match a.alarm_type.as_str() {
        "speed_camera" => "前方有测速摄像头",
        "railway" => "前方有铁路道口，注意观察",
        "bump" => "前方有减速带",
        "toll" => "前方有收费站",
        "stop" => "前方需要停车让行",
        "crossing" => "前方有人行横道，注意行人",
        "danger" => "前方有危险路段",
        "tunnel" => "前方进入隧道",
        "red_light_camera" => "前方有闯红灯摄像头",
        _ => "前方注意路况",
    };
    if dist <= NOW_M {
        say.to_string()
    } else {
        // 去掉 say 前缀"前方"避免"前方500米前方有…"重复
        let core = say.strip_prefix("前方").unwrap_or(say);
        format!("前方{}{}", spoken_distance(dist, units), core)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn turn_actions() {
        assert_eq!(action_cn("right", 0), "右转");
        assert_eq!(action_cn("roundabout", 2), "进入环岛，从第 2 个出口驶出");
        assert_eq!(action_cn("uturn", 0), "掉头");
    }
    #[test]
    fn alarm_no_duplicate_front() {
        let a = Alarm { alarm_type: "speed_camera".into(), dist_from_start: 500.0, end_dist_from_start: -1.0, dist_to: 0.0 };
        let s = alarm_phrase(&a, Units::Metric);
        assert_eq!(s, "前方500 米有测速摄像头");
        assert!(!s.contains("前方前方"));
    }

    #[test]
    fn turn_stages_monotonic() {
        // 分级距离常量验证（对齐 VoiceRouter.NEAR）
        assert_eq!(NEAR, &[800.0, 350.0, 120.0]);
        assert_eq!(FAST, &[2000.0, 1000.0, 400.0, 120.0]);
        assert_eq!(NOW_M, 70.0);
        // 验证"已到达的最大级别"计算：dist=500 → 1级(<=800)，dist=200 → 2级(<=350)，dist=100 → 3级(<=120)
        for (dist, expected) in [(900.0, 0), (500.0, 1), (200.0, 2), (100.0, 3)] {
            let reached = NEAR.iter().enumerate().filter(|(_, t)| dist <= **t).map(|(i, _)| i + 1).max().unwrap_or(0);
            assert_eq!(reached, expected, "dist={}", dist);
        }
    }

    #[test]
    fn alarm_phrase_at_uses_distance_and_now_threshold() {
        let a = Alarm {
            alarm_type: "speed_camera".into(),
            dist_from_start: 1000.0,
            end_dist_from_start: -1.0,
            dist_to: 0.0,
        };
        assert_eq!(alarm_phrase_at(&a, 500.0, Units::Metric), "前方500 米有测速摄像头");
        assert_eq!(alarm_phrase_at(&a, 50.0, Units::Metric), "前方有测速摄像头");
        // 70m 以内进入「现在」级别（与转向 NOW_M 一致）
        assert_eq!(alarm_phrase_at(&a, 70.0, Units::Metric), "前方有测速摄像头");
    }

    #[test]
    fn turn_phrase_then_only_when_gap_short() {
        let m = Maneuver {
            turn_type: "right".into(),
            street: "A".into(),
            dist_from_start: 1000.0,
            ..Default::default()
        };
        let near = Maneuver { turn_type: "left".into(), dist_from_start: 1100.0, ..Default::default() };
        let far = Maneuver { turn_type: "left".into(), dist_from_start: 1400.0, ..Default::default() };
        let short = turn_phrase_with(Units::Metric, &m, 500.0, Some(&near));
        assert!(short.contains("然后紧接着左转"), "{}", short);
        let long = turn_phrase_with(Units::Metric, &m, 500.0, Some(&far));
        assert!(!long.contains("然后紧接着"), "{}", long);
    }
}
