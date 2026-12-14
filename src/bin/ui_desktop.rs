// nav-desktop 桌面形态 Slint 入口。
// CLI 入口保持在 src/main.rs，本二进制只承载 UI。
mod ui_shared;

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let ui = DesktopApp::new()?;

    // 桌面端优先渲染真实 OBF 帧（宽屏铺满），失败时回退空白帧保证可启动。
    let frame = ui_shared::desktop_map_frame().or_else(|_| ui_shared::map_frame());
    match frame {
        Ok(frame) => ui.set_map_frame(frame),
        Err(e) => ui.set_hint(format!("地图渲染失败: {}", e).into()),
    }
    let (coord, info) = ui_shared::view_status();
    ui.set_coord_text(coord.into());
    ui.set_map_info(info.into());

    let locate_handle = ui.as_weak();
    ui.on_locate_pressed(move || {
        if let Some(ui) = locate_handle.upgrade() {
            ui.set_hint(ui_shared::locate().into());
        }
    });

    let control_handle = ui.as_weak();
    ui.on_control_activated(move |text| {
        let Some(ui) = control_handle.upgrade() else { return };
        let t = text.as_str();
        if let Some(out) = ui_shared::map_action(t) {
            ui.set_hint(out.hint.clone().into());
            if out.redraw {
                let weak = ui.as_weak();
                let started = ui_shared::spawn_render(1280, 800, move |res| {
                    let Some(ui) = weak.upgrade() else { return };
                    match res {
                        Ok((w, h, rgba)) => {
                            ui.set_map_frame(ui_shared::rgba_to_image(w, h, rgba));
                            let (coord, info) = ui_shared::view_status();
                            ui.set_coord_text(coord.into());
                            ui.set_map_info(info.into());
                        }
                        Err(e) => ui.set_hint(format!("地图渲染失败: {}", e).into()),
                    }
                });
                if !started {
                    ui.set_hint(format!("{}（渲染进行中）", out.hint).into());
                }
            }
            return;
        }
        ui.set_hint(ui_shared::activate(t).into());
    });

    // 悬浮面板开关：搜索栏收起/展开、控件目录浮层显示/隐藏。
    let search_handle = ui.as_weak();
    ui.on_search_toggled(move || {
        if let Some(ui) = search_handle.upgrade() {
            let open = !ui.get_search_open();
            ui.set_search_open(open);
        }
    });
    let catalog_handle = ui.as_weak();
    ui.on_catalog_toggled(move || {
        if let Some(ui) = catalog_handle.upgrade() {
            let open = !ui.get_catalog_open();
            ui.set_catalog_open(open);
            ui.set_hint(if open { "控件目录：nav-desktop 全量文案".into() } else { "地图视图".into() });
        }
    });

    ui.run()
}
