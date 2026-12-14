// Slint UI 编译：单一聚合入口同时导出桌面端与手机端组件。
// 注意：slint-build 多次 compile() 会覆盖 SLINT_INCLUDE_GENERATED，
// 因此不能在这里分别 compile 两个文件。
fn main() {
    slint_build::compile("ui/all.slint").expect("编译 all.slint 失败");

    // 两个 Slint UI 的组件树很大（mobile.slint 近 4 万行），主线程默认 1~2 MB 栈
    // 在构造组件时递归溢出（运行期: thread 'main' has overflowed its stack，
    // 表现为双击 exe 后终端一闪而过）。MSVC 链接器用 /STACK 提高 exe 主线程栈。
    // 只针对 Windows 目标；CLI bin 共享该参数无副作用。
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rustc-link-arg=/STACK:16777216");
    }
}
