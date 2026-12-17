// 要素卡：对齐 OsmAnd ContextMenuLayer.java 的长按/右键要素信息
// PC 右键 / Android 长按地图时显示要素详情卡片

/// 要素卡（一次地图点击/长按的结果）
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FeatureCard {
    /// 点击坐标
    pub lat: f64,
    pub lon: f64,
    /// 主标题（最近 POI 名或坐标摘要）
    pub title: String,
    /// 距离（米）
    pub distance_m: Option<f64>,
    /// 类别（POI 类型）
    pub category: Option<String>,
    /// 完整地址（逆地理编码）
    pub address: Option<String>,
    /// 可执行动作列表（对齐 OsmAnd ContextMenu 操作）
    pub actions: Vec<String>,
}

impl FeatureCard {
    /// 无 POI 命中的纯坐标卡
    pub fn coordinate_only(lat: f64, lon: f64) -> Self {
        Self {
            lat, lon,
            title: format!("坐标 {:.5}, {:.5}", lat, lon),
            distance_m: None,
            category: None,
            address: None,
            actions: vec![
                "设为起点".into(), "设为终点".into(), "搜索附近".into(),
                "收藏".into(), "避开此处道路".into(),
            ],
        }
    }

    /// 命中 POI 的要素卡
    pub fn with_poi(lat: f64, lon: f64, name: &str, distance_m: f64, category: &str) -> Self {
        Self {
            lat, lon,
            title: name.to_string(),
            distance_m: Some(distance_m),
            category: Some(category.to_string()),
            address: None,
            actions: vec![
                format!("导航到：{}", name),
                "设为终点".into(),
                "拨打电话".into(),
                "查看详情".into(),
                "收藏".into(),
                "避开此处道路".into(),
                "共享".into(),
            ],
        }
    }

    /// 生成 UI 文本（多行卡片）
    pub fn to_ui_lines(&self) -> Vec<String> {
        let mut lines = vec![self.title.clone()];
        if let Some(d) = self.distance_m {
            lines.push(format!("距离：{:.0} m", d));
        }
        if let Some(c) = &self.category {
            lines.push(format!("类别：{}", c));
        }
        if let Some(a) = &self.address {
            lines.push(format!("地址：{}", a));
        }
        lines.push("───".into());
        for (i, action) in self.actions.iter().enumerate() {
            lines.push(format!("{}. {}", i + 1, action));
        }
        lines
    }
}

// ---------- 测试 ----------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coordinate_card_has_default_actions() {
        let card = FeatureCard::coordinate_only(39.9, 116.4);
        assert!(card.title.contains("39.9"));
        assert_eq!(card.actions.len(), 5);
        assert!(card.actions.contains(&"收藏".to_string()));
        assert!(card.actions.contains(&"避开此处道路".to_string()));
    }

    #[test]
    fn poi_card_includes_distance_and_category() {
        let card = FeatureCard::with_poi(39.9, 116.4, "外滩", 150.0, "tourism.attraction");
        assert_eq!(card.title, "外滩");
        assert_eq!(card.distance_m, Some(150.0));
        assert_eq!(card.category, Some("tourism.attraction".to_string()));
        assert!(card.actions[0].contains("外滩"));
    }

    #[test]
    fn ui_lines_are_multi_line() {
        let card = FeatureCard::with_poi(39.9, 116.4, "外滩", 150.0, "tourism.attraction");
        let lines = card.to_ui_lines();
        // 标题 + 距离 + 类别 + 分隔线 + 7 个动作 = 11 行
        assert!(lines.len() >= 8);
        assert_eq!(lines[0], "外滩");
        assert!(lines[1].contains("150"));
    }
}
