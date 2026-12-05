// 主应用窗口

use eframe::egui;

#[derive(Default)]
pub struct App {
    // TODO: 应用状态
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("FerrisNav - Rust 离线导航");
            ui.label("项目已初始化，等待功能实现...");
        });
    }
}
