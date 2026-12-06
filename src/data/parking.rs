// 停车点记录（对齐 nav-desktop core/Parking.java）：记录当前中心位置、已停时长、持久化。

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ParkingSpot {
    pub lat: f64,
    pub lon: f64,
    pub since: i64,
    pub name: String,
}

#[derive(Clone, Debug, Default)]
pub struct Parking {
    pub spots: Vec<ParkingSpot>,
    path: PathBuf,
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

impl Parking {
    pub fn path() -> PathBuf {
        let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME"))
            .unwrap_or_else(|_| ".".into());
        std::path::Path::new(&home).join(".navdesktop").join("parking.json")
    }

    pub fn load() -> Self {
        let path = Self::path();
        let spots = std::fs::read_to_string(&path).ok()
            .and_then(|s| serde_json::from_str::<Vec<ParkingSpot>>(&s).ok())
            .unwrap_or_default();
        Self { spots, path }
    }

    pub fn save(&self) -> Result<(), String> {
        if let Some(p) = self.path.parent() { let _ = std::fs::create_dir_all(p); }
        let json = serde_json::to_string_pretty(&self.spots).map_err(|e| e.to_string())?;
        std::fs::write(&self.path, json).map_err(|e| e.to_string())
    }

    pub fn record(&mut self, lat: f64, lon: f64, name: String) {
        self.spots.push(ParkingSpot { lat, lon, since: now(), name });
    }

    pub fn clear(&mut self) { self.spots.clear(); }

    /// 已停分钟数
    pub fn minutes(spot: &ParkingSpot) -> i64 { (now() - spot.since).max(0) / 60 + 1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_and_clear() {
        let mut p = Parking::default();
        p.record(31.0, 121.0, "公司".into());
        assert_eq!(p.spots.len(), 1);
        assert_eq!(p.spots[0].name, "公司");
        assert!(Parking::minutes(&p.spots[0]) >= 1);
        p.clear();
        assert!(p.spots.is_empty());
    }
}
