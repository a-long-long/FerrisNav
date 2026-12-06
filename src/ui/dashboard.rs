// OsmAnd 手机版风格仪表板：下拉/菜单打开的主页卡片流，聚合常用入口与状态。
// 每张卡片对齐 OsmAnd DashboardFragment 的卡片式布局（标题 + 图标 + 数据 + 动作）。

use eframe::egui::{self, Ui};
use crate::ui::theme::Palette;

#[derive(Clone, Copy, Debug)]
pub enum DashboardCard {
    Search, Favorites, Tracks, Download, Navigation, Settings, MapStyles, Measure,
}

impl DashboardCard {
    pub fn title(self) -> &'static str {
        match self {
            DashboardCard::Search => "搜索",
            DashboardCard::Favorites => "收藏",
            DashboardCard::Tracks => "轨迹",
            DashboardCard::Download => "离线地图",
            DashboardCard::Navigation => "导航",
            DashboardCard::Settings => "设置",
            DashboardCard::MapStyles => "地图样式",
            DashboardCard::Measure => "测量",
        }
    }

    pub fn icon(self) -> crate::ui::icons::UiIcon {
        match self {
            DashboardCard::Search => crate::ui::icons::UiIcon::Search,
            DashboardCard::Favorites => crate::ui::icons::UiIcon::Favorite,
            DashboardCard::Tracks => crate::ui::icons::UiIcon::FolderTracks,
            DashboardCard::Download => crate::ui::icons::UiIcon::Download,
            DashboardCard::Navigation => crate::ui::icons::UiIcon::Navigate,
            DashboardCard::Settings => crate::ui::icons::UiIcon::Settings,
            DashboardCard::MapStyles => crate::ui::icons::UiIcon::Layers,
            DashboardCard::Measure => crate::ui::icons::UiIcon::Waypoint,
        }
    }
}

/// 渲染仪表板卡片网格；返回被点击的卡片
pub fn show(ui: &mut Ui, icons: &mut crate::ui::icons::UiIcons, pal: &Palette,
            stats: &DashboardStats) -> Option<DashboardCard> {
    let mut clicked = None;
    ui.set_width(420.0);
    ui.heading("仪表板");
    ui.label(egui::RichText::new(format!("定位 {:.5}°N {:.5}°E · z{:.1}",
        stats.lat, stats.lon, stats.zoom)).small().weak());
    ui.separator();
    ui.columns(2, |cols| {
        for (i, card) in [
            DashboardCard::Search, DashboardCard::Favorites, DashboardCard::Tracks,
            DashboardCard::Download, DashboardCard::Navigation, DashboardCard::Settings,
            DashboardCard::MapStyles, DashboardCard::Measure,
        ].iter().enumerate() {
            let col = &mut cols[i % 2];
            col.horizontal(|ui| {
                if let Some(tex) = icons.texture(ui.ctx(), card.icon(), 24, pal.accent) {
                    ui.image((tex, egui::vec2(22.0, 22.0)));
                }
                let resp = ui.add(egui::Button::new(
                    egui::RichText::new(format!("{}\n{}", card.title(), stats.subtitle(*card)))
                        .size(13.0)
                ).min_size(egui::vec2(172.0, 58.0)));
                if resp.clicked() { clicked = Some(*card); }
            });
        }
    });
    clicked
}

#[derive(Clone, Debug, Default)]
pub struct DashboardStats {
    pub lat: f64,
    pub lon: f64,
    pub zoom: f64,
    pub favorites: usize,
    pub tracks: usize,
    pub maps: usize,
}

impl DashboardStats {
    fn subtitle(&self, card: DashboardCard) -> String {
        match card {
            DashboardCard::Favorites => format!("{} 个收藏", self.favorites),
            DashboardCard::Tracks => format!("{} 段轨迹", self.tracks),
            DashboardCard::Download => format!("{} 张地图", self.maps),
            DashboardCard::Navigation => "点击规划路线".into(),
            DashboardCard::Search => "地点 / 地址 / 公交".into(),
            DashboardCard::Settings => "全局 / 配置文件".into(),
            DashboardCard::MapStyles => "26 套官方样式".into(),
            DashboardCard::Measure => "距离 / 面积".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_have_titles_and_stats() {
        let s = DashboardStats { favorites: 3, tracks: 2, maps: 1, ..Default::default() };
        assert_eq!(DashboardCard::Favorites.title(), "收藏");
        assert!(s.subtitle(DashboardCard::Favorites).contains("3"));
        assert!(s.subtitle(DashboardCard::Download).contains("1"));
        assert_ne!(DashboardCard::Search.icon(), DashboardCard::Settings.icon());
    }
}
