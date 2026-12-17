// OsmAnd Android 手机形态 Slint 入口。
// CLI 入口保持在 src/main.rs，本二进制只承载 UI。
mod ui_shared;

slint::include_modules!();

/// 后台渲染一帧 480×640 地图并回写 UI。
fn redraw_map(ui: &MobileApp) -> bool {
    let weak = ui.as_weak();
    ui_shared::spawn_render(480, 640, move |res| {
        let Some(ui) = weak.upgrade() else { return };
        match res {
            Ok((w, h, rgba)) => ui.set_map_frame(ui_shared::rgba_to_image(w, h, rgba)),
            Err(e) => ui.set_hint(format!("地图渲染失败: {}", e).into()),
        }
    })
}

fn refresh_results(ui: &MobileApp) {
    ui.set_search_results(ui_shared::results_model());
}

fn refresh_route(ui: &MobileApp) {
    ui.set_route_text(ui_shared::route_status().into());
}

/// 把一次地图动作的提示写到 hint；需要重绘时触发后台渲染。
fn apply_outcome(ui: &MobileApp, out: ui_shared::ActionOutcome) {
    ui.set_hint(out.hint.clone().into());
    refresh_route(ui);
    if out.redraw && !redraw_map(ui) {
        ui.set_hint(format!("{}（渲染进行中）", out.hint).into());
    }
}

/// P7：消费退出请求，在 UI 线程真正关闭窗口。
fn finish_exit_if_requested(ui: &MobileApp) {
    if ui_shared::take_exit_request() {
        let _ = ui.hide();
        let _ = slint::quit_event_loop();
    }
}

fn apply_panel(ui: &MobileApp, view: ui_shared::PanelView) {
    ui.set_panel_open(view.open);
    ui.set_panel_title(view.title.into());
    ui.set_panel_actions(ui_shared::string_model(view.actions));
    ui.set_panel_lines(ui_shared::string_model(view.lines));
    ui.set_panel_deletable(view.deletable);
    ui.set_panel_show_input(view.show_input);
    ui.set_panel_placeholder(view.placeholder.into());
    ui.set_panel_input(view.input.into());
    if let Some(hint) = view.hint {
        ui.set_hint(hint.into());
    }
    if view.refresh_results {
        refresh_results(ui);
    }
    refresh_route(ui);
    if view.redraw && !redraw_map(ui) {
        let hint = ui.get_hint();
        ui.set_hint(format!("{}（渲染进行中）", hint).into());
    }
    finish_exit_if_requested(ui);
}

fn main() -> Result<(), slint::PlatformError> {
    let ui = MobileApp::new()?;

    // 手机端优先渲染真实 OBF 帧（接近真机主界面），失败时回退到空白帧保证可启动。
    let frame = ui_shared::mobile_map_frame().or_else(|_| ui_shared::map_frame());
    match frame {
        Ok(frame) => ui.set_map_frame(frame),
        Err(e) => ui.set_hint(format!("地图渲染失败: {}", e).into()),
    }
    refresh_route(&ui);
    refresh_results(&ui);

    let locate_handle = ui.as_weak();
    ui.on_locate_pressed(move || {
        if let Some(ui) = locate_handle.upgrade() {
            apply_outcome(&ui, ui_shared::locate_action());
        }
    });

    let control_handle = ui.as_weak();
    ui.on_control_activated(move |text| {
        let Some(ui) = control_handle.upgrade() else { return };
        let t = text.as_str();
        if let Some(tab) = ui_shared::panel_tab_for_control(t) {
            let view = ui_shared::panel_open(tab, "");
            apply_panel(&ui, view);
            return;
        }
        if let Some(out) = ui_shared::map_action(t) {
            refresh_results(&ui);
            apply_outcome(&ui, out);
            return;
        }
        ui.set_hint(ui_shared::activate(t).into());
        finish_exit_if_requested(&ui);
    });

    // P1 管理面板：打开/切页/动作/行/删除/输入/轮询。
    let panel_close_handle = ui.as_weak();
    ui.on_panel_closed(move || {
        if let Some(ui) = panel_close_handle.upgrade() {
            apply_panel(&ui, ui_shared::panel_close());
        }
    });
    let panel_open_handle = ui.as_weak();
    ui.on_panel_opened(move |tab| {
        if let Some(ui) = panel_open_handle.upgrade() {
            apply_panel(&ui, ui_shared::panel_open(tab.as_str(), ""));
        }
    });
    let panel_tab_handle = ui.as_weak();
    ui.on_panel_tab_activated(move |idx| {
        if let Some(ui) = panel_tab_handle.upgrade() {
            apply_panel(&ui, ui_shared::panel_tab(idx.max(0) as usize));
        }
    });
    let panel_action_handle = ui.as_weak();
    ui.on_panel_action_activated(move |idx| {
        if let Some(ui) = panel_action_handle.upgrade() {
            apply_panel(&ui, ui_shared::panel_action(idx.max(0) as usize));
        }
    });
    let panel_row_handle = ui.as_weak();
    ui.on_panel_row_activated(move |idx| {
        if let Some(ui) = panel_row_handle.upgrade() {
            apply_panel(&ui, ui_shared::panel_row_activated(idx.max(0) as usize));
        }
    });
    let panel_del_handle = ui.as_weak();
    ui.on_panel_row_deleted(move |idx| {
        if let Some(ui) = panel_del_handle.upgrade() {
            apply_panel(&ui, ui_shared::panel_row_deleted(idx.max(0) as usize));
        }
    });
    let panel_input_handle = ui.as_weak();
    ui.on_panel_input_submitted(move |text| {
        if let Some(ui) = panel_input_handle.upgrade() {
            apply_panel(&ui, ui_shared::panel_input(text.as_str()));
        }
    });
    let panel_poll_handle = ui.as_weak();
    ui.on_panel_polled(move || {
        if let Some(ui) = panel_poll_handle.upgrade() {
            if let Some(view) = ui_shared::panel_poll() {
                apply_panel(&ui, view);
            }
            // P2 #9：检查瓦片/地形后台下载完成，有新数据时触发重绘
            if ui_shared::tiles_overlay::poll_download_progress() > 0 {
                redraw_map(&ui);
            }
        }
    });

    // 搜索框提交：写入历史、查询真实 POI 并刷新结果列表模型。
    let submit_handle = ui.as_weak();
    ui.on_search_submitted(move |text| {
        if let Some(ui) = submit_handle.upgrade() {
            let hint = ui_shared::submit_search(text.as_str());
            ui.set_hint(hint.into());
            refresh_results(&ui);
        }
    });
    // 生成控件目录中的选择框/滑块：提交后给出可验证反馈。
    let combo_handle = ui.as_weak();
    ui.on_combo_selected(move |value| {
        if let Some(ui) = combo_handle.upgrade() {
            ui.set_hint(format!("已选择：{}", value).into());
        }
    });
    let slider_handle = ui.as_weak();
    ui.on_slider_changed(move |value| {
        if let Some(ui) = slider_handle.upgrade() {
            ui.set_hint(format!("滑块：{:.2}", value).into());
        }
    });

    // 搜索结果列表：点条目定位到 POI，点「终点」设为路线目的地。
    let focus_handle = ui.as_weak();
    ui.on_result_focused(move |idx| {
        if let Some(ui) = focus_handle.upgrade() {
            let hint = ui_shared::focus_result(idx.max(0) as usize);
            ui.set_hint(hint.clone().into());
            if !redraw_map(&ui) {
                ui.set_hint(format!("{}（渲染进行中）", hint).into());
            }
        }
    });
    let dest_handle = ui.as_weak();
    ui.on_result_destination(move |idx| {
        if let Some(ui) = dest_handle.upgrade() {
            ui.set_hint(ui_shared::set_route_destination(idx.max(0) as usize).into());
            refresh_route(&ui);
            let _ = redraw_map(&ui);
        }
    });

    // 路线/导航闭环：出发（无路线时自动按当前终点规划）与停止。
    let route_start_handle = ui.as_weak();
    ui.on_route_started(move || {
        if let Some(ui) = route_start_handle.upgrade() {
            apply_outcome(&ui, ui_shared::route_go());
        }
    });
    let route_stop_handle = ui.as_weak();
    ui.on_route_stopped(move || {
        if let Some(ui) = route_stop_handle.upgrade() {
            ui.set_hint(ui_shared::route_stop().into());
            refresh_route(&ui);
        }
    });

    // 地图手势：拖动平移（后台重绘）、点击查坐标/最近 POI。
    let pan_handle = ui.as_weak();
    ui.on_map_panned(move |dx, dy| {
        ui_shared::map_pan(dx, dy);
        if let Some(ui) = pan_handle.upgrade() {
            let _ = redraw_map(&ui);
        }
    });
    let click_handle = ui.as_weak();
    ui.on_map_clicked(move |x, y, w, h| {
        if let Some(ui) = click_handle.upgrade() {
            let hint = ui_shared::map_click(
                x,
                y,
                w.round().max(1.0) as u32,
                h.round().max(1.0) as u32,
            );
            ui.set_hint(hint.into());
            // P2：点选后打开要素卡（右键/长按菜单语义）。
            apply_panel(&ui, ui_shared::panel_context());
        }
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
        }
    });

    // 导航轮询：每 800ms 推进 NavState，刷新 HUD 文案与地图帧。
    let nav_handle = ui.as_weak();
    ui_shared::spawn_nav_loop(move |status| {
        if let Some(ui) = nav_handle.upgrade() {
            ui.set_route_text(status.into());
            let _ = redraw_map(&ui);
        }
    });

    ui.run()
}
