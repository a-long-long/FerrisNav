// Slint 迁移验证入口（独立于 egui 的 main.rs）
// 目标：验证 Slint 窗口骨架能编译 + 弹出 + 每帧地图帧喂进去

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let window = FerrisNavWindow::new()?;

    // 用离屏渲染器生成一帧地图 PNG，包成 Slint Image 喂给窗口
    let probe = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(480, 800);
    // 先不填内容（背景色在 .slint 里），只验证管线通
    window.set_map_frame(slint::Image::from_rgba8(probe));

    window.run()
}
