// 渲染回归测试：离屏渲染 + 像素差异比对
//
// 对齐 OsmAnd-rendering-tests：
//   1. 给定 OBF + 样式 + 视口参数，渲染固定尺寸 PNG/RGBA
//   2. 与基线（golden）图像比对像素哈希/差异
//   3. 超阈值则报回归
//
// 设计：
//   - golden 图像存放 tests/golden/，首次运行时自动生成
//   - 像素比对用简单哈希 + 差异阈值（避免抗锯齿误报）
//   - 不引入 imageproc 等重型依赖

use std::path::{Path, PathBuf};

/// 像素缓冲区（RGBA8888）
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Frame {
    pub fn new(width: u32, height: u32) -> Self {
        Self { width, height, rgba: vec![0u8; (width * height * 4) as usize] }
    }

    pub fn from_rgba(width: u32, height: u32, rgba: Vec<u8>) -> Result<Self, String> {
        let expected = (width * height * 4) as usize;
        if rgba.len() != expected {
            return Err(format!("缓冲区大小不匹配: 期望 {}，实际 {}", expected, rgba.len()));
        }
        Ok(Self { width, height, rgba })
    }

    /// 计算均值哈希（aHash）：缩放到 8x8 取灰度，与均值比较
    /// 用于快速判断两帧是否明显不同
    pub fn average_hash(&self) -> u64 {
        const SIZE: usize = 8;
        let mut gray = [0u8; SIZE * SIZE];
        for (i, slot) in gray.iter_mut().enumerate() {
            let fx = (i % SIZE) as f32 / SIZE as f32 * self.width as f32;
            let fy = (i / SIZE) as f32 / SIZE as f32 * self.height as f32;
            let x = fx.min(self.width as f32 - 1.0) as u32;
            let y = fy.min(self.height as f32 - 1.0) as u32;
            let idx = ((y * self.width + x) * 4) as usize;
            let r = self.rgba[idx] as u32;
            let g_ch = self.rgba[idx + 1] as u32;
            let b = self.rgba[idx + 2] as u32;
            *slot = ((r + g_ch + b) / 3) as u8;
        }
        let avg: u32 = gray.iter().map(|&v| v as u32).sum::<u32>() / (SIZE * SIZE) as u32;
        let mut hash = 0u64;
        for (i, &g) in gray.iter().enumerate() {
            if g as u32 > avg {
                hash |= 1u64 << i;
            }
        }
        hash
    }

    /// 汉明距离（两 hash 不同的位数）
    pub fn hamming_distance(a: u64, b: u64) -> u32 {
        (a ^ b).count_ones()
    }

    /// 逐像素差异率（0.0 ~ 1.0）
    /// 仅比对 RGB 通道（忽略 alpha），每通道差值 < 16 视为相同
    pub fn diff_ratio(&self, other: &Frame) -> Result<f64, String> {
        if self.width != other.width || self.height != other.height {
            return Err(format!("尺寸不匹配: {}x{} vs {}x{}",
                self.width, self.height, other.width, other.height));
        }
        let total = (self.width * self.height) as usize;
        let mut diff = 0usize;
        for i in (0..self.rgba.len()).step_by(4) {
            let dr = (self.rgba[i] as i16 - other.rgba[i] as i16).abs();
            let dg = (self.rgba[i+1] as i16 - other.rgba[i+1] as i16).abs();
            let db = (self.rgba[i+2] as i16 - other.rgba[i+2] as i16).abs();
            if dr >= 16 || dg >= 16 || db >= 16 {
                diff += 1;
            }
        }
        Ok(diff as f64 / total as f64)
    }

    /// 非空白像素占比（判断帧是否真的渲染了内容）
    pub fn content_ratio(&self) -> f64 {
        let mut nonblank = 0usize;
        for i in (0..self.rgba.len()).step_by(4) {
            let r = self.rgba[i] as u32;
            let g = self.rgba[i+1] as u32;
            let b = self.rgba[i+2] as u32;
            // 背景近似白（>240）或黑（<15）视为空白
            if !(r > 240 && g > 240 && b > 240) && !(r < 15 && g < 15 && b < 15) {
                nonblank += 1;
            }
        }
        nonblank as f64 / (self.width * self.height) as f64
    }
}

/// 渲染回归结果
#[derive(Clone, Debug)]
pub struct RegressionResult {
    /// 与基线的差异率（0~1）
    pub diff_ratio: f64,
    /// 是否通过（差异率 < 阈值）
    pub passed: bool,
    /// 当前帧的内容占比（空白检测）
    pub content_ratio: f64,
}

/// 默认差异阈值：5%（抗锯齿/字体渲染允许的合理漂移）
pub const DEFAULT_THRESHOLD: f64 = 0.05;

/// 比对两帧是否一致（带阈值）
pub fn compare(current: &Frame, baseline: &Frame, threshold: f64) -> RegressionResult {
    let diff = current.diff_ratio(baseline).unwrap_or(1.0);
    let content = current.content_ratio();
    RegressionResult {
        diff_ratio: diff,
        passed: diff < threshold,
        content_ratio: content,
    }
}

/// Golden 图像目录（CI 中 git 跟踪）
pub fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("golden")
}

// ---------- 测试 ----------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_rejects_mismatched_size() {
        assert!(Frame::from_rgba(10, 10, vec![0u8; 100]).is_err());
    }

    #[test]
    fn identical_frame_has_zero_diff() {
        let f = Frame::from_rgba(4, 4, vec![128u8; 4*4*4]).unwrap();
        let diff = f.diff_ratio(&f).unwrap();
        assert_eq!(diff, 0.0);
    }

    #[test]
    fn identical_frame_passes_regression() {
        let f = Frame::from_rgba(8, 8, vec![100u8; 8*8*4]).unwrap();
        let result = compare(&f, &f, DEFAULT_THRESHOLD);
        assert!(result.passed);
        assert_eq!(result.diff_ratio, 0.0);
    }

    #[test]
    fn different_frames_have_diff_above_threshold() {
        let a = Frame::from_rgba(4, 4, vec![255u8; 4*4*4]).unwrap();  // 全白
        let b = Frame::from_rgba(4, 4, vec![0u8; 4*4*4]).unwrap();    // 全黑
        let result = compare(&a, &b, DEFAULT_THRESHOLD);
        assert!(!result.passed);
        assert!(result.diff_ratio > 0.5);
    }

    #[test]
    fn content_ratio_detects_blank_frame() {
        let blank = Frame::from_rgba(4, 4, vec![255u8; 4*4*4]).unwrap();  // 全白
        assert!(blank.content_ratio() < 0.01);
        let mixed = Frame::from_rgba(4, 4, {
            let mut v = vec![255u8; 4*4*4];
            // 中间 2x2 填红色
            for y in 1..3 {
                for x in 1..3 {
                    let idx = ((y*4+x)*4) as usize;
                    v[idx] = 200; v[idx+1] = 30; v[idx+2] = 30;
                }
            }
            v
        }).unwrap();
        assert!(mixed.content_ratio() > 0.1);
    }

    #[test]
    fn hamming_distance_identical_is_zero() {
        assert_eq!(Frame::hamming_distance(0b1111, 0b1111), 0);
        assert_eq!(Frame::hamming_distance(0b1111, 0b0000), 4);
    }
}
