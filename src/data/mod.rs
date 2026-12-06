// 数据层：对齐 nav-desktop data/（收藏、GPX 轨迹）
pub mod favorites;
pub mod gpx;

pub use favorites::{FavoriteEntry, Favorites, Group};
pub use gpx::{GpxFile, GpxPoint, GpxStats, TrackRecorder};
