// TTS 语音播放器：对齐 nav-desktop route/Speech.java
// Windows: 常驻 PowerShell 调 System.Speech (SAPI)，失败回退每句一个进程
// Linux/macOS: spd-say → espeak-ng → espeak → pico2wave → festival 命令链
// 播报用后台线程 + mpsc 队列串行播放，天然不重叠（对齐 Speech 的 LinkedBlockingQueue）

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

/// 播放后端类型
#[derive(Clone, Debug, PartialEq)]
pub enum Backend {
    Sapi,
    Cmd(String), // 命令名
    None,
}

impl Backend {
    pub fn name(&self) -> &str {
        match self {
            Backend::Sapi => "Windows SAPI (System.Speech)",
            Backend::Cmd(c) => c,
            Backend::None => "静音（无可用 TTS 后端）",
        }
    }
}

/// 检测可用 TTS 后端（对齐 Speech.pickBackend / CmdBackend.detect）
pub fn detect_backend() -> Backend {
    // 环境变量强制（对齐 -Dnav.speech.backend）
    match std::env::var("FERRISNAV_TTS").unwrap_or_default().as_str() {
        "none" => return Backend::None,
        "sapi" => return Backend::Sapi,
        other if !other.is_empty() => return Backend::Cmd(other.to_string()),
        _ => {}
    }
    #[cfg(target_os = "windows")]
    {
        // Windows 优先 SAPI：检测 powershell 可用
        if has_command("powershell") { return Backend::Sapi; }
    }
    #[cfg(not(target_os = "windows"))]
    {
        for cmd in ["spd-say", "espeak-ng", "espeak", "pico2wave", "festival"] {
            if has_command(cmd) { return Backend::Cmd(cmd.to_string()); }
        }
    }
    Backend::None
}

fn has_command(name: &str) -> bool {
    let checker = if cfg!(target_os = "windows") { "where" } else { "which" };
    Command::new(checker).arg(name)
        .stdout(Stdio::null()).stderr(Stdio::null()).status()
        .map(|s| s.success()).unwrap_or(false)
}

/// 语音播放器（克隆句柄共享同一个后台队列）
#[derive(Clone)]
pub struct VoicePlayer {
    tx: Sender<String>,
    backend: Backend,
    enabled: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl VoicePlayer {
    /// 创建播放器并启动后台播报线程
    pub fn new() -> Self {
        let backend = detect_backend();
        let (tx, rx) = mpsc::channel::<String>();
        let enabled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let en = enabled.clone();
        let be = backend.clone();
        std::thread::spawn(move || worker(rx, be, en));
        Self { tx, backend, enabled }
    }

    pub fn backend_name(&self) -> &str { self.backend.name() }
    pub fn usable(&self) -> bool { self.backend != Backend::None }
    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, std::sync::atomic::Ordering::Relaxed);
    }
    pub fn is_enabled(&self) -> bool { self.enabled.load(std::sync::atomic::Ordering::Relaxed) }

    /// 排队播报一句（不阻塞 UI）
    pub fn say(&self, text: &str) {
        if !self.is_enabled() || text.trim().is_empty() { return; }
        let _ = self.tx.send(text.to_string());
    }
}

impl Default for VoicePlayer { fn default() -> Self { Self::new() } }

/// 后台播报线程：串行消费队列
fn worker(rx: Receiver<String>, backend: Backend, enabled: std::sync::Arc<std::sync::atomic::AtomicBool>) {
    // 预热：Windows 起常驻 PowerShell 会话（对齐 Speech.warmup）
    let mut session: Option<Child> = if backend == Backend::Sapi {
        start_sapi_session().ok()
    } else { None };

    while let Ok(text) = rx.recv() {
        if !enabled.load(std::sync::atomic::Ordering::Relaxed) { continue; }
        match &backend {
            Backend::Sapi => {
                if let Some(child) = session.as_mut() {
                    if speak_via_session(child, &text).is_err() {
                        let _ = child.kill();
                        session = None;
                    }
                }
                if session.is_none() {
                    speak_once_sapi(&text);
                    session = start_sapi_session().ok();
                }
            }
            Backend::Cmd(cmd) => speak_via_cmd(cmd, &text),
            Backend::None => {}
        }
    }
}

// ---------- Windows SAPI ----------

fn start_sapi_session() -> std::io::Result<Child> {
    let ps = r#"
Add-Type -AssemblyName System.Speech
$v = New-Object System.Speech.Synthesis.SpeechSynthesizer
$v.Rate = 1
$v.SelectVoiceByHints([System.Speech.Synthesis.VoiceGender]::NotSet, [System.Speech.Synthesis.VoiceAge]::NotSet, 0, [System.Globalization.CultureInfo]::new('zh-CN'))
while (($line = [Console]::In.ReadLine()) -ne $null) { $v.Speak($line) }
"#;
    Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", ps])
        .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn()
}

fn speak_via_session(child: &mut Child, text: &str) -> std::io::Result<()> {
    let stdin = child.stdin.as_mut().ok_or(std::io::Error::new(std::io::ErrorKind::BrokenPipe, "no stdin"))?;
    writeln!(stdin, "{}", escape_ps(text))?;
    stdin.flush()
}

fn speak_once_sapi(text: &str) {
    let ps = format!(
        "Add-Type -AssemblyName System.Speech; $v=New-Object System.Speech.Synthesis.SpeechSynthesizer; $v.Rate=1; try {{ $v.SelectVoiceByHints([System.Speech.Synthesis.VoiceGender]::NotSet,[System.Speech.Synthesis.VoiceAge]::NotSet,0,[System.Globalization.CultureInfo]::new('zh-CN')) }} catch {{}}; $v.Speak({})",
        ps_quote(text)
    );
    let _ = Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", &ps])
        .stdout(Stdio::null()).stderr(Stdio::null()).status();
}

fn ps_quote(s: &str) -> String { format!("'{}'", s.replace('\'', "''")) }
fn escape_ps(s: &str) -> String { s.replace('\n', " ").replace('\r', " ") }

// ---------- Linux/macOS 命令链 ----------

fn speak_via_cmd(cmd: &str, text: &str) {
    let mut c = match cmd {
        "spd-say" => { let mut x = Command::new("spd-say"); x.args(["-l", "zh", "-t", "%s", text]); x }
        "espeak-ng" | "espeak" => { let mut x = Command::new(cmd); x.args(["-v", "zh", "-s", "160", text]); x }
        "pico2wave" => return speak_pico(text),
        "festival" => {
            let mut x = Command::new("festival"); x.arg("--tts"); x.stdin(Stdio::piped()); x
        }
        _ => { let mut x = Command::new(cmd); x.arg(text); x }
    };
    c.stdout(Stdio::null()).stderr(Stdio::null());
    if cmd == "festival" {
        if let Ok(mut ch) = c.spawn() {
            if let Some(stdin) = ch.stdin.as_mut() { let _ = writeln!(stdin, "(SayText \"{}\")", text.replace('"', "\\\"")); }
            let _ = ch.wait();
        }
    } else {
        let _ = c.status();
    }
}

fn speak_pico(text: &str) {
    let wav = std::env::temp_dir().join("ferrisnav-tts.wav");
    if Command::new("pico2wave").args(["-w", &wav.to_string_lossy(), "-l", "zh-CN", text])
        .stdout(Stdio::null()).stderr(Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
    {
        let _ = Command::new("aplay").arg(&wav).stdout(Stdio::null()).stderr(Stdio::null()).status();
        let _ = std::fs::remove_file(&wav);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detect_backend_no_panic() {
        let b = detect_backend();
        assert!(!b.name().is_empty());
    }
    #[test]
    fn ps_quote_escapes_single_quote() {
        assert_eq!(ps_quote("前方右转"), "'前方右转'");
        assert_eq!(ps_quote("it's ok"), "'it''s ok'");
    }
}
