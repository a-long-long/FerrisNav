// 文字注记与碰撞避让（P0 #2，MapLibre 式 CollisionIndex 升级）
//
// 参考 MapLibre Architecture 的 GridIndex + 全局碰撞检测，以及
// occupancy-bitmap 标注布局（Vega-Lite 2024）的像素级占据思想：
//
//   1. OccupancyBitmap：像素级 1-bit 占据图，冲突检测 O(像素字长)，替代旧 HashSet 格子
//   2. GridIndex：二维空间索引，存已放置标签的包围盒，供邻近查询与跨帧诊断
//   3. CollisionIndex：位图做精确占据裁决 + 网格做空间分桶
//   4. LabelPlacer：按优先级放置，支持可变锚点（center/above/below/left/right），
//      并记住上一帧每个标签采用的锚点 —— 缩放/平移时优先复用，消除闪烁（CrossTile 思想的单视口简化）
//
// 全部纯 Rust、无新依赖、CPU 路径，桌面与无 GPU 车载端通用。
// 无外部字体下载；用 res/fonts/DroidSansFallback.ttf（含中文）+ Roboto。

use ab_glyph::{Font as _, FontRef, PxScale, point};
use image::{Rgba, RgbaImage};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use crate::map::style_engine::{RenderStyle, RenderContext};

/// 标签稳定标识：由地理锚点（量化）+ 名称派生，跨帧/跨缩放保持不变
pub type LabelKey = u64;

/// 锚点：可变锚点让高优先级标签在中心被占时仍能落到地图内
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Anchor {
    #[default]
    Center,
    Above,
    Below,
    Left,
    Right,
}

impl Anchor {
    pub const ALL: [Anchor; 5] = [
        Anchor::Center,
        Anchor::Above,
        Anchor::Below,
        Anchor::Left,
        Anchor::Right,
    ];
}

/// 轴对齐包围盒（屏幕像素坐标）
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn overlaps(&self, other: &Rect) -> bool {
        self.x < other.x + other.w
            && other.x < self.x + self.w
            && self.y < other.y + other.h
            && other.y < self.y + self.h
    }
}

/// 标签候选（含预先测量的屏幕尺寸，便于纯函数式放置测试）
#[derive(Clone, Debug)]
pub struct LabelCandidate {
    pub key: LabelKey,
    pub text: String,
    pub screen_x: f32,
    pub screen_y: f32,
    pub width: f32,
    pub height: f32,
    pub priority: u8, // 数字越小越重要（主干道 > 支路 > POI）
    pub color: (u8, u8, u8),
}

/// 放置结果
#[derive(Clone, Debug)]
pub struct Placement {
    pub index: usize, // 对应 candidates 下标
    pub anchor: Anchor,
    pub rect: Rect,
}

fn stable_hash(bytes: impl Iterator<Item = u8>) -> LabelKey {
    let mut h: LabelKey = 0xcbf29ce484222325;
    for b in bytes {
        h ^= b as LabelKey;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// 由地理锚点 + 名称生成跨帧稳定 key（量化到 ~0.1m）
pub fn label_key(lat: f64, lon: f64, name: &str) -> LabelKey {
    let latq = (lat * 1e6).round() as i64;
    let lonq = (lon * 1e6).round() as i64;
    stable_hash(
        latq.to_le_bytes()
            .iter()
            .chain(lonq.to_le_bytes().iter())
            .chain(name.as_bytes())
            .copied(),
    )
}

/// 像素级 1-bit 占据位图：冲突检测与标注布局均在此裁决
pub struct OccupancyBitmap {
    width: u32,
    height: u32,
    words: Vec<u64>,
}

impl OccupancyBitmap {
    pub fn new(width: u32, height: u32) -> Self {
        let bits = (width as u64) * (height as u64);
        Self {
            width,
            height,
            words: vec![0u64; ((bits + 63) / 64).max(1) as usize],
        }
    }

    #[inline]
    fn bit(&self, x: u32, y: u32) -> bool {
        let i = (y as u64) * (self.width as u64) + x as u64;
        (self.words[(i / 64) as usize] >> (i % 64)) & 1 == 1
    }

    #[inline]
    fn set(&mut self, x: u32, y: u32) {
        let i = (y as u64) * (self.width as u64) + x as u64;
        self.words[(i / 64) as usize] |= 1u64 << (i % 64);
    }

    /// 矩形（含 pad 外扩）内所有像素是否都空闲；完全在画布外视为不可用
    pub fn is_free(&self, x0: i32, y0: i32, x1: i32, y1: i32) -> bool {
        if x1 < 0 || y1 < 0 || x0 >= self.width as i32 || y0 >= self.height as i32 {
            return false;
        }
        let cx0 = x0.clamp(0, self.width as i32 - 1) as u32;
        let cy0 = y0.clamp(0, self.height as i32 - 1) as u32;
        let cx1 = x1.clamp(0, self.width as i32 - 1) as u32;
        let cy1 = y1.clamp(0, self.height as i32 - 1) as u32;
        for y in cy0..=cy1 {
            for x in cx0..=cx1 {
                if self.bit(x, y) {
                    return false;
                }
            }
        }
        true
    }

    /// 占据矩形（含 pad 外扩）
    pub fn fill(&mut self, x0: i32, y0: i32, x1: i32, y1: i32) {
        let cx0 = x0.clamp(0, self.width as i32 - 1) as u32;
        let cy0 = y0.clamp(0, self.height as i32 - 1) as u32;
        let cx1 = x1.clamp(0, self.width as i32 - 1) as u32;
        let cy1 = y1.clamp(0, self.height as i32 - 1) as u32;
        for y in cy0..=cy1 {
            for x in cx0..=cx1 {
                self.set(x, y);
            }
        }
    }
}

/// MapLibre 式二维空间索引：cell 内记录已放置标签的 key，供邻近查询
pub struct GridIndex {
    cols: u32,
    rows: u32,
    cell: u32,
    cells: Vec<Vec<LabelKey>>,
}

impl GridIndex {
    pub fn new(width: u32, height: u32, cell: u32) -> Self {
        let cell = cell.max(1);
        let cols = (width + cell - 1) / cell;
        let rows = (height + cell - 1) / cell;
        Self {
            cols,
            rows,
            cell,
            cells: vec![Vec::new(); (cols * rows) as usize],
        }
    }

    pub fn insert(&mut self, key: LabelKey, rect: &Rect) {
        let x0 = (rect.x.max(0.0) as u32 / self.cell).min(self.cols.saturating_sub(1));
        let y0 = (rect.y.max(0.0) as u32 / self.cell).min(self.rows.saturating_sub(1));
        let x1 = ((rect.x + rect.w).max(0.0) as u32 / self.cell).min(self.cols.saturating_sub(1));
        let y1 = ((rect.y + rect.h).max(0.0) as u32 / self.cell).min(self.rows.saturating_sub(1));
        for cy in y0..=y1 {
            for cx in x0..=x1 {
                self.cells[(cy * self.cols + cx) as usize].push(key);
            }
        }
    }

    /// 查询与矩形相交 cell 内已放置的标签 key（去重）
    pub fn query(&self, rect: &Rect) -> Vec<LabelKey> {
        let x0 = (rect.x.max(0.0) as u32 / self.cell).min(self.cols.saturating_sub(1));
        let y0 = (rect.y.max(0.0) as u32 / self.cell).min(self.rows.saturating_sub(1));
        let x1 = ((rect.x + rect.w).max(0.0) as u32 / self.cell).min(self.cols.saturating_sub(1));
        let y1 = ((rect.y + rect.h).max(0.0) as u32 / self.cell).min(self.rows.saturating_sub(1));
        let mut out = Vec::new();
        for cy in y0..=y1 {
            for cx in x0..=x1 {
                for &k in &self.cells[(cy * self.cols + cx) as usize] {
                    if !out.contains(&k) {
                        out.push(k);
                    }
                }
            }
        }
        out
    }
}

/// 碰撞索引：位图做精确占据裁决，网格记录包围盒供邻近查询
pub struct CollisionIndex {
    bitmap: OccupancyBitmap,
    grid: GridIndex,
    rects: HashMap<LabelKey, Rect>,
    pad: i32,
}

impl CollisionIndex {
    pub fn new(width: u32, height: u32, pad: i32) -> Self {
        Self {
            bitmap: OccupancyBitmap::new(width, height),
            grid: GridIndex::new(width, height, 48),
            rects: HashMap::new(),
            pad,
        }
    }

    pub fn try_place(&mut self, key: LabelKey, rect: &Rect) -> bool {
        let x0 = (rect.x - self.pad as f32).floor() as i32;
        let y0 = (rect.y - self.pad as f32).floor() as i32;
        let x1 = (rect.x + rect.w + self.pad as f32).ceil() as i32;
        let y1 = (rect.y + rect.h + self.pad as f32).ceil() as i32;
        if !self.bitmap.is_free(x0, y0, x1, y1) {
            return false;
        }
        self.bitmap.fill(x0, y0, x1, y1);
        self.grid.insert(key, rect);
        self.rects.insert(key, *rect);
        true
    }

    /// 与给定矩形可能冲突的已放置标签（用网格筛选 + AABB 精确复核）
    pub fn neighbors(&self, rect: &Rect) -> Vec<LabelKey> {
        self.grid
            .query(rect)
            .into_iter()
            .filter(|k| self.rects.get(k).map(|r| r.overlaps(rect)).unwrap_or(false))
            .collect()
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct TileEntry {
    anchor: Anchor,
    placed: bool,
    last_seen: u64,
}

/// 跨瓦片 / 跨分块符号一致性索引（MapLibre CrossTileSymbolIndex 的进程内实现）。
///
/// FerrisNav 没有真实瓦片网格，"跨瓦片"覆盖三种场景：
///   · 相邻 OBF 分块（多个 `.obf` 同时加载）在边界重复同一要素；
///   · 切换 zoom level（不同 mapIndex root）时同一要素身份应保持；
///   · 要素在视口边缘移出再移回，锚点应恢复而非重新抖动。
///
/// 用「稳定要素标识 → 上次锚点 + 最后可见帧」记录；离开超过 `ttl` 帧的条目老化清理，
/// 防止长时间浏览后无限增长。
pub struct CrossTileIndex {
    entries: HashMap<LabelKey, TileEntry>,
    generation: u64,
    ttl: u64,
}

impl CrossTileIndex {
    pub fn new(ttl: u64) -> Self {
        Self { entries: HashMap::new(), generation: 0, ttl }
    }

    fn begin_frame(&mut self) {
        self.generation = self.generation.wrapping_add(1);
    }

    fn lookup(&self, key: LabelKey) -> Option<TileEntry> {
        self.entries.get(&key).copied()
    }

    /// upsert：记录本帧该要素采用的锚点与放置结果
    fn record(&mut self, key: LabelKey, anchor: Anchor, placed: bool) {
        let e = self.entries.entry(key).or_insert(TileEntry { anchor, placed, last_seen: 0 });
        e.anchor = anchor;
        e.placed = placed;
        e.last_seen = self.generation;
    }

    /// 老化清理：超过 ttl 帧未再出现的条目丢弃
    fn end_frame(&mut self) {
        let gen = self.generation;
        let ttl = self.ttl;
        self.entries.retain(|_, e| gen.saturating_sub(e.last_seen) <= ttl);
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// 跨帧/跨瓦片标签布局器：借助 CrossTileIndex 复用锚点、抑制闪烁
pub struct LabelPlacer {
    cross: CrossTileIndex,
}

impl Default for LabelPlacer {
    fn default() -> Self {
        // 60 帧 ≈ 1–2 秒（60fps）：短暂移出视口再移回仍复用原锚点
        Self { cross: CrossTileIndex::new(60) }
    }
}

/// 可变锚点下的候选矩形。间距随标签自身尺寸增长，保证同一锚点的 5 个候选互不重叠
fn anchor_rect(c: &LabelCandidate, anchor: Anchor, gap: f32) -> Rect {
    let g = gap + c.width.max(c.height) / 2.0;
    let (x, y) = match anchor {
        Anchor::Center => (c.screen_x - c.width / 2.0, c.screen_y - c.height / 2.0),
        Anchor::Above => (c.screen_x - c.width / 2.0, c.screen_y - g - c.height),
        Anchor::Below => (c.screen_x - c.width / 2.0, c.screen_y + g),
        Anchor::Left => (c.screen_x - g - c.width, c.screen_y - c.height / 2.0),
        Anchor::Right => (c.screen_x + g, c.screen_y - c.height / 2.0),
    };
    Rect { x, y, w: c.width, h: c.height }
}

impl LabelPlacer {
    /// 放置一批标签，返回 (候选下标, 锚点, 矩形)；纯逻辑，不触碰图像
    pub fn place(&mut self, candidates: &[LabelCandidate], width: u32, height: u32) -> Vec<Placement> {
        self.cross.begin_frame();
        // 优先级排序：上一帧成功放置的标签获得 -1 加权（保留优势），抑制被新标签挤掉造成闪烁
        let mut order: Vec<usize> = (0..candidates.len()).collect();
        order.sort_by(|&a, &b| {
            let ca = &candidates[a];
            let cb = &candidates[b];
            let ba = if self.cross.lookup(ca.key).map(|p| p.placed).unwrap_or(false) { 1 } else { 0 };
            let bb = if self.cross.lookup(cb.key).map(|p| p.placed).unwrap_or(false) { 1 } else { 0 };
            let pa = ca.priority.saturating_sub(ba);
            let pb = cb.priority.saturating_sub(bb);
            pa.cmp(&pb)
                .then(ca.text.len().cmp(&cb.text.len()))
                .then(ca.key.cmp(&cb.key))
        });

        let mut index = CollisionIndex::new(width, height, 2);
        let mut placed = Vec::new();
        const GAP: f32 = 6.0;

        for idx in order {
            let c = &candidates[idx];
            // 上次锚点优先（跨帧/跨瓦片复用），再尝试其它锚点（可变锚点）
            let preferred = self.cross.lookup(c.key).map(|p| p.anchor).unwrap_or(Anchor::Center);
            let mut anchors = [Anchor::Center; 5];
            anchors[0] = preferred;
            let mut j = 1;
            for a in Anchor::ALL.iter().copied() {
                if a != preferred {
                    anchors[j] = a;
                    j += 1;
                }
            }
            let mut chosen: Option<(Anchor, Rect)> = None;
            for anchor in anchors.iter().copied() {
                let rect = anchor_rect(c, anchor, GAP);
                if index.try_place(c.key, &rect) {
                    chosen = Some((anchor, rect));
                    break;
                }
            }
            if let Some((anchor, rect)) = chosen {
                self.cross.record(c.key, anchor, true);
                placed.push(Placement { index: idx, anchor, rect });
            } else {
                // 未放置：保留上次锚点（若有），便于移出/移回视口时恢复
                let keep = self.cross.lookup(c.key).map(|p| p.anchor).unwrap_or(Anchor::Center);
                self.cross.record(c.key, keep, false);
            }
        }
        self.cross.end_frame();
        placed
    }
}

// 跨帧布局器全局单例：draw_labels 接口不变，但跨帧自动稳定
static PLACER: OnceLock<Mutex<LabelPlacer>> = OnceLock::new();
fn placer() -> &'static Mutex<LabelPlacer> {
    PLACER.get_or_init(|| Mutex::new(LabelPlacer::default()))
}

/// 字体栅格化：TTF 字节 + 大小 → 画到 RgbaImage
pub struct TextRenderer {
    font: FontRef<'static>,
}

impl TextRenderer {
    /// 从 TTF 文件加载（失败返回 None）
    pub fn from_ttf_path(path: &str) -> Option<Self> {
        let bytes = std::fs::read(path).ok()?;
        let leaked: &'static [u8] = Box::leak(bytes.into_boxed_slice());
        let font = FontRef::try_from_slice(leaked).ok()?;
        Some(Self { font })
    }

    /// 测量文本宽高（px）
    pub fn measure(&self, text: &str, px: f32) -> (f32, f32) {
        let scale = PxScale::from(px);
        let upm = self.font.units_per_em().unwrap_or(1000.0).max(1.0);
        let ascent = self.font.ascent_unscaled() / upm * scale.y;
        let descent = self.font.descent_unscaled() / upm * scale.y;
        let line_h = ascent - descent;
        let mut w = 0.0f32;
        for ch in text.chars() {
            let gid = self.font.glyph_id(ch);
            w += self.font.h_advance_unscaled(gid) / upm * scale.y;
        }
        (w, line_h)
    }

    /// 把文本画到 img 的 (x, y)（baseline 左下为锚点）
    /// halo: 文字外层描边（深色），增强复杂背景下可读性
    pub fn draw(&self, img: &mut RgbaImage, text: &str, x: f32, y_baseline: f32,
                px: f32, color: (u8, u8, u8), halo: Option<(u8, u8, u8)>) {
        let scale = PxScale::from(px);
        let upm = self.font.units_per_em().unwrap_or(1000.0).max(1.0);
        let mut pen_x = x;
        for ch in text.chars() {
            let gid = self.font.glyph_id(ch);
            let g = gid.with_scale_and_position(scale, point(pen_x, y_baseline));
            if let Some(outlined) = self.font.outline_glyph(g) {
                let bounds = outlined.px_bounds();
                // 灰度 alpha 栅格化
                outlined.draw(|bx, by, alpha| {
                    let px_x = bx as i32 + bounds.min.x.floor() as i32;
                    let px_y = by as i32 + bounds.min.y.floor() as i32;
                    if px_x < 0 || px_y < 0 || px_x >= img.width() as i32 || px_y >= img.height() as i32 {
                        return;
                    }
                    let (r, gcol, bcol) = color;
                    let existing = img.get_pixel(px_x as u32, px_y as u32);
                    let a = alpha;
                    let inv = 1.0 - a;
                    let nr = (r as f32 * a + existing[0] as f32 * inv) as u8;
                    let ng = (gcol as f32 * a + existing[1] as f32 * inv) as u8;
                    let nb = (bcol as f32 * a + existing[2] as f32 * inv) as u8;
                    img.put_pixel(px_x as u32, px_y as u32, Rgba([nr, ng, nb, 255]));
                });
                // halo 简化：在文字四角画暗色点（1px）作为外发光
                if let Some(hc) = halo {
                    let offs = [(-1.0_f32, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)];
                    for (dx, dy) in offs.iter() {
                        outlined.draw(|bx, by, alpha| {
                            let px_x = bx as i32 + bounds.min.x.floor() as i32 + *dx as i32;
                            let px_y = by as i32 + bounds.min.y.floor() as i32 + *dy as i32;
                            if px_x < 0 || px_y < 0 || px_x >= img.width() as i32 || px_y >= img.height() as i32 {
                                return;
                            }
                            let existing = img.get_pixel(px_x as u32, px_y as u32);
                            let a = alpha * 0.6;
                            let inv = 1.0 - a;
                            let nr = (hc.0 as f32 * a + existing[0] as f32 * inv) as u8;
                            let ng = (hc.1 as f32 * a + existing[1] as f32 * inv) as u8;
                            let nb = (hc.2 as f32 * a + existing[2] as f32 * inv) as u8;
                            img.put_pixel(px_x as u32, px_y as u32, Rgba([nr, ng, nb, 255]));
                        });
                    }
                }
            }
            pen_x += self.font.h_advance_unscaled(gid) / upm * scale.y;
        }
    }
}

// ============================================================
// 整合层：从 OBF 对象提取 names → 布局器放置 → 字体绘制
// ============================================================

use crate::map::obf::{MapObject, ObfFile};
use crate::model::proj::Proj;

/// 提取对象的"最好"名字（优先本地语言 name type 0，否则第一个非空）
fn best_name(obj: &MapObject) -> Option<&str> {
    if obj.names.is_empty() {
        return None;
    }
    obj.names
        .iter()
        .find(|(t, _)| *t == 0)
        .or_else(|| obj.names.first())
        .map(|(_, n)| n.as_str())
        .filter(|s| !s.is_empty())
}

/// P4 map.lang：构建 OBF name rule id → tag 的查找表（如 `name:en`、`name:zh`）。
/// OBF 里 `MapObject.names` 存的是 (rule id, 值)，需经 map_index 的 encoding rules 还原成 tag。
pub fn build_name_tags(obf: &ObfFile) -> HashMap<u32, String> {
    let mut map = HashMap::new();
    for idx in &obf.map_indexes {
        for rule in &idx.rules {
            if !rule.tag.is_empty() {
                map.insert(rule.id, rule.tag.clone());
            }
        }
    }
    map
}

/// P4 map.lang：按目标语言从对象名里挑一个最合适的名字。
/// `lang` 为 "en" 时优先 `name:en*`；"zh"（默认）优先 `name:zh*`/本地 type 0`。
/// 目标语言缺失时双向回退，保证总能显示一个名字。
fn best_name_for_lang<'a>(
    obj: &'a MapObject,
    name_tags: &HashMap<u32, String>,
    lang: &str,
) -> Option<&'a str> {
    if obj.names.is_empty() {
        return None;
    }
    let is_en = lang == "en";
    let wanted: &[&str] = if is_en {
        &["name:en", "name:en-US", "name:en-GB", "name:english"]
    } else {
        &["name:zh", "name:zh-Hans", "name:zh-CN", "name:chinese"]
    };
    // 1) 目标语言的显式 tag
    for (rid, val) in &obj.names {
        if val.is_empty() { continue; }
        if let Some(tag) = name_tags.get(rid) {
            if wanted.iter().any(|w| tag.eq_ignore_ascii_case(w)) {
                return Some(val.as_str());
            }
        }
    }
    // 2) 目标语言为 en 时，英文 OBF 常把默认 name 就是英文；取 tag=="name" 或 type 0
    if is_en {
        for (rid, val) in &obj.names {
            if val.is_empty() { continue; }
            if name_tags.get(rid).map(|t| t == "name").unwrap_or(false) {
                return Some(val.as_str());
            }
        }
    }
    // 3) 通用回退：本地 type 0 → 第一条非空
    best_name(obj)
}

/// 对象优先级：道路（非面）10，面（城市/水域）20；名字短者在同优先级内更靠前
fn object_priority(obj: &MapObject) -> u8 {
    if obj.area { 20 } else { 10 }
}

/// 跨瓦片 / 跨分块稳定要素标识：名称 + 类型 + 几何指纹（首/中/末点量化）。
///
/// 同一逻辑要素在不同 OBF 分块或不同 zoom root 中重复出现时，坐标量化一致 → 同一 key；
/// 长道路被切成多段时，各段首末点不同 → 不同 key（各标各的，符合制图惯例）。
pub fn feature_key(obj: &MapObject) -> LabelKey {
    let name = best_name(obj).unwrap_or("");
    let q = |p: (f64, f64)| ((p.0 * 1e6).round() as i64, (p.1 * 1e6).round() as i64);
    let first = obj.points.first().copied().unwrap_or((0.0, 0.0));
    let mid = obj.points.get(obj.points.len() / 2).copied().unwrap_or(first);
    let last = obj.points.last().copied().unwrap_or(first);
    let mut bytes: Vec<u8> = Vec::new();
    bytes.extend_from_slice(name.as_bytes());
    for t in obj.types.iter().chain(obj.additional_types.iter()) {
        bytes.extend_from_slice(&t.to_le_bytes());
    }
    for p in [first, mid, last] {
        let (x, y) = q(p);
        bytes.extend_from_slice(&x.to_le_bytes());
        bytes.extend_from_slice(&y.to_le_bytes());
    }
    stable_hash(bytes.into_iter())
}

/// 跨瓦片去重：对重复要素（同一 `feature_key`）只保留首次出现，返回保留下标。
/// 用于相邻 OBF 分块在边界重复同一道路/POI 时，避免同一标签被标注两次。
pub fn unique_feature_indices(objects: &[MapObject]) -> Vec<usize> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (i, obj) in objects.iter().enumerate() {
        if seen.insert(feature_key(obj)) {
            out.push(i);
        }
    }
    out
}

/// 把 OBF 对象的名字标签画到 img（MapLibre 式碰撞检测 + 跨瓦片去重 + 跨帧稳定）
pub fn draw_labels(
    img: &mut RgbaImage,
    objects: &[MapObject],
    obf: &ObfFile,
    proj: &Proj,
    night: bool,
    style: Option<&RenderStyle>,
    map_lang: &str,
) {
    // P4：按 map.lang 选注记语言；预先构建 rule id → tag 表，避免逐对象扫描 rules。
    let name_tags = build_name_tags(obf);
    let font_path = "res/fonts/DroidSansFallback.ttf";
    let tr = match TextRenderer::from_ttf_path(font_path) {
        Some(t) => t,
        None => return,
    };
    // P1 #56：样式 text_size/text_color 替代硬编码（有样式规则时）
    let mut base_text_color = if night { (220, 220, 220) } else { (40, 40, 40) };
    let mut base_px: f32 = 11.0;
    let halo_color = if night { (20, 20, 20) } else { (255, 255, 255) };
    // 尝试从样式提取文字规则（取第一个匹配的 text 规则）
    if let Some(st) = style {
        if let Some(idx) = obf.map_indexes.first() {
            for obj in objects.iter().take(50) {
                if let Some(primary) = obj.types.first()
                    .and_then(|ty| idx.rules.iter().find(|r| r.id == *ty)) {
                    if primary.tag.is_empty() { continue; }
                    let ctx = RenderContext { night, ..Default::default() };
                    if let Some(rule) = st.lookup_with(&primary.tag, &primary.value, 15, &ctx) {
                        if let Some(tc) = rule.text_color {
                            base_text_color = (tc.r, tc.g, tc.b);
                        }
                        if let Some(ts) = rule.text_size {
                            base_px = ts;
                        }
                        break;
                    }
                }
            }
        }
    }
    let text_color = base_text_color;
    let px = base_px;

    // 1. 跨瓦片去重 + 构造带稳定 key / 尺寸 / 优先级的候选
    let mut candidates: Vec<LabelCandidate> = Vec::new();
    for &i in &unique_feature_indices(objects) {
        let obj = &objects[i];
        let name = match best_name_for_lang(obj, &name_tags, map_lang) {
            Some(n) => n,
            None => continue,
        };
        let anchor = if obj.points.len() >= 2 {
            obj.points[obj.points.len() / 2]
        } else if let Some(p) = obj.points.first() {
            *p
        } else {
            continue;
        };
        let sp = proj.from_latlon(anchor.0, anchor.1);
        if sp.0 < 0.0 || sp.1 < 0.0 || sp.0 > img.width() as f32 || sp.1 > img.height() as f32 {
            continue;
        }
        let (w, h) = tr.measure(name, px);
        candidates.push(LabelCandidate {
            key: feature_key(obj),
            text: name.to_string(),
            screen_x: sp.0,
            screen_y: sp.1,
            width: w,
            height: h,
            priority: object_priority(obj),
            color: text_color,
        });
    }

    // 2. 跨帧稳定布局
    let placements = {
        let mut p = placer().lock().unwrap_or_else(|e| e.into_inner());
        p.place(&candidates, img.width(), img.height())
    };

    // 3. 按放置结果绘制
    for placement in placements {
        let c = &candidates[placement.index];
        let r = placement.rect;
        let baseline = r.y + r.h - 2.0;
        tr.draw(img, &c.text, r.x, baseline, px, c.color, Some(halo_color));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(key: LabelKey, text: &str, x: f32, y: f32, priority: u8) -> LabelCandidate {
        LabelCandidate {
            key,
            text: text.to_string(),
            screen_x: x,
            screen_y: y,
            width: (text.len() as f32) * 6.0,
            height: 12.0,
            priority,
            color: (0, 0, 0),
        }
    }

    fn map_obj(name: &str, points: Vec<(f64, f64)>, area: bool) -> MapObject {
        MapObject {
            points,
            types: vec![1],
            additional_types: vec![],
            names: vec![(0, name.to_string())],
            area,
            id: 0,
        }
    }

    #[test]
    fn occupancy_bitmap_detects_and_fills_rect() {
        let mut b = OccupancyBitmap::new(100, 100);
        assert!(b.is_free(10, 10, 30, 22));
        b.fill(10, 10, 30, 22);
        assert!(!b.is_free(10, 10, 30, 22));
        assert!(!b.is_free(15, 15, 20, 20)); // 完全被覆盖
        assert!(b.is_free(40, 40, 60, 52)); // 远处空闲
    }

    #[test]
    fn collision_index_reserves_placed_rect() {
        let mut ci = CollisionIndex::new(200, 200, 2);
        let r = Rect { x: 50.0, y: 50.0, w: 40.0, h: 12.0 };
        assert!(ci.try_place(1, &r));
        // 同一位置第二标签被拒（位图精确裁决）
        assert!(!ci.try_place(2, &Rect { x: 52.0, y: 52.0, w: 40.0, h: 12.0 }));
        // 网格邻近查询命中已放置标签
        assert!(ci.neighbors(&Rect { x: 55.0, y: 55.0, w: 10.0, h: 10.0 }).contains(&1));
        assert!(ci.neighbors(&Rect { x: 150.0, y: 150.0, w: 10.0, h: 10.0 }).is_empty());
    }

    #[test]
    fn grid_index_queries_only_overlapping_cells() {
        let mut g = GridIndex::new(200, 200, 48);
        g.insert(7, &Rect { x: 10.0, y: 10.0, w: 20.0, h: 12.0 });
        let near = g.query(&Rect { x: 12.0, y: 12.0, w: 5.0, h: 5.0 });
        assert!(near.contains(&7));
        let far = g.query(&Rect { x: 150.0, y: 150.0, w: 5.0, h: 5.0 });
        assert!(!far.contains(&7));
    }

    #[test]
    fn higher_priority_gets_preferred_center_anchor() {
        let mut p = LabelPlacer::default();
        let cands = vec![
            // 低优先级但文字长 → 排序键第一维是优先级，应让位给主干道
            candidate(100, "低优先级长名字", 50.0, 50.0, 20),
            candidate(101, "主干道", 60.0, 52.0, 10),
        ];
        let placed = p.place(&cands, 200, 200);
        let trunk = placed.iter().find(|x| cands[x.index].key == 101).unwrap();
        assert_eq!(trunk.anchor, Anchor::Center, "最高优先级应占据中心锚点");
        // 低优先级标签退让到其它锚点而非被完全丢弃（可变锚点的价值）
        assert!(placed.iter().any(|x| cands[x.index].key == 100));
    }

    #[test]
    fn stable_key_is_deterministic_and_location_sensitive() {
        let a = label_key(22.1987, 113.5439, "澳门");
        let b = label_key(22.1987, 113.5439, "澳门");
        let c = label_key(22.1987, 113.5439, "香港");
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn cross_frame_reuses_previous_anchor() {
        // 第一帧：两个同优先级标签重叠，placer 依次为它们分配不同锚点
        let mut p = LabelPlacer::default();
        let cands = vec![
            candidate(200, "AAAA", 100.0, 100.0, 10),
            candidate(201, "BBBB", 100.0, 100.0, 10),
        ];
        let first = p.place(&cands, 200, 200);
        assert_eq!(first.len(), 2);
        let a1 = first.iter().find(|x| cands[x.index].key == 200).unwrap().anchor;

        // 第二帧：同一批标签（地理锚点不变），应复用上一帧锚点
        let second = p.place(&cands, 200, 200);
        assert_eq!(second.len(), 2);
        let a2 = second.iter().find(|x| cands[x.index].key == 200).unwrap().anchor;
        assert_eq!(a1, a2, "同一标签跨帧应复用锚点，避免闪烁");
    }

    #[test]
    fn variable_anchor_places_label_outside_center_block() {
        let mut p = LabelPlacer::default();
        // 中心标签占据中心，第二个标签同点应落到 above/below 等其它锚点
        let cands = vec![
            candidate(300, "中心", 100.0, 100.0, 10),
            candidate(301, "旁路", 100.0, 100.0, 10),
        ];
        let placed = p.place(&cands, 300, 300);
        assert_eq!(placed.len(), 2, "可变锚点应让两个同点标签都放下");
        let anchors: Vec<Anchor> = placed.iter().map(|x| x.anchor).collect();
        assert!(anchors.contains(&Anchor::Center));
        assert!(anchors.iter().any(|a| *a != Anchor::Center));
    }

    #[test]
    fn font_measure_returns_sane_size() {
        let path = "res/fonts/Roboto-Regular.ttf";
        if !std::path::Path::new(path).exists() {
            eprintln!("skip: {} not found", path);
            return;
        }
        let tr = TextRenderer::from_ttf_path(path).unwrap();
        let (w, h) = tr.measure("Hello", 14.0);
        assert!(w > 10.0 && w < 100.0, "width out of range: {}", w);
        assert!(h > 10.0 && h < 30.0, "height out of range: {}", h);
    }

    #[test]
    fn font_draw_produces_pixels() {
        let path = "res/fonts/Roboto-Regular.ttf";
        if !std::path::Path::new(path).exists() {
            eprintln!("skip: {} not found", path);
            return;
        }
        let tr = TextRenderer::from_ttf_path(path).unwrap();
        let mut img = RgbaImage::new(100, 50);
        for px in img.pixels_mut() {
            *px = Rgba([255, 255, 255, 255]);
        }
        tr.draw(&mut img, "Hi", 10.0, 30.0, 14.0, (0, 0, 0), None);
        let has_black = img.pixels().any(|px| px[0] < 100 && px[1] < 100 && px[2] < 100);
        assert!(has_black, "text should draw dark pixels");
    }

    // ============================================================
    // 跨瓦片一致性
    // ============================================================

    #[test]
    fn feature_key_stable_for_duplicate_across_chunks() {
        // 同一要素在两个 OBF 分块中重复出现（几何/名称/类型一致）→ 同一 key
        let a = map_obj("中山路", vec![(22.10, 113.50), (22.11, 113.51)], false);
        let b = a.clone();
        assert_eq!(feature_key(&a), feature_key(&b));
    }

    #[test]
    fn feature_key_distinguishes_different_segments() {
        // 同名道路被切成两段（首末点不同）→ 不同 key，各标各的
        let seg1 = map_obj("中山路", vec![(22.10, 113.50), (22.11, 113.51)], false);
        let seg2 = map_obj("中山路", vec![(22.20, 113.60), (22.21, 113.61)], false);
        assert_ne!(feature_key(&seg1), feature_key(&seg2));
    }

    #[test]
    fn unique_feature_indices_dedupes_duplicates() {
        let a = map_obj("A", vec![(0.0, 0.0), (1.0, 1.0)], false);
        let b = map_obj("B", vec![(2.0, 2.0), (3.0, 3.0)], false);
        let a2 = a.clone();
        let idx = unique_feature_indices(&[a, b, a2]);
        assert_eq!(idx, vec![0, 1], "重复要素只保留首次出现");
    }

    #[test]
    fn cross_tile_index_remembers_anchor_across_absence() {
        let mut p = LabelPlacer::default();
        let a = candidate(500, "AAAA", 100.0, 100.0, 10);
        let b = candidate(501, "BBBB", 100.0, 100.0, 10);
        let f1 = p.place(&[a.clone(), b.clone()], 300, 300);
        let anchor_a1 = f1.iter().find(|x| x.index == 0).unwrap().anchor;

        // 第 2 帧：a 暂时移出视口（只有 b）
        let _ = p.place(&[b.clone()], 300, 300);

        // 第 3 帧：a 移回，应复用第 1 帧锚点（TTL 内不丢）
        let f3 = p.place(&[a.clone(), b.clone()], 300, 300);
        let anchor_a3 = f3.iter().find(|x| x.index == 0).unwrap().anchor;
        assert_eq!(anchor_a1, anchor_a3, "短暂移出再移回应复用原锚点");
    }

    #[test]
    fn cross_tile_index_evicts_after_ttl() {
        let mut p = LabelPlacer::default();
        let a = candidate(600, "AAAA", 50.0, 50.0, 10);
        let _ = p.place(&[a.clone()], 200, 200);
        assert!(p.cross.lookup(600).is_some());

        // 连续放置不含 a 的帧，超过 ttl(60) 后 a 应被老化清理
        let other = candidate(601, "BBBB", 150.0, 150.0, 10);
        for _ in 0..62 {
            let _ = p.place(&[other.clone()], 200, 200);
        }
        assert!(p.cross.lookup(600).is_none(), "过期条目应被清理");
        assert!(p.cross.lookup(601).is_some(), "活跃条目应保留");
    }

    #[test]
    fn map_lang_selects_name_by_tag() {
        // P4：rule id → tag 映射后，en 选 name:en，zh 选 name:zh；缺失时回退。
        let mut tags = HashMap::new();
        tags.insert(10u32, "name".to_string());       // type 0（本地）
        tags.insert(11u32, "name:zh".to_string());
        tags.insert(12u32, "name:en".to_string());
        let obj = MapObject {
            points: vec![(0.0, 0.0)],
            types: vec![1],
            additional_types: vec![],
            names: vec![
                (10, "北京".into()),
                (11, "北京".into()),
                (12, "Beijing".into()),
            ],
            area: false,
            id: 0,
        };
        assert_eq!(best_name_for_lang(&obj, &tags, "en"), Some("Beijing"));
        assert_eq!(best_name_for_lang(&obj, &tags, "zh"), Some("北京"));

        // 英文缺失时回退到本地 type 0，不返回空。
        let zh_only = MapObject {
            names: vec![(10, "上海".into()), (11, "上海".into())],
            ..obj.clone()
        };
        assert_eq!(best_name_for_lang(&zh_only, &tags, "en"), Some("上海"));
        // 完全没有 name 的对象返回 None。
        let nameless = MapObject { names: vec![], ..obj.clone() };
        assert_eq!(best_name_for_lang(&nameless, &tags, "en"), None);
    }
}
