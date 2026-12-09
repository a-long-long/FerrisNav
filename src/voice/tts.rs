// TTS 语音播报：Piper 离线神经语音（CLI 子进程方案）
// 依赖: piper 二进制 (~20MB) + zh_CN-huayan-medium 模型 (~80MB)
// 首次使用时自动下载到 ~/.ferrisnav/piper/

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Piper 工作目录
fn piper_dir() -> PathBuf {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".to_string());
    let dir = Path::new(&home).join(".ferrisnav").join("piper");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// 获取 Piper 可执行文件路径
fn piper_bin() -> PathBuf {
    piper_dir().join(if cfg!(windows) { "piper.exe" } else { "piper" })
}

/// 获取语音模型路径
fn model_paths() -> Option<(PathBuf, PathBuf)> {
    let onnx = piper_dir().join("zh_CN-huayan-medium.onnx");
    let cfg = piper_dir().join("zh_CN-huayan-medium.onnx.json");
    if onnx.exists() && cfg.exists() {
        Some((onnx, cfg))
    } else {
        None
    }
}

/// 检查 Piper 是否可用
pub fn is_piper_available() -> bool {
    piper_bin().exists() && model_paths().is_some()
}

/// 首次启动时调用：若未安装则后台自动下载。
/// 失败后下次启动会重试（直到成功为止）。
pub fn auto_install_if_missing() {
    static TRIED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if TRIED.swap(true, std::sync::atomic::Ordering::SeqCst) { return; }
    if is_piper_available() { return; }
    std::thread::spawn(move || {
        println!("[TTS] 首次启动，后台下载 Piper 语音包...");
        if let Err(e) = download_piper() {
            eprintln!("[TTS] 语音包自动安装失败（可稍后手动重试）: {}", e);
            // 释放标志，下次启动重试
            TRIED.store(false, std::sync::atomic::Ordering::SeqCst);
        } else {
            println!("[TTS] 语音包安装完成");
        }
    });
}

/// 用户主动触发安装（带即时反馈）
pub fn install_now() -> Result<(), String> {
    download_piper()
}

/// 状态文本（供 UI 显示）
pub fn status_line() -> &'static str {
    if is_piper_available() { "已安装 · zh_CN-huayan-medium" }
    else if piper_bin().exists() || model_paths().is_some() { "部分安装 · 需补全" }
    else { "未安装" }
}

/// 语音播放器
pub struct VoicePlayer {
    tx: Sender<String>,
    enabled: Arc<AtomicBool>,
}

impl VoicePlayer {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel::<String>();
        let enabled = Arc::new(AtomicBool::new(true));
        let en = enabled.clone();
        std::thread::spawn(move || worker(rx, en));
        Self { tx, enabled }
    }

    pub fn backend_name(&self) -> &str {
        if is_piper_available() {
            "Piper TTS (zh_CN-huayan-medium)"
        } else {
            "Piper TTS (未安装模型)"
        }
    }

    pub fn usable(&self) -> bool { is_piper_available() }

    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Relaxed);
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub fn say(&self, text: &str) {
        if !self.is_enabled() || text.trim().is_empty() { return; }
        let _ = self.tx.send(text.to_string());
    }
}

impl Default for VoicePlayer {
    fn default() -> Self { Self::new() }
}

/// 后台播报线程：管道文本到 piper stdin，持续播放 WAV
fn worker(rx: Receiver<String>, enabled: Arc<AtomicBool>) {
    let paths = match model_paths() {
        Some(p) => p,
        None => {
            eprintln!("[TTS] Piper 模型未找到，请运行 download_piper()");
            return;
        }
    };

    // 启动 piper 常驻进程
    let mut child = match Command::new(piper_bin())
        .args([
            "-m", paths.0.to_str().unwrap(),
            "--output_raw",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            eprintln!("[TTS] 启动 piper 失败: {}", e);
            return;
        }
    };

    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();

    // 后台线程持续读取 stdout 并播放
    let play_enabled = enabled.clone();
    std::thread::spawn(move || {
        play_piper_stdout(stdout, play_enabled);
    });

    // 主循环：发送文本到 piper stdin
    for text in rx {
        if !enabled.load(Ordering::Relaxed) { continue; }
        let _ = writeln!(stdin, "{}", text);
        let _ = stdin.flush();
    }

    let _ = child.kill();
}

/// 播放 piper 输出的原始 16-bit PCM（16kHz mono）
fn play_piper_stdout(mut stdout: std::process::ChildStdout, enabled: Arc<AtomicBool>) {
    // piper --output_raw 输出 16kHz 16-bit mono PCM
    let sample_rate: u32 = 16000;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];

    loop {
        use std::io::Read;
        match stdout.read(&mut chunk) {
            Ok(0) => break, // EOF
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                // 攒够 ~100ms 数据就播放
                while buf.len() >= sample_rate as usize / 10 * 2 {
                    let chunk_data: Vec<u8> = buf.drain(..sample_rate as usize / 10 * 2).collect();
                    if !enabled.load(Ordering::Relaxed) { continue; }
                    if let Err(e) = play_raw_pcm(&chunk_data, sample_rate) {
                        eprintln!("[TTS] 播放错误: {}", e);
                    }
                }
            }
            Err(_) => break,
        }
    }
}

/// 播放原始 16-bit PCM 数据
fn play_raw_pcm(pcm: &[u8], sample_rate: u32) -> Result<(), String> {
    // 写临时 WAV 文件
    let wav = encode_wav_16bit(pcm, sample_rate);
    let wav_path = std::env::temp_dir().join("ferrisnav-tts-chunk.wav");
    std::fs::write(&wav_path, &wav).map_err(|e| format!("write: {}", e))?;

    // 用系统播放器播放
    let player = if cfg!(target_os = "linux") { "aplay" }
                 else if cfg!(target_os = "macos") { "afplay" }
                 else { "powershell" };

    let status = if cfg!(windows) {
        let ps = format!(
            "(New-Object Media.SoundPlayer '{}').PlaySync()",
            wav_path.to_string_lossy().replace('\\', "\\\\")
        );
        Command::new("powershell").args(["-NoProfile", "-Command", &ps])
            .stdout(Stdio::null()).stderr(Stdio::null()).status()
    } else {
        Command::new(player).arg(&wav_path)
            .stdout(Stdio::null()).stderr(Stdio::null()).status()
    };

    let _ = std::fs::remove_file(&wav_path);
    status.map(|_| ()).map_err(|e| format!("play: {}", e))
}

/// 编码 16-bit PCM WAV
fn encode_wav_16bit(pcm: &[u8], sample_rate: u32) -> Vec<u8> {
    let data_len = pcm.len() as u32;
    let mut buf = Vec::with_capacity(44 + pcm.len());

    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&(36 + data_len).to_le_bytes());
    buf.extend_from_slice(b"WAVE");
    buf.extend_from_slice(b"fmt ");
    buf.extend_from_slice(&16u32.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&sample_rate.to_le_bytes());
    buf.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    buf.extend_from_slice(&2u16.to_le_bytes());
    buf.extend_from_slice(&16u16.to_le_bytes());
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_len.to_le_bytes());
    buf.extend_from_slice(pcm);

    buf
}

// ---------- 模型/二进制下载 ----------

/// 下载 Piper 二进制和中文语音模型
pub fn download_piper() -> Result<(), String> {
    let dir = piper_dir();
    let bin_path = piper_bin();
    let model_onnx = dir.join("zh_CN-huayan-medium.onnx");
    let model_cfg = dir.join("zh_CN-huayan-medium.onnx.json");

    // 1. 下载 Piper 二进制
    if !bin_path.exists() {
        let arch = if cfg!(target_os = "linux") {
            "linux/x86_64"
        } else if cfg!(target_os = "macos") {
            "macos/universal"
        } else {
            "windows/x86_64"
        };
        let url = format!(
            "https://github.com/rhasspy/piper/releases/download/2023.11.14-2/piper_{}.tar.gz",
            arch
        );
        println!("[TTS] 下载 Piper 二进制...");
        download_and_extract(&url, &dir)?;
    }

    // 2. 下载中文模型
    if !model_onnx.exists() {
        let base = "https://huggingface.co/csukuangfj/vits-piper-zh_CN-huayan-medium/resolve/main";
        println!("[TTS] 下载中文语音模型 (~80MB)...");
        download_file(&format!("{}/zh_CN-huayan-medium.onnx", base), &model_onnx)?;
        download_file(&format!("{}/zh_CN-huayan-medium.onnx.json", base), &model_cfg)?;
    }

    // 设置可执行权限
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&bin_path, std::fs::Permissions::from_mode(0o755));
    }

    println!("[TTS] Piper 安装完成");
    Ok(())
}

fn download_and_extract(url: &str, dest_dir: &Path) -> Result<(), String> {
    let resp = ureq::get(url)
        .timeout(std::time::Duration::from_secs(120))
        .call()
        .map_err(|e| format!("下载失败: {}", e))?;

    let mut reader = resp.into_reader();
    let tmp = dest_dir.join("piper.tar.gz");
    {
        let mut f = std::fs::File::create(&tmp).map_err(|e| format!("create: {}", e))?;
        std::io::copy(&mut reader, &mut f).map_err(|e| format!("copy: {}", e))?;
    }
    // tar xzf
    let status = Command::new("tar")
        .args(["xzf", tmp.to_str().unwrap(), "-C", dest_dir.to_str().unwrap()])
        .stdout(Stdio::null()).stderr(Stdio::null())
        .status().map_err(|e| format!("tar: {}", e))?;
    let _ = std::fs::remove_file(&tmp);
    if !status.success() { return Err("解压失败".into()); }
    Ok(())
}

fn download_file(url: &str, dest: &Path) -> Result<(), String> {
    let resp = ureq::get(url)
        .timeout(std::time::Duration::from_secs(300))
        .call()
        .map_err(|e| format!("HTTP: {}", e))?;
    let mut reader = resp.into_reader();
    let mut file = std::fs::File::create(dest)
        .map_err(|e| format!("创建文件 {}: {}", dest.display(), e))?;
    std::io::copy(&mut reader, &mut file)
        .map_err(|e| format!("写入: {}", e))?;
    Ok(())
}

// ---------- 测试 ----------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_encoding_correct_header() {
        let pcm = vec![0u8, 0, 100, 0, 0, 0, 255, 127]; // 4 samples
        let wav = encode_wav_16bit(&pcm, 16000);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[12..16], b"fmt ");
        assert_eq!(&wav[20..22], 1u16.to_le_bytes());
        assert_eq!(&wav[22..24], 1u16.to_le_bytes());
        assert_eq!(&wav[24..28], 16000u32.to_le_bytes());
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(&wav[40..44], 8u32.to_le_bytes());
    }

    #[test]
    fn voice_player_creation_no_panic() {
        let v = VoicePlayer::new();
        let _ = v.backend_name();
    }

    #[test]
    fn model_paths_missing_no_panic() {
        let _ = model_paths(); // 不 panic
    }
}
