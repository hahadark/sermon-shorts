//! 프로젝트의 일부 구간만 내보내기 (미리보기와 같은 계산: 편집 계산 → 프레임 맞춤 → export::run). 앱이 내보내는 것과 같은 테마·영상 위치·확대.
//! cargo run --release --example export_clip -- <프로젝트.sshorts> <settings.json> <out.mp4> <출력 시작초> <출력 끝초>
//! 출력 시각 [시작, 끝] 에 걸친 구간만 남긴다 (구간은 자르지 않고 통째로). 구간 목록을 stderr 로 찍는다.
use sermon_shorts::{edl, export, media, project::Project, theme};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let p = Project::load(std::path::Path::new(&a[1])).unwrap();
    let settings: Value = serde_json::from_str(&std::fs::read_to_string(&a[2]).unwrap()).unwrap();
    let (t0, t1): (f64, f64) = (a[4].parse().unwrap(), a[5].parse().unwrap());
    let pr = media::probe(&p.source_path).unwrap();
    let d = sermon_shorts::sync::of(&p.rest);
    let raw = edl::build_segments(&p.words, &p.settings, &p.overrides, Some(pr.duration), p.order.as_deref());
    let all = match export::grid_of(&pr) { Some(g) => export::frame_align_offset(&raw, &[], g, d).0, None => raw };
    let mut off = 0.0;
    let mut segs = vec![];
    for s in all {
        let (o0, o1) = (off, off + s.end - s.start);
        if o1 > t0 && o0 < t1 { eprintln!("출력 {o0:.3}-{o1:.3}  원본 {:.3}-{:.3}  [{}..{}]", s.start, s.end, s.first_word_id, s.last_word_id); segs.push(s); }
        off = o1;
    }
    let lines = edl::build_lines(&p.words, &segs, &p.settings);
    let mut th = theme::normalize(p.rest.get("activeTheme"));
    let logo = settings["template"]["logoPath"].as_str().unwrap_or("").to_string();
    if !logo.is_empty() { th["logo"]["path"] = json!(logo); }
    let req = export::Request {
        source: p.source_path.clone(), out: a[3].clone().into(), words: p.words.clone(), segs, lines, theme: th,
        crop: export::Crop::from_value(p.rest.get("crop").unwrap_or(&Value::Null)), fade_ms: p.settings.fade_ms,
        meta: export::Meta::of(p.rest.get("meta").unwrap_or(&Value::Null), &settings),
        encoder: export::Encoder::X264, voice: None, bgm: None, bgm_file: None, bgm_plan: None,
        audio_offset: d, sound: Default::default(),
    };
    match export::run(req, Arc::new(Mutex::new(export::Progress::default()))) {
        Ok(_) => eprintln!("완료: {}", a[3]),
        Err(e) => { eprintln!("실패: {e}"); std::process::exit(1); }
    }
}
