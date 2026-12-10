//! 소리 위치(음성 싱크) 조정: 구간 계산, 프로젝트 저장, 그리고 **실제로 내보낸 MP4·미리보기에서 화면과 소리가 그만큼 어긋나는지** 잰다.
//! 시험 원본은 ffmpeg 로 만든다: 3.0초와 6.0초에 화면이 하얗게 번쩍이고 같은 순간에 삑 소리가 난다.
//! 소리를 d 초 늦추면 (번쩍임 시각 − 삑 시각) = −d 가 되어야 한다. 삑(소리)과 자막은 제자리, 화면이 움직인다.
use sermon_shorts::{edl, export, media, player, project::Project, sync, theme};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

fn close(a: f64, b: f64) -> bool { (a - b).abs() < 1e-9 }
fn have_ffmpeg() -> bool { media::command("ffmpeg").arg("-version").output().is_ok_and(|o| o.status.success()) }

#[test]
fn window_math() {
    // 늦춤(+): 화면을 뒤에서 가져온다
    let w = sync::video_window(10.0, 12.0, 0.3);
    assert!(close(w.lead, 0.0) && close(w.src_start, 10.3) && close(w.src_end, 12.3), "{w:?}");
    // 앞당김(−): 화면을 앞에서 가져온다
    let w = sync::video_window(10.0, 12.0, -0.3);
    assert!(close(w.lead, 0.0) && close(w.src_start, 9.7) && close(w.src_end, 11.7), "{w:?}");
    // 원본 0초 앞의 화면은 첫 장면을 붙든다
    let w = sync::video_window(0.1, 1.0, -0.3);
    assert!(close(w.lead, 0.2) && close(w.src_start, 0.0) && close(w.src_end, 0.7), "{w:?}");
    assert_eq!(sync::video_window(3.0, 4.0, 0.0), sync::Window { lead: 0.0, src_start: 3.0, src_end: 4.0 });
}

#[test]
fn clamp_and_project_roundtrip() {
    assert_eq!(sync::clamp(0.12345), 0.123);
    assert_eq!(sync::clamp(-99.0), -2.0);
    assert_eq!(sync::clamp(99.0), 2.0);
    assert_eq!(sync::clamp(f64::NAN), 0.0);
    assert_eq!(sync::describe(0.3), "+0.30초");
    assert_eq!(sync::describe(-0.05), "-0.05초");
    assert_eq!(sync::describe(0.0), "0초");
    let mut p = Project::from_json(json!({ "source": { "path": "a.mp4" }, "words": [] })).unwrap();
    assert_eq!(sync::of(&p.rest), 0.0, "기본 0");
    sync::set(&mut p.rest, -0.25);
    let v = p.to_json();
    assert_eq!(v[sync::KEY], json!(-0.25));
    assert_eq!(sync::of(&Project::from_json(v).unwrap().rest), -0.25, "다시 읽어도 값 유지");
    sync::set(&mut p.rest, 0.0);
    assert!(p.to_json().get(sync::KEY).is_none(), "0 이면 파일에 쓰지 않음");
}

/// 12초: 검은 화면, 3.0·6.0초부터 0.2초 동안 흰 화면 + 1kHz 삑
fn flash_source() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ss_sync_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("flash.mp4");
    static MAKE: Mutex<()> = Mutex::new(());
    let _g = MAKE.lock().unwrap_or_else(|e| e.into_inner());
    if path.exists() { return path; }
    let o = media::command("ffmpeg").args(["-v", "error", "-y",
        "-f", "lavfi", "-i", "color=c=black:s=640x360:r=30:d=12,drawbox=x=0:y=0:w=iw:h=ih:color=white:t=fill:enable='between(t,2.999,3.199)+between(t,5.999,6.199)'",
        "-f", "lavfi", "-i", "aevalsrc=0.5*sin(2*PI*1000*t)*(gte(t\\,3)*lt(t\\,3.2)+gte(t\\,6)*lt(t\\,6.2)):s=48000:d=12",
        "-c:v", "libx264", "-preset", "ultrafast", "-g", "15", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k", "-shortest"]).arg(dir.join("flash.tmp.mp4")).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    std::fs::rename(dir.join("flash.tmp.mp4"), &path).unwrap();
    path
}

/// 소리에서 삑이 시작하는 시각들 (모노, rate)
fn beep_onsets(x: &[f32], rate: f64) -> Vec<f64> {
    let mut out = vec![];
    let mut i = 0;
    while i < x.len() {
        if x[i].abs() > 0.12 { out.push(i as f64 / rate); i += (0.5 * rate) as usize; } else { i += 1; }
    }
    out
}
/// 밝은 화면이 시작하는 시각들 (프레임 밝기 목록, fps)
fn flash_onsets(lum: &[f64], fps: f64) -> Vec<f64> {
    (0..lum.len()).filter(|&i| lum[i] > 128.0 && (i == 0 || lum[i - 1] <= 128.0)).map(|i| i as f64 / fps).collect()
}

fn export_clip(ranges: &[(f64, f64)], d: f64, name: &str) -> (PathBuf, Vec<edl::Segment>) {
    let src = flash_source();
    let probe = media::probe(&src).unwrap();
    let raw: Vec<edl::Segment> = ranges.iter().map(|&(a, b)| edl::Segment { id: String::new(), first_word_id: 0, last_word_id: 0, start: a, end: b, piece: None }).collect();
    let segs = export::frame_align_offset(&raw, &[], export::grid_of(&probe).unwrap(), d).0;
    let th = theme::normalize(Some(&serde_json::from_str::<Value>(include_str!("../assets/themes/basic-blank.json")).unwrap()));
    let out = src.with_file_name(format!("{name}.mp4"));
    let req = export::Request {
        source: src.clone(), out: out.clone(), words: vec![], segs: segs.clone(), lines: vec![], theme: th, crop: export::Crop::default(), fade_ms: 10.0,
        meta: export::Meta { title: String::new(), verse: String::new(), speaker: String::new(), church: String::new() },
        encoder: export::Encoder::X264, voice: None, bgm: None, bgm_file: None, bgm_plan: None, audio_offset: d, sound: Default::default(),
    };
    export::run(req, Arc::new(Mutex::new(Default::default()))).expect("내보내기");
    (out, segs)
}

/// 내보낸 MP4: (번쩍임 시각들, 삑 시각들, 영상 길이, 소리 길이)
fn measure_mp4(p: &Path) -> (Vec<f64>, Vec<f64>, f64, f64) {
    // 영상 상자(가운데)의 밝기: 화면 한가운데를 잘라 1×1 로
    let v = media::command("ffmpeg").args(["-v", "error", "-i"]).arg(p).args(["-an", "-vf", "crop=200:100:(iw-200)/2:(ih-100)/2,scale=1:1:flags=area,format=gray", "-f", "rawvideo", "-"]).output().unwrap();
    let lum: Vec<f64> = v.stdout.iter().map(|&b| b as f64).collect();
    let a = media::command("ffmpeg").args(["-v", "error", "-i"]).arg(p).args(["-vn", "-ac", "1", "-ar", "48000", "-f", "f32le", "-"]).output().unwrap();
    let au: Vec<f32> = a.stdout.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    (flash_onsets(&lum, 30.0), beep_onsets(&au, 48000.0), lum.len() as f64 / 30.0, au.len() as f64 / 48000.0)
}

#[test]
fn exported_mp4_really_shifts() {
    if !have_ffmpeg() { eprintln!("ffmpeg 없음: 건너뜀"); return; }
    // 컷 하나: [1, 4.5) + [5, 8.5) → 삑은 출력 2.0초와 4.5초 (소리 기준이라 d 와 상관없이 그대로)
    let ranges = [(1.0, 4.5), (5.0, 8.5)];
    let mut table = String::from("| 설정(초) | 삑 시각 | 번쩍임 시각 | 번쩍임−삑 | 영상 길이 | 소리 길이 |\n");
    for d in [0.0, 0.1, -0.1, 0.5, -0.5, 0.75, -0.75] {
        let (mp4, segs) = export_clip(&ranges, d, &format!("cut_{}", (d * 1000.0) as i64));
        // 삑(원본 소리 3초·6초)이 나와야 할 출력 시각 = 편집 구간(프레임에 맞춘 것)에서 계산. 자막도 같은 계산을 쓴다
        let want = [3.0 - segs[0].start, (segs[0].end - segs[0].start) + 6.0 - segs[1].start];
        for s in segs.iter().zip(&ranges) { assert!((s.0.start - s.1.0).abs() < 0.034 && (s.0.end - s.1.1).abs() < 0.034, "구간은 편집한 자리에서 한 프레임 안 ({d}): {:?}", s.0); }
        let (fl, bp, vl, al) = measure_mp4(&mp4);
        table += &format!("| {d:+.2} | {bp:.3?} | {fl:.3?} | {:+.3?} | {vl:.3} | {al:.3} |\n", fl.iter().zip(&bp).map(|(f, b)| f - b).collect::<Vec<_>>());
        assert_eq!(bp.len(), 2, "삑 둘 ({d}) {bp:?}");
        assert_eq!(fl.len(), 2, "번쩍임 둘 ({d}) {fl:?}");
        for (i, (want, b)) in want.iter().zip(&bp).enumerate() {
            assert!((b - want).abs() < 0.025, "삑 {i} 는 소리·자막 기준 제자리 ({d}): {b} / {want}");
            assert!((fl[i] - b + d).abs() <= 0.036, "번쩍임−삑 = −d ({d}): {:.3}", fl[i] - b);
        }
        assert!((vl - 7.0).abs() < 0.08 && (al - 7.0).abs() < 0.08, "길이 유지 ({d}): 영상 {vl} 소리 {al}");
    }
    println!("{table}");
}

#[test]
fn offset_at_the_edges_of_the_source() {
    if !have_ffmpeg() { return; }
    // 영상 맨 앞에서 −2초: 처음 2초는 첫 장면을 붙든다
    let (mp4, _) = export_clip(&[(0.0, 7.0)], -2.0, "head");
    let (fl, bp, vl, _) = measure_mp4(&mp4);
    println!("맨 앞 −2초: 삑 {bp:.3?} 번쩍임 {fl:.3?} 길이 {vl:.3}");
    assert!((vl - 7.0).abs() < 0.08, "{vl}");
    assert!((bp[0] - 3.0).abs() < 0.04 && (fl[0] - 5.0).abs() <= 0.04, "{bp:?} {fl:?}");
    // 영상 맨 끝에서 +2초: 마지막 장면을 붙든다
    let (mp4, _) = export_clip(&[(5.0, 12.0)], 2.0, "tail");
    let (fl, bp, vl, al) = measure_mp4(&mp4);
    println!("맨 끝 +2초: 삑 {bp:.3?} 번쩍임 {fl:.3?} 길이 {vl:.3}/{al:.3}");
    assert!((vl - 7.0).abs() < 0.1 && (al - 7.0).abs() < 0.1, "{vl} {al}");
    assert!((bp[0] - 1.0).abs() < 0.04, "{bp:?}");
}

#[test]
fn preview_really_shifts() {
    if !have_ffmpeg() { return; }
    let src = flash_source();
    let spans = player::timeline(&[(1.0, 4.5), (5.0, 8.5)]);
    let au = player::decode_preview_audio(&src, &spans, 0.0, 1.0);
    assert_eq!(au.len(), 7 * player::RATE as usize * 2, "길이는 구간 그대로");
    let mono: Vec<f32> = au.chunks_exact(2).map(|c| c[0]).collect();
    let bp = beep_onsets(&mono, player::RATE as f64);
    for d in [0.0, 0.1, -0.1, 0.5, -0.5] {
        let frames = player::decode_preview_video(&src, &spans, 0.0, d, 64, 36);
        let flashes: Vec<f64> = (0..frames.len()).filter(|&i| frames[i].rgba[0] > 128 && (i == 0 || frames[i - 1].rgba[0] <= 128)).map(|i| frames[i].out_t).collect();
        println!("미리보기 {d:+}: 삑 {bp:.3?} 번쩍임 {flashes:.3?}");
        assert_eq!(flashes.len(), 2, "{flashes:?}");
        for i in 0..2 { assert!((flashes[i] - bp[i] + d).abs() <= 0.036, "미리보기 번쩍임−삑 = −d ({d}): {}", flashes[i] - bp[i]); }
    }
    // 0.5배속: 길이는 두 배, 삑 시각도 두 배
    let slow = player::decode_preview_audio(&src, &spans, 0.0, 0.5);
    assert_eq!(slow.len(), 14 * player::RATE as usize * 2);
    let mono: Vec<f32> = slow.chunks_exact(2).map(|c| c[0]).collect();
    let sb = beep_onsets(&mono, player::RATE as f64);
    println!("0.5배속 삑 {sb:.3?}");
    assert!((sb[0] - bp[0] * 2.0).abs() < 0.12 && (sb[1] - bp[1] * 2.0).abs() < 0.12, "{sb:?} / {bp:?}");
}
