// OBF 地址索引解析：对齐 OsmAnd BinaryMapAddressReaderAdapter / OBF.proto OsmAndAddressIndex
// 解析城市(城市/镇/村/邮编)、街道、建筑，提供名称搜索与按坐标最近地址查询。
// 顶层 field 7，cities 用 fixed32 长度，CityIndex/StreetIndex/BuildingIndex 用 varint 长度。

use crate::map::obf::{Cursor, ObfFile, WT_FIXED32_LEN};
use crate::model::proj::{x31_to_lon, y31_to_lat};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AddrKind {
    #[default]
    City,
    Town,
    Village,
    Postcode,
    Street,
    Building,
}

impl AddrKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::City => "城市", Self::Town => "城镇", Self::Village => "村庄",
            Self::Postcode => "邮编", Self::Street => "街道", Self::Building => "门牌",
        }
    }
}

impl AddressEntry {
    /// P1 #51：完整地址格式化（用于 UI 显示）
    /// 城市：「城市名」
    /// 街道：「城市名 · 街道名」
    /// 门牌：「城市名 · 街道名 · 门牌号」
    pub fn full_name(&self) -> String {
        match self.kind {
            AddrKind::City | AddrKind::Town | AddrKind::Village | AddrKind::Postcode => {
                self.name.clone()
            }
            AddrKind::Street => {
                if self.city.is_empty() {
                    self.name.clone()
                } else {
                    format!("{} · {}", self.city, self.name)
                }
            }
            AddrKind::Building => {
                if self.street.is_empty() && self.city.is_empty() {
                    self.name.clone()
                } else if self.street.is_empty() {
                    format!("{} · {}", self.city, self.name)
                } else if self.city.is_empty() {
                    format!("{} · {}", self.street, self.name)
                } else {
                    format!("{} · {} · {}", self.city, self.street, self.name)
                }
            }
        }
    }
}

/// 一条地址记录（城市/街道/建筑统一表示）
#[derive(Clone, Debug, Default)]
pub struct AddressEntry {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub kind: AddrKind,
    pub city: String,
    pub street: String,
    pub id: u64,
    pub name2: String,        // 建筑第二门牌号（插值用）
    pub interpolation: i32,   // 建筑门牌插值：>0 步长，0 无，-1 全部/-2 偶数/-3 奇数/-4 字母
    pub x2: i32,              // 24 zoom delta（插值终点）
    pub y2: i32,
}

#[derive(Clone, Debug, Default)]
pub struct AddressIndex {
    pub name: String,
    pub entries: Vec<AddressEntry>,
}

impl AddressIndex {
    /// 名称搜索：精确 > 前缀 > 包含；城市/街道/建筑统一匹配
    pub fn search(&self, query: &str, limit: usize) -> Vec<&AddressEntry> {
        let q = query.trim().to_lowercase();
        if q.is_empty() { return Vec::new(); }
        let (mut exact, mut prefix, mut contains) = (Vec::new(), Vec::new(), Vec::new());
        for e in &self.entries {
            let name = e.name.to_lowercase();
            if name == q { exact.push(e); }
            else if name.starts_with(&q) { prefix.push(e); }
            else if name.contains(&q) { contains.push(e); }
            if exact.len() >= limit { break; }
        }
        exact.into_iter().chain(prefix).chain(contains).take(limit).collect()
    }

    /// 限定类型搜索
    pub fn search_kind(&self, query: &str, kind: AddrKind, limit: usize) -> Vec<&AddressEntry> {
        let q = query.trim().to_lowercase();
        if q.is_empty() { return Vec::new(); }
        self.entries.iter()
            .filter(|e| e.kind == kind && e.name.to_lowercase().contains(&q))
            .take(limit).collect()
    }

    /// 反向地理编码：按距离排序的最近地址（先建筑/街道优先）
    pub fn nearest(&self, lat: f64, lon: f64, limit: usize) -> Vec<&AddressEntry> {
        let mut v: Vec<(f64, &AddressEntry)> = self.entries.iter()
            .map(|e| (distance_m(e.lat, e.lon, lat, lon), e))
            .filter(|(d, _)| d.is_finite())
            .collect();
        v.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        v.into_iter().take(limit).map(|(_, e)| e).collect()
    }

    /// 门牌插值：建筑名命中时按 name2 / x2,y2 线性插值位置（对齐 AddressSearch.houseNumber）
    pub fn house_location(entry: &AddressEntry, house: &str) -> Option<(f64, f64)> {
        if entry.name.eq_ignore_ascii_case(house) { return Some((entry.lat, entry.lon)); }
        if entry.name2.is_empty() || entry.name2.eq_ignore_ascii_case(house) == false {
            if entry.interpolation <= 0 { return None; }
        }
        let n = parse_house_number(&entry.name)? as f64;
        let m = parse_house_number(house)? as f64;
        let step = if entry.interpolation > 0 { entry.interpolation as f64 } else { 1.0 };
        if step == 0.0 || (m - n) % step != 0.0 { return None; }
        let f = (m - n) / step;
        let x1 = crate::model::proj::lon_to_x31(entry.lon) as i32;
        let y1 = crate::model::proj::lat_to_y31(entry.lat) as i32;
        let x2 = ((x1 >> 7) + entry.x2) << 7;
        let y2 = ((y1 >> 7) + entry.y2) << 7;
        Some((y31_to_lat(y1 as f64 + (y2 - y1) as f64 * f),
              x31_to_lon(x1 as f64 + (x2 - x1) as f64 * f)))
    }
}

fn parse_house_number(s: &str) -> Option<u32> {
    s.chars().filter(|c| c.is_ascii_digit()).collect::<String>().parse().ok()
}

fn distance_m(a_lat: f64, a_lon: f64, b_lat: f64, b_lon: f64) -> f64 {
    let la1 = a_lat.to_radians();
    let la2 = b_lat.to_radians();
    let dla = (b_lat - a_lat).to_radians();
    let dlo = (b_lon - a_lon).to_radians();
    let h = (dla / 2.0).sin().powi(2) + la1.cos() * la2.cos() * (dlo / 2.0).sin().powi(2);
    2.0 * 6371000.0 * h.sqrt().asin()
}

/// 读取 OBF 顶层 field 7（addressIndex）
pub fn read_address_index(file: &ObfFile, bbox: Option<(i32, i32, i32, i32)>) -> Result<AddressIndex, String> {
    let buf = file.raw();
    let mut c = Cursor::new(buf);
    let mut out = AddressIndex::default();
    while let Some((field, wire)) = c.tag() {
        if field == 0 { break; }
        if field == 7 {
            let len = c.obf_len().ok_or("addressIndex 长度错误")?;
            let block = c.take(len).ok_or("addressIndex 越界")?;
            parse_address_region(block, bbox, &mut out)?;
        } else {
            c.skip(wire).ok_or("跳过 OBF 顶层字段失败")?;
        }
    }
    Ok(out)
}

fn parse_address_region(buf: &[u8], bbox: Option<(i32, i32, i32, i32)>, out: &mut AddressIndex) -> Result<(), String> {
    let mut c = Cursor::new(buf);
    while let Some((field, wire)) = c.tag() {
        match field {
            1 if wire == 2 => { out.name = c.str().unwrap_or_default(); }
            2 if wire == 2 => { let _ = c.str(); } // name_en
            3 | 4 if wire == WT_FIXED32_LEN => { // boundaries / attributeTagsTable
                let n = c.obf_len().ok_or("地址边界长度错误")?;
                c.take(n).ok_or("地址边界越界")?;
            }
            6 if wire == WT_FIXED32_LEN => { // cities（fixed32 长度）
                let n = c.obf_len().ok_or("cities 长度错误")?;
                let block = c.take(n).ok_or("cities 越界")?;
                parse_cities_block(block, bbox, out)?;
            }
            7 if wire == WT_FIXED32_LEN => { // nameIndex（后缀词典，首版跳过）
                let n = c.obf_len().ok_or("nameIndex 长度错误")?;
                c.take(n).ok_or("nameIndex 越界")?;
            }
            _ => { c.skip(wire).ok_or("addressIndex 字段错误")?; }
        }
    }
    Ok(())
}

#[derive(Clone)]
struct CityRec {
    name: String,
    x31: i32,
    y31: i32,
    kind: AddrKind,
}

fn parse_cities_block(buf: &[u8], bbox: Option<(i32, i32, i32, i32)>, out: &mut AddressIndex) -> Result<(), String> {
    let mut c = Cursor::new(buf);
    let mut cities: Vec<CityRec> = Vec::new();
    let mut blocks: Vec<&[u8]> = Vec::new();
    while let Some((field, wire)) = c.tag() {
        match field {
            2 => { let _ = c.varint(); } // CitiesIndex.type（1/2/3），城市级别由 CityIndex.city_type 决定
            5 if wire == 2 => { // CityIndex（varint 长度）
                let n = c.varint().ok_or("CityIndex 长度错误")? as usize;
                let s = c.take(n).ok_or("CityIndex 越界")?;
                if let Some(city) = parse_city_header(s) { cities.push(city); }
            }
            7 if wire == 2 => { // CityBlockIndex（varint 长度）
                let n = c.varint().ok_or("CityBlockIndex 长度错误")? as usize;
                blocks.push(c.take(n).ok_or("CityBlockIndex 越界")?);
            }
            _ => { c.skip(wire).ok_or("cities 字段错误")?; }
        }
    }
    for (i, city) in cities.iter().enumerate() {
        let (lat, lon) = (y31_to_lat(city.y31 as f64), x31_to_lon(city.x31 as f64));
        if let Some((l, r, t, b)) = bbox {
            if !(l <= city.x31 && city.x31 <= r && b <= city.y31 && city.y31 <= t) { continue; }
        }
        out.entries.push(AddressEntry {
            name: city.name.clone(), lat, lon, kind: city.kind,
            ..Default::default()
        });
        if let Some(block) = blocks.get(i) {
            parse_city_block(block, city, out)?;
        }
    }
    Ok(())
}

fn parse_city_header(buf: &[u8]) -> Option<CityRec> {
    let mut c = Cursor::new(buf);
    let mut name = String::new();
    let mut x31 = 0i32;
    let mut y31 = 0i32;
    let mut kind = AddrKind::City;
    while let Some((field, wire)) = c.tag() {
        match field {
            1 => { // city_type: 0 City,1 Town,2 Village,3 Hamlet,4 Suburb,5 Boundary,6 Postcode
                match c.varint().unwrap_or(0) {
                    0 => kind = AddrKind::City,
                    1 => kind = AddrKind::Town,
                    2 | 3 | 4 => kind = AddrKind::Village,
                    6 => kind = AddrKind::Postcode,
                    _ => {}
                }
            }
            2 => { name = c.str().unwrap_or_default(); }
            5 => { x31 = c.varint().unwrap_or(0) as i32; }
            6 => { y31 = c.varint().unwrap_or(0) as i32; }
            _ => { c.skip(wire)?; }
        }
    }
    if name.is_empty() { None } else { Some(CityRec { name, x31, y31, kind }) }
}

fn parse_city_block(buf: &[u8], city: &CityRec, out: &mut AddressIndex) -> Result<(), String> {
    let mut c = Cursor::new(buf);
    while let Some((field, wire)) = c.tag() {
        match field {
            10 if wire == 2 => { // 不属于街道的建筑
                let n = c.varint().ok_or("BuildingIndex 长度错误")? as usize;
                let s = c.take(n).ok_or("BuildingIndex 越界")?;
                parse_building(s, city.x31, city.y31, city, "", out)?;
            }
            12 if wire == 2 => { // StreetIndex
                let n = c.varint().ok_or("StreetIndex 长度错误")? as usize;
                let s = c.take(n).ok_or("StreetIndex 越界")?;
                parse_street(s, city, out)?;
            }
            _ => { c.skip(wire).ok_or("CityBlockIndex 字段错误")?; }
        }
    }
    Ok(())
}

fn parse_street(buf: &[u8], city: &CityRec, out: &mut AddressIndex) -> Result<(), String> {
    let mut c = Cursor::new(buf);
    let mut name = String::new();
    let mut dx = 0i32;
    let mut dy = 0i32;
    let mut buildings: Vec<&[u8]> = Vec::new();
    while let Some((field, wire)) = c.tag() {
        match field {
            1 => { name = c.str().unwrap_or_default(); }
            3 => { dx = c.sint32().unwrap_or(0); }
            4 => { dy = c.sint32().unwrap_or(0); }
            12 if wire == 2 => {
                let n = c.varint().ok_or("BuildingIndex 长度错误")? as usize;
                buildings.push(c.take(n).ok_or("BuildingIndex 越界")?);
            }
            _ => { c.skip(wire).ok_or("StreetIndex 字段错误")?; }
        }
    }
    if name.is_empty() { return Ok(()); }
    // 街道坐标相对城市 24 zoom
    let sx31 = ((city.x31 >> 7) + dx) << 7;
    let sy31 = ((city.y31 >> 7) + dy) << 7;
    out.entries.push(AddressEntry {
        name: name.clone(), lat: y31_to_lat(sy31 as f64), lon: x31_to_lon(sx31 as f64),
        kind: AddrKind::Street, city: city.name.clone(), ..Default::default()
    });
    for b in buildings {
        parse_building(b, sx31, sy31, city, &name, out)?;
    }
    Ok(())
}

fn parse_building(buf: &[u8], parent_x31: i32, parent_y31: i32, city: &CityRec,
                  street: &str, out: &mut AddressIndex) -> Result<(), String> {
    let mut c = Cursor::new(buf);
    let mut name = String::new();
    let mut name2 = String::new();
    let mut interp = 0i32;
    let (mut dx, mut dy) = (0i32, 0i32);
    let (mut x2, mut y2) = (0i32, 0i32);
    while let Some((field, wire)) = c.tag() {
        match field {
            1 => { name = c.str().unwrap_or_default(); }
            3 => { name2 = c.str().unwrap_or_default(); }
            5 => { interp = c.sint32().unwrap_or(0); }
            7 => { dx = c.sint32().unwrap_or(0); }
            8 => { dy = c.sint32().unwrap_or(0); }
            9 => { x2 = c.sint32().unwrap_or(0); }
            10 => { y2 = c.sint32().unwrap_or(0); }
            _ => { c.skip(wire).ok_or("BuildingIndex 字段错误")?; }
        }
    }
    if name.is_empty() { return Ok(()); }
    let bx31 = ((parent_x31 >> 7) + dx) << 7;
    let by31 = ((parent_y31 >> 7) + dy) << 7;
    out.entries.push(AddressEntry {
        name, lat: y31_to_lat(by31 as f64), lon: x31_to_lon(bx31 as f64),
        kind: AddrKind::Building, city: city.name.clone(), street: street.to_string(),
        name2, interpolation: interp, x2, y2, ..Default::default()
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_labels() {
        assert_eq!(AddrKind::City.label(), "城市");
        assert_eq!(AddrKind::Building.label(), "门牌");
    }

    #[test]
    fn search_order_and_filter() {
        let idx = AddressIndex {
            name: "test".into(),
            entries: vec![
                AddressEntry { name: "南京路".into(), kind: AddrKind::Street, ..Default::default() },
                AddressEntry { name: "南京市".into(), kind: AddrKind::City, ..Default::default() },
                AddressEntry { name: "南京西路".into(), kind: AddrKind::Street, ..Default::default() },
            ],
        };
        let r = idx.search("南京", 10);
        assert_eq!(r.len(), 3);
        let c = idx.search_kind("南京", AddrKind::City, 10);
        assert_eq!(c.len(), 1);
    }

    #[test]
    fn house_number_interpolation() {
        let b = AddressEntry {
            name: "10".into(), name2: "20".into(), interpolation: 2,
            lon: 117.0, lat: 39.0,
            x2: (1 << 7) + 200, y2: 0, // x31 增加约 200<<7
            ..Default::default()
        };
        assert!(AddressIndex::house_location(&b, "10").is_some());
        let at14 = AddressIndex::house_location(&b, "14").unwrap();
        assert!(at14.1 > 117.0, "lon={}", at14.1);
        assert!(AddressIndex::house_location(&b, "11").is_none());
    }

    #[test]
    fn city_block_varint_lengths() {
        // CityBlockIndex: field 12 (0x62) + varint 长度 + StreetIndex(name="Z", x=0,y=0)
        let street = [0x0a, 0x01, b'Z', 0x18, 0x00, 0x20, 0x00];
        let mut block = vec![0x62, street.len() as u8];
        block.extend_from_slice(&street);
        let city = CityRec { name: "C".into(), x31: 1 << 7, y31: 2 << 7, kind: AddrKind::City };
        let mut out = AddressIndex::default();
        parse_city_block(&block, &city, &mut out).unwrap();
        assert_eq!(out.entries.len(), 1);
        assert_eq!(out.entries[0].name, "Z");
        assert_eq!(out.entries[0].kind, AddrKind::Street);
    }

    #[test]
    fn city_header_fields() {
        // city_type=0, name="C", x=256, y=512
        let mut b = vec![0x08, 0x00, 0x12, 0x01, b'C', 0x28, 0x80, 0x02, 0x30, 0x80, 0x04];
        let c = parse_city_header(&b).unwrap();
        assert_eq!(c.name, "C");
        assert_eq!(c.x31, 256);
        assert_eq!(c.y31, 512);
        b[1] = 2; // village
        assert_eq!(parse_city_header(&b).unwrap().kind, AddrKind::Village);
    }

    /// P1 #51：full_name 格式化测试
    #[test]
    fn full_name_formatting() {
        // 城市：直接返回名称
        let city = AddressEntry { name: "北京市".into(), kind: AddrKind::City, ..Default::default() };
        assert_eq!(city.full_name(), "北京市");
        // 街道：城市 · 街道
        let street = AddressEntry {
            name: "南京路".into(), city: "上海市".into(), kind: AddrKind::Street, ..Default::default()
        };
        assert_eq!(street.full_name(), "上海市 · 南京路");
        // 门牌：城市 · 街道 · 门牌号
        let building = AddressEntry {
            name: "100".into(), city: "北京市".into(), street: "长安街".into(),
            kind: AddrKind::Building, ..Default::default()
        };
        assert_eq!(building.full_name(), "北京市 · 长安街 · 100");
        // 街道无城市：直接返回名称
        let bare_street = AddressEntry { name: "无名路".into(), kind: AddrKind::Street, ..Default::default() };
        assert_eq!(bare_street.full_name(), "无名路");
    }
}
