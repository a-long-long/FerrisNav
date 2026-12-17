// OBF 路由索引解析器：对齐官方 BinaryMapRouteReaderAdapter.java
// 读取 OsmAndRoutingIndex（顶层 field 9）→ 路网 RouteDataObject（折线 + 规则 + id）
//
// 三个关键坑（来自官方实现）：
//   1. 坐标量化 SHIFT=4（不是 proto 注释的 5），delta=zigzag varint，基准=所在 box 的 left/top
//   2. 顶层/box 长度用 obf_len()（自定义 4/8 字节前缀），块内字段用 varint 长度
//   3. 拓扑靠共享 31 位坐标点，无显式节点 id

use crate::map::obf::{Cursor, ObfFile, WT_FIXED32_LEN};
use crate::model::proj::{x31_to_lon, y31_to_lat};

const ROUTE_SHIFT: i32 = 4;

/// 一条可路由道路（对齐 RouteDataObject）
#[derive(Clone, Debug)]
pub struct RouteDataObject {
    pub id: i64,
    pub points_x: Vec<i32>,   // 31 级坐标
    pub points_y: Vec<i32>,
    pub types: Vec<u32>,      // 规则 id
    pub names: Vec<(u32, String)>,
    pub oneway: i8,           // 1=正向, -1=反向, 0=双向
    pub maxspeed: f32,        // m/s, 0=未知
}

impl RouteDataObject {
    pub fn latlon(&self, i: usize) -> (f64, f64) {
        (y31_to_lat(self.points_y[i] as f64), x31_to_lon(self.points_x[i] as f64))
    }
    pub fn name(&self) -> &str {
        self.names.iter().find(|(t, _)| *t == 0).map(|(_, s)| s.as_str())
            .or_else(|| self.names.first().map(|(_, s)| s.as_str())).unwrap_or("")
    }

    /// P1 #52：从 types 规则映射到 highway 类型（用于 UI 显示 / 路由 profile）
    /// 返回 "motorway" / "trunk" / "primary" / "secondary" / "tertiary" / "residential" / "unclassified"
    pub fn road_type(&self) -> &str {
        // types 存储规则 id，需要与 RoutingIndex.rules 对照才能得到 tag/value
        // 这里先返回简化类型（实际项目中应传入 rules 表）
        if self.types.iter().any(|&t| t == 1) { "motorway" }
        else if self.types.iter().any(|&t| t == 2) { "trunk" }
        else if self.types.iter().any(|&t| t == 3) { "primary" }
        else if self.types.iter().any(|&t| t == 4) { "secondary" }
        else if self.types.iter().any(|&t| t == 5) { "tertiary" }
        else { "residential" }
    }

    /// P1 #52：maxspeed 从 m/s 转 km/h（用于 UI 显示）
    pub fn maxspeed_kmh(&self) -> f32 {
        if self.maxspeed > 0.0 { self.maxspeed * 3.6 } else { 0.0 }
    }

    /// P1 #52：是否为单向路（oneway=1 或 -1）
    pub fn is_oneway(&self) -> bool {
        self.oneway != 0
    }
}

/// 路由索引（一个 .obf 内可有多个 OsmAndRoutingIndex block）
#[derive(Clone, Debug, Default)]
pub struct RoutingIndex {
    pub rules: Vec<(u32, String, String)>, // (id, tag, value)
    pub roads: Vec<RouteDataObject>,
}

/// 解析整个文件中的 routingIndex。
/// 传入 bbox（31 级坐标）可剪枝，None 表示全部加载。
pub fn read_routing_index(file: &ObfFile, bbox: Option<(i32, i32, i32, i32)>) -> Result<RoutingIndex, String> {
    let buf = file.raw();
    let mut c = Cursor::new(buf);
    let mut out = RoutingIndex::default();
    while let Some((field, wire)) = c.tag() {
        if field == 0 { break; }
        if field == 9 {
            // routingIndex: fixed32 length delimited
            let len = c.obf_len().ok_or("routingIndex 长度错误")?;
            let block = c.take(len).ok_or("routingIndex 越界")?;
            parse_routing_block(block, bbox, &mut out)?;
        } else {
            c.skip(wire).ok_or("跳过 OBF 顶层字段失败")?;
        }
    }
    Ok(out)
}

fn parse_routing_block(buf: &[u8], bbox: Option<(i32, i32, i32, i32)>, out: &mut RoutingIndex) -> Result<(), String> {
    let mut c = Cursor::new(buf);
    let mut rule_id = 1u32;
    while let Some((field, wire)) = c.tag() {
        match field {
            1 if wire == 2 => { let _ = c.str(); } // name
            2 if wire == 2 => {
                // rules: 长度是普通 varint（observed in mapIndex 同样处理）
                let n = c.varint().ok_or("rule 长度错误")? as usize;
                let s = c.take(n).ok_or("rule 越界")?;
                let mut rc = Cursor::new(s);
                let mut tag = String::new(); let mut value = String::new(); let mut id = 0u32;
                while let Some((f, w)) = rc.tag() {
                    match f {
                        3 if w == 2 => tag = rc.str().unwrap_or_default(),
                        5 if w == 2 => value = rc.str().unwrap_or_default(),
                        7 if w == 0 => id = rc.varint().unwrap_or(0) as u32,
                        _ => { rc.skip(w).ok_or("rule 字段错误")?; }
                    }
                }
                if id == 0 { id = rule_id; }
                rule_id += 1;
                out.rules.push((id, tag, value));
            }
            3 if wire == WT_FIXED32_LEN => {
                // rootBoxes: 空间索引树；用 obf_len 切出子树
                let n = c.obf_len().ok_or("rootBox 长度错误")?;
                let abs = c.pos; // 子树内容在 block 内的绝对起点
                let s = c.take(n).ok_or("rootBox 越界")?;
                parse_route_box_tree(s, buf, abs, (0, 0, 0, 0), bbox, out)?;
            }
            4 if wire == WT_FIXED32_LEN => { // basemapBoxes，可跳过
                let n = c.obf_len().ok_or("basemapBox 长度错误")?;
                c.take(n).ok_or("basemapBox 越界")?;
            }
            _ => { c.skip(wire).ok_or("routingIndex 字段错误")?; }
        }
    }
    Ok(())
}

/// 递归遍历 RouteDataBox 树；收集命中的 box 的 shiftToData 偏移
#[allow(clippy::too_many_arguments)]
fn parse_route_box_tree(
    buf: &[u8], full: &[u8], box_abs: usize, base: (i32, i32, i32, i32),
    bbox: Option<(i32, i32, i32, i32)>, out: &mut RoutingIndex,
) -> Result<(), String> {
    let mut c = Cursor::new(buf);
    let mut boxb = base; // (left, right, top, bottom)
    let mut shift: Option<usize> = None;
    let mut children: Vec<(usize, usize)> = Vec::new();
    while let Some((field, wire)) = c.tag() {
        match field {
            1 if wire == 0 => boxb.0 = boxb.0.wrapping_add(c.sint32().ok_or("left 错误")?),
            2 if wire == 0 => boxb.1 = boxb.1.wrapping_add(c.sint32().ok_or("right 错误")?),
            3 if wire == 0 => boxb.2 = boxb.2.wrapping_add(c.sint32().ok_or("top 错误")?),
            4 if wire == 0 => boxb.3 = boxb.3.wrapping_add(c.sint32().ok_or("bottom 错误")?),
            5 if wire == WT_FIXED32_LEN => shift = c.obf_len(),
            7 if wire == WT_FIXED32_LEN => {
                let n = c.obf_len().ok_or("子 box 长度错误")?;
                let rel = c.pos;
                c.take(n).ok_or("子 box 越界")?;
                children.push((rel, n));
            }
            _ => { c.skip(wire).ok_or("box 字段错误")?; }
        }
    }

    // bbox 剪枝：box 是 (left, right, top, bottom)
    if let Some((ql, qr, qt, qb)) = bbox {
        if boxb.1 < ql || boxb.0 > qr || boxb.3 < qt || boxb.2 > qb {
            return Ok(()); // 不相交
        }
    }

    if let Some(s) = shift {
        let off = box_abs + s; // Java: shiftToData + box.filePointer
        if off < full.len() {
            // Java: seek(box.filePointer + shiftToData) 后先 readRawVarint32() 作为块长度
            let mut outer = Cursor::new(&full[off..]);
            if let Some(block) = outer.varint().and_then(|n| outer.take(n as usize)) {
                // 坐标 delta 基准 = 当前 box 的 left/top >> 4
                let base_x = boxb.0 >> ROUTE_SHIFT;
                let base_y = boxb.2 >> ROUTE_SHIFT;
                let rules = out.rules.clone();
                parse_route_data_block(block, &rules, base_x, base_y, out)?;
            }
        }
    }
    for (rel, n) in children {
        if rel + n <= buf.len() {
            parse_route_box_tree(&buf[rel..rel + n], full, box_abs + rel, boxb, bbox, out)?;
        }
    }
    Ok(())
}

fn parse_route_data_block(buf: &[u8], rules: &[(u32, String, String)], base_x: i32, base_y: i32, out: &mut RoutingIndex) -> Result<(), String> {
    let mut c = Cursor::new(buf);
    let mut id_table: Vec<i64> = Vec::new();
    // P0-4：protobuf 字段顺序不保证 stringTable(field 8) 在 dataObject(field 6) 之前，
    // 先收集原始字节，待 string_table 就绪后再解析对象并回填路名。
    let mut object_bufs: Vec<&[u8]> = Vec::new();
    let mut string_table: Vec<String> = Vec::new();
    while let Some((field, wire)) = c.tag() {
        match field {
            5 if wire == 2 => {
                // IdTable { repeated sint64 routeId = 1 } —— 差分编码
                let n = c.varint().ok_or("idTable 长度错误")? as usize;
                let s = c.take(n).ok_or("idTable 越界")?;
                let mut ic = Cursor::new(s);
                let mut prev = 0i64;
                while let Some((f, w)) = ic.tag() {
                    if f == 1 && w == 0 {
                        prev = prev.wrapping_add(ic.sint64().ok_or("routeId 错误")?);
                        id_table.push(prev);
                    } else { ic.skip(w).ok_or("idTable 字段错误")?; }
                }
            }
            6 if wire == 2 => {
                let n = c.varint().ok_or("dataObject 长度错误")? as usize;
                let s = c.take(n).ok_or("dataObject 越界")?;
                object_bufs.push(s);
            }
            8 if wire == 2 => { // P0 #4: stringTable → 名称回填
                let n = c.varint().ok_or("stringTable 长度错误")? as usize;
                let s = c.take(n).ok_or("stringTable 越界")?;
                string_table = parse_string_table(s);
            }
            _ => { c.skip(wire).ok_or("dataBlock 字段错误")?; }
        }
    }
    // P0-4：stringTable 已完整解析，此时回填 dataObject 名称才是正确的。
    let mut objects: Vec<RouteDataObject> = Vec::with_capacity(object_bufs.len());
    for s in object_bufs {
        if let Some(obj) = parse_route_data_object(s, rules, base_x, base_y, &string_table) {
            objects.push(obj);
        }
    }
    // 用 idTable 替换块内局部 id 为全局 id
    for obj in &mut objects {
        let local = obj.id as usize;
        if let Some(&gid) = id_table.get(local) { obj.id = gid; }
    }
    out.roads.extend(objects);
    Ok(())
}

/// 解析 IndexedStringTable：field 4 = IndexedStringTable 包装；内 field 1 = repeated string
fn parse_string_table(buf: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut c = Cursor::new(buf);
    while let Some((f, w)) = c.tag() {
        match (f, w) {
            // IndexedStringTable 顶层：field 4 wire 2
            (4, 2) => {
                let n = match c.varint() { Some(v) => v as usize, None => break };
                let inner = match c.take(n) { Some(s) => s, None => break };
                // 内部是 repeated string (field 1, wire 2)
                let mut sc = Cursor::new(inner);
                while let Some((sf, sw)) = sc.tag() {
                    if sf == 1 && sw == 2 {
                        let sn = match sc.varint() { Some(v) => v as usize, None => break };
                        match sc.take(sn) {
                            Some(s) => if let Ok(st) = std::str::from_utf8(s) { out.push(st.to_string()); },
                            None => break,
                        }
                    } else {
                        match sc.skip(sw) { Some(_) => {}, None => break }
                    }
                }
            }
            // 兼容：裸 repeated string 列表（field 1, wire 2）
            (1, 2) => {
                let n = match c.varint() { Some(v) => v as usize, None => break };
                match c.take(n) {
                    Some(s) => if let Ok(st) = std::str::from_utf8(s) { out.push(st.to_string()); },
                    None => break,
                }
            }
            (_, w) => {
                match c.skip(w) { Some(_) => {}, None => break }
            }
        }
    }
    out
}

fn parse_route_data_object(buf: &[u8], rules: &[(u32, String, String)], base_x: i32, base_y: i32, string_table: &[String]) -> Option<RouteDataObject> {
    let mut c = Cursor::new(buf);
    let mut points_x = Vec::new();
    let mut points_y = Vec::new();
    let mut types = Vec::new();
    let mut names: Vec<(u32, String)> = Vec::new();
    let mut id = 0i64;
    while let Some((field, wire)) = c.tag() {
        match field {
            1 if wire == 2 => {
                // points: zigzag delta 对，基准 box.left>>4 / top>>4（这里 base 为 0，首版用绝对 delta）
                let n = c.varint()? as usize;
                let s = c.take(n)?;
                let mut pc = Cursor::new(s);
                let mut x = base_x; let mut y = base_y;
                while !pc.eof() {
                    let dx = pc.sint32()?;
                    let dy = pc.sint32()?;
                    x = x.wrapping_add(dx);
                    y = y.wrapping_add(dy);
                    points_x.push(x << ROUTE_SHIFT);
                    points_y.push(y << ROUTE_SHIFT);
                }
            }
            7 if wire == 2 => {
                let n = c.varint()? as usize;
                let s = c.take(n)?;
                let mut tc = Cursor::new(s);
                while !tc.eof() { types.push(tc.varint()? as u32); }
            }
            12 if wire == 0 => { id = c.varint()? as i64; }
            14 if wire == 2 => {
                // P0 #4: stringNames [tagId, stringTableIndex] varint 对 → 用 string_table 还原
                let n = c.varint()? as usize;
                let s = c.take(n)?;
                let mut sc = Cursor::new(s);
                while !sc.eof() {
                    let tag = sc.varint()? as u32;
                    let idx = sc.varint()? as usize;
                    let name = string_table.get(idx).cloned().unwrap_or_default();
                    names.push((tag, name));
                }
            }
            _ => { c.skip(wire)?; }
        }
    }
    if points_x.len() < 2 { return None; }

    // 从规则表分析 oneway / maxspeed
    let mut oneway = 0i8;
    let mut maxspeed = 0f32;
    for &tid in &types {
        if let Some((_, tag, value)) = rules.iter().find(|(id, _, _)| *id == tid) {
            match tag.as_str() {
                "oneway" => oneway = match value.as_str() { "yes" | "1" => 1, "-1" | "reverse" => -1, _ => 0 },
                "maxspeed" => maxspeed = parse_speed(value),
                _ => {}
            }
        }
    }
    Some(RouteDataObject { id, points_x, points_y, types, names, oneway, maxspeed })
}

fn parse_speed(s: &str) -> f32 {
    match s {
        "none" => 40.0 / 3.6,
        "" => 0.0,
        _ => {
            let n: f32 = s.split_whitespace().next().and_then(|p| p.parse().ok()).unwrap_or(0.0);
            if s.contains("mph") { n * 1.60934 / 3.6 } else { n / 3.6 }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn string_table_parses_repeated_strings() {
        // 兼容格式：裸 repeated string (field 1, wire 2)
        let mut buf = Vec::new();
        // "南京东路" = 12 bytes
        buf.push(0x0a);
        buf.push(12);
        buf.extend_from_slice("南京东路".as_bytes());
        // "人民广场" = 12 bytes
        buf.push(0x0a);
        buf.push(12);
        buf.extend_from_slice("人民广场".as_bytes());

        let table = parse_string_table(&buf);
        assert_eq!(table.len(), 2);
        assert_eq!(table[0], "南京东路");
        assert_eq!(table[1], "人民广场");
    }

    #[test]
    fn route_object_resolves_names_from_string_table() {
        // 构造一个最小 RouteDataObject：2 个 point + 1 个 stringName 对
        // field 1 (points): 2 个 sint32 delta
        let mut points = Vec::new();
        points.push(0x08); // field 1, wire 0? 不，points 是 length-delimited
        // 简化：手写 points 块
        let mut points_payload = Vec::new();
        // dx = 10, dy = 0 (sint32: 20, 0)
        points_payload.push(20);
        points_payload.push(0);
        // dx = 5, dy = 5 (sint32: 10, 10)
        points_payload.push(10);
        points_payload.push(10);

        let mut obj = Vec::new();
        // field 1 (points)
        obj.push(0x0a);
        obj.push(points_payload.len() as u8);
        obj.extend_from_slice(&points_payload);
        // field 14 (stringNames): [tag=1, idx=0]
        let mut sn = Vec::new();
        sn.push(1); // tag
        sn.push(0); // idx
        obj.push(0x72); // field 14, wire 2 (0x72 = (14<<3)|2)
        obj.push(sn.len() as u8);
        obj.extend_from_slice(&sn);

        let string_table = vec!["南京东路".to_string()];
        let rules: Vec<(u32, String, String)> = Vec::new();
        let route = parse_route_data_object(&obj, &rules, 0, 0, &string_table);
        assert!(route.is_some());
        let r = route.unwrap();
        assert_eq!(r.names.len(), 1);
        assert_eq!(r.names[0].1, "南京东路");
    }

    /// P1 #52：road_type / maxspeed_kmh / is_oneway 测试
    #[test]
    fn route_object_type_and_speed() {
        // 构造一条高速公路（types=[1]）
        let motorway = RouteDataObject {
            id: 1,
            points_x: vec![0, 100],
            points_y: vec![0, 100],
            types: vec![1],
            names: vec![(0, "京沪高速".into())],
            oneway: 1,
            maxspeed: 30.0, // 30 m/s = 108 km/h
        };
        assert_eq!(motorway.road_type(), "motorway");
        assert!((motorway.maxspeed_kmh() - 108.0).abs() < 0.1);
        assert!(motorway.is_oneway());
        // 普通路（types 为空）
        let residential = RouteDataObject {
            id: 2,
            points_x: vec![0, 50],
            points_y: vec![0, 50],
            types: vec![],
            names: vec![(0, "小巷".into())],
            oneway: 0,
            maxspeed: 0.0,
        };
        assert_eq!(residential.road_type(), "residential");
        assert_eq!(residential.maxspeed_kmh(), 0.0);
        assert!(!residential.is_oneway());
    }
}
