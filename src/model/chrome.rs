// 主窗口 chrome 布局的纯几何：对齐 nav-desktop ui/fx/ChromeLayout.java
// 13 岛 + map 的矩形与可见性，唯一几何真相源。

#[derive(Clone, Copy, Debug, Default)]
pub struct State {
    pub navigating: bool,
    pub search_open: bool,
    pub alts_count: usize,
    pub route_not_null: bool,
    pub transit: bool,
    pub transit_plans_empty: bool,
    pub transit_card_height: i32,
    pub right_col_height: i32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Rect { pub x: i32, pub y: i32, pub w: i32, pub h: i32, pub visible: bool }

impl Rect {
    fn set(&mut self, x: i32, y: i32, w: i32, h: i32) { *self = Rect { x, y, w, h, visible: true }; }
    /// 转 egui 矩形（原点为窗口左上）
    pub fn to_egui(&self) -> eframe::egui::Rect {
        use eframe::egui::{pos2, Rect as ERect};
        ERect::from_min_size(pos2(self.x as f32, self.y as f32),
                             eframe::egui::vec2(self.w as f32, self.h as f32))
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Rects {
    pub map: Rect,
    pub top_bar: Rect,
    pub cat_bar: Rect,
    pub btn_open_search: Rect,
    pub nav_top: Rect,
    pub nav_bottom: Rect,
    pub route_card: Rect,
    pub alts_card: Rect,
    pub results: Rect,
    pub steps: Rect,
    pub right_col: Rect,
    pub no_map_card: Rect,
    pub gpx_card: Rect,
    pub transit_card: Rect,
}

pub fn nav_top_height(w: i32, h: i32) -> i32 {
    let v = if w < 700 { 130 } else if w < 1000 { 118 } else if w < 1400 { 108 } else { 100 };
    v.max(84).min(h / 5)
}

pub fn nav_bottom_height(w: i32, h: i32) -> i32 {
    let v = if w < 700 { 78 } else if w < 1000 { 70 } else { 62 };
    v.max(52).min(h / 8)
}

/// 对齐 ChromeLayout.compute(W, H, State)
pub fn compute(w: i32, h: i32, s: State) -> Rects {
    let mut r = Rects::default();
    let pad = if w < 1000 { 8 } else { 12 };
    let bar_w = (330.max((w as f64 * 0.46) as i32)).min(620);
    r.map.set(0, 0, w, h);

    // computeTopBars
    r.top_bar.set(pad, pad, bar_w.min(w - pad * 2), 46);
    r.cat_bar.set(pad, pad + 52, bar_w.min(w - pad * 2), 38);
    r.btn_open_search.set(pad, pad, 46, 46);
    let nav_h = nav_top_height(w, h);
    let compass_beside = w >= 900;
    let mut nav_w = (w - pad * 2).min(1180) - if compass_beside { 76 } else { 0 };
    nav_w = nav_w.max(260).min(w - pad * 2);
    r.nav_top.set(pad, pad, nav_w, nav_h);
    let bh = nav_bottom_height(w, h);
    let bw = (w - pad * 2).min(900);
    r.nav_bottom.set(pad + (w - pad * 2 - bw) / 2, h - bh - 12, bw, bh);

    // computeCards
    let card_w = (300.max((w as f64 * 0.30) as i32)).min(420);
    let alts_h = if s.alts_count > 1 { 30 + s.alts_count as i32 * 34 } else { 0 };
    r.route_card.set(pad, h - 92 - if alts_h > 0 { alts_h + 8 } else { 0 }, card_w.min(w - pad * 2), 80);
    r.alts_card.set(pad, h - 92, card_w.min(w - pad * 2), alts_h);
    let res_w = (300.max((w as f64 * 0.36) as i32)).min(470);
    let step_w = (300.max((w as f64 * 0.30) as i32)).min(400);
    r.results.set(pad, pad + 98, res_w.min(w - pad * 2), 260.min((h - 300).max(160)));
    r.steps.set(pad, pad + 98, step_w.min(w - pad * 2), (h - 230).max(120));

    // computeFloating
    let nav_h2 = nav_top_height(w, h);
    let bh2 = nav_bottom_height(w, h);
    let mut col_h = s.right_col_height;
    col_h = col_h.min(110.max(h - if s.navigating { pad + nav_h2 + bh2 + 40 } else { 110 }));
    let bar = !s.navigating && s.search_open;
    let bar_right = pad + bar_w.min(w - pad * 2);
    let bar_covers_col = bar && bar_right > w - 70;
    r.right_col.set(w - 70, if s.navigating { pad + nav_h2 + 12 } else if bar_covers_col { pad + 96 } else { pad }, 58, col_h);

    let bh3 = nav_bottom_height(w, h);
    let nm_w = 560.min(w - 24);
    r.no_map_card.set((w - nm_w) / 2, h - 92 - if s.navigating { bh3 + 20 } else { 40 }, nm_w, 92);
    let gc_w = 430.min(w - pad * 2);
    r.gpx_card.set(pad, (pad + 96).max(h - if s.navigating { bh3 + 92 } else { 100 } - 158), gc_w, 150);
    let tc_h = s.transit_card_height;
    let tc_w = (360.max((w as f64 * 0.34) as i32)).min(520);
    r.transit_card.set(pad, h - 96 - tc_h, tc_w.min(w - pad * 2), tc_h);

    // computeVisibility
    let bar_v = !s.navigating && s.search_open;
    r.btn_open_search.visible = !s.navigating && !bar_v;
    r.top_bar.visible = bar_v;
    r.cat_bar.visible = bar_v;
    r.nav_top.visible = s.navigating;
    r.nav_bottom.visible = s.navigating;
    r.route_card.visible = s.route_not_null && !s.navigating;
    r.alts_card.visible = alts_h > 0 && !s.navigating;
    r.transit_card.visible = !s.navigating && s.transit && !s.transit_plans_empty;
    // results / steps / right_col / no_map_card / gpx_card 可见性由业务自管，默认可见
    r
}
