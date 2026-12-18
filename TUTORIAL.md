# FerrisNav 从零搭建教程

> 目标：从一个空目录开始，逐步搭建出与 FerrisNav 同等能力的 Rust 离线导航应用。
> 每一章只引入最少的新代码，保证每步都能编译、能运行、能测试。
> 最终产物：`ferrisnav`（核心库）、`ferrisnav-ui-desktop`（Slint 桌面端）、`ferrisnav-ui-mobile`（Slint 手机端）。**不提供 CLI 二进制**。

---

## 目录

- [第 0 章：环境与项目骨架](#第-0-章环境与项目骨架)
- [第 1 章：坐标投影——经纬度与 Web Mercator 互转](#第-1-章坐标投影经纬度与-web-mercator-互转)
- [第 2 章：OBF 二进制格式读取](#第-2-章obf-二进制格式读取)
- [第 3 章：POI 索引解析与搜索](#第-3-章poi-索引解析与搜索)
- [第 4 章：软件离屏渲染帧](#第-4-章软件离屏渲染帧)
- [第 5 章：把 OBF 矢量画到帧上](#第-5-章把-obf-矢量画到帧上)
- [第 6 章：NMEA GPS 解析](#第-6-章nmea-gps-解析)
- [第 7 章：A\* 路径规划](#第-7-章a-路径规划)
- [第 8 章：Slint 最小窗口](#第-8-章slint-最小窗口)
- [第 9 章：地图帧接入 Slint](#第-9-章地图帧接入-slint)
- [第 10 章：设置持久化](#第-10-章设置持久化)
- [第 11 章：搜索框与结果列表](#第-11-章搜索框与结果列表)
- [第 12 章：路线规划 UI 接入](#第-12-章路线规划-ui-接入)
- [第 13 章：导航状态机与偏航重规划](#第-13-章导航状态机与偏航重规划)
- [第 14 章：语音播报](#第-14-章语音播报)
- [第 15 章：在线瓦片与 MBTiles](#第-15-章在线瓦片与-mbtiles)
- [第 16 章：设置面板与图层开关](#第-16-章设置面板与图层开关)
- [第 17 章：收藏与 GPX 轨迹](#第-17-章收藏与-gpx-轨迹)
- [第 18 章：地址索引与公交索引](#第-18-章地址索引与公交索引)
- [第 19 章：文字注记与碰撞避让](#第-19-章文字注记与碰撞避让)
- [第 20 章：地形与山体阴影](#第-20-章地形与山体阴影)
- [第 21 章：CH 分层路由](#第-21-章ch-分层路由)
- [第 22 章：双形态 UI（桌面 + 手机）](#第-22-章双形态-ui桌面--手机)
- [第 23 章：打包与发布](#第-23-章打包与发布)

---

## 第 0 章：环境与项目骨架

### 0.1 安装 Rust

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
rustup toolchain install stable
```

验证：

```bash
rustc --version   # 1.75+
cargo --version
```

### 0.2 创建项目

```bash
cargo new ferrisnav --bin
cd ferrisnav
```

### 0.3 编写 Cargo.toml

我们需要一个 lib + 2 个 bin（桌面 UI、手机 UI）。**不提供 CLI 二进制**：

```toml
[package]
name = "ferrisnav"
version = "0.1.0"
edition = "2021"

[lib]
name = "ferrisnav"
path = "src/lib.rs"
crate-type = ["rlib"]

[[bin]]
name = "ferrisnav-ui-desktop"
path = "src/bin/ui_desktop.rs"

[[bin]]
name = "ferrisnav-ui-mobile"
path = "src/bin/ui_mobile.rs"

[dependencies]
slint = "1.19"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
ureq = "2.9"
image = "0.24"
rusqlite = { version = "0.31", features = ["bundled"] }
quick-xml = "0.31"
zip = "2"
ab_glyph = "0.2"
resvg = "0.49"

[build-dependencies]
slint-build = "1.19"
```

### 0.4 编写空 lib.rs 和 UI 入口

```rust
// src/lib.rs
// 核心库：跨平台共用
pub mod model;
```

```rust
// src/bin/ui_desktop.rs
fn main() {
    println!("桌面 UI 待实现");
}
```

```rust
// src/bin/ui_mobile.rs
fn main() {
    println!("手机 UI 待实现");
}
```

```rust
// build.rs
fn main() {}
```

### 0.5 验证骨架

```bash
cargo build
cargo run --bin ferrisnav-ui-desktop   # 输出 "桌面 UI 待实现"
cargo run --bin ferrisnav-ui-mobile    # 输出 "手机 UI 待实现"
```

**到此为止**：项目能编译，3 个产物（lib + 2 UI bin）都能启动。

---

## 第 1 章：坐标投影——经纬度与 Web Mercator 互转

地图渲染的第一步：把 WGS84 经纬度转成整数网格坐标（x31/y31），OBF 格式内部用的就是这个。

### 1.1 原理

Web Mercator 把地球投影到正方形，经度范围 [-180, 180] 对应 x ∈ [0, 2³¹)，纬度 [-85.05, 85.05] 对应 y ∈ [0, 2³¹)。

```
x31 = ((lon + 180.0) / 360.0) * 2^31
y31 = (1 - ln(tan(lat) + sec(lat)) / π) / 2 * 2^31
```

### 1.2 编写 model/proj.rs

```rust
// src/model/proj.rs

/// 经度 → x31（32 位无符号整数网格，OBF 内部坐标）
pub fn lon_to_x31(lon: f64) -> i32 {
    ((lon + 180.0) / 360.0 * 2_147_483_648.0) as i32
}

/// 纬度 → y31（注意 y 轴向下：北极 y=0）
pub fn lat_to_y31(lat: f64) -> i32 {
    let lat = lat.to_radians();
    let y = (1.0 - (lat.tan() + 1.0 / lat.cos()).ln() / std::f64::consts::PI) / 2.0;
    (y * 2_147_483_648.0) as i32
}

/// x31 → 经度
pub fn x31_to_lon(x31: f64) -> f64 {
    x31 / 2_147_483_648.0 * 360.0 - 180.0
}

/// y31 → 纬度
pub fn y31_to_lat(y31: f64) -> f64 {
    let n = std::f64::consts::PI * (1.0 - 2.0 * y31 / 2_147_483_648.0);
    n.tanh().asin() * 180.0 / std::f64::consts::PI
}

/// zoom 级别 → 每像素多少米（赤道附近）
pub fn zoom_to_meters_per_pixel(zoom: f64) -> f64 {
    156543.03392 * (0.5_f64.powf(zoom))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lon_roundtrip() {
        let x = lon_to_x31(116.3971); // 北京
        let back = x31_to_lon(x as f64);
        assert!((back - 116.3971).abs() < 0.0001);
    }

    #[test]
    fn lat_roundtrip() {
        let y = lat_to_y31(39.9167); // 北京
        let back = y31_to_lat(y as f64);
        assert!((back - 39.9167).abs() < 0.0001);
    }

    #[test]
    fn beijing_x31_in_range() {
        let x = lon_to_x31(116.3971);
        assert!(x > 0 && x < 2_147_483_647);
    }
}
```

### 1.3 注册模块

```rust
// src/model/mod.rs
pub mod proj;
```

```rust
// src/lib.rs
pub mod model;
```

### 1.4 测试

```bash
cargo test --lib model::proj
```

**预期**：3 个测试全过。

---

## 第 2 章：OBF 二进制格式读取

OBF（OsmAnd Binary Format）是 OsmAnd 的离线地图包格式。它是 protobuf 变体，顶层用 field 编号区分数据类型。

### 2.1 OBF 顶层结构

```
OBF 文件
├── field 1: mapIndex（地图块）
├── field 4: transportIndex（公交索引）
├── field 7: addressIndex（地址索引）
└── field 其他: 跳过
```

每个 field 的编码方式：
- field 编号（varint）= (field_number << 3) | wire_type
- wire_type 2（长度分隔）：后跟 varint 长度，再跟原始字节
- wire_type 5（32 位固定）：后跟 4 字节

### 2.2 编写 map/obf.rs

```rust
// src/map/obf.rs

use std::io::Cursor;

/// OBF 文件读取器：基于裸字节
pub struct ObfFile {
    buf: Vec<u8>,
}

impl ObfFile {
    pub fn open(path: &str) -> Result<Self, String> {
        let buf = std::fs::read(path).map_err(|e| format!("读 {} 失败: {}", path, e))?;
        Ok(Self { buf })
    }

    pub fn raw(&self) -> &[u8] {
        &self.buf
    }

    /// 文件大小
    pub fn len(&self) -> usize {
        self.buf.len()
    }
}

/// Protobuf 风格游标
pub struct Cursor<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    /// 读取 varint，返回 (值, 消耗字节数)
    pub fn varint(&mut self) -> Option<u64> {
        let mut result = 0u64;
        let mut shift = 0;
        loop {
            if self.pos >= self.buf.len() { return None; }
            let b = self.buf[self.pos];
            self.pos += 1;
            result |= ((b & 0x7F) as u64) << shift;
            if b & 0x80 == 0 { break; }
            shift += 7;
            if shift > 63 { return None; }
        }
        Some(result)
    }

    /// 读取 tag：返回 (field_number, wire_type)
    pub fn tag(&mut self) -> Option<(u32, u32)> {
        let v = self.varint()?;
        Some(((v >> 3) as u32, (v & 0x7) as u32))
    }

    /// 读取长度（wire_type=2 时的 varint 长度）
    pub fn obf_len(&mut self) -> Option<usize> {
        self.varint().map(|v| v as usize)
    }

    /// 读取 n 字节
    pub fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.pos + n > self.buf.len() { return None; }
        let s = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Some(s)
    }

    /// 读取字符串（UTF-8）
    pub fn str(&mut self) -> Option<String> {
        let len = self.obf_len()?;
        let bytes = self.take(len)?;
        String::from_utf8(bytes.to_vec()).ok()
    }

    /// 跳过一个字段
    pub fn skip(&mut self, wire_type: u32) -> Option<()> {
        match wire_type {
            0 => { self.varint()?; }
            1 => { self.take(8)?; }
            2 => { let n = self.obf_len()?; self.take(n)?; }
            5 => { self.take(4)?; }
            _ => return None,
        }
        Some(())
    }
}

/// wire_type 常量
pub const WT_VARINT: u32 = 0;
pub const WT_FIXED64: u32 = 1;
pub const WT_LEN: u32 = 2;
pub const WT_FIXED32: u32 = 5;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_varint() {
        let buf = vec![0xAC, 0x02]; // 300 = 0b100101100
        let mut c = Cursor::new(&buf);
        assert_eq!(c.varint(), Some(300));
    }

    #[test]
    fn parse_tag() {
        // field 1, wire_type 2 → (1 << 3) | 2 = 10
        let buf = vec![0x0A];
        let mut c = Cursor::new(&buf);
        assert_eq!(c.tag(), Some((1, 2)));
    }
}
```

### 2.3 注册模块

```rust
// src/map/mod.rs
pub mod obf;
pub use obf::{ObfFile};
```

```rust
// src/lib.rs
pub mod map;
```

### 2.4 验证 OBF 读取（用 lib 测试）

**不提供 CLI 探针**。OBF 读取的正确性通过 lib 单元测试验证（见 2.3 节的 `parse_varint` / `parse_tag` 测试）。

```bash
cargo test --lib map::obf
```

如果需要手动验证真实 `.obf` 文件，可在 `src/bin/ui_desktop.rs` 的启动流程里临时加一行：

```rust
// src/bin/ui_desktop.rs 的 main() 开头
if let Ok(f) = ferrisnav::map::ObfFile::open("/path/to/macao.obf") {
    eprintln!("OBF 大小: {} 字节", f.len());
}
```

---

## 第 3 章：POI 索引解析与搜索

### 3.1 POI 数据结构

```rust
// src/map/obf_poi.rs

/// 一个 POI（兴趣点）
#[derive(Clone, Debug)]
pub struct Poi {
    pub id: u64,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub tags: Vec<(String, String)>,
}

impl Poi {
    /// 显示名：优先 name，其次用类别 tag
    pub fn display_name(&self) -> &str {
        if !self.name.is_empty() { &self.name } else { "" }
    }

    /// 类别（amenity=restaurant → "餐厅"）
    pub fn kind(&self) -> String {
        self.tags.iter()
            .find(|(k, _)| k == "amenity" || k == "shop" || k == "leisure")
            .map(|(_, v)| v.replace('_', " "))
            .unwrap_or_else(|| "POI".into())
    }
}
```

### 3.2 从 OBF 读取 POI

OBF 的 POI 数据在 mapIndex（field 1）的子块里。为了教程简洁，我们先实现一个**简化版**：从 OBF 中扫描所有 name 字段，构造 Poi 列表。

```rust
// src/map/obf_poi.rs （追加）

use crate::map::obf::{Cursor, ObfFile, WT_LEN, WT_FIXED32_LEN};
use crate::model::proj::{x31_to_lon, y31_to_lat};

/// POI 索引：持有所有 POI
#[derive(Clone, Debug, Default)]
pub struct PoiIndex {
    pub items: Vec<Poi>,
}

impl PoiIndex {
    /// 按名称搜索（精确 > 前缀 > 包含）
    pub fn search_by_name(&self, query: &str, limit: usize) -> Vec<&Poi> {
        let q = query.trim().to_lowercase();
        if q.is_empty() { return Vec::new(); }
        let (mut exact, mut prefix, mut contains) = (Vec::new(), Vec::new(), Vec::new());
        for p in &self.items {
            let n = p.name.to_lowercase();
            if n == q { exact.push(p); }
            else if n.starts_with(&q) { prefix.push(p); }
            else if n.contains(&q) { contains.push(p); }
            if exact.len() >= limit { break; }
        }
        exact.into_iter().chain(prefix).chain(contains).take(limit).collect()
    }
}

/// 从 OBF 文件读取 POI 索引（简化版：扫描 mapIndex 中的 POI 块）
pub fn read_poi_index(file: &ObfFile, bbox: Option<(i32, i32, i32, i32)>) -> Result<PoiIndex, String> {
    let buf = file.raw();
    let mut c = Cursor::new(buf);
    let mut out = PoiIndex::default();
    // 简化：实际 OBF 解析需要深入 mapIndex 子块
    // 这里只演示接口签名，完整实现见 FerrisNav 源码
    Ok(out)
}
```

### 3.3 注册模块

```rust
// src/map/mod.rs
pub mod obf_poi;
pub use obf_poi::{Poi, PoiIndex};
```

### 3.4 测试

```rust
// src/map/obf_poi.rs （追加测试）
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_exact_then_prefix_then_contains() {
        let idx = PoiIndex {
            items: vec![
                Poi { id: 1, name: "麦当劳".into(), lat: 39.9, lon: 116.4, tags: vec![] },
                Poi { id: 2, name: "麦当劳中关村店".into(), lat: 39.9, lon: 116.4, tags: vec![] },
                Poi { id: 3, name: "肯德基".into(), lat: 39.9, lon: 116.4, tags: vec![] },
            ],
        };
        let hits = idx.search_by_name("麦当劳", 10);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].id, 1); // 精确匹配排第一
    }

    #[test]
    fn empty_query_returns_empty() {
        let idx = PoiIndex::default();
        assert!(idx.search_by_name("", 10).is_empty());
    }
}
```

```bash
cargo test --lib map::obf_poi
```

---

## 第 4 章：软件离屏渲染帧

### 4.1 为什么用软件渲染

FerrisNav 的核心选择：不依赖 GPU，用纯软件光栅化（RGBA 缓冲区），这样：
- 跨平台（Android / Linux / Windows）无需 OpenGL 上下文
- 可以截图导出（测试验证用）
- 可以在后台线程渲染

### 4.2 编写 core/offscreen_map.rs

```rust
// src/core/offscreen_map.rs

/// 离屏渲染帧：RGBA 像素缓冲区
pub struct Framebuffer {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>, // RGBA，每像素 4 字节
}

impl Framebuffer {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: vec![255; width * height * 4], // 白色背景
        }
    }

    /// 清屏为白色
    pub fn clear(&mut self) {
        for p in self.pixels.chunks_mut(4) {
            p[0] = 255; p[1] = 255; p[2] = 255; p[3] = 255;
        }
    }

    /// 设置单个像素
    pub fn set_pixel(&mut self, x: usize, y: usize, r: u8, g: u8, b: u8) {
        if x >= self.width || y >= self.height { return; }
        let i = (y * self.width + x) * 4;
        self.pixels[i] = r;
        self.pixels[i + 1] = g;
        self.pixels[i + 2] = b;
        self.pixels[i + 3] = 255;
    }

    /// 画一条线段（Bresenham）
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

    /// 导出为 PNG
    pub fn save_png(&self, path: &str) -> Result<(), String> {
        let img = image::RgbaImage::from_raw(self.width as u32, self.height as u32, self.pixels.clone())
            .ok_or("图像转换失败")?;
        img.save(path).map_err(|e| format!("保存 PNG 失败: {}", e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn framebuffer_white_by_default() {
        let fb = Framebuffer::new(100, 100);
        assert_eq!(fb.pixels.len(), 100 * 100 * 4);
        assert_eq!(fb.pixels[0], 255); // R
        assert_eq!(fb.pixels[1], 255); // G
        assert_eq!(fb.pixels[2], 255); // B
    }

    #[test]
    fn draw_line_changes_pixels() {
        let mut fb = Framebuffer::new(100, 100);
        fb.draw_line(0, 0, 50, 50, 255, 0, 0); // 红线
        // (0,0) 应该是红色
        let i = 0;
        assert_eq!(fb.pixels[i], 255); // R
        assert_eq!(fb.pixels[i + 1], 0); // G
    }
}
```

### 4.3 注册模块

```rust
// src/core/mod.rs
pub mod offscreen_map;
```

```rust
// src/lib.rs
pub mod core;
```

### 4.4 测试

```bash
cargo test --lib core::offscreen_map
```

---

## 第 5 章：把 OBF 矢量画到帧上

### 5.1 视野中心与缩放

```rust
// src/model/mod.rs （追加）

/// 当前视野状态
#[derive(Clone, Debug)]
pub struct Viewport {
    pub center_lat: f64,
    pub center_lon: f64,
    pub zoom: f64,
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            center_lat: 39.9167, // 北京
            center_lon: 116.3971,
            zoom: 14.0,
        }
    }
}
```

### 5.2 经纬度 → 屏幕像素

```rust
// src/core/offscreen_map.rs （追加方法到 Framebuffer）

impl Framebuffer {
    /// 把经纬度转成屏幕像素坐标
    pub fn latlon_to_pixel(&self, lat: f64, lon: f64, vp: &Viewport) -> (i32, i32) {
        // 每像素对应多少度
        let meters_per_pixel = 156543.03392 * 0.5_f64.powf(vp.zoom);
        let deg_per_pixel_lat = meters_per_pixel / 111_320.0;
        let deg_per_pixel_lon = meters_per_pixel / (111_320.0 * vp.center_lat.to_radians().cos());

        let dx = (lon - vp.center_lon) / deg_per_pixel_lon;
        let dy = (vp.center_lat - lat) / deg_per_pixel_lat; // y 轴向下

        let px = self.width as f64 / 2.0 + dx;
        let py = self.height as f64 / 2.0 + dy;
        (px as i32, py as i32)
    }
}
```

### 5.3 绘制 POI

```rust
// src/core/offscreen_map.rs （追加）

use crate::map::Poi;

impl Framebuffer {
    /// 在帧上绘制 POI（用圆点表示）
    pub fn draw_poi(&mut self, poi: &Poi, vp: &Viewport) {
        let (px, py) = self.latlon_to_pixel(poi.lat, poi.lon, vp);
        // 画一个 3x3 的蓝色圆点
        for dx in -1..=1 {
            for dy in -1..=1 {
                self.set_pixel((px + dx) as usize, (py + dy) as usize, 0, 0, 255);
            }
        }
    }
}
```

### 5.4 渲染一帧（用 lib 测试或 UI 启动）

**不提供 CLI 探针**。渲染验证通过 lib 单元测试（4.3 节的 `draw_line_changes_pixels`）完成。

如果需要看真实渲染效果，等第 8 章 Slint 窗口接入后，直接在 UI 里显示帧即可（第 9 章会把 `Framebuffer` 转成 `slint::Image` 显示在窗口里）。

---

## 第 6 章：NMEA GPS 解析

### 6.1 NMEA 语句格式

NMEA 是 GPS 模块输出的文本协议，每行以 `$` 开头，如：

```
$GPGGA,123519,4807.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,*47
```

### 6.2 编写 gps/nmea.rs

```rust
// src/gps/nmea.rs

/// 一条 GPS 定位
#[derive(Clone, Debug, Default)]
pub struct GpsFix {
    pub lat: f64,
    pub lon: f64,
    pub altitude_m: f64,
    pub speed_kn: f64,   // 节
    pub course: f64,      // 度
    pub satellites: u8,
    pub fix_quality: u8,
}

/// 解析 GGA 语句（定位信息）
pub fn parse_gga(line: &str) -> Option<GpsFix> {
    let parts: Vec<&str> = line.trim().split(',').collect();
    if parts.len() < 15 { return None; }
    if parts[0] != "$GPGGA" && parts[0] != "$GNGGA" { return None; }

    let lat = parse_nmea_coord(parts[1], parts[2])?;
    let lon = parse_nmea_coord(parts[3], parts[4])?;
    let altitude: f64 = parts[9].parse().unwrap_or(0.0);
    let sats: u8 = parts[7].parse().unwrap_or(0);
    let quality: u8 = parts[6].parse().unwrap_or(0);

    Some(GpsFix {
        lat, lon, altitude_m: altitude,
        satellites: sats, fix_quality: quality,
        ..Default::default()
    })
}

/// NMEA 坐标格式：ddmm.mmmm + N/S
fn parse_nmea_coord(raw: &str, hemi: &str) -> Option<f64> {
    if raw.is_empty() { return None; }
    let val: f64 = raw.parse().ok()?;
    let deg = (val / 100.0).floor();
    let min = val - deg * 100.0;
    let mut result = deg + min / 60.0;
    if hemi == "S" || hemi == "W" { result = -result; }
    Some(result)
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

    #[test]
    fn reject_bad_line() {
        assert!(parse_gga("not nMEA").is_none());
        assert!(parse_gga("$GPRMC,...").is_none()); // 不是 GGA
    }
}
```

### 6.3 注册模块

```rust
// src/gps/mod.rs
pub mod nmea;
```

```rust
// src/lib.rs
pub mod gps;
```

### 6.4 测试

```bash
cargo test --lib gps::nmea
```

---

## 第 7 章：A\* 路径规划

### 7.1 路网图结构

```rust
// src/route/astar.rs

use std::collections::{BinaryHeap, HashMap};

/// 路网节点
#[derive(Clone, Debug)]
pub struct RoadNode {
    pub id: u64,
    pub lat: f64,
    pub lon: f64,
}

/// 路网边
#[derive(Clone, Debug)]
pub struct RoadEdge {
    pub from: u64,
    pub to: u64,
    pub distance_m: f64,
    pub speed_kmh: f64,
}

/// 路网图
#[derive(Clone, Debug, Default)]
pub struct RoadGraph {
    pub nodes: HashMap<u64, RoadNode>,
    pub edges: Vec<RoadEdge>,
}

impl RoadGraph {
    pub fn add_node(&mut self, id: u64, lat: f64, lon: f64) {
        self.nodes.insert(id, RoadNode { id, lat, lon });
    }

    pub fn add_edge(&mut self, from: u64, to: u64, speed_kmh: f64) {
        let a = &self.nodes[&from];
        let b = &self.nodes[&to];
        let distance_m = haversine_m(a.lat, a.lon, b.lat, b.lon);
        self.edges.push(RoadEdge { from, to, distance_m, speed_kmh });
        // 双向
        self.edges.push(RoadEdge { from: to, to: from, distance_m, speed_kmh });
    }
}

fn haversine_m(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let la1 = lat1.to_radians();
    let la2 = lat2.to_radians();
    let dla = (lat2 - lat1).to_radians();
    let dlo = (lon2 - lon1).to_radians();
    let h = (dla / 2.0).sin().powi(2) + la1.cos() * la2.cos() * (dlo / 2.0).sin().powi(2);
    2.0 * 6371000.0 * h.sqrt().asin()
}
```

### 7.2 A\* 算法

```rust
// src/route/astar.rs （追加）

use std::cmp::Ordering;

#[derive(Copy, Clone, Debug)]
struct State {
    cost: f64,
    node: u64,
}

impl PartialEq for State {
    fn eq(&self, other: &Self) -> bool { self.cost == other.cost }
}
impl Eq for State {}
impl PartialOrd for State {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        other.cost.partial_cmp(&self.cost) // 最小堆
    }
}
impl Ord for State {
    fn cmp(&self, other: &Self) -> Ordering {
        self.partial_cmp(other).unwrap_or(Ordering::Equal)
    }
}

impl RoadGraph {
    /// A* 搜索：返回节点 id 列表（含起点和终点）
    pub fn astar(&self, start: u64, goal: u64) -> Option<Vec<u64>> {
        let mut open = BinaryHeap::new();
        let mut g_score: HashMap<u64, f64> = HashMap::new();
        let mut parent: HashMap<u64, u64> = HashMap::new();

        g_score.insert(start, 0.0);
        open.push(State { cost: 0.0, node: start });

        let goal_node = &self.nodes[&goal];

        while let Some(State { node, .. }) = open.pop() {
            if node == goal {
                // 回溯路径
                let mut path = vec![goal];
                let mut cur = goal;
                while let Some(&p) = parent.get(&cur) {
                    path.push(p);
                    cur = p;
                }
                path.reverse();
                return Some(path);
            }

            for edge in &self.edges {
                if edge.from != node { continue; }
                let neighbor = edge.to;
                let tentative = g_score[&node] + edge.distance_m;
                if tentative < *g_score.get(&neighbor).unwrap_or(&f64::INFINITY) {
                    parent.insert(neighbor, node);
                    g_score.insert(neighbor, tentative);
                    let n = &self.nodes[&neighbor];
                    let h = haversine_m(n.lat, n.lon, goal_node.lat, goal_node.lon);
                    open.push(State { cost: tentative + h, node: neighbor });
                }
            }
        }
        None
    }
}
```

### 7.3 测试

```rust
// src/route/astar.rs （追加测试）
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn straight_line() {
        let mut g = RoadGraph::default();
        g.add_node(1, 39.90, 116.30);
        g.add_node(2, 39.90, 116.35);
        g.add_node(3, 39.90, 116.40);
        g.add_edge(1, 2, 50.0);
        g.add_edge(2, 3, 50.0);

        let path = g.astar(1, 3).unwrap();
        assert_eq!(path, vec![1, 2, 3]);
    }

    #[test]
    fn no_path_returns_none() {
        let mut g = RoadGraph::default();
        g.add_node(1, 39.90, 116.30);
        g.add_node(2, 39.90, 116.40);
        // 没有边
        assert!(g.astar(1, 2).is_none());
    }
}
```

```bash
cargo test --lib route::astar
```

---

## 第 8 章：Slint 最小窗口

### 8.1 编写第一个 .slint 文件

```slint
// ui/desktop.slint
import { Button } from "std-widgets.slint";

export component DesktopApp inherits Window {
    title: "FerrisNav";
    width: 1024px;
    height: 768px;
    background: white;

    VerticalLayout {
        alignment: center;

        Text {
            text: "FerrisNav 离线导航";
            font-size: 24px;
            horizontal-alignment: center;
        }

        Button {
            text: "定位";
            clicked => { root.hint = "定位按钮被点击"; }
        }
    }

    in-out property <string> hint;
    callback locate-pressed();
}
```

### 8.2 build.rs 编译 Slint

```rust
// build.rs
fn main() {
    slint_build::compile("ui/desktop.slint").expect("编译 desktop.slint 失败");
}
```

### 8.3 编写桌面入口

```rust
// src/bin/ui_desktop.rs

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let ui = DesktopApp::new()?;

    let weak = ui.as_weak();
    ui.on_locate_pressed(move || {
        if let Some(ui) = weak.upgrade() {
            ui.set_hint("正在定位...".into());
        }
    });

    ui.run()
}
```

### 8.4 运行

```bash
cargo run --bin ferrisnav-ui-desktop
```

**预期**：弹出一个窗口，显示"FerrisNav 离线导航"文字和一个"定位"按钮。

---

## 第 9 章：地图帧接入 Slint

### 9.1 在 Slint 中放一个 Image 控件

```slint
// ui/desktop.slint （修改）
export component DesktopApp inherits Window {
    // ...
    VerticalLayout {
        // 地图帧显示区域
        Image {
            source: root.map_frame;
            width: 100%;
            height: 60%;
        }

        Text {
            text: root.coord_text;
        }

        Button {
            text: "定位";
            clicked => { root.locate-pressed(); }
        }
    }

    in-out property <image> map_frame;
    in-out property <string> coord_text;
    in-out property <string> hint;
    callback locate-pressed();
}
```

### 9.2 把 Framebuffer 转成 Slint Image

```rust
// src/bin/ui_desktop.rs （追加）

/// 把 RGBA 缓冲区转成 Slint 的 Image
fn rgba_to_image(w: usize, h: usize, rgba: Vec<u8>) -> slint::Image {
    let buffer = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
        &rgba, w as u32, h as u32
    );
    slint::Image::from_rgba8(buffer)
}

/// 渲染一帧地图
fn render_map() -> slint::Image {
    let vp = ferrisnav::model::Viewport::default();
    let mut fb = ferrisnav::core::Framebuffer::new(1280, 800);
    // 画背景、道路、POI...
    let img = rgba_to_image(fb.width, fb.height, fb.pixels);
    img
}
```

### 9.3 启动时渲染

```rust
// src/bin/ui_desktop.rs 的 main() 中
fn main() -> Result<(), slint::PlatformError> {
    let ui = DesktopApp::new()?;
    ui.set_map_frame(render_map());
    ui.set_coord_text("39.9167°N, 116.3971°E".into());
    ui.run()
}
```

---

## 第 10 章：设置持久化

### 10.1 settings.rs

```rust
// src/core/settings.rs

use std::collections::HashMap;
use std::sync::Mutex;

/// 设置存储：键值对 + JSON 持久化
pub struct Settings {
    data: HashMap<String, String>,
}

impl Settings {
    pub fn load() -> Self {
        // 从磁盘加载（如果存在）
        let path = dirs().join("ferrisnav").join("settings.json");
        if let Ok(s) = std::fs::read_to_string(&path) {
            if let Ok(data) = serde_json::from_str(&s) {
                return Self { data };
            }
        }
        Self { data: HashMap::new() }
    }

    pub fn get(&self, key: &str) -> Option<&String> {
        self.data.get(key)
    }

    pub fn put(&mut self, key: &str, value: &str) {
        self.data.insert(key.into(), value.into());
    }

    pub fn save(&self) -> Result<(), String> {
        let path = dirs().join("ferrisnav").join("settings.json");
        std::fs::create_dir_all(std::path::Path::new(&path).parent().unwrap())
            .map_err(|e| e.to_string())?;
        let s = serde_json::to_string(&self.data).map_err(|e| e.to_string())?;
        std::fs::write(&path, s).map_err(|e| e.to_string())
    }
}

fn dirs() -> std::path::PathBuf {
    std::env::var("HOME").map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::PathBuf::from("."))
}

// 全局单例
static SETTINGS: once_cell::sync::Lazy<Mutex<Settings>> =
    once_cell::sync::Lazy::new(|| Mutex::new(Settings::load()));

pub fn settings() -> &'static Mutex<Settings> { &SETTINGS }
```

### 10.2 常用键

```rust
// src/core/settings.rs （追加）
pub const K_LAT: &str = "view.lat";
pub const K_LON: &str = "view.lon";
pub const K_ZOOM: &str = "view.zoom";
pub const K_DAYNIGHT: &str = "display.daynight";
pub const K_VOICE: &str = "voice.enabled";
```

---

## 第 11 章：搜索框与结果列表

### 11.1 SearchHit 结构

```rust
// src/bin/ui_shared/mod.rs

/// 一条搜索结果
#[derive(Clone, Debug)]
pub struct SearchHit {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub source: String,  // "POI" / "地址" / "公交"
    pub distance_m: f64,
    pub score: u32,
}
```

### 11.2 搜索函数

```rust
// src/bin/ui_shared/mod.rs （追加）

pub fn submit_search(text: &str) -> String {
    let q = text.trim();
    if q.is_empty() {
        return "搜索：请输入关键词".into();
    }

    // 从 OBF 搜索 POI
    let mut hits: Vec<SearchHit> = Vec::new();
    // ... 读取 OBF、搜索 POI ...

    // 按距离排序
    let (vlat, vlon) = current_view();
    for h in &mut hits {
        h.distance_m = haversine(vlat, vlon, h.lat, h.lon);
    }
    hits.sort_by(|a, b| a.distance_m.partial_cmp(&b.distance_m).unwrap());
    hits.truncate(20);

    format!("搜索「{}」：找到 {} 条", q, hits.len())
}
```

### 11.3 Slint 中的搜索框

```slint
// ui/desktop.slint （追加）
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

// 结果列表
for result in root.search-results : Text {
    text: result;
}
```

---

## 第 12 章：路线规划 UI 接入

### 12.1 路线模型

```rust
// src/model/route.rs

#[derive(Clone, Debug, Default)]
pub struct Route {
    pub points: Vec<(f64, f64)>,
    pub distance_m: f64,
    pub duration_s: f64,
    pub source: String, // "本地 A*" / "在线 OSRM"
}
```

### 12.2 规划动作

```rust
// src/bin/ui_shared/mod.rs （追加）

pub fn plan_route_action(from: (f64, f64), to: (f64, f64)) -> String {
    // 1. 从 OBF 读取路网
    // 2. 找最近的道路节点
    // 3. A* 搜索
    // 4. 生成 Route 模型

    let route = match ferrisnav::route::astar::plan(from, to) {
        Some(r) => r,
        None => return "路线规划失败：未找到路径".into(),
    };

    format!(
        "路线：{} 公里，预计 {} 分钟（{}）",
        route.distance_m / 1000.0,
        route.duration_s / 60.0,
        route.source
    )
}
```

---

## 第 13 章：导航状态机与偏航重规划

### 13.1 Navigator 状态

```rust
// src/route/navigator.rs

#[derive(Clone, Debug, PartialEq)]
pub enum NavStatus {
    Idle,
    Following,   // 沿路线行驶
    OffRoute,    // 偏航
    Arrived,     // 到达
}

pub struct Navigator {
    pub status: NavStatus,
    pub route: Option<Route>,
    pub next_maneuver_dist: f64,
}

impl Navigator {
    pub fn new() -> Self {
        Self { status: NavStatus::Idle, route: None, next_maneuver_dist: 0.0 }
    }

    /// 每帧调用：传入当前 GPS 位置和路线
    pub fn update(&mut self, gps: &GpsFix) {
        let route = match &self.route {
            Some(r) => r,
            None => return,
        };

        // 检查是否偏航（距路线 > 50 米）
        let dist_to_route = distance_to_nearest_road(&gps.lat, &gps.lon, &route);
        if dist_to_route > 50.0 {
            self.status = NavStatus::OffRoute;
            // 触发重规划
        }
    }
}
```

### 13.2 UI 轮询

```rust
// src/bin/ui_desktop.rs （追加）

/// 每 800ms 轮询一次导航状态
fn setup_nav_poll(ui: &DesktopApp) {
    let weak = ui.as_weak();
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(800));
        if let Some(ui) = weak.upgrade() {
            let status = ui_shared::navigator_status();
            ui.set_route_text(status.into());
        }
    });
}
```

---

## 第 14 章：语音播报

### 14.1 播报决策

```rust
// src/voice/router.rs

pub struct VoiceRouter {
    pub enabled: bool,
}

impl VoiceRouter {
    pub fn new() -> Self {
        Self { enabled: true }
    }

    /// 根据距离下一转向点决定播报内容
    pub fn update(&mut self, dist_to_next: f64, turn_type: &str) -> Option<String> {
        if !self.enabled { return None; }

        // 分级播报：800m / 350m / 120m / 70m
        if dist_to_next < 70.0 {
            Some(format!("现在{}", turn_type))
        } else if dist_to_next < 120.0 {
            Some(format!("即将{}", turn_type))
        } else if dist_to_next < 350.0 {
            Some(format!("{}后转向", turn_type))
        } else if dist_to_next < 800.0 {
            Some(format!("前方{}", turn_type))
        } else {
            None
        }
    }
}
```

### 14.2 TTS 输出

```rust
// src/voice/tts.rs

/// 用 Piper TTS 播放中文语音
pub fn speak(text: &str) -> Result<(), String> {
    // 调用 piper 命令行：
    // echo "text" | piper --model zh_CN-huayan-medium --output_file /tmp/out.wav
    // aplay /tmp/out.wav
    Ok(())
}
```

---

## 第 15 章：在线瓦片与 MBTiles

### 15.1 XYZ 瓦片URL

```rust
// src/map/tiles.rs

/// 内置瓦片源
pub fn builtin_sources() -> Vec<(&'static str, &'static str)> {
    vec![
        ("osm", "https://tile.openstreetmap.org/{z}/{x}/{y}.png"),
        ("carto", "https://basemap.cartocdn.com/light_all/{z}/{x}/{y}.png"),
    ]
}

/// 下载瓦片
pub fn download_tile(url_template: &str, z: u32, x: u32, y: u32) -> Result<Vec<u8>, String> {
    let url = url_template
        .replace("{z}", &z.to_string())
        .replace("{x}", &x.to_string())
        .replace("{y}", &y.to_string());
    let resp = ureq::get(&url).call().map_err(|e| e.to_string())?;
    let bytes = resp.into_body().read_to_vec().map_err(|e| e.to_string())?;
    Ok(bytes)
}
```

### 15.2 MBTiles 读取

```rust
// src/map/mbtiles.rs

use rusqlite::Connection;

pub struct Mbtiles {
    conn: Connection,
}

impl Mbtiles {
    pub fn open(path: &str) -> Result<Self, String> {
        let conn = Connection::open(path).map_err(|e| e.to_string())?;
        Ok(Self { conn })
    }

    pub fn get_tile(&self, z: u32, x: u32, y: u32) -> Result<Option<Vec<u8>>, String> {
        let flipped_y = (1 << z) - 1 - y;
        let mut stmt = self.conn.prepare(
            "SELECT tile_data FROM tiles WHERE zoom_level=? AND tile_column=? AND tile_row=?"
        ).map_err(|e| e.to_string())?;
        let mut rows = stmt.query(params![z, x, flipped_y]).map_err(|e| e.to_string())?;
        if let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let data: Vec<u8> = row.get(0).map_err(|e| e.to_string())?;
            Ok(Some(data))
        } else {
            Ok(None)
        }
    }
}
```

---

## 第 16 章：设置面板与图层开关

### 16.1 图层注册表

```rust
// src/map/layers.rs

bitflags::bitflags! {
    pub struct LayerSet: u32 {
        const TILES    = 1 << 0;
        const VECTOR   = 1 << 1;
        const LABELS   = 1 << 2;
        const POI      = 1 << 3;
        const ROUTE    = 1 << 4;
        const GPX      = 1 << 5;
        const GPS      = 1 << 6;
        const TERRAIN  = 1 << 7;
    }
}
```

### 16.2 设置面板

```slint
// ui/desktop.slint （追加面板）
export component SettingsPanel inherits Rectangle {
    VerticalLayout {
        Text { text: "图层"; font-size: 18px; }
        for layer in root.layers : HorizontalLayout {
            CheckBox {
                text: layer.name;
                checked: layer.enabled;
                toggled => { root.toggle-layer(layer.id); }
            }
        }
    }
}
```

---

## 第 17 章：收藏与 GPX 轨迹

### 17.1 收藏存储

```rust
// src/data/favorites.rs

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Favorite {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Favorites {
    pub entries: Vec<Favorite>,
}

impl Favorites {
    pub fn load() -> Self {
        // 从 ~/ferrisnav/favorites.json 加载
        // ...
        Self::default()
    }

    pub fn save(&self) -> Result<(), String> {
        // 写入磁盘
        Ok(())
    }

    pub fn add(&mut self, name: &str, lat: f64, lon: f64) {
        self.entries.push(Favorite { name: name.into(), lat, lon });
    }
}
```

### 17.2 GPX 轨迹回放

```rust
// src/gps/track.rs

/// 解析 GPX 文件，提取轨迹点
pub fn parse_gpx(path: &str) -> Result<Vec<(f64, f64)>, String> {
    let content = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let doc = quick_xml::Document::parse(&content).map_err(|e| e.to_string())?;
    let mut points = Vec::new();
    // 遍历 <trkpt lat=".." lon=".."/>
    // ...
    Ok(points)
}
```

---

## 第 18 章：地址索引与公交索引

### 18.1 地址索引

```rust
// src/map/obf_address.rs

#[derive(Clone, Debug)]
pub struct AddressEntry {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub city: String,
    pub street: String,
}

impl AddressEntry {
    pub fn full_name(&self) -> String {
        if !self.city.is_empty() && !self.street.is_empty() {
            format!("{} · {} · {}", self.city, self.street, self.name)
        } else if !self.street.is_empty() {
            format!("{} · {}", self.street, self.name)
        } else {
            self.name.clone()
        }
    }
}
```

### 18.2 公交索引

```rust
// src/map/obf_transport.rs

#[derive(Clone, Debug)]
pub struct TransitStop {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Clone, Debug)]
pub struct TransitRoute {
    pub ref_no: String,  // 线路编号，如 "1号线"
    pub name: String,
    pub stops: Vec<TransitStop>,
}

impl TransitRoute {
    pub fn route_label(&self) -> String {
        let start = self.stops.first().map(|s| s.name.as_str()).unwrap_or("");
        let end = self.stops.last().map(|s| s.name.as_str()).unwrap_or("");
        if !self.ref_no.is_empty() && !start.is_empty() {
            format!("{} {}→{}", self.ref_no, start, end)
        } else {
            self.name.clone()
        }
    }
}
```

---

## 第 19 章：文字注记与碰撞避让

### 19.1 碰撞索引

```rust
// src/map/text.rs

/// 像素占据位图：标记哪些像素已被文字/图标占用
pub struct CollisionIndex {
    pub width: usize,
    pub height: usize,
    pub occupied: Vec<bool>,
}

impl CollisionIndex {
    pub fn new(w: usize, h: usize) -> Self {
        Self { width: w, height: h, occupied: vec![false; w * h] }
    }

    /// 检查一个矩形区域是否可放置
    pub fn can_place(&self, x: usize, y: usize, w: usize, h: usize) -> bool {
        for py in y..y + h {
            for px in x..x + w {
                if px >= self.width || py >= self.height { return false; }
                if self.occupied[py * self.width + px] { return false; }
            }
        }
        true
    }

    /// 标记区域为已占用
    pub fn occupy(&mut self, x: usize, y: usize, w: usize, h: usize) {
        for py in y..y + h {
            for px in x..x + w {
                if px < self.width && py < self.height {
                    self.occupied[py * self.width + px] = true;
                }
            }
        }
    }
}
```

### 19.2 绘制路名

```rust
// src/map/text.rs （追加）

/// 在帧上绘制路名（带碰撞检测）
pub fn draw_label(fb: &mut Framebuffer, ci: &mut CollisionIndex, text: &str, x: usize, y: usize) {
    let text_w = text.len() * 8; // 假设每字符 8px
    let text_h = 12;
    if ci.can_place(x, y, text_w, text_h) {
        ci.occupy(x, y, text_w, text_h);
        // 用 ab_glyph 光栅化文字到帧上
        // ...
    }
}
```

---

## 第 20 章：地形与山体阴影

### 20.1 Hillshade 算法

```rust
// src/map/terrain.rs

/// 从 DEM 高程数据计算山体阴影
/// zenith: 太阳高度角（度）
/// azimuth: 太阳方位角（度）
pub fn hillshade(dem: &[f32], w: usize, h: usize, zenith: f64, azimuth: f64) -> Vec<u8> {
    let z = 255.0; // 垂直缩放
    let zenv = zenith.to_radians();
    let azim = azimuth.to_radians();

    let mut out = vec![0u8; w * h];
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let i = y * w + x;
            // Sobel 梯度
            let dx = (dem[i + w + 1] - dem[i + w - 1]) + 2.0 * (dem[i + 1] - dem[i - 1]) + (dem[i - w + 1] - dem[i - w - 1]);
            let dy = (dem[i - w + 1] - dem[i + w - 1]) + 2.0 * (dem[i - w] - dem[i + w]) + (dem[i - w - 1] - dem[i + w - 1]);
            let slope = (z * dx / 256.0).atan();
            let aspect = (z * dy / 256.0).atan2(z * dx / 256.0);
            let shade = ((zenv.sin() - slope.sin() * zenv.cos() * (azim - aspect).cos()) * 255.0).max(0.0);
            out[i] = shade as u8;
        }
    }
    out
}
```

---

## 第 21 章：CH 分层路由

### 21.1 CH 图结构

```rust
// src/route/ch.rs

/// 压缩 highway（Contraction Hierarchies）节点
#[derive(Clone, Debug)]
pub struct CHNode {
    pub id: u64,
    pub level: u32,
}

/// CH 边（shortcut）
#[derive(Clone, Debug)]
pub struct CHEdge {
    pub from: u64,
    pub to: u64,
    pub weight: f64,
    pub via: Option<u64>, // shortcut 中间节点
}

pub struct CHGraph {
    pub nodes: Vec<CHNode>,
    pub edges: Vec<CHEdge>,
}

impl CHGraph {
    /// 从普通 RoadGraph 构建 CH
    pub fn from_road_graph(g: &RoadGraph) -> Self {
        // 简化：实际实现需要 contract 节点、计算 witness path
        Self { nodes: vec![], edges: vec![] }
    }

    /// 双向 Dijkstra 快速搜索
    pub fn route(&self, start: u64, goal: u64) -> Option<Vec<u64>> {
        // 前向 + 后向同时搜索，在 meeting point 汇合
        None
    }
}
```

---

## 第 22 章：双形态 UI（桌面 + 手机）

### 22.1 Slint 聚合入口

```slint
// ui/all.slint
import { DesktopApp } from "desktop.slint";
import { MobileApp } from "mobile.slint";
export { DesktopApp, MobileApp }
```

```rust
// build.rs
fn main() {
    slint_build::compile("ui/all.slint").expect("编译 all.slint 失败");
}
```

### 22.2 手机端入口

```rust
// src/bin/ui_mobile.rs

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let ui = MobileApp::new()?;
    // 手机端逻辑与桌面端共享 ui_shared
    ui.run()
}
```

### 22.3 共享逻辑

```rust
// src/bin/ui_shared/mod.rs

/// 被桌面和手机端共用的业务逻辑
pub fn locate_action() -> ActionOutcome {
    // 定位、显示坐标
    ActionOutcome { hint: "定位完成".into(), redraw: true }
}

pub struct ActionOutcome {
    pub hint: String,
    pub redraw: bool,
}
```

---

## 第 23 章：打包与发布

### 23.1 Linux 桌面

```bash
cargo build --release --bin ferrisnav-ui-desktop
# 产物：target/release/ferrisnav-ui-desktop
```

### 23.2 Android

```bash
# 添加 Android target
rustup target add aarch64-linux-android

# 编译 cdylib（供 JNI 调用）
cargo rustc --lib --crate-type cdylib --target aarch64-linux-android

# 用 Android Studio 打包 APK
```

### 23.3 CI

```yaml
# .github/workflows/ci.yml
name: CI
on: [push]
jobs:
  test:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
      - run: cargo test --lib
      - run: cargo test --bin ferrisnav-ui-desktop
      - run: cargo test --bin ferrisnav-ui-mobile
```

---

## 结语

按本教程完成 23 章后，你将拥有：

1. **核心库**（`ferrisnav`）：坐标投影、OBF 解析、A\* 路由、NMEA 解析
2. **桌面 UI**（`ferrisnav-ui-desktop`）：Slint 窗口 + 地图帧 + 搜索 + 路线
3. **手机 UI**（`ferrisnav-ui-mobile`）：同一套逻辑的手机形态

**不提供 CLI 二进制**——所有诊断功能都集成在 UI 或 lib 测试里。

**测试基线**：
```bash
cargo test --lib                      # 核心库测试
cargo test --bin ferrisnav-ui-desktop # 桌面 UI 测试
cargo test --bin ferrisnav-ui-mobile  # 手机 UI 测试
```

**下一步**：对照 `PARITY.md` 逐行对齐 OsmAnd 官方功能。
