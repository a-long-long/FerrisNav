// OBF writer 骨架（mapgen 输出层，对齐 MAPGEN-PARITY.md 的 `ferrisnav-obf::writer`）
//
// 目标：不是与 Java 工具字节级一致的完整生成器，而是**可被自研 `ObfFile` reader
// 正确读回**的最小 OBF 容器骨架，用来打通「几何 → 逐级化简 → 写出 OBF」的管线。
//
// 结构（与 src/map/obf.rs 的 reader 严格对称）：
//   OsmAndStructure：field1 version / field18 date / field6 mapIndex(块) / field32 version
//   MapIndex：field2 name / field4 rule* / field5 level(块)* / field100 block(块, reader 跳过)
//   MapRoot(level)：field1 maxZoom / field2 minZoom / field3..6 边界 / field7 box(块)
//   MapDataBox：field1..4 四边界(相对 root 的 sint32 delta, 此处为 0 即整块) / field5 shiftToMapData(8 字节占位, 回填为相对偏移)
//   MapDataBlock：varint(len) 前缀 + field10 baseId / field12 object* / field15 stringTable
//   MapDataObject：field1|2 几何(32 单位量化 zigzag delta) / field7 types / field10 names / field12 id
//
// 关键：block 放在 mapIndex 内（field100），box 的 shift 为「block 相对 box 的偏移」，
// data_start 在两者中抵消，因此无需知道文件绝对偏移，只要在 mapIndex 组装后回填即可。

use crate::map::obf::MapObject;
use std::collections::HashMap;

/// 坐标量化位数（与 reader 的 SHIFT_COORDINATES 对齐）
const SHIFT: i32 = 5;
/// 清除低 5 位（32 单位对齐）
const COORD_MASK: i32 = !((1 << SHIFT) - 1);

/// 一个 zoom 层（对应一个 MapRoot）
#[derive(Clone, Debug)]
pub struct MapLayer {
    pub min_zoom: i32,
    pub max_zoom: i32,
    pub objects: Vec<MapObject>,
}

/// 编码规则（reader 的 EncodingRule，writer 只需写回相同字段）
#[derive(Clone, Debug)]
pub struct EncodingRuleOut {
    pub id: u32,
    pub tag: String,
    pub value: String,
    pub min_zoom: i32,
    pub type_flags: u32,
}

/// OBF writer 骨架
#[derive(Clone, Debug, Default)]
pub struct ObfWriter {
    pub version: u32,
    pub date_created: i64,
    pub name: String,
    pub rules: Vec<EncodingRuleOut>,
    pub layers: Vec<MapLayer>,
}

impl ObfWriter {
    pub fn new(version: u32, date_created: i64) -> Self {
        Self { version, date_created, name: "FerrisNav Map".into(), rules: Vec::new(), layers: Vec::new() }
    }

    pub fn add_rule(&mut self, rule: EncodingRuleOut) {
        self.rules.push(rule);
    }

    pub fn add_layer(&mut self, layer: MapLayer) {
        self.layers.push(layer);
    }

    /// 序列化为完整 OBF 字节
    pub fn to_bytes(&self) -> Vec<u8> {
        let map_index = self.build_map_index();
        let mut file = Vec::new();
        // OsmAndStructure
        write_varint_field(&mut file, 1, self.version as u64);
        write_varint_field(&mut file, 18, self.date_created as u64);
        write_tag(&mut file, 6, WIRE_OBF_LEN);
        write_obf_len(&mut file, map_index.len());
        file.extend_from_slice(&map_index);
        write_varint_field(&mut file, 32, self.version as u64); // 首尾版本校验
        file
    }

    pub fn write_to(&self, path: &str) -> Result<(), String> {
        if let Some(parent) = std::path::Path::new(path).parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {}", e))?;
            }
        }
        std::fs::write(path, self.to_bytes()).map_err(|e| format!("写 OBF 失败: {}", e))
    }

    /// 组装 MapIndex（含各 level 与各 block），并在最后回填 box 的 shift 偏移
    fn build_map_index(&self) -> Vec<u8> {
        let mut mi: Vec<u8> = Vec::new();
        // field2 name
        write_string_field(&mut mi, 2, &self.name);
        // field4 rules
        for r in &self.rules {
            let mut rb = Vec::new();
            write_string_field(&mut rb, 3, &r.tag);
            write_string_field(&mut rb, 5, &r.value);
            write_varint_field(&mut rb, 7, r.id as u64);
            write_varint_field(&mut rb, 9, r.min_zoom as u32 as u64);
            write_varint_field(&mut rb, 10, r.type_flags as u64);
            write_bytes_field(&mut mi, 4, &rb);
        }

        // 先写全部 level，记录 (level 起点, box 内容起点, shift 占位位置)
        struct BoxRef { level_offset: usize, box_offset_in_level: usize, shift_abs: usize }
        let mut box_refs: Vec<BoxRef> = Vec::new();
        for layer in &self.layers {
            let (root_l, root_r, root_t, root_b) = layer_bounds(layer);
            // 构建 box（四边界 delta 必须显式写出：官方 reader 的 MapTree 边界默认 0，
            // 只写 shift 会让 tree 边界停在 0 而被查询框全部跳过）
            let (box_bytes, shift_placeholder) = build_box();
            // 构建 level
            let mut level = Vec::new();
            write_varint_field(&mut level, 1, layer.max_zoom as u32 as u64);
            write_varint_field(&mut level, 2, layer.min_zoom as u32 as u64);
            write_varint_field(&mut level, 3, root_l as u32 as u64);
            write_varint_field(&mut level, 4, root_r as u32 as u64);
            write_varint_field(&mut level, 5, root_t as u32 as u64);
            write_varint_field(&mut level, 6, root_b as u32 as u64);
            write_tag(&mut level, 7, WIRE_OBF_LEN);
            write_obf_len(&mut level, box_bytes.len());
            let box_offset_in_level = level.len();
            level.extend_from_slice(&box_bytes);
            // level 写入 mi（field5 块）
            write_tag(&mut mi, 5, WIRE_OBF_LEN);
            write_obf_len(&mut mi, level.len());
            let level_content = mi.len();
            mi.extend_from_slice(&level);
            box_refs.push(BoxRef {
                level_offset: level_content,
                box_offset_in_level,
                shift_abs: level_content + box_offset_in_level + shift_placeholder,
            });
        }

        // 再写各 level 的 block（field100，reader 跳过），记录 block 起点
        let mut block_offsets: Vec<usize> = Vec::new();
        for layer in &self.layers {
            let (root_l, root_t) = {
                let (l, _r, t, _b) = layer_bounds(layer);
                (l, t)
            };
            let block = build_block(&layer.objects, root_l, root_t);
            write_tag(&mut mi, 100, WIRE_LEN);
            write_varint(&mut mi, block.len() as u64);
            let block_offset = mi.len();
            mi.extend_from_slice(&block);
            block_offsets.push(block_offset);
        }

        // 回填 box shift = block 相对 box 的偏移
        for (i, b) in box_refs.iter().enumerate() {
            let block_abs = block_offsets[i] as i64;
            let box_abs = (b.level_offset + b.box_offset_in_level) as i64;
            let shift = (block_abs - box_abs).max(0) as u64;
            write_obf_len8_at(&mut mi, b.shift_abs, shift);
        }
        mi
    }
}

// ---------------------------------------------------------------------------
// 坐标转换（与 reader 的 x31_to_lon / y31_to_lat 互逆）
// ---------------------------------------------------------------------------

fn lon_to_x31(lon: f64) -> i32 {
    ((lon / 360.0 + 0.5) * (1u64 << 31) as f64).floor() as i32
}

fn lat_to_y31(lat: f64) -> i32 {
    let r = lat.to_radians();
    let y = (0.5 - r.tan().asinh() / (2.0 * std::f64::consts::PI)) * (1u64 << 31) as f64;
    y.floor() as i32
}

/// 计算一个 layer 的 31 位坐标包围盒（对齐到 32 单位）
fn layer_bounds(layer: &MapLayer) -> (i32, i32, i32, i32) {
    let (mut min_x, mut max_x) = (i32::MAX, i32::MIN);
    let (mut min_y, mut max_y) = (i32::MAX, i32::MIN);
    for o in &layer.objects {
        for &(lat, lon) in &o.points {
            let x = lon_to_x31(lon);
            let y = lat_to_y31(lat);
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
    }
    if min_x == i32::MAX {
        return (-1, 1, -1, 1);
    }
    (min_x & COORD_MASK, max_x & COORD_MASK, min_y & COORD_MASK, max_y & COORD_MASK)
}

// ---------------------------------------------------------------------------
// MapDataBlock / MapDataObject 组装
// ---------------------------------------------------------------------------

/// 构建 MapDataBox 内容：field1..4 四边界相对父级的 delta（0 = 覆盖整个 root），
/// field5 shiftToMapData 的 8 字节占位。
/// 官方 reader 的 MapTree 四边界默认 0 且不继承父级，缺省边界字段会让整棵树被查询框跳过。
fn build_box() -> (Vec<u8>, usize) {
    let mut box_bytes = Vec::new();
    for field in 1..=4u64 {
        write_tag(&mut box_bytes, field, WIRE_VARINT);
        write_sint32(&mut box_bytes, 0);
    }
    write_tag(&mut box_bytes, 5, WIRE_OBF_LEN);
    let shift_placeholder = box_bytes.len();
    write_obf_len8(&mut box_bytes, 0);
    (box_bytes, shift_placeholder)
}

fn build_block(objects: &[MapObject], root_left: i32, root_top: i32) -> Vec<u8> {
    let mut inner = Vec::new();
    write_varint_field(&mut inner, 10, 0); // base_id
    let mut pool: Vec<String> = Vec::new();
    let mut pool_index: HashMap<String, usize> = HashMap::new();
    for obj in objects {
        let ob = build_object(obj, root_left, root_top, &mut pool, &mut pool_index);
        write_bytes_field(&mut inner, 12, &ob);
    }
    // stringTable（必须在所有 object 之后，reader 在遇到它时才回填）
    let mut st = Vec::new();
    for s in &pool {
        write_string_field(&mut st, 1, s);
    }
    write_bytes_field(&mut inner, 15, &st);
    // 长度前缀（标准 varint，reader 用 varint() 读）
    let mut out = Vec::new();
    write_varint(&mut out, inner.len() as u64);
    out.extend_from_slice(&inner);
    out
}

fn build_object(
    obj: &MapObject,
    root_left: i32,
    root_top: i32,
    pool: &mut Vec<String>,
    pool_index: &mut HashMap<String, usize>,
) -> Vec<u8> {
    let mut o = Vec::new();
    // 几何（必须是第一个字段，reader 只认 field1/2）
    let geo_field = if obj.area { 2u64 } else { 1u64 };
    let mut coords = Vec::new();
    let mut px = root_left & COORD_MASK;
    let mut py = root_top & COORD_MASK;
    for &(lat, lon) in &obj.points {
        let qx = lon_to_x31(lon) & COORD_MASK;
        let qy = lat_to_y31(lat) & COORD_MASK;
        let dx = (qx - px) >> SHIFT;
        let dy = (qy - py) >> SHIFT;
        write_sint32(&mut coords, dx);
        write_sint32(&mut coords, dy);
        px = qx;
        py = qy;
    }
    write_bytes_field(&mut o, geo_field, &coords);

    // types（field7 主类型；field6 是 official 的 additionalTypes），repeated varint
    if !obj.types.is_empty() {
        let mut t = Vec::new();
        for &ty in &obj.types {
            write_varint(&mut t, ty as u64);
        }
        write_bytes_field(&mut o, 7, &t);
    }
    // P1-7：additionalTypes 独立写入 field 6，避免与主类型混为一谈
    if !obj.additional_types.is_empty() {
        let mut t = Vec::new();
        for &ty in &obj.additional_types {
            write_varint(&mut t, ty as u64);
        }
        write_bytes_field(&mut o, 6, &t);
    }

    // names（field10，repeated (stag, pidx)）
    if !obj.names.is_empty() {
        let mut nm = Vec::new();
        for (stag, name) in &obj.names {
            write_varint(&mut nm, *stag as u64);
            let idx = if let Some(&i) = pool_index.get(name) {
                i
            } else {
                let i = pool.len();
                pool.push(name.clone());
                pool_index.insert(name.clone(), i);
                i
            };
            write_varint(&mut nm, idx as u64);
        }
        write_bytes_field(&mut o, 10, &nm);
    }

    // id（field12，sint64）
    write_tag(&mut o, 12, WIRE_VARINT);
    write_sint64(&mut o, obj.id);
    o
}

// ---------------------------------------------------------------------------
// 编码原语
// ---------------------------------------------------------------------------

pub const WIRE_VARINT: u32 = 0;
pub const WIRE_LEN: u32 = 2; // 标准长度前缀（varint）
/// OBF 索引块专用 wire-type：长度用 obf_len（4/8 字节大端）
pub const WIRE_OBF_LEN: u32 = 6;

pub fn write_varint(buf: &mut Vec<u8>, mut v: u64) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            buf.push(b);
            return;
        }
        buf.push(b | 0x80);
    }
}

fn zigzag32(v: i32) -> u64 {
    ((v << 1) ^ (v >> 31)) as u32 as u64
}

fn zigzag64(v: i64) -> u64 {
    ((v << 1) ^ (v >> 63)) as u64
}

pub fn write_tag(buf: &mut Vec<u8>, field: u64, wire: u32) {
    write_varint(buf, (field << 3) | wire as u64);
}

fn write_sint32(buf: &mut Vec<u8>, v: i32) {
    write_varint(buf, zigzag32(v));
}

fn write_sint64(buf: &mut Vec<u8>, v: i64) {
    write_varint(buf, zigzag64(v));
}

fn write_varint_field(buf: &mut Vec<u8>, field: u64, v: u64) {
    write_tag(buf, field, WIRE_VARINT);
    write_varint(buf, v);
}

fn write_bytes_field(buf: &mut Vec<u8>, field: u64, data: &[u8]) {
    write_tag(buf, field, WIRE_LEN);
    write_varint(buf, data.len() as u64);
    buf.extend_from_slice(data);
}

fn write_string_field(buf: &mut Vec<u8>, field: u64, s: &str) {
    write_bytes_field(buf, field, s.as_bytes());
}

/// OBF readInt 编码：< 2^31 用 4 字节大端（首字节 <=0x7f），否则 8 字节
fn write_obf_len(buf: &mut Vec<u8>, len: usize) {
    if len < (1usize << 31) {
        buf.push(((len >> 24) & 0x7f) as u8);
        buf.push(((len >> 16) & 0xff) as u8);
        buf.push(((len >> 8) & 0xff) as u8);
        buf.push((len & 0xff) as u8);
    } else {
        buf.push(0x80 | ((len >> 56) & 0x7f) as u8);
        for i in (0..7).rev() {
            buf.push(((len >> (8 * i)) & 0xff) as u8);
        }
    }
}

/// 固定 8 字节的 obf_len（占位与回填都用它，保证 box 长度稳定）
fn write_obf_len8(buf: &mut Vec<u8>, v: u64) {
    buf.push(0x80 | ((v >> 56) & 0x7f) as u8);
    for i in (0..7).rev() {
        buf.push(((v >> (8 * i)) & 0xff) as u8);
    }
}

fn write_obf_len8_at(buf: &mut [u8], at: usize, v: u64) {
    let bytes = {
        let mut b = Vec::with_capacity(8);
        write_obf_len8(&mut b, v);
        b
    };
    if at + 8 <= buf.len() {
        buf[at..at + 8].copy_from_slice(&bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varint_roundtrip() {
        for v in [0u64, 1, 127, 128, 300, 16384, u32::MAX as u64] {
            let mut b = Vec::new();
            write_varint(&mut b, v);
            // 用 reader 的 Cursor 解回（同 crate）
            let mut c = crate::map::obf::Cursor::new(&b);
            assert_eq!(c.varint(), Some(v));
        }
    }

    #[test]
    fn obf_len_roundtrip() {
        for v in [0usize, 1, 127, 128, 65535, 1 << 20] {
            let mut b = Vec::new();
            write_obf_len(&mut b, v);
            let mut c = crate::map::obf::Cursor::new(&b);
            assert_eq!(c.obf_len(), Some(v));
        }
    }

    #[test]
    fn coord_transform_roundtrip() {
        for (lat, lon) in [(0.0, 0.0), (22.1987, 113.5439), (-33.86, 151.2), (60.0, 30.0)] {
            let x = lon_to_x31(lon);
            let y = lat_to_y31(lat);
            let back_lon = x as f64 / 2147483648.0 * 360.0 - 180.0;
            let n = std::f64::consts::PI - 2.0 * std::f64::consts::PI * y as f64 / 2147483648.0;
            let back_lat = n.sinh().atan() * 180.0 / std::f64::consts::PI;
            assert!((back_lon - lon).abs() < 1e-5, "lon {} -> {}", lon, back_lon);
            assert!((back_lat - lat).abs() < 1e-5, "lat {} -> {}", lat, back_lat);
        }
    }

    fn line(id: i64, name: &str, pts: Vec<(f64, f64)>) -> MapObject {
        MapObject { points: pts, types: vec![1], additional_types: vec![], names: vec![(0, name.into())], area: false, id }
    }

    #[test]
    fn box_writes_explicit_bounds_then_shift() {
        // 官方 reader 要求 box 里显式出现四边界增量和 shift，缺边界会让 tree 不可见
        let (b, shift_at) = build_box();
        let mut c = crate::map::obf::Cursor::new(&b);
        let mut fields = Vec::new();
        while let Some((f, w)) = c.tag() {
            fields.push((f, w));
            c.skip(w).unwrap();
        }
        assert_eq!(fields, vec![(1, 0), (2, 0), (3, 0), (4, 0), (5, WIRE_OBF_LEN)]);
        assert_eq!(shift_at, 9, "shift 值应紧跟 field5 tag（前有四边界各 2 字节）");
    }

    #[test]
    fn object_writes_types_to_official_primary_field() {
        let obj = MapObject {
            points: vec![(0.0, 0.0), (0.001, 0.001)],
            types: vec![9, 10],
            additional_types: vec![],
            names: vec![(3, "n".into())],
            area: false,
            id: 5,
        };
        let mut pool = Vec::new();
        let mut pool_index = HashMap::new();
        let o = build_object(&obj, 0, 0, &mut pool, &mut pool_index);
        let mut c = crate::map::obf::Cursor::new(&o);
        let mut fields = Vec::new();
        while let Some((f, w)) = c.tag() {
            fields.push((f, w));
            c.skip(w).unwrap();
        }
        // field7 才是官方 MapData.TYPES（field6 是 additionalTypes）
        assert_eq!(fields, vec![(1, 2), (7, 2), (10, 2), (12, 0)]);
    }

    #[test]
    fn writes_and_reads_back_minimal_obf() {
        let mut w = ObfWriter::new(2, 0);
        w.name = "test".into();
        w.add_layer(MapLayer {
            min_zoom: 14,
            max_zoom: 16,
            objects: vec![line(1, "中山路", vec![
                (22.100, 113.500),
                (22.105, 113.505),
                (22.110, 113.510),
            ])],
        });
        let dir = std::env::temp_dir().join(format!("ferrisnav-obf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("roundtrip.obf");
        let path = path.to_str().unwrap();
        w.write_to(path).unwrap();

        let f = crate::map::obf::ObfFile::open(path).unwrap();
        assert_eq!(f.version, 2);
        assert_eq!(f.map_indexes.len(), 1);
        assert_eq!(f.map_indexes[0].name, "test");
        assert_eq!(f.map_indexes[0].roots.len(), 1);
        let root = &f.map_indexes[0].roots[0];
        assert_eq!((root.min_zoom, root.max_zoom), (14, 16));

        let objs = f.read_objects(0, 0).unwrap();
        assert_eq!(objs.len(), 1);
        assert_eq!(objs[0].names.first().unwrap().1, "中山路");
        assert_eq!(objs[0].types, vec![1]);
        assert!(!objs[0].area);
        assert_eq!(objs[0].points.len(), 3);
        // 坐标应近似还原（32 单位量化误差 ~0.3m）
        assert!((objs[0].points[0].0 - 22.100).abs() < 1e-4);
        assert!((objs[0].points[0].1 - 113.500).abs() < 1e-4);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn writes_area_and_multiple_layers() {
        let mut w = ObfWriter::new(2, 0);
        let poly = MapObject {
            points: vec![(0.0, 0.0), (0.0, 0.01), (0.01, 0.01), (0.01, 0.0)],
            types: vec![5],
            additional_types: vec![],
            names: vec![(0, "湖".into())],
            area: true,
            id: 7,
        };
        w.add_layer(MapLayer { min_zoom: 10, max_zoom: 12, objects: vec![poly.clone()] });
        w.add_layer(MapLayer { min_zoom: 13, max_zoom: 16, objects: vec![poly] });
        let dir = std::env::temp_dir().join(format!("ferrisnav-obf2-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("multi.obf");
        let path = path.to_str().unwrap();
        w.write_to(path).unwrap();

        let f = crate::map::obf::ObfFile::open(path).unwrap();
        assert_eq!(f.map_indexes[0].roots.len(), 2);
        let a = f.read_objects(0, 0).unwrap();
        let b = f.read_objects(0, 1).unwrap();
        assert_eq!(a.len(), 1);
        assert_eq!(b.len(), 1);
        assert!(a[0].area);
        assert_eq!(a[0].names.first().unwrap().1, "湖");
        let _ = std::fs::remove_file(path);
    }
}
