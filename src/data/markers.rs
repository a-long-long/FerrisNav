// 地图标记（对齐 nav-desktop data/MapMarkers.java）：中心加标记、列表、设为导航目标、GPX 持久化。

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct MapMarker {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub color: String,
    pub description: String,
}

#[derive(Clone, Debug, Default)]
pub struct MapMarkers {
    pub markers: Vec<MapMarker>,
    path: PathBuf,
}

impl MapMarkers {
    pub fn path() -> PathBuf {
        let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME"))
            .unwrap_or_else(|_| ".".into());
        std::path::Path::new(&home).join(".navdesktop").join("markers.json")
    }

    pub fn load() -> Self {
        let path = Self::path();
        let markers = std::fs::read_to_string(&path).ok()
            .and_then(|s| serde_json::from_str::<Vec<MapMarker>>(&s).ok())
            .unwrap_or_default();
        Self { markers, path }
    }

    pub fn save(&self) -> Result<(), String> {
        if let Some(p) = self.path.parent() { let _ = std::fs::create_dir_all(p); }
        let json = serde_json::to_string_pretty(&self.markers).map_err(|e| e.to_string())?;
        std::fs::write(&self.path, json).map_err(|e| e.to_string())
    }

    /// 添加标记（避免 30m 内重复）
    pub fn add(&mut self, name: String, lat: f64, lon: f64) -> bool {
        if self.markers.iter().any(|m| {
            let dlat = (m.lat - lat).abs() * 111000.0;
            let dlon = (m.lon - lon).abs() * 111000.0 * lat.to_radians().cos().abs();
            (dlat * dlat + dlon * dlon).sqrt() < 30.0
        }) { return false; }
        self.markers.push(MapMarker {
            name, lat, lon, color: "#E67E22".into(), description: String::new(),
        });
        true
    }

    pub fn remove(&mut self, idx: usize) -> Option<MapMarker> {
        if idx < self.markers.len() { Some(self.markers.remove(idx)) } else { None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_dedup_and_remove() {
        let mut m = MapMarkers::default();
        assert!(m.add("A".into(), 31.0, 121.0));
        assert!(!m.add("B".into(), 31.00001, 121.0)); // 约 1m，重复
        assert!(m.add("C".into(), 31.01, 121.0));
        assert_eq!(m.markers.len(), 2);
        assert_eq!(m.remove(0).unwrap().name, "A");
        assert_eq!(m.markers.len(), 1);
    }
}
