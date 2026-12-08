// P2 #9 搜索历史：最近 20 条关键词环形缓冲，JSON 持久化到 ~/.navdesktop/search_history.json
// 对齐 OsmAnd SearchHistoryHelper。打开搜索页（query 为空）时展示历史，点击重新搜索。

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
}

impl SearchHistory {
    /// 从磁盘加载；文件不存在/损坏时返回空历史（不报错）
    pub fn load() -> Self {
        let path = Self::path();
        match fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    /// 持久化到磁盘
    pub fn save(&self) {
        if let Some(p) = Self::path().parent() {
            let _ = fs::create_dir_all(p);
        }
        if let Ok(text) = serde_json::to_string_pretty(&self.entries) {
            let _ = fs::write(Self::path(), text);
        }
    }

    pub fn path() -> PathBuf {
        let home = std::env::var("USERPROFILE")
            .or_else(|_| std::env::var("HOME"))
            .unwrap_or_else(|_| ".".to_string());
        PathBuf::from(home).join(".navdesktop").join("search_history.json")
    }

    /// 记录一次搜索。同一关键词去重（移到最前）。
    pub fn record(&mut self, query: &str) {
        let q = query.trim();
        if q.is_empty() { return; }
        self.entries.retain(|e| e != q);
        self.entries.push_front(q.to_string());
        while self.entries.len() > MAX_HISTORY {
            self.entries.pop_back();
        }
        self.save();
    }

    /// 取全部历史（最新在前）
    pub fn entries(&self) -> &VecDeque<String> { &self.entries }

    /// 清空历史
    pub fn clear(&mut self) {
        self.entries.clear();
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
        h.record("外滩"); // 重复，应移到最前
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
    }
}
