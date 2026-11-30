//! 미리보기 소리 길을 파일로 (스피커 대신): 앱의 미리보기와 같은 구간 목록(App::final_segments: 편집 계산 → 프레임 맞춤)과 같은 소리 풀기(player::decode_preview_audio).
//! cargo run --release --example preview_dump -- <프로젝트.sshorts> <out.f32 (48kHz 2채널 f32le)> [구간 JSON]
use sermon_shorts::{edl, export, media, player, project::Project};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let p = Project::load(std::path::Path::new(&a[1])).unwrap();
    let pr = media::probe(&p.source_path).unwrap();
    let raw = edl::build_segments(&p.words, &p.settings, &p.overrides, Some(pr.duration), p.order.as_deref());
    let segs = match export::grid_of(&pr) { Some(g) => export::frame_align(&raw, &[], g).0, None => raw };
    let ranges: Vec<(f64, f64)> = segs.iter().map(|s| (s.start, s.end)).collect();
    let spans = player::timeline(&ranges);
    let pcm = player::decode_preview_audio(&p.source_path, &spans, 0.0, sermon_shorts::sync::of(&p.rest));
    let bytes: Vec<u8> = pcm.iter().flat_map(|v| v.to_le_bytes()).collect();
    std::fs::write(&a[2], bytes).unwrap();
    if let Some(j) = a.get(3) { std::fs::write(j, serde_json::to_string_pretty(&segs).unwrap()).unwrap(); }
    eprintln!("구간 {}개, 길이 {:.3}초, 소리 {:.3}초", segs.len(), edl::segments_duration(&segs), pcm.len() as f64 / 2.0 / player::RATE as f64);
}
