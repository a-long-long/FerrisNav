// GTFS 静态时刻表（对齐 nav-desktop 公交时间估算的强化版）：
// 读取标准 GTFS feed（zip 或解压目录）的 agency/routes/trips/stop_times/stops，
// 提供「某站点在指定时刻的下一班车」查询，供 TransitPlanner 替换固定发车间隔估算。

use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub struct GtfsTrip {
    pub trip_id: String,
    pub route_id: String,
    pub stop_ids: Vec<String>,
    pub arrivals_sec: Vec<i32>, // 自 00:00 起秒数，可跨午夜 (>86400)
}

#[derive(Clone, Debug, Default)]
pub struct Gtfs {
    pub agency: String,
    pub trips: Vec<GtfsTrip>,
    pub stop_names: HashMap<String, String>,
    pub stop_pos: HashMap<String, (f64, f64)>,
    by_stop: HashMap<String, Vec<usize>>,
}

impl Gtfs {
    /// 从 GTFS zip 文件加载
    pub fn open_zip(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| format!("打开 GTFS 失败: {}", e))?;
        let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
        let mut data = HashMap::new();
        for name in ["agency.txt", "routes.txt", "trips.txt", "stop_times.txt", "stops.txt"] {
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
        for name in ["agency.txt", "routes.txt", "trips.txt", "stop_times.txt", "stops.txt"] {
            let p = dir.join(name);
            if p.is_file() {
                data.insert(name.to_string(), std::fs::read_to_string(&p).map_err(|e| e.to_string())?);
            }
        }
        Self::parse_text(&data)
    }

    fn parse_text(data: &HashMap<String, String>) -> Result<Self, String> {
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
        if let Some(s) = data.get("trips.txt") {
            let mut it = csv_rows(s).into_iter();
            let head = it.next().unwrap_or_default();
            let (ti, ri) = (idx(&head, "trip_id"), idx(&head, "route_id"));
            for row in it {
                if let (Some(t), Some(r)) = (ti.and_then(|i| row.get(i)), ri.and_then(|i| row.get(i))) {
                    trip_routes.insert(t.clone(), r.clone());
                }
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
            let idx = out.trips.len();
            out.trips.push(GtfsTrip { trip_id: id, route_id, stop_ids, arrivals_sec });
            for s in &out.trips[idx].stop_ids {
                out.by_stop.entry(s.clone()).or_default().push(idx);
            }
        }
        out.trips.sort_by(|a, b| a.trip_id.cmp(&b.trip_id));
        // 排序后重建索引
        out.by_stop.clear();
        for (i, t) in out.trips.iter().enumerate() {
            for s in &t.stop_ids { out.by_stop.entry(s.clone()).or_default().push(i); }
        }
        Ok(out)
    }

    /// 某站点从 now_sec 起的下一班车：返回 (等待秒, trip_id, route_id)
    pub fn next_departure(&self, stop_id: &str, now_sec: i32) -> Option<(i32, &str, &str)> {
        let mut best: Option<(i32, &str, &str)> = None;
        for &i in self.by_stop.get(stop_id)? {
            let t = &self.trips[i];
            for (pos, s) in t.stop_ids.iter().enumerate() {
                if s != stop_id { continue; }
                let mut dep = t.arrivals_sec[pos];
                while dep < now_sec { dep += 86400; } // 跨午夜循环
                let wait = dep - now_sec;
                if best.as_ref().map(|(w, _, _)| wait < *w).unwrap_or(true) {
                    best = Some((wait, &t.trip_id, &t.route_id));
                }
            }
        }
        best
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

    const FEED: &str = "\
agency_name,agency_url,agency_timezone\nTest Transit,http://x,Asia/Shanghai\n\
route_id,route_short_name\nR1,1\n\
trip_id,route_id\nT1,R1\nT2,R1\n\
stop_id,stop_name,stop_lat,stop_lon\nS1,甲站,39.9,116.4\nS2,乙站,39.91,116.41\n\
trip_id,arrival_time,stop_id\nT1,08:00:00,S1\nT1,08:10:00,S2\nT2,08:30:00,S1\nT2,08:40:00,S2\n";

    #[test]
    fn parses_feed_and_queries_headway() {
        let data = HashMap::from([("agency.txt".to_string(), FEED.split("route_id").next().unwrap().to_string())]);
        let mut d = HashMap::new();
        // 手工切分各段便于测试
        let parts: Vec<&str> = FEED.split("\n").collect();
        let mut cur = String::new();
        let mut key = "";
        for line in parts {
            if line.contains(',') && ["agency_name", "route_id,route_short_name", "trip_id,route_id", "stop_id,stop_name", "trip_id,arrival_time"].iter().any(|h| line.starts_with(*h)) {
                if !key.is_empty() { d.insert(key.to_string(), cur.clone()); }
                key = if line.starts_with("agency_name") { "agency.txt" }
                      else if line.starts_with("route_id,route") { "routes.txt" }
                      else if line.starts_with("trip_id,route") { "trips.txt" }
                      else if line.starts_with("stop_id,stop") { "stops.txt" }
                      else { "stop_times.txt" };
                cur = String::new();
            }
            cur.push_str(line); cur.push('\n');
        }
        d.insert(key.to_string(), cur);
        let _ = data;
        let gtfs = Gtfs::parse_text(&d).unwrap();
        assert_eq!(gtfs.agency, "Test Transit");
        assert_eq!(gtfs.trips.len(), 2);
        assert_eq!(gtfs.stop_names.get("S1").map(|s| s.as_str()), Some("甲站"));
        let (wait, trip, route) = gtfs.next_departure("S1", 8 * 3600 + 5 * 60).unwrap();
        assert_eq!(wait, 25 * 60);
        assert_eq!(trip, "T2"); // 08:00 的 T1 已发车，下一班是 08:30 的 T2
        assert_eq!(route, "R1");
        assert_eq!(gtfs.find_stop("甲站"), vec!["S1"]);
    }

    #[test]
    fn crosses_midnight() {
        let mut g = Gtfs::default();
        g.trips.push(GtfsTrip {
            trip_id: "N".into(), route_id: "R".into(),
            stop_ids: vec!["S".into()], arrivals_sec: vec![30 * 60],
        });
        g.by_stop.insert("S".into(), vec![0]);
        let (wait, _, _) = g.next_departure("S", 23 * 3600).unwrap();
        assert_eq!(wait, 90 * 60);
    }
}
