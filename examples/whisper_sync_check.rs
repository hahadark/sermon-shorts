//! 대화 편집의 자막 싱크 실제 확인 (유튜브 → 대화 자막 → 필요한 부분 받기 → 위스퍼 정밀 인식)
//! 1) 받은 조각 영상의 소리가 원본 소리의 같은 시각과 맞는지 (교차상관, 초)
//! 2) 조각에서 위스퍼가 잡은 단어 시각 ↔ 원본 소리에서 위스퍼가 잡은 같은 단어 시각 (초)
//! 3) 유튜브 자막 단어 시각 ↔ 조각 위스퍼 단어 시각, 앱이 하는 정밀 맞추기(retime::merge) 일치율
//! cargo run --release --example whisper_sync_check -- <주소> [원본 시각(초) …]
use sermon_shorts::{chat, media, retime, source_fetch::{Piece, Span}, stt, youtube as yt};
use std::path::Path;
use std::sync::{Arc, Mutex, atomic::AtomicBool};

const SR: usize = 4000;

fn pcm(path: &Path, at: f64, dur: f64) -> Vec<f32> {
    let o = media::command("ffmpeg").args(["-v", "error", "-nostdin", "-ss", &format!("{at:.3}"), "-t", &format!("{dur:.3}"), "-i"]).arg(path)
        .args(["-vn", "-ac", "1", "-ar", &SR.to_string(), "-f", "f32le", "-"]).output().expect("ffmpeg");
    o.stdout.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect()
}

/// b 가 a 보다 몇 초 늦은지 (±max 초) → (초, 정규화 상관)
fn lag(a: &[f32], b: &[f32], max: f64) -> (f64, f64) {
    let n = a.len().min(b.len());
    let m = (max * SR as f64) as i64;
    let (ea, eb): (f64, f64) = (a[..n].iter().map(|x| (*x as f64).powi(2)).sum(), b[..n].iter().map(|x| (*x as f64).powi(2)).sum());
    let mut best = (f64::MIN, 0i64);
    for k in -m..=m {
        let (i0, i1) = ((-k).max(0) as usize, (n as i64 - k.max(0)) as usize);
        let mut s = 0f64;
        for i in i0..i1 { s += (a[i] * b[(i as i64 + k) as usize]) as f64; }
        if s > best.0 { best = (s, k); }
    }
    (best.1 as f64 / SR as f64, best.0 / (ea * eb).sqrt().max(1e-12))
}

fn file_to_src(map: &[Piece], f: f64) -> Option<f64> { map.iter().find(|m| f >= m.file0 - 0.001 && f <= m.file0 + (m.src1 - m.src0) + 0.001).map(|m| m.src0 + (f - m.file0)) }
fn src_to_file(map: &[Piece], t: f64) -> Option<f64> { map.iter().find(|m| t >= m.src0 - 0.001 && t <= m.src1 + 0.001).map(|m| m.file0 + (t - m.src0)) }
fn norm(s: &str) -> String { s.chars().filter(|c| c.is_alphanumeric()).collect() }

/// 같은 글자 단어끼리 (차례대로, ±win 초 안에서 가장 가까운 것) 시각 차이 b-a
fn pair_diffs(a: &[(String, f64)], b: &[(String, f64)], win: f64) -> Vec<f64> {
    let mut out = vec![];
    for (t, s) in a {
        if t.chars().count() < 2 { continue; }
        let best = b.iter().filter(|(u, x)| u == t && (x - s).abs() < win).map(|(_, x)| x - s).min_by(|x, y| x.abs().partial_cmp(&y.abs()).unwrap());
        if let Some(d) = best { out.push(d); }
    }
    out
}
fn stats(name: &str, d: &[f64]) {
    if d.is_empty() { println!("  {name}: 짝 없음"); return; }
    let mut v: Vec<f64> = d.to_vec();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let mut ab: Vec<f64> = v.iter().map(|x| x.abs()).collect();
    ab.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let q = |p: f64| ab[((ab.len() - 1) as f64 * p).round() as usize];
    println!("  {name}: 짝 {}개, 중앙값 {:+.3}초, |차이| 중앙 {:.3} · 90% {:.3} · 최대 {:.3}초, 0.2초 안 {:.0}%", v.len(), v[v.len() / 2], q(0.5), q(0.9), ab[ab.len() - 1], ab.iter().filter(|x| **x <= 0.2).count() as f64 * 100.0 / ab.len() as f64);
}

fn words_of(v: &serde_json::Value) -> Vec<(String, f64, f64)> {
    v["words"].as_array().into_iter().flatten().filter_map(|w| Some((w["text"].as_str()?.to_string(), w["start"].as_f64()?, w["end"].as_f64()?))).collect()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let url = args.next().expect("주소");
    let at: Vec<f64> = { let v: Vec<f64> = args.filter_map(|a| a.parse().ok()).collect(); if v.is_empty() { vec![610.0, 1420.0, 2300.0] } else { v } };
    let shared: chat::Shared = Arc::new(Mutex::new(None));
    let l = chat::load_video(&shared, &url, &Arc::new(AtomicBool::new(false)));
    let (title, words) = { let g = shared.lock().unwrap(); let s = g.as_ref().unwrap_or_else(|| panic!("불러오기 실패: {l:?}")); (s.title.clone(), s.words.clone()) };
    let all: String = words.iter().map(|w| w.text.as_str()).collect();
    println!("제목: {title}\n유튜브 자막 {}단어 ('노아' {}번, '여호수아' {}번)", words.len(), all.matches("노아").count(), all.matches("여호수아").count());

    // 원본 시각 근처에서 30초 남짓씩 (앱이 AI 구간으로 받는 것처럼)
    let spans: Vec<Span> = at.iter().filter_map(|t| {
        let i = words.iter().position(|w| w.start >= *t)?;
        let j = words.iter().rposition(|w| w.end <= words[i].start + 30.0)?;
        Some(Span { start: words[i].start, end: words[j].end })
    }).collect();
    let clips = yt::fetch_clips(&url, &spans, &|_| {}).expect("부분 받기");
    println!("받은 조각: {} ({}조각, {:.1}초)", clips.path.display(), clips.map.len(), clips.duration);

    // 원본 소리 전체 (비교 기준)
    let info = yt::fetch_info(&url).expect("정보");
    let adir = yt::yt_cache_root().join(&info.id);
    let audio = yt::download_audio(&url, &adir, &|_| {}).expect("소리 받기").file;
    let ap = media::probe(&audio).expect("probe");
    println!("원본 소리: {} ({:.2}초, 영상 길이 {:.0}초)", audio.display(), ap.duration, info.duration);

    // 1) 조각 소리 ↔ 원본 소리
    println!("\n[1] 받은 조각의 소리가 원본 같은 시각과 맞는가 (교차상관)");
    for (k, m) in clips.map.iter().enumerate() {
        for off in [3.0, (m.src1 - m.src0) / 2.0, (m.src1 - m.src0) - 11.0] {
            let a = pcm(&audio, m.src0 + off, 8.0);
            let b = pcm(&clips.path, m.file0 + off, 8.0);
            let (d, c) = lag(&a, &b, 1.0);
            println!("  조각 {k} 원본 {:.1}초: 조각이 {:+.3}초 어긋남 (상관 {:.2})", m.src0 + off, -d, c);
        }
    }

    // 2) 위스퍼: 조각 ↔ 원본 같은 구간
    let none = |_: &str, _: f64, _: &str| {};
    let cl = stt::transcribe(&clips.path, None, None, "", Default::default(), &none, Arc::new(AtomicBool::new(false))).expect("조각 위스퍼");
    let clip_w: Vec<(String, f64, f64)> = words_of(&cl);
    let clip_src: Vec<(String, f64)> = clip_w.iter().filter_map(|(t, s, _)| Some((norm(t), file_to_src(&clips.map, *s)?))).collect();
    let mut orig_src: Vec<(String, f64)> = vec![];
    for m in &clips.map {
        let o = stt::transcribe(&audio, Some(m.src0), Some(m.src1), "", Default::default(), &none, Arc::new(AtomicBool::new(false))).expect("원본 위스퍼");
        orig_src.extend(words_of(&o).into_iter().map(|(t, s, _)| (norm(&t), s)));
    }
    println!("\n[2] 위스퍼 단어 시각: 받은 조각 ↔ 원본 소리 (같은 엔진, 다른 파일) — 0 이면 조각 소리가 원본과 맞음");
    stats("조각 위스퍼 - 원본 위스퍼", &pair_diffs(&orig_src, &clip_src, 1.5).iter().map(|d| -d).collect::<Vec<_>>());

    // 3) 유튜브 자막 ↔ 위스퍼, 앱의 정밀 맞추기
    let yt_src: Vec<(String, f64)> = words.iter().filter(|w| src_to_file(&clips.map, w.start).is_some()).map(|w| (norm(&w.text), w.start)).collect();
    println!("\n[3] 유튜브 자막 단어 시각 ↔ 위스퍼(원본 소리)");
    stats("유튜브 자막 - 원본 위스퍼", &pair_diffs(&orig_src, &yt_src, 1.5).iter().map(|d| -d).collect::<Vec<_>>());
    let subs: Vec<retime::SubW> = words.iter().filter_map(|w| Some(retime::SubW { text: w.text.clone(), start: src_to_file(&clips.map, w.start)?, end: src_to_file(&clips.map, w.end)?, kept: true, cut_before: false, br: false, corr: None })).collect();
    let stt_w: Vec<retime::SttW> = clip_w.iter().map(|(t, s, e)| retime::SttW { text: t.clone(), start: *s, end: *e, score: 1.0 }).collect();
    match retime::merge(&subs, &stt_w) {
        Some(m) => {
            println!("  앱 정밀 맞추기: 유튜브 자막과 {:.0}% 일치 → 위스퍼 시각을 씀", m.matched * 100.0);
            let placed: Vec<(String, f64)> = m.words.iter().filter_map(|w| Some((norm(&w.text), file_to_src(&clips.map, w.start)?))).collect();
            stats("편집기에 들어간 단어 - 원본 위스퍼", &pair_diffs(&orig_src, &placed, 1.5).iter().map(|d| -d).collect::<Vec<_>>());
            println!("\n  자막 몇 군데 (원본 시각): 편집기 단어 → 원본 소리 위스퍼");
            for (t, s) in placed.iter().step_by((placed.len() / 8).max(1)).take(8) {
                if let Some((_, o)) = orig_src.iter().filter(|(u, x)| u == t && (x - s).abs() < 1.5).min_by(|a, b| (a.1 - s).abs().partial_cmp(&(b.1 - s).abs()).unwrap()) {
                    println!("    {:>8.2}초 「{t}」 ↔ {:>8.2}초  ({:+.3}초)", s, o, s - o);
                }
            }
        }
        None => println!("  앱 정밀 맞추기: 일치가 너무 적어 유튜브 자막 시각을 씀 (사관님이 본 '너무 달라' 안내)"),
    }
}
