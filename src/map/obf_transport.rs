// OBF 公交索引解析：对齐 OsmAnd BinaryMapTransportReaderAdapter / OBF.proto OsmAndTransportIndex
// 解析站点树（24 zoom delta + 分层子树）、线路（名称走字符串表，站点为 delta 序列），
// 提供站名/线路搜索与附近站点查询。顶层 field 4。

use crate::map::obf::{Cursor, ObfFile, WT_FIXED32_LEN};
use crate::model::proj::{x31_to_lon, y31_to_lat};

/// 24 zoom 网格坐标 → 经纬度
fn grid31(x24: i32, y24: i32) -> (f64, f64) {
    let x31 = ((x24 as i64) << 7) as f64;
    let y31 = ((y24 as i64) << 7) as f64;
    (y31_to_lat(y31), x31_to_lon(x31))
}

#[derive(Clone, Debug, Default)]
pub struct TransitStop {
    pub id: i64,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub route_offsets: Vec<usize>, // 站点关联的线路消息偏移（相对 transportIndex 起点）
}

#[derive(Clone, Debug, Default)]
pub struct TransitRouteStop {
    pub id: i64,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub travel_time: u32,
}

#[derive(Clone, Debug, Default)]
pub struct TransitRoute {
    pub id: i64,
    pub file_offset: usize, // 相对 transportIndex 起点的消息偏移（供 incompleteRoutes 关联）
    pub name: String,
    pub ref_no: String,
    pub route_type: String,
    pub operator: String,
    pub color: String,
    pub distance: u32,
    pub stops: Vec<TransitRouteStop>,
}

impl TransitRoute {
    /// P1 #53：线路标签格式化（用于 UI 显示）
    /// 格式：「线路编号 起点→终点」（如 "1号线 人民广场→火车站"）
    /// 缺字段时降级：仅编号 / 仅名称 / "未知线路"
    pub fn route_label(&self) -> String {
        let start = self.stops.first().map(|s| s.name.as_str()).unwrap_or("");
        let end = self.stops.last().map(|s| s.name.as_str()).unwrap_or("");
        if !self.ref_no.is_empty() && !start.is_empty() && !end.is_empty() {
            format!("{} {}→{}", self.ref_no, start, end)
        } else if !self.name.is_empty() {
            self.name.clone()
        } else if !self.ref_no.is_empty() {
            self.ref_no.clone()
        } else {
            "未知线路".into()
        }
    }

    /// P1 #53：线路类型中文标签（用于 UI 显示）
    /// route_type: bus / tram / subway / train / ferry
    pub fn type_label(&self) -> &str {
        match self.route_type.as_str() {
            "bus" => "公交",
            "tram" => "有轨电车",
            "subway" => "地铁",
            "train" => "火车",
            "ferry" => "轮渡",
            _ => "其他",
        }
    }

    /// P1 #53：站点数（含起终点）
    pub fn stop_count(&self) -> usize {
        self.stops.len()
    }
}

/// 跨 OBF 分块的线路片段（routeRef 指向另一分块的线路起点）
#[derive(Clone, Debug, Default)]
pub struct IncompleteRoute {
    pub id: u64,
    pub ref_no: String,      // 字符串表中的线路编号
    pub route_offset: usize, // routeRef，指向线路段的偏移
    pub missing_stops: Vec<i32>,
}

#[derive(Clone, Debug, Default)]
pub struct TransitIndex {
    pub name: String,
    pub stops: Vec<TransitStop>,
    pub routes: Vec<TransitRoute>,
    pub incomplete_routes: Vec<IncompleteRoute>,
}

impl TransitIndex {
    /// 站名搜索（精确 > 前缀 > 包含）
    pub fn search_stops(&self, query: &str, limit: usize) -> Vec<&TransitStop> {
        let q = query.trim().to_lowercase();
        if q.is_empty() { return Vec::new(); }
        let (mut exact, mut prefix, mut contains) = (Vec::new(), Vec::new(), Vec::new());
        for s in &self.stops {
            let n = s.name.to_lowercase();
            if n == q { exact.push(s); }
            else if n.starts_with(&q) { prefix.push(s); }
            else if n.contains(&q) { contains.push(s); }
            if exact.len() >= limit { break; }
        }
        exact.into_iter().chain(prefix).chain(contains).take(limit).collect()
    }

    /// 线路搜索（名称 / 编号 / 类型 / 运营商）
    pub fn search_routes(&self, query: &str, limit: usize) -> Vec<&TransitRoute> {
        let q = query.trim().to_lowercase();
        if q.is_empty() { return Vec::new(); }
        self.routes.iter()
            .filter(|r| {
                r.name.to_lowercase().contains(&q) || r.ref_no.to_lowercase().contains(&q)
                    || r.route_type.to_lowercase().contains(&q) || r.operator.to_lowercase().contains(&q)
            })
            .take(limit).collect()
    }

    /// 跨分块线路片段搜索（按编号或 id）
    pub fn search_incomplete(&self, query: &str, limit: usize) -> Vec<&IncompleteRoute> {
        let q = query.trim().to_lowercase();
        if q.is_empty() { return Vec::new(); }
        self.incomplete_routes.iter()
            .filter(|r| r.ref_no.to_lowercase().contains(&q) || r.id.to_string().contains(&q))
            .take(limit).collect()
    }

    /// 经过某站点的线路
    pub fn routes_at(&self, stop: &TransitStop, limit: usize) -> Vec<&TransitRoute> {
        self.routes.iter()
            .filter(|r| r.stops.iter().any(|s| s.id == stop.id))
            .take(limit).collect()
    }

    /// 附近站点（按距离升序）
    pub fn stops_near(&self, lat: f64, lon: f64, radius_m: f64, limit: usize) -> Vec<(&TransitStop, f64)> {
        let mut v: Vec<(f64, &TransitStop)> = self.stops.iter()
            .map(|s| (distance_m(s.lat, s.lon, lat, lon), s))
            .filter(|(d, _)| d.is_finite() && *d <= radius_m)
            .collect();
        v.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        v.into_iter().take(limit).map(|(d, s)| (s, d)).collect()
    }
}

/// 跨多个 OBF 分块合并后的完整线路
#[derive(Clone, Debug, Default)]
pub struct MergedRoute {
    pub id: u64,
    pub name: String,
    pub stops: Vec<TransitRouteStop>,
}

/// 按 routeId 收集各分块的线路片段，按 routeRef 偏移顺序拼接站点序列。
/// 各分块的偏移基准是其自身 transportIndex 起点，因此只在所属分块内查找线路。
pub fn merge_incomplete_routes(indices: &[TransitIndex]) -> Vec<MergedRoute> {
    let mut groups: std::collections::HashMap<u64, Vec<(&TransitIndex, &IncompleteRoute)>> =
        std::collections::HashMap::new();
    for idx in indices {
        for ir in &idx.incomplete_routes {
            groups.entry(ir.id).or_default().push((idx, ir));
        }
    }
    let mut out = Vec::new();
    for (id, mut parts) in groups {
        parts.sort_by_key(|(_, ir)| ir.route_offset);
        let mut stops = Vec::new();
        let mut name = String::new();
        for (idx, ir) in &parts {
            if name.is_empty() { name = ir.ref_no.clone(); }
            if let Some(route) = idx.routes.iter().find(|r| r.file_offset == ir.route_offset) {
                stops.extend(route.stops.iter().cloned());
            }
        }
        if !stops.is_empty() { out.push(MergedRoute { id, name, stops }); }
    }
    out.sort_by_key(|r| r.id);
    out
}

fn distance_m(a_lat: f64, a_lon: f64, b_lat: f64, b_lon: f64) -> f64 {
    let la1 = a_lat.to_radians();
    let la2 = b_lat.to_radians();
    let dla = (b_lat - a_lat).to_radians();
    let dlo = (b_lon - a_lon).to_radians();
    let h = (dla / 2.0).sin().powi(2) + la1.cos() * la2.cos() * (dlo / 2.0).sin().powi(2);
    2.0 * 6371000.0 * h.sqrt().asin()
}

fn st_str(strings: &[String], idx: u32) -> String {
    strings.get(idx as usize).cloned().unwrap_or_default()
}

/// 读取 OBF 顶层 field 4（transportIndex）
pub fn read_transport_index(file: &ObfFile, bbox: Option<(i32, i32, i32, i32)>) -> Result<TransitIndex, String> {
    let buf = file.raw();
    let mut c = Cursor::new(buf);
    let mut out = TransitIndex::default();
    while let Some((field, wire)) = c.tag() {
        if field == 0 { break; }
        if field == 4 {
            let len = c.obf_len().ok_or("transportIndex 长度错误")?;
            let block = c.take(len).ok_or("transportIndex 越界")?;
            parse_transport_region(block, bbox, &mut out)?;
        } else {
            c.skip(wire).ok_or("跳过 OBF 顶层字段失败")?;
        }
    }
    Ok(out)
}

fn parse_transport_region(buf: &[u8], bbox: Option<(i32, i32, i32, i32)>, out: &mut TransitIndex) -> Result<(), String> {
    let mut c = Cursor::new(buf);
    let mut strings: Vec<String> = Vec::new();
    let mut routes_blocks: Vec<(&[u8], usize)> = Vec::new();
    let mut stops_block: Option<&[u8]> = None;
    while let Some((field, wire)) = c.tag() {
        match field {
            1 if wire == 2 => { out.name = c.str().unwrap_or_default(); }
            3 if wire == WT_FIXED32_LEN => { // TransportRoutes（fixed32 长度）
                let n = c.obf_len().ok_or("routes 长度错误")?;
                let base = c.pos;
                routes_blocks.push((c.take(n).ok_or("routes 越界")?, base));
            }
            6 if wire == WT_FIXED32_LEN => { // TransportStopsTree（fixed32 长度）
                let n = c.obf_len().ok_or("stops 长度错误")?;
                stops_block = Some(c.take(n).ok_or("stops 越界")?);
            }
            8 if wire == 2 => { // incompleteRoutes（跨分块线路）
                let n = c.varint().ok_or("incompleteRoutes 长度错误")? as usize;
                let block = c.take(n).ok_or("incompleteRoutes 越界")?;
                parse_incomplete_routes(block, &strings, out)?;
            }
            9 if wire == 2 => { // stringTable（varint 长度）
                let n = c.varint().ok_or("stringTable 长度错误")? as usize;
                let s = c.take(n).ok_or("stringTable 越界")?;
                strings = parse_string_table(s);
            }
            _ => { c.skip(wire).ok_or("transportIndex 字段错误")?; }
        }
    }
    if let Some(tree) = stops_block {
        parse_stops_tree(tree, 0, 0, &strings, bbox, out)?;
    }
    for (block, base) in routes_blocks {
        parse_routes_block(block, base, &strings, out)?;
    }
    Ok(())
}

/// IncompleteTransportRoutes: routes(6) 内嵌 IncompleteTransportRoute
fn parse_incomplete_routes(buf: &[u8], strings: &[String], out: &mut TransitIndex) -> Result<(), String> {
    let mut c = Cursor::new(buf);
    while let Some((field, wire)) = c.tag() {
        if field == 6 && wire == 2 {
            let n = c.varint().ok_or("IncompleteTransportRoute 长度错误")? as usize;
            let s = c.take(n).ok_or("IncompleteTransportRoute 越界")?;
            let mut r = Cursor::new(s);
            let mut route = IncompleteRoute::default();
            while let Some((f, w)) = r.tag() {
                match f {
                    1 => { route.id = r.varint().unwrap_or(0); }
                    5 => { route.ref_no = st_str(strings, r.varint().unwrap_or(0) as u32); }
                    7 => { route.route_offset = r.varint().unwrap_or(0) as usize; }
                    8 => { route.missing_stops.push(r.sint32().unwrap_or(0)); }
                    _ => { if r.skip(w).is_none() { break; } }
                }
            }
            out.incomplete_routes.push(route);
        } else if c.skip(wire).is_none() { break; }
    }
    Ok(())
}

fn parse_string_table(buf: &[u8]) -> Vec<String> {
    let mut c = Cursor::new(buf);
    let mut out = Vec::new();
    while let Some((field, wire)) = c.tag() {
        if field == 0 { break; }
        if field == 1 && wire == 2 {
            out.push(c.str().unwrap_or_default());
        } else if c.skip(wire).is_none() { break; }
    }
    out
}

/// 递归站点树：cleft/ctop 为父矩形左上角（24 zoom），子节点 delta 累加
fn parse_stops_tree(
    buf: &[u8], parent_left: i32, parent_top: i32,
    strings: &[String], bbox: Option<(i32, i32, i32, i32)>, out: &mut TransitIndex,
) -> Result<(), String> {
    let mut c = Cursor::new(buf);
    let mut left = parent_left;
    let mut top = parent_top;
    let mut base = 0i64; // baseId 写在树末尾，作用于本树新增的站点
    let before = out.stops.len();
    while let Some((field, wire)) = c.tag() {
        match field {
            1 => { left = parent_left + c.sint32().unwrap_or(0); }
            2 => { let _ = c.sint32(); } // right
            3 => { top = parent_top + c.sint32().unwrap_or(0); }
            4 => { let _ = c.sint32(); } // bottom
            5 => { let _ = c.sint64(); } // 站点 id delta 不在树层
            8 if wire == 2 => { // leaf TransportStop
                let n = c.varint().ok_or("TransportStop 长度错误")? as usize;
                let stop_pos = c.pos;
                let s = c.take(n).ok_or("TransportStop 越界")?;
                parse_stop(s, left, top, stop_pos, strings, bbox, out)?;
            }
            7 if wire == WT_FIXED32_LEN => { // subtree
                let n = c.obf_len().ok_or("subtree 长度错误")?;
                let sub = c.take(n).ok_or("subtree 越界")?;
                parse_stops_tree(sub, left, top, strings, bbox, out)?;
            }
            16 => { base = c.varint().unwrap_or(0) as i64; }
            _ => { c.skip(wire).ok_or("站点树字段错误")?; }
        }
    }
    if base > 0 {
        for s in &mut out.stops[before..] { s.id += base; }
    }
    Ok(())
}

fn parse_stop(
    buf: &[u8], cleft: i32, ctop: i32, stop_pos: usize,
    strings: &[String], bbox: Option<(i32, i32, i32, i32)>, out: &mut TransitIndex,
) -> Result<(), String> {
    let mut c = Cursor::new(buf);
    let mut dx = 0i32;
    let mut dy = 0i32;
    let mut name_idx = 0u32;
    let mut id_delta = 0i64;
    let mut route_offsets = Vec::new();
    while let Some((field, wire)) = c.tag() {
        match field {
            1 => { dx = c.sint32().unwrap_or(0); }
            2 => { dy = c.sint32().unwrap_or(0); }
            5 => { id_delta = c.sint64().unwrap_or(0); }
            6 => { name_idx = c.varint().unwrap_or(0) as u32; }
            16 => {
                let v = c.varint().unwrap_or(0) as usize;
                route_offsets.push(stop_pos.saturating_sub(v));
            }
            _ => { c.skip(wire).ok_or("TransportStop 字段错误")?; }
        }
    }
    let (x24, y24) = (cleft + dx, ctop + dy);
    if let Some((l, r, t, b)) = bbox {
        let (x31, y31) = (((x24 as i64) << 7) as i32, ((y24 as i64) << 7) as i32);
        if !(l <= x31 && x31 <= r && b <= y31 && y31 <= t) { return Ok(()); }
    }
    let (lat, lon) = grid31(x24, y24);
    out.stops.push(TransitStop {
        id: id_delta, name: st_str(strings, name_idx),
        lat, lon, route_offsets,
    });
    Ok(())
}

fn parse_routes_block(buf: &[u8], base: usize, strings: &[String], out: &mut TransitIndex) -> Result<(), String> {
    let mut c = Cursor::new(buf);
    while let Some((field, wire)) = c.tag() {
        if field == 6 && wire == 2 { // TransportRoute（varint 长度）
            let msg_start = c.pos;
            let n = c.varint().ok_or("TransportRoute 长度错误")? as usize;
            let s = c.take(n).ok_or("TransportRoute 越界")?;
            if let Some(mut route) = parse_route(s, strings) {
                route.file_offset = base + msg_start;
                out.routes.push(route);
            }
        } else if c.skip(wire).is_none() { break; }
    }
    Ok(())
}

fn parse_route(buf: &[u8], strings: &[String]) -> Option<TransitRoute> {
    let mut c = Cursor::new(buf);
    let mut r = TransitRoute::default();
    let mut prev_id = 0i64;
    let (mut px, mut py) = (0i32, 0i32);
    while let Some((field, wire)) = c.tag() {
        match field {
            1 => { r.id = c.varint().unwrap_or(0) as i64; }
            3 => { r.route_type = st_str(strings, c.varint().unwrap_or(0) as u32); }
            4 => { r.operator = st_str(strings, c.varint().unwrap_or(0) as u32); }
            5 => { r.ref_no = c.str().unwrap_or_default(); }
            6 => { r.name = st_str(strings, c.varint().unwrap_or(0) as u32); }
            8 => { r.distance = c.varint().unwrap_or(0) as u32; }
            9 => { r.color = st_str(strings, c.varint().unwrap_or(0) as u32); }
            15 if wire == 2 => {
                let n = c.varint()? as usize;
                let s = c.take(n)?;
                if let Some(stop) = parse_route_stop(s, prev_id, px, py, strings) {
                    prev_id = stop.id;
                    px = crate::model::proj::lon_to_x31(stop.lon) as i32 >> 7;
                    py = crate::model::proj::lat_to_y31(stop.lat) as i32 >> 7;
                    r.stops.push(stop);
                }
            }
            _ => { c.skip(wire)?; }
        }
    }
    Some(r)
}

fn parse_route_stop(buf: &[u8], prev_id: i64, px: i32, py: i32, strings: &[String]) -> Option<TransitRouteStop> {
    let mut c = Cursor::new(buf);
    let mut id = prev_id;
    let (mut dx, mut dy) = (0i32, 0i32);
    let mut name_idx = 0u32;
    let mut travel = 0u32;
    while let Some((field, wire)) = c.tag() {
        match field {
            1 => { id += c.sint64().unwrap_or(0); }
            2 => { dx += c.sint32().unwrap_or(0); }
            3 => { dy += c.sint32().unwrap_or(0); }
            6 => { name_idx = c.varint().unwrap_or(0) as u32; }
            8 => { travel = c.varint().unwrap_or(0) as u32; }
            _ => { c.skip(wire)?; }
        }
    }
    let (lat, lon) = grid31(px + dx, py + dy);
    Some(TransitRouteStop { id, name: st_str(strings, name_idx), lat, lon, travel_time: travel })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn string_table_parse() {
        // StringTable: field1 "bus" / field1 "地铁2号线"
        let mut b = vec![0x0a, 0x03];
        b.extend_from_slice(b"bus");
        let name = "地铁2号线";
        b.push(0x0a);
        b.push(name.len() as u8);
        b.extend_from_slice(name.as_bytes());
        let s = parse_string_table(&b);
        assert_eq!(s, vec!["bus", "地铁2号线"]);
    }

    #[test]
    fn grid_coordinates_roundtrip() {
        let x31 = crate::model::proj::lon_to_x31(117.0) as i32;
        let y31 = crate::model::proj::lat_to_y31(39.0) as i32;
        let (lat, lon) = grid31(x31 >> 7, y31 >> 7);
        assert!((lat - 39.0).abs() < 1e-4, "lat={}", lat);
        assert!((lon - 117.0).abs() < 1e-4, "lon={}", lon);
    }

    #[test]
    fn route_stop_delta_chain() {
        let strings = vec!["A站".into(), "B站".into()];
        // id=1, dx=0, dy=0, name=0
        let a = [0x08, 0x02, 0x10, 0x00, 0x18, 0x00, 0x30, 0x00];
        // id delta=1 (sint64 2), dx=10 (sint32 20), dy=0, name=1, travel=120
        let b = [0x08, 0x02, 0x10, 0x14, 0x18, 0x00, 0x30, 0x01, 0x40, 0x78];
        let (x0, y0) = (1 << 7, 1 << 7);
        let sa = parse_route_stop(&a, 0, x0, y0, &strings).unwrap();
        let sb = parse_route_stop(&b, sa.id, x0, y0, &strings).unwrap();
        assert_eq!(sa.name, "A站");
        assert_eq!(sb.name, "B站");
        assert_eq!(sb.id, 2);
        assert!(sb.lon > sa.lon);
        assert_eq!(sb.travel_time, 120);
    }

    #[test]
    fn incomplete_routes_parse() {
        let strings = vec!["12".into()];
        // IncompleteTransportRoute: id=5, ref(string idx 0), routeRef=100
        let item = [0x08, 0x05, 0x28, 0x00, 0x38, 0x64];
        let mut block = vec![0x32, item.len() as u8];
        block.extend_from_slice(&item);
        let mut idx = TransitIndex::default();
        parse_incomplete_routes(&block, &strings, &mut idx).unwrap();
        assert_eq!(idx.incomplete_routes.len(), 1);
        assert_eq!(idx.incomplete_routes[0].id, 5);
        assert_eq!(idx.incomplete_routes[0].ref_no, "12");
        assert_eq!(idx.incomplete_routes[0].route_offset, 100);
        assert_eq!(idx.search_incomplete("12", 10).len(), 1);
    }

    #[test]
    fn merge_cross_file_route_parts() {
        let mut a = TransitIndex::default();
        a.routes.push(TransitRoute {
            id: 1, file_offset: 100, stops: vec![TransitRouteStop { id: 10, ..Default::default() }],
            ..Default::default()
        });
        a.incomplete_routes.push(IncompleteRoute {
            id: 7, ref_no: "7".into(), route_offset: 100, ..Default::default()
        });
        let mut b = TransitIndex::default();
        b.routes.push(TransitRoute {
            id: 2, file_offset: 50, stops: vec![TransitRouteStop { id: 20, ..Default::default() }],
            ..Default::default()
        });
        b.incomplete_routes.push(IncompleteRoute {
            id: 7, ref_no: "7".into(), route_offset: 50, ..Default::default()
        });
        let merged = merge_incomplete_routes(&[a, b]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].id, 7);
        assert_eq!(merged[0].name, "7");
        assert_eq!(merged[0].stops.len(), 2);
        assert_eq!(merged[0].stops[0].id, 20); // 偏移 50 的分块在前
        assert_eq!(merged[0].stops[1].id, 10);
    }

    #[test]
    fn search_and_nearby() {
        let idx = TransitIndex {
            name: "t".into(),
            stops: vec![
                TransitStop { id: 1, name: "人民广场".into(), lat: 31.23, lon: 121.47, ..Default::default() },
                TransitStop { id: 2, name: "南京东路".into(), lat: 31.24, lon: 121.48, ..Default::default() },
            ],
            routes: vec![TransitRoute {
                id: 7, name: "地铁2号线".into(), ref_no: "2".into(),
                stops: vec![TransitRouteStop { id: 1, name: "人民广场".into(), lat: 31.23, lon: 121.47, ..Default::default() }],
                ..Default::default()
            }],
            incomplete_routes: Vec::new(),
        };
        assert_eq!(idx.search_stops("人民", 10).len(), 1);
        assert_eq!(idx.search_routes("2", 10).len(), 1);
        assert_eq!(idx.routes_at(&idx.stops[0], 10).len(), 1);
        assert_eq!(idx.stops_near(31.23, 121.47, 200.0, 10).len(), 1);
    }

    /// P1 #53：route_label / type_label / stop_count 测试
    #[test]
    fn route_label_formatting() {
        // 完整线路：编号 + 起终点
        let subway = TransitRoute {
            id: 1,
            name: "地铁2号线".into(),
            ref_no: "2号线".into(),
            route_type: "subway".into(),
            stops: vec![
                TransitRouteStop { id: 1, name: "人民广场".into(), ..Default::default() },
                TransitRouteStop { id: 2, name: "南京东路".into(), ..Default::default() },
                TransitRouteStop { id: 3, name: "陆家嘴".into(), ..Default::default() },
            ],
            ..Default::default()
        };
        assert_eq!(subway.route_label(), "2号线 人民广场→陆家嘴");
        assert_eq!(subway.type_label(), "地铁");
        assert_eq!(subway.stop_count(), 3);
        // 降级：仅名称
        let bare = TransitRoute {
            id: 2,
            name: "公交101路".into(),
            ..Default::default()
        };
        assert_eq!(bare.route_label(), "公交101路");
        assert_eq!(bare.type_label(), "其他");
        assert_eq!(bare.stop_count(), 0);
        // 降级：仅编号
        let only_ref = TransitRoute {
            id: 3,
            ref_no: "7路".into(),
            route_type: "bus".into(),
            ..Default::default()
        };
        assert_eq!(only_ref.route_label(), "7路");
        assert_eq!(only_ref.type_label(), "公交");
    }
}
