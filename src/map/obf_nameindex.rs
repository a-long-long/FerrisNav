// OBF nameIndex 解析：对齐 OsmAnd NameIndexReader / SearchAlgorithms
// 结构：prefix key 表(IndexedStringTable) + 后缀 delta 字典 + atom 位集 → 还原完整名称。
// 地址索引顶层 field 7 内的 field 7；POI 索引亦有同类结构（首版只接地址索引）。

use crate::map::obf::{Cursor, ObfFile, WT_FIXED32_LEN};
use std::collections::HashMap;

/// 从 nameIndex 还原出的一个名称及其对象类型
#[derive(Clone, Debug, Default)]
pub struct NameIndexEntry {
    pub name: String,
    pub prefix: String,
    pub kind: u32,      // 0 boundary / 1 city / 2 postcode / 3 village / 4 street
    pub shift: usize,   // atom 在 nameIndex 消息体中的偏移
}

#[derive(Clone, Debug, Default)]
pub struct NameIndex {
    pub entries: Vec<NameIndexEntry>,
    pub common_words: Vec<String>,
}

impl NameIndex {
    /// 名称搜索（精确 > 前缀 > 包含）
    pub fn search(&self, query: &str, limit: usize) -> Vec<&NameIndexEntry> {
        let q = query.trim().to_lowercase();
        if q.is_empty() { return Vec::new(); }
        let (mut exact, mut prefix, mut contains) = (Vec::new(), Vec::new(), Vec::new());
        for e in &self.entries {
            let n = e.name.to_lowercase();
            if n == q { exact.push(e); }
            else if n.starts_with(&q) { prefix.push(e); }
            else if n.contains(&q) { contains.push(e); }
            if exact.len() >= limit { break; }
        }
        exact.into_iter().chain(prefix).chain(contains).take(limit).collect()
    }
}

/// 读取 OBF 顶层 field 7（addressIndex）里的 nameIndex（field 7）
pub fn read_address_name_index(file: &ObfFile) -> Result<NameIndex, String> {
    let buf = file.raw();
    let mut c = Cursor::new(buf);
    let mut out = NameIndex::default();
    while let Some((field, wire)) = c.tag() {
        if field == 0 { break; }
        if field == 7 {
            let len = c.obf_len().ok_or("addressIndex 长度错误")?;
            let region = c.take(len).ok_or("addressIndex 越界")?;
            let mut r = Cursor::new(region);
            while let Some((f, w)) = r.tag() {
                if f == 0 { break; }
                if f == 7 {
                    let n = r.obf_len().ok_or("nameIndex 长度错误")?;
                    let block = r.take(n).ok_or("nameIndex 越界")?;
                    parse_name_index(block, &mut out)?;
                } else if r.skip(w).is_none() { break; }
            }
            break;
        } else if c.skip(wire).is_none() { break; }
    }
    let mut seen: std::collections::HashSet<(String, u32)> = std::collections::HashSet::new();
    out.entries.retain(|e| {
        if e.name.contains("altnamecommon") || e.name.contains("cityasstreetcommon") { return false; }
        seen.insert((e.name.clone(), e.kind))
    });
    Ok(out)
}

/// 通用 nameIndex 解析（addressIndex / poiIndex 共用）
pub fn parse_name_index(buf: &[u8], out: &mut NameIndex) -> Result<(), String> {
    let mut c = Cursor::new(buf);
    let mut keys: HashMap<usize, String> = HashMap::new();
    while let Some((field, wire)) = c.tag() {
        match field {
            4 if wire == WT_FIXED32_LEN => { // IndexedStringTable（fixed32 长度）
                let n = c.obf_len().ok_or("nameIndex table 长度错误")?;
                let start = c.pos;
                let table = c.take(n).ok_or("nameIndex table 越界")?;
                parse_indexed_table(table, start, "", &mut keys);
            }
            6 if wire == 2 => { // CommonIndexedStats
                let n = c.varint().ok_or("commonStats 长度错误")? as usize;
                let s = c.take(n).ok_or("commonStats 越界")?;
                out.common_words = parse_common_stats(s);
            }
            7 if wire == 2 => { // AddressNameIndexData（varint 长度）
                let shift = c.pos;
                let n = c.varint().ok_or("atom 块长度错误")? as usize;
                let data = c.take(n).ok_or("atom 块越界")?;
                let common = out.common_words.clone();
                parse_address_name_data(data, shift, &keys, &common, out)?;
            }
            _ => { c.skip(wire).ok_or("nameIndex 字段错误")?; }
        }
    }
    Ok(())
}

/// IndexedStringTable: key(3) + val(4, OBF readInt 大端) + subtables(5)
/// 对齐 BinaryMapIndexReader.readNameIndexInspector：前缀来自父 key，不是 field 1。
fn parse_indexed_table(buf: &[u8], start: usize, inherited: &str, keys: &mut HashMap<usize, String>) {
    let mut c = Cursor::new(buf);
    let mut last_key: Option<String> = None;
    while let Some((field, wire)) = c.tag() {
        match field {
            3 if wire == 2 => {
                let k = c.str().unwrap_or_default();
                last_key = Some(format!("{}{}", inherited, k));
            }
            4 => { // val 用 OBF readInt() 读取（大端 4/8 字节）
                if let Some(val) = c.obf_len() {
                    if let Some(k) = &last_key {
                        keys.insert(start + val, k.clone());
                    }
                }
            }
            5 if wire == 2 => {
                if let Some(n) = c.varint() {
                    if let Some(sub) = c.take(n as usize) {
                        let parent = last_key.clone().unwrap_or_else(|| inherited.to_string());
                        parse_indexed_table(sub, start, &parent, keys);
                    }
                }
            }
            _ => { if c.skip(wire).is_none() { break; } }
        }
    }
}

/// CommonIndexedStats.value(4) 是 delta 编码的后缀词典
fn parse_common_stats(buf: &[u8]) -> Vec<String> {
    let mut c = Cursor::new(buf);
    let mut raw: Vec<String> = Vec::new();
    while let Some((field, wire)) = c.tag() {
        if field == 0 { break; }
        if field == 4 && wire == 2 {
            raw.push(c.str().unwrap_or_default());
        } else if c.skip(wire).is_none() { break; }
    }
    let mut out = Vec::new();
    let mut prev = String::new();
    for s in raw {
        let d = decode_suffix(&prev, &s);
        prev = d.clone();
        out.push(d);
    }
    out
}

/// AddressNameIndexData: suffixesDictionary(2) + suffixesCommonDictionary(3) + atom(4)
fn parse_address_name_data(
    buf: &[u8], shift: usize, keys: &HashMap<usize, String>,
    common: &[String], out: &mut NameIndex,
) -> Result<(), String> {
    let mut c = Cursor::new(buf);
    let mut suffixes: Vec<String> = Vec::new();
    let mut common_ids: Vec<u32> = Vec::new();
    let mut atoms: Vec<&[u8]> = Vec::new();
    while let Some((field, wire)) = c.tag() {
        match field {
            2 if wire == 2 => suffixes.push(c.str().unwrap_or_default()),
            3 => common_ids.push(c.varint().unwrap_or(0) as u32),
            4 if wire == 2 => {
                let n = c.varint().ok_or("atom 长度错误")? as usize;
                atoms.push(c.take(n).ok_or("atom 越界")?);
            }
            _ => { c.skip(wire).ok_or("atom 块字段错误")?; }
        }
    }
    let mut decoded: Vec<String> = Vec::new();
    let mut prev = String::new();
    for s in &suffixes {
        let d = decode_suffix(&prev, s);
        prev = d.clone();
        decoded.push(d);
    }
    for id in common_ids {
        if let Some(w) = common.get(id as usize) { decoded.push(format!(" {}", w)); }
    }
    // atom 块偏移优先；若找不到则尝试从 atom 的 shiftToIndex 关联
    let key = keys.get(&shift).cloned().unwrap_or_default();
    for a in atoms {
        let (kind, bits, extra, shift_back) = parse_name_atom(a);
        let key = if key.is_empty() {
            // shiftToIndex = atom_shift - target，查表
            if shift_back != 0 { keys.get(&shift.saturating_sub(shift_back as usize)).cloned().unwrap_or_default() }
            else { String::new() }
        } else { key.clone() };
        // 对齐 Java：非空格开头后缀补前缀，空格开头后缀自带分隔
        let suffixed: Vec<String> = decoded.iter()
            .map(|s| if s.starts_with(' ') { s.clone() } else { format!("{}{}", key, s) })
            .collect();
        let name = compose_name(&suffixed, &bits, &extra);
        if !name.is_empty() {
            out.entries.push(NameIndexEntry { name, prefix: key, kind, shift });
        }
    }
    Ok(())
}

/// AddressNameIndexDataAtom: type(3) + shiftToIndex(5) + suffixesBitsetIndex(8) + extraSuffix(9)
fn parse_name_atom(buf: &[u8]) -> (u32, Vec<u32>, Vec<String>, i32) {
    let mut c = Cursor::new(buf);
    let mut kind = 0u32;
    let mut bits = Vec::new();
    let mut extra = Vec::new();
    let mut shift_back = 0i32;
    while let Some((field, wire)) = c.tag() {
        match field {
            3 => { kind = c.varint().unwrap_or(0) as u32; }
            5 => { shift_back = c.int32().unwrap_or(0); }
            8 => { bits.push(c.varint().unwrap_or(0) as u32); }
            9 if wire == 2 => { extra.push(c.str().unwrap_or_default()); }
            _ => { if c.skip(wire).is_none() { break; } }
        }
    }
    (kind, bits, extra, shift_back)
}

/// 后缀 delta 解码：U+E100..U+F8FF 表示与上一后缀的公共前缀长度，U+E000 为原样转义
fn decode_suffix(prev: &str, enc: &str) -> String {
    if enc.is_empty() { return String::new(); }
    let mut chars = enc.chars();
    let first = chars.next().unwrap() as u32;
    if (0xE100..=0xF8FF).contains(&first) {
        let n = (first - 0xE100) as usize;
        let p: Vec<char> = prev.chars().collect();
        let take = n.min(p.len());
        let mut s: String = p[..take].iter().collect();
        s.push_str(chars.as_str());
        s
    } else if first == 0xE000 {
        chars.as_str().to_string()
    } else {
        enc.to_string()
    }
}

/// 位集 → 名称：偶数位为 suffixesDictionary 索引(bit/2-1)，奇数为数字(bit>>2)，0 为分词符
fn compose_name(suffixes: &[String], bits: &[u32], extra: &[String]) -> String {
    let mut out = String::new();
    for &bit in bits {
        if bit == 0 { continue; }
        if bit % 2 == 0 {
            let idx = (bit / 2) as usize;
            if idx > 0 {
                if let Some(s) = suffixes.get(idx - 1) { out.push_str(s); }
            }
        } else {
            if bit % 4 == 1 { out.push(' '); }
            out.push_str(&(bit >> 2).to_string());
        }
    }
    for e in extra { out.push_str(e); }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suffix_delta_decode() {
        assert_eq!(decode_suffix("", "北路"), "北路");
        assert_eq!(decode_suffix("", "\u{E000} street"), " street");
        // 0xE100 + 2 → 复用上一条前 2 字符
        assert_eq!(decode_suffix("北路", "\u{E102}段"), "北路段");
    }

    #[test]
    fn compose_from_bitset() {
        let suf = vec!["南京人民".to_string(), " 广场".to_string(), "南京站".to_string()];
        let bits = vec![2, 4, 6];
        assert_eq!(compose_name(&suf, &bits, &[]), "南京人民 广场南京站");
        // 奇数位：数字 3 (bit=13，13%4==1 带空格前缀；偶数位才是词典索引)
        assert_eq!(compose_name(&[], &[13], &[]), "3");
        assert_eq!(compose_name(&[], &[], &["B".to_string()]), "B");
    }

    #[test]
    fn indexed_table_shift_mapping() {
        // field3 key="A" + field4 val (OBF readInt 大端 0x10) → shift=start+16
        let b = vec![0x1a, 0x01, b'A', 0x20, 0x00, 0x00, 0x00, 0x10];
        let mut keys = HashMap::new();
        parse_indexed_table(&b, 100, "", &mut keys);
        assert_eq!(keys.get(&116).map(String::as_str), Some("A"));
        // 父 key "Hu" 作为前缀 → "HuA"
        let b2 = vec![0x1a, 0x01, b'A', 0x20, 0x00, 0x00, 0x00, 0x20];
        let mut keys2 = HashMap::new();
        parse_indexed_table(&b2, 0, "Hu", &mut keys2);
        assert_eq!(keys2.get(&32).map(String::as_str), Some("HuA"));
    }

    #[test]
    fn name_search_order() {
        let idx = NameIndex {
            entries: vec![
                NameIndexEntry { name: "人民广场".into(), prefix: "人民".into(), kind: 4, shift: 1 },
                NameIndexEntry { name: "人民公园".into(), prefix: "人民".into(), kind: 4, shift: 2 },
                NameIndexEntry { name: "A人民B".into(), prefix: "A".into(), kind: 1, shift: 3 },
            ],
            common_words: Vec::new(),
        };
        let r = idx.search("人民", 10);
        assert_eq!(r.len(), 3);
        assert_eq!(r[0].name, "人民广场");
    }
}
