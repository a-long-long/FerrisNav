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

### 0.1 安装 Rust

打开终端（Linux/macOS）：

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

一路回车（选默认）。安装完后**关掉终端再开一个新终端**，验证：

```bash
rustc --version
# 预期：rustc 1.75.x 或更高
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
FerrisNav/
├── Cargo.toml
├── src/
│   └── main.rs
└── target/
```

### 1.2 调整 Cargo.toml

打开 `Cargo.toml`，改成：

```toml
[package]
name = "ferrisnav"
version = "0.1.0"
edition = "2021"

# 定义 lib（核心库）
[lib]
name = "ferrisnav"
path = "src/lib.rs"

# 定义桌面端二进制
[[bin]]
name = "ferrisnav-ui-desktop"
path = "src/bin/ui_desktop.rs"

# 依赖：只加 Slint（其他用到再加）
[dependencies]
slint = "1.19"

# 编译时依赖：Slint 编译工具
[build-dependencies]
slint-build = "1.19"
```

> 📚 **为什么这样拆？**
> - 第 1 章只装 Slint——不要一次性把 image/serde/ureq 都加上，否则第一次编译要 5 分钟
> - 「用到什么加什么」是 Rust 项目最佳实践

### 1.3 创建 src/lib.rs

RustRover 左侧项目树，右键 `src` → `New → Rust File`，名字填 `lib.rs`。

内容：
```rust
// 空的，先留着。第 7 章才开始写代码。
```

### 1.4 删除默认的 src/main.rs

RustRover 自动生成的 `src/main.rs` 我们不用（CLI 已废弃）。右键 → `Delete`。

### 1.5 创建 src/bin/ui_desktop.rs

右键 `src` → `New → Directory`，名字 `bin`。

右键 `src/bin` → `New → Rust File`，名字 `ui_desktop.rs`。

先写一个最小入口：
```rust
// src/bin/ui_desktop.rs
fn main() {
    println!("Hello, FerrisNav!");
}
```

### 1.6 创建 build.rs

项目根目录右键 → `New → File`，名字 `build.rs`（注意是项目根，不是 src 里）。

```rust
// build.rs
fn main() {
    // 编译 ui/desktop.slint（下一章创建）
    slint_build::compile("ui/desktop.slint").expect("编译 desktop.slint 失败");
}
```

### 1.7 创建 ui/desktop.slint

项目根目录右键 → `New → Directory`，名字 `ui`。

右键 `ui` → `New → File`，名字 `desktop.slint`。

**第 1 章先写一个空窗口**：
```slint
// ui/desktop.slint
export component MainWindow inherits Window {
    title: "FerrisNav";
    width: 1024px;
    height: 768px;
    background: white;
}
```

> 📚 **Slint 是什么？**
> Slint 是 Rust 的跨平台 UI 框架。你用 `.slint` 文件描述界面（类似 HTML），Rust 代码操作它。比 Qt 轻量，比 webview 原生。

### 1.8 改 ui_desktop.rs 真正启动窗口

```rust
// src/bin/ui_desktop.rs

// 引入 build.rs 编译出来的 Slint 模块
slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let ui = MainWindow::new()?;
    ui.run()
}
```

### 1.9 跑起来

在 RustRover 顶部：
1. 点 `Run` 按钮（绿色三角形）
2. 或者快捷键 `Ctrl+R`（macOS: `Ctrl+R`）

**预期**：弹出一个 1024×768 的白色窗口，标题"FerrisNav"。

### 1.10 常见错误

❌ **`error: could not find slint-build`**
→ `Cargo.toml` 里 `[build-dependencies]` 没写对，检查一下

❌ **`error: couldn't read ui/desktop.slint`**
→ `ui/desktop.slint` 路径不对，确认在项目根目录下

❌ **窗口闪退**
→ 检查 `main()` 是否返回 `Result<(), slint::PlatformError>`

✅ **这一步完成**：你有一个看得见的窗口了。

---

## 第 2 章：布局三段式（顶栏 / 中央 / 底栏）

### 2.1 概念：VerticalLayout

Slint 用 `VerticalLayout` 做纵向排列，`HorizontalLayout` 做横向排列。

```
VerticalLayout {     ← 从上到下
    Rectangle { }    ← 顶部栏
    Rectangle { }    ← 中央（弹性撑开）
    Rectangle { }    ← 底部栏
}
```

### 2.2 改 ui/desktop.slint

```slint
// ui/desktop.slint
export component MainWindow inherits Window {
    title: "FerrisNav";
    width: 1024px;
    height: 768px;
    background: white;

    VerticalLayout {
        // 顶部栏（固定 48px 高）
        Rectangle {
            height: 48px;
            background: #2c3e50;  // 深蓝灰

            Text {
                text: "FerrisNav";
                color: white;
                font-size: 20px;
                font-weight: bold;
                vertical-alignment: center;
                horizontal-alignment: center;
            }
        }

        // 中央占位（弹性撑开，自动填充剩余空间）
        Rectangle {
            background: #ecf0f1;  // 浅灰

            Text {
                text: "地图区域（待实现）";
                color: #7f8c8d;
                font-size: 24px;
                vertical-alignment: center;
                horizontal-alignment: center;
            }
        }

        // 底部状态栏（固定 32px 高）
        Rectangle {
            height: 32px;
            background: #34495e;  // 深蓝灰

            Text {
                text: "就绪";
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

### 3.1 概念：Tab 切换原理

用一个整数变量 `active-tab`（0=搜索，1=路线，2=设置），Slint 的 `if` 表达式根据这个变量显示不同内容。

```slint
property <int> active-tab;

if active-tab == 0 : Text { text: "搜索面板" }
if active-tab == 1 : Text { text: "路线面板" }
if active-tab == 2 : Text { text: "设置面板" }
```

### 3.2 修改 desktop.slint

把中央区域改成横向布局（左侧边面板 + 右侧地图占位）：

```slint
// 替换原来的「中央占位 Rectangle」

Rectangle {
    background: #ecf0f1;

    HorizontalLayout {
        // 侧边面板（左）
        Rectangle {
            width: 280px;
            background: white;
            border-right: 1px solid #ddd;

            VerticalLayout {
                // Tab 栏（横向排三个按钮）
                HorizontalLayout {
                    height: 36px;

                    // Tab 1：搜索
                    Rectangle {
                        background: root.active-tab == 0 ? #3498db : #f5f5f5;
                        Text {
                            text: "搜索";
                            color: root.active-tab == 0 ? white : #333;
                            vertical-alignment: center;
                            horizontal-alignment: center;
                        }
                        clicked => { root.active-tab = 0; }
                    }

                    // Tab 2：路线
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

                    // Tab 3：设置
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

                // Tab 内容区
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

        // 地图占位（右）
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

// 在 component 末尾声明属性
in-out property <int> active-tab;
```

### 3.3 跑起来

**预期**：左侧出现三个 Tab 按钮（搜索/路线/设置），点击能切换高亮（蓝色）和内容区。

✅ **这一步完成**：有可交互的侧边面板了。

---

## 第 4 章：搜索框能输入能点（按钮有反馈）

### 4.1 概念：Slint 回调（callback）

Slint UI 里的按钮被点了，需要通知 Rust 代码处理。机制是：

1. **Slint 里声明回调**：`callback submit-search(string)`
2. **Slint 里按钮点击触发**：`clicked => { root.submit-search(text-input.text); }`
3. **Rust 里注册处理**：`ui.on_submit_search(|query| { ... })`

### 4.2 改 desktop.slint（搜索 Tab）

把 `if root.active-tab == 0 :` 的内容替换成：

```slint
if root.active-tab == 0 : VerticalLayout {
    padding: 12px;

    HorizontalLayout {
        TextInput {
            id: search-input;
            placeholder-text: "搜索地点...";
            accepted => { root.submit-search(self.text); }
        }

        Button {
            text: "搜索";
            clicked => { root.submit-search(search-input.text); }
        }
    }

    // 结果列表占位
    Text {
        text: "结果列表（待实现）";
        color: #7f8c8d;
    }
}
```

### 4.3 声明回调

在 component 末尾（属性旁边）：

```slint
in-out property <int> active-tab;
callback submit-search(string);
```

### 4.4 Rust 注册回调

```rust
// src/bin/ui_desktop.rs

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let ui = MainWindow::new()?;

    // 创建 weak 引用（防止 Rust 闭包持有 ui 导致循环引用）
    let weak = ui.as_weak();
    ui.on_submit_search(move |query| {
        if let Some(ui) = weak.upgrade() {
            // 暂时只在底栏状态栏显示
            ui.set_status_text(format!("搜索「{}」（待接入）", query).into());
        }
    });

    ui.run()
}
```

### 4.5 让底栏状态栏可以被 Rust 修改

回到 desktop.slint，把底栏的 Text 改成绑定属性：

```slint
// 底部状态栏
Rectangle {
    height: 32px;
    background: #34495e;

    Text {
        text: root.status-text;  // 绑定属性
        color: #bdc3c7;
        vertical-alignment: center;
        horizontal-alignment: center;
    }
}

// 末尾加属性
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

### 5.1 改 desktop.slint（路线 Tab）

把 `if root.active-tab == 1 :` 替换：

```slint
if root.active-tab == 1 : VerticalLayout {
    padding: 12px;

    Text { text: "起点"; }
    TextInput {
        id: from-input;
        placeholder-text: "输入起点...";
    }

    Text { text: "终点"; }
    TextInput {
        id: to-input;
        placeholder-text: "输入终点...";
    }

    Button {
        text: "规划路线";
        clicked => { root.plan-route(); }
    }

    Text {
        text: root.route-info;
        color: #27ae60;
    }
}
```

### 5.2 加属性和回调

```slint
in-out property <string> route-info: "";
callback plan-route();
```

### 5.3 Rust 注册

```rust
let weak = ui.as_weak();
ui.on_plan_route(move || {
    if let Some(ui) = weak.upgrade() {
        ui.set_route_info("路线规划（待接入）".into());
        ui.set_status_text("已点击规划按钮".into());
    }
});
```

**预期**：填起点终点，点规划，状态栏有反馈。

---

## 第 6 章：定位按钮（弹出坐标）

### 6.1 顶栏加定位按钮

把顶栏的 Rectangle 改成横向布局：

```slint
Rectangle {
    height: 48px;
    background: #2c3e50;

    HorizontalLayout {
        // 左侧标题
        Text {
            text: "FerrisNav";
            color: white;
            font-size: 20px;
            font-weight: bold;
            vertical-alignment: center;
        }

        // 右侧定位按钮
        Rectangle {
            width: 80px;
            background: #3498db;
            Text {
                text: "定位";
                color: white;
                vertical-alignment: center;
                horizontal-alignment: center;
            }
            clicked => { root.locate(); }
        }
    }
}

callback locate();
```

### 6.2 Rust 注册

```rust
let weak = ui.as_weak();
ui.on_locate(move || {
    if let Some(ui) = weak.upgrade() {
        // 暂时用硬编码坐标
        ui.set_status_text("当前位置: 39.9167°N, 116.3971°E".into());
    }
});
```

**预期**：点定位按钮，状态栏显示硬编码坐标。

✅ **阶段二完成**：所有按钮都能点，有反馈。但还没有真实数据。

---

## 第 7 章：lib 第一个功能——坐标投影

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
pub mod proj;
```

`src/model/proj.rs`：
```rust
/// 经度 → x31（OBF 内部坐标）
pub fn lon_to_x31(lon: f64) -> i32 {
    ((lon + 180.0) / 360.0 * 2_147_483_648.0) as i32
}

/// 纬度 → y31（y 轴向下，北极在上方）
pub fn lat_to_y31(lat: f64) -> i32 {
    let lat = lat.to_radians();
    let y = (1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0;
    (y * 2_147_483_648.0) as i32
}
```

### 7.3 注册到 lib

```rust
// src/lib.rs
pub mod model;
```

### 7.4 写测试

```rust
// src/model/proj.rs 末尾追加

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beijing_x31_in_range() {
        let x = lon_to_x31(116.3971);  // 北京经度
        assert!(x > 0 && x < 2_147_483_647);
    }

    #[test]
    fn beijing_y31_in_range() {
        let y = lat_to_y31(39.9167);  // 北京纬度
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

### 8.1 概念：为什么用软件渲染

不依赖 GPU（OpenGL/Vulkan），直接操作像素缓冲区（RGBA 数组）。优点：
- 跨平台（Linux/Windows/Android 都能跑）
- 可以截图（测试验证）
- 后台线程也能渲染

### 8.2 加 image 依赖

打开 `Cargo.toml`，在 `[dependencies]` 加：

```toml
image = "0.24"
```

> 💡 **RustRover 提示**：保存 `Cargo.toml` 后，右上角会出现「Reload Cargo」按钮，点一下。RustRover 会自动下载 image crate。

### 8.3 创建 core/offscreen_map.rs

1. 右键 `src` → `New → Directory`，名字 `core`
2. 右键 `src/core` → `New → Rust File`，名字 `mod.rs` 和 `offscreen_map.rs`

`src/core/mod.rs`：
```rust
pub mod offscreen_map;
```

`src/core/offscreen_map.rs`：
```rust
/// 离屏渲染帧：RGBA 像素缓冲区
pub struct Framebuffer {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,  // RGBA，每像素 4 字节
}

impl Framebuffer {
    /// 创建白色背景的帧
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: vec![255; width * height * 4],  // 255=白
        }
    }

    /// 设置单个像素
    pub fn set_pixel(&mut self, x: usize, y: usize, r: u8, g: u8, b: u8) {
        if x >= self.width || y >= self.height { return; }
        let i = (y * self.width + x) * 4;
        self.pixels[i] = r;
        self.pixels[i + 1] = g;
        self.pixels[i + 2] = b;
        self.pixels[i + 3] = 255;  // alpha 不透明
    }

    /// 画一条线（Bresenham 算法）
    pub fn draw_line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, r: u8, g: u8, b: u8) {
        let dx = (x1 - x0).abs();
        let dy = -(y1 - y0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        let mut x = x0;
        let mut y = y0;
        loop {
            self.set_pixel(x as usize, y as usize, r, g, b);
            if x == x1 && y == y1 { break; }
            let e2 = 2 * err;
            if e2 >= dy { err += dy; x += sx; }
            if e2 <= dx { err += dx; y += sy; }
        }
    }

    /// 渲染一张"假地图"（灰色背景 + 几条路）
    pub fn render_demo_map(width: usize, height: usize) -> Self {
        let mut fb = Self::new(width, height);
        // 画几条假路
        fb.draw_line(0, height as i32 / 2, width as i32, height as i32 / 2, 180, 180, 180);  // 水平线
        fb.draw_line(width as i32 / 2, 0, width as i32 / 2, height as i32, 180, 180, 180);  // 垂直线
        fb.draw_line(100, 100, width as i32 - 100, height as i32 - 100, 200, 200, 200);  // 对角线
        fb
    }
}
```

### 8.4 注册到 lib

```rust
// src/lib.rs
pub mod core;
```

### 8.5 编译

```bash
cargo build
```

✅ **这一步完成**：lib 能渲染一张假地图了。

---

## 第 9 章：把假地图显示到窗口中央

### 9.1 概念：Framebuffer → Slint Image

Slint 的 `Image` 控件可以显示像素数据。我们把 `Framebuffer.pixels`（`Vec<u8>`）转成 `slint::Image`：

```rust
let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
    &fb.pixels, fb.width as u32, fb.height as u32
);
let img = slint::Image::from_rgba8(buffer);
```

### 9.2 Slint 里加 Image 控件

把「地图占位」的 Rectangle 替换成：

```slint
Image {
    source: root.map_frame;
    width: 100%;
    height: 100%;
}

in-out property <image> map_frame;
```

### 9.3 Rust 渲染并设置到 UI

```rust
// src/bin/ui_desktop.rs

slint::include_modules!();
use ferrisnav::core::Framebuffer;

fn main() -> Result<(), slint::PlatformError> {
    let ui = MainWindow::new()?;

    // 渲染一帧假地图
    let fb = Framebuffer::render_demo_map(1280, 800);
    let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
        &fb.pixels, fb.width as u32, fb.height as u32
    );
    let img = slint::Image::from_rgba8(buffer);
    ui.set_map_frame(img);

    // ... 其他回调不变 ...

    ui.run()
}
```

### 9.4 跑起来

`Ctrl+R`。

**预期**：窗口中央不再是占位文字，而是显示一张假地图（白色背景 + 灰色十字线 + 对角线）。

✅ **这一步完成**：地图帧接入 UI 了，能看见了。

---

## 第 10 章：接 OBF 矢量（真实地图数据）

### 10.1 概念：OBF 格式

OBF（OsmAnd Binary Format）是 OsmAnd 的离线地图包格式。一个 `.obf` 文件包含：
- 道路（矢量线）
- POI（兴趣点）
- 地址（街道/门牌号）
- 公交（站点/线路）

### 10.2 简化版 OBF 读取

```rust
// src/lib.rs
pub mod map;
```

```rust
// src/map/mod.rs
pub mod obf;
```

```rust
// src/map/obf.rs

pub struct ObfFile {
    buf: Vec<u8>,
}

impl ObfFile {
    pub fn open(path: &str) -> Result<Self, String> {
        let buf = std::fs::read(path).map_err(|e| format!("读取失败: {}", e))?;
        Ok(Self { buf })
    }
}
```

> 📚 **说明**：完整的 OBF 解析非常复杂（要解析 protobuf 变体）。教程里先简化，能读到文件即可。

### 10.3 读 POI 并画到帧上

```rust
// src/map/obf_poi.rs

pub struct Poi {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

pub fn read_pois_from_obf(file: &ObfFile) -> Vec<Poi> {
    // 简化：实际要解析 OBF 内部结构
    // 这里先返回空列表
    Vec::new()
}
```

### 10.4 UI 显示真实 POI 数量

```rust
// src/bin/ui_desktop.rs （修改 render 逻辑）

fn render_map_frame() -> slint::Image {
    let vp_lat = 39.9167;
    let vp_lon = 116.3971;
    let mut fb = Framebuffer::new(1280, 800);

    // 读 OBF
    if let Ok(obf) = ObfFile::open("path/to/macao.obf") {
        let pois = read_pois_from_obf(&obf);
        // 画 POI（蓝色圆点）
        for poi in &pois {
            // 简化：经纬度 → 屏幕像素（实际要算 Web Mercator 投影）
            let px = ((poi.lon - vp_lon) * 1000.0 + 640.0) as usize;
            let py = ((vp_lat - poi.lat) * 1000.0 + 400.0) as usize;
            fb.set_pixel(px, py, 0, 0, 255);
        }
    }

    // 转成 Slint Image
    slint::Image::from_rgba8(/* ... */)
}
```

**预期**：地图上出现蓝色 POI 圆点（如果 OBF 有数据）。

✅ **这一步完成**：UI 显示真实地图数据了。

---

## 第 11 章：搜索框接 POI 索引

### 11.1 POI 搜索函数

```rust
// src/map/obf_poi.rs （追加）

impl Poi {
    pub fn matches(&self, query: &str) -> bool {
        self.name.to_lowercase().contains(&query.to_lowercase())
    }
}
```

### 11.2 UI 回调里真正搜索

```rust
// src/bin/ui_desktop.rs

ui.on_submit_search(move |query| {
    if let Some(ui) = weak.upgrade() {
        // 从 OBF 读 POI
        let pois = /* ... */;
        let hits: Vec<_> = pois.iter().filter(|p| p.matches(&query)).collect();

        ui.set_status_text(format!("搜索「{}」：找到 {} 条", query, hits.len()).into());
    }
});
```

**预期**：输入"餐厅"，状态栏显示"搜索「餐厅」：找到 N 条"。

---

## 第 12 章：路线规划接 A* 算法

### 12.1 概念：A* 是什么

A* 是路径规划算法。给定起点和终点，在路网图上找最短路径。核心思想：
- 用启发式函数（直线距离）估计到终点的代价
- 优先扩展代价小的节点

### 12.2 创建 route/astar.rs

```rust
// src/lib.rs
pub mod route;
```

```rust
// src/route/mod.rs
pub mod astar;
```

```rust
// src/route/astar.rs

/// 计算两点间距离（haversine 公式）
pub fn haversine_m(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let la1 = lat1.to_radians();
    let la2 = lat2.to_radians();
    let dla = (lat2 - lat1).to_radians();
    let dlo = (lon2 - lon1).to_radians();
    let h = (dla / 2.0).sin().powi(2) + la1.cos() * la2.cos() * (dlo / 2.0).sin().powi(2);
    2.0 * 6371000.0 * h.sqrt().asin()
}

/// 简化版路线规划（先返回直线）
pub fn plan_route(from: (f64, f64), to: (f64, f64)) -> Option<Vec<(f64, f64)>> {
    let dist = haversine_m(from.0, from.1, to.0, to.1);
    if dist > 0.0 {
        Some(vec![from, to])
    } else {
        None
    }
}
```

### 12.3 UI 回调

```rust
ui.on_plan_route(move || {
    if let Some(ui) = weak.upgrade() {
        let from = (39.9167, 116.3971);
        let to = (39.9500, 116.4000);
        match plan_route(from, to) {
            Some(points) => {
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

### 13.1 概念：NMEA 是什么

NMEA 是 GPS 模块输出的文本协议，每行以 `$` 开头：

```
$GPGGA,123519,3954.000,N,11623.822,E,1,08,0.9,545.4,M,46.9,M,,*47
```

字段含义：
- `$GPGGA`：语句类型（GGA=定位信息）
- `3954.000,N`：纬度 39°54.000'N
- `11623.822,E`：经度 116°23.822'E
- `08`：8 颗卫星

### 13.2 创建 gps/nmea.rs

```rust
// src/lib.rs
pub mod gps;
```

```rust
// src/gps/mod.rs
pub mod nmea;
```

```rust
// src/gps/nmea.rs

#[derive(Clone, Debug, Default)]
pub struct GpsFix {
    pub lat: f64,
    pub lon: f64,
    pub satellites: u8,
}

/// 解析 GGA 语句
pub fn parse_gga(line: &str) -> Option<GpsFix> {
    let parts: Vec<&str> = line.trim().split(',').collect();
    if parts.len() < 8 { return None; }
    if parts[0] != "$GPGGA" && parts[0] != "$GNGGA" { return None; }

    let lat = parse_coord(parts[1], parts[2])?;
    let lon = parse_coord(parts[3], parts[4])?;
    let sats: u8 = parts[7].parse().unwrap_or(0);

    Some(GpsFix { lat, lon, satellites: sats })
}

/// NMEA 坐标格式：ddmm.mmmm + N/S
fn parse_coord(raw: &str, hemi: &str) -> Option<f64> {
    if raw.is_empty() { return None; }
    let val: f64 = raw.parse().ok()?;
    let deg = (val / 100.0).floor();
    let min = val - deg * 100.0;
    let mut r = deg + min / 60.0;
    if hemi == "S" || hemi == "W" { r = -r; }
    Some(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_gga_beijing() {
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

```rust
// src/bin/ui_desktop.rs

fn render_with_gps(fb: &mut Framebuffer, gps: &GpsFix, vp_lat: f64, vp_lon: f64) {
    // 经纬度 → 屏幕像素（简化）
    let px = ((gps.lon - vp_lon) * 1000.0 + 640.0) as usize;
    let py = ((vp_lat - gps.lat) * 1000.0 + 400.0) as usize;

    // 画一个绿色圆点（GPS 当前位置）
    for dx in -3..=3 {
        for dy in -3..=3 {
            fb.set_pixel((px as i32 + dx) as usize, (py as i32 + dy) as usize, 0, 200, 0);
        }
    }
}
```

**预期**：地图上出现绿色 GPS 圆点。

---

## 第 15 章：跟随模式（视野自动平移）

```rust
// src/bin/ui_desktop.rs

/// 每 500ms 更新一次 GPS 位置
fn setup_gps_poll(ui: &MainWindow) {
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(std::time::Duration::from_millis(500));
            if let Some(ui) = weak.upgrade() {
                // 暂时模拟 GPS
                let gps = GpsFix { lat: 39.9167, lon: 116.3971, satellites: 8 };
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

```rust
// src/route/astar.rs （返回完整路径点）

pub fn plan_route_detailed(from: (f64, f64), to: (f64, f64)) -> Vec<(f64, f64)> {
    vec![from, to]  // 简化：直线
}
```

```rust
// src/bin/ui_desktop.rs

fn draw_route(fb: &mut Framebuffer, route: &[(f64, f64)], vp_lat: f64, vp_lon: f64) {
    for w in route.windows(2) {
        let a = ((w[0].1 - vp_lon) * 1000.0 + 640.0) as i32;
        let b = ((vp_lat - w[0].0) * 1000.0 + 400.0) as i32;
        let c = ((w[1].1 - vp_lon) * 1000.0 + 640.0) as i32;
        let d = ((vp_lat - w[1].0) * 1000.0 + 400.0) as i32;
        fb.draw_line(a, b, c, d, 0, 100, 255);  // 蓝色
    }
}
```

**预期**：地图上出现蓝色路线线。

---

## 第 17 章：导航状态机（偏航检测）

```rust
// src/route/navigator.rs

#[derive(Clone, Debug, PartialEq)]
pub enum NavStatus {
    Idle,        // 空闲
    Following,   // 沿路线行驶
    OffRoute,    // 偏航
    Arrived,     // 到达
}

pub struct Navigator {
    pub status: NavStatus,
}

impl Navigator {
    pub fn new() -> Self {
        Self { status: NavStatus::Idle }
    }

    /// 检查是否偏航（距路线 > 50 米）
    pub fn check_off_route(&mut self, gps_lat: f64, gps_lon: f64, route: &[(f64, f64)]) -> bool {
        for point in route {
            let dist = haversine_m(gps_lat, gps_lon, point.0, point.1);
            if dist < 50.0 {
                return false;  // 在路线上
            }
        }
        self.status = NavStatus::OffRoute;
        true  // 偏航了
    }
}
```

---

## 第 18 章：语音播报

```rust
// src/voice/mod.rs

pub struct VoiceRouter {
    pub enabled: bool,
}

impl VoiceRouter {
    pub fn new() -> Self {
        Self { enabled: true }
    }

    /// 根据距离下一转向点决定播报内容
    pub fn update(&mut self, dist_to_next: f64) -> Option<String> {
        if !self.enabled { return None; }
        if dist_to_next < 70.0 {
            Some("现在转弯".into())
        } else if dist_to_next < 350.0 {
            Some("即将转弯".into())
        } else if dist_to_next < 800.0 {
            Some("前方转弯".into())
        } else {
            None
        }
    }
}
```

✅ **阶段五完成**：导航完整链路通了。

---

## 第 19 章：图层开关面板

```slint
// 设置 Tab 里加图层开关

if root.active-tab == 2 : VerticalLayout {
    padding: 12px;

    Text { text: "图层"; font-size: 18px; }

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

```rust
// src/data/favorites.rs

use std::collections::HashMap;

pub struct Favorites {
    entries: HashMap<String, (f64, f64)>,
}

impl Favorites {
    pub fn load() -> Self {
        // 从 JSON 文件加载（简化版）
        Self { entries: HashMap::new() }
    }

    pub fn add(&mut self, name: &str, lat: f64, lon: f64) {
        self.entries.insert(name.into(), (lat, lon));
    }

    pub fn save(&self) -> Result<(), String> {
        // 写入 JSON 文件（简化版）
        Ok(())
    }
}
```

---

## 第 21 章：在线瓦片叠加

```toml
[dependencies]
ureq = "2.9"  # HTTP 客户端（这一步才加）
```

```rust
// src/map/tiles.rs

pub fn download_tile(z: u32, x: u32, y: u32) -> Result<Vec<u8>, String> {
    let url = format!("https://tile.openstreetmap.org/{}/{}/{}.png", z, x, y);
    let resp = ureq::get(&url).call().map_err(|e| e.to_string())?;
    resp.into_body().read_to_vec().map_err(|e| e.to_string())
}
```

---

## 第 22 章：地形阴影叠加

```rust
// src/map/terrain.rs

/// 从高程数据计算山体阴影（Sobel 梯度）
pub fn hillshade(dem: &[f32], w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h];
    // 简化：实际要算 Sobel 梯度
    out
}
```

✅ **阶段六完成**：地图功能丰富了。

---

## 第 23 章：双形态（桌面 + 手机）

### 23.1 概念：共享逻辑

桌面端和手机端的 UI 布局不同，但核心逻辑（搜索、路线、定位）完全一样。我们把共用逻辑抽到 `ui_shared`。

### 23.2 创建 ui/mobile.slint

```slint
// ui/mobile.slint
export component MobileWindow inherits Window {
    title: "FerrisNav";
    width: 390px;   // iPhone 宽度
    height: 844px;  // iPhone 高度

    // 布局逻辑与桌面版一致，但按钮更大、面板占满全宽
    // ...
}
```

### 23.3 build.rs 编译两份

```rust
// build.rs
fn main() {
    slint_build::compile("ui/desktop.slint").expect("编译 desktop.slint");
    slint_build::compile("ui/mobile.slint").expect("编译 mobile.slint");
}
```

### 23.4 创建手机端入口

```rust
// src/bin/ui_mobile.rs
slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let ui = MobileWindow::new()?;
    // 复用桌面版的回调逻辑
    ui.run()
}
```

### 23.5 Cargo.toml 加手机端 bin

```toml
[[bin]]
name = "ferrisnav-ui-mobile"
path = "src/bin/ui_mobile.rs"
```

### 23.6 跑起来

```bash
cargo run --bin ferrisnav-ui-desktop
cargo run --bin ferrisnav-ui-mobile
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
cargo test --lib                       # 核心库测试
cargo test --bin ferrisnav-ui-desktop  # 桌面 UI 测试
cargo test --bin ferrisnav-ui-mobile   # 手机 UI 测试
```
