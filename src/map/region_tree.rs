// OsmAnd regions.ocbf 区域树解析：复用自研 OBF reader 的 mapIndex 对象，
// 从 encoding rules 取 key_name/download_name/region_prefix/region_suffix/name:zh 标签，
// 构建世界→洲→国家→地区的层级，供下载器按地区筛选。

use super::obf::{ObfFile, MapIndexInfo};
use std::collections::HashMap;
use std::path::Path;

#[derive(Clone, Debug, Default)]
pub struct RegionNode {
    pub key: String,
    pub name_zh: String,
    pub name_en: String,
    pub download_name: String,
    pub group: String,
    pub parent: String,
    pub bbox: (f64, f64, f64, f64), // min_lat,min_lon,max_lat,max_lon
    pub children: Vec<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct RegionTree {
    pub nodes: Vec<RegionNode>,
    by_key: HashMap<String, usize>,
}

impl RegionTree {
    /// 从 regions.ocbf 解析区域树
    pub fn open(path: &Path) -> Result<Self, String> {
        let obf = ObfFile::open(path.to_str().ok_or("路径非法")?)?;
        let mi: &MapIndexInfo = obf.map_indexes.first().ok_or("区域文件无 mapIndex")?;
        let mut tree = RegionTree::default();
        tree.push(RegionNode {
            key: "world".into(), name_zh: "世界".into(), name_en: "World".into(),
            bbox: (-90.0f64, -180.0f64, 90.0f64, 180.0f64),
            ..Default::default()
        });
        // 规则 id → tag（name:zh 等用 name id 区分）
        for (ri, _root) in mi.roots.iter().enumerate() {
            let objects = obf.read_objects(0, ri).map_err(|e| format!("读取区域对象失败: {}", e))?;
            for obj in objects {
                let mut tags: HashMap<String, String> = HashMap::new();
                for (rid, val) in &obj.names {
                    if let Some(rule) = mi.rules.iter().find(|r| r.id == *rid) {
                        if !rule.tag.is_empty() && !val.is_empty() {
                            tags.insert(rule.tag.clone(), val.clone());
                        }
                    }
                }
                for t in obj.types.iter().chain(obj.additional_types.iter()) {
                    if let Some(rule) = mi.rules.iter().find(|r| r.id == *t) {
                        if !rule.tag.is_empty() {
                            tags.entry(rule.tag.clone()).or_insert_with(|| rule.value.clone());
                        }
                    }
                }
                let key = tags.get("key_name").cloned().unwrap_or_default().to_ascii_lowercase();
                if key.is_empty() || key == "world" { continue; }
                let download = tags.get("download_name").cloned().unwrap_or_default();
                let parent = tags.get("region_prefix").cloned().unwrap_or_default().to_ascii_lowercase();
                let group = tags.get("region_suffix").cloned().unwrap_or_default();
                let zh = ["name:zh", "name:zh-Hans", "name", "name:en"]
                    .iter().find_map(|k| tags.get(*k)).cloned().unwrap_or_else(|| key.clone());
                let en = tags.get("name:en").cloned().unwrap_or_else(|| zh.clone());
                let bbox = obj.points.iter().fold((90.0f64, 180.0f64, -90.0f64, -180.0f64),
                    |(a, b, c, d), (lat, lon)| (a.min(*lat), b.min(*lon), c.max(*lat), d.max(*lon)));
                let idx = tree.push(RegionNode {
                    key: key.clone(), name_zh: zh, name_en: en, download_name: download,
                    group: group.clone(), parent: parent.clone(), bbox, ..Default::default()
                });
                // 挂到父节点；找不到父时按洲 group 或挂 world
                let pkey = if parent.is_empty() { "world".to_string() }
                           else if tree.by_key.contains_key(&parent) { parent }
                           else if tree.by_key.contains_key(&group.to_ascii_lowercase()) { group.to_ascii_lowercase() }
                           else { "world".to_string() };
                if let Some(&pi) = tree.by_key.get(&pkey) { tree.nodes[pi].children.push(idx); }
            }
        }
        Ok(tree)
    }

    pub fn push(&mut self, node: RegionNode) -> usize {
        let idx = self.nodes.len();
        self.by_key.insert(node.key.clone(), idx);
        self.nodes.push(node);
        idx
    }

    pub fn len(&self) -> usize { self.nodes.len() }
    pub fn is_empty(&self) -> bool { self.nodes.is_empty() }

    /// P1 #9：按 key 查找节点索引
    pub fn index_of(&self, key: &str) -> Option<usize> { self.by_key.get(key).copied() }

    /// P1 #9：按索引取节点引用
    pub fn node(&self, idx: usize) -> Option<&RegionNode> { self.nodes.get(idx) }

    /// 按中文/英文/下载名搜索
    pub fn search(&self, query: &str, limit: usize) -> Vec<&RegionNode> {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() { return Vec::new(); }
        self.nodes.iter().filter(|n| {
            n.name_zh.contains(&q) || n.name_en.to_ascii_lowercase().contains(&q)
                || n.key.contains(&q) || n.download_name.to_ascii_lowercase().contains(&q)
        }).take(limit).collect()
    }

    /// 找包含指定坐标的最深地区
    pub fn deepest_at(&self, lat: f64, lon: f64) -> Option<&RegionNode> {
        let mut best: Option<&RegionNode> = None;
        for n in &self.nodes {
            let (a, b, c, d) = n.bbox;
            if lat >= a && lat <= c && lon >= b && lon <= d {
                if best.map(|m| (c - a) * (d - b) < (m.bbox.2 - m.bbox.0) * (m.bbox.3 - m.bbox.1))
                    .unwrap_or(true) { best = Some(n); }
            }
        }
        best
    }

    pub fn builtin_path() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("res/regions.ocbf")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_official_region_tree() {
        let tree = RegionTree::open(&RegionTree::builtin_path()).expect("regions.ocbf");
        assert!(tree.len() > 100, "区域节点数={}", tree.len());
        let cn = tree.search("China", 20);
        assert!(!cn.is_empty(), "应有 China 区域");
        let tj = tree.search("天津", 10);
        assert!(!tj.is_empty(), "应有天津区域");
        let at = tree.deepest_at(39.9, 116.4).expect("北京应命中区域");
        assert!(!at.key.is_empty());
    }
}
