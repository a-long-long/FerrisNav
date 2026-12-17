// OBF POI 索引解析器：对齐官方 BinaryMapPoiReaderAdapter.java
// 读取 OsmAndPoiIndex（顶层 field 8）→ 分类表 + 空间 box 树 + POI 点（名称/类别/坐标）
//
// 关键坑：
//   1. 长度编码混用：顶层 field 2/4/5/6/9、box 的 subBoxes/shiftToData 用 obf_len()；
//      categoriesTable、Atom 内部字段用标准 varint 长度
//   2. shiftToData 基准是 POI index 消息体起点，不是文件起点
//   3. 类别 id = (subcatId << 7) | catId，均为 0 基
//   4. Atom 坐标 = (sint32 delta + boxTile << (24 - zoom)) << 7（升到 31 级）

use crate::map::obf::{Cursor, ObfFile, WT_FIXED32_LEN};
use crate::map::obf_nameindex::{parse_poi_name_index, NameIndex};
use crate::model::proj::{lat_to_y31, lon_to_x31, x31_to_lon, y31_to_lat};
use std::collections::{HashMap, HashSet};

const BASE_POI_ZOOM: i32 = 24;
const SHIFT_BITS_CATEGORY: u32 = 7;
/// POI 空间网格边长：2^14 个 31 位单位 ≈ 305m（赤道）
const POI_GRID_SHIFT: i32 = 14;

/// 一个 POI 点
#[derive(Clone, Debug)]
pub struct Poi {
    pub id: u64,
    pub lat: f64,
    pub lon: f64,
    pub name: String,
    pub name_en: String,
    pub category: String,    // tag key，如 "amenity"
    pub subcategory: String, // tag value，如 "fuel"
    pub tags: Vec<(String, String)>,
}

impl Poi {
    pub fn display_name(&self) -> &str {
        if !self.name.is_empty() { &self.name }
        else if !self.name_en.is_empty() { &self.name_en }
        else { "" }
    }
    pub fn kind(&self) -> String {
        if self.category.is_empty() { "其他".into() } else { self.subcategory.clone() }
    }
}

/// 分类表项
#[derive(Clone, Debug)]
pub struct PoiCategory {
    pub tag: String,
    pub subcategories: Vec<String>,
}

/// POI 索引（一个 .obf 内可有多个 OsmAndPoiIndex region）
#[derive(Clone, Debug, Default)]
pub struct PoiIndex {
    pub name: String,
    pub categories: Vec<PoiCategory>,
    pub pois: Vec<Poi>,
    pub subtypes_count: usize, // 解析到的 subtypesTable 项数（诊断用）
    pub name_index: NameIndex, // P0 #3: POI 名称搜索索引（原 field 4 跳过）
    // 派生索引（由 build_indexes 构建，read_poi_index 自动调用）
    name_bigrams: HashMap<String, Vec<usize>>,
    subcat_index: HashMap<String, Vec<usize>>,
    grid: HashMap<(i32, i32), Vec<usize>>,
}

impl PoiIndex {
    /// 构建名称 bigram / 类别 / 空间网格索引（解析完成后调用一次）
    pub fn build_indexes(&mut self) {
        self.name_bigrams.clear();
        self.subcat_index.clear();
        self.grid.clear();
        for (i, p) in self.pois.iter().enumerate() {
            for t in bigrams(p.display_name()) {
                self.name_bigrams.entry(t).or_default().push(i);
            }
            for t in bigrams(&p.name_en) {
                self.name_bigrams.entry(t).or_default().push(i);
            }
            if !p.subcategory.is_empty() {
                self.subcat_index.entry(p.subcategory.to_lowercase()).or_default().push(i);
            }
            if !p.category.is_empty() {
                self.subcat_index.entry(p.category.to_lowercase()).or_default().push(i);
            }
            let x31 = lon_to_x31(p.lon) as i32;
            let y31 = lat_to_y31(p.lat) as i32;
            self.grid.entry((x31 >> POI_GRID_SHIFT, y31 >> POI_GRID_SHIFT)).or_default().push(i);
        }
    }

    /// 按名称模糊搜索（对齐 nav-desktop MapPoi.pickName + 中文关键词）
    /// P1 #50：优先走 nameIndex（官方索引），命中后回退 bigram 扫描
    pub fn search_by_name(&self, query: &str, limit: usize) -> Vec<&Poi> {
        let q = query.trim().to_lowercase();
        if q.is_empty() { return Vec::new(); }
        // P1 #50：优先走 nameIndex（如果 OBF 包含 nameIndex 字段）
        if !self.name_index.entries.is_empty() {
            let ni_hits = self.name_index.search(query, limit);
            if !ni_hits.is_empty() {
                // 从 nameIndex 命中的名称反查 POI（按名称匹配，用 id 去重）
                let mut out: Vec<&Poi> = Vec::new();
                let mut seen_ids: std::collections::HashSet<u64> = std::collections::HashSet::new();
                for entry in ni_hits {
                    for p in &self.pois {
                        let n = p.display_name().to_lowercase();
                        if n == entry.name.to_lowercase() && !seen_ids.contains(&p.id) {
                            seen_ids.insert(p.id);
                            out.push(p);
                            if out.len() >= limit { return out; }
                        }
                    }
                }
                if !out.is_empty() { return out; }
            }
        }
        // 回退：bigram 索引 + 全扫描
        let mut cand: HashSet<usize> = HashSet::new();
        for t in bigrams(&q) {
            if let Some(v) = self.name_bigrams.get(&t) { cand.extend(v.iter().copied()); }
        }
        // 索引未命中（未建索引 / 单字查询）时回退全扫描，保证不漏
        let mut idxs: Vec<usize> = if cand.is_empty() {
            (0..self.pois.len()).collect()
        } else {
            cand.into_iter().collect()
        };
        idxs.sort_unstable();
        let mut out: Vec<&Poi> = idxs.into_iter().filter_map(|i| self.pois.get(i)).filter(|p| {
            p.display_name().to_lowercase().contains(&q)
                || p.name_en.to_lowercase().contains(&q)
                || p.subcategory.to_lowercase().contains(&q)
        }).collect();
        // 精确前缀优先
        out.sort_by_key(|p| {
            let n = p.display_name().to_lowercase();
            if n.starts_with(&q) { 0 } else if n.contains(&q) { 1 } else { 2 }
        });
        out.truncate(limit);
        out
    }

    /// P0 #3: 用 nameIndex 做名称搜索（与 POI 表互补，命中即返回完整还原名）
    pub fn search_name_index(&self, query: &str, limit: usize) -> Vec<&crate::map::obf_nameindex::NameIndexEntry> {
        self.name_index.search(query, limit)
    }

    /// nameIndex 条目总数（诊断用）
    pub fn name_index_len(&self) -> usize {
        self.name_index.entries.len()
    }

    /// 按中文关键词→类别搜索（对齐 PoiCategories.java 的词表）
    pub fn search_by_category(&self, keyword: &str, limit: usize) -> Vec<&Poi> {
        let tags = category_tags(keyword);
        if tags.is_empty() { return Vec::new(); }
        let mut cand: HashSet<usize> = HashSet::new();
        for (t, v) in &tags {
            if !v.is_empty() {
                if let Some(v2) = self.subcat_index.get(&v.to_lowercase()) { cand.extend(v2.iter().copied()); }
            }
            if !t.is_empty() {
                if let Some(v2) = self.subcat_index.get(&t.to_lowercase()) { cand.extend(v2.iter().copied()); }
            }
        }
        if cand.is_empty() {
            return self.pois.iter().filter(|p| category_match(p, &tags)).take(limit).collect();
        }
        let mut idxs: Vec<usize> = cand.into_iter().collect();
        idxs.sort_unstable();
        idxs.into_iter().filter_map(|i| self.pois.get(i))
            .filter(|p| category_match(p, &tags)).take(limit).collect()
    }

    /// 视口内搜索（空间网格加速）
    pub fn search_in_view(&self, min_lat: f64, max_lat: f64, min_lon: f64, max_lon: f64, limit: usize) -> Vec<&Poi> {
        let (x0, x1) = (lon_to_x31(min_lon) as i32, lon_to_x31(max_lon) as i32);
        // y31 随纬度增大而减小
        let (y0, y1) = (lat_to_y31(max_lat) as i32, lat_to_y31(min_lat) as i32);
        let (gx0, gx1) = (x0 >> POI_GRID_SHIFT, x1 >> POI_GRID_SHIFT);
        let (gy0, gy1) = (y0 >> POI_GRID_SHIFT, y1 >> POI_GRID_SHIFT);
        let mut cand = Vec::new();
        for gx in gx0..=gx1 {
            for gy in gy0..=gy1 {
                if let Some(v) = self.grid.get(&(gx, gy)) { cand.extend(v.iter().copied()); }
            }
        }
        cand.sort_unstable();
        cand.into_iter().filter_map(|i| self.pois.get(i))
            .filter(|p| p.lat >= min_lat && p.lat <= max_lat && p.lon >= min_lon && p.lon <= max_lon)
            .take(limit).collect()
    }
}

/// 相邻字符二元组索引键（中文/英文通用；单字符退化为自身）
fn bigrams(s: &str) -> Vec<String> {
    let chars: Vec<char> = s.trim().to_lowercase().chars().collect();
    if chars.is_empty() { return Vec::new(); }
    if chars.len() == 1 { return vec![chars[0].to_string()]; }
    (0..chars.len() - 1).map(|i| format!("{}{}", chars[i], chars[i + 1])).collect()
}

fn category_match(p: &Poi, tags: &[(&str, &str)]) -> bool {
    tags.iter().any(|(t, v)| {
        (t.is_empty() || p.category == *t) && (v.is_empty() || p.subcategory.contains(v))
    })
}

/// 中文关键词 → (tag, subcategory 片段)，对齐 nav-desktop PoiCategories.java
pub fn category_tags(kw: &str) -> Vec<(&'static str, &'static str)> {
    match kw {
        "加油" | "加油站" => vec![("amenity", "fuel")],
        "停车" | "停车场" => vec![("amenity", "parking")],
        "餐饮" | "餐厅" | "吃饭" | "美食" => vec![("amenity", "restaurant"), ("amenity", "cafe"), ("amenity", "fast_food")],
        "酒店" | "宾馆" => vec![("tourism", "hotel")],
        "医院" => vec![("amenity", "hospital"), ("amenity", "doctors")],
        "银行" | "ATM" => vec![("amenity", "bank"), ("amenity", "atm")],
        "学校" => vec![("amenity", "school"), ("amenity", "kindergarten")],
        "公园" => vec![("leisure", "park")],
        "充电" => vec![("amenity", "charging_station")],
        "厕所" | "公厕" => vec![("amenity", "toilets")],
        "超市" => vec![("shop", "supermarket")],
        "地铁站" | "地铁" => vec![("railway", "station"), ("railway", "subway_entrance")],
        "景点" | "旅游" => vec![("tourism", "")],
        _ => vec![],
    }
}

/// 解析整个文件的 POI 索引。bbox 为 31 级坐标 (left,right,top,bottom)，None 表示全部。
pub fn read_poi_index(file: &ObfFile, bbox: Option<(i32, i32, i32, i32)>) -> Result<PoiIndex, String> {
    let buf = file.raw();
    let mut c = Cursor::new(buf);
    let mut out = PoiIndex::default();
    while let Some((field, wire)) = c.tag() {
        if field == 0 { break; }
        if field == 8 {
            let len = c.obf_len().ok_or("poiIndex 长度错误")?;
            let block = c.take(len).ok_or("poiIndex 越界")?;
            parse_poi_region(block, bbox, &mut out)?;
        } else {
            c.skip(wire).ok_or("跳过 OBF 顶层字段失败")?;
        }
    }
    out.build_indexes();
    Ok(out)
}

fn parse_poi_region(buf: &[u8], bbox: Option<(i32, i32, i32, i32)>, out: &mut PoiIndex) -> Result<(), String> {
    let mut c = Cursor::new(buf);
    let mut categories: Vec<PoiCategory> = Vec::new();
    let mut subtypes: Vec<PoiSubtype> = Vec::new();
    while let Some((field, wire)) = c.tag() {
        match field {
            1 if wire == 2 => { out.name = c.str().unwrap_or_default(); }
            2 if wire == WT_FIXED32_LEN => { // boundaries
                let n = c.obf_len().ok_or("boundaries 长度错误")?;
                c.take(n).ok_or("boundaries 越界")?;
            }
            3 if wire == 2 => {
                // categoriesTable: repeated OsmAndCategoryTable，标准 varint 长度
                let n = c.varint().ok_or("category 长度错误")? as usize;
                let s = c.take(n).ok_or("category 越界")?;
                if let Some(cat) = parse_category(s) { categories.push(cat); }
            }
            4 if wire == WT_FIXED32_LEN => { // nameIndex（P0 #3: 接入解析）
                let n = c.obf_len().ok_or("nameIndex 长度错误")?;
                let block = c.take(n).ok_or("nameIndex 越界")?;
                if let Err(e) = parse_poi_name_index(block, &mut out.name_index) {
                    // nameIndex 损坏不阻断 POI 主体解析，仅记录
                    eprintln!("warn: poi name_index parse failed: {}", e);
                }
            }
            5 if wire == 2 => { // subtypesTable：varint 长度（Java readRawVarint32）
                let n = c.varint().ok_or("subtypesTable 长度错误")? as usize;
                let s = c.take(n).ok_or("subtypesTable 越界")?;
                subtypes = parse_subtypes_table(s);
            }
            6 if wire == WT_FIXED32_LEN => {
                // boxes 空间树：offset 是相对 poiIndex 消息体起点
                let n = c.obf_len().ok_or("box 长度错误")?;
                let abs = c.pos;
                let s = c.take(n).ok_or("box 越界")?;
                parse_poi_box_tree(s, buf, abs, 0, 0, 0, bbox, &categories, &subtypes, out)?;
            }
            9 if wire == WT_FIXED32_LEN => {
                // poiData 数据块（有些文件直接平铺在这里）
                let n = c.obf_len().ok_or("poiData 长度错误")?;
                let s = c.take(n).ok_or("poiData 越界")?;
                parse_poi_box_data(s, &categories, &subtypes, out)?;
            }
            _ => { c.skip(wire).ok_or("poiIndex 字段错误")?; }
        }
    }
    out.categories = categories;
    out.subtypes_count = subtypes.len();
    Ok(())
}

fn parse_category(buf: &[u8]) -> Option<PoiCategory> {
    let mut c = Cursor::new(buf);
    let mut tag = String::new();
    let mut subs = Vec::new();
    while let Some((f, w)) = c.tag() {
        match f {
            1 if w == 2 => tag = c.str()?,
            3 if w == 2 => subs.push(c.str()?),
            _ => c.skip(w)?,
        }
    }
    Some(PoiCategory { tag, subcategories: subs })
}

/// subtypesTable 中的一项（OsmAndPoiSubtype）
#[derive(Clone, Debug, Default)]
struct PoiSubtype {
    name: String,
    is_text: bool,
    values: Vec<String>,
}

/// OsmAndSubtypesTable: repeated OsmAndPoiSubtype subtypes = 4
fn parse_subtypes_table(buf: &[u8]) -> Vec<PoiSubtype> {
    let mut c = Cursor::new(buf);
    let mut out = Vec::new();
    while let Some((f, w)) = c.tag() {
        if f == 0 { break; }
        if f == 4 && w == 2 {
            let n = c.varint().unwrap_or(0) as usize;
            if let Some(s) = c.take(n) {
                let mut sc = Cursor::new(s);
                let mut st = PoiSubtype::default();
                while let Some((sf, sw)) = sc.tag() {
                    match sf {
                        1 if sw == 2 => st.name = sc.str().unwrap_or_default(),
                        3 => st.is_text = sc.varint().unwrap_or(0) != 0,
                        8 if sw == 2 => st.values.push(sc.str().unwrap_or_default()),
                        _ => { if sc.skip(sw).is_none() { break; } }
                    }
                }
                out.push(st);
            }
        } else if c.skip(w).is_none() { break; }
    }
    out
}

/// textCategories id → tag 键名（对齐 PoiRegion.getSubtypeFromId）
fn subtype_key(id: u32, subtypes: &[PoiSubtype]) -> Option<String> {
    let (order, value_idx) = if id % 2 == 0 {
        ((id >> 1) & ((1 << 5) - 1), id >> 6)
    } else {
        ((id >> 1) & ((1 << 15) - 1), id >> 16)
    };
    let st = subtypes.get(order as usize)?;
    if st.is_text || st.values.get(value_idx as usize).is_some() {
        Some(st.name.clone())
    } else {
        None
    }
}

/// 递归遍历 PoiBox 树；shiftToData 相对 poiIndex 消息体起点
#[allow(clippy::too_many_arguments)]
fn parse_poi_box_tree(
    buf: &[u8], full: &[u8], box_abs: usize,
    pzoom: i32, px: i32, py: i32,
    bbox: Option<(i32, i32, i32, i32)>,
    categories: &[PoiCategory], subtypes: &[PoiSubtype], out: &mut PoiIndex,
) -> Result<(), String> {
    let mut c = Cursor::new(buf);
    let mut zoom = pzoom;
    let mut x = px;
    let mut y = py;
    let mut shift: Option<usize> = None;
    let mut children: Vec<(usize, usize)> = Vec::new();
    while let Some((field, wire)) = c.tag() {
        match field {
            1 if wire == 0 => zoom = zoom.wrapping_add(c.int32().ok_or("zoom 错误")?),
            2 if wire == 0 => {
                let dx = c.sint32().ok_or("left 错误")?;
                x = dx.wrapping_add(px << (zoom - pzoom).max(0).min(31));
            }
            3 if wire == 0 => {
                let dy = c.sint32().ok_or("top 错误")?;
                y = dy.wrapping_add(py << (zoom - pzoom).max(0).min(31));
            }
            4 if wire == WT_FIXED32_LEN => { // categories 剪枝，跳过
                let n = c.obf_len().ok_or("box categories 长度错误")?;
                c.take(n).ok_or("box categories 越界")?;
            }
            8 if wire == WT_FIXED32_LEN => { // tagGroups，跳过
                let n = c.obf_len().ok_or("tagGroups 长度错误")?;
                c.take(n).ok_or("tagGroups 越界")?;
            }
            10 if wire == WT_FIXED32_LEN => {
                let n = c.obf_len().ok_or("subBox 长度错误")?;
                let rel = c.pos;
                c.take(n).ok_or("subBox 越界")?;
                children.push((rel, n));
            }
            14 if wire == WT_FIXED32_LEN => shift = c.obf_len(),
            _ => { c.skip(wire).ok_or("box 字段错误")?; }
        }
    }

    // bbox 剪枝：box 是一个 tile @ zoom（31 级范围 [x<<(31-zoom), (x+1)<<(31-zoom)) ）
    if let Some((ql, qr, qt, qb)) = bbox {
        let sh = (31 - zoom).clamp(0, 31);
        let l = x.wrapping_shl(sh as u32);
        let r = (x + 1).wrapping_shl(sh as u32).wrapping_sub(1);
        let t = y.wrapping_shl(sh as u32);
        let b = (y + 1).wrapping_shl(sh as u32).wrapping_sub(1);
        if r < ql || l > qr || b < qt || t > qb { return Ok(()); }
    }

    if let Some(s) = shift {
        // P1-8：shiftToData 相对 OsmAndPoiIndex 消息体起点（Java: offsets[j] + indexOffset），
        // 本函数 `full` 正是 poiIndex 消息体，故偏移就是 s 本身，不能再加当前 box_abs。
        let off = s;
        if off < full.len() {
            let mut outer = Cursor::new(&full[off..]);
            if let Some(block) = outer.varint().and_then(|n| outer.take(n as usize)) {
                // 数据块自带 zoom/x/y（绝对 tile @ zoom）——以块内为准
                parse_poi_box_data(block, categories, subtypes, out)?;
            }
        }
    }
    for (rel, n) in children {
        if rel + n <= buf.len() {
            parse_poi_box_tree(&buf[rel..rel + n], full, box_abs + rel, zoom, x, y, bbox, categories, subtypes, out)?;
        }
    }
    Ok(())
}

fn parse_poi_box_data(
    buf: &[u8], categories: &[PoiCategory], subtypes: &[PoiSubtype], out: &mut PoiIndex,
) -> Result<(), String> {
    let mut c = Cursor::new(buf);
    let mut box_x = 0i32; let mut box_y = 0i32; let mut box_zoom = 24i32;
    while let Some((field, wire)) = c.tag() {
        match field {
            1 if wire == 0 => box_zoom = c.int32().ok_or("zoom 错误")?,
            2 if wire == 0 => box_x = c.int32().ok_or("x 错误")?,
            3 if wire == 0 => box_y = c.int32().ok_or("y 错误")?,
            5 if wire == 2 => {
                let n = c.varint().ok_or("atom 长度错误")? as usize;
                let s = c.take(n).ok_or("atom 越界")?;
                if let Some(poi) = parse_poi_atom(s, box_x, box_y, box_zoom, categories, subtypes) {
                    out.pois.push(poi);
                }
            }
            _ => { c.skip(wire).ok_or("poiData 字段错误")?; }
        }
    }
    Ok(())
}

fn parse_poi_atom(
    buf: &[u8], box_x: i32, box_y: i32, box_zoom: i32,
    categories: &[PoiCategory], subtypes: &[PoiSubtype],
) -> Option<Poi> {
    let mut c = Cursor::new(buf);
    let mut dx = 0i32; let mut dy = 0i32;
    let mut cat_id = 0u32;
    let mut name = String::new(); let mut name_en = String::new();
    let mut id = 0u64;
    let mut text_categories: Vec<u32> = Vec::new();
    let mut text_values: Vec<String> = Vec::new();
    while let Some((field, wire)) = c.tag() {
        match field {
            2 if wire == 0 => dx = c.sint32()?,
            3 if wire == 0 => dy = c.sint32()?,
            4 if wire == 0 => cat_id = c.varint()? as u32,
            6 => name = c.str()?,
            7 => name_en = c.str()?,
            8 if wire == 0 => id = c.varint()?,
            14 => { // textCategories（uint32，兼容 packed 编码）
                if wire == 0 { text_categories.push(c.varint()? as u32); }
                else if wire == 2 {
                    let n = c.varint()? as usize;
                    let raw = c.take(n)?;
                    let mut cc = Cursor::new(raw);
                    while !cc.eof() {
                        match cc.varint() { Some(v) => text_categories.push(v as u32), None => break }
                    }
                }
            }
            15 if wire == 2 => text_values.push(c.str()?), // textValues：含中文名称/地址等
            _ => { c.skip(wire)?; }
        }
    }
    // 坐标解码：(delta + boxTile << (24 - zoom)) << 7
    let shift = (BASE_POI_ZOOM - box_zoom).clamp(0, 31);
    let x31 = dx.wrapping_add(box_x.wrapping_shl(shift as u32)).wrapping_shl(7);
    let y31 = dy.wrapping_add(box_y.wrapping_shl(shift as u32)).wrapping_shl(7);
    // 类别解码
    let cat = (cat_id & ((1 << SHIFT_BITS_CATEGORY) - 1)) as usize;
    let sub = (cat_id >> SHIFT_BITS_CATEGORY) as usize;
    let category = categories.get(cat).map(|c| c.tag.clone()).unwrap_or_default();
    let subcategory = categories.get(cat).and_then(|c| c.subcategories.get(sub)).cloned().unwrap_or_default();
    // textValues 里第一条非空中文串常是 POI 名称（如"中国建设银行(支行)"），作为 name 兜底
    if name.is_empty() {
        if let Some(tv) = text_values.iter().find(|s| !s.is_empty() && s.chars().count() <= 40) {
            name = tv.clone();
        }
    }
    // textValues 与 textCategories 按出现顺序一一对应
    let tags = text_values.into_iter().enumerate()
        .map(|(i, v)| {
            let key = text_categories.get(i)
                .and_then(|&id| subtype_key(id, subtypes))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("text_{}", i));
            (key, v)
        }).collect();
    Some(Poi {
        id,
        lat: y31_to_lat(y31 as f64),
        lon: x31_to_lon(x31 as f64),
        name, name_en, category, subcategory, tags,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn poi(id: u64, name: &str, cat: &str, sub: &str, lat: f64, lon: f64) -> Poi {
        Poi {
            id, lat, lon, name: name.into(), name_en: String::new(),
            category: cat.into(), subcategory: sub.into(), tags: Vec::new(),
        }
    }

    fn fixture() -> PoiIndex {
        let mut idx = PoiIndex::default();
        idx.pois = vec![
            poi(1, "中国工商银行", "amenity", "bank", 39.00, 117.00),
            poi(2, "工商银行支行", "amenity", "bank", 39.01, 117.01),
            poi(3, "中国石油加油站", "amenity", "fuel", 39.10, 117.10),
            poi(4, "麦当劳", "amenity", "restaurant", 39.20, 117.20),
        ];
        idx.build_indexes();
        idx
    }

    #[test]
    fn name_index_matches_bruteforce() {
        let idx = fixture();
        for q in ["工商", "银行", "加油", "麦当劳", "不存在的店", "工"] {
            let mut expected: Vec<u64> = idx.pois.iter()
                .filter(|p| p.display_name().to_lowercase().contains(&q.to_lowercase())
                    || p.name_en.to_lowercase().contains(&q.to_lowercase())
                    || p.subcategory.to_lowercase().contains(&q.to_lowercase()))
                .map(|p| p.id).collect();
            let mut actual: Vec<u64> = idx.search_by_name(q, 10).iter().map(|p| p.id).collect();
            expected.sort_unstable();
            actual.sort_unstable();
            assert_eq!(actual, expected, "查询 {:?}", q);
        }
    }

    #[test]
    fn category_index_matches_bruteforce() {
        let idx = fixture();
        let a: Vec<u64> = idx.search_by_category("银行", 10).iter().map(|p| p.id).collect();
        assert_eq!(a, vec![1, 2]);
        let b: Vec<u64> = idx.search_by_category("加油", 10).iter().map(|p| p.id).collect();
        assert_eq!(b, vec![3]);
    }

    #[test]
    fn viewport_uses_grid_without_missing() {
        let idx = fixture();
        let a: Vec<u64> = idx.search_in_view(38.9, 39.05, 116.9, 117.05, 10)
            .iter().map(|p| p.id).collect();
        assert_eq!(a, vec![1, 2]);
        let b = idx.search_in_view(39.0, 39.0, 117.0, 117.0, 10);
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].id, 1);
    }

    /// P1 #50：nameIndex 优先路径（当 nameIndex 有命中时走官方索引）
    #[test]
    fn search_prefers_name_index_when_available() {
        let mut idx = fixture();
        // 手动塞入 nameIndex 条目（模拟 OBF 解析出的 nameIndex）
        idx.name_index.entries.push(crate::map::obf_nameindex::NameIndexEntry {
            name: "中国工商银行".into(),
            prefix: String::new(),
            kind: 0,
            shift: 0,
        });
        idx.name_index.entries.push(crate::map::obf_nameindex::NameIndexEntry {
            name: "麦当劳".into(),
            prefix: String::new(),
            kind: 0,
            shift: 0,
        });
        // 搜索 "中国工商银行" 应命中 POI id=1
        let hits = idx.search_by_name("中国工商银行", 10);
        assert!(!hits.is_empty(), "nameIndex 命中应返回结果");
        assert_eq!(hits[0].id, 1, "nameIndex 首条应命中 id=1");
        // 搜索 "麦当劳" 应命中 POI id=4
        let hits2 = idx.search_by_name("麦当劳", 10);
        assert!(!hits2.is_empty());
        assert_eq!(hits2[0].id, 4, "nameIndex 麦当劳应命中 id=4");
    }

    #[test]
    fn poi_name_index_defaults_empty() {
        // P0 #3: PoiIndex 现在持有 nameIndex 字段，未解析时为空
        let idx = fixture();
        assert_eq!(idx.name_index_len(), 0);
        assert!(idx.search_name_index("任意", 5).is_empty());
    }

    #[test]
    fn poi_name_index_accepts_parsed_entries() {
        // 手工塞几个条目，模拟 field 4 nameIndex 解析后的状态
        let mut idx = fixture();
        use crate::map::obf_nameindex::NameIndexEntry;
        idx.name_index.entries.push(NameIndexEntry {
            name: "中国工商银行".into(),
            prefix: "中国".into(),
            kind: 4, // street-like
            shift: 0,
        });
        idx.name_index.entries.push(NameIndexEntry {
            name: "人民广场".into(),
            prefix: "人民".into(),
            kind: 1,
            shift: 0,
        });
        assert_eq!(idx.name_index_len(), 2);
        let hits = idx.search_name_index("工商", 5);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "中国工商银行");
    }

    #[test]
    fn subtypes_table_keys() {
        // item1: name="addr", isText=true
        let mut item1 = vec![0x0a, 0x04];
        item1.extend_from_slice(b"addr");
        item1.extend_from_slice(&[0x18, 0x01]);
        // item2: name="phone", isText=false, subtypeValue="mobile"
        let mut item2 = vec![0x0a, 0x05];
        item2.extend_from_slice(b"phone");
        item2.extend_from_slice(&[0x18, 0x00, 0x42, 0x06]);
        item2.extend_from_slice(b"mobile");
        let mut b = vec![0x22, item1.len() as u8];
        b.extend_from_slice(&item1);
        b.push(0x22);
        b.push(item2.len() as u8);
        b.extend_from_slice(&item2);
        let s = parse_subtypes_table(&b);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].name, "addr");
        assert!(s[0].is_text);
        assert_eq!(s[1].name, "phone");
        assert_eq!(s[1].values, vec!["mobile"]);
        // id=0 → order0 (addr, text) → "addr"
        assert_eq!(subtype_key(0, &s).as_deref(), Some("addr"));
        // id=2 → order1 (phone), valueIdx0 → "phone"
        assert_eq!(subtype_key(2, &s).as_deref(), Some("phone"));
    }

    #[test]
    fn bigrams_edge_cases() {
        assert!(bigrams("").is_empty());
        assert_eq!(bigrams("A"), vec!["a"]);
        assert_eq!(bigrams("AB"), vec!["ab"]);
        assert_eq!(bigrams("ABC"), vec!["ab", "bc"]);
    }
}
