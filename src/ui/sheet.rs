// 卡片式 Bottom Sheet 三态（对齐 OsmAnd MapContextMenuFragment.HEADER/HALF/FULL）：
// 折叠仅显示标题条、半屏 45%、全屏 92%，点击把手循环切换。

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetState { Collapsed, Half, Full }

impl SheetState {
    pub fn next(self) -> Self {
        match self {
            SheetState::Collapsed => SheetState::Half,
            SheetState::Half => SheetState::Full,
            SheetState::Full => SheetState::Collapsed,
        }
    }

    /// 相对屏幕高度的内容高度
    pub fn height_ratio(self) -> f32 {
        match self {
            SheetState::Collapsed => 0.08,
            SheetState::Half => 0.45,
            SheetState::Full => 0.92,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SheetState::Collapsed => "展开",
            SheetState::Half => "全屏",
            SheetState::Full => "收起",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycles_three_states() {
        let s = SheetState::Collapsed;
        assert_eq!(s.next(), SheetState::Half);
        assert_eq!(s.next().next(), SheetState::Full);
        assert_eq!(s.next().next().next(), SheetState::Collapsed);
    }

    #[test]
    fn heights_are_monotonic() {
        assert!(SheetState::Collapsed.height_ratio() < SheetState::Half.height_ratio());
        assert!(SheetState::Half.height_ratio() < SheetState::Full.height_ratio());
        assert!(SheetState::Full.height_ratio() <= 1.0);
    }
}
