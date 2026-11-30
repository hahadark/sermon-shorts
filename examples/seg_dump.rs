//! 프로젝트의 구간 목록을 출력 시각과 함께 찍는다: cargo run --example seg_dump -- <file.sshorts> [duration]
use sermon_shorts::{edl, project::Project};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let p = Project::load(std::path::Path::new(&a[1])).unwrap();
    let dur = a.get(2).and_then(|x| x.parse().ok());
    let segs = edl::build_segments(&p.words, &p.settings, &p.overrides, dur, p.order.as_deref());
    let mut off = 0.0;
    for s in &segs {
        let ws: Vec<String> = p.words.iter().filter(|w| w.id >= s.first_word_id && w.id <= s.last_word_id).map(|w| format!("{}{}", if w.del {"~"} else {""}, w.text)).collect();
        println!("out {:7.3}-{:7.3}  src {:8.3}-{:8.3}  [{}..{}] {}", off, off + s.end - s.start, s.start, s.end, s.first_word_id, s.last_word_id, ws.join(" "));
        off += s.end - s.start;
    }
}
