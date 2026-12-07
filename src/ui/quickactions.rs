// QuickActions 长按轮盘（对齐 OsmAnd QuickActionsWidget）
//
// 触发：在地图中央长按 ≥ 600ms
// 形态：
//   - 半透明圆形遮罩盖住整个中央面板
//   - 中心一个原点（关闭按钮）
//   - 周围 6 个按钮沿半径 R 均匀分布（每 60° 一个）
//   - 每个按钮是一个圆角圆，含 emoji 图标 + 下方文字标签
//   - 点击按钮 → 触发对应 Action
//   - 点击遮罩空白处 / 原点 / 按 Esc → 关闭
//
// 数学：
//   - 按钮 i 的位置 = center + R * (cos(θ_i), sin(θ_i))
//   - θ_i = -π/2 + i * (2π / N)  (从上顶点开始顺时针)

use eframe::egui;

/// 轮盘上的一个快捷动作
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickActionItem {
    /// 唯一 id（用来匹配 Action）
    pub id: &'static str,
    /// emoji 图标
    pub icon: &'static str,
    /// 中文标签
    pub label: &'static str,
}

impl QuickActionItem {
    pub const fn new(id: &'static str, icon: &'static str, label: &'static str) -> Self {
        Self { id, icon, label }
    }
}

/// 默认 6 个快捷动作（对齐 OsmAnd 常用项）
pub fn default_items() -> Vec<QuickActionItem> {
    vec![
        QuickActionItem::new("navigate",    "🧭", "导航"),
        QuickActionItem::new("fav",         "⭐", "收藏"),
        QuickActionItem::new("measure",     "📏", "测量"),
        QuickActionItem::new("locate",      "🎯", "定位"),
        QuickActionItem::new("add_marker",  "📍", "标记"),
        QuickActionItem::new("daynight",    "🌗", "昼夜"),
    ]
}

/// 轮盘渲染返回的结果
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WheelResult {
    /// 用户点了哪个动作的 id；None 表示关闭轮盘未触发动作
    pub action_id: Option<String>,
    /// 轮盘是否还开着（false = 用户已要求关闭）
    pub still_open: bool,
}

/// 计算第 i 个按钮的屏幕位置
///
/// - `center` 轮盘中心（屏幕坐标）
/// - `radius` 按钮中心距离轮盘中心的半径（不是按钮自身半径）
/// - `n` 按钮总数
/// - `i` 当前索引（0..n）
pub fn button_position(center: egui::Pos2, radius: f32, n: usize, i: usize) -> egui::Pos2 {
    if n == 0 { return center; }
    // 从正上方开始，顺时针均匀分布
    let angle = -std::f32::consts::PI / 2.0 + (i as f32) * (2.0 * std::f32::consts::PI / n as f32);
    egui::Pos2::new(
        center.x + radius * angle.cos(),
        center.y + radius * angle.sin(),
    )
}

/// 在屏幕坐标下渲染轮盘。
///
/// - `ctx` egui 上下文
/// - `center` 轮盘中心（一般是地图面板中心）
/// - `items` 轮盘按钮列表
/// - 返回 `WheelResult`
pub fn show_wheel(ctx: &egui::Context, center: egui::Pos2, items: &[QuickActionItem]) -> WheelResult {
    let n = items.len();
    let radius = 120.0;                    // 按钮环绕半径
    let btn_r = 34.0;                       // 按钮自身半径
    let overlay_r = radius + btn_r + 30.0;  // 遮罩半径

    let mut result = WheelResult::default();
    result.still_open = true;

    // 用一个 fullscreen-area 作为遮罩（半透明黑圆 + 透明外围）
    egui::Area::new(egui::Id::new("quickactions_wheel"))
        .order(egui::Order::Foreground)
        .movable(false)
        .show(ctx, |ui| {
            let painter = ui.painter_at(egui::Rect::EVERYTHING);

            // 1) 半透明遮罩圆
            painter.circle_filled(
                center,
                overlay_r,
                egui::Color32::from_black_alpha(200),
            );
            // 外圈描边
            painter.circle_stroke(
                center,
                overlay_r,
                egui::Stroke::new(1.0, egui::Color32::from_gray(80)),
            );

            // 2) 中心原点（关闭按钮）
            painter.circle_filled(center, 22.0, egui::Color32::from_rgb(60, 60, 70));
            painter.text(center, egui::Align2::CENTER_CENTER, "✕", egui::FontId::proportional(18.0), egui::Color32::WHITE);

            // 3) 环绕按钮
            for (i, item) in items.iter().enumerate() {
                let pos = button_position(center, radius, n, i);
                // 圆形按钮底
                painter.circle_filled(pos, btn_r, egui::Color32::from_rgb(50, 50, 60));
                painter.circle_stroke(pos, btn_r, egui::Stroke::new(1.5, egui::Color32::from_gray(120)));
                // 图标
                painter.text(
                    egui::Pos2::new(pos.x, pos.y - 4.0),
                    egui::Align2::CENTER_CENTER,
                    item.icon,
                    egui::FontId::proportional(20.0),
                    egui::Color32::WHITE,
                );
                // 下方标签
                painter.text(
                    egui::Pos2::new(pos.x, pos.y + btn_r + 12.0),
                    egui::Align2::CENTER_CENTER,
                    item.label,
                    egui::FontId::proportional(11.0),
                    egui::Color32::from_gray(200),
                );
            }
        });

    // 4) 检测点击
    let pointer_pos = ctx.input(|i| i.pointer.interact_pos());
    let pointer_released = ctx.input(|i| i.pointer.primary_released());

    // 4.1 中心原点 → 关闭
    if let Some(p) = pointer_pos {
        if pointer_released && p.distance(center) <= 22.0 {
            result.still_open = false;
            return result;
        }
    }

    // 4.2 按钮命中检测
    if let Some(p) = pointer_pos {
        if pointer_released {
            for (i, item) in items.iter().enumerate() {
                let pos = button_position(center, radius, n, i);
                if p.distance(pos) <= btn_r + 4.0 {
                    result.action_id = Some(item.id.to_string());
                    result.still_open = false;
                    return result;
                }
            }
            // 点了遮罩圆外 → 关闭
            if p.distance(center) > overlay_r {
                result.still_open = false;
            }
        }
    }

    // 5) Esc 关闭
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        result.still_open = false;
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn button_position_top_is_start() {
        let center = egui::Pos2::new(100.0, 100.0);
        let p = button_position(center, 50.0, 6, 0);
        // i=0 应该在正上方（y < center.y, x ≈ center.x）
        assert!(p.y < center.y);
        assert!((p.x - center.x).abs() < 0.01, "x should stay centered, got {}", p.x);
    }

    #[test]
    fn button_positions_are_distributed() {
        let center = egui::Pos2::new(0.0, 0.0);
        let n = 6;
        let mut seen = std::collections::HashSet::new();
        for i in 0..n {
            let p = button_position(center, 100.0, n, i);
            // 每个按钮距离中心 ≈ 100
            let d = (p.x * p.x + p.y * p.y).sqrt();
            assert!((d - 100.0).abs() < 0.01, "button {} should be on circle, got {}", i, d);
            seen.insert((p.x.round() as i32, p.y.round() as i32));
        }
        assert_eq!(seen.len(), n, "all buttons should be distinct");
    }

    #[test]
    fn button_position_zero_n_safe() {
        let center = egui::Pos2::new(50.0, 50.0);
        let p = button_position(center, 100.0, 0, 0);
        assert_eq!(p, center);
    }

    #[test]
    fn default_items_count() {
        let items = default_items();
        assert_eq!(items.len(), 6);
        // 每个 id 唯一
        let mut ids = std::collections::HashSet::new();
        for it in &items {
            assert!(ids.insert(it.id));
        }
    }
}
