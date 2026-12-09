// OsmAnd Android 手机形态 Slint 入口。
// CLI 入口保持在 src/main.rs，本二进制只承载 UI。
mod ui_shared;

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let ui = MobileApp::new()?;

    match ui_shared::map_frame() {
        Ok(frame) => ui.set_map_frame(frame),
        Err(e) => ui.set_hint(format!("地图渲染失败: {}", e).into()),
    }

    let locate_handle = ui.as_weak();
    ui.on_locate_pressed(move || {
        if let Some(ui) = locate_handle.upgrade() {
            ui.set_hint(ui_shared::locate().into());
        }
    });

    let control_handle = ui.as_weak();
    ui.on_control_activated(move |text| {
        if let Some(ui) = control_handle.upgrade() {
            ui.set_hint(ui_shared::activate(text.as_str()).into());
        }
    });

    ui.run()
}
