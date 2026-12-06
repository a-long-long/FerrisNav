// 3D 透视投影：把 2D 地图像素 + 高程（米）映射到透视屏幕坐标
// 相机置于视图中心南侧上空，俯视 pitch 度并始终看向中心（针孔模型）。
// pitch=90° 时退化为普通 2D 正射投影（h=0 时逐点重合）。

/// 透视相机参数（全部为屏幕像素单位）
#[derive(Clone, Copy, Debug)]
pub struct Perspective {
    pub cx: f64,
    pub cy: f64,
    pub focal: f64,
    pub sin_p: f64,
    pub cos_p: f64,
    pub z_scale: f64, // 米 → 屏幕像素
    pub near: f64,
    pub sin_yaw: f64,
    pub cos_yaw: f64,
}

impl Perspective {
    /// cx,cy = 视口中心绝对屏幕坐标；h_px = 视口高度（焦距基准）
    pub fn new(cx: f64, cy: f64, h_px: f64, pitch_deg: f64, exag: f64, zoom: f64, lat: f64) -> Self {
        Self::new_yaw(cx, cy, h_px, pitch_deg, 0.0, exag, zoom, lat)
    }

    /// 带地图旋转（yaw 度，顺时针为正）的相机构造
    pub fn new_yaw(cx: f64, cy: f64, h_px: f64, pitch_deg: f64, yaw_deg: f64,
                   exag: f64, zoom: f64, lat: f64) -> Self {
        let pitch = pitch_deg.clamp(10.0, 89.9).to_radians();
        let sin_p = pitch.sin();
        let cos_p = pitch.cos();
        let yaw = yaw_deg.to_radians();
        // 焦距取视口高度：pitch=90° 且 h=0 时投影因子为 1，与 2D 画布一致
        let focal = h_px.max(1.0);
        let m_per_px = 40075016.686 * lat.to_radians().cos() / (2f64.powf(zoom) * 256.0);
        let z_scale = exag.max(0.0) / m_per_px.max(1e-6);
        Self {
            cx, cy, focal, sin_p, cos_p, z_scale,
            near: focal * 0.02,
            sin_yaw: yaw.sin(), cos_yaw: yaw.cos(),
        }
    }

    /// 把相对视口中心的 2D 偏移 (dx,dy) 与高程 h（米，海平面=0）投影到绝对屏幕坐标。
    /// 位于相机背面或近裁剪面内时返回 None（调用方应丢弃该点）。
    #[inline]
    pub fn project(&self, dx: f64, dy: f64, h: f64) -> Option<(f64, f64)> {
        // 先绕视口中心旋转地图平面
        let rx = dx * self.cos_yaw - dy * self.sin_yaw;
        let ry = dx * self.sin_yaw + dy * self.cos_yaw;
        let z = h * self.z_scale;
        let denom = self.focal / self.sin_p - ry * self.cos_p - z * self.sin_p;
        if denom <= self.near { return None; }
        let sx = self.focal * rx / denom;
        let sy = self.focal * (ry * self.sin_p - z * self.cos_p) / denom;
        Some((sx + self.cx, sy + self.cy))
    }

    /// 逆投影：把透视屏幕坐标还原为 2D 地图像素偏移（按地面高程 0 处理）。
    pub fn unproject(&self, sx: f64, sy: f64) -> (f64, f64) {
        let sx1 = sx - self.cx;
        let sy1 = sy - self.cy;
        let ry = sy1 * self.focal / self.sin_p
            / (self.focal * self.sin_p + sy1 * self.cos_p);
        let denom = self.focal / self.sin_p - ry * self.cos_p;
        let rx = sx1 * denom / self.focal;
        (rx * self.cos_yaw + ry * self.sin_yaw, -rx * self.sin_yaw + ry * self.cos_yaw)
    }

    /// 近裁剪面之外的点：把分母钳到 near，使顶点被推到屏幕极远处由 egui 裁剪，
    /// 避免退化到视口中心而在地形网格上形成闪烁的黑斑。
    #[inline]
    pub fn project_clamped(&self, dx: f64, dy: f64, h: f64) -> (f64, f64) {
        if let Some(v) = self.project(dx, dy, h) { return v; }
        let z = h * self.z_scale;
        let rx = dx * self.cos_yaw - dy * self.sin_yaw;
        let ry = dx * self.sin_yaw + dy * self.cos_yaw;
        let denom = self.near;
        (self.focal * rx / denom + self.cx,
         self.focal * (ry * self.sin_p - z * self.cos_p) / denom + self.cy)
    }

    /// 沿视线的归一化深度（denom/focal，越小越近），供深度缓冲遮挡测试
    pub fn depth_latlon(&self, proj: &crate::model::proj::Proj, lat: f64, lon: f64, h: f64) -> f32 {
        let p = proj.from_latlon(lat, lon);
        let dx = p.0 as f64 - self.cx;
        let dy = p.1 as f64 - self.cy;
        let ry = dx * self.sin_yaw + dy * self.cos_yaw;
        let z = h * self.z_scale;
        let denom = self.focal / self.sin_p - ry * self.cos_p - z * self.sin_p;
        (denom.max(self.near) / self.focal) as f32
    }

    /// 地形网格点：把 (lat,lon,h) 经 2D 投影再透视变换（近处钳到屏幕外）。
    pub fn project_latlon_clamped(
        &self,
        proj: &crate::model::proj::Proj,
        lat: f64,
        lon: f64,
        h: f64,
    ) -> (f64, f64) {
        let p = proj.from_latlon(lat, lon);
        self.project_clamped(p.0 as f64 - self.cx, p.1 as f64 - self.cy, h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pitch: f64) -> Perspective {
        Perspective::new(600.0, 400.0, 800.0, pitch, 1.0, 15.0, 31.0)
    }

    #[test]
    fn top_down_matches_orthographic() {
        let cam = p(90.0);
        let (x, y) = cam.project(120.0, -80.0, 0.0).unwrap();
        assert!((x - 720.0).abs() < 0.5, "x={}", x);
        assert!((y - 320.0).abs() < 0.5, "y={}", y);
    }

    #[test]
    fn center_stays_center_at_any_pitch() {
        for pitch in [20.0, 45.0, 70.0, 89.0] {
            let cam = p(pitch);
            let (x, y) = cam.project(0.0, 0.0, 0.0).unwrap();
            assert!((x - 600.0).abs() < 1e-6 && (y - 400.0).abs() < 1e-6,
                "pitch={} -> ({},{})", pitch, x, y);
        }
    }

    #[test]
    fn distant_points_compress_and_elevation_lifts() {
        let cam = p(45.0);
        let (_, y_far) = cam.project(0.0, -200.0, 0.0).unwrap();
        let (_, y_near) = cam.project(0.0, 200.0, 0.0).unwrap();
        assert!(y_far < cam.cy, "far={}", y_far);
        assert!(y_near > cam.cy, "near={}", y_near);
        // 远处 200px 的屏幕位移应小于近处 200px（透视压缩）
        assert!((cam.cy - y_far).abs() < (y_near - cam.cy).abs());
        let (_, y_high) = cam.project(0.0, 0.0, 500.0).unwrap();
        assert!(y_high < cam.cy, "高地应向上抬起: {}", y_high);
    }

    #[test]
    fn unproject_roundtrip() {
        for pitch in [20.0, 45.0, 70.0, 89.9] {
            let cam = p(pitch);
            for &(dx, dy) in &[(0.0, 0.0), (150.0, -180.0), (-90.0, 120.0)] {
                let (sx, sy) = cam.project(dx, dy, 0.0).unwrap();
                let (ux, uy) = cam.unproject(sx, sy);
                assert!((ux - dx).abs() < 0.01 && (uy - dy).abs() < 0.01,
                    "pitch={} dx={} dy={} -> ({},{})", pitch, dx, dy, ux, uy);
            }
        }
    }

    #[test]
    fn yaw_rotation_roundtrip() {
        for yaw in [30.0, -45.0, 120.0] {
            let cam = Perspective::new_yaw(600.0, 400.0, 800.0, 45.0, yaw, 1.0, 15.0, 31.0);
            for &(dx, dy) in &[(100.0, -80.0), (-120.0, 60.0)] {
                let (sx, sy) = cam.project(dx, dy, 0.0).unwrap();
                let (ux, uy) = cam.unproject(sx, sy);
                assert!((ux - dx).abs() < 0.01 && (uy - dy).abs() < 0.01,
                    "yaw={} ({},{}) -> ({},{})", yaw, dx, dy, ux, uy);
            }
        }
    }

    #[test]
    fn behind_camera_is_culled() {
        let cam = p(45.0);
        assert!(cam.project(0.0, 5000.0, -2000.0).is_none());
    }
}
