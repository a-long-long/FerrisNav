// OsmAnd Android 手机形态 Slint 入口。
// CLI 入口保持在 src/main.rs，本二进制只承载 UI。
mod ui_shared;

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let ui = MobileApp::new()?;

    // 手机端优先渲染真实 OBF 帧（接近真机主界面），失败时回退到空白帧保证可启动。
    let frame = ui_shared::mobile_map_frame().or_else(|_| ui_shared::map_frame());
    match frame {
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
        let Some(ui) = control_handle.upgrade() else { return };
        let t = text.as_str();
        if let Some(out) = ui_shared::map_action(t) {
            ui.set_hint(out.hint.clone().into());
            if out.redraw {
                let weak = ui.as_weak();
                let started = ui_shared::spawn_render(480, 640, move |res| {
                    let Some(ui) = weak.upgrade() else { return };
                    match res {
                        Ok((w, h, rgba)) => ui.set_map_frame(ui_shared::rgba_to_image(w, h, rgba)),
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

    // 页面导航：切换页面并更新标题/状态文案（动态文案经 Slint 属性写回 UI）。
    let page_handle = ui.as_weak();
    ui.on_page_selected(move |idx| {
        if let Some(ui) = page_handle.upgrade() {
            let titles = ["地图", "导航", "设置", "菜单", "弹窗", "其它"];
            let title = titles.get(idx as usize).copied().unwrap_or("地图");
            ui.set_page(idx);
            ui.set_page_title(title.into());
            ui.set_hint(format!("已打开{} · OsmAnd 4.12 控件目录", title).into());
            ui_shared::activate(title);
        }
    });

    ui.run()
}
