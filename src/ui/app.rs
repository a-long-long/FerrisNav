// 主应用窗口
//
// 布局:
//  - 顶部菜单栏: 数据源切换 (Simulated / TCP / 断开)
//  - 左侧: 卫星天顶图 + GPS 信息卡
//  - 中央: 地图占位 (下一步接 PBF 渲染)

use crate::gps::{parse_nmea, GpsEvent, GpsInfo, GpsReader};
use eframe::egui;

pub struct App {
    gps: GpsInfo,
    reader: Option<GpsReader>,
    /// TCP 连接输入框状态
    tcp_host: String,
    tcp_port: String,
    /// 最近一行原始 NMEA, 用于调试
    last_raw: String,
}

impl Default for App {
    fn default() -> Self {
        Self {
            gps: GpsInfo::default(),
            reader: None,
            tcp_host: "127.0.0.1".into(),
            tcp_port: "10110".into(),
            last_raw: String::new(),
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // 1. 拉取后台数据源事件
        if let Some(r) = &self.reader {
            for ev in r.try_drain() {
                match ev {
                    GpsEvent::Line(line) => {
                        self.last_raw = line.clone();
                        parse_nmea(&line, &mut self.gps);
                    }
                    GpsEvent::Error(e) => {
                        self.last_raw = format!("[ERROR] {}", e);
                        self.reader = None;
                    }
                }
            }
        }

        // 2. 顶部菜单
        egui::TopBottomPanel::top("menu").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.strong("FerrisNav");
                ui.separator();

                let label = self
                    .reader
                    .as_ref()
                    .map(|r| r.label.clone())
                    .unwrap_or_else(|| "未连接".to_string());
                ui.label(format!("当前源: {}", label));

                ui.separator();

                if self.reader.is_none() {
                    if ui.button("启动模拟").clicked() {
                        self.reader = Some(crate::gps::start_simulated());
                    }
                    ui.text_edit_singleline(&mut self.tcp_host);
                    ui.text_edit_singleline(&mut self.tcp_port);
                    if ui.button("连接 TCP").clicked() {
                        let port: u16 = self.tcp_port.parse().unwrap_or(10110);
                        match crate::gps::connect_tcp(&self.tcp_host, port) {
                            Ok(r) => self.reader = Some(r),
                            Err(e) => self.last_raw = e,
                        }
                    }
                } else if ui.button("断开").clicked() {
                    self.reader = None;
                }
            });
        });

        // 3. 左侧信息栏
        egui::SidePanel::left("sidebar")
            .resizable(true)
            .default_width(260.0)
            .show(ctx, |ui| {
                crate::ui::panels::skyplot_panel(ui, &self.gps);
                let label = self
                    .reader
                    .as_ref()
                    .map(|r| r.label.clone())
                    .unwrap_or_else(|| "未连接".to_string());
                crate::ui::panels::info_panel(ui, &self.gps, &label);

                ui.separator();
                ui.collapsing("原始 NMEA (调试)", |ui| {
                    ui.monospace(&self.last_raw);
                });
            });

        // 4. 中央地图占位
        egui::CentralPanel::default().show(ctx, |ui| {
            crate::ui::panels::map_panel(ui, &self.gps);
        });

        // 5. 模拟源持续有数据时, 强制重绘
        if self.reader.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }
}
