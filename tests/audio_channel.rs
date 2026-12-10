//! 소리 채널 고르기: 좌우가 안 맞는 시험 영상(한쪽 무음 / 한쪽 −15dB)을 ffmpeg 로 만들어
//! 크기 재기·묻는 글, 그리고 미리보기·내보내기·음성 인식 입력의 좌우 크기를 잰다.
use sermon_shorts::audio_ch::{self, Channel};
use sermon_shorts::{edl, export, media, player, stt, theme};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

fn have_ffmpeg() -> bool { media::command("ffmpeg").arg("-version").output().is_ok_and(|o| o.status.success()) }

/// 8초: 왼쪽은 440Hz × left, 오른쪽은 1000Hz × right
fn source(name: &str, left: f64, right: f64) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ss_channel_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}.mp4"));
    let o = media::command("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=0x1e3a5f:s=640x360:r=30:d=8",
        "-f", "lavfi", "-i", &format!("aevalsrc={left}*sin(2*PI*440*t)|{right}*sin(2*PI*1000*t):s=48000:d=8:c=stereo"),
        "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k", "-shortest"]).arg(&path).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    path
}

/// 두 채널 f32 → (왼쪽 dB, 오른쪽 dB)
fn levels(x: &[f32]) -> (f64, f64) {
    let n = (x.len() / 2).max(1) as f64;
    let db = |c: usize| { let s: f64 = x.iter().skip(c).step_by(2).map(|&v| (v as f64) * (v as f64)).sum(); (10.0 * (s / n).max(1e-12).log10()).max(-120.0) };
    (db(0), db(1))
}
fn file_levels(p: &Path) -> (f64, f64) {
    let o = media::command("ffmpeg").args(["-v", "error", "-i"]).arg(p).args(["-vn", "-ac", "2", "-ar", "48000", "-f", "f32le", "-"]).output().unwrap();
    levels(&o.stdout.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect::<Vec<_>>())
}

#[test]
fn advice_texts() {
    let (c, q) = audio_ch::advice(-120.0, -20.0).unwrap();
    assert_eq!((c, q.as_str()), (Channel::Right, "왼쪽 소리가 거의 없습니다. 오른쪽만 쓸까요?"));
    let (c, q) = audio_ch::advice(-20.0, -70.0).unwrap();
    assert_eq!((c, q.as_str()), (Channel::Left, "오른쪽 소리가 거의 없습니다. 왼쪽만 쓸까요?"));
    let (c, q) = audio_ch::advice(-35.0, -20.0).unwrap();
    assert_eq!((c, q.as_str()), (Channel::Right, "왼쪽 소리가 오른쪽보다 15dB 작습니다. 오른쪽만 쓸까요?"));
    assert!(audio_ch::advice(-24.0, -20.0).is_none(), "조금 다른 것은 묻지 않음");
    assert!(audio_ch::advice(-120.0, -80.0).is_none(), "둘 다 거의 없으면 묻지 않음");
    for c in Channel::ALL { assert_eq!(Channel::parse(c.id()), Some(c)); }
}

#[test]
fn measure_unbalanced_sources() {
    if !have_ffmpeg() { return; }
    let silent = source("left_silent", 0.0, 0.3);
    let weak = source("left_minus15", 0.3 * 0.1778, 0.3);
    let even = source("even", 0.3, 0.3);
    for (p, want) in [(&silent, Some(Channel::Right)), (&weak, Some(Channel::Right)), (&even, None)] {
        let pr = media::probe(p).unwrap();
        assert_eq!(pr.channels, 2);
        let (l, r) = audio_ch::measure(p, pr.duration, pr.channels).unwrap();
        let a = audio_ch::advice(l, r);
        println!("{}: 왼쪽 {l:.1} dB, 오른쪽 {r:.1} dB → {:?}", p.file_name().unwrap().to_string_lossy(), a.as_ref().map(|x| &x.1));
        assert_eq!(a.map(|x| x.0), want);
    }
}

#[test]
fn preview_export_and_stt_input_use_the_channel() {
    if !have_ffmpeg() { return; }
    let src = source("both", 0.05, 0.4);
    let (ol, or) = file_levels(&src);
    let spans = player::timeline(&[(1.0, 5.0)]);
    let probe = media::probe(&src).unwrap();
    let segs = export::frame_align(&[edl::Segment { id: String::new(), first_word_id: 0, last_word_id: 0, start: 1.0, end: 5.0, piece: None }], &[], export::grid_of(&probe).unwrap()).0;
    println!("원본: 왼쪽 {ol:.1} dB, 오른쪽 {or:.1} dB");
    let mono = {
        // 합쳐서 모노: (L+R)/2 의 크기 (서로 다른 높이라 제곱합)
        let p = (10f64.powf(ol / 10.0) + 10f64.powf(or / 10.0)) / 4.0;
        10.0 * p.log10()
    };
    for (c, want) in [(Channel::Stereo, (ol, or)), (Channel::Left, (ol, ol)), (Channel::Right, (or, or)), (Channel::Mono, (mono, mono))] {
        let a = player::AudioSrc { file: None, filter: c.filter().map(String::from) };
        let pv = levels(&player::decode_preview_sound(&src, &a, &spans, 0.0, 1.0));
        let out = src.with_file_name(format!("out_{}.mp4", c.id()));
        let th = theme::normalize(Some(&serde_json::from_str::<Value>(include_str!("../assets/themes/basic-blank.json")).unwrap()));
        let req = export::Request {
            source: src.clone(), out: out.clone(), words: vec![], segs: segs.clone(), lines: vec![], theme: th, crop: export::Crop::default(), fade_ms: 10.0,
            meta: export::Meta { title: String::new(), verse: String::new(), speaker: String::new(), church: String::new() },
            encoder: export::Encoder::X264, voice: None, bgm: None, bgm_file: None, bgm_plan: None, audio_offset: 0.0, sound: export::Sound { channel: c, ..Default::default() },
        };
        export::run(req, Arc::new(Mutex::new(Default::default()))).expect("내보내기");
        let ex = file_levels(&out);
        println!("{:<12} 미리보기 L {:.1} R {:.1} | 내보낸 mp4 L {:.1} R {:.1} (기대 L {:.1} R {:.1})", c.label(), pv.0, pv.1, ex.0, ex.1, want.0, want.1);
        for got in [pv, ex] { assert!((got.0 - want.0).abs() < 0.8 && (got.1 - want.1).abs() < 0.8, "{c:?}: {got:?} / {want:?}"); }
        // 음성 인식에 넣는 파일 (한 채널)
        let wav = src.with_file_name(format!("stt_{}.wav", c.id()));
        stt::channel_wav(&src, c, &wav).unwrap();
        let w = file_levels(&wav);
        // 한 채널 파일을 두 채널로 풀면 3dB 작게 나온다
        let expect = match c { Channel::Stereo => mono, _ => want.0 } - 3.01;
        let expect = if c == Channel::Stereo { w.0 } else { expect };
        println!("{:<12} 음성 인식 입력 {:.1} dB", c.label(), w.0);
        assert!((w.0 - expect).abs() < 1.0, "{c:?} stt {} / {expect}", w.0);
    }
    // 목소리 크기 재기도 고른 채널로
    let v = sermon_shorts::voice::normalize(&json!({ "mode": "auto" }));
    let l = sermon_shorts::voice::analyze(&src, &[(1.0, 5.0)], &v, Channel::Left.filter()).unwrap().i;
    let r = sermon_shorts::voice::analyze(&src, &[(1.0, 5.0)], &v, Channel::Right.filter()).unwrap().i;
    println!("크기 재기: 왼쪽만 {l} LUFS, 오른쪽만 {r} LUFS");
    assert!(r - l > 12.0);
}

/// 실제 위스퍼로: 왼쪽이 무음인 영상에서 [오른쪽만]은 말이 나오고 [왼쪽만]은 안 나온다.
/// 위스퍼가 설치된 PC 에서만: `SS_STT_TEST_VIDEO=<left_silent.mp4> SS_RUNTIME_DIR=<engine 이 든 임시 폴더> cargo test --release --test audio_channel whisper -- --ignored --nocapture`
#[test]
#[ignore]
fn whisper_hears_the_chosen_channel() {
    let video = PathBuf::from(std::env::var("SS_STT_TEST_VIDEO").expect("SS_STT_TEST_VIDEO"));
    for c in [Channel::Right, Channel::Left] {
        let r = stt::transcribe(&video, None, None, "", c, &|_, _, _| {}, Default::default());
        let words: Vec<String> = r.as_ref().ok().and_then(|v| v["words"].as_array()).map(|a| a.iter().filter_map(|w| w["text"].as_str().map(String::from)).collect()).unwrap_or_default();
        println!("{}: 낱말 {}개 {}", c.label(), words.len(), words.join(" "));
        if c == Channel::Right { assert!(words.len() > 20); } else { assert!(words.len() < 5); }
    }
}
