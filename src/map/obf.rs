// OBF 二进制地图读取器：直接解析 OsmAnd .obf，不依赖 Java 引擎。
// 格式依据：E:/Osmand/OsmAnd-resources/protos/OBF.proto
//           与官方 BinaryMapIndexReader.java（E:/Osmand/android/OsmAnd-java/...）
//
// 关键差异：索引块用 wire-type=6（fixed32 长度分隔），长度用 OBF 自定义 readInt()；
// 而 message 内部普通 bytes 字段仍是标准 varint 长度分隔。

use std::fs;

const SHIFT_COORDINATES: i32 = 5;
pub(crate) const WT_FIXED32_LEN: u32 = 6;

// ---------------------------------------------------------------------------
// 变体 protobuf 游标
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub(crate) struct Cursor<'a> { pub buf: &'a [u8], pub pos: usize }

impl<'a> Cursor<'a> {
    pub fn new(buf: &'a [u8]) -> Self { Self { buf, pos: 0 } }
    pub fn eof(&self) -> bool { self.pos >= self.buf.len() }
    pub fn u8(&mut self) -> Option<u8> { let b = *self.buf.get(self.pos)?; self.pos += 1; Some(b) }
    pub fn varint(&mut self) -> Option<u64> {
        let mut v = 0u64;
        for i in 0..10 {
            let b = self.u8()?;
            v |= ((b & 0x7f) as u64) << (7 * i);
            if b & 0x80 == 0 { return Some(v); }
        }
        None
    }
    pub fn tag(&mut self) -> Option<(u32, u32)> {
        let t = self.varint()? as u32;
        Some((t >> 3, t & 7))
    }
    pub fn sint32(&mut self) -> Option<i32> {
        let n = self.varint()? as u32;
        Some(((n >> 1) as i32) ^ (-((n & 1) as i32)))
    }
    pub fn sint64(&mut self) -> Option<i64> {
        let n = self.varint()?;
        Some(((n >> 1) as i64) ^ (-((n & 1) as i64)))
    }
    pub fn int32(&mut self) -> Option<i32> { self.varint().map(|v| v as i32) }
    /// OBF readInt(): 首字节 >0x7f → 8 字节，否则 4 字节，大端序
    pub fn obf_len(&mut self) -> Option<usize> {
        let b0 = self.u8()? as u64;
        let eight = b0 > 0x7f;
        let mut v = b0 & if eight { 0x7f } else { 0xff };
        for _ in 0..if eight { 7 } else { 3 } { v = (v << 8) | self.u8()? as u64; }
        Some(v as usize)
    }
    pub fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.pos + n > self.buf.len() { return None; }
        let s = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Some(s)
    }
    pub fn str(&mut self) -> Option<String> {
        let n = self.varint()? as usize;
        String::from_utf8(self.take(n)?.to_vec()).ok()
    }
    pub fn skip(&mut self, wire: u32) -> Option<()> {
        match wire {
            0 => { self.varint()?; }
            1 => { self.take(8)?; }
            2 => { let n = self.varint()? as usize; self.take(n)?; }
            5 => { self.take(4)?; }
            WT_FIXED32_LEN => { let n = self.obf_len()?; self.take(n)?; }
            _ => return None,
        }
        Some(())
    }
}

// ---------------------------------------------------------------------------
// 数据结构
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct MapObject {
    pub points: Vec<(f64, f64)>, // (lat, lon)
    /// 主类型规则 id（OBF field 7）
    pub types: Vec<u32>,
    /// 附加类型规则 id（OBF field 6 additionalTypes）；P1-7：与主类型分开，不混入 types
    pub additional_types: Vec<u32>,
    pub names: Vec<(u32, String)>,
    pub area: bool,
    pub id: i64,
}

#[derive(Clone, Debug)]
pub struct ObfFile {
    pub path: String,
    pub version: u32,
    pub date_created: i64,
    pub map_indexes: Vec<MapIndexInfo>,
    buf: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct MapIndexInfo {
    pub name: String,
    pub rules: Vec<EncodingRule>,
    pub roots: Vec<MapRoot>,
}

#[derive(Clone, Debug)]
pub struct EncodingRule {
    pub id: u32,
    pub tag: String,
    pub value: String,
    pub min_zoom: i32,   // 规则开始显示的最小 zoom（field 9）
    pub type_flags: u32, // field 10，%2==1 表示 additional 规则
}

#[derive(Clone, Debug)]
pub struct MapRoot {
    pub min_zoom: i32,
    pub max_zoom: i32,
    pub left: i32,
    pub right: i32,
    pub top: i32,
    pub bottom: i32,
    /// (数据块绝对文件偏移, 边界 31 级坐标 left,top,right,bottom)
    pub blocks: Vec<(usize, i32, i32, i32, i32)>,
}

fn x31_to_lon(x: i32) -> f64 { x as f64 / 2147483648.0 * 360.0 - 180.0 }
fn y31_to_lat(y: i32) -> f64 {
    let n = std::f64::consts::PI - 2.0 * std::f64::consts::PI * y as f64 / 2147483648.0;
    n.sinh().atan() * 180.0 / std::f64::consts::PI
}

impl ObfFile {
    /// 对齐 BinaryMapIndexReader.init()：解析 OsmAndStructure
    pub fn open(path: &str) -> Result<Self, String> {
        let buf = fs::read(path).map_err(|e| format!("读取 OBF 失败 {}: {}", path, e))?;
        let mut c = Cursor::new(&buf);
        let mut version = 0u32;
        let mut date_created = 0i64;
        let mut map_indexes = Vec::new();
        while let Some((field, wire)) = c.tag() {
            match field {
                1 if wire == 0 => { version = c.varint().unwrap_or(0) as u32; }
                18 if wire == 0 => { date_created = c.varint().unwrap_or(0) as i64; }
                32 if wire == 0 => {
                    let confirm = c.varint().unwrap_or(0) as u32;
                    if confirm != version { return Err("OBF 版本首尾校验失败".into()); }
                    break;
                }
                6 if wire == WT_FIXED32_LEN => {
                    let len = c.obf_len().ok_or("mapIndex 长度错误")?;
                    let data_start = c.pos;
                    let slice = c.take(len).ok_or("mapIndex 越界")?;
                    map_indexes.push(parse_map_index(slice, &buf, data_start)?);
                }
                _ => { c.skip(wire).ok_or("跳过 OBF 字段失败")?; }
            }
        }
        Ok(Self { path: path.to_string(), version, date_created, map_indexes, buf })
    }

    pub fn exists(path: &str) -> bool { std::path::Path::new(path).exists() }

    /// 原始字节（供 routing/POI 等其它索引解析器复用）
    pub fn raw(&self) -> &[u8] { &self.buf }

    /// 诊断用：读取指定绝对偏移处的字节
    pub fn debug_bytes(&self, off: usize, n: usize) -> Vec<u8> {
        self.buf.get(off..(off + n).min(self.buf.len())).unwrap_or(&[]).to_vec()
    }

    /// 返回指定 map root 的中心 (lat, lon) —— 加载后自动定位用
    pub fn center(&self, root_idx: usize) -> Option<(f64, f64)> {
        let root = self.map_indexes.first()?.roots.get(root_idx)?;
        let lat = y31_to_lat(((root.top as i64 + root.bottom as i64) / 2) as i32);
        let lon = x31_to_lon(((root.left as i64 + root.right as i64) / 2) as i32);
        Some((lat, lon))
    }

    /// 读取指定 root 的全部地图对象（用于渲染）
    pub fn read_objects(&self, root_idx: usize, level_idx: usize) -> Result<Vec<MapObject>, String> {
        let root = self.map_indexes.get(root_idx)
            .and_then(|m| m.roots.get(level_idx))
            .ok_or("root 不存在")?;
        let mut out = Vec::new();
        for &(off, l, t, _r, _b) in &root.blocks {
            if off >= self.buf.len() { continue; }
            let mut outer = Cursor::new(&self.buf[off..]);
            // Java: readMapDataBlocks 前先 readRawVarint32() 作为块长度
            let block_len = match outer.varint() { Some(n) => n as usize, None => continue };
            let block_slice = match outer.take(block_len) { Some(s) => s, None => continue };
            let mut c = Cursor::new(block_slice);
            // MapDataBlock 内部是标准 protobuf（字段用 varint）
            let mut base_id = 0i64;
            let mut string_table: Vec<String> = Vec::new();
            let mut objects: Vec<MapObject> = Vec::new();
            while let Some((field, wire)) = c.tag() {
                match field {
                    10 if wire == 0 => { base_id = c.varint().unwrap_or(0) as i64; }
                    12 if wire == 2 => {
                        let n = c.varint().unwrap_or(0) as usize;
                        let slice = c.take(n).ok_or("dataObject 越界")?;
                        if let Some(mut obj) = parse_map_object(slice, l, t, string_table.len()) {
                            obj.id += base_id;
                            objects.push(obj);
                        }
                    }
                    15 if wire == 2 => {
                        let n = c.varint().unwrap_or(0) as usize;
                        let slice = c.take(n).ok_or("stringTable 越界")?;
                        let mut sc = Cursor::new(slice);
                        let mut tbl = Vec::new();
                        while let Some((f, w)) = sc.tag() {
                            if f == 1 && w == 2 { if let Some(s) = sc.str() { tbl.push(s); } }
                            else { sc.skip(w).ok_or("stringTable 字段错误")?; }
                        }
                        string_table = tbl;
                        for obj in &mut objects {
                            for (_, name) in &mut obj.names {
                                if let Some(rest) = name.strip_prefix('\u{1}') {
                                    if let Ok(idx) = rest.parse::<usize>() {
                                        if let Some(s) = string_table.get(idx) { *name = s.clone(); }
                                    }
                                }
                            }
                        }
                    }
                    _ => { c.skip(wire).ok_or("dataBlock 字段错误")?; }
                }
            }
            out.extend(objects);
        }
        Ok(out)
    }
}

// ---------------------------------------------------------------------------
// 索引解析
// ---------------------------------------------------------------------------

fn parse_map_index(slice: &[u8], full: &[u8], slice_abs: usize) -> Result<MapIndexInfo, String> {
    let mut c = Cursor::new(slice);
    let mut name = String::new();
    let mut rules = Vec::new();
    let mut roots = Vec::new();
    let mut default_id = 1u32; // 官方 readMapIndex: defaultId++ 按出现顺序编号
    while let Some((field, wire)) = c.tag() {
        match field {
            2 if wire == 2 => { name = c.str().unwrap_or_default(); }
            4 if wire == 2 => {
                let n = c.varint().unwrap_or(0) as usize;
                let s = c.take(n).ok_or("rule 越界")?;
                if let Some(mut r) = parse_rule(s) {
                    if r.id == 0 { r.id = default_id; }
                    default_id += 1;
                    rules.push(r);
                }
            }
            5 if wire == WT_FIXED32_LEN => {
                let len = c.obf_len().ok_or("level 长度错误")?;
                let rel = c.pos;
                let level_slice = c.take(len).ok_or("level 越界")?;
                let level_abs = slice_abs + rel;
                if let Some(root) = parse_map_root(level_slice, full, level_abs) { roots.push(root); }
            }
            _ => { c.skip(wire).ok_or("mapIndex 字段错误")?; }
        }
    }
    Ok(MapIndexInfo { name, rules, roots })
}

fn parse_rule(slice: &[u8]) -> Option<EncodingRule> {
    let mut c = Cursor::new(slice);
    let (mut tag, mut value) = (String::new(), String::new());
    let (mut id, mut min_zoom, mut type_flags) = (0u32, 0i32, 0u32);
    while let Some((f, w)) = c.tag() {
        match f {
            3 if w == 2 => tag = c.str()?,
            5 if w == 2 => value = c.str()?,
            7 if w == 0 => id = c.varint()? as u32,
            9 if w == 0 => min_zoom = c.varint()? as i32,
            10 if w == 0 => type_flags = c.varint()? as u32,
            _ => c.skip(w)?,
        }
    }
    Some(EncodingRule { id, tag, value, min_zoom, type_flags })
}

fn parse_map_root(slice: &[u8], full: &[u8], level_abs: usize) -> Option<MapRoot> {
    let mut c = Cursor::new(slice);
    let (mut min_z, mut max_z) = (0, 0);
    let (mut left, mut right, mut top, mut bottom) = (0, 0, 0, 0);
    let mut boxes: Vec<(usize, usize)> = Vec::new(); // (相对 slice 起点, 长度)
    while let Some((f, w)) = c.tag() {
        match f {
            1 if w == 0 => max_z = c.int32()?,
            2 if w == 0 => min_z = c.int32()?,
            3 if w == 0 => left = c.int32()?,
            4 if w == 0 => right = c.int32()?,
            5 if w == 0 => top = c.int32()?,
            6 if w == 0 => bottom = c.int32()?,
            7 if w == WT_FIXED32_LEN => {
                let len = c.obf_len()?;
                let rel = c.pos;
                c.take(len)?;
                boxes.push((rel, len));
            }
            _ => c.skip(w)?,
        }
    }
    let mut blocks = Vec::new();
    for (rel, len) in boxes {
        let box_abs = level_abs + rel;
        collect_blocks(&slice[rel..rel + len], full, box_abs, left, right, top, bottom, &mut blocks, 0);
    }
    Some(MapRoot { min_zoom: min_z, max_zoom: max_z, left, right, top, bottom, blocks })
}

/// 递归遍历 MapDataBox 树，收集 shiftToMapData 指向的 MapDataBlock 绝对偏移。
/// 子 box 的四条边界是相对 root 边界的 delta（readMapTreeBounds 的 aleft/aright/atop/abottom 参数）。
fn collect_blocks(
    slice: &[u8], full: &[u8], box_abs: usize,
    root_l: i32, root_r: i32, root_t: i32, root_b: i32,
    out: &mut Vec<(usize, i32, i32, i32, i32)>, depth: usize,
) {
    if depth > 32 { return; }
    let mut c = Cursor::new(slice);
    let mut l = root_l;
    let mut r = root_r;
    let mut t = root_t;
    let mut b = root_b;
    let mut shift: Option<usize> = None;
    let mut children: Vec<(usize, usize)> = Vec::new();
    let add = |v: i32, base: i32| (v as i64 + base as i64).clamp(i32::MIN as i64, i32::MAX as i64) as i32;
    while let Some((f, w)) = c.tag() {
        match f {
            1 if w == 0 => { if let Some(v) = c.sint32() { l = add(v, root_l); } }
            2 if w == 0 => { if let Some(v) = c.sint32() { r = add(v, root_r); } }
            3 if w == 0 => { if let Some(v) = c.sint32() { t = add(v, root_t); } }
            4 if w == 0 => { if let Some(v) = c.sint32() { b = add(v, root_b); } }
            5 if w == WT_FIXED32_LEN => { shift = c.obf_len(); }
            7 if w == WT_FIXED32_LEN => {
                if let Some(len) = c.obf_len() {
                    let rel = c.pos;
                    if c.take(len).is_some() { children.push((rel, len)); }
                }
            }
            _ => { if c.skip(w).is_none() { break; } }
        }
    }
    if let Some(s) = shift {
        let off = box_abs + s;
        if off < full.len() { out.push((off, l, t, r, b)); }
    }
    for (rel, len) in children {
        if rel + len <= slice.len() {
            collect_blocks(&slice[rel..rel + len], full, box_abs + rel, l, r, t, b, out, depth + 1);
        }
    }
}

fn parse_map_object(slice: &[u8], left: i32, top: i32, string_table_len: usize) -> Option<MapObject> {
    let _ = string_table_len;
    let mut c = Cursor::new(slice);
    let (field, wire) = c.tag()?;
    if (field != 1 && field != 2) || wire != 2 { return None; }
    let area = field == 2;
    let n = c.varint()? as usize;
    let coord_slice = c.take(n)?;
    let mut cc = Cursor::new(coord_slice);
    let mask = !((1 << SHIFT_COORDINATES) - 1);
    let mut px = left & mask;
    let mut py = top & mask;
    let mut points31: Vec<(i32, i32)> = Vec::new();
    while !cc.eof() {
        let dx = cc.sint32()?;
        let dy = cc.sint32()?;
        px = (dx << SHIFT_COORDINATES) + px;
        py = (dy << SHIFT_COORDINATES) + py;
        points31.push((px, py));
    }

    let mut types = Vec::new();
    let mut additional_types = Vec::new();
    let mut names = Vec::new();
    let mut id = 0i64;
    while let Some((f, w)) = c.tag() {
        match f {
            6 if w == 2 => {
                // P1-7：field 6 是 additionalTypes（附加标签），不能混入主类型 types。
                let n = c.varint()? as usize;
                let s = c.take(n)?;
                let mut tc = Cursor::new(s);
                while let Some(v) = tc.varint() { additional_types.push(v as u32); }
            }
            7 if w == 2 => {
                // field 7 才是主类型 types
                let n = c.varint()? as usize;
                let s = c.take(n)?;
                let mut tc = Cursor::new(s);
                while let Some(v) = tc.varint() { types.push(v as u32); }
            }
            10 if w == 2 => {
                let n = c.varint()? as usize;
                let s = c.take(n)?;
                let mut sc = Cursor::new(s);
                while let Some(stag) = sc.varint() {
                    match sc.varint() {
                        Some(pidx) => names.push((stag as u32, format!("\u{1}{}", pidx))),
                        None => break,
                    }
                }
            }
            12 if w == 0 => { id = c.sint64()?; }
            _ => { c.skip(w)?; }
        }
    }
    let points: Vec<(f64, f64)> = points31.iter()
        .map(|&(x, y)| (y31_to_lat(y), x31_to_lon(x)))
        .collect();
    Some(MapObject { points, types, additional_types, names, area, id })
}
