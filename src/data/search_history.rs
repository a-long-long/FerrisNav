// P2 #3 搜索历史：最近 20 条关键词环形缓冲 + 高频/收藏加权
// JSON 持久化到 ~/.navdesktop/search_history.json
// 对齐 OsmAnd SearchHistoryHelper（含权重排序）

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs;
use std::path::PathBuf;

/// 最多保留多少条历史
pub const MAX_HISTORY: usize = 20;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SearchHistory {
    /// 最新在前
    entries: VecDeque<String>,
    /// 每个关键词的权重（收藏/高频加权，对齐 OsmAnd SearchHistoryHelper）
    /// 旧 JSON 无此字段时用 default（空 VecDeque）
    #[serde(default)]
    weights: VecDeque<f64>,
}

impl SearchHistory {
    /// 旧 JSON 无 weights 字段或长度错位时补齐/截断，保证与 entries 一一对应
    fn normalize(&mut self) {
        while self.weights.len() < self.entries.len() {
            self.weights.push_back(1.0);
        }
        while self.weights.len() > self.entries.len() {
            self.weights.pop_back();
        }
    }

    /// 从磁盘加载；文件不存在/损坏时返回空历史（不报错）
    pub fn load() -> Self {
        let path = Self::path();
        match fs::read_to_string(&path) {
            Ok(text) => {
                let mut h: SearchHistory = serde_json::from_str(&text).unwrap_or_default();
                h.normalize();
                h
            }
            Err(_) => Self::default(),
        }
    }

    /// 持久化到磁盘
    pub fn save(&self) {
        if let Some(p) = Self::path().parent() {
            let _ = fs::create_dir_all(p);
        }
        if let Ok(text) = serde_json::to_string_pretty(&self) {
            let _ = fs::write(Self::path(), text);
        }
    }

    pub fn path() -> PathBuf {
        let home = std::env::var("USERPROFILE")
            .or_else(|_| std::env::var("HOME"))
            .unwrap_or_else(|_| ".".to_string());
        PathBuf::from(home).join(".navdesktop").join("search_history.json")
    }

    /// 记录一次搜索。同一关键词去重（移到最前），权重 +1（高频加权）。
    pub fn record(&mut self, query: &str) {
        self.normalize();
        let q = query.trim();
        if q.is_empty() { return; }
        // 去重：找到旧权重 + 1
        let mut weight = 1.0;
        if let Some(pos) = self.entries.iter().position(|e| e == q) {
            let old = self.weights.remove(pos).unwrap_or(1.0);
            self.entries.remove(pos);
            weight = old + 1.0;
        }
        self.entries.push_front(q.to_string());
        self.weights.push_front(weight);
        while self.entries.len() > MAX_HISTORY {
            self.entries.pop_back();
            self.weights.pop_back();
        }
        self.save();
    }

    /// 收藏加权：手动提升某关键词权重（用户标记为常用）
    pub fn boost(&mut self, query: &str) {
        self.normalize();
        if let Some(pos) = self.entries.iter().position(|e| e == query) {
            if let Some(w) = self.weights.get_mut(pos) {
                *w += 5.0; // 收藏加权比普通高频更高
            }
        }
    }

    /// 取全部历史（最新在前）
    pub fn entries(&self) -> &VecDeque<String> { &self.entries }

    /// 按权重排序（高频/收藏优先，对齐 OsmAnd 搜索历史排序）
    pub fn sorted_by_weight(&self) -> Vec<(String, f64)> {
        let mut pairs: Vec<(String, f64)> = self.entries.iter().enumerate()
            .map(|(i, e)| (e.clone(), self.weights.get(i).copied().unwrap_or(1.0)))
            .collect();
        pairs.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        pairs
    }

    /// 清空历史
    pub fn clear(&mut self) {
        self.entries.clear();
        self.weights.clear();
        self.save();
    }

    /// UI 显示行："🕘 外滩" / "🕘 上海站"
    pub fn ui_lines(&self) -> Vec<String> {
        self.entries.iter().map(|e| format!("🕘 {}", e)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_dedupes_and_caps() {
        let mut h = SearchHistory::default();
        h.record("外滩");
        h.record("上海站");
        h.record("外滩"); // 重复，应移到最前 + 权重+1
        assert_eq!(h.entries.front().unwrap(), "外滩");
        assert_eq!(h.entries.len(), 2);

        // 超过上限截断
        for i in 0..25 {
            h.record(&format!("kw{}", i));
        }
        assert_eq!(h.entries.len(), MAX_HISTORY);
        assert_eq!(h.entries.front().unwrap(), "kw24");
    }

    #[test]
    fn weight_increments_on_repeat() {
        let mut h = SearchHistory::default();
        h.record("外滩");
        h.record("外滩");
        h.record("外滩");
        let sorted = h.sorted_by_weight();
        assert_eq!(sorted.len(), 1);
        assert_eq!(sorted[0].0, "外滩");
        assert_eq!(sorted[0].1, 3.0); // 记录 3 次 = 权重 3
    }

    #[test]
    fn boost_adds_extra_weight() {
        let mut h = SearchHistory::default();
        h.record("外滩");
        h.boost("外滩");
        let sorted = h.sorted_by_weight();
        // 基础 1.0 + boost 5.0 = 6.0
        assert_eq!(sorted[0].1, 6.0);
    }

    #[test]
    fn sorted_by_weight_prioritizes_high_freq() {
        let mut h = SearchHistory::default();
        h.record("低频");
        h.record("高频");
        h.record("高频");
        h.record("高频");
        let sorted = h.sorted_by_weight();
        // 高频（权重 3）应排在低频（权重 1）之前
        assert_eq!(sorted[0].0, "高频");
        assert_eq!(sorted[1].0, "低频");
    }

    #[test]
    fn empty_and_whitespace_ignored() {
        let mut h = SearchHistory::default();
        h.record("");
        h.record("   ");
        assert!(h.entries.is_empty());
    }

    #[test]
    fn ui_lines_have_icon() {
        let mut h = SearchHistory::default();
        h.record("外滩");
        let lines = h.ui_lines();
        assert_eq!(lines.len(), 1);
        assert!(lines[0].starts_with("🕘 "));
    }

    #[test]
    fn clear_resets() {
        let mut h = SearchHistory::default();
        h.record("外滩");
        h.clear();
        assert!(h.entries.is_empty());
        assert!(h.weights.is_empty());
    }

    #[test]
    fn legacy_json_without_weights_is_backfilled() {
        // 旧版本 JSON 无 weights 字段：加载后应补齐权重，排序/加权/记录都正常
        let mut h: SearchHistory =
            serde_json::from_str(r#"{"entries":["外滩","上海站"]}"#).unwrap();
        h.normalize();
        assert_eq!(h.weights.len(), 2);
        let sorted = h.sorted_by_weight();
        assert_eq!(sorted.len(), 2);
        h.boost("外滩");
        assert_eq!(h.sorted_by_weight()[0].0, "外滩");
        assert_eq!(h.sorted_by_weight()[0].1, 6.0);
        // 记录重复关键词不应错位
        let mut h2: SearchHistory =
            serde_json::from_str(r#"{"entries":["外滩","上海站"]}"#).unwrap();
        h2.record("外滩");
        assert_eq!(h2.entries.len(), 2);
        assert_eq!(h2.weights.len(), 2);
        assert_eq!(h2.weights.front().copied(), Some(2.0));
    }
}
