//! 영상 맞춤 '맞추기(contain)' 내보내기가 미리보기(template::placement)와 같은 자리·크기인지 실제로 내보내 잰다.
//! 0.7.0 까지는 내보내기가 맞춤 설정을 무시하고 늘 '덮기(cover)'로 잘라, contain 테마에서 미리보기보다 크게(예: 1.25배) 나왔다.
//! 원본: 1920×1080, 원본 x < 1200 은 빨강·나머지는 초록. 영상 상자 1080×760 (y 566), 바탕 검정.
use serde_json::{json, Value};
use sermon_shorts::{edl, export, media, model::{EditSettings, Overrides, Word}, template, theme};
use std::path::Path;
use std::sync::{Arc, Mutex};

const BOX: (f64, f64, f64, f64) = (0.0, 566.0, 1080.0, 760.0);
const SPLIT: f64 = 1200.0;

fn have_ffmpeg() -> bool { media::command("ffmpeg").arg("-version").output().is_ok_and(|o| o.status.success()) }

fn export_frame(dir: &Path, crop: export::Crop, radius: f64) -> Vec<u8> {
    let src = dir.join("src.mp4");
    if !src.exists() {
        let o = media::command("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=0x00ff00:s=1920x1080:r=30:d=3", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo",
            "-vf", &format!("drawbox=x=0:y=0:w={SPLIT}:h=1080:color=0xff0000:t=fill"), "-t", "3", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"]).arg(&src).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    }
    let ws: Vec<Word> = (0..4).map(|i| serde_json::from_value(json!({ "id": i, "text": "말", "start": 0.2 + i as f64 * 0.6, "end": 0.7 + i as f64 * 0.6 })).unwrap()).collect();
    let s = EditSettings::default();
    let segs = edl::build_segments(&ws, &s, &Overrides::default(), Some(3.0), None);
    let lines = edl::build_lines(&ws, &segs, &s);
    let mut th = theme::normalize(Some(&serde_json::from_str::<Value>(include_str!("../assets/themes/basic-blank.json")).unwrap()));
    th["video"] = json!({ "show": true, "x": BOX.0, "y": BOX.1, "width": BOX.2, "height": BOX.3, "fit": "contain", "radius": radius, "border": null, "fade": null });
    th["canvas"] = json!({ "mode": "solid", "background": "#000000" });
    for k in ["title", "verse", "speaker", "badge", "logo", "churchName", "subtitle"] { if th[k].is_object() { th[k]["show"] = json!(false); } }
    let out = dir.join(format!("out_{}_{}_{radius}.mp4", crop.scale, crop.x));
    let req = export::Request {
        source: src, out: out.clone(), words: ws, segs, lines: lines.iter().map(|l| edl::Line { text: String::new(), ..l.clone() }).collect(), theme: th, crop, fade_ms: s.fade_ms,
        meta: export::Meta { title: String::new(), verse: String::new(), speaker: String::new(), church: String::new() },
        encoder: export::Encoder::X264, voice: None, bgm: None, bgm_file: None, bgm_plan: None, audio_offset: 0.0, sound: Default::default(),
    };
    export::run(req, Arc::new(Mutex::new(export::Progress::default()))).expect("내보내기");
    let o = media::command("ffmpeg").args(["-v", "error", "-ss", "1.0", "-i"]).arg(&out).args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"]).output().unwrap();
    assert_eq!(o.stdout.len(), 1080 * 1920 * 3);
    o.stdout
}

fn px(f: &[u8], x: usize, y: usize) -> (u8, u8, u8) { let k = (y * 1080 + x) * 3; (f[k], f[k + 1], f[k + 2]) }
fn red(p: (u8, u8, u8)) -> bool { p.0 > 160 && p.1 < 90 }
fn green(p: (u8, u8, u8)) -> bool { p.1 > 160 && p.0 < 90 }
fn dark(p: (u8, u8, u8)) -> bool { p.0 < 40 && p.1 < 40 && p.2 < 40 }

/// 미리보기 계산: 영상 상자 안에서 원본이 놓이는 자리 (너비, 높이, 왼쪽, 위)
fn preview(c: export::Crop) -> (f64, f64, f64, f64) { template::placement(1920.0, 1080.0, BOX.2, BOX.3, true, c.scale, c.x, c.y).unwrap() }

#[test]
fn contain_export_matches_preview_placement() {
    if !have_ffmpeg() { eprintln!("ffmpeg 없음: 건너뜀"); return; }
    let dir = std::env::temp_dir().join(format!("ss_contain_fit_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();

    // ① 확대 1: 위아래에 빈 곳(바탕이 보임). 미리보기: 1080×607.5, 위 76.25
    let c = export::Crop { scale: 1.0, x: 0.5, y: 0.5 };
    let (_, ph, _, pt) = preview(c);
    let f = export_frame(&dir, c, 0.0);
    let col = 300;
    let rows: Vec<usize> = (BOX.1 as usize..(BOX.1 + BOX.3) as usize).filter(|&y| red(px(&f, col, y))).collect();
    let (top, bottom) = (*rows.first().unwrap() as f64 - BOX.1, *rows.last().unwrap() as f64 + 1.0 - BOX.1);
    eprintln!("확대 1: 영상 세로 {top}..{bottom} (미리보기 {pt:.1}..{:.1})", pt + ph);
    assert!((top - pt).abs() <= 2.0 && (bottom - (pt + ph)).abs() <= 2.0, "세로 자리 {top}..{bottom}, 미리보기 {pt}..{}", pt + ph);
    assert!(dark(px(&f, col, BOX.1 as usize + 10)) && dark(px(&f, col, (BOX.1 + BOX.3) as usize - 10)), "빈 곳은 바탕(검정)");

    // ② 확대 2: 원본 빨강/초록 경계(원본 x 1200)가 상자 안 어디에 오는지
    for cx in [0.5, 0.62] {
        let c = export::Crop { scale: 2.0, x: cx, y: 0.5 };
        let (pw, _, pl, _) = preview(c);
        let want = pl + SPLIT / 1920.0 * pw;
        let f = export_frame(&dir, c, 0.0);
        let y = (BOX.1 + BOX.3 / 2.0) as usize;
        let edge = (1..1080).find(|&x| green(px(&f, x, y))).expect("경계") as f64;
        assert!(red(px(&f, 0, y)) || edge < 3.0, "경계 왼쪽은 빨강");
        eprintln!("확대 2, x {cx}: 경계 {edge} (미리보기 {want:.1})");
        assert!((edge - want).abs() <= 3.0, "경계 {edge}, 미리보기 {want}");
    }
    // ③ 둥근 모서리(가림 그림)도 같은 자리: 빈 곳은 바탕, 가운데는 영상
    let f = export_frame(&dir, export::Crop { scale: 1.0, x: 0.5, y: 0.5 }, 40.0);
    assert!(dark(px(&f, 300, BOX.1 as usize + 10)) && red(px(&f, 300, (BOX.1 + BOX.3 / 2.0) as usize)), "둥근 모서리 + 맞추기");
    let _ = std::fs::remove_dir_all(&dir);
}
