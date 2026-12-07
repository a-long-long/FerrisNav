// Slint UI 编译：把 ui/main.slint 编译成 Rust 代码
fn main() {
    slint_build::compile("ui/main.slint").expect("编译 main.slint 失败");
}
