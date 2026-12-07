// 数据层：对齐 nav-desktop data/（收藏、GPX 轨迹）
pub mod favorites;
pub mod downloader;
pub mod gpx;
pub mod markers;
pub mod parking;
pub mod resources;

pub use favorites::{FavoriteEntry, Favorites, Group};
pub use markers::{MapMarker, MapMarkers};
pub use parking::{Parking, ParkingSpot};
pub use resources::{ResourceKind, ResourceManager, ResourceManifest, ResourceRecord, ResourceState};
pub use gpx::{GpxFile, GpxPoint, GpxStats, TrackRecorder};
