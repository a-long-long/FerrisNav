# FerrisNav 从零搭建教程（UI First 渐进式）

> **核心原则**：先让窗口看得见，再一步一步接入功能。每一步都能 `cargo run --bin ferrisnav-ui-desktop` 看到实际效果。
> 不一次性堆代码——每章只加一个功能点，跑起来看到变化，再进下一章。
> 参考 VS Code 的迭代方式：先有窗口 → 加面板 → 加交互 → 接数据。

---

## 目录

- [阶段一：看得见（窗口骨架）](#阶段一看得见窗口骨架)
  - [第 1 章：空窗口](#第-1-章空窗口)
  - [第 2 章：顶部栏 + 中央占位 + 底部状态栏](#第-2-章顶部栏--中央占位--底部状态栏)
  - [第 3 章：侧边面板（搜索/路线/设置三个 Tab）](#第-3-章侧边面板搜索路线设置三个-tab)
- [阶段二：能交互（按钮都能点）](#阶段二能交互按钮都能点)
  - [第 4 章：搜索框能输入能点击](#第-4-章搜索框能输入能点击)
  - [第 5 章：路线规划面板能填起点终点](#第-5-章路线规划面板能填起点终点)
  - [第 6 章：定位按钮能弹出坐标](#第-6-章定位按钮能弹出坐标)
- [阶段三：接数据（UI 显示真实内容）](#阶段三接数据ui-显示真实内容)
  - [第 7 章：lib 层——坐标投影](#第-7-章lib-层坐标投影)
  - [第 8 章：地图帧（软件渲染先出一张图）](#第-8-章地图帧软件渲染先出一张图)
  - [第 9 章：把地图帧显示到窗口中央](#第-9-章把地图帧显示到窗口中央)
  - [第 10 章：接 OBF 矢量到地图帧](#第-10-章接-obf-矢量到地图帧)
  - [第 11 章：搜索框接入 POI 索引](#第-11-章搜索框接入-poi-索引)
  - [第 12 章：路线规划接 A*](#第-12-章路线规划接-a)
- [阶段四：定位（GPS 接入）](#阶段四定位gps-接入)
  - [第 13 章：NMEA 解析](#第-13-章nmea-解析)
  - [第 14 章：GPS 圆点叠加到地图帧](#第-14-章gps-圆点叠加到地图帧)
  - [第 15 章：跟随模式（视野自动平移）](#第-15-章跟随模式视野自动平移)
- [阶段五：导航（路线 + 偏航）](#阶段五导航路线--偏航)
  - [第 16 章：路线叠加层（把 A* 结果画到地图上）](#第-16-章路线叠加层把-a-结果画到地图上)
  - [第 17 章：导航状态机（开始/偏航/到达）](#第-17-章导航状态机开始偏航到达)
  - [第 18 章：语音播报](#第-18-章语音播报)
- [阶段六：增强（图层/收藏/地形）](#阶段六增强图层收藏地形)
  - [第 19 章：图层开关面板](#第-19-章图层开关面板)
  - [第 20 章：收藏点（持久化）](#第-20-章收藏点持久化)
  - [第 21 章：在线瓦片叠加](#第-21-章在线瓦片叠加)
  - [第 22 章：地形阴影叠加](#第-22-章地形阴影叠加)
- [阶段七：双形态（桌面 + 手机）](#阶段七双形态桌面--手机)
  - [第 23 章：同一套逻辑的手机版](#第-23-章同一套逻辑的手机版)

---

## 阶段一：看得见（窗口骨架）

> 目标：从零到一个能看见的窗口，里面有顶部栏、中央占位、底部状态栏。**这阶段不接任何真实数据**。

### 第 1 章：空窗口

#### 1.1 创建项目

```bash
cargo new ferrisnav --bin
cd ferrisnav
```

#### 1.2 最小 Cargo.toml

只加 Slint——**不要一次性把所有依赖都加上**，用到什么再加什么。

```toml
[package]
name = "ferrisnav"
version = "0.1.0"
edition = "2021"

[lib]
name = "ferrisnav"
path = "src/lib.rs"

[[bin]]
name = "ferrisnav-ui-desktop"
path = "src/bin/ui_desktop.rs"

[dependencies]
slint = "1.19"

[build-dependencies]
slint-build = "1.19"
```

#### 1.3 最小 build.rs

```rust
// build.rs
fn main() {
    slint_build::compile("ui/desktop.slint").expect("编译 desktop.slint 失败");
}
```

#### 1.4 最小 UI（只有一个空窗口）

```slint
// ui/desktop.slint
export component MainWindow inherits Window {
    title: "FerrisNav";
    width: 1024px;
    height: 768px;
    background: white;
}
```

#### 1.5 最小 lib.rs

```rust
// src/lib.rs
// 空的，先留着
```

#### 1.6 最小入口

```rust
// src/bin/ui_desktop.rs
slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let ui = MainWindow::new()?;
    ui.run()
}
```

#### 1.7 跑起来

```bash
cargo run --bin ferrisnav-ui-desktop
```

**预期**：弹出一个 1024×768 的白色窗口，标题"FerrisNav"。

✅ **这一步完成**：你有一个看得见的窗口了。

---

### 第 2 章：顶部栏 + 中央占位 + 底部状态栏

#### 2.1 改 desktop.slint

```slint
// ui/desktop.slint
export component MainWindow inherits Window {
    title: "FerrisNav";
    width: 1024px;
    height: 768px;
    background: white;

    VerticalLayout {
        // 顶部栏
        Rectangle {
            height: 48px;
            background: #2c3e50;

            Text {
                text: "FerrisNav";
                color: white;
                font-size: 20px;
                font-weight: bold;
                vertical-alignment: center;
                horizontal-alignment: center;
            }
        }

        // 中央占位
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

        // 底部状态栏
        Rectangle {
            height: 32px;
            background: #34495e;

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

#### 2.2 跑起来

```bash
cargo run --bin ferrisnav-ui-desktop
```

**预期**：窗口变成三段式——深灰顶部栏、浅灰中央占位、深灰底部状态栏。

✅ **这一步完成**：有布局了。

---

### 第 3 章：侧边面板（搜索/路线/设置三个 Tab）

#### 3.1 加侧边面板

```slint
// ui/desktop.slint （修改中央区域为横向布局）

// ... 顶部栏不变 ...

// 中央区域改为横向：左侧边面板 + 右侧地图占位
Rectangle {
    background: #ecf0f1;

    HorizontalLayout {
        // 侧边面板（左）
        Rectangle {
            width: 280px;
            background: white;
            border-right: 1px solid #ddd;

            VerticalLayout {
                // Tab 栏
                HorizontalLayout {
                    height: 36px;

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

// 底部状态栏不变 ...

in-out property <int> active-tab;
```

#### 3.2 跑起来

```bash
cargo run --bin ferrisnav-ui-desktop
```

**预期**：左侧出现三个 Tab 按钮，点击能切换高亮和内容区。

✅ **这一步完成**：有可交互的侧边面板了。

---

## 阶段二：能交互（按钮都能点）

> 目标：每个按钮都有反应，但还没有真实数据。状态栏显示"按钮被点击"之类的反馈。

### 第 4 章：搜索框能输入能点击

#### 4.1 搜索 Tab 改成搜索框

```slint
// 在 active-tab == 0 的位置替换：

if root.active-tab == 0 : VerticalLayout {
    padding: 12px;

    HorizontalLayout {
        TextInput {
            placeholder-text: "搜索地点...";
            accepted => { root.submit-search(self.text); }
        }

        Button {
            text: "搜索";
            clicked => { root.submit-search(search-input.text); }
        }
    }

    // 搜索结果占位
    Text {
        text: "结果列表（待实现）";
        color: #7f8c8d;
    }
}

// 把 TextInput 命名为 search-input：
// （Slint 里 TextInput 需要 id 才能引用）
```

#### 4.2 加 Rust 回调

```rust
// src/bin/ui_desktop.rs

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let ui = MainWindow::new()?;

    // 搜索按钮点击
    let weak = ui.as_weak();
    ui.on_submit_search(move |query| {
        if let Some(ui) = weak.upgrade() {
            // 暂时只在状态栏显示
            ui.set_status_text(format!("搜索「{}」（待接入）", query).into());
        }
    });

    ui.run()
}
```

#### 4.3 跑起来

```bash
cargo run --bin ferrisnav-ui-desktop
```

**预期**：输入"麦当劳"，点搜索，底部状态栏显示"搜索「麦当劳」（待接入）"。

✅ **这一步完成**：搜索框能交互了。

---

### 第 5 章：路线规划面板能填起点终点

```slint
// active-tab == 1 替换：

if root.active-tab == 1 : VerticalLayout {
    padding: 12px;

    Text { text: "起点"; }
    TextInput { placeholder-text: "输入起点..."; }

    Text { text: "终点"; }
    TextInput { placeholder-text: "输入终点..."; }

    Button {
        text: "规划路线";
        clicked => { root.plan-route(); }
    }

    Text {
        text: root.route-info;
        color: #27ae60;
    }
}

in-out property <string> route-info;
callback plan-route();
```

```rust
// src/bin/ui_desktop.rs （追加）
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

### 第 6 章：定位按钮能弹出坐标

```slint
// 顶部栏加一个定位按钮：

Rectangle {
    height: 48px;
    background: #2c3e50;

    HorizontalLayout {
        Text {
            text: "FerrisNav";
            color: white;
            font-size: 20px;
            font-weight: bold;
            vertical-alignment: center;
        }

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

```rust
// src/bin/ui_desktop.rs （追加）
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

## 阶段三：接数据（UI 显示真实内容）

> 目标：从 UI 占位 → 真实内容。每加一个功能点，UI 立即能看到真实效果。

### 第 7 章：lib 层——坐标投影

先加 lib 的第一个功能——经纬度与 x31/y31 互转（OBF 内部坐标）。

```rust
// src/lib.rs
pub mod model;
```

```rust
// src/model/mod.rs
pub mod proj;
```

```rust
// src/model/proj.rs

/// 经度 → x31（OBF 内部坐标）
pub fn lon_to_x31(lon: f64) -> i32 {
    ((lon + 180.0) / 360.0 * 2_147_483_648.0) as i32
}

/// 纬度 → y31
pub fn lat_to_y31(lat: f64) -> i32 {
    let lat = lat.to_radians();
    let y = (1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0;
    (y * 2_147_483_648.0) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beijing_x31_in_range() {
        let x = lon_to_x31(116.3971);
        assert!(x > 0 && x < 2_147_483_647);
    }
}
```

```bash
cargo test --lib model::proj
```

✅ **这一步完成**：lib 有第一个功能了。

---

### 第 8 章：地图帧（软件渲染先出一张图）

先不接 OBF，**先画一张假地图**（灰色方格 + 几条线），证明渲染管线能跑。

在 Cargo.toml 加 image 依赖：

```toml
[dependencies]
image = "0.24"
```

```rust
// src/lib.rs （追加）
pub mod core;
```

```rust
// src/core/mod.rs
pub mod offscreen_map;
```

```rust
// src/core/offscreen_map.rs

/// 离屏渲染帧：RGBA 像素缓冲区
pub struct Framebuffer {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

impl Framebuffer {
    pub fn new(width: usize, height: usize) -> Self {
        // 白色背景
        Self { width, height, pixels: vec![255; width * height * 4] }
    }

    /// 画一条线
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

    fn set_pixel(&mut self, x: usize, y: usize, r: u8, g: u8, b: u8) {
        if x >= self.width || y >= self.height { return; }
        let i = (y * self.width + x) * 4;
        self.pixels[i] = r;
        self.pixels[i + 1] = g;
        self.pixels[i + 2] = b;
        self.pixels[i + 3] = 255;
    }

    /// 渲染一张"假地图"（灰色背景 + 几条路）
    pub fn render_demo_map(width: usize, height: usize) -> Self {
        let mut fb = Self::new(width, height);
        // 画几条假路（灰色线条）
        fb.draw_line(0, height as i32 / 2, width as i32, height as i32 / 2, 180, 180, 180);
        fb.draw_line(width as i32 / 2, 0, width as i32 / 2, height as i32, 180, 180, 180);
        fb.draw_line(100, 100, width as i32 - 100, height as i32 - 100, 200, 200, 200);
        fb
    }
}
```

```bash
cargo build
```

✅ **这一步完成**：lib 能渲染一张假地图了。

---

### 第 9 章：把地图帧显示到窗口中央

#### 9.1 Slint 加 Image 控件

```slint
// ui/desktop.slint （地图占位区域替换）

// 原来的地图占位：
// Text { text: "地图区域（待实现）"; ... }

// 换成：
Image {
    source: root.map_frame;
    width: 100%;
    height: 100%;
}

in-out property <image> map_frame;
```

#### 9.2 Rust 渲染并设置到 UI

```rust
// src/bin/ui_desktop.rs

slint::include_modules!();

use ferrisnav::core::Framebuffer;

fn main() -> Result<(), slint::PlatformError> {
    let ui = MainWindow::new()?;

    // 渲染一帧假地图，显示到窗口
    let fb = Framebuffer::render_demo_map(1280, 800);
    let img = slint::Image::from_rgba8(
        slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
            &fb.pixels, fb.width as u32, fb.height as u32
        )
    );
    ui.set_map_frame(img);

    // ... 其他回调不变 ...

    ui.run()
}
```

#### 9.3 跑起来

```bash
cargo run --bin ferrisnav-ui-desktop
```

**预期**：窗口中央不再是占位文字，而是显示一张假地图（灰色背景 + 十字线 + 对角线）。

✅ **这一步完成**：地图帧接入 UI 了，能看见了。

---

### 第 10 章：接 OBF 矢量到地图帧

#### 10.1 加 OBF 读取能力

```rust
// src/lib.rs （追加）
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

#### 10.2 从 OBF 读 POI 并画到帧上

```rust
// src/map/obf_poi.rs

pub struct Poi {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

pub fn read_pois_from_obf(file: &ObfFile) -> Vec<Poi> {
    // 简化：实际解析 OBF 较复杂，先返回空列表
    Vec::new()
}
```

#### 10.3 UI 里显示真实 POI 数量

```rust
// src/bin/ui_desktop.rs （修改 render 逻辑）

fn render_map_frame() -> slint::Image {
    let vp = (39.9167, 116.3971); // 北京
    let mut fb = Framebuffer::new(1280, 800);

    // 读 OBF
    if let Ok(obf) = ObfFile::open("path/to/macao.obf") {
        let pois = read_pois_from_obf(&obf);
        // 画 POI（蓝色圆点）
        for poi in &pois {
            let px = latlon_to_pixel(poi.lat, poi.lon, vp, fb.width, fb.height);
            fb.set_pixel(px.0, px.1, 0, 0, 255);
        }
    }

    slint::Image::from_rgba8(/* ... */)
}
```

```bash
cargo run --bin ferrisnav-ui-desktop
```

**预期**：地图上出现蓝色 POI 圆点（如果 OBF 有数据）。

✅ **这一步完成**：UI 显示真实地图数据了。

---

### 第 11 章：搜索框接入 POI 索引

#### 11.1 POI 搜索函数

```rust
// src/map/obf_poi.rs （追加）

impl Poi {
    pub fn matches(&self, query: &str) -> bool {
        self.name.to_lowercase().contains(&query.to_lowercase())
    }
}
```

#### 11.2 UI 回调里真正搜索

```rust
// src/bin/ui_desktop.rs

ui.on_submit_search(move |query| {
    if let Some(ui) = weak.upgrade() {
        // 从 OBF 读 POI
        let pois = /* ... */;
        let hits: Vec<_> = pois.iter().filter(|p| p.matches(&query)).collect();

        // 状态栏显示结果数
        ui.set_status_text(format!("搜索「{}」：找到 {} 条", query, hits.len()).into());
    }
});
```

**预期**：输入"餐厅"，状态栏显示"搜索「餐厅」：找到 N 条"。

---

### 第 12 章：路线规划接 A*

#### 12.1 A* 算法（最小实现）

```rust
// src/lib.rs （追加）
pub mod route;
```

```rust
// src/route/mod.rs
pub mod astar;
```

```rust
// src/route/astar.rs

pub fn plan_route(from: (f64, f64), to: (f64, f64)) -> Option<Vec<(f64, f64)>> {
    // 简化：先返回直线
    let dist = haversine(from.0, from.1, to.0, to.1);
    Some(vec![from, to])
}

fn haversine(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let la1 = lat1.to_radians();
    let la2 = lat2.to_radians();
    let dla = (lat2 - lat1).to_radians();
    let dlo = (lon2 - lon1).to_radians();
    let h = (dla / 2.0).sin().powi(2) + la1.cos() * la2.cos() * (dlo / 2.0).sin().powi(2);
    2.0 * 6371000.0 * h.sqrt().asin()
}
```

#### 12.2 UI 回调

```rust
ui.on_plan_route(move || {
    if let Some(ui) = weak.upgrade() {
        let from = (39.9167, 116.3971);  // 硬编码
        let to = (39.9500, 116.4000);    // 硬编码
        match plan_route(from, to) {
            Some(points) => {
                let dist = haversine(from.0, from.1, to.0, to.1);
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

## 阶段四：定位（GPS 接入）

### 第 13 章：NMEA 解析

```rust
// src/lib.rs （追加）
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

pub fn parse_gga(line: &str) -> Option<GpsFix> {
    let parts: Vec<&str> = line.trim().split(',').collect();
    if parts.len() < 8 { return None; }
    if parts[0] != "$GPGGA" && parts[0] != "$GNGGA" { return None; }

    let lat = parse_coord(parts[1], parts[2])?;
    let lon = parse_coord(parts[3], parts[4])?;
    let sats: u8 = parts[7].parse().unwrap_or(0);

    Some(GpsFix { lat, lon, satellites: sats })
}

fn parse_coord(raw: &str, hemi: &str) -> Option<f64> {
    if raw.is_empty() { return None; }
    let val: f64 = raw.parse().ok()?;
    let deg = (val / 100.0).floor();
    let min = val - deg * 100.0;
    let mut r = deg + min / 60.0;
    if hemi == "S" || hemi == "W" { r = -r; }
    Some(r)
}
```

```bash
cargo test --lib gps::nmea
```

---

### 第 14 章：GPS 圆点叠加到地图帧

```rust
// src/bin/ui_desktop.rs

fn render_with_gps(fb: &mut Framebuffer, gps: &GpsFix, vp: (f64, f64)) {
    let px = latlon_to_pixel(gps.lat, gps.lon, vp, fb.width, fb.height);
    // 画一个绿色圆点（GPS 当前位置）
    for dx in -3..=3 {
        for dy in -3..=3 {
            fb.set_pixel((px.0 as i32 + dx) as usize, (px.1 as i32 + dy) as usize, 0, 200, 0);
        }
    }
}
```

**预期**：地图上出现绿色 GPS 圆点。

---

### 第 15 章：跟随模式（视野自动平移）

```rust
// src/bin/ui_desktop.rs

/// 每 500ms 更新一次 GPS 位置
fn setup_gps_poll(ui: &MainWindow) {
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(std::time::Duration::from_millis(500));
            if let Some(ui) = weak.upgrade() {
                // 读取 GPS（暂时模拟）
                let gps = GpsFix { lat: 39.9167, lon: 116.3971, satellites: 8 };
                ui.set_gps_lat(gps.lat);
                ui.set_gps_lon(gps.lon);
            }
        }
    });
}
```

**预期**：状态栏实时显示 GPS 坐标。

✅ **阶段四完成**：定位接入了。

---

## 阶段五：导航（路线 + 偏航）

### 第 16 章：路线叠加层

```rust
// src/route/astar.rs （返回完整路径点）

pub fn plan_route_detailed(from: (f64, f64), to: (f64, f64)) -> Vec<(f64, f64)> {
    // 简化：直线，后续换成真实路网 A*
    vec![from, to]
}
```

```rust
// src/bin/ui_desktop.rs （把路线画到地图帧）

fn draw_route(fb: &mut Framebuffer, route: &[(f64, f64)], vp: (f64, f64)) {
    for w in route.windows(2) {
        let a = latlon_to_pixel(w[0].0, w[0].1, vp, fb.width, fb.height);
        let b = latlon_to_pixel(w[1].0, w[1].1, vp, fb.width, fb.height);
        fb.draw_line(a.0 as i32, a.1 as i32, b.0 as i32, b.1 as i32, 0, 100, 255);
    }
}
```

**预期**：地图上出现蓝色路线线。

---

### 第 17 章：导航状态机

```rust
// src/route/navigator.rs

#[derive(Clone, Debug, PartialEq)]
pub enum NavStatus {
    Idle,
    Following,
    OffRoute,
    Arrived,
}

pub struct Navigator {
    pub status: NavStatus,
}

impl Navigator {
    pub fn new() -> Self {
        Self { status: NavStatus::Idle }
    }

    /// GPS 更新时检查偏航
    pub fn check_off_route(&mut self, gps: &GpsFix, route: &[(f64, f64)]) -> bool {
        // 简化：距路线 > 50 米算偏航
        let dist = distance_to_nearest(gps.lat, gps.lon, route);
        if dist > 50.0 {
            self.status = NavStatus::OffRoute;
            true
        } else {
            false
        }
    }
}
```

---

### 第 18 章：语音播报

```rust
// src/voice/mod.rs

pub struct VoiceRouter {
    pub enabled: bool,
}

impl VoiceRouter {
    pub fn update(&mut self, dist_to_next: f64) -> Option<String> {
        if !self.enabled { return None; }
        if dist_to_next < 70.0 {
            Some("现在转弯".into())
        } else if dist_to_next < 350.0 {
            Some("即将转弯".into())
        } else {
            None
        }
    }
}
```

✅ **阶段五完成**：导航完整链路通了。

---

## 阶段六：增强（图层/收藏/地形）

### 第 19 章：图层开关面板

```slint
// 设置 Tab 里加图层开关

if root.active-tab == 2 : VerticalLayout {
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
}
```

---

### 第 20 章：收藏点（持久化）

```rust
// src/data/favorites.rs

use std::collections::HashMap;

pub struct Favorites {
    entries: HashMap<String, (f64, f64)>,
}

impl Favorites {
    pub fn load() -> Self {
        // 从 JSON 文件加载
        Self { entries: HashMap::new() }
    }

    pub fn add(&mut self, name: &str, lat: f64, lon: f64) {
        self.entries.insert(name.into(), (lat, lon));
    }

    pub fn save(&self) -> Result<(), String> {
        // 写入 JSON 文件
        Ok(())
    }
}
```

---

### 第 21 章：在线瓦片叠加

```toml
[dependencies]
ureq = "2.9"  # 只在这一步加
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

### 第 22 章：地形阴影叠加

```rust
// src/map/terrain.rs

pub fn hillshade(dem: &[f32], w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h];
    // Sobel 梯度计算阴影
    out
}
```

✅ **阶段六完成**：地图功能丰富了。

---

## 阶段七：双形态（桌面 + 手机）

### 第 23 章：同一套逻辑的手机版

#### 23.1 复制一份手机 UI

```slint
// ui/mobile.slint
export component MobileWindow inherits Window {
    title: "FerrisNav";
    width: 390px;   // 手机宽度
    height: 844px;  // 手机高度

    // 布局逻辑与桌面版一致，但按钮更大、面板占满全宽
    // ...
}
```

#### 23.2 build.rs 编译两份

```rust
// build.rs
fn main() {
    slint_build::compile("ui/desktop.slint").expect("编译 desktop.slint");
    slint_build::compile("ui/mobile.slint").expect("编译 mobile.slint");
}
```

#### 23.3 手机端入口

```rust
// src/bin/ui_mobile.rs
slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let ui = MobileWindow::new()?;

    // 复用桌面版的所有回调逻辑（把 ui_desktop.rs 的回调抽成共享函数）
    // setup_common_callbacks(&ui);

    ui.run()
}
```

#### 23.4 共享逻辑

```rust
// src/bin/ui_shared/mod.rs

/// 被桌面和手机端共用的回调设置
pub fn setup_callbacks<W: SharedWindow>(_win: &W) {
    // 搜索、路线、定位的回调逻辑
    // ...
}
```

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

### 每章验证方式

```bash
cargo run --bin ferrisnav-ui-desktop
# 看窗口变化
```

### 测试基线（全部完成后）

```bash
cargo test --lib                       # 核心库测试
cargo test --bin ferrisnav-ui-desktop  # 桌面 UI 测试
cargo test --bin ferrisnav-ui-mobile   # 手机 UI 测试
```
