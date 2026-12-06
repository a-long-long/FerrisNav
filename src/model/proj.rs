// 经纬度 ↔ 屏幕像素的 Web Mercator 投影（含旋转与缩放）：对齐 nav-desktop model/Proj.java
// 使用 31 级瓦片坐标（OsmAnd MapUtils 等价实现）

const MAX31: f64 = 2147483648.0; // 2^31

pub fn lon_to_x31(lon: f64) -> f64 {
    ((lon + 180.0) / 360.0 * MAX31).round()
}
pub fn lat_to_y31(lat: f64) -> f64 {
    let l = lat.max(-85.0511).min(85.0511);
    let t = (l.to_radians().tan() + 1.0 / l.to_radians().cos()).ln();
    ((0.5 - t / (2.0 * std::f64::consts::PI)) * MAX31).round()
}
pub fn x31_to_lon(x: f64) -> f64 {
    x / MAX31 * 360.0 - 180.0
}
pub fn y31_to_lat(y: f64) -> f64 {
    let n = std::f64::consts::PI - 2.0 * std::f64::consts::PI * y / MAX31;
    n.sinh().atan() * 180.0 / std::f64::consts::PI
}

fn clamp31(v: f64) -> f64 { v.round().max(0.0).min(MAX31 - 1.0) }

#[derive(Clone, Copy, Debug)]
pub struct Proj {
    pub cx31: f64,
    pub cy31: f64,
    pub k: f64,
    pub cos: f64,
    pub sin: f64,
    pub hw: f64,
    pub hh: f64,
}

impl Proj {
    pub fn new(lat: f64, lon: f64, zoom: f64, rotate: f64, w: f32, h: f32) -> Self {
        Self {
            cx31: lon_to_x31(lon),
            cy31: lat_to_y31(lat),
            k: 2f64.powf(zoom) * 256.0 / MAX31,
            cos: rotate.cos(),
            sin: rotate.sin(),
            hw: w as f64 / 2.0,
            hh: h as f64 / 2.0,
        }
    }

    pub fn from_latlon(&self, lat: f64, lon: f64) -> egui_pos {
        let dx = (lon_to_x31(lon) - self.cx31) * self.k;
        let dy = (lat_to_y31(lat) - self.cy31) * self.k;
        egui_pos((dx * self.cos - dy * self.sin + self.hw) as f32,
                 (dx * self.sin + dy * self.cos + self.hh) as f32)
    }
    pub fn px(&self, x31: f64, y31: f64) -> f32 {
        let dx = (x31 - self.cx31) * self.k;
        let dy = (y31 - self.cy31) * self.k;
        (dx * self.cos - dy * self.sin + self.hw) as f32
    }
    pub fn py(&self, x31: f64, y31: f64) -> f32 {
        let dx = (x31 - self.cx31) * self.k;
        let dy = (y31 - self.cy31) * self.k;
        (dx * self.sin + dy * self.cos + self.hh) as f32
    }
    pub fn lat_of(&self, sx: f64, sy: f64) -> f64 {
        let dx = sx - self.hw;
        let dy = sy - self.hh;
        let ry = -dx * self.sin + dy * self.cos;
        y31_to_lat(clamp31(self.cy31 + ry / self.k))
    }
    pub fn lon_of(&self, sx: f64, sy: f64) -> f64 {
        let dx = sx - self.hw;
        let dy = sy - self.hh;
        let rx = dx * self.cos + dy * self.sin;
        x31_to_lon(clamp31(self.cx31 + rx / self.k))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct egui_pos(pub f32, pub f32);
impl From<egui_pos> for eframe::egui::Pos2 {
    fn from(p: egui_pos) -> Self { eframe::egui::pos2(p.0, p.1) }
}
