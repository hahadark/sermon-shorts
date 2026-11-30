//! 자동 정리 계산이 Electron(disfluency.js·gaps.js·silence.js)과 같은지 (tests/gen_tidy_fixture.js 로 만든 자료)
use serde_json::Value;
use sermon_shorts::{edl, model::{EditSettings, Overrides, Word}, tidy};

fn fixture() -> Value { serde_json::from_str(&std::fs::read_to_string("tests/fixtures/tidy_cases.json").unwrap()).unwrap() }
fn close(a: f64, b: f64) -> bool { (a - b).abs() < 1e-9 }

fn same_plan(name: &str, p: &tidy::GapPlan, j: &Value) {
    let cb: Vec<usize> = j["cutBefore"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as usize).collect();
    assert_eq!(p.cut_before, cb, "{name} cutBefore");
    assert_eq!(p.cuts as u64, j["cuts"].as_u64().unwrap(), "{name} cuts");
    assert!(close(p.saved_sec, j["savedSec"].as_f64().unwrap()), "{name} savedSec {} vs {}", p.saved_sec, j["savedSec"]);
    let ov = j["overrides"].as_object().unwrap();
    assert_eq!(p.overrides.len(), ov.len(), "{name} overrides 수");
    for (k, v) in ov { assert!(p.overrides.get(k).is_some_and(|x| close(*x, v.as_f64().unwrap())), "{name} override {k}"); }
}

#[test]
fn fillers_match() {
    let f = fixture();
    for c in f["fillers"].as_array().unwrap() {
        let t = c["text"].as_str().unwrap();
        assert_eq!(tidy::is_filler(t), c["filler"].as_bool().unwrap(), "isFiller({t})");
        assert_eq!(tidy::core(t), c["core"].as_str().unwrap(), "core({t})");
    }
}

#[test]
fn plans_match() {
    let f = fixture();
    let settings = EditSettings { pad_before: 0.1, pad_after: 0.15, fade_ms: 10.0, max_line_chars: Some(14.0), split_long_words: true, semantic_breaks: true };
    for c in f["cases"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let words: Vec<Word> = serde_json::from_value(c["words"].clone()).unwrap();
        let segs = edl::build_segments(&words, &settings, &Overrides::default(), Some(145.0), None);
        let js_segs = c["segs"].as_array().unwrap();
        let rp: Vec<(f64, f64)> = segs.iter().map(|s| (s.start, s.end)).collect();
        let jp: Vec<(f64, f64)> = js_segs.iter().map(|j| (j["start"].as_f64().unwrap(), j["end"].as_f64().unwrap())).collect();
        if rp.len() != jp.len() || rp.iter().zip(&jp).any(|(a, b)| !close(a.0, b.0) || !close(a.1, b.1)) { only_deleted_audio_removed(name, &words, &rp, &jp); }
        // 정리 계산은 JS 와 같은 구간을 넣어 견준다 (구간 계산이 일부러 다른 자리가 있어도 정리 계산 자체는 같아야 함).
        // JSON 에서 읽은 값은 마지막 자리가 달라질 수 있어(경계값 비교가 뒤집힘) JS 와 같은 셈(단어 시각 ± 여유)으로 다시 만든다
        let segs: Vec<edl::Segment> = js_segs.iter().map(|j| {
            let (f, l) = (j["firstWordId"].as_i64().unwrap(), j["lastWordId"].as_i64().unwrap());
            let kept: Vec<&Word> = words.iter().filter(|w| w.id >= f && w.id <= l && !w.del && w.timed()).collect();
            let start = (kept.iter().map(|w| w.start).fold(f64::INFINITY, f64::min) - settings.pad_before).clamp(0.0, 145.0);
            let end = (kept.iter().map(|w| w.end).fold(f64::NEG_INFINITY, f64::max) + settings.pad_after).clamp(0.0, 145.0);
            assert!(close(start, j["start"].as_f64().unwrap()) && close(end, j["end"].as_f64().unwrap()), "{name} JS 구간 다시 만들기");
            edl::Segment { id: format!("seg:{f}"), first_word_id: f, last_word_id: l, start, end, piece: None }
        }).collect();
        let sil: Vec<tidy::Silence> = c["silences"].as_array().unwrap().iter().map(|s| tidy::Silence { start: s["start"].as_f64().unwrap(), end: s["end"].as_f64().unwrap() }).collect();
        let ps = tidy::pauses(&words, &segs, 0.5);
        let jp = c["pauses"].as_array().unwrap();
        assert_eq!(ps.len(), jp.len(), "{name} 쉼 수");
        for (a, b) in ps.iter().zip(jp) { assert!(a.i as u64 == b["i"].as_u64().unwrap() && a.prev as u64 == b["prev"].as_u64().unwrap() && close(a.gap, b["gap"].as_f64().unwrap()), "{name} 쉼"); }
        same_plan(&format!("{name} timing"), &tidy::gap_cuts_by_timing(&words, &segs, 0.3, 0.08, 0.12), &c["timing"]);
        same_plan(&format!("{name} plan1"), &tidy::plan_gap_cuts(&words, &segs, &sil, 0.08, 0.12, 0.15), &c["plan1"]);
        same_plan(&format!("{name} plan2"), &tidy::plan_gap_cuts(&words, &segs, &sil, 0.05, 0.07, 0.08), &c["plan2"]);
    }
}

#[test]
fn silence_log_match() {
    let f = fixture();
    let log = f["log"].as_str().unwrap();
    let cmp = |got: Vec<tidy::Silence>, want: &Value| {
        let w = want.as_array().unwrap();
        assert_eq!(got.len(), w.len());
        for (a, b) in got.iter().zip(w) { assert!(close(a.start, b["start"].as_f64().unwrap()) && close(a.end, b["end"].as_f64().unwrap())); }
    };
    cmp(tidy::parse_silences(log, 3.0, Some(10.0)), &f["parsed"]);
    cmp(tidy::parse_silences(log, 0.0, None), &f["parsedNoDur"]);
    assert!(close(tidy::parse_mean_volume(log).unwrap(), f["mean"].as_f64().unwrap()));
    for x in f["floors"].as_array().unwrap() { assert_eq!(tidy::noise_floor_for(x["mean"].as_f64()), x["floor"].as_f64().unwrap(), "floor {:?}", x["mean"]); }
}

/// 이 판은 일부러 Electron 과 다르다 (2026-11-30): 지운 말 옆 자동 여유는 지운 말 소리 앞에서 멈춘다 (tests/deleted_pad.rs).
/// 그 자리에서만 달라야 한다: 구간이 JS 구간 안에 들고, JS 보다 줄어든 곳은 모두 지운 말 소리다
fn only_deleted_audio_removed(name: &str, words: &[Word], rust: &[(f64, f64)], js: &[(f64, f64)]) {
    for r in rust { assert!(js.iter().any(|j| r.0 >= j.0 - 1e-9 && r.1 <= j.1 + 1e-9), "{name}: 구간 {r:?} 가 JS 구간 밖으로 나감"); }
    let dels: Vec<(f64, f64)> = words.iter().filter(|w| w.del && w.timed()).map(|w| (w.start, w.end)).collect();
    let in_del = |a: f64, b: f64| dels.iter().any(|d| a >= d.0 - 1e-9 && b <= d.1 + 1e-9);
    for j in js {
        // JS 구간에서 Rust 구간을 뺀 나머지
        let mut cut: Vec<(f64, f64)> = rust.iter().filter(|r| r.1 > j.0 && r.0 < j.1).map(|r| (r.0.max(j.0), r.1.min(j.1))).collect();
        cut.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut at = j.0;
        for (a, b) in cut.iter().copied().chain([(j.1, j.1)]) {
            if a > at + 1e-9 { assert!(in_del(at, a), "{name}: JS 에 있던 [{at:.3},{a:.3}] 이 빠졌는데 지운 말 소리가 아님"); }
            at = at.max(b);
        }
    }
}
