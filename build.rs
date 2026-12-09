// Slint UI 编译：单一聚合入口同时导出桌面端与手机端组件。
// 注意：slint-build 多次 compile() 会覆盖 SLINT_INCLUDE_GENERATED，
// 因此不能在这里分别 compile 两个文件。
fn main() {
    slint_build::compile("ui/all.slint").expect("编译 all.slint 失败");
}
