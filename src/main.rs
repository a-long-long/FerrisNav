// =============================================================================
// FerrisNav - Rust 离线车载导航
// 支持: PBF 地图 / NMEA GPS (蓝牙SPP+TCP) / A* 路由 / TTS 语音
// =============================================================================

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod coords;
mod gps;
mod map;
mod route;
mod ui;
mod voice;

fn main() -> eframe::Result<()> {
    env_logger::init();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1200.0, 800.0])
            .with_title("FerrisNav - Rust 离线导航"),
        ..Default::default()
    };

    eframe::run_native(
        "FerrisNav",
        options,
        Box::new(|_cc| Ok(Box::new(ui::App::default()))),
    )
}
