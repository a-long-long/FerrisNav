// TTS 语音播放器
// 后端: spd-say → espeak-ng → pico2wave

pub struct VoicePlayer {
    // TODO: TTS 状态
}

impl VoicePlayer {
    pub fn new() -> Self {
        Self {}
    }

    pub fn speak(&self, _text: &str) {
        // TODO: 调用系统 TTS
    }
}
