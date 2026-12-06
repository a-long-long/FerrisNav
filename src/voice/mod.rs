// 语音模块: TTS 播报
// 参考 OsmAnd 的 espeak-ng 中文语音

pub mod router;
pub mod tts;

pub use router::VoiceRouter;
pub use tts::VoicePlayer;
