//! 영상·소리 싱크 수동 조정 ("소리 위치"): 원본의 소리가 화면보다 빠르거나 늦을 때 소리를 늦추거나 앞당긴다.
//! 값은 프로젝트마다 `"audioOffset": 초` (+ 는 소리를 늦춤, − 는 소리를 앞당김). 기본 0.
//! 자막·컷 시각은 **소리 기준**(음성 인식이 소리를 듣고 만든 시각)이라 소리와 함께 움직인다:
//! 남긴 구간 [a, b) 는 소리 [a, b) 와 자막을 그대로 쓰고, 화면만 원본 [a + d, b + d) 에서 가져온다.
//! (화면에서 보면 소리가 d 초 늦어진 것과 같다.) 원본 0초보다 앞·끝보다 뒤의 화면은 첫·마지막 장면을 붙들어 채운다.
//! 미리보기(player)와 내보내기(export)가 같은 계산(video_window)을 쓴다.
use serde_json::{Map, Value};

/// 프로젝트 파일 항목 이름
pub const KEY: &str = "audioOffset";
/// 조절 범위 (초)
pub const MAX: f64 = 2.0;

/// ms 단위로 반올림하고 범위 안으로
pub fn clamp(x: f64) -> f64 {
    if !x.is_finite() { return 0.0; }
    let v = (x.clamp(-MAX, MAX) * 1000.0).round() / 1000.0;
    if v == 0.0 { 0.0 } else { v }
}

/// 프로젝트 rest 에서 읽기 (없거나 이상하면 0)
pub fn of(rest: &Map<String, Value>) -> f64 { rest.get(KEY).and_then(|v| v.as_f64()).map(clamp).unwrap_or(0.0) }

/// 프로젝트 rest 에 쓰기 (0 이면 항목을 지워 예전 파일과 똑같이)
pub fn set(rest: &mut Map<String, Value>, d: f64) {
    let d = clamp(d);
    if d == 0.0 { rest.remove(KEY); } else { rest.insert(KEY.into(), serde_json::json!(d)); }
}

/// 구간 하나에 쓸 화면: 앞에 lead 초 동안 첫 장면을 붙들고, 그 뒤 원본 [src_start, src_end)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window { pub lead: f64, pub src_start: f64, pub src_end: f64 }
impl Window {
    pub fn dur(&self) -> f64 { (self.src_end - self.src_start).max(0.0) }
}

/// 소리 구간 [a, b) 에 맞출 화면 (d: 오프셋 초, + 는 소리를 늦춤)
pub fn video_window(a: f64, b: f64, d: f64) -> Window {
    let (s, e) = (a + d, b + d);
    let s0 = s.max(0.0);
    let lead = (s0 - s).clamp(0.0, (b - a).max(0.0));
    Window { lead, src_start: s0, src_end: e.max(s0) }
}

/// 사람이 읽는 값 ("+0.12초", "0초")
pub fn describe(d: f64) -> String {
    let d = clamp(d);
    if d == 0.0 { return "0초".into(); }
    let mut t = format!("{:.3}", d.abs());
    if t.ends_with('0') { t.pop(); }
    format!("{}{t}초", if d > 0.0 { "+" } else { "-" })
}
