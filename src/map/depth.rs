// 3D 地形像素级深度缓冲：地形三角形栅格化时写入每像素深度（0=近，1=远），
// 注记/POI 绘制前查询深度判断是否被地形遮挡，替代原来的 3 点采样近似。

#[derive(Clone, Debug)]
pub struct DepthBuffer {
    pub width: usize,
    pub height: usize,
    data: Vec<f32>,
}

impl DepthBuffer {
    pub fn new(width: usize, height: usize) -> Self {
        Self { width, height, data: vec![f32::INFINITY; width * height] }
    }

    pub fn resize(&mut self, width: usize, height: usize) {
        if self.width != width || self.height != height {
            self.width = width;
            self.height = height;
            self.data = vec![f32::INFINITY; width * height];
        }
    }

    pub fn clear(&mut self) {
        for d in &mut self.data { *d = f32::INFINITY; }
    }

    /// 读取像素深度（屏幕坐标相对绘制区左上角）；越界视为无遮挡
    pub fn at(&self, x: f32, y: f32) -> f32 {
        let (x, y) = (x as i32, y as i32);
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return f32::INFINITY;
        }
        self.data[y as usize * self.width + x as usize]
    }

    /// 该屏幕位置是否被深度更小的地形遮挡（depth 是待绘制物体的深度）
    pub fn occluded(&self, x: f32, y: f32, depth: f32) -> bool {
        self.at(x, y) < depth - 1e-4
    }

    /// 用重心坐标插值写入三角形深度（顶点 (x,y,depth)；depth 越小越近）
    pub fn write_triangle(&mut self, v: &[(f32, f32, f32); 3]) {
        let min_x = v.iter().map(|p| p.0).fold(f32::INFINITY, f32::min).floor() as i32;
        let max_x = v.iter().map(|p| p.0).fold(f32::NEG_INFINITY, f32::max).ceil() as i32;
        let min_y = v.iter().map(|p| p.1).fold(f32::INFINITY, f32::min).floor() as i32;
        let max_y = v.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max).ceil() as i32;
        let area = edge((v[0].0, v[0].1), (v[1].0, v[1].1), (v[2].0, v[2].1));
        if area.abs() < 1e-6 { return; }
        let (ax, ay) = (v[0].0, v[0].1);
        let (bx, by) = (v[1].0, v[1].1);
        let (cx, cy) = (v[2].0, v[2].1);
        for py in min_y.max(0)..=max_y.min(self.height as i32 - 1) {
            for px in min_x.max(0)..=max_x.min(self.width as i32 - 1) {
                // 像素中心
                let (x, y) = (px as f32 + 0.5, py as f32 + 0.5);
                let w0 = edge((bx, by), (cx, cy), (x, y)) / area;
                let w1 = edge((cx, cy), (ax, ay), (x, y)) / area;
                let w2 = edge((ax, ay), (bx, by), (x, y)) / area;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 { continue; }
                let d = w0 * v[0].2 + w1 * v[1].2 + w2 * v[2].2;
                let i = py as usize * self.width + px as usize;
                if d < self.data[i] { self.data[i] = d; }
            }
        }
    }
}

fn edge(a: (f32, f32), b: (f32, f32), p: (f32, f32)) -> f32 {
    (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triangle_writes_interpolated_depth() {
        let mut b = DepthBuffer::new(16, 16);
        b.write_triangle(&[(0.0, 0.0, 0.1), (10.0, 0.0, 0.1), (10.0, 10.0, 0.9)]);
        assert!(b.at(2.0, 2.0) < 0.5, "近端深度 {}", b.at(2.0, 2.0));
        assert!(b.at(9.0, 0.0) < 0.2, "底边附近应接近 0.1：{}", b.at(9.0, 0.0));
        assert!(b.at(15.0, 15.0).is_infinite());
        assert!(b.occluded(5.0, 5.0, 0.95));
        assert!(!b.occluded(5.0, 5.0, 0.05));
    }

    #[test]
    fn near_triangle_overwrites_far() {
        let mut b = DepthBuffer::new(8, 8);
        b.write_triangle(&[(0.0, 0.0, 0.8), (8.0, 0.0, 0.8), (8.0, 8.0, 0.8)]);
        assert!((b.at(4.0, 4.0) - 0.8).abs() < 1e-4);
        b.write_triangle(&[(0.0, 0.0, 0.2), (8.0, 0.0, 0.2), (8.0, 8.0, 0.2)]);
        assert!((b.at(4.0, 4.0) - 0.2).abs() < 1e-4, "近处应覆盖远处");
    }

    #[test]
    fn clear_and_resize() {
        let mut b = DepthBuffer::new(4, 4);
        b.write_triangle(&[(0.0, 0.0, 0.5), (4.0, 0.0, 0.5), (4.0, 4.0, 0.5)]);
        b.clear();
        assert!(b.at(2.0, 2.0).is_infinite());
        b.resize(8, 8);
        assert_eq!((b.width, b.height), (8, 8));
        assert!(b.at(2.0, 2.0).is_infinite());
    }

    #[test]
    fn occlusion_check_at_terrain_slope() {
        // 近处坡面（深度 0.2）挡住远处同像素的注记（深度 0.8），但挡不住更近的飞行器
        let mut b = DepthBuffer::new(16, 16);
        b.write_triangle(&[(0.0, 0.0, 0.2), (16.0, 0.0, 0.2), (16.0, 16.0, 0.2)]);
        assert!(b.occluded(8.0, 8.0, 0.8));
        assert!(!b.occluded(8.0, 8.0, 0.1));
        assert!(!b.occluded(20.0, 8.0, 0.8), "越界视为无遮挡");
    }

    #[test]
    fn degenerate_triangle_is_noop() {
        let mut b = DepthBuffer::new(4, 4);
        b.write_triangle(&[(0.0, 0.0, 0.5), (1.0, 1.0, 0.5), (2.0, 2.0, 0.5)]);
        assert!(b.at(1.0, 1.0).is_infinite());
    }
}
