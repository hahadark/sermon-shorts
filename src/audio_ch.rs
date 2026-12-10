//! 소리 채널 고르기: 그대로(스테레오) / 왼쪽만 / 오른쪽만 / 합쳐서 모노.
//! 값은 프로젝트마다 `"audioChannel": "stereo"|"left"|"right"|"mono"`. 없으면 그대로이고 아직 묻지 않은 것.
//! 미리보기(player)·내보내기(export)·목소리 크기 재기(voice)·음성 인식(stt)이 모두 같은 ffmpeg pan 필터를 쓴다.
//! 영상을 열면 좌우 크기(RMS)를 재서 한쪽이 거의 없거나 차이가 크면 어느 쪽만 쓸지 묻는다.
use serde_json::{Map, Value};
use std::path::Path;
use std::process::Stdio;

pub const KEY: &str = "audioChannel";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Channel { #[default] Stereo, Left, Right, Mono }

impl Channel {
    pub const ALL: [Channel; 4] = [Channel::Stereo, Channel::Left, Channel::Right, Channel::Mono];
    pub fn id(self) -> &'static str { match self { Channel::Stereo => "stereo", Channel::Left => "left", Channel::Right => "right", Channel::Mono => "mono" } }
    pub fn label(self) -> &'static str { match self { Channel::Stereo => "그대로(스테레오)", Channel::Left => "왼쪽만", Channel::Right => "오른쪽만", Channel::Mono => "합쳐서 모노" } }
    pub fn parse(s: &str) -> Option<Channel> { Channel::ALL.into_iter().find(|c| c.id() == s) }
    /// ffmpeg 필터 (그대로면 None). 결과는 두 채널에 같은 소리
    pub fn filter(self) -> Option<&'static str> {
        match self {
            Channel::Stereo => None,
            Channel::Left => Some("aformat=channel_layouts=stereo,pan=stereo|c0=c0|c1=c0"),
            Channel::Right => Some("aformat=channel_layouts=stereo,pan=stereo|c0=c1|c1=c1"),
            Channel::Mono => Some("aformat=channel_layouts=stereo,pan=stereo|c0=0.5*c0+0.5*c1|c1=0.5*c0+0.5*c1"),
        }
    }
}

/// 프로젝트에 저장한 값 (없으면 None = 아직 고르지 않음)
pub fn saved(rest: &Map<String, Value>) -> Option<Channel> { rest.get(KEY).and_then(|v| v.as_str()).and_then(Channel::parse) }
pub fn of(rest: &Map<String, Value>) -> Channel { saved(rest).unwrap_or_default() }

/// 좌우 크기 (RMS, dBFS). 두 채널 미만이거나 읽지 못하면 None.
/// 긴 영상은 고르게 떨어진 8곳에서 20초씩만 읽는다
pub fn measure(path: &Path, duration: f64, channels: u32) -> Option<(f64, f64)> {
    if channels < 2 { return None; }
    const RATE: u32 = 8000;
    let parts: Vec<(f64, f64)> = if duration <= 200.0 { vec![(0.0, duration.max(1.0))] } else { (0..8).map(|i| ((duration - 20.0) * (i as f64 + 0.5) / 8.0, 20.0)).collect() };
    let (mut l, mut r, mut n) = (0f64, 0f64, 0u64);
    for (at, len) in parts {
        let o = crate::media::command("ffmpeg").args(["-v", "error", "-nostdin", "-ss", &format!("{at:.3}"), "-t", &format!("{len:.3}"), "-i"]).arg(path)
            .args(["-vn", "-af", "aformat=channel_layouts=stereo", "-ar", &RATE.to_string(), "-f", "s16le", "-"]).stdin(Stdio::null()).output().ok()?;
        for f in o.stdout.chunks_exact(4) {
            let a = i16::from_le_bytes([f[0], f[1]]) as f64 / 32768.0;
            let b = i16::from_le_bytes([f[2], f[3]]) as f64 / 32768.0;
            l += a * a; r += b * b; n += 1;
        }
    }
    if n == 0 { return None; }
    let db = |s: f64| if s <= 0.0 { -120.0 } else { (10.0 * (s / n as f64).log10()).max(-120.0) };
    Some((db(l), db(r)))
}

/// 거의 무음으로 보는 크기 · 한쪽만 쓰자고 묻는 좌우 차이 (dB)
const SILENT_DB: f64 = -55.0;
const DIFF_DB: f64 = 10.0;

/// 좌우 크기 → (권하는 채널, 물어볼 글). 물을 것이 없으면 None
pub fn advice(l: f64, r: f64) -> Option<(Channel, String)> {
    let (quiet, loud) = (l.min(r), l.max(r));
    // 둘 다 거의 없으면 묻지 않는다
    if loud < SILENT_DB || loud - quiet < DIFF_DB { return None; }
    let (weak, strong, use_) = if l < r { ("왼쪽", "오른쪽", Channel::Right) } else { ("오른쪽", "왼쪽", Channel::Left) };
    let q = if quiet < SILENT_DB && loud - quiet >= 20.0 { format!("{weak} 소리가 거의 없습니다. {strong}만 쓸까요?") }
        else { format!("{weak} 소리가 {strong}보다 {:.0}dB 작습니다. {strong}만 쓸까요?", loud - quiet) };
    Some((use_, q))
}
