//! 목소리 보정: 잡음 섞인 시험 소리를 만들어 보정 전후의 음량(LUFS)·말 사이 잡음·시각(밀리지 않는지)을 재고,
//! 미리보기와 내보낸 mp4 의 소리가 같은지, 다시 만들기·멈추기를 본다.
use sermon_shorts::audio_ch::Channel;
use sermon_shorts::cleanup::{self, Cleanup, Preset};
use sermon_shorts::{edl, export, media, player, theme};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

const SR: usize = 48000;
const SECS: f64 = 20.0;
/// 말처럼 들리는 덩어리: 2초마다 0.5초부터 1.7초까지
const BURST: (f64, f64) = (0.5, 1.7);

fn have_ffmpeg() -> bool { media::command("ffmpeg").arg("-version").output().is_ok_and(|o| o.status.success()) }
fn work() -> PathBuf {
    let d = std::env::temp_dir().join(format!("ss_cleanup_{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    // 보정한 wav 는 임시 폴더에
    unsafe { std::env::set_var("SS_RUNTIME_DIR", d.join("rt")) };
    d
}

/// 배음이 있는 말소리 흉내(조용한 녹음) + 쉬- 잡음 + 60Hz 웅- 소리
fn noisy_source(name: &str) -> PathBuf {
    let path = work().join(format!("{name}.mp4"));
    let voice = format!("aevalsrc=between(mod(t\\,2)\\,{}\\,{})*(0.6+0.4*sin(2*PI*4*t))*(0.05*sin(2*PI*220*t)+0.03*sin(2*PI*660*t)+0.02*sin(2*PI*1540*t)+0.01*sin(2*PI*3080*t)):s=48000:d={SECS}", BURST.0, BURST.1);
    let o = media::command("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("color=c=0x1e3a5f:s=640x360:r=30:d={SECS}"),
        "-f", "lavfi", "-i", &voice, "-f", "lavfi", "-i", &format!("anoisesrc=color=pink:amplitude=0.012:r=48000:d={SECS}:seed=7"),
        "-f", "lavfi", "-i", &format!("sine=frequency=60:sample_rate=48000:d={SECS}"),
        "-filter_complex", "[3:a]volume=0.06[h];[1:a][2:a][h]amix=inputs=3:duration=first:normalize=0,pan=stereo|c0=c0|c1=c0[a]", "-map", "0:v", "-map", "[a]",
        "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k", "-t", &SECS.to_string()]).arg(&path).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    path
}

fn mono(p: &Path) -> Vec<f32> {
    let o = media::command("ffmpeg").args(["-v", "error", "-i"]).arg(p).args(["-vn", "-af", "pan=mono|c0=0.5*c0+0.5*c1", "-ar", "48000", "-f", "f32le", "-"]).output().unwrap();
    o.stdout.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect()
}
fn db(x: &[f32]) -> f64 { (10.0 * (x.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64).max(1e-12).log10()).max(-120.0) }
/// (말하는 동안, 말 사이) 크기. 덩어리 앞뒤는 빼고
fn speech_and_gap(x: &[f32]) -> (f64, f64) {
    let (mut s, mut g) = (vec![], vec![]);
    for (i, &v) in x.iter().enumerate() {
        let t = (i as f64 / SR as f64) % 2.0;
        if t > BURST.0 + 0.1 && t < BURST.1 - 0.1 { s.push(v) } else if t < BURST.0 - 0.1 || t > BURST.1 + 0.25 { g.push(v) }
    }
    (db(&s), db(&g))
}
/// 덩어리가 시작하는 시각이 원본보다 얼마나 밀렸는지 (ms): 1ms 크기 곡선의 교차상관
fn lag_ms(a: &[f32], b: &[f32]) -> i64 {
    let env = |x: &[f32]| { let e: Vec<f64> = x.chunks(SR / 1000).map(|c| (c.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / c.len() as f64).sqrt()).collect(); let m = e.iter().sum::<f64>() / e.len() as f64; e.into_iter().map(|v| v - m).collect::<Vec<_>>() };
    let (a, b) = (env(a), env(b));
    let n = a.len().min(b.len()) as i64;
    (-150i64..=150).max_by(|&p, &q| {
        let c = |l: i64| (0..n).filter(|i| i + l >= 0 && i + l < n).map(|i| a[i as usize] * b[(i + l) as usize]).sum::<f64>();
        c(p).total_cmp(&c(q))
    }).unwrap()
}
fn lufs(p: &Path) -> f64 { cleanup::integrated_lufs(p, &AtomicBool::new(false)).unwrap() }
fn render(src: &Path, ch: Channel, c: &Cleanup) -> PathBuf {
    let d = media::probe(src).unwrap().duration;
    cleanup::render(src, d, ch, c, &|_, _| {}, &AtomicBool::new(false)).expect("보정")
}
fn wave_picture(p: &Path, out: &Path) {
    let _ = media::command("ffmpeg").args(["-v", "error", "-y", "-i"]).arg(p).args(["-filter_complex", "aformat=channel_layouts=mono,showwavespic=s=1200x200:colors=#2563eb", "-frames:v", "1"]).arg(out).status();
}

#[test]
fn presets_make_speech_louder_than_noise_without_moving_it() {
    if !have_ffmpeg() { return; }
    let src = noisy_source("presets");
    let before = mono(&src);
    let (s0, g0) = speech_and_gap(&before);
    let l0 = lufs(&src);
    println!("보정 전     : {l0:6.1} LUFS · 말 {s0:6.1} dB · 말 사이 {g0:6.1} dB · 차이 {:5.1} dB", s0 - g0);
    let pictures = std::env::var("SS_CLEANUP_PICTURES").ok().map(PathBuf::from);
    if let Some(d) = &pictures { std::fs::create_dir_all(d).unwrap(); wave_picture(&src, &d.join("wave_before.png")); }
    let mut last_gap = s0 - g0;
    for p in [Preset::Natural, Preset::Clear, Preset::Strong] {
        let out = render(&src, Channel::Stereo, &Cleanup::preset_of(p));
        let x = mono(&out);
        let (s, g) = speech_and_gap(&x);
        let l = lufs(&out);
        let lag = lag_ms(&before, &x);
        println!("{:<8}: {l:6.1} LUFS · 말 {s:6.1} dB · 말 사이 {g:6.1} dB · 차이 {:5.1} dB · 밀림 {lag} ms · 길이 {:.3}초", p.label(), s - g, x.len() as f64 / SR as f64);
        if let Some(d) = &pictures { wave_picture(&out, &d.join(format!("wave_{}.png", p.id()))); std::fs::copy(&out, d.join(format!("{}.wav", p.id()))).unwrap(); }
        assert!((l - cleanup::TARGET_LUFS).abs() < 1.5, "{p:?} 음량 {l}");
        assert!((s - g) - (s0 - g0) > 5.0, "{p:?} 잡음이 충분히 줄지 않음");
        assert!(s - g > last_gap - 1.0, "{p:?} 강한 설정이 약한 설정보다 못함");
        assert!(lag.abs() <= 15, "{p:?} 소리가 {lag}ms 밀림");
        assert!((x.len() as f64 / SR as f64 - before.len() as f64 / SR as f64).abs() < 0.05, "{p:?} 길이가 달라짐");
        last_gap = s - g;
    }
}

/// 단계를 하나만 켜도 만들어지고, 소리 시각이 밀리지 않는다
#[test]
fn each_stage_alone_keeps_the_timing() {
    if !have_ffmpeg() { return; }
    let src = noisy_source("stages");
    let before = mono(&src);
    let none = Cleanup { preset: Preset::Custom, highpass: false, denoise: false, eq: false, deess: false, comp: false, gate: false, loudness: false, ..Cleanup::preset_of(Preset::Strong) };
    let cases: [(&str, Cleanup); 8] = [
        ("아무것도 안 켬", none.clone()),
        ("저음 자르기", Cleanup { highpass: true, ..none.clone() }),
        ("잡음 줄이기", Cleanup { denoise: true, ..none.clone() }),
        ("EQ", Cleanup { eq: true, ..none.clone() }),
        ("치찰음", Cleanup { deess: true, ..none.clone() }),
        ("컴프", Cleanup { comp: true, ..none.clone() }),
        ("게이트", Cleanup { gate: true, ..none.clone() }),
        ("음량 맞춤", Cleanup { loudness: true, ..none.clone() }),
    ];
    for (name, c) in cases {
        let x = mono(&render(&src, Channel::Stereo, &c));
        let (s, g) = speech_and_gap(&x);
        let lag = lag_ms(&before, &x);
        println!("{name:<10}: 말 {s:6.1} dB · 말 사이 {g:6.1} dB · 밀림 {lag} ms");
        assert!(lag.abs() <= 15, "{name}: {lag}ms");
        assert!((x.len() as i64 - before.len() as i64).abs() < SR as i64 / 20, "{name}: 길이");
    }
}

#[test]
fn preview_and_export_use_the_same_sound() {
    if !have_ffmpeg() { return; }
    let src = noisy_source("same");
    let c = Cleanup::preset_of(Preset::Clear);
    let wav = render(&src, Channel::Stereo, &c);
    let spans = player::timeline(&[(2.0, 12.0)]);
    let pv: Vec<f32> = player::decode_preview_sound(&src, &player::AudioSrc { file: Some(wav), filter: None }, &spans, 0.0, 1.0).chunks_exact(2).map(|s| (s[0] + s[1]) / 2.0).collect();
    let probe = media::probe(&src).unwrap();
    let segs = export::frame_align(&[edl::Segment { id: String::new(), first_word_id: 0, last_word_id: 0, start: 2.0, end: 12.0, piece: None }], &[], export::grid_of(&probe).unwrap()).0;
    for d in [0.0, 0.3] {
        let out = src.with_file_name(format!("same_out_{}.mp4", (d * 10.0) as i32));
        let th = theme::normalize(Some(&serde_json::from_str::<Value>(include_str!("../assets/themes/basic-blank.json")).unwrap()));
        let req = export::Request {
            source: src.clone(), out: out.clone(), words: vec![], segs: segs.clone(), lines: vec![], theme: th, crop: export::Crop::default(), fade_ms: 10.0,
            meta: export::Meta { title: String::new(), verse: String::new(), speaker: String::new(), church: String::new() },
            encoder: export::Encoder::X264, voice: None, bgm: None, bgm_file: None, bgm_plan: None, audio_offset: d, sound: export::Sound { cleanup: c.clone(), ..Default::default() },
        };
        export::run(req, Arc::new(Mutex::new(Default::default()))).expect("내보내기");
        let ex = mono(&out);
        let (a, b) = (db(&pv), db(&ex));
        let lag = lag_ms(&pv, &ex);
        let raw: Vec<f32> = mono(&src)[2 * SR..12 * SR].to_vec();
        println!("싱크 {d:+.1}: 미리보기 {a:.1} dB · 내보낸 mp4 {b:.1} dB · 원본 {:.1} dB · 미리보기↔mp4 시각 차이 {lag} ms", db(&raw));
        assert!((a - b).abs() < 0.8, "크기가 다름 {a} / {b}");
        assert!(lag.abs() <= 40, "시각이 다름 {lag}ms");
    }
}

#[test]
fn cache_channel_and_cancel() {
    if !have_ffmpeg() { return; }
    let src = noisy_source("cache");
    let c = Cleanup::preset_of(Preset::Natural);
    let t = std::time::Instant::now();
    let a = render(&src, Channel::Stereo, &c);
    let first = t.elapsed();
    let t = std::time::Instant::now();
    assert_eq!(render(&src, Channel::Stereo, &c), a);
    println!("처음 만들기 {:.2}초(20초 소리), 다시 부르기 {:.3}초", first.as_secs_f64(), t.elapsed().as_secs_f64());
    assert!(t.elapsed().as_millis() < 300);
    // 설정·채널이 다르면 다른 파일
    assert_ne!(cleanup::output_path(&src, Channel::Left, &c), a);
    assert_ne!(cleanup::output_path(&src, Channel::Stereo, &Cleanup { noise_amt: 55.0, ..c.clone() }), a);
    // 이름만 다르고 값이 같으면 같은 파일
    assert_eq!(cleanup::output_path(&src, Channel::Stereo, &Cleanup { preset: Preset::Custom, ..c.clone() }), a);
    let strong = Cleanup::preset_of(Preset::Strong);
    let r = cleanup::render(&src, SECS, Channel::Stereo, &strong, &|_, _| {}, &AtomicBool::new(true));
    assert_eq!(r.unwrap_err(), cleanup::CANCELLED);
    assert!(!cleanup::output_path(&src, Channel::Stereo, &strong).exists());
    // 저장·읽기
    for p in Preset::MAIN { let c = Cleanup::default().choose(p); assert_eq!(Cleanup::from_value(&c.to_value()), c); }
}

/// 직접 만든 잡음 섞인 말 영상으로 숫자 보기: `SS_NOISY_VIDEO=<noisy.mp4> cargo test --release --test voice_cleanup real -- --ignored --nocapture`
#[test]
#[ignore]
fn real_speech_report() {
    work();
    let src = PathBuf::from(std::env::var("SS_NOISY_VIDEO").expect("SS_NOISY_VIDEO"));
    let pictures = std::env::var("SS_CLEANUP_PICTURES").ok().map(PathBuf::from);
    // 말이 없는 곳 / 있는 곳은 0.05초 조각 크기의 아래·위 10% 로
    let stats = |p: &Path| { let mut v: Vec<f64> = mono(p).chunks(SR / 20).map(db).collect(); v.sort_by(f64::total_cmp); (v[v.len() * 9 / 10], v[v.len() / 10]) };
    let before = mono(&src);
    let (s, g) = stats(&src);
    println!("보정 전: {:.1} LUFS · 큰 곳 {s:.1} dB · 조용한 곳 {g:.1} dB", lufs(&src));
    if let Some(d) = &pictures { std::fs::create_dir_all(d).unwrap(); wave_picture(&src, &d.join("speech_before.png")); }
    for p in [Preset::Natural, Preset::Clear, Preset::Strong] {
        let out = render(&src, Channel::Stereo, &Cleanup::preset_of(p));
        let (s, g) = stats(&out);
        println!("{}: {:.1} LUFS · 큰 곳 {s:.1} dB · 조용한 곳 {g:.1} dB · 밀림 {} ms", p.label(), lufs(&out), lag_ms(&before, &mono(&out)));
        if let Some(d) = &pictures { wave_picture(&out, &d.join(format!("speech_{}.png", p.id()))); std::fs::copy(&out, d.join(format!("speech_{}.wav", p.id()))).unwrap(); }
    }
}

/// 보정해도 말이 잘리지 않는지 실제 위스퍼로 (위스퍼가 설치된 PC 에서만):
/// `SS_STT_WAVS=<wav;wav…> SS_RUNTIME_DIR=<engine 이 든 임시 폴더> cargo test --release --test voice_cleanup whisper -- --ignored --nocapture`
#[test]
#[ignore]
fn whisper_still_hears_every_sentence() {
    for p in std::env::var("SS_STT_WAVS").expect("SS_STT_WAVS").split(';') {
        let r = sermon_shorts::stt::transcribe(Path::new(p), None, None, "", Channel::Stereo, &|_, _, _| {}, Default::default()).expect("음성 인식");
        let words: Vec<String> = r["words"].as_array().map(|a| a.iter().filter_map(|w| w["text"].as_str().map(String::from)).collect()).unwrap_or_default();
        println!("{}: 낱말 {}개 {}", Path::new(p).file_name().unwrap().to_string_lossy(), words.len(), words.join(" "));
    }
}

/// AI 잡음 제거: 공식 릴리스에서 실제로 받아(SHA256 확인) 돌린다. 인터넷과 **사람 말소리**에 잡음을 섞은 영상이 필요해서 따로:
/// (만든 소리는 AI 가 잡음으로 보고 지운다)
/// `SS_NOISY_VIDEO=<말+잡음 영상·소리> cargo test --release --test voice_cleanup ai_ -- --ignored --nocapture --test-threads=1`
#[test]
#[ignore]
fn ai_noise_removal_downloads_and_runs() {
    use sermon_shorts::deepfilter;
    work();
    let none = AtomicBool::new(false);
    if !deepfilter::installed() {
        let last = Mutex::new(0f32);
        let t = std::time::Instant::now();
        deepfilter::download(&|f| *last.lock().unwrap() = f, &none).expect("받기");
        println!("받기 {} MB, {:.1}초", deepfilter::size_mb(), t.elapsed().as_secs_f64());
        assert!(*last.lock().unwrap() > 0.999);
    }
    assert!(deepfilter::installed());
    let src = PathBuf::from(std::env::var("SS_NOISY_VIDEO").expect("SS_NOISY_VIDEO: 사람 말소리에 잡음을 섞은 파일"));
    let before = mono(&src);
    let stats = |x: &[f32]| { let mut v: Vec<f64> = x.chunks(SR / 20).map(db).collect(); v.sort_by(f64::total_cmp); (v[v.len() * 9 / 10], v[v.len() / 10]) };
    // AI 만 (다른 단계 끔)
    let only = Cleanup { preset: Preset::Custom, ai: true, highpass: false, denoise: false, eq: false, deess: false, comp: false, gate: false, loudness: false, ..Cleanup::preset_of(Preset::Natural) };
    let t = std::time::Instant::now();
    let x = mono(&render(&src, Channel::Stereo, &only));
    let secs = before.len() as f64 / SR as f64;
    let ((s0, g0), (s, g)) = (stats(&before), stats(&x));
    let lag = lag_ms(&before, &x);
    println!("AI 만: {:.0}초 소리를 {:.1}초에 · 큰 곳 {s0:.1}→{s:.1} dB · 조용한 곳 {g0:.1}→{g:.1} dB · 밀림 {lag} ms · 길이 차이 {} 샘플", secs, t.elapsed().as_secs_f64(), x.len() as i64 - before.len() as i64);
    assert!((s - g) - (s0 - g0) > 6.0, "잡음이 줄지 않음");
    assert!(lag.abs() <= 10, "{lag}ms 밀림");
    assert!((x.len() as i64 - before.len() as i64).abs() < SR as i64 / 20);
    // 전체 설정과 함께
    let full = Cleanup::preset_of(Preset::Natural).choose(Preset::Clear);
    let full = Cleanup { ai: true, denoise: false, ..full };
    let out = render(&src, Channel::Stereo, &full);
    let y = mono(&out);
    let (s, g) = stats(&y);
    println!("AI + 또렷하게: {:.1} LUFS · 큰 곳 {s:.1} dB · 조용한 곳 {g:.1} dB · 밀림 {} ms", lufs(&out), lag_ms(&before, &y));
    assert!((lufs(&out) - cleanup::TARGET_LUFS).abs() < 1.5);
    if let Ok(d) = std::env::var("SS_CLEANUP_PICTURES") { let d = PathBuf::from(d); std::fs::create_dir_all(&d).unwrap(); wave_picture(&out, &d.join("speech_ai.png")); std::fs::copy(&out, d.join("speech_ai.wav")).unwrap(); }
}

/// 2분이 넘는 소리는 나눠서 처리한다: 나눈 곳(120초·240초)에서도 길이·시각·크기가 이어진다
#[test]
#[ignore]
fn ai_long_audio_is_seamless() {
    use sermon_shorts::deepfilter;
    let dir = work();
    let none = AtomicBool::new(false);
    if !deepfilter::installed() { deepfilter::download(&|_| {}, &none).expect("받기"); }
    // 계속 이어지는 말소리 흉내 250초
    let src = dir.join("long.wav");
    let o = media::command("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "aevalsrc=(0.6+0.4*sin(2*PI*4*t))*between(mod(t\\,2)\\,0.3\\,1.8)*(0.15*sin(2*PI*220*t)+0.09*sin(2*PI*660*t)+0.06*sin(2*PI*1540*t)):s=48000:d=250",
        "-f", "lavfi", "-i", "anoisesrc=color=pink:amplitude=0.01:r=48000:d=250:seed=3", "-filter_complex", "amix=inputs=2:normalize=0", "-ac", "2", "-c:a", "pcm_s16le"]).arg(&src).output().unwrap();
    assert!(o.status.success());
    let seen = Mutex::new(vec![]);
    let t = std::time::Instant::now();
    let out = deepfilter::run(&src, &dir.join("ai-long"), 250.0, &|f| seen.lock().unwrap().push(f), &none).expect("처리");
    let (a, b) = (mono(&src), mono(&out));
    println!("250초 소리를 {:.1}초에 · 길이 {} / {} 샘플 · 진행 {:?}", t.elapsed().as_secs_f64(), b.len(), a.len(), seen.lock().unwrap());
    assert_eq!(a.len(), b.len());
    for at in [60usize, 120, 180, 240] {
        let w = (at - 4) * SR..(at + 4) * SR;
        let lag = lag_ms(&a[w.clone()], &b[w.clone()]);
        println!("{at}초 근처: 원본 {:.1} dB → {:.1} dB · 밀림 {lag} ms", db(&a[w.clone()]), db(&b[w.clone()]));
        assert!(lag.abs() <= 10);
    }
}
