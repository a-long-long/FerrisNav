// GTFS 静态时刻表（对齐 nav-desktop 公交时间估算的强化版）：
// 读取标准 GTFS feed（zip 或解压目录）：
//   - agency/routes/trips/stop_times/stops  （基础）
//   - calendar / calendar_dates             （周历 + 加开/停开例外）
//   - transfers                            （精确换乘时间）
// 提供「某站点在指定日期+时刻的下一班车」查询，供 TransitPlanner 替换固定发车间隔估算。

use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub struct GtfsTrip {
    pub trip_id: String,
    pub route_id: String,
    pub service_id: String,
    pub stop_ids: Vec<String>,
    pub arrivals_sec: Vec<i32>, // 自 00:00 起秒数，可跨午夜 (>86400)
}

/// 服务周历：service_id → 该服务每周是否运营
#[derive(Clone, Debug, Default)]
pub struct ServiceCalendar {
    /// 周一..周日 (0=Mon, 6=Sun) 是否运营
    pub week: [bool; 7],
    /// 生效范围 YYYYMMDD
    pub start_date: String,
    pub end_date: String,
}

/// calendar_dates 例外：日期 → 该 service_id 加开/停开
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExceptionType { Added, Removed }

/// 换乘规则（transfers.txt）
#[derive(Clone, Debug)]
pub struct TransferRule {
    pub from_stop_id: String,
    pub to_stop_id: String,
    /// 0=定时换乘 1=必须预留时间 2=不允许 3=最短时间
    pub transfer_type: i32,
    pub min_transfer_sec: i32,
}

#[derive(Clone, Debug, Default)]
pub struct Gtfs {
    pub agency: String,
    pub trips: Vec<GtfsTrip>,
    pub stop_names: HashMap<String, String>,
    pub stop_pos: HashMap<String, (f64, f64)>,
    /// 服务周历
    pub calendars: HashMap<String, ServiceCalendar>,
    /// calendar_dates 例外：date_yyyymmdd → (service_id, type)
    pub date_exceptions: HashMap<String, Vec<(String, ExceptionType)>>,
    /// transfers.txt：from_stop_id → 列表
    pub transfers: HashMap<String, Vec<TransferRule>>,
    by_stop: HashMap<String, Vec<usize>>,
}

impl Gtfs {
    /// 从 GTFS zip 文件加载
    pub fn open_zip(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| format!("打开 GTFS 失败: {}", e))?;
        let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
        let mut data = HashMap::new();
        for name in ["agency.txt", "routes.txt", "trips.txt", "stop_times.txt", "stops.txt",
                     "calendar.txt", "calendar_dates.txt", "transfers.txt"] {
            if let Ok(mut f) = archive.by_name(name) {
                let mut s = String::new();
                std::io::Read::read_to_string(&mut f, &mut s).map_err(|e| e.to_string())?;
                data.insert(name.to_string(), s);
            }
        }
        Self::parse_text(&data)
    }

    /// 从解压目录加载
    pub fn open_dir(dir: &Path) -> Result<Self, String> {
        let mut data = HashMap::new();
        for name in ["agency.txt", "routes.txt", "trips.txt", "stop_times.txt", "stops.txt",
                     "calendar.txt", "calendar_dates.txt", "transfers.txt"] {
            let p = dir.join(name);
            if p.is_file() {
                data.insert(name.to_string(), std::fs::read_to_string(&p).map_err(|e| e.to_string())?);
            }
        }
        Self::parse_text(&data)
    }

    pub(crate) fn parse_text(data: &HashMap<String, String>) -> Result<Self, String> {
        let mut out = Gtfs::default();
        if !data.contains_key("stop_times.txt") { return Err("缺少 stop_times.txt".into()); }
        if let Some(s) = data.get("agency.txt") {
            let mut it = csv_rows(s).into_iter();
            let head = it.next().unwrap_or_default();
            if let Some(row) = it.next() {
                if let Some(i) = head.iter().position(|h| h == "agency_name") {
                    out.agency = row.get(i).cloned().unwrap_or_default();
                }
            }
        }
        if let Some(s) = data.get("stops.txt") {
            let mut it = csv_rows(s).into_iter();
            let head = it.next().unwrap_or_default();
            let (ni, li, ai) = (idx(&head, "stop_name"), idx(&head, "stop_lat"), idx(&head, "stop_lon"));
            for row in it {
                let id = match row.first() { Some(x) if !x.is_empty() => x.clone(), _ => continue };
                if let Some(i) = ni { out.stop_names.insert(id.clone(), row.get(i).cloned().unwrap_or_default()); }
                if let (Some(la), Some(lo)) = (li, ai) {
                    if let (Some(a), Some(o)) = (row.get(la).and_then(|s| s.parse().ok()), row.get(lo).and_then(|s| s.parse().ok())) {
                        out.stop_pos.insert(id.clone(), (a, o));
                    }
                }
            }
        }
        let mut trip_routes = HashMap::new();
        let mut trip_services = HashMap::new();
        if let Some(s) = data.get("trips.txt") {
            let mut it = csv_rows(s).into_iter();
            let head = it.next().unwrap_or_default();
            let (ti, ri, si) = (idx(&head, "trip_id"), idx(&head, "route_id"), idx(&head, "service_id"));
            for row in it {
                if let (Some(t), Some(r)) = (ti.and_then(|i| row.get(i)), ri.and_then(|i| row.get(i))) {
                    trip_routes.insert(t.clone(), r.clone());
                    if let Some(sid) = si.and_then(|i| row.get(i)) {
                        trip_services.insert(t.clone(), sid.clone());
                    }
                }
            }
        }
        // calendar.txt：service_id → week
        if let Some(s) = data.get("calendar.txt") {
            let mut it = csv_rows(s).into_iter();
            let head = it.next().unwrap_or_default();
            let (si, mi, ti, wi, th, fr, sa, su, sd, ed) = (
                idx(&head, "service_id"), idx(&head, "monday"), idx(&head, "tuesday"),
                idx(&head, "wednesday"), idx(&head, "thursday"), idx(&head, "friday"),
                idx(&head, "saturday"), idx(&head, "sunday"),
                idx(&head, "start_date"), idx(&head, "end_date"),
            );
            for row in it {
                let sid = match si.and_then(|i| row.get(i)) { Some(x) => x.clone(), _ => continue };
                let mut cal = ServiceCalendar::default();
                let days = [mi, ti, wi, th, fr, sa, su];
                for (i, k) in days.iter().enumerate() {
                    cal.week[i] = k.and_then(|j| row.get(j)).map(|v| v == "1").unwrap_or(false);
                }
                if let Some(v) = sd.and_then(|i| row.get(i)) { cal.start_date = v.clone(); }
                if let Some(v) = ed.and_then(|i| row.get(i)) { cal.end_date = v.clone(); }
                out.calendars.insert(sid, cal);
            }
        }
        // calendar_dates.txt：date → (service_id, Added/Removed)
        if let Some(s) = data.get("calendar_dates.txt") {
            let mut it = csv_rows(s).into_iter();
            let head = it.next().unwrap_or_default();
            let (di, si, ti) = (idx(&head, "date"), idx(&head, "service_id"), idx(&head, "exception_type"));
            for row in it {
                let (d, sid, ty) = match (di.and_then(|i| row.get(i)), si.and_then(|i| row.get(i)), ti.and_then(|i| row.get(i))) {
                    (Some(d), Some(s), Some(t)) => (d.clone(), s.clone(), t.clone()),
                    _ => continue,
                };
                let ex = if ty == "1" { ExceptionType::Added } else { ExceptionType::Removed };
                out.date_exceptions.entry(d).or_default().push((sid, ex));
            }
        }
        // transfers.txt
        if let Some(s) = data.get("transfers.txt") {
            let mut it = csv_rows(s).into_iter();
            let head = it.next().unwrap_or_default();
            let (fi, ti, ty, ms) = (
                idx(&head, "from_stop_id"), idx(&head, "to_stop_id"),
                idx(&head, "transfer_type"), idx(&head, "min_transfer_time"),
            );
            for row in it {
                let (f, t) = match (fi.and_then(|i| row.get(i)), ti.and_then(|i| row.get(i))) {
                    (Some(f), Some(t)) => (f.clone(), t.clone()), _ => continue,
                };
                let ty = ty.and_then(|i| row.get(i)).and_then(|v| v.parse::<i32>().ok()).unwrap_or(1);
                let ms = ms.and_then(|i| row.get(i)).and_then(|v| v.parse::<i32>().ok()).unwrap_or(0);
                out.transfers.entry(f.clone()).or_default().push(TransferRule {
                    from_stop_id: f, to_stop_id: t, transfer_type: ty, min_transfer_sec: ms,
                });
            }
        }
        let mut grouped: HashMap<String, (Vec<String>, Vec<i32>)> = HashMap::new();
        if let Some(s) = data.get("stop_times.txt") {
            let mut it = csv_rows(s).into_iter();
            let head = it.next().unwrap_or_default();
            let (ti, si, ai) = (idx(&head, "trip_id"), idx(&head, "stop_id"), idx(&head, "arrival_time"));
            for row in it {
                if let (Some(t), Some(s)) = (ti.and_then(|i| row.get(i)), si.and_then(|i| row.get(i))) {
                    let sec = ai.and_then(|i| row.get(i)).and_then(|v| parse_hms(v)).unwrap_or(0);
                    let e = grouped.entry(t.clone()).or_default();
                    e.0.push(s.clone());
                    e.1.push(sec);
                }
            }
        }
        for (id, (stop_ids, arrivals_sec)) in grouped {
            let route_id = trip_routes.get(&id).cloned().unwrap_or_default();
            let service_id = trip_services.get(&id).cloned().unwrap_or_default();
            let idx = out.trips.len();
            out.trips.push(GtfsTrip { trip_id: id, route_id, service_id, stop_ids, arrivals_sec });
        }
        out.trips.sort_by(|a, b| a.trip_id.cmp(&b.trip_id));
        // 排序后重建索引
        out.by_stop.clear();
        for (i, t) in out.trips.iter().enumerate() {
            for s in &t.stop_ids { out.by_stop.entry(s.clone()).or_default().push(i); }
        }
        Ok(out)
    }

    /// 该 service_id 在 date_yyyymmdd (YYYYMMDD) 是否运营
    ///
    /// 规则（GTFS 规范）：
    ///   1. calendar_dates 例外优先：Added → 运营；Removed → 不运营
    ///   2. 无例外时查 calendar.txt：start ≤ date ≤ end 且周几位为 1
    ///   3. 都查不到 → 不运营（保守）
    pub fn service_active(&self, service_id: &str, date_yyyymmdd: &str) -> bool {
        // 1. 例外优先
        if let Some(exs) = self.date_exceptions.get(date_yyyymmdd) {
            for (sid, ty) in exs {
                if sid == service_id {
                    return *ty == ExceptionType::Added;
                }
            }
        }
        // 2. calendar.txt 周历
        let cal = match self.calendars.get(service_id) {
            Some(c) => c, None => return false,
        };
        if !cal.start_date.is_empty() && date_yyyymmdd < cal.start_date.as_str() { return false; }
        if !cal.end_date.is_empty() && date_yyyymmdd > cal.end_date.as_str() { return false; }
        // 解析 YYYYMMDD → weekday (0=Mon..6=Sun)
        let wd = weekday_from_yyyymmdd(date_yyyymmdd);
        match wd {
            Some(w) => cal.week[w],
            None => false,
        }
    }

    /// 某站点从 now_sec 起的下一班车（无日期过滤，仅用于兼容性）
    pub fn next_departure(&self, stop_id: &str, now_sec: i32) -> Option<(i32, &str, &str)> {
        self.next_departure_on(stop_id, now_sec, None)
    }

    /// 某站点在指定 date_yyyymmdd 从 now_sec 起的下一班车
    ///
    /// date=None 表示不做服务过滤（向后兼容）
    /// 返回 (等待秒, trip_id, route_id)
    pub fn next_departure_on(&self, stop_id: &str, now_sec: i32,
                              date_yyyymmdd: Option<&str>) -> Option<(i32, &str, &str)> {
        let mut best: Option<(i32, &str, &str)> = None;
        for &i in self.by_stop.get(stop_id)? {
            let t = &self.trips[i];
            // 服务过滤
            if let Some(d) = date_yyyymmdd {
                if !self.service_active(&t.service_id, d) { continue; }
            }
            for (pos, s) in t.stop_ids.iter().enumerate() {
                if s != stop_id { continue; }
                let mut dep = t.arrivals_sec[pos];
                while dep < now_sec { dep += 86400; }
                let wait = dep - now_sec;
                if best.as_ref().map(|(w, _, _)| wait < *w).unwrap_or(true) {
                    best = Some((wait, &t.trip_id, &t.route_id));
                }
            }
        }
        best
    }

    /// 从 from_stop_id 出发的最短换乘时间（秒）；未配置时返回 None
    pub fn transfer_sec(&self, from_stop_id: &str) -> Option<i32> {
        let rules = self.transfers.get(from_stop_id)?;
        let mut min_time: Option<i32> = None;
        for r in rules {
            // transfer_type=2 (不允许换乘) 跳过
            if r.transfer_type == 2 { continue; }
            // transfer_type=3 或 =1 且 min>0 时使用 min
            if r.min_transfer_sec > 0 {
                min_time = Some(match min_time { Some(m) => m.min(r.min_transfer_sec), None => r.min_transfer_sec });
            }
        }
        min_time
    }

    /// 按站名查找 stop_id（精确优先，其次包含）
    pub fn find_stop(&self, name: &str) -> Vec<&str> {
        let mut exact = Vec::new();
        let mut partial = Vec::new();
        for (id, n) in &self.stop_names {
            if n == name { exact.push(id.as_str()); }
            else if n.contains(name) { partial.push(id.as_str()); }
        }
        exact.extend(partial);
        exact
    }

    pub fn builtin_path() -> Option<PathBuf> {
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("res/gtfs");
        if p.is_dir() { Some(p) } else { None }
    }
}

/// 解析 YYYYMMDD → weekday (0=Mon..6=Sun)
/// 用 Zeller 公式的简化版
pub(crate) fn weekday_from_yyyymmdd(s: &str) -> Option<usize> {
    if s.len() != 8 { return None; }
    let y: i32 = s[0..4].parse().ok()?;
    let m: i32 = s[4..6].parse().ok()?;
    let d: i32 = s[6..8].parse().ok()?;
    // Zeller: h = (q + floor(13(m+1)/5) + K + floor(K/4) + floor(J/4) + 5J) mod 7
    // 其中 Jan/Feb 算成 13/14 of previous year
    let (m2, y2) = if m < 3 { (m + 12, y - 1) } else { (m, y) };
    let k = y2 % 100;
    let j = y2 / 100;
    let h = (d + (13 * (m2 + 1)) / 5 + k + k / 4 + j / 4 + 5 * j) % 7;
    // Zeller: 0=Sat, 1=Sun, 2=Mon, 3=Tue, 4=Wed, 5=Thu, 6=Fri
    let wd = match h { 0 => 5, 1 => 6, 2 => 0, 3 => 1, 4 => 2, 5 => 3, 6 => 4, _ => 0 };
    Some(wd)
}

fn idx(head: &[String], name: &str) -> Option<usize> { head.iter().position(|h| h.trim() == name) }

fn parse_hms(s: &str) -> Option<i32> {
    let mut it = s.trim().split(':');
    let h: i32 = it.next()?.parse().ok()?;
    let m: i32 = it.next()?.parse().ok()?;
    let sec: f64 = it.next()?.parse().ok()?;
    Some(h * 3600 + m * 60 + sec as i32)
}

/// 最小 CSV 解析（GTFS 字段不含带引号逗号；双引号包裹时去掉外层引号）
fn csv_rows(s: &str) -> Vec<Vec<String>> {
    s.lines().filter(|l| !l.trim().is_empty()).map(|line| {
        line.split(',').map(|f| f.trim().trim_matches('"').to_string()).collect()
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_feed() -> HashMap<String, String> {
        let mut d = HashMap::new();
        d.insert("agency.txt".into(), "agency_name\nTest Transit\n".into());
        d.insert("routes.txt".into(), "route_id,route_short_name\nR1,1\n".into());
        d.insert("trips.txt".into(), "trip_id,route_id,service_id\nT1,R1,WD\nT2,R1,WD\n".into());
        d.insert("stops.txt".into(), "stop_id,stop_name,stop_lat,stop_lon\nS1,甲站,39.9,116.4\nS2,乙站,39.91,116.41\n".into());
        d.insert("stop_times.txt".into(), "trip_id,arrival_time,stop_id\nT1,08:00:00,S1\nT1,08:10:00,S2\nT2,08:30:00,S1\nT2,08:40:00,S2\n".into());
        d.insert("calendar.txt".into(), "service_id,monday,tuesday,wednesday,thursday,friday,saturday,sunday,start_date,end_date\nWD,1,1,1,1,1,0,0,20260101,20261231\n".into());
        d.insert("calendar_dates.txt".into(), "date,service_id,exception_type\n20261225,WD,2\n20261207,WD,1\n".into());
        d.insert("transfers.txt".into(), "from_stop_id,to_stop_id,transfer_type,min_transfer_time\nS1,S2,1,120\n".into());
        d
    }

    #[test]
    fn parses_all_tables() {
        let d = build_feed();
        let g = Gtfs::parse_text(&d).unwrap();
        assert_eq!(g.agency, "Test Transit");
        assert_eq!(g.trips.len(), 2);
        assert_eq!(g.trips[0].service_id, "WD");
        // calendar
        let cal = g.calendars.get("WD").unwrap();
        assert!(cal.week[0], "周一运营");
        assert!(!cal.week[6], "周日不运营");
        // calendar_dates
        assert!(g.date_exceptions.contains_key("20261225"));
        // transfers
        assert_eq!(g.transfer_sec("S1"), Some(120));
    }

    #[test]
    fn service_active_uses_calendar_week() {
        let g = Gtfs::parse_text(&build_feed()).unwrap();
        // 2026-12-07 是周一
        assert!(g.service_active("WD", "20261207"));
        // 2026-12-06 是周日
        assert!(!g.service_active("WD", "20261206"));
    }

    #[test]
    fn service_respects_exception_removed() {
        let g = Gtfs::parse_text(&build_feed()).unwrap();
        // 2026-12-25 是周五，但 calendar_dates 把 WD 停开
        // 即使周五本来运营，Removed 优先
        assert!(!g.service_active("WD", "20261225"), "Removed 例外应停开");
    }

    #[test]
    fn service_respects_exception_added() {
        let g = Gtfs::parse_text(&build_feed()).unwrap();
        // 2026-12-07 同时是周一（运营）且有 Added 例外；无所谓
        // 换个周日日期 Added
        let mut d = build_feed();
        d.insert("calendar_dates.txt".into(), "date,service_id,exception_type\n20261213,WD,1\n".into());
        let g = Gtfs::parse_text(&d).unwrap();
        // 2026-12-13 是周日，无例外时不运营，但 Added 让它运营
        assert!(g.service_active("WD", "20261213"));
    }

    #[test]
    fn next_departure_on_filters_by_service() {
        let g = Gtfs::parse_text(&build_feed()).unwrap();
        // 2026-12-06 周日：WD 不运营 → 没有下一班车
        let no = g.next_departure_on("S1", 8 * 3600, Some("20261206"));
        assert!(no.is_none(), "周日服务不运营应查不到班次");
        // 2026-12-07 周一：有 08:00 / 08:30 两班
        let ok = g.next_departure_on("S1", 8 * 3600 + 5 * 60, Some("20261207"));
        let (wait, trip, _) = ok.expect("周一应有班次");
        assert_eq!(wait, 25 * 60);
        assert_eq!(trip, "T2");
    }

    #[test]
    fn crosses_midnight_with_service() {
        let mut g = Gtfs::default();
        g.trips.push(GtfsTrip {
            trip_id: "N".into(), route_id: "R".into(), service_id: "WD".into(),
            stop_ids: vec!["S".into()], arrivals_sec: vec![30 * 60],
        });
        g.by_stop.insert("S".into(), vec![0]);
        g.calendars.insert("WD".into(), ServiceCalendar {
            week: [true; 7], start_date: "20260101".into(), end_date: "20261231".into(),
        });
        let (wait, _, _) = g.next_departure_on("S", 23 * 3600, Some("20261207")).unwrap();
        assert_eq!(wait, 90 * 60);
    }

    #[test]
    fn weekday_parsing() {
        // 2026-12-07 是周一 (0)
        assert_eq!(weekday_from_yyyymmdd("20261207"), Some(0));
        // 2026-12-06 是周日 (6)
        assert_eq!(weekday_from_yyyymmdd("20261206"), Some(6));
        // 2026-12-13 周日
        assert_eq!(weekday_from_yyyymmdd("20261213"), Some(6));
        // 非法
        assert_eq!(weekday_from_yyyymmdd(""), None);
        assert_eq!(weekday_from_yyyymmdd("abc"), None);
    }
}
