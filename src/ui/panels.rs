// 面板组件: 地图/天顶图/信息卡片/菜单设置

use crate::gps::GpsInfo;
use egui::{Color32, Pos2, Rect, Stroke};

/// GPS 信息卡片: 经纬度 / 速度 / 高度 / 卫星
pub fn info_panel(ui: &mut egui::Ui, gps: &GpsInfo, source_label: &str) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.heading("GPS 状态");
        ui.label(format!("数据源: {}", source_label));

        let fix_text = match (gps.fix_valid, gps.fix_quality) {
            (true, 1) => "✓ GPS 定位",
            (true, 2) => "✓ DGPS",
            (false, _) => "✗ 未定位",
            (_, 0) => "✗ 无效",
            _ => "? 未知",
        };
        ui.label(fix_text);

        ui.separator();

        ui.columns(2, |cols| {
            cols[0].label(format!("纬度  {:.6}°", gps.latitude));
            cols[1].label(format!("经度  {:.6}°", gps.longitude));
            cols[0].label(format!("海拔  {:.1} m", gps.altitude));
            cols[1].label(format!("速度  {:.1} km/h", gps.speed_kmh));
            cols[0].label(format!("航向  {:.1}°", gps.track_deg));
            cols[1].label(format!("时间  {}", fmt_time(&gps.time)));
            cols[0].label(format!("用星  {}", gps.satellites_used));
            cols[1].label(format!("见星  {}", gps.satellites_in_view));
            cols[0].label(format!("HDOP  {:.2}", gps.hdop));
            cols[1].label(format!("PDOP  {:.2}", gps.pdop));
        });
    });
}

fn fmt_time(t: &str) -> String {
    // HHMMSS(.ss) -> HH:MM:SS
    if t.len() >= 6 {
        format!("{}:{}:{}", &t[0..2], &t[2..4], &t[4..6])
    } else {
        t.to_string()
    }
}

/// 卫星天顶图: 极坐标, 中心=天顶, 边缘=地平线
/// 颜色: SNR>30 绿, 15~30 黄, <15 灰
pub fn skyplot_panel(ui: &mut egui::Ui, gps: &GpsInfo) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.heading("卫星天顶图");

        let size = egui::Vec2::new(220.0, 220.0);
        let (resp, painter) = ui.allocate_painter(size, egui::Sense::hover());
        let rect = resp.rect;
        let center = rect.center();
        let radius = rect.width().min(rect.height()) / 2.0 - 8.0;

        // 外圈 (地平线)
        painter.circle_stroke(center, radius, Stroke::new(1.0, Color32::GRAY));
        // 内圈 45°
        painter.circle_stroke(center, radius * 0.5, Stroke::new(0.5, Color32::DARK_GRAY));
        // 十字
        painter.line_segment(
            [
                Pos2::new(center.x - radius, center.y),
                Pos2::new(center.x + radius, center.y),
            ],
            Stroke::new(0.5, Color32::DARK_GRAY),
        );
        painter.line_segment(
            [
                Pos2::new(center.x, center.y - radius),
                Pos2::new(center.x, center.y + radius),
            ],
            Stroke::new(0.5, Color32::DARK_GRAY),
        );

        // 方位标注 N/E/S/W
        let n_anchor = Pos2::new(center.x, center.y - radius - 4.0);
        painter.text(
            n_anchor,
            egui::Align2::CENTER_BOTTOM,
            "N",
            egui::FontId::proportional(11.0),
            Color32::LIGHT_GRAY,
        );

        // 画每颗卫星
        for sat in &gps.sats {
            // 仰角 0°=边缘, 90°=中心
            let r = radius * (1.0 - sat.elevation / 90.0);
            // 方位角 0°=北(上), 90°=东(右)
            let rad = (sat.azimuth - 90.0).to_radians();
            let x = center.x + r * rad.cos();
            let y = center.y + r * rad.sin();

            let color = if sat.snr >= 30.0 {
                Color32::GREEN
            } else if sat.snr >= 15.0 {
                Color32::YELLOW
            } else {
                Color32::GRAY
            };

            painter.circle_filled(Pos2::new(x, y), 4.0, color);
            painter.text(
                Pos2::new(x + 6.0, y - 6.0),
                egui::Align2::LEFT_BOTTOM,
                format!("{}", sat.svid),
                egui::FontId::proportional(10.0),
                Color32::WHITE,
            );
        }

        // 占位 rect (保持 layout)
        ui.allocate_rect(Rect::from_center_size(center, size), egui::Sense::hover());
    });
}

/// 简易位置面板: 一个"地图"占位框, 之后接 PBF 渲染
pub fn map_panel(ui: &mut egui::Ui, gps: &GpsInfo) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.heading("地图 (待实现 PBF 渲染)");
        let (resp, painter) = ui.allocate_painter(ui.available_size(), egui::Sense::hover());
        let rect = resp.rect;
        painter.rect_filled(rect, 0.0, Color32::from_gray(30));

        if gps.fix_valid && gps.latitude != 0.0 {
            // 画一个中心点作为定位位置 (暂时不用做坐标映射)
            let c = rect.center();
            painter.circle_filled(c, 6.0, Color32::LIGHT_BLUE);
            painter.circle_stroke(c, 10.0, Stroke::new(1.5, Color32::LIGHT_BLUE));
            painter.text(
                c + egui::vec2(12.0, -12.0),
                egui::Align2::LEFT_BOTTOM,
                format!("{:.5}, {:.5}", gps.latitude, gps.longitude),
                egui::FontId::proportional(12.0),
                Color32::WHITE,
            );
        } else {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "等待 GPS 定位...",
                egui::FontId::proportional(14.0),
                Color32::LIGHT_GRAY,
            );
        }
    });
}
