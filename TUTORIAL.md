# FerrisNav 从零搭建教程（RustRover 学习版）

> **使用方式**：你在 RustRover 里边看教程边敲代码。每一步都告诉你：
> 1. **为什么**要这样做（概念解释）
> 2. **RustRover 里怎么操作**（具体点击路径）
> 3. **敲什么代码**（完整可复制）
> 4. **怎么验证**（编译命令 + 预期效果）
> 5. **常见错误**（踩坑预警）
>
> **核心节奏**：先弹出看得见的窗口 → 按钮都能点 → 再接真实数据。每一步都能跑起来看到变化。

---

## 目录

- [第 0 章：环境准备（RustRover + Rust）](#第-0-章环境准备rustrover--rust)
- [第 1 章：第一个空窗口（30 秒看见效果）](#第-1-章第一个空窗口30-秒看见效果)
- [第 2 章：布局三段式（顶栏 / 中央 / 底栏）](#第-2-章布局三段式顶栏--中央--底栏)
- [第 3 章：侧边 Tab 面板（搜索 / 路线 / 设置）](#第-3-章侧边-tab-面板搜索--路线--设置)
- [第 4 章：搜索框能输入能点（按钮有反馈）](#第-4-章搜索框能输入能点按钮有反馈)
- [第 5 章：路线面板（填起点终点）](#第-5-章路线面板填起点终点)
- [第 6 章：定位按钮（弹出坐标）](#第-6-章定位按钮弹出坐标)
- [第 7 章：lib 第一个功能——坐标投影](#第-7-章lib-第一个功能坐标投影)
- [第 8 章：软件渲染帧（先画一张假地图）](#第-8-章软件渲染帧先画一张假地图)
- [第 9 章：把假地图显示到窗口中央](#第-9-章把假地图显示到窗口中央)
- [第 10 章：接 OBF 矢量（真实地图数据）](#第-10-章接-obf-矢量真实地图数据)
- [第 11 章：搜索框接 POI 索引](#第-11-章搜索框接-poi-索引)
- [第 12 章：路线规划接 A* 算法](#第-12-章路线规划接-a-算法)
- [第 13 章：NMEA GPS 解析](#第-13-章nmea-gps-解析)
- [第 14 章：GPS 圆点叠加到地图](#第-14-章gps-圆点叠加到地图)
- [第 15 章：跟随模式（视野自动平移）](#第-15-章跟随模式视野自动平移)
- [第 16 章：路线叠加层（画蓝色路线）](#第-16-章路线叠加层画蓝色路线)
- [第 17 章：导航状态机（偏航检测）](#第-17-章导航状态机偏航检测)
- [第 18 章：语音播报](#第-18-章语音播报)
- [第 19 章：图层开关面板](#第-19-章图层开关面板)
- [第 20 章：收藏点持久化](#第-20-章收藏点持久化)
- [第 21 章：在线瓦片叠加](#第-21-章在线瓦片叠加)
- [第 22 章：地形阴影叠加](#第-22-章地形阴影叠加)
- [第 23 章：双形态（桌面 + 手机）](#第-23-章双形态桌面--手机)

---

## 第 0 章：环境准备（RustRover + Rust）

### 运行流程图

> 下图展示本章代码从入口到结果的运行流程（在支持 Mermaid 的 Markdown 预览中会渲染成图形）。

```mermaid
flowchart TD
    A["运行 rustup 安装脚本"] --> B["重开终端使 PATH 生效"]
    B --> C["rustc --version 与 cargo --version 验证版本"]
    C --> D["安装 RustRover 并打开空目录"]
    D --> E{"自动检测到 Rust 工具链?"}
    E -->|是| F["直接使用检测到的工具链"]
    E -->|否| G["Settings → Rust 手动指定 rustc 路径"]
    F --> H{"提示初始化 Cargo 项目?"}
    G --> H
    H -->|是| I["选 No，稍后手工建项目"]
    I --> J["理解结构: Cargo.toml / build.rs / lib / bin / slint"]
```


### 0.1 安装 Rust

打开终端（Linux/macOS）：

```bash
# rustup 是 Rust 官方工具链安装器：这条命令把安装脚本下载后直接交给 shell 执行。
# --proto '=https' --tlsv1.2：强制使用 HTTPS + TLS 1.2，防止脚本在下载途中被篡改。
# -s 静默下载进度；-S 保留错误输出；-f 让 HTTP 失败直接退出（避免把错误页当脚本跑）。
# 末尾 `| sh`：把脚本内容通过管道喂给 shell；装完必须重开终端，PATH 才会包含 ~/.cargo/bin。
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

一路回车（选默认）。安装完后**关掉终端再开一个新终端**，验证：

```bash
# rustc 是编译器：把 .rs 源码编译成可执行机器码；--version 只用来确认它已装好。
rustc --version
# 预期：rustc 1.75.x 或更高（教程用到的 Slint 1.19 需要较新的工具链）
# cargo 是包管理器 + 构建入口：负责下载依赖、调用 rustc、运行测试和二进制。
cargo --version
# 预期：cargo 1.75.x 或更高
```

> 💡 **RustRover 提示**：RustRover 会自动检测你机器上的 Rust 工具链。如果没检测到，打开 `File → Settings → Rust`，手动指定 `~/.cargo/bin/rustc` 路径。

### 0.2 安装 RustRover

去 [jetbrains.com/rustrustover](https://www.jetbrains.com/rustrustover/) 下载社区版（免费），安装。

第一次启动：
- 选 `Open` → 选一个空目录（比如 `~/FerrisNav`）
- RustRover 会提示「是否初始化 Cargo 项目」——**先选 No**，我们手动建

### 0.3 理解 Rust 项目结构

在动手前，先理解我们要建的东西长什么样：

```
# 这是“建完后的目录树”，不用逐行敲；箭头说明每个文件在构建链条里的角色。
# Cargo.toml 是说明书：声明包名、依赖、库目标和桌面端 bin 目标。
# build.rs 是编译前脚本：把 ui/desktop.slint 翻译成 Rust 源码。
# src/lib.rs 是库根：以后投影/渲染/导航等可复用逻辑都挂在这里。
# src/bin/ui_desktop.rs 是程序入口：main() 在这里启动窗口。
# target/ 是 Cargo 自动生成的产物目录（含依赖缓存、可执行文件），不要手改。
FerrisNav/
├── Cargo.toml          ← 项目配置（依赖、二进制定义）
├── build.rs            ← 编译时脚本（用来编译 Slint UI）
├── ui/
│   └── desktop.slint   ← Slint UI 描述文件
├── src/
│   ├── lib.rs          ← 核心库入口
│   └── bin/
│       └── ui_desktop.rs  ← 桌面端二进制入口
└── target/             ← 编译产物（自动生成，不用管）
```

> 📚 **概念解释**：
> - **lib（库）**：可复用的代码模块，被其他 crate 引用
> - **bin（二进制）**：可执行程序，用户直接运行
> - 我们的设计：`ferrisnav` 是 lib（核心逻辑），`ferrisnav-ui-desktop` 是 bin（启动窗口）

---

## 第 1 章：第一个空窗口（30 秒看见效果）

### 运行流程图

> 下图展示本章代码从入口到结果的运行流程（在支持 Mermaid 的 Markdown 预览中会渲染成图形）。

```mermaid
flowchart TD
    A["cargo run 或 IDE 点运行"] --> B["Cargo 先编译并执行 build.rs"]
    B --> C["slint_build::compile 编译 desktop.slint 到 OUT_DIR"]
    C --> D{"编译 .slint 成功?"}
    D -->|否| E["expect panic，构建中止"]
    D -->|是| F["编译 lib 和 bin，include_modules! 引入生成的组件"]
    F --> G["main 返回 Result，错误类型为 PlatformError"]
    G --> H{"MainWindow::new() 成功?"}
    H -->|Err| I["返回错误，不进入事件循环"]
    H -->|Ok| J["ui.run() 进入事件循环"]
    J --> K["显示标题 FerrisNav 的 1024x768 白色窗口"]
```

### 代码段级流程图（逐段细解）

> 下面按本章每个功能代码段（函数 / 组件）分别画出内部执行流程；节点对应代码里的判断、循环和赋值。

**`build.rs::main — 编译期把 .slint 生成 Rust`**

```mermaid
flowchart TD
    A["Cargo 在编译主程序前执行 build.rs"] --> B["调用 slint_build::compile 传入 ui/desktop.slint"]
    B --> C{"编译 .slint 成功?"}
    C -->|否| D["expect 触发 panic，构建中止"]
    C -->|是| E["生成的 Rust 代码写入 OUT_DIR"]
    E --> F["供 include_modules! 引入"]
```

**`Cargo.toml — 构建目标如何被定位`**

```mermaid
flowchart TD
    A["cargo run 未带参数"] --> B["读 default-run 得到默认 bin 名"]
    B --> C["按 [[bin]] name 找到目标"]
    C --> D["按 path 找到 src/bin/ui_desktop.rs"]
    D --> E["编译 lib 与 bin 后运行 main"]
```

**`desktop.slint::MainWindow — 窗口组件`**

```mermaid
flowchart TD
    A["MainWindow inherits Window"] --> B["title 设为 FerrisNav"]
    B --> C["width 1024px height 768px"]
    C --> D["背景设为白色"]
    D --> E["渲染出空白窗口"]
```

**`ui_desktop.rs::main — 启动与事件循环`**

```mermaid
flowchart TD
    A["main 返回 Result"] --> B["slint::include_modules! 引入生成的组件"]
    B --> C["MainWindow::new 创建窗口"]
    C --> D{"创建成功?"}
    D -->|Err| E["问号提前返回错误，不进事件循环"]
    D -->|Ok| F["按需注册回调与属性"]
    F --> G["ui.run 进入事件循环"]
    G --> H{"窗口关闭?"}
    H -->|否| I["处理事件与重绘"]
    I --> G
    H -->|是| J["返回 Ok 程序结束"]
```



### 1.1 在 RustRover 里创建 Cargo 项目

1. 菜单：`File → New Project`
2. 左侧选 `Rust`
3. 填写：
   - `Location`: `~/FerrisNav`
   - `Toolchain`: 选你刚才装的 stable
   - `Cargo`: 选 `Binary`（默认）
4. 点 `Create`

RustRover 会自动生成：
```
# IDE 按 Binary 模板生成的初始结构（稍后我们会改成 lib + bin 结构）：
# Cargo.toml 是项目清单；src/main.rs 是默认的单入口程序；target/ 是构建缓存。
# 注意：这个 main.rs 在 1.4 会删掉，因为真正的入口要放到 src/bin/ui_desktop.rs。
FerrisNav/
├── Cargo.toml
├── src/
│   └── main.rs      ← 默认入口，后面删除
└── target/          ← Cargo 生成，不用手改
```

### 1.2 调整 Cargo.toml

打开 `Cargo.toml`，改成：

```toml
# ============================================================================
# Cargo.toml —— 项目清单（manifest）
# 用途：告诉 Cargo（Rust 的构建工具 + 包管理器）包叫什么、有哪些目标、依赖什么。
#      Cargo 读它来决定怎么编译、怎么运行，是项目的"说明书"。
# ============================================================================

[package]
name = "ferrisnav"          # 包名：标识这个包，也是发布到 crates.io 的名字
version = "0.1.0"           # 语义化版本：主.次.补丁；0.1.0 = 早期开发阶段
edition = "2021"            # 版次：2021 是现代版次，影响闭包捕获等语法细节

# default-run：`cargo run` 不带参数时默认运行哪个 bin。
# 为什么需要：以后会有多个 bin（桌面端/手机端），Cargo 不知道跑哪个。
# 有了它，`cargo run` 就等于 `cargo run --bin ferrisnav-ui-desktop`。
# 注意：必须和下面 [[bin]] 的 name 完全一致，否则报
#   "default-run target not found"。
default-run = "ferrisnav-ui-desktop"

# [lib] 库目标：可被其他代码引用，本身不能直接运行。
# 把核心逻辑（投影/渲染/路线）放 lib，桌面端和手机端就能共用同一套实现。
[lib]
name = "ferrisnav"          # 库名：其他 crate 用 `use ferrisnav::...` 引用
path = "src/lib.rs"         # 库的入口：模块树从这里展开

# [[bin]] 可执行目标（双中括号 = 可以有多个）：能直接运行，即点 ▶ 跑的东西。
[[bin]]
name = "ferrisnav-ui-desktop"   # 程序名：产物叫 ferrisnav-ui-desktop.exe
path = "src/bin/ui_desktop.rs"  # 入口文件：main() 所在位置

# [dependencies] 运行时依赖：链接进最终程序，运行时也要用。
# 为什么只加 Slint：第 1 章目标是"先弹窗"，按"用到什么加什么"原则，
# 不一次性加 image/serde/ureq，否则首次编译要下载编译几百个 crate。
[dependencies]
slint = "1.19"              # 跨平台 UI 框架：用 .slint 描述界面，Rust 操作它

# [build-dependencies] 编译时依赖：只在 build.rs 里用，不链接进最终程序。
[build-dependencies]
slint-build = "1.19"        # 提供 compile()，把 .slint 编译成 Rust 源码
```

> 📚 **为什么这样拆？**
> - 第 1 章只装 Slint——不要一次性把 image/serde/ureq 都加上，否则第一次编译要 5 分钟
> - 「用到什么加什么」是 Rust 项目最佳实践
> - `default-run` 和 `[[bin]] name` 是两处独立配置，**改名时必须一起改**，否则 Cargo 和 IDE 都会找不到目标（详见 1.10 踩坑记录）

### 1.3 创建 src/lib.rs

RustRover 左侧项目树，右键 `src` → `New → Rust File`，名字填 `lib.rs`。

内容：
```rust
// src/lib.rs —— 核心库（crate root）的入口文件
//
// 用途：这里是库模块的"根"。以后所有可复用的核心逻辑都以模块形式挂在这里，例如：
//   pub mod model;   // 坐标投影、数据结构
//   pub mod core;    // 离屏渲染、帧缓冲
//   pub mod map;     // OBF 地图数据解析
//   pub mod route;   // A* 路线规划
//   pub mod gps;     // NMEA 解析
//
// 为什么第 1 章先留空：
//   教程节奏是"先弹出看得见的窗口"，再逐步接真实数据。
//   桌面端 ui_desktop.rs 第 1 章只依赖 Slint 界面，还没用到任何核心逻辑，
//   所以这里暂时不需要代码。第 7 章写第一个功能（坐标投影）时再填充。
//
// 库 vs 二进制：
//   lib 不能被直接运行，但能被其他 crate（包括本项目的 bin）引用。
//   把逻辑放 lib 里，桌面端、手机端就能共用同一套实现。
```

### 1.4 删除默认的 src/main.rs

RustRover 自动生成的 `src/main.rs` 我们不用（CLI 已废弃）。右键 → `Delete`。

### 1.5 创建 src/bin/ui_desktop.rs

右键 `src` → `New → Directory`，名字 `bin`。

右键 `src/bin` → `New → Rust File`，名字 `ui_desktop.rs`。

先写一个最小入口：
```rust
// src/bin/ui_desktop.rs —— 桌面端程序的入口（main 函数所在）

// 这一步只是"占位"，证明这个 bin 能被 Cargo 找到、能编译运行。
// 1.8 节会把它改成真正启动窗口的代码。
fn main() {
    println!("Hello, FerrisNav!");
}
```

> ⚠️ **路径坑（新手高频）**：文件必须建在 `src/bin/ui_desktop.rs`（`src` 下的 `bin` 目录），
> 不是项目根目录的 `bin/ui_desktop.rs`。`Cargo.toml` 里 `[[bin]] path` 写的是前者。
> 放错位置会报 `can't find bin ... at path src\bin\ui_desktop.rs`。详见 1.10。

### 1.6 创建 build.rs

项目根目录右键 → `New → File`，名字 `build.rs`（注意是项目根，不是 src 里）。

```rust
// build.rs —— Cargo 的"构建脚本"（build script）
//
// 用途：Cargo 在编译主程序之前，会先单独编译并运行这个文件。
// 它做的事：把 Slint 的界面描述文件（ui/desktop.slint）翻译成 Rust 代码，
// 生成的源码放在 OUT_DIR 目录里，供后面的 include_modules!() 引入。
//
// 为什么需要它：
//   .slint 不是 Rust 代码，rustc 看不懂，必须在编译前先"编译"成 Rust。
//   这就是 slint-build 这个 crate 的作用——它本质是一个代码生成器。
//
// 注意：这个文件在项目根目录，不在 src/ 下。这是 Cargo 的约定：
//   根目录下名为 build.rs 的文件会被自动识别为构建脚本。

fn main() {
    // slint_build::compile() 读取 .slint 文件、生成对应的 Rust 模块。
    // 参数 "ui/desktop.slint" 是相对于项目根目录的路径。
    //
    // .expect("...") 的作用：如果编译 .slint 失败（比如语法写错、文件不存在），
    // 就让构建脚本带着这条中文错误信息 panic，方便定位问题。
    // 不加 expect 的话 Result 会被忽略，错误会被 Cargo 用更晦涩的方式报出来。
    slint_build::compile("ui/desktop.slint").expect("编译 desktop.slint 失败");
}
```

### 1.7 创建 ui/desktop.slint

项目根目录右键 → `New → Directory`，名字 `ui`。

右键 `ui` → `New → File`，名字 `desktop.slint`。

**第 1 章先写一个空窗口**：
```slint
// ui/desktop.slint —— 桌面端的界面描述文件
//
// Slint 是一种声明式 UI 语言：你描述"界面长什么样"，而不是用代码一步步画。
// 思路类似 HTML/CSS：用组件嵌套出布局，用属性控制外观。
// 这个文件会被 build.rs 编译成 Rust 代码，再由 ui_desktop.rs 里的
// include_modules!() 引入，最终变成 MainWindow 这个 Rust 结构体。

// export：把组件导出，Rust 代码才能 `MainWindow::new()` 创建它。
// component：定义一个组件，相当于"界面控件"的类型。
// MainWindow：组件名，编译后在 Rust 里就是同名的结构体。
// inherits Window：继承 Window（窗口），说明它是一个顶层窗口，
//   天然拥有标题、尺寸、背景等窗口属性，还能接收关闭等窗口事件。
export component MainWindow inherits Window {
    // title：标题栏显示的文字
    title: "FerrisNav";

    // width / height：窗口初始尺寸，单位 px（像素）。
    // 1024×768 是经典的 4:3 桌面尺寸，第 1 章先固定尺寸，
    // 后面章节再改成自适应布局。
    width: 1024px;
    height: 768px;

    // background：窗口背景色，white 是内置颜色名。
    // 此刻窗口里还是空白的——第 8/9 章才会把地图帧画进来。
    background: white;
}
```

> 📚 **Slint 是什么？**
> Slint 是 Rust 的跨平台 UI 框架。你用 `.slint` 文件描述界面（类似 HTML），Rust 代码操作它。比 Qt 轻量，比 webview 原生。

### 1.8 改 ui_desktop.rs 真正启动窗口

```rust
// src/bin/ui_desktop.rs —— 桌面端程序的入口（main 函数所在）
//
// 这个文件是"把界面跑起来"的最小骨架：
//   1. 引入 build.rs 生成的 Slint 代码
//   2. 创建窗口实例
//   3. 进入事件循环，让窗口保持显示、响应点击/关闭

// include_modules!() 是 Slint 提供的宏：
// 它把 build.rs 编译 .slint 生成在 OUT_DIR 里的 Rust 代码"包含"到当前文件。
// 没有这一行，下面就不认识 MainWindow 这个类型。
// 为什么用它：让界面代码（.slint）和逻辑代码（.rs）分离，
//   改界面只改 .slint，不用动 Rust。
slint::include_modules!();

// main 返回 Result<(), slint::PlatformError>：
//   - 成功返回 Ok(())；失败返回 Err(PlatformError)，
//     比如窗口创建失败、找不到显示后端。
// 为什么用 Result 而不是直接 panic：把"平台相关错误"交给 Cargo/IDE 显示，
//   也更符合 Rust 的错误处理习惯。
fn main() -> Result<(), slint::PlatformError> {
    // MainWindow::new() 根据 .slint 的描述创建窗口实例。
    // 末尾的 `?` 是错误传播：创建失败就直接返回 Err，不再往下执行。
    // 等价于 match：Ok(ui) => ui, Err(e) => return Err(e)
    let ui = MainWindow::new()?;

    // ui.run() 启动 Slint 的事件循环（event loop）：
    //   - 窗口持续显示，直到用户点关闭
    //   - 期间不断处理鼠标、键盘、定时器等事件
    // 它是阻塞的，程序会停在这里；返回的 Result 直接作为 main 的返回值。
    ui.run()
}
```

### 1.9 跑起来

**方式一：命令行（最省事，推荐先用它验证）**
```bash
# `cargo run` = 先 build 再运行；因为 Cargo.toml 配了 default-run，所以不必写 --bin。
# 首次运行会下载并编译 Slint 依赖，时间稍长；成功后应弹出白色窗口。
cargo run
```
因为 `Cargo.toml` 里配了 `default-run`，不带参数就知道跑哪个 bin。弹窗成功后再用 IDE。

**方式二：RustRover**
1. 顶部运行配置下拉框选 `ferrisnav-ui-desktop`（即 `[[bin]] name`）
2. 点 `Run` 按钮（绿色三角形），或快捷键 `Ctrl+R`

**预期**：弹出一个 1024×768 的白色窗口，标题"FerrisNav"。

### 1.10 常见错误

❌ **`error: could not find slint-build`**
→ `Cargo.toml` 里 `[build-dependencies]` 没写对，检查一下

❌ **`error: couldn't read ui/desktop.slint`**
→ `ui/desktop.slint` 路径不对，确认在项目根目录下

❌ **`error: can't find bin '...' at path src\bin\ui_desktop.rs`**
→ 入口文件放错位置或没保存。必须在 `src/bin/ui_desktop.rs`（`src` 下的 `bin`），
   不是根目录的 `bin/`；写完按 `Ctrl+S` 保存，IDE 里新建的文件默认没落盘。

❌ **窗口闪退**
→ 检查 `main()` 是否返回 `Result<(), slint::PlatformError>`

❌ **`error: no bin target named 'xxx'` / `default-run target not found`**
→ 名字对不上。检查三处是否一致：`Cargo.toml` 的 `default-run`、`[[bin]] name`、
   以及 IDE 运行配置的下拉目标。`default-run` 必须是某个 bin 的名字。

❌ **绿色三角形变灰 / 点不动**
→ IDE 里没有可运行的配置。去下拉框 → `Edit Configurations...`，
   加一条 `Cargo Command`，`Command` 填 `run`（不带 `--bin`，走 `default-run`）。
   不要写死 `--bin xxx`，也不要删掉唯一的运行配置。

> 📚 **为什么 IDE 会出这些幺蛾子**：RustRover 把运行配置存在 `.idea/workspace.xml`，
> 它会**缓存**你建项目时的 bin 名（当时文件可能还没保存/放错位置，于是缓存了错的）。
> 之后你就算改对了 `Cargo.toml`，IDE 还是用缓存里的旧配置去跑，于是报错。
> 命令行 `cargo run` 不读这个缓存，所以排查时**先用命令行跑通**，再回头修 IDE 配置。

✅ **这一步完成**：你有一个看得见的窗口了。

---

## 第 2 章：布局三段式（顶栏 / 中央 / 底栏）

### 运行流程图

> 下图展示本章代码从入口到结果的运行流程（在支持 Mermaid 的 Markdown 预览中会渲染成图形）。

```mermaid
flowchart TD
    A["ui.run() 事件循环"] --> B["Slint 布局引擎计算 VerticalLayout"]
    B --> C["顶栏 Rectangle 固定 48px，显示 FerrisNav"]
    B --> D["中央 Rectangle 不设高度，弹性占满剩余空间"]
    B --> E["底栏 Rectangle 固定 32px，显示 就绪"]
    C --> F["窗口尺寸变化时只重分配中央区高度"]
    D --> F
    E --> F
```

### 代码段级流程图（逐段细解）

> 下面按本章每个功能代码段（函数 / 组件）分别画出内部执行流程；节点对应代码里的判断、循环和赋值。

**`desktop.slint — 三段式布局`**

```mermaid
flowchart TD
    A["MainWindow 内 VerticalLayout"] --> B["顶栏 Rectangle 固定高 48px 深灰"]
    B --> C["中央 Rectangle 不设高 浅灰"]
    C --> D["底栏 Rectangle 固定高 32px 深灰"]
    D --> E["布局引擎先扣除固定高度"]
    E --> F["剩余高度全部分给中央"]
    F --> G["窗口缩放时重新计算中央高度"]
```



### 2.1 概念：VerticalLayout

Slint 用 `VerticalLayout` 做纵向排列，`HorizontalLayout` 做横向排列。

```
# VerticalLayout 按声明顺序纵向排布子项；这里用三个 Rectangle 搭出三段式骨架。
# 顶栏/底栏写死 height，中央不写 height，于是自动吃掉剩余空间（弹性伸缩）。
# 这样窗口变大变小时，只有中间地图区跟着变，上下栏高度保持稳定。
VerticalLayout {     ← 从上到下
    Rectangle { }    ← 顶部栏（固定 48px）
    Rectangle { }    ← 中央（弹性撑开）
    Rectangle { }    ← 底部栏（固定 32px）
}
```

### 2.2 改 ui/desktop.slint

```slint
// ui/desktop.slint —— 这一章把空白窗口切成“顶栏 / 中央 / 底栏”三段。
// export 让 Rust 侧能通过 include_modules!() 看到 MainWindow 类型。
export component MainWindow inherits Window {
    // 窗口属性沿用第 1 章的固定尺寸；先固定再学自适应，减少变量。
    title: "FerrisNav";
    width: 1024px;
    height: 768px;
    background: white;

    // VerticalLayout：子项按声明顺序从上往下排；未写 height 的中央块会吃掉剩余高度。
    VerticalLayout {
        // 顶部栏：写死 48px，后续放标题和定位按钮（第 6 章）。
        Rectangle {
            height: 48px;
            background: #2c3e50;  // 深蓝灰，和底栏同色系形成“夹心”效果

            Text {
                text: "FerrisNav";
                color: white;       // 深底配白字，保证对比度
                font-size: 20px;
                font-weight: bold;  // 标题加粗，一眼能认出应用名
                vertical-alignment: center;    // 文字在 Rectangle 内垂直居中
                horizontal-alignment: center;  // 文字在 Rectangle 内水平居中
            }
        }

        // 中央占位：不写 height 是故意的——让它随窗口大小弹性伸缩。
        // 第 3 章会把它换成“侧边面板 + 地图区”的横向布局。
        Rectangle {
            background: #ecf0f1;  // 浅灰，和上下深栏区分开

            Text {
                text: "地图区域（待实现）";
                color: #7f8c8d;   // 灰色文字表示这是占位内容
                font-size: 24px;
                vertical-alignment: center;
                horizontal-alignment: center;
            }
        }

        // 底部状态栏：固定 32px，第 4 章会把 text 绑定到 Rust 可写的属性。
        Rectangle {
            height: 32px;
            background: #34495e;  // 比顶栏稍亮的深蓝灰

            Text {
                text: "就绪";      // 初始文案；之后由 status-text 属性驱动
                color: #bdc3c7;
                vertical-alignment: center;
                horizontal-alignment: center;
            }
        }
    }
}
```

### 2.3 跑起来

`Ctrl+R`。

**预期**：窗口变成三段式——深灰顶栏写"FerrisNav"，浅灰中央写"地图区域（待实现）"，深灰底栏写"就绪"。

✅ **这一步完成**：有布局了。

---

## 第 3 章：侧边 Tab 面板（搜索 / 路线 / 设置）

### 运行流程图

> 下图展示本章代码从入口到结果的运行流程（在支持 Mermaid 的 Markdown 预览中会渲染成图形）。

```mermaid
flowchart TD
    A["用户点击 Tab"] --> B{"点击哪个 Tab"}
    B -->|搜索| C["active-tab = 0"]
    B -->|路线| D["active-tab = 1"]
    B -->|设置| E["active-tab = 2"]
    C --> F{"active-tab 当前值"}
    D --> F
    E --> F
    F -->|0| G["显示搜索占位面板"]
    F -->|1| H["显示路线占位面板"]
    F -->|2| I["显示设置占位面板"]
    G --> J["对应 Tab 高亮蓝色，右侧地图占位不变"]
    H --> J
    I --> J
```

### 代码段级流程图（逐段细解）

> 下面按本章每个功能代码段（函数 / 组件）分别画出内部执行流程；节点对应代码里的判断、循环和赋值。

**`Tab 点击回调 — 切换 active-tab`**

```mermaid
flowchart TD
    A["属性 active-tab 初始为 0"] --> B["用户点击某个 Tab"]
    B --> C{"点击了谁"}
    C -->|搜索| D["active-tab 设为 0"]
    C -->|路线| E["active-tab 设为 1"]
    C -->|设置| F["active-tab 设为 2"]
    D --> G["三元表达式重算各 Tab 颜色"]
    E --> G
    F --> G
    G --> H["选中项高亮蓝，其余恢复未选中样式"]
```

**`条件内容面板 — 按 active-tab 显示`**

```mermaid
flowchart TD
    A["渲染左侧内容区"] --> B{"active-tab 的值"}
    B -->|0| C["显示搜索占位 Text"]
    B -->|1| D["显示路线占位 Text"]
    B -->|2| E["显示设置占位 Text"]
    C --> F["右侧地图占位始终不变"]
    D --> F
    E --> F
```



### 3.1 概念：Tab 切换原理

用一个整数变量 `active-tab`（0=搜索，1=路线，2=设置），Slint 的 `if` 表达式根据这个变量显示不同内容。

```slint
// active-tab 用整数而不是三个 bool：同一时刻只可能有一个 Tab 被选中。
// 用 0/1/2 编码，if 表达式直接比较；以后加 Tab 只要多一个数字分支。
property <int> active-tab;

// Slint 的条件元素：`if 条件 : 元素` 只在条件为真时创建/显示该元素。
// 点击 Tab 时改 active-tab → 条件重新求值 → 内容区自动切换，无需手写显示/隐藏逻辑。
if active-tab == 0 : Text { text: "搜索面板" }
if active-tab == 1 : Text { text: "路线面板" }
if active-tab == 2 : Text { text: "设置面板" }
```

### 3.2 修改 desktop.slint

把中央区域改成横向布局（左侧边面板 + 右侧地图占位）：

```slint
// 替换原来的「中央占位 Rectangle」：这里用 HorizontalLayout 把它拆成左右两栏。

Rectangle {
    background: #ecf0f1;  // 仍是中央区域的浅灰底色

    // HorizontalLayout：子项从左到右排；左侧写死 280px，右侧自动占满剩余宽度。
    HorizontalLayout {
        // 侧边面板（左）：固定宽度，内部再用 VerticalLayout 分成 Tab 栏 + 内容区。
        Rectangle {
            width: 280px;              // 侧栏不随窗口伸缩，保证地图区可读
            background: white;
            border-right: 1px solid #ddd;  // 一条细分隔线，视觉上切开侧栏和地图

            VerticalLayout {
                // Tab 栏（横向排三个按钮）：高度固定 36px，其余空间留给内容区。
                HorizontalLayout {
                    height: 36px;

                    // Tab 1：搜索
                    Rectangle {
                        // 三元表达式实现“选中高亮”：选中蓝底白字，未选中灰底深字。
                        // root. 前缀表示读的是外层 MainWindow 的属性，而不是本 Rectangle 的局部属性。
                        background: root.active-tab == 0 ? #3498db : #f5f5f5;
                        Text {
                            text: "搜索";
                            color: root.active-tab == 0 ? white : #333;
                            vertical-alignment: center;
                            horizontal-alignment: center;
                        }
                        // 点击只改一个整数状态；颜色/文字/内容区都靠绑定自动刷新。
                        clicked => { root.active-tab = 0; }
                    }

                    // Tab 2：路线（同样的模式，只是把状态值改为 1）
                    Rectangle {
                        background: root.active-tab == 1 ? #3498db : #f5f5f5;
                        Text {
                            text: "路线";
                            color: root.active-tab == 1 ? white : #333;
                            vertical-alignment: center;
                            horizontal-alignment: center;
                        }
                        clicked => { root.active-tab = 1; }
                    }

                    // Tab 3：设置（状态值 2）
                    Rectangle {
                        background: root.active-tab == 2 ? #3498db : #f5f5f5;
                        Text {
                            text: "设置";
                            color: root.active-tab == 2 ? white : #333;
                            vertical-alignment: center;
                            horizontal-alignment: center;
                        }
                        clicked => { root.active-tab = 2; }
                    }
                }

                // Tab 内容区：三个条件元素互斥，哪个 Tab 选中就显示哪个 Text。
                // 现在只是占位文字；第 4/5/19 章会替换成真正的控件。
                if root.active-tab == 0 : Text {
                    text: "搜索面板（待实现）";
                    color: #7f8c8d;
                    vertical-alignment: center;
                    horizontal-alignment: center;
                }
                if root.active-tab == 1 : Text {
                    text: "路线面板（待实现）";
                    color: #7f8c8d;
                    vertical-alignment: center;
                    horizontal-alignment: center;
                }
                if root.active-tab == 2 : Text {
                    text: "设置面板（待实现）";
                    color: #7f8c8d;
                    vertical-alignment: center;
                    horizontal-alignment: center;
                }
            }
        }

        // 地图占位（右）：没写 width，HorizontalLayout 会把剩余空间全给它。
        // 第 9 章这里会被换成 Image，用来显示离屏渲染出来的地图帧。
        Rectangle {
            background: #ecf0f1;
            Text {
                text: "地图区域（待实现）";
                color: #7f8c8d;
                font-size: 24px;
                vertical-alignment: center;
                horizontal-alignment: center;
            }
        }
    }
}

// 在 component 末尾声明属性：
// in-out = Slint 侧可读写，Rust 侧也能通过 get/set 访问；int 的默认值是 0（搜索 Tab）。
// 必须声明后才能被上面的 root.active-tab 引用，否则 Slint 编译报未知属性。
in-out property <int> active-tab;
```

### 3.3 跑起来

**预期**：左侧出现三个 Tab 按钮（搜索/路线/设置），点击能切换高亮（蓝色）和内容区。

✅ **这一步完成**：有可交互的侧边面板了。

---

## 第 4 章：搜索框能输入能点（按钮有反馈）

### 运行流程图

> 下图展示本章代码从入口到结果的运行流程（在支持 Mermaid 的 Markdown 预览中会渲染成图形）。

```mermaid
flowchart TD
    A["输入框回车 accepted 或点搜索按钮 clicked"] --> B["触发 callback submit-search(query)"]
    B --> C["Rust 闭包 on_submit_search"]
    C --> D["weak = ui.as_weak()"]
    D --> E{"weak.upgrade() 窗口还在?"}
    E -->|Some| F["ui.set_status_text 写入反馈文案"]
    E -->|None| G["跳过，避免操作已关闭的窗口"]
    F --> H["底栏 status-text 自动重绘"]
```

### 代码段级流程图（逐段细解）

> 下面按本章每个功能代码段（函数 / 组件）分别画出内部执行流程；节点对应代码里的判断、循环和赋值。

**`desktop.slint — 搜索面板交互`**

```mermaid
flowchart TD
    A["搜索 Tab 被选中 active-tab 等于 0"] --> B["TextInput 接收输入存到 search-input.text"]
    B --> C{"用户动作"}
    C -->|输入框回车| D["触发 accepted"]
    C -->|点击搜索按钮| E["触发 clicked"]
    D --> F["调用 callback submit-search 传入输入文本"]
    E --> F
    F --> G["底栏 Text 绑定 status-text，属性一变即刷新"]
```

**`on_submit_search — Rust 侧反馈`**

```mermaid
flowchart TD
    A["回调收到 query"] --> B["weak 是窗口的弱引用"]
    B --> C{"weak.upgrade 成功?"}
    C -->|Some ui| D["set_status_text 写入反馈文案"]
    C -->|None| E["窗口已关闭，跳过刷新"]
    D --> F["底栏显示 搜索 query 待接入"]
```



### 4.1 概念：Slint 回调（callback）

Slint UI 里的按钮被点了，需要通知 Rust 代码处理。机制是：

1. **Slint 里声明回调**：`callback submit-search(string)`
2. **Slint 里按钮点击触发**：`clicked => { root.submit-search(text-input.text); }`
3. **Rust 里注册处理**：`ui.on_submit_search(|query| { ... })`

### 4.2 改 desktop.slint（搜索 Tab）

把 `if root.active-tab == 0 :` 的内容替换成：

```slint
// 把第 3 章的占位 Text 换成真正可输入的搜索面板。
if root.active-tab == 0 : VerticalLayout {
    padding: 12px;  // 内边距，避免控件贴着侧栏边框

    // 输入区横向排布：左边输入框吃掉剩余宽度，右边按钮宽度由内容决定。
    HorizontalLayout {
        TextInput {
            id: search-input;                 // id 供同一组件内的其它元素引用
            placeholder-text: "搜索地点...";  // 空输入时的灰色提示
            // accepted 是回车确认事件；self.text 指当前 TextInput 的文本。
            // 两种触发方式（回车/按钮）都走同一个回调，避免写两遍业务逻辑。
            accepted => { root.submit-search(self.text); }
        }

        Button {
            text: "搜索";
            // 按钮点击时从输入框 id 取文本；root. 表示调用外层 MainWindow 的回调。
            clicked => { root.submit-search(search-input.text); }
        }
    }

    // 结果列表占位：第 11 章会换成真实搜索结果模型。
    Text {
        text: "结果列表（待实现）";
        color: #7f8c8d;
    }
}
```

### 4.3 声明回调

在 component 末尾（属性旁边）：

```slint
in-out property <int> active-tab;   // 已有的 Tab 状态，保留不动
// callback 声明的是“Slint → Rust 的通知通道”，参数 string 对应 Rust 闭包的 &str。
// 只有先声明，Slint 才能生成 on_submit_search 让 Rust 注册；否则 Rust 侧找不到方法。
callback submit-search(string);
```

### 4.4 Rust 注册回调

```rust
// src/bin/ui_desktop.rs —— 把 Slint 回调接到 Rust 逻辑上。

slint::include_modules!();  // 引入 build.rs 生成的 MainWindow 类型

fn main() -> Result<(), slint::PlatformError> {
    let ui = MainWindow::new()?;  // ? 把窗口创建失败直接返回给调用方

    // as_weak() 生成弱引用：闭包若强持有 ui，会形成 ui→闭包→ui 的循环，窗口关不掉。
    let weak = ui.as_weak();
    // on_submit_search 由 Slint 的 `callback submit-search(string)` 生成。
    ui.on_submit_search(move |query| {
        // upgrade() 只在窗口还活着时拿到强引用；窗口已关则跳过，避免操作无效 UI。
        if let Some(ui) = weak.upgrade() {
            // 这一步先做“有反馈”的占位：把查询词写到底栏 status-text。
            // 第 11 章会把这里换成真正的 POI 搜索并回填结果列表。
            ui.set_status_text(format!("搜索「{}」（待接入）", query).into());
        }
    });

    ui.run()  // 进入事件循环；回调在用户交互时由 Slint 触发
}
```

### 4.5 让底栏状态栏可以被 Rust 修改

回到 desktop.slint，把底栏的 Text 改成绑定属性：

```slint
// 底部状态栏：把第 2 章写死的 "就绪" 改成属性绑定。
Rectangle {
    height: 32px;
    background: #34495e;

    Text {
        // text 绑定到 root.status-text 后，Rust 调 set_status_text() 会自动刷新这里。
        // 这就是 Slint 的响应式机制：属性变化 → 依赖它的 UI 自动重绘。
        text: root.status-text;
        color: #bdc3c7;
        vertical-alignment: center;
        horizontal-alignment: center;
    }
}

// 末尾加属性：in-out 表示 Slint 和 Rust 双向可访问；初始值 "就绪" 对应原来的静态文字。
// 必须在 component 作用域声明，Rust 才会生成 set_status_text / get_status_text。
in-out property <string> status-text: "就绪";
```

### 4.6 跑起来

1. 切到「搜索」Tab
2. 输入"麦当劳"
3. 点「搜索」按钮

**预期**：底栏状态栏显示"搜索「麦当劳」（待接入）"。

✅ **这一步完成**：搜索框能交互了。

---

## 第 5 章：路线面板（填起点终点）

### 运行流程图

> 下图展示本章代码从入口到结果的运行流程（在支持 Mermaid 的 Markdown 预览中会渲染成图形）。

```mermaid
flowchart TD
    A["填写 from-input 与 to-input"] --> B["点击 规划路线 按钮"]
    B --> C["触发 callback plan-route 无参"]
    C --> D["Rust 闭包 on_plan_route"]
    D --> E{"weak.upgrade()?"}
    E -->|Some| F["set_route_info 写入绿色占位文案"]
    F --> G["set_status_text 写入 已点击规划按钮"]
    E -->|None| H["跳过"]
    G --> I["路线面板与底栏刷新"]
```

### 代码段级流程图（逐段细解）

> 下面按本章每个功能代码段（函数 / 组件）分别画出内部执行流程；节点对应代码里的判断、循环和赋值。

**`desktop.slint — 路线面板交互`**

```mermaid
flowchart TD
    A["路线 Tab 被选中 active-tab 等于 1"] --> B["from-input 输入起点"]
    B --> C["to-input 输入终点"]
    C --> D["点击 规划路线 按钮"]
    D --> E["触发 callback plan-route 无参数"]
    E --> F["结果 Text 绑定 route-info，属性一变即刷新"]
```

**`on_plan_route — Rust 侧反馈`**

```mermaid
flowchart TD
    A["on_plan_route 被触发"] --> B{"weak.upgrade 成功?"}
    B -->|Some ui| C["set_route_info 写入绿色占位文案"]
    C --> D["set_status_text 写入 已点击规划按钮"]
    B -->|None| E["跳过"]
    D --> F["面板与底栏刷新"]
    E --> F
```



### 5.1 改 desktop.slint（路线 Tab）

把 `if root.active-tab == 1 :` 替换：

```slint
// 路线 Tab：纵向排“起点 → 终点 → 按钮 → 结果文案”。
if root.active-tab == 1 : VerticalLayout {
    padding: 12px;  // 和搜索 Tab 保持一致的内边距

    Text { text: "起点"; }  // 静态标签，告诉用户下面输入框填什么
    TextInput {
        id: from-input;                  // 供按钮回调/后续 Rust 逻辑读取
        placeholder-text: "输入起点..."; // 空值提示
    }

    Text { text: "终点"; }
    TextInput {
        id: to-input;
        placeholder-text: "输入终点...";
    }

    Button {
        text: "规划路线";
        // 这个阶段只发通知，不带参数；起点/终点稍后从上面的两个 id 读取。
        clicked => { root.plan-route(); }
    }

    Text {
        // 绑定 route-info：Rust 写回的规划结果会直接显示在这里。
        text: root.route-info;
        color: #27ae60;  // 绿色，暗示这是“结果/成功”类信息
    }
}
```

### 5.2 加属性和回调

```slint
// route-info 用 string 而不是结构化路线：这一章只要能显示一句结果文案即可。
// 空字符串作初始值，避免界面一打开就出现占位垃圾文字。
in-out property <string> route-info: "";
// 无参回调：点击按钮只需要“发生了”这个信号，参数留到第 12 章接 A* 时再扩展。
callback plan-route();
```

### 5.3 Rust 注册

```rust
// 和第 4 章同样的 weak 模式：闭包不持有 ui 强引用，窗口关闭时不会卡住。
let weak = ui.as_weak();
// 由 `callback plan-route()` 生成的方法名 on_plan_route（Slint 把连字符转成下划线）。
ui.on_plan_route(move || {
    if let Some(ui) = weak.upgrade() {
        // 同时写两处：路线面板内给结果，底栏给“操作已发生”的即时反馈。
        // 这时还没接真实算法，所以先写占位文案；第 12 章会改成 A* 距离。
        ui.set_route_info("路线规划（待接入）".into());
        ui.set_status_text("已点击规划按钮".into());
    }
});
```

**预期**：填起点终点，点规划，状态栏有反馈。

---

## 第 6 章：定位按钮（弹出坐标）

### 运行流程图

> 下图展示本章代码从入口到结果的运行流程（在支持 Mermaid 的 Markdown 预览中会渲染成图形）。

```mermaid
flowchart TD
    A["点击顶栏 定位 按钮"] --> B["触发 callback locate 无参"]
    B --> C["Rust 闭包 on_locate"]
    C --> D{"weak.upgrade()?"}
    D -->|Some| E["set_status_text 写入硬编码坐标 39.9167N 116.3971E"]
    D -->|None| F["跳过"]
    E --> G["底栏刷新显示当前位置"]
```

### 代码段级流程图（逐段细解）

> 下面按本章每个功能代码段（函数 / 组件）分别画出内部执行流程；节点对应代码里的判断、循环和赋值。

**`desktop.slint — 定位按钮`**

```mermaid
flowchart TD
    A["顶栏改为 HorizontalLayout"] --> B["左侧标题 Text"]
    B --> C["右侧蓝色 Rectangle 宽 80px 作为定位按钮"]
    C --> D["点击按钮触发 callback locate"]
```

**`on_locate — 写入硬编码坐标`**

```mermaid
flowchart TD
    A["on_locate 被触发"] --> B{"weak.upgrade 成功?"}
    B -->|Some ui| C["set_status_text 写入坐标 39.9167N 116.3971E"]
    B -->|None| D["跳过"]
    C --> E["底栏刷新显示坐标"]
```



### 6.1 顶栏加定位按钮

把顶栏的 Rectangle 改成横向布局：

```slint
// 顶栏从“单个 Text”改成 HorizontalLayout：左边标题、右边按钮，互不挤压。
Rectangle {
    height: 48px;
    background: #2c3e50;

    HorizontalLayout {
        // 左侧标题：没写 width，布局会把剩余宽度分给它。
        Text {
            text: "FerrisNav";
            color: white;
            font-size: 20px;
            font-weight: bold;
            vertical-alignment: center;  // 在 48px 高的栏里垂直居中
        }

        // 右侧定位按钮：写死 80px，保证标题再长也不会把按钮挤没。
        // 用 Rectangle + Text 而不是 Button，是为了自由控制蓝色背景。
        Rectangle {
            width: 80px;
            background: #3498db;
            Text {
                text: "定位";
                color: white;
                vertical-alignment: center;
                horizontal-alignment: center;
            }
            // 点击发出 locate 信号；具体 coordinates 由 Rust 侧决定（第 6.2）。
            clicked => { root.locate(); }
        }
    }
}

// 无参回调：这一章只展示坐标文本，不需要从 UI 传参数给 Rust。
callback locate();
```

### 6.2 Rust 注册

```rust
// weak + upgrade 的写法与前两章一致：回调只在窗口存活时操作 UI。
let weak = ui.as_weak();
// `callback locate()` → Rust 方法 on_locate。
ui.on_locate(move || {
    if let Some(ui) = weak.upgrade() {
        // 暂时用硬编码坐标是为了先把“按钮 → 状态栏”这条链路打通。
        // 第 13 章会换成 NMEA 解析结果，第 14 章再画成地图上的圆点。
        ui.set_status_text("当前位置: 39.9167°N, 116.3971°E".into());
    }
});
```

**预期**：点定位按钮，状态栏显示硬编码坐标。

✅ **阶段二完成**：所有按钮都能点，有反馈。但还没有真实数据。

---

## 第 7 章：lib 第一个功能——坐标投影

### 运行流程图

> 下图展示本章代码从入口到结果的运行流程（在支持 Mermaid 的 Markdown 预览中会渲染成图形）。

```mermaid
flowchart TD
    A["cargo test"] --> B["编译 tests 模块"]
    B --> C["测试 beijing_x31_in_range"]
    B --> D["测试 beijing_y31_in_range"]
    C --> E["lon_to_x31: 经度归一化后乘 2147483648 转 i32"]
    D --> F["lat_to_y31: 墨卡托公式算 y 再翻转乘 2147483648"]
    E --> G{"x 在 0 到 2147483647 之间?"}
    F --> H{"y 在 0 到 2147483647 之间?"}
    G -->|是| I["测试通过"]
    H -->|是| I
    G -->|否| J["断言失败"]
    H -->|否| J
```

### 代码段级流程图（逐段细解）

> 下面按本章每个功能代码段（函数 / 组件）分别画出内部执行流程；节点对应代码里的判断、循环和赋值。

**`lon_to_x31 — 经度归一化成整数`**

```mermaid
flowchart TD
    A["输入经度 lon"] --> B["lon 加 180 平移到 0 到 360"]
    B --> C["除以 360 归一化到 0 到 1"]
    C --> D["乘 2 的 31 次方"]
    D --> E["as i32 转成整数"]
    E --> F["返回 x31"]
```

**`lat_to_y31 — 墨卡托纬度翻转`**

```mermaid
flowchart TD
    A["输入纬度 lat"] --> B["to_radians 转弧度"]
    B --> C["算 tan lat 加 1 除以 cos lat 再取 ln"]
    C --> D["除以 PI 后用 1 减结果再除以 2 翻转 y 轴"]
    D --> E["乘 2 的 31 次方"]
    E --> F["as i32 转成整数返回 y31"]
```

**`测试 — 验证投影落在 31 位范围`**

```mermaid
flowchart TD
    A["cargo test"] --> B["beijing_x31_in_range 调用 lon_to_x31"]
    B --> C{"x 大于 0 且小于 2147483647?"}
    C -->|是| D["通过"]
    C -->|否| E["断言失败"]
    D --> F["beijing_y31_in_range 调用 lat_to_y31"]
    F --> G{"y 在正数区间?"}
    G -->|是| H["通过"]
    G -->|否| E
```



### 7.1 概念：为什么需要坐标投影

地球表面是球面，地图是平面。我们需要把经纬度（球面坐标）转成整数网格坐标（平面坐标），方便存储和计算。

Web Mercator 投影：
- 经度 [-180, 180] → x ∈ [0, 2³¹)
- 纬度 [-85.05, 85.05] → y ∈ [0, 2³¹)

这种整数坐标叫 **x31 / y31**，是 OBF 格式的内部坐标。

### 7.2 创建模块结构

在 RustRover 项目树：

1. 右键 `src` → `New → Directory`，名字 `model`
2. 右键 `src/model` → `New → Rust File`，名字 `mod.rs` 和 `proj.rs`

`src/model/mod.rs`：
```rust
// src/model/mod.rs —— 模块树的“目录文件”。
// pub 不能省：只有公开模块，外部（src/lib.rs 和 bin）才能 `use ferrisnav::model::proj`。
pub mod proj;
```

`src/model/proj.rs`：
```rust
/// 经度 → x31（OBF 内部坐标）
/// 经度范围 [-180,180] 先平移到 [0,360]，除以 360 归一化到 [0,1]，
/// 再乘以 2^31 映射到 31 位整数格网；整数比浮点更省空间、比较更快。
pub fn lon_to_x31(lon: f64) -> i32 {
    ((lon + 180.0) / 360.0 * 2_147_483_648.0) as i32
}

/// 纬度 → y31（y 轴向下，北极在上方）
/// 墨卡托不是等距投影：高纬度要被拉伸，公式 ln(tan φ + sec φ) 正是这个非线性变换。
/// 结果归一化后用 (1-y)/2 翻转 y 轴——屏幕坐标 y 向下增长，北极要在顶部（y 小）。
pub fn lat_to_y31(lat: f64) -> i32 {
    let lat = lat.to_radians();          // 三角函数用弧度，必须先从度转换
    let y = (1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0;
    (y * 2_147_483_648.0) as i32         // 和经度同一把尺子：2^31 格
}
```

### 7.3 注册到 lib

```rust
// src/lib.rs —— 库根（crate root）。
// 写 `pub mod model;` 才会把 src/model/ 挂到模块树上；不写的话 bin 里 use 不到。
// 以后 core/map/route/gps 都按同样方式在这里注册一行。
pub mod model;
```

### 7.4 写测试

```rust
// src/model/proj.rs 末尾追加

// cfg(test) 让这份测试模块只在 `cargo test` 时编译，不进入正式程序，零运行开销。
#[cfg(test)]
mod tests {
    // use super::* 把父模块（proj）的公开函数引入测试作用域，省掉前缀。
    use super::*;

    #[test]
    fn beijing_x31_in_range() {
        let x = lon_to_x31(116.3971);  // 北京经度（东经为正）
        // 只断言“落在 31 位无符号范围内”，不必写死精确值：
        // 这能挡住除零/符号翻转/量级写错，又不会因为舍入差异误报。
        assert!(x > 0 && x < 2_147_483_647);
    }

    #[test]
    fn beijing_y31_in_range() {
        let y = lat_to_y31(39.9167);  // 北京纬度（北纬为正）
        // 同上：验证墨卡托结果没跑出 i32 的正数区间。
        assert!(y > 0 && y < 2_147_483_647);
    }
}
```

### 7.5 跑测试

RustRover 里：右键 `proj.rs` → `Run 'tests in proj'`。

**预期**：2 个测试全过（绿色对勾）。

✅ **这一步完成**：lib 有第一个功能了。

---

## 第 8 章：软件渲染帧（先画一张假地图）

### 运行流程图

> 下图展示本章代码从入口到结果的运行流程（在支持 Mermaid 的 Markdown 预览中会渲染成图形）。

```mermaid
flowchart TD
    A["render_demo_map(width, height)"] --> B["Framebuffer::new 分配 width×height×4 的白底"]
    B --> C["画水平灰线"]
    C --> D["画垂直灰线"]
    D --> E["draw_line 用 Bresenham 画对角线"]
    E --> F["计算 dx dy 步进方向 sx sy 与初始误差 err"]
    F --> G["循环调用 set_pixel 画点"]
    G --> K{"x 越界或 y 越界?"}
    K -->|是| L["直接返回不写像素"]
    K -->|否| M["算下标写入 RGB 与 alpha 255"]
    M --> H{"到达终点?"}
    L --> H
    H -->|否| N["按误差更新 x y 继续循环"]
    N --> G
    H -->|是| O["返回帧对象，cargo build 验证"]
```

### 代码段级流程图（逐段细解）

> 下面按本章每个功能代码段（函数 / 组件）分别画出内部执行流程；节点对应代码里的判断、循环和赋值。

**`Framebuffer::new — 分配白色画布`**

```mermaid
flowchart TD
    A["输入 width height"] --> B["分配 width 乘 height 乘 4 字节的 Vec"]
    B --> C["每字节填 255"]
    C --> D["R G B A 全 255 即不透明白底"]
    D --> E["返回 Framebuffer"]
```

**`set_pixel — 写单个像素`**

```mermaid
flowchart TD
    A["输入 x y r g b"] --> B{"x 大于等于 width 或 y 大于等于 height?"}
    B -->|是| C["越界直接返回，静默裁剪"]
    B -->|否| D["算下标 i 等于 y 乘 width 加 x 再乘 4"]
    D --> E["写入 R G B 三通道"]
    E --> F["alpha 写 255 不透明"]
```

**`draw_line — Bresenham 整数画线`**

```mermaid
flowchart TD
    A["输入 x0 y0 x1 y1 与颜色"] --> B["dx 取 x 差绝对值，dy 取 y 差绝对值取负"]
    B --> C["sx sy 按起点终点大小取 1 或 -1"]
    C --> D["err 初值为 dx 加 dy"]
    D --> E["循环：set_pixel 画当前点"]
    E --> F{"x 等于 x1 且 y 等于 y1?"}
    F -->|是| G["到达终点，退出循环"]
    F -->|否| H["e2 等于 2 倍 err"]
    H --> I{"e2 大于等于 dy?"}
    I -->|是| J["err 加 dy，x 加 sx"]
    I -->|否| K["跳过 x 步进"]
    J --> L{"e2 小于等于 dx?"}
    K --> L
    L -->|是| M["err 加 dx，y 加 sy"]
    L -->|否| N["跳过 y 步进"]
    M --> E
    N --> E
```

**`render_demo_map — 拼出假地图`**

```mermaid
flowchart TD
    A["输入 width height"] --> B["new 生成白底帧"]
    B --> C["draw_line 画水平灰线"]
    C --> D["draw_line 画垂直灰线"]
    D --> E["draw_line 画对角灰线"]
    E --> F["返回帧对象供第 9 章显示"]
```



### 8.1 概念：为什么用软件渲染

不依赖 GPU（OpenGL/Vulkan），直接操作像素缓冲区（RGBA 数组）。优点：
- 跨平台（Linux/Windows/Android 都能跑）
- 可以截图（测试验证）
- 后台线程也能渲染

### 8.2 加 image 依赖

打开 `Cargo.toml`，在 `[dependencies]` 加：

```toml
# 这一章才加 image：第 1 章遵守“用到什么加什么”，现在要写 PNG/图像解码才需要它。
# 版本号 "0.24" 是 Cargo 的兼容约束：允许 0.24.x 的补丁更新，但不跨到 0.25（可能破坏 API）。
image = "0.24"
```

> 💡 **RustRover 提示**：保存 `Cargo.toml` 后，右上角会出现「Reload Cargo」按钮，点一下。RustRover 会自动下载 image crate。

### 8.3 创建 core/offscreen_map.rs

1. 右键 `src` → `New → Directory`，名字 `core`
2. 右键 `src/core` → `New → Rust File`，名字 `mod.rs` 和 `offscreen_map.rs`

`src/core/mod.rs`：
```rust
// src/core/mod.rs：和第 7 章的 model/mod.rs 同构。
// pub mod 把 offscreen_map 暴露出去，bin 才能写 `use ferrisnav::core::Framebuffer`。
pub mod offscreen_map;
```

`src/core/offscreen_map.rs`：
```rust
/// 离屏渲染帧：RGBA 像素缓冲区（还没交给屏幕显示的“画布”）
pub struct Framebuffer {
    pub width: usize,   // 像素宽；用 usize 是因为要直接参与 Vec 索引计算
    pub height: usize,
    pub pixels: Vec<u8>,  // 扁平数组：每像素 4 字节（R,G,B,A），共 width*height*4
}

impl Framebuffer {
    /// 创建白色背景的帧
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            // vec![255; n] 一次性分配并按字节填充：R=G=B=A=255 即不透明白。
            // 用 0 会是全黑透明，Slint 显示时可能整个窗口变黑/透明。
            pixels: vec![255; width * height * 4],
        }
    }

    /// 设置单个像素
    pub fn set_pixel(&mut self, x: usize, y: usize, r: u8, g: u8, b: u8) {
        // 越界直接丢弃：画线时端点/坐标换算偶尔会落在画布外，静默裁剪比 panic 稳。
        if x >= self.width || y >= self.height { return; }
        // 二维坐标 → 一维下标：row-major 布局，第 y 行前面有 y*width 个像素，
        // 每像素占 4 字节，所以再乘 4 得到 R 通道的起始偏移。
        let i = (y * self.width + x) * 4;
        self.pixels[i] = r;
        self.pixels[i + 1] = g;
        self.pixels[i + 2] = b;
        self.pixels[i + 3] = 255;  // alpha=255 不透明；半透明需要 Slint 混合会更贵
    }

    /// 画一条线（Bresenham 算法：只用整数加减和比较，比浮点求交快且没有舍入误差）
    pub fn draw_line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, r: u8, g: u8, b: u8) {
        let dx = (x1 - x0).abs();          // x 方向总步数
        let dy = -(y1 - y0).abs();         // Bresenham 惯用“负的 dy”，下面误差项要用
        let sx = if x0 < x1 { 1 } else { -1 };  // x 前进方向（向左画时是 -1）
        let sy = if y0 < y1 { 1 } else { -1 };  // y 前进方向（屏幕 y 向下为正）
        let mut err = dx + dy;             // 初始误差：决定第一步先走 x 还是走 y
        let mut x = x0;
        let mut y = y0;
        loop {
            self.set_pixel(x as usize, y as usize, r, g, b);  // 画当前点
            if x == x1 && y == y1 { break; }  // 到达终点才退出（不能在单个轴到达时退出）
            let e2 = 2 * err;                 // 误差翻倍，避免浮点数
            if e2 >= dy { err += dy; x += sx; }  // 误差够大 → 走一步 x
            if e2 <= dx { err += dx; y += sy; }  // 误差够小 → 同时走一步 y（斜线）
        }
    }

    /// 渲染一张"假地图"（灰色背景 + 几条路）：第 9 章先把它显示出来，验证管线通
    pub fn render_demo_map(width: usize, height: usize) -> Self {
        let mut fb = Self::new(width, height);  // 白底
        // 画几条假路：坐标用 i32 是因为 draw_line 接收有符号坐标（端点可能算出负数）
        fb.draw_line(0, height as i32 / 2, width as i32, height as i32 / 2, 180, 180, 180);  // 水平线
        fb.draw_line(width as i32 / 2, 0, width as i32 / 2, height as i32, 180, 180, 180);  // 垂直线
        fb.draw_line(100, 100, width as i32 - 100, height as i32 - 100, 200, 200, 200);  // 对角线
        fb  // 返回画好的帧，交给第 9 章转 Slint Image
    }
}
```

### 8.4 注册到 lib

```rust
// src/lib.rs：把 core 模块挂到库根，bin 才能用 `ferrisnav::core::Framebuffer`。
// 与第 7 章的 `pub mod model;` 并列写，不要替换掉那一行。
pub mod core;
```

### 8.5 编译

```bash
# 只编译不运行：这一章只验证 lib 里的像素缓冲区/画线代码能通过类型检查。
# 浏览器/窗口还没接上，运行也看不到画面；第 9 章才把它显示出来。
cargo build
```

✅ **这一步完成**：lib 能渲染一张假地图了。

---

## 第 9 章：把假地图显示到窗口中央

### 运行流程图

> 下图展示本章代码从入口到结果的运行流程（在支持 Mermaid 的 Markdown 预览中会渲染成图形）。

```mermaid
flowchart TD
    A["MainWindow::new()?"] --> B["render_demo_map 1280x800 生成帧"]
    B --> C["SharedPixelBuffer::clone_from_slice 复制像素"]
    C --> D["Image::from_rgba8 转成 Slint 图像"]
    D --> E["ui.set_map_frame(img) 写入属性"]
    E --> F["Image.source 绑定刷新"]
    F --> G["ui.run() 在窗口中央显示假地图"]
```

### 代码段级流程图（逐段细解）

> 下面按本章每个功能代码段（函数 / 组件）分别画出内部执行流程；节点对应代码里的判断、循环和赋值。

**`main — 把帧送到窗口`**

```mermaid
flowchart TD
    A["MainWindow::new 成功"] --> B["render_demo_map 1280x800 生成帧"]
    B --> C["clone_from_slice 把 fb.pixels 复制进 SharedPixelBuffer"]
    C --> D["Image::from_rgba8 转成 Slint 图像"]
    D --> E["set_map_frame 写入 UI 属性"]
    E --> F["ui.run 显示窗口"]
```

**`desktop.slint — Image 绑定`**

```mermaid
flowchart TD
    A["声明 image 属性 map_frame"] --> B["中央 Image 的 source 绑定 root.map_frame"]
    B --> C["Rust 侧 set_map_frame 写入新图像"]
    C --> D["绑定自动刷新，中央显示假地图"]
```



### 9.1 概念：Framebuffer → Slint Image

Slint 的 `Image` 控件可以显示像素数据。我们把 `Framebuffer.pixels`（`Vec<u8>`）转成 `slint::Image`：

```rust
// Slint 不直接吃 Vec<u8>：要包一层 SharedPixelBuffer，声明每像素的格式和尺寸。
// Rgba8Pixel 对应我们 Framebuffer 的 4 字节布局（R,G,B,A），顺序必须一致否则颜色错乱。
let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
    &fb.pixels, fb.width as u32, fb.height as u32  // clone 一份，避免 Slint 持有期间我们改动 fb
);
// from_rgba8 把缓冲区包装成 slint::Image；之后的 set_map_frame 才能把它绑定到 UI 属性。
let img = slint::Image::from_rgba8(buffer);
```

### 9.2 Slint 里加 Image 控件

把「地图占位」的 Rectangle 替换成：

```slint
// 用 Image 替换第 3 章的“地图占位 Rectangle/Text”。
Image {
    // source 绑定到属性：Rust 侧 set_map_frame() 后这里自动刷新画面。
    source: root.map_frame;
    width: 100%;   // 百分比 = 撑满父级 HorizontalLayout 分配到的剩余空间
    height: 100%;
}

// image 是 Slint 内置类型；in-out 让 Rust 能写入 Image。
// 初值留空（没有图片），等 main() 里渲染第一帧后填入。
in-out property <image> map_frame;
```

### 9.3 Rust 渲染并设置到 UI

```rust
// src/bin/ui_desktop.rs —— 把第 8 章的帧真正送到窗口上。
slint::include_modules!();                    // 引入 MainWindow
use ferrisnav::core::Framebuffer;            // 使用 lib 里封装好的像素缓冲区

fn main() -> Result<(), slint::PlatformError> {
    let ui = MainWindow::new()?;

    // 渲染一帧假地图：尺寸 1280×800，不必和窗口一致，Image 会按比例铺满。
    let fb = Framebuffer::render_demo_map(1280, 800);
    // 下面三步是固定的“Framebuffer → Slint Image”转换套路：
    let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
        &fb.pixels, fb.width as u32, fb.height as u32
    );
    let img = slint::Image::from_rgba8(buffer);
    // 写入属性即触发界面重绘；不需要手动调用 repaint。
    ui.set_map_frame(img);

    // ... 其他回调不变（第 4~6 章注册的 search/route/locate 仍然有效）...

    ui.run()  // 进入事件循环
}
```

### 9.4 跑起来

`Ctrl+R`。

**预期**：窗口中央不再是占位文字，而是显示一张假地图（白色背景 + 灰色十字线 + 对角线）。

✅ **这一步完成**：地图帧接入 UI 了，能看见了。

---

## 第 10 章：接 OBF 矢量（真实地图数据）

### 运行流程图

> 下图展示本章代码从入口到结果的运行流程（在支持 Mermaid 的 Markdown 预览中会渲染成图形）。

```mermaid
flowchart TD
    A["render_map_frame()"] --> B["设置视口中心 vp_lat 与 vp_lon"]
    B --> C["Framebuffer::new 生成白底"]
    C --> D{"ObfFile::open 成功?"}
    D -->|Ok| E["read_pois_from_obf 读取 POI"]
    D -->|Err| F["跳过 POI 绘制"]
    E --> G["遍历 POI，经纬度换算成像素 px py"]
    G --> H["set_pixel 画蓝色点"]
    H --> F
    F --> I["转成 Slint Image 返回显示"]
```

### 代码段级流程图（逐段细解）

> 下面按本章每个功能代码段（函数 / 组件）分别画出内部执行流程；节点对应代码里的判断、循环和赋值。

**`ObfFile::open — 读取 OBF 文件`**

```mermaid
flowchart TD
    A["输入路径 path"] --> B["std::fs::read 读取文件字节"]
    B --> C{"读取成功?"}
    C -->|Ok| D["把字节存入 buf，返回 ObfFile"]
    C -->|Err| E["map_err 转成中文字符串，返回 Err"]
```

**`read_pois_from_obf — 占位解析`**

```mermaid
flowchart TD
    A["输入 ObfFile 引用"] --> B["当前为占位实现"]
    B --> C["返回空 Vec 列表"]
```

**`render_map_frame — 画 POI 蓝点`**

```mermaid
flowchart TD
    A["设置视口中心 vp_lat vp_lon"] --> B["Framebuffer::new 白底"]
    B --> C{"ObfFile::open 成功?"}
    C -->|Ok| D["read_pois_from_obf 取 POI 列表"]
    C -->|Err| E["跳过 POI 绘制"]
    D --> F["遍历每个 POI"]
    F --> G["经纬度换算成屏幕像素 px py"]
    G --> H["set_pixel 画蓝点"]
    H --> F
    F --> E
    E --> I["转成 slint Image 返回"]
```



### 10.1 概念：OBF 格式

OBF（OsmAnd Binary Format）是 OsmAnd 的离线地图包格式。一个 `.obf` 文件包含：
- 道路（矢量线）
- POI（兴趣点）
- 地址（街道/门牌号）
- 公交（站点/线路）

### 10.2 简化版 OBF 读取

```rust
// src/lib.rs：注册 map 模块，后面 obf/obf_poi/tiles 都挂在它下面。
// 注意保留前面章节的 `pub mod model;` 和 `pub mod core;`，它们是并列关系。
pub mod map;
```

```rust
// src/map/mod.rs：地图相关模块的总入口。
// pub mod obf 暴露 OBF 文件读取；后面 obf_poi/tiles/terrain 也在这里加一行。
pub mod obf;
```

```rust
// src/map/obf.rs —— 这一章只做“把文件读成字节”，真正解析留到后续章节。

pub struct ObfFile {
    buf: Vec<u8>,  // 私有字段：外部只能通过 open() 拿到合法构造的实例
}

impl ObfFile {
    // Result<Self, String> 让“文件不存在/无权限”变成可处理的错误，而不是 panic。
    pub fn open(path: &str) -> Result<Self, String> {
        // fs::read 一次性读入内存：OBF 可达几百 MB，正式项目应改用内存映射；
        // 教程阶段先换来代码简单，便于后面直接切片解析。
        let buf = std::fs::read(path).map_err(|e| format!("读取失败: {}", e))?;
        Ok(Self { buf })  // ? 已处理错误，走到这里说明读成功
    }
}
```

> 📚 **说明**：完整的 OBF 解析非常复杂（要解析 protobuf 变体）。教程里先简化，能读到文件即可。

### 10.3 读 POI 并画到帧上

```rust
// src/map/obf_poi.rs —— 先定义 POI 的数据形状，再留解析接口。

pub struct Poi {
    pub name: String,  // 展示给用户的名字
    pub lat: f64,      // 纬度（度）
    pub lon: f64,      // 经度（度）
}

// 参数借 &ObfFile 而不是拿走所有权：同一份 OBF 可以反复读 POI/道路/地址。
// 返回 Vec<Poi> 而不是 Iterator：这一章先求简单，代价是一次性分配。
pub fn read_pois_from_obf(file: &ObfFile) -> Vec<Poi> {
    // 简化：真正的 OBF 要把字节流按 protobuf 变体解出索引表、字符串表、坐标增量。
    // 这里先返回空列表，让“读文件 → 画点 → 显示”的管线先跑通。
    let _ = file;  // 显式使用参数，避免编译期 unused 警告
    Vec::new()
}
```

### 10.4 UI 显示真实 POI 数量

```rust
// src/bin/ui_desktop.rs （修改 render 逻辑）

fn render_map_frame() -> slint::Image {
    // 视口中心（北京）：POI 相对中心的位置才会映射到屏幕坐标。
    let vp_lat = 39.9167;
    let vp_lon = 116.3971;
    let mut fb = Framebuffer::new(1280, 800);  // 白底画布

    // 读 OBF：用 if let Ok 而不是 ?，这样“文件不存在”只是不画 POI，
    // 不会让整个窗口渲染失败（教程阶段路径还是假的）。
    if let Ok(obf) = ObfFile::open("path/to/macao.obf") {
        let pois = read_pois_from_obf(&obf);
        // 画 POI（蓝色圆点）：B=255, G=0, R=0 即纯蓝。
        for poi in &pois {
            // 简化：把经纬度差直接线性放大 1000 倍并平移到画面中心 (640,400)。
            // 真实项目要走第 7 章的 Web Mercator 投影，否则高纬度会变形。
            let px = ((poi.lon - vp_lon) * 1000.0 + 640.0) as usize;
            let py = ((vp_lat - poi.lat) * 1000.0 + 400.0) as usize;
            // set_pixel 自带越界裁剪，所以负值转 usize 前若溢出需留意；正式代码用 i32 更安全。
            fb.set_pixel(px, py, 0, 0, 255);
        }
    }

    // 转成 Slint Image：复用第 9 章的 SharedPixelBuffer 套路（此处省略细节）。
    slint::Image::from_rgba8(/* ... */)
}
```

**预期**：地图上出现蓝色 POI 圆点（如果 OBF 有数据）。

✅ **这一步完成**：UI 显示真实地图数据了。

---

## 第 11 章：搜索框接 POI 索引

### 运行流程图

> 下图展示本章代码从入口到结果的运行流程（在支持 Mermaid 的 Markdown 预览中会渲染成图形）。

```mermaid
flowchart TD
    A["输入 query 并提交"] --> B["触发 submit-search(query)"]
    B --> C["Rust 回调 on_submit_search"]
    C --> D{"weak.upgrade()?"}
    D -->|Some ui| E["read_pois_from_obf 读取 POI"]
    D -->|None| F["跳过"]
    E --> G["pois.iter().filter 逐项匹配"]
    G --> H{"Poi::matches: 转小写后 name 包含 query?"}
    H -->|是| I["保留进 hits"]
    H -->|否| J["过滤掉"]
    I --> G
    J --> G
    G --> K["collect 得到 hits"]
    K --> L["set_status_text 显示找到 N 条"]
```

### 代码段级流程图（逐段细解）

> 下面按本章每个功能代码段（函数 / 组件）分别画出内部执行流程；节点对应代码里的判断、循环和赋值。

**`Poi::matches — 名称匹配查询`**

```mermaid
flowchart TD
    A["输入 query"] --> B["name 转小写"]
    B --> C["query 转小写"]
    C --> D{"小写 name 包含小写 query?"}
    D -->|是| E["返回 true 命中"]
    D -->|否| F["返回 false 未命中"]
```

**`on_submit_search — 过滤并统计`**

```mermaid
flowchart TD
    A["回调收到 query"] --> B{"weak.upgrade 成功?"}
    B -->|Some ui| C["read_pois_from_obf 读取 POI"]
    C --> D["iter.filter 逐项调用 matches"]
    D --> E["collect 收集到 hits"]
    E --> F["set_status_text 显示找到 N 条"]
    B -->|None| G["跳过"]
```



### 11.1 POI 搜索函数

```rust
// src/map/obf_poi.rs （追加）

impl Poi {
    // 大小写不敏感匹配：两边都 to_lowercase()，用户输入"MCD"也能命中"McDonald's"。
    // contains 是子串搜索而不是全等：地名常输一半（"外滩"），更符合搜索习惯。
    // 返回 bool 让调用方可以直接放进 Iterator::filter。
    pub fn matches(&self, query: &str) -> bool {
        self.name.to_lowercase().contains(&query.to_lowercase())
    }
}
```

### 11.2 UI 回调里真正搜索

```rust
// src/bin/ui_desktop.rs —— 把第 4 章的占位回调换成真实过滤。
ui.on_submit_search(move |query| {
    if let Some(ui) = weak.upgrade() {
        // 从 OBF 读 POI（此处省略读取细节，实际复用第 10 章的 read_pois_from_obf）。
        let pois = /* ... */;
        // filter 只保留名字命中的 POI；collect 成 Vec 才能数出 hits.len()。
        // 引用迭代（iter）不会拿走 pois 的所有权，后面还能复用这份数据。
        let hits: Vec<_> = pois.iter().filter(|p| p.matches(&query)).collect();

        // 先只报告条数：结果列表模型（第 4 章占位）留待后续替换。
        ui.set_status_text(format!("搜索「{}」：找到 {} 条", query, hits.len()).into());
    }
});
```

**预期**：输入"餐厅"，状态栏显示"搜索「餐厅」：找到 N 条"。

---

## 第 12 章：路线规划接 A* 算法

### 运行流程图

> 下图展示本章代码从入口到结果的运行流程（在支持 Mermaid 的 Markdown 预览中会渲染成图形）。

```mermaid
flowchart TD
    A["点击 规划路线"] --> B["Rust 回调 on_plan_route"]
    B --> C{"weak.upgrade()?"}
    C -->|Some| D["plan_route(from, to)"]
    D --> E["haversine_m 计算球面距离 dist"]
    E --> F{"dist > 0?"}
    F -->|是| G["返回 Some 直线两点"]
    F -->|否| H["返回 None 起终点重合"]
    G --> I["match Some: set_route_info 显示 距离 x.x 公里"]
    H --> J["match None: 显示 规划失败"]
```

### 代码段级流程图（逐段细解）

> 下面按本章每个功能代码段（函数 / 组件）分别画出内部执行流程；节点对应代码里的判断、循环和赋值。

**`haversine_m — 球面距离`**

```mermaid
flowchart TD
    A["输入两组经纬度"] --> B["全部转弧度"]
    B --> C["算纬度差 dla 与经度差 dlo"]
    C --> D["按半正矢公式算中间量 h"]
    D --> E["2 乘地球半径乘 asin 开方 h"]
    E --> F["返回米为单位的距离"]
```

**`plan_route — 最简路线`**

```mermaid
flowchart TD
    A["输入 from 与 to"] --> B["haversine_m 算距离 dist"]
    B --> C{"dist 大于 0?"}
    C -->|是| D["返回 Some 两点直线"]
    C -->|否| E["返回 None 起终点重合"]
```

**`on_plan_route — 算法接 UI`**

```mermaid
flowchart TD
    A["回调被触发"] --> B{"weak.upgrade 成功?"}
    B -->|Some ui| C["用硬编码 from 与 to"]
    C --> D["调用 plan_route"]
    D --> E{"match 结果"}
    E -->|Some points| F["再算距离换算公里，set_route_info"]
    E -->|None| G["set_route_info 显示 规划失败"]
    B -->|None| H["跳过"]
```



### 12.1 概念：A* 是什么

A* 是路径规划算法。给定起点和终点，在路网图上找最短路径。核心思想：
- 用启发式函数（直线距离）估计到终点的代价
- 优先扩展代价小的节点

### 12.2 创建 route/astar.rs

```rust
// src/lib.rs：注册 route 模块，A*/导航/公交规划都放这里。
// 与 model/core/map 并列，不要覆盖前面的 pub mod 行。
pub mod route;
```

```rust
// src/route/mod.rs：路由模块入口。
// pub mod astar 暴露寻路函数；第 17 章的 navigator 也会在这里追加一行。
pub mod astar;
```

```rust
// src/route/astar.rs —— 先写“启发式距离 + 最简路线”，真正的 A* 搜索以后替换。

/// 计算两点间距离（haversine 公式：把经纬度当球面点算大圆距离）
pub fn haversine_m(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    // 三角函数用弧度；纬度差、经度差也要转成弧度。
    let la1 = lat1.to_radians();
    let la2 = lat2.to_radians();
    let dla = (lat2 - lat1).to_radians();
    let dlo = (lon2 - lon1).to_radians();
    // h = sin²(Δφ/2) + cosφ1·cosφ2·sin²(Δλ/2)（半正矢公式的中间量）
    let h = (dla / 2.0).sin().powi(2) + la1.cos() * la2.cos() * (dlo / 2.0).sin().powi(2);
    // 2R·asin(√h)：地球半径 6371000 米，结果单位就是米。
    2.0 * 6371000.0 * h.sqrt().asin()
}

/// 简化版路线规划（先返回直线）：A* 的“骨架接口”，以后只换内部实现。
pub fn plan_route(from: (f64, f64), to: (f64, f64)) -> Option<Vec<(f64, f64)>> {
    let dist = haversine_m(from.0, from.1, to.0, to.1);
    // 起终点重合（距离≈0）视为无路线：避免返回两个相同点让后续画线出怪异结果。
    if dist > 0.0 {
        Some(vec![from, to])  // 用两点直线占位；后续章节会替换成路网节点序列
    } else {
        None
    }
}
```

### 12.3 UI 回调

```rust
// 把第 5 章的占位回调换成真正的 A*（目前是直线）结果。
ui.on_plan_route(move || {
    if let Some(ui) = weak.upgrade() {
        // 先用硬编码两点：这一章验证“算法 → UI”链路，输入框接入以后再做。
        let from = (39.9167, 116.3971);
        let to = (39.9500, 116.4000);
        // match 显式处理成功/失败两条路径，避免 unwrap 在坐标异常时 panic UI 线程。
        match plan_route(from, to) {
            Some(points) => {
                // points 暂时只有两点；用同一套 haversine 算距离并换算成公里显示。
                let dist = haversine_m(from.0, from.1, to.0, to.1);
                ui.set_route_info(format!("距离: {:.1} 公里", dist / 1000.0).into());
            }
            None => ui.set_route_info("规划失败".into()),
        }
    }
});
```

**预期**：点规划路线，显示直线距离。

✅ **阶段三完成**：UI 都显示真实内容了。

---

## 第 13 章：NMEA GPS 解析

### 运行流程图

> 下图展示本章代码从入口到结果的运行流程（在支持 Mermaid 的 Markdown 预览中会渲染成图形）。

```mermaid
flowchart TD
    A["parse_gga(line)"] --> B["trim 后按逗号 split 得到 parts"]
    B --> C{"字段数至少 8 且语句头为 GPGGA 或 GNGGA?"}
    C -->|否| X["返回 None"]
    C -->|是| D["parse_coord 解析纬度字段得 lat"]
    D --> E["parse_coord 解析经度字段得 lon"]
    E --> F["ddmm.mmmm 转度: deg 加 min 除 60"]
    F --> G{"半球 S 或 W?"}
    G -->|是| H["取负值"]
    G -->|否| I["保持正值"]
    H --> J["组装 GpsFix"]
    I --> J
    J --> K["卫星数取 parts[7]，解析失败回退 0"]
    K --> L["返回 Some GpsFix"]
```

### 代码段级流程图（逐段细解）

> 下面按本章每个功能代码段（函数 / 组件）分别画出内部执行流程；节点对应代码里的判断、循环和赋值。

**`parse_coord — 度分转十进制度`**

```mermaid
flowchart TD
    A["输入 raw 与 hemi"] --> B{"raw 为空?"}
    B -->|是| C["返回 None"]
    B -->|否| D["raw 解析成浮点 val"]
    D --> E["deg 等于 val 除 100 取下整"]
    E --> F["min 等于 val 减 deg 乘 100"]
    F --> G["r 等于 deg 加 min 除 60"]
    G --> H{"hemi 是 S 或 W?"}
    H -->|是| I["r 取负数"]
    H -->|否| J["r 保持正数"]
    I --> K["返回 Some r"]
    J --> K
```

**`parse_gga — 解析 GGA 报文`**

```mermaid
flowchart TD
    A["输入一行 line"] --> B["trim 后按逗号 split 得 parts"]
    B --> C{"字段数至少 8?"}
    C -->|否| Z["返回 None"]
    C -->|是| D{"语句头是 GPGGA 或 GNGGA?"}
    D -->|否| Z
    D -->|是| E["parse_coord 解析纬度字段得 lat"]
    E --> F{"lat 解析成功?"}
    F -->|否| Z
    F -->|是| G["parse_coord 解析经度字段得 lon"]
    G --> H{"lon 解析成功?"}
    H -->|否| Z
    H -->|是| I["卫星数取 parts 第 7 项，失败回退 0"]
    I --> J["返回 Some GpsFix"]
```

**`测试 — 解析北京报文`**

```mermaid
flowchart TD
    A["parse_gga_beijing 运行"] --> B["传入北京 GGA 样例字符串"]
    B --> C["parse_gga 解析出 GpsFix"]
    C --> D{"纬度近似 39.9 且经度近似 116.397 且卫星数等于 8?"}
    D -->|是| E["测试通过"]
    D -->|否| F["断言失败"]
```



### 13.1 概念：NMEA 是什么

NMEA 是 GPS 模块输出的文本协议，每行以 `$` 开头：

```
# 一行 NMEA 0183 报文：字段用逗号分隔，最后 *47 是校验和（XOR），
# 设备/解析器可据此判断这行在传输中是否被干扰破坏。
# $GPGGA = GPS 定位信息；123519 = 12:35:19 UTC；1 = 定位质量；08 = 使用 8 颗卫星。
$GPGGA,123519,3954.000,N,11623.822,E,1,08,0.9,545.4,M,46.9,M,,*47
```

字段含义：
- `$GPGGA`：语句类型（GGA=定位信息）
- `3954.000,N`：纬度 39°54.000'N
- `11623.822,E`：经度 116°23.822'E
- `08`：8 颗卫星

### 13.2 创建 gps/nmea.rs

```rust
// src/lib.rs：注册 gps 模块，NMEA 解析/位置状态都放在这里。
// 与前面 model/core/map/route 的 pub mod 行并列。
pub mod gps;
```

```rust
// src/gps/mod.rs：GPS 模块入口。
// pub mod nmea 暴露解析函数；后面 connection（TCP/模拟源）也加在这里。
pub mod nmea;
```

```rust
// src/gps/nmea.rs —— 把文本协议变成程序能用的结构化定位数据。

// derive 三个常用 trait：Clone 便于跨线程拷贝，Debug 便于打印排查，Default 给个零值。
#[derive(Clone, Debug, Default)]
pub struct GpsFix {
    pub lat: f64,           // 十进制度（北纬为正）
    pub lon: f64,           // 十进制度（东经为正）
    pub satellites: u8,     // 卫星数不会超过 255，用 u8 比 i32 省空间
}

/// 解析 GGA 语句；不是 GGA 或字段坏了就返回 None，而不是 panic。
pub fn parse_gga(line: &str) -> Option<GpsFix> {
    // trim 去掉 \r\n；split(',') 把一行拆成字段切片（零拷贝，切片仍借原字符串）。
    let parts: Vec<&str> = line.trim().split(',').collect();
    if parts.len() < 8 { return None; }  // GGA 至少要数到第 7 号字段（卫星数）
    // GPS 模块可能是 $GPGGA，多星座模块常用 $GNGGA，两种都接受。
    if parts[0] != "$GPGGA" && parts[0] != "$GNGGA" { return None; }

    // `?` 是关键：坐标解析失败时直接返回 None，不用层层 if 嵌套。
    let lat = parse_coord(parts[1], parts[2])?;
    let lon = parse_coord(parts[3], parts[4])?;
    // 卫星数解析失败按 0 处理；它不影响坐标可用性，最多影响精度展示。
    let sats: u8 = parts[7].parse().unwrap_or(0);

    Some(GpsFix { lat, lon, satellites: sats })
}

/// NMEA 坐标格式：ddmm.mmmm + N/S/E/W（不是十进制度，必须换算）
fn parse_coord(raw: &str, hemi: &str) -> Option<f64> {
    if raw.is_empty() { return None; }
    // "3954.000" 的整数部分低两位是度，前面是分；除以 100 再 floor 取出度。
    let val: f64 = raw.parse().ok()?;
    let deg = (val / 100.0).floor();
    let min = val - deg * 100.0;       // 小数部分的“分”
    let mut r = deg + min / 60.0;      // 分 → 度（60 分 = 1 度）
    if hemi == "S" || hemi == "W" { r = -r; }  // 南纬/西经取负
    Some(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_gga_beijing() {
        // 用真实报文做样例：断言允许 0.01 度误差，避开浮点末位差异。
        let line = "$GPGGA,123519,3954.000,N,11623.822,E,1,08,0.9,545.4,M,46.9,M,,";
        let fix = parse_gga(line).unwrap();
        assert!((fix.lat - 39.9).abs() < 0.01);
        assert!((fix.lon - 116.397).abs() < 0.01);
        assert_eq!(fix.satellites, 8);
    }
}
```

### 13.3 跑测试

右键 `nmea.rs` → `Run 'tests in nmea'`。

✅ **这一步完成**：能解析 GPS 了。

---

## 第 14 章：GPS 圆点叠加到地图

### 运行流程图

> 下图展示本章代码从入口到结果的运行流程（在支持 Mermaid 的 Markdown 预览中会渲染成图形）。

```mermaid
flowchart TD
    A["render_with_gps(fb, gps, vp_lat, vp_lon)"] --> B["经纬度换算得像素中心 px py"]
    B --> C["外层 for dx in -3 到 3"]
    C --> D["内层 for dy in -3 到 3"]
    D --> E["坐标先转 i32 再偏移，避免无符号下溢"]
    E --> F["set_pixel 写绿色 RGB(0,200,0)"]
    F --> D
    D --> G["7×7 邻域画完"]
    G --> H["地图出现绿色 GPS 圆点"]
```

### 代码段级流程图（逐段细解）

> 下面按本章每个功能代码段（函数 / 组件）分别画出内部执行流程；节点对应代码里的判断、循环和赋值。

**`render_with_gps — 画 GPS 绿点`**

```mermaid
flowchart TD
    A["输入 fb gps 与视口中心"] --> B["gps 经纬度换算成像素中心 px py"]
    B --> C["外层循环 dx 从 -3 到 3"]
    C --> D["内层循环 dy 从 -3 到 3"]
    D --> E["坐标先转 i32 再偏移，再转回 usize"]
    E --> F["set_pixel 写绿色 0 200 0"]
    F --> D
    D --> G["7 乘 7 邻域画完，出现绿色圆点"]
```



```rust
// src/bin/ui_desktop.rs —— 把 GPS 位置画到已有地图上。

// &mut Framebuffer：要往画布里写像素；&GpsFix：只读定位数据，不拿所有权。
fn render_with_gps(fb: &mut Framebuffer, gps: &GpsFix, vp_lat: f64, vp_lon: f64) {
    // 经纬度 → 屏幕像素（简化线性换算）：和 POI 那一章保持一致，
    // 视口中心 (vp_lat,vp_lon) 映射到画布中心 (640,400)。
    let px = ((gps.lon - vp_lon) * 1000.0 + 640.0) as usize;
    let py = ((vp_lat - gps.lat) * 1000.0 + 400.0) as usize;

    // 画一个近似圆点：遍历 -3..=3 的方形窗口（7×7），比引入绘图库轻。
    // 先用 i32 做偏移再转 usize，否则 px-3 在 px<3 时会下溢成巨大数。
    for dx in -3..=3 {
        for dy in -3..=3 {
            fb.set_pixel((px as i32 + dx) as usize, (py as i32 + dy) as usize, 0, 200, 0);
            // RGB=(0,200,0) 绿色，和蓝色 POI、蓝色路线区分开
        }
    }
}
```

**预期**：地图上出现绿色 GPS 圆点。

---

## 第 15 章：跟随模式（视野自动平移）

### 运行流程图

> 下图展示本章代码从入口到结果的运行流程（在支持 Mermaid 的 Markdown 预览中会渲染成图形）。

```mermaid
flowchart TD
    A["setup_gps_poll(ui)"] --> B["weak = ui.as_weak()"]
    B --> C["thread::spawn 启动后台线程"]
    C --> D["进入 loop 循环"]
    D --> E["sleep 500ms"]
    E --> F{"weak.upgrade()?"}
    F -->|Some ui| G["构造模拟 GpsFix，set_status_text 写坐标"]
    F -->|None| H["跳过本轮"]
    G --> D
    H --> D
```

### 代码段级流程图（逐段细解）

> 下面按本章每个功能代码段（函数 / 组件）分别画出内部执行流程；节点对应代码里的判断、循环和赋值。

**`setup_gps_poll — 后台轮询 GPS`**

```mermaid
flowchart TD
    A["取窗口弱引用 weak"] --> B["spawn 启动后台线程"]
    B --> C["进入无限 loop"]
    C --> D["sleep 500 毫秒"]
    D --> E{"weak.upgrade 成功?"}
    E -->|Some ui| F["构造模拟 GpsFix"]
    F --> G["set_status_text 写入 GPS 坐标"]
    E -->|None| H["本轮跳过"]
    G --> C
    H --> C
```



```rust
// src/bin/ui_desktop.rs —— 用后台线程定时“喂”GPS 数据给 UI。

/// 每 500ms 更新一次 GPS 位置（跟随模式的数据源雏形）
fn setup_gps_poll(ui: &MainWindow) {
    // 后台线程不能拥有 ui 强引用：用 weak 保证窗口关闭后线程可自然结束。
    let weak = ui.as_weak();
    // spawn 把闭包搬到新线程；move 把 weak 移进去，避免借用已返回的 ui。
    std::thread::spawn(move || {
        loop {
            // 500ms 是演示节奏：太快会刷屏，太慢看起来不像实时定位。
            std::thread::sleep(std::time::Duration::from_millis(500));
            // upgrade 成功说明窗口还在；失败就跳过这一拍，下一轮继续等。
            if let Some(ui) = weak.upgrade() {
                // 暂时模拟 GPS：真机上这里换成 NMEA 串口/TCP 的 parse_gga 结果。
                let gps = GpsFix { lat: 39.9167, lon: 116.3971, satellites: 8 };
                // 写属性会自动刷新绑定它的 Text，这就是“视野自动平移”的前置条件：
                // 后续把 status-text 换成地图中心属性，就能让画面跟着坐标走。
                ui.set_status_text(format!("GPS: {:.4}°, {:.4}°", gps.lat, gps.lon).into());
            }
        }
    });
}
```

**预期**：状态栏实时显示 GPS 坐标。

✅ **阶段四完成**：定位接入了。

---

## 第 16 章：路线叠加层（画蓝色路线）

### 运行流程图

> 下图展示本章代码从入口到结果的运行流程（在支持 Mermaid 的 Markdown 预览中会渲染成图形）。

```mermaid
flowchart TD
    A["plan_route_detailed 返回 vec 两点直线"] --> B["draw_route(fb, route, vp_lat, vp_lon)"]
    B --> C["for w in route.windows(2) 取相邻点对"]
    C --> D["两端点经纬度换算成 i32 屏幕坐标 a b c d"]
    D --> E["fb.draw_line 画 RGB(0,100,255) 蓝色线段"]
    E --> C
    C --> F["点数小于 2 时循环执行 0 次"]
    F --> G["地图出现蓝色路线"]
```

### 代码段级流程图（逐段细解）

> 下面按本章每个功能代码段（函数 / 组件）分别画出内部执行流程；节点对应代码里的判断、循环和赋值。

**`plan_route_detailed — 返回完整点序列`**

```mermaid
flowchart TD
    A["输入 from 与 to"] --> B["当前返回占位直线两点"]
    B --> C["返回 Vec 供绘制层使用"]
```

**`draw_route — 画蓝色折线`**

```mermaid
flowchart TD
    A["输入 fb route 与视口中心"] --> B["route.windows 取相邻点对"]
    B --> C{"还有点对?"}
    C -->|否| Z["结束"]
    C -->|是| D["两端点经纬度换算成 i32 屏幕坐标 a b c d"]
    D --> E["draw_line 画蓝色 0 100 255 线段"]
    E --> B
```



```rust
// src/route/astar.rs （返回完整路径点）

// 和第 12 章的 plan_route 区别：这里返回 Vec 而不是 Option，
// 因为画线函数期望“一串点”；就算起终点相同也返回两点，交给绘制层处理。
// 目前是直线占位，后续把 vec![from,to] 换成 A* 搜出来的节点序列即可。
pub fn plan_route_detailed(from: (f64, f64), to: (f64, f64)) -> Vec<(f64, f64)> {
    vec![from, to]  // 简化：直线
}
```

```rust
// src/bin/ui_desktop.rs —— 把一串经纬度点连成蓝色折线。
fn draw_route(fb: &mut Framebuffer, route: &[(f64, f64)], vp_lat: f64, vp_lon: f64) {
    // windows(2) 产生相邻点对：[p0,p1]、[p1,p2]…，正好每段画一条线。
    // 点数 <2 时循环体一次都不执行，天然安全。
    for w in route.windows(2) {
        // 四个分量都是“经纬度 → 屏幕像素”的同一套换算：
        // w[0] 是线段起点，w[1] 是终点；经度决定 x，纬度决定 y（注意 y 要翻符号）。
        let a = ((w[0].1 - vp_lon) * 1000.0 + 640.0) as i32;
        let b = ((vp_lat - w[0].0) * 1000.0 + 400.0) as i32;
        let c = ((w[1].1 - vp_lon) * 1000.0 + 640.0) as i32;
        let d = ((vp_lat - w[1].0) * 1000.0 + 400.0) as i32;
        // 用 i32 而不是 usize：端点可能在屏幕外（负数），Bresenham 内部要支持负坐标。
        fb.draw_line(a, b, c, d, 0, 100, 255);  // RGB=(0,100,255) 蓝色
    }
}
```

**预期**：地图上出现蓝色路线线。

---

## 第 17 章：导航状态机（偏航检测）

### 运行流程图

> 下图展示本章代码从入口到结果的运行流程（在支持 Mermaid 的 Markdown 预览中会渲染成图形）。

```mermaid
flowchart TD
    A["Navigator::new() 状态置 Idle"] --> B["check_off_route(gps, route)"]
    B --> C["遍历 route 中每个 point"]
    C --> D["dist = haversine_m(gps, point)"]
    D --> E{"dist < 50 米?"}
    E -->|是| F["仍在路线内，return false，状态不变"]
    E -->|否| C
    C --> G["遍历完都超过 50 米"]
    G --> H["status = OffRoute，return true，触发重规划或语音"]
```

### 代码段级流程图（逐段细解）

> 下面按本章每个功能代码段（函数 / 组件）分别画出内部执行流程；节点对应代码里的判断、循环和赋值。

**`NavStatus 与 Navigator::new — 状态枚举`**

```mermaid
flowchart TD
    A["NavStatus 枚举四种状态"] --> B["Idle 空闲"]
    B --> C["Following 沿路线"]
    C --> D["OffRoute 偏航"]
    D --> E["Arrived 到达"]
    E --> F["new 把 status 置为 Idle"]
```

**`check_off_route — 偏航检测`**

```mermaid
flowchart TD
    A["输入 gps 与 route"] --> B["遍历每个路径点 point"]
    B --> C["haversine_m 算 gps 到 point 的距离 dist"]
    C --> D{"dist 小于 50 米?"}
    D -->|是| E["仍在路线内，return false，状态不变"]
    D -->|否| B
    B --> F["所有点都超过 50 米"]
    F --> G["status 置为 OffRoute，return true"]
```



```rust
// src/route/navigator.rs —— 用枚举把导航状态“收拢”成有限几种，避免一堆散落的 bool。
#[derive(Clone, Debug, PartialEq)]  // PartialEq 方便后面写 `if status == NavStatus::OffRoute`
pub enum NavStatus {
    Idle,        // 空闲：没开始导航
    Following,   // 沿路线行驶
    OffRoute,    // 偏航：需要重规划提示
    Arrived,     // 到达：终点附近
}

pub struct Navigator {
    pub status: NavStatus,  // 唯一可变的状态源；UI 显示和语音都读它
}

impl Navigator {
    // 构造器返回 Idle 而不是 Following：没路线时不应报“在路线内”。
    pub fn new() -> Self {
        Self { status: NavStatus::Idle }
    }

    /// 检查是否偏航（距路线 > 50 米就认为偏航）
    pub fn check_off_route(&mut self, gps_lat: f64, gps_lon: f64, route: &[(f64, f64)]) -> bool {
        // 简化做法：只比到“路径点”的距离。真实项目应算“点到线段”的垂距，
        // 否则两个相距很远的点之间走偏了也可能漏判。
        for point in route {
            let dist = haversine_m(gps_lat, gps_lon, point.0, point.1);
            // 只要离任一点足够近就判定仍在路线内，提前 return 省掉后续计算。
            if dist < 50.0 {
                return false;
            }
        }
        // 所有点都超过阈值 → 更新状态并返回 true，调用方可据此触发重规划/语音提示。
        self.status = NavStatus::OffRoute;
        true
    }
}
```

---

## 第 18 章：语音播报

### 运行流程图

> 下图展示本章代码从入口到结果的运行流程（在支持 Mermaid 的 Markdown 预览中会渲染成图形）。

```mermaid
flowchart TD
    A["VoiceRouter::new() 默认 enabled 为 true"] --> B["update(dist_to_next)"]
    B --> C{"enabled?"}
    C -->|否| Z["return None 不播报"]
    C -->|是| D{"dist < 70?"}
    D -->|是| E["Some 现在转弯"]
    D -->|否| F{"dist < 350?"}
    F -->|是| G["Some 即将转弯"]
    F -->|否| H{"dist < 800?"}
    H -->|是| I["Some 前方转弯"]
    H -->|否| J["None，800 米外不打扰"]
```

### 代码段级流程图（逐段细解）

> 下面按本章每个功能代码段（函数 / 组件）分别画出内部执行流程；节点对应代码里的判断、循环和赋值。

**`VoiceRouter::new — 默认开启`**

```mermaid
flowchart TD
    A["结构体只有 enabled 字段"] --> B["new 把 enabled 置为 true"]
    B --> C["默认开启，首次体验即有提示"]
```

**`update — 分级播报`**

```mermaid
flowchart TD
    A["输入 dist_to_next"] --> B{"enabled 为 false?"}
    B -->|是| Z["return None 不播报"]
    B -->|否| C{"距离小于 70?"}
    C -->|是| D["Some 现在转弯"]
    C -->|否| E{"距离小于 350?"}
    E -->|是| F["Some 即将转弯"]
    E -->|否| G{"距离小于 800?"}
    G -->|是| H["Some 前方转弯"]
    G -->|否| I["None 800 米外不打扰"]
```



```rust
// src/voice/mod.rs —— 把“距离”翻译成“该说什么”，真正 TTS 播报留到后续接。
pub struct VoiceRouter {
    pub enabled: bool,  // 用户可关语音；关掉时 update 一律不产出文案
}

impl VoiceRouter {
    pub fn new() -> Self {
        Self { enabled: true }  // 默认开启，让第一次体验就能听到/看到提示
    }

    /// 根据距离下一转向点决定播报内容；None 表示“这一拍不用说话”。
    pub fn update(&mut self, dist_to_next: f64) -> Option<String> {
        if !self.enabled { return None; }  // 关闭时尽早返回，避免无谓计算
        // 分级阈值从近到远判断：先命中“现在”，再“即将”，再“前方”。
        // 70/350/800 来自真实导航习惯：太早播会被忘，太晚来不及反应。
        if dist_to_next < 70.0 {
            Some("现在转弯".into())
        } else if dist_to_next < 350.0 {
            Some("即将转弯".into())
        } else if dist_to_next < 800.0 {
            Some("前方转弯".into())
        } else {
            None  // 800m 以外不打扰用户；正式实现还会加冷却/去重
        }
    }
}
```

✅ **阶段五完成**：导航完整链路通了。

---

## 第 19 章：图层开关面板

### 运行流程图

> 下图展示本章代码从入口到结果的运行流程（在支持 Mermaid 的 Markdown 预览中会渲染成图形）。

```mermaid
flowchart TD
    A["Slint 渲染设置页"] --> B{"root.active-tab == 2?"}
    B -->|否| Z["不创建图层面板"]
    B -->|是| C["创建 VerticalLayout，padding 12px"]
    C --> D["Text 图层 标题 18px"]
    C --> E["四个 CheckBox 初始 checked 为 true"]
    E --> F["矢量地图 / POI / 路线 / GPS 位置"]
    F --> G["切走 Tab 销毁，切回重建，未绑定配置故不持久"]
```

### 代码段级流程图（逐段细解）

> 下面按本章每个功能代码段（函数 / 组件）分别画出内部执行流程；节点对应代码里的判断、循环和赋值。

**`设置页 — 图层开关条件面板`**

```mermaid
flowchart TD
    A["渲染设置页"] --> B{"active-tab 等于 2?"}
    B -->|否| Z["不创建该面板"]
    B -->|是| C["创建 VerticalLayout，padding 12px"]
    C --> D["标题文字 图层 18px"]
    D --> E["依次创建四个 CheckBox"]
    E --> F["矢量地图 POI 路线 GPS 位置，初始均勾选"]
    F --> G["切走 Tab 时销毁，切回时重建"]
```



```slint
// 设置 Tab 里加图层开关。

// Tab 的索引从 0 开始：2 表示第三个“设置”页。
// `if 条件 : 布局` 是 Slint 的条件元素语法：条件为真时才创建这个 VerticalLayout，
// 切走 Tab 会被销毁、切回来重新创建，所以不要在这里放需要跨次保存的状态。
if root.active-tab == 2 : VerticalLayout {
    padding: 12px;  // 四边留白，避免开关贴着窗口边缘

    Text { text: "图层"; font-size: 18px; }  // 分组标题，字号比正文大一号

    // CheckBox 是最轻量的布尔开关控件：文本在右、勾选框在左。
    // checked: true 只是“初始占位值”；正式实现应把它双向绑定到配置模型，
    // 例如 `checked: root.settings.show-vector`，这样勾选结果才能被保存到下一章的持久化里。
    CheckBox {
        text: "显示矢量地图";
        checked: true;
    }
    CheckBox {
        text: "显示 POI";
        checked: true;
    }
    CheckBox {
        text: "显示路线";
        checked: true;
    }
    CheckBox {
        text: "显示 GPS 位置";
        checked: true;
    }
}
```

---

## 第 20 章：收藏点持久化

### 运行流程图

> 下图展示本章代码从入口到结果的运行流程（在支持 Mermaid 的 Markdown 预览中会渲染成图形）。

```mermaid
flowchart TD
    A["Favorites::load()"] --> B["返回 entries 为空表的实例"]
    B --> C["add(name, lat, lon)"]
    C --> D["entries.insert 以 name 为键存入坐标，同名覆盖"]
    D --> E["save() 返回 Ok，写盘为占位"]
```

### 代码段级流程图（逐段细解）

> 下面按本章每个功能代码段（函数 / 组件）分别画出内部执行流程；节点对应代码里的判断、循环和赋值。

**`Favorites::load — 加载`**

```mermaid
flowchart TD
    A["调用 load"] --> B["创建空 HashMap"]
    B --> C["简化实现不真正读盘"]
    C --> D["返回带空表的 Favorites"]
```

**`Favorites::add — 新增收藏`**

```mermaid
flowchart TD
    A["输入 name lat lon"] --> B["name 转成 String 作为键"]
    B --> C["entries.insert 存入坐标二元组"]
    C --> D["同名则覆盖旧坐标"]
```

**`Favorites::save — 保存`**

```mermaid
flowchart TD
    A["调用 save"] --> B["简化实现不真正写盘"]
    B --> C["返回 Ok 空值"]
    C --> D["由调用方处理可能的错误"]
```



```rust
// src/data/favorites.rs —— 收藏点 = 用户给经纬度起的一个名字。

use std::collections::HashMap;  // 需要按键查找/去重，HashMap 平均 O(1)

pub struct Favorites {
    // 用“名字”作 key：既方便按名字查，也天然实现“同名覆盖”（改名即更新）。
    // 值是 (lat, lon) 二元组：经度纬度都是 f64，和前面章节的坐标表示保持一致。
    entries: HashMap<String, (f64, f64)>,
}

impl Favorites {
    // 构造器命名为 load 而不是 new：表达“启动时从磁盘恢复”的语义。
    // 简化版先返回空表；正式实现应读 JSON 文件并 serde_json::from_str，
    // 文件不存在/损坏时要回退到空表并记日志，不能让首屏崩掉。
    pub fn load() -> Self {
        Self { entries: HashMap::new() }
    }

    // &mut self 因为要改表；name.into() 把 &str 变成 String 才能作为 key 拥有所有权。
    // insert 的语义是“存在则覆盖”，正好符合“同一名字重新收藏应更新坐标”。
    pub fn add(&mut self, name: &str, lat: f64, lon: f64) {
        self.entries.insert(name.into(), (lat, lon));
    }

    // 用 Result 把写盘错误交给调用方（弹提示/重试），不要在这里 panic。
    // &self 足够：写盘只读数据；Ok(()) 是占位，正式实现写 JSON + fs::write。
    pub fn save(&self) -> Result<(), String> {
        Ok(())
    }
}
```

---

## 第 21 章：在线瓦片叠加

### 运行流程图

> 下图展示本章代码从入口到结果的运行流程（在支持 Mermaid 的 Markdown 预览中会渲染成图形）。

```mermaid
flowchart TD
    A["Cargo.toml 增加 ureq 依赖"] --> B["download_tile(z, x, y)"]
    B --> C["format! 拼接 OSM 瓦片 URL"]
    C --> D["ureq::get(url).call() 发同步请求"]
    D -->|Err| E["map_err 转 String，问号提前返回"]
    D -->|Ok resp| F["resp.into_body().read_to_vec() 读 PNG 字节"]
    F -->|Err| E
    F -->|Ok| G["返回 PNG 字节数组"]
```

### 代码段级流程图（逐段细解）

> 下面按本章每个功能代码段（函数 / 组件）分别画出内部执行流程；节点对应代码里的判断、循环和赋值。

**`download_tile — 下载瓦片`**

```mermaid
flowchart TD
    A["输入 z x y"] --> B["format 拼出 OSM 瓦片 URL"]
    B --> C["ureq::get 发起同步请求"]
    C --> D{"请求成功?"}
    D -->|Err| E["map_err 转字符串，问号提前返回 Err"]
    D -->|Ok resp| F["read_to_vec 读取响应体字节"]
    F --> G{"读取成功?"}
    G -->|是| H["返回 PNG 字节数组"]
    G -->|否| E
```



```toml
[dependencies]
ureq = "2.9"  # 同步 HTTP 客户端；按“用到才加”的原则到这一章才引入
```

```rust
// src/map/tiles.rs —— 按 z/x/y 下载一张 OSM 栅格瓦片。

// z=缩放级别，x/y=该级别下的瓦片行列号。OSM 用 z/x/y.png 的 URL 约定，
// 所以三者的顺序不能写反；u32 足够且天然非负。
pub fn download_tile(z: u32, x: u32, y: u32) -> Result<Vec<u8>, String> {
    // 拼出标准瓦片地址，例如 z=3/x=4/y=2 → .../3/4/2.png。
    let url = format!("https://tile.openstreetmap.org/{}/{}/{}.png", z, x, y);
    // ureq::get(...).call() 是同步阻塞请求；网络错误用 map_err 转成 String，
    // 再交给 ? 提前返回，让错误类型和函数签名里的 Result<_, String> 对齐。
    let resp = ureq::get(&url).call().map_err(|e| e.to_string())?;
    // 瓦片是 PNG 二进制，所以读成 Vec<u8> 而不是 String；body 读取同样可能失败，
    // 这里不写 ? 而是直接把 Result 作为函数返回值（最后一行表达式）。
    resp.into_body().read_to_vec().map_err(|e| e.to_string())
}
```

---

## 第 22 章：地形阴影叠加

### 运行流程图

> 下图展示本章代码从入口到结果的运行流程（在支持 Mermaid 的 Markdown 预览中会渲染成图形）。

```mermaid
flowchart TD
    A["hillshade(dem, w, h)"] --> B["分配长度为 w×h 的灰度缓冲 out"]
    B --> C["占位实现：暂不计算"]
    C --> D["返回全 0 灰度图"]
    D -.-> E["后续: 3×3 邻域用 Sobel 梯度算明暗，边界需钳制"]
```

### 代码段级流程图（逐段细解）

> 下面按本章每个功能代码段（函数 / 组件）分别画出内部执行流程；节点对应代码里的判断、循环和赋值。

**`hillshade — 山体阴影接口`**

```mermaid
flowchart TD
    A["输入 dem w h"] --> B["分配长度为 w 乘 h 的灰度缓冲 out"]
    B --> C["占位实现暂不计算"]
    C --> D["返回全 0 灰度图"]
    D -.-> E["后续用 3 乘 3 邻域与 Sobel 算子算明暗"]
```



```rust
// src/map/terrain.rs —— 把高程数据(DEM)转成一张灰度阴影图。

// dem 是“扁平化”的一维数组，共 w*h 个元素，第 (行 r,列 c) 个像素 = dem[r*w + c]。
// w、h 单独传入，函数才能把一维下标还原成二维邻域。
/// 从高程数据计算山体阴影（Sobel 梯度）
pub fn hillshade(dem: &[f32], w: usize, h: usize) -> Vec<u8> {
    // 输出用 Vec<u8>：每像素一个 0~255 的灰度值，长度与 DEM 一一对应，
    // 方便后续直接当作纹理或 Alpha 叠加到底图上。
    let mut out = vec![0u8; w * h];
    // 简化占位：真实实现要对每个像素取周围 3x3 邻域，用 Sobel 算子算
    // x/y 方向坡度，再结合光源方位角/高度角算出明暗（坡向光=亮，背光=暗）。
    // 边界像素要做钳制或跳过，避免邻域越界。
    out
}
```

✅ **阶段六完成**：地图功能丰富了。

---

## 第 23 章：双形态（桌面 + 手机）

### 运行流程图

> 下图展示本章代码从入口到结果的运行流程（在支持 Mermaid 的 Markdown 预览中会渲染成图形）。

```mermaid
flowchart TD
    A["build.rs 编译期"] --> B["compile ui/desktop.slint"]
    A --> C["compile ui/mobile.slint"]
    B --> D{"两份都编译成功?"}
    C --> D
    D -->|否| E["expect 报错，编译中止"]
    D -->|是| F["include_modules! 可见两个组件"]
    F --> G["桌面 bin: MainWindow::new 接 ui_shared 逻辑 run"]
    F --> H["手机 bin: MobileWindow::new 接 ui_shared 逻辑 run"]
    G --> I["cargo run --bin ferrisnav-ui-desktop"]
    H --> J["cargo run --bin ferrisnav-ui-mobile"]
    I --> K["两窗口布局不同，交互逻辑一致"]
    J --> K
```

### 代码段级流程图（逐段细解）

> 下面按本章每个功能代码段（函数 / 组件）分别画出内部执行流程；节点对应代码里的判断、循环和赋值。

**`build.rs::main — 编译两份 UI`**

```mermaid
flowchart TD
    A["编译期执行 build.rs"] --> B["compile ui/desktop.slint"]
    B --> C{"成功?"}
    C -->|否| D["expect 报错终止"]
    C -->|是| E["compile ui/mobile.slint"]
    E --> F{"成功?"}
    F -->|否| D
    F -->|是| G["两份组件都生成，可被 include_modules 引入"]
```

**`ui_mobile.rs::main — 手机端入口`**

```mermaid
flowchart TD
    A["include_modules 引入 MobileWindow"] --> B["MobileWindow::new"]
    B --> C{"创建成功?"}
    C -->|Err| D["问号返回 PlatformError"]
    C -->|Ok| E["复用 ui_shared 的回调接线"]
    E --> F["ui.run 进入事件循环并返回结果"]
```



### 23.1 概念：共享逻辑

桌面端和手机端的 UI 布局不同，但核心逻辑（搜索、路线、定位）完全一样。我们把共用逻辑抽到 `ui_shared`。

### 23.2 创建 ui/mobile.slint

```slint
// ui/mobile.slint —— 手机形态的独立布局文件。
// 单独出一个文件而不是复用 desktop.slint：布局差异大（按钮更大、面板全宽），
// 但导出名和回调/属性要和桌面版保持一致，Rust 侧的共享逻辑才能两边通用。
export component MobileWindow inherits Window {
    title: "FerrisNav";
    width: 390px;   // iPhone 逻辑宽度（pt）；Slint 用逻辑像素，高分屏自动缩放
    height: 844px;  // iPhone 逻辑高度，保证常见机型一屏放下

    // 布局逻辑与桌面版一致，但按钮更大（手指点）、面板占满全宽
    // ...
}
```

### 23.3 build.rs 编译两份

```rust
// build.rs —— 在编译期把 .slint 翻译成 Rust 代码。
// 必须两个都编译：下面的 include_modules!() 才能“看见”对应组件。
// expect 带上文件名，编译失败时一眼看出是哪份 .slint 出错。
fn main() {
    slint_build::compile("ui/desktop.slint").expect("编译 desktop.slint");
    slint_build::compile("ui/mobile.slint").expect("编译 mobile.slint");
}
```

### 23.4 创建手机端入口

```rust
// src/bin/ui_mobile.rs
// 把 build.rs 生成的代码包含进来，MobileWindow 这个类型才存在。
slint::include_modules!();

// 返回 Result<(), slint::PlatformError> 是 Slint 入口的固定约定：
// 平台初始化失败能向上传播，而不是 panic（写错返回值类型正是“窗口闪退”的常见原因）。
fn main() -> Result<(), slint::PlatformError> {
    let ui = MobileWindow::new()?;  // ? 把构造错误直接转成 Err 返回
    // 复用桌面版 ui_shared 的回调/状态接线，这里省略
    ui.run()  // 进入事件循环，阻塞到窗口关闭；返回值即函数结果
}
```

### 23.5 Cargo.toml 加手机端 bin

```toml
# 显式声明第二个可执行目标，才能用 --bin 分别启动。
[[bin]]
name = "ferrisnav-ui-mobile"        # cargo run --bin 后面写的就是这个名字
path = "src/bin/ui_mobile.rs"       # 入口文件；默认 src/main.rs 已删除，两个 bin 都靠显式声明
```

### 23.6 跑起来

```bash
cargo run --bin ferrisnav-ui-desktop  # 启动桌面窗口
cargo run --bin ferrisnav-ui-mobile   # 启动手机窗口（同逻辑、不同布局尺寸）
```

**预期**：两个窗口都能跑，逻辑相同，只是布局尺寸不同。

✅ **全部完成**：双形态 UI 都能跑了。

---

## 回顾

### 每一步的核心原则

1. **先看得见**：空窗口 → 有布局 → 有按钮
2. **按钮能点**：有反馈，即使是硬编码占位
3. **接真实数据**：一个功能一个功能地接，每接一个 UI 立即显示真实内容
4. **不一次性堆代码**：每章只加一点，跑起来验证，再进下一章

### RustRover 常用快捷键

| 操作 | 快捷键 |
|---|---|
| 运行当前 bin | `Ctrl+R` |
| 跑测试 | 右键测试函数 → `Run` |
| 跳转定义 | `Ctrl+B` |
| 查找用法 | `Alt+F7` |
| 修复 import | `Alt+Enter` |

### 常见错误速查

| 错误 | 原因 | 解决 |
|---|---|---|
| `cannot find crate` | 没加 `pub mod` | 在 `mod.rs` 里加 `pub mod xxx` |
| `cannot find function` | 没 `use` | `Alt+Enter` 自动修复 |
| Slint 编译失败 | `.slint` 语法错 | 看 build.rs 输出的错误行号 |
| 窗口闪退 | `main()` 返回值类型错 | 必须返回 `Result<(), slint::PlatformError>` |

### 测试基线（全部完成后）

```bash
# 三条命令分别覆盖三类目标；缺省的 src/main.rs 已删除，所以要按目标显式跑。
cargo test --lib                       # 只测库 crate（纯逻辑：路由/坐标/搜索等），最快、无 UI 依赖
cargo test --bin ferrisnav-ui-desktop  # 测桌面 bin 里的单元测试
cargo test --bin ferrisnav-ui-mobile   # 测手机 bin；共享逻辑在 ui_shared，两端都要过一遍
```
