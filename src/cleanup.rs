//! 목소리 보정 (ffmpeg 내장 필터): highpass → (AI 잡음 제거) → afftdn → equalizer → deesser → acompressor → agate → loudnorm(-14 LUFS).
//! 원본 소리 전체를 한 번 처리해 wav 로 만들어 두고, **미리보기와 내보내기가 같은 wav 를 쓴다** (들은 그대로 나온다).
//! wav 는 원본과 같은 시각(0초 시작)이라 컷·자막·소리 위치 계산은 그대로다. 설정이 바뀌면 새로 만든다.
//! 값은 프로젝트마다 `"cleanup": { preset, 단계별 켜기, 세기 }`.
use crate::audio_ch::Channel;
use md5::Digest;
use serde_json::{json, Map, Value};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

pub const KEY: &str = "cleanup";
pub const TARGET_LUFS: f64 = -14.0;
/// 처리 방법을 바꾸면 올린다 (예전에 만들어 둔 wav 를 다시 만들게)
const VERSION: u32 = 1;
/// 48kHz 에서 afftdn 이 늦추는 샘플 수
const AFFTDN_DELAY: u32 = 1200;
/// 보정한 wav 를 몇 개까지 남길지
const KEEP: usize = 3;
pub const CANCELLED: &str = "목소리 보정을 멈췄습니다.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Preset { #[default] Off, Natural, Clear, Strong, Custom }
impl Preset {
    /// 기본 화면의 네 가지
    pub const MAIN: [Preset; 4] = [Preset::Off, Preset::Natural, Preset::Clear, Preset::Strong];
    pub fn id(self) -> &'static str { match self { Preset::Off => "off", Preset::Natural => "natural", Preset::Clear => "clear", Preset::Strong => "strong", Preset::Custom => "custom" } }
    pub fn label(self) -> &'static str { match self { Preset::Off => "끄기", Preset::Natural => "자연스럽게", Preset::Clear => "또렷하게", Preset::Strong => "강하게", Preset::Custom => "직접 조정" } }
    pub fn parse(s: &str) -> Preset { [Preset::Natural, Preset::Clear, Preset::Strong, Preset::Custom].into_iter().find(|p| p.id() == s).unwrap_or(Preset::Off) }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cleanup {
    pub preset: Preset,
    // 단계별 켜기
    pub highpass: bool,
    pub denoise: bool,
    pub eq: bool,
    pub deess: bool,
    pub comp: bool,
    pub gate: bool,
    pub loudness: bool,
    /// AI 잡음 제거 (DeepFilterNet, 받은 경우)
    pub ai: bool,
    // EQ (dB, -9 ~ +9): 저 250Hz · 중 1.2kHz · 고 4kHz
    pub eq_low: f64,
    pub eq_mid: f64,
    pub eq_high: f64,
    // 세기 (0 ~ 100)
    pub comp_amt: f64,
    pub gate_amt: f64,
    pub noise_amt: f64,
}

impl Default for Cleanup { fn default() -> Self { let mut c = Cleanup::preset_of(Preset::Natural); c.preset = Preset::Off; c } }

impl Cleanup {
    /// 미리 정한 값 (끄기·직접 조정은 자연스럽게 값에서 시작)
    pub fn preset_of(p: Preset) -> Cleanup {
        let (low, mid, high, comp, gate, noise) = match p {
            Preset::Clear => (-4.0, 0.0, 4.0, 50.0, 40.0, 50.0),
            Preset::Strong => (-6.0, 0.0, 5.0, 75.0, 65.0, 80.0),
            _ => (-2.0, 0.0, 2.0, 30.0, 25.0, 30.0),
        };
        Cleanup { preset: p, highpass: true, denoise: true, eq: true, deess: true, comp: true, gate: true, loudness: true, ai: false, eq_low: low, eq_mid: mid, eq_high: high, comp_amt: comp, gate_amt: gate, noise_amt: noise }
    }
    /// 기본 화면에서 고르기: 값은 그 설정대로, AI 잡음 제거 선택은 그대로
    pub fn choose(&self, p: Preset) -> Cleanup {
        if p == Preset::Off { return Cleanup { preset: Preset::Off, ..self.clone() }; }
        let mut c = Cleanup::preset_of(p);
        c.ai = self.ai;
        // AI 를 쓰면 afftdn 대신
        if c.ai { c.denoise = false; }
        c
    }
    pub fn is_on(&self) -> bool { self.preset != Preset::Off }
    pub fn from_value(v: &Value) -> Cleanup {
        if !v.is_object() { return Cleanup::default(); }
        let preset = Preset::parse(v["preset"].as_str().unwrap_or(""));
        let d = Cleanup::preset_of(preset);
        let b = |k: &str, d: bool| v[k].as_bool().unwrap_or(d);
        let n = |k: &str, d: f64, lo: f64, hi: f64| v[k].as_f64().filter(|x| x.is_finite()).map(|x| x.clamp(lo, hi)).unwrap_or(d);
        Cleanup { preset, highpass: b("highpass", d.highpass), denoise: b("denoise", d.denoise), eq: b("eq", d.eq), deess: b("deess", d.deess), comp: b("comp", d.comp), gate: b("gate", d.gate), loudness: b("loudness", d.loudness), ai: b("ai", false),
            eq_low: n("eqLow", d.eq_low, -9.0, 9.0), eq_mid: n("eqMid", d.eq_mid, -9.0, 9.0), eq_high: n("eqHigh", d.eq_high, -9.0, 9.0),
            comp_amt: n("compAmount", d.comp_amt, 0.0, 100.0), gate_amt: n("gateAmount", d.gate_amt, 0.0, 100.0), noise_amt: n("noiseAmount", d.noise_amt, 0.0, 100.0) }
    }
    pub fn to_value(&self) -> Value {
        json!({ "preset": self.preset.id(), "highpass": self.highpass, "denoise": self.denoise, "eq": self.eq, "deess": self.deess, "comp": self.comp, "gate": self.gate, "loudness": self.loudness, "ai": self.ai,
            "eqLow": self.eq_low, "eqMid": self.eq_mid, "eqHigh": self.eq_high, "compAmount": self.comp_amt, "gateAmount": self.gate_amt, "noiseAmount": self.noise_amt })
    }
    pub fn of(rest: &Map<String, Value>) -> Cleanup { rest.get(KEY).map(Cleanup::from_value).unwrap_or_default() }

    /// 첫 단계 (AI 앞): 채널 → 저음 자르기
    pub fn first_filters(&self, channel: Channel) -> Vec<String> {
        // 원본의 소리 시작이 0초가 아니어도 같은 시각에 오게
        let mut f = vec!["aresample=48000:async=1:first_pts=0".to_string(), "aformat=channel_layouts=stereo".to_string()];
        if let Some(c) = channel.filter() { f.push(c.to_string()); }
        // 두 번 걸어 더 가파르게 (60Hz 웅- 소리까지 줄게)
        if self.highpass { f.push("highpass=f=80:poles=2,highpass=f=80:poles=2".into()); }
        f
    }
    /// 둘째 단계: (크기 맞추기) → 잡음 → EQ → 치찰음 → 컴프.
    /// gain_db: 컴프·게이트 문턱이 맞게 먼저 -20 LUFS 로 맞추는 값. floor_db: 맞추기 전 녹음의 바탕 잡음 크기
    pub fn main_filters(&self, gain_db: f64, floor_db: f64) -> Vec<String> {
        let lin = |db: f64| 10f64.powf(db / 20.0);
        let mut f = vec![];
        if gain_db.abs() >= 0.05 { f.push(format!("volume={gain_db:.1}dB")); }
        if self.denoise && self.noise_amt > 0.0 {
            // 줄이는 양 6 ~ 30 dB. 이 녹음에서 잰 바탕 잡음보다 8 ~ 20 dB 위까지를 잡음으로 본다
            let nf = (floor_db + gain_db + 8.0 + self.noise_amt * 0.12).clamp(-80.0, -20.0);
            f.push(format!("afftdn=nr={:.1}:nf={nf:.1}", 6.0 + self.noise_amt * 0.24));
            // afftdn 은 소리를 1200샘플(25ms) 늦춘다: 앞을 잘라 제자리로
            f.push(format!("atrim=start_sample={AFFTDN_DELAY},asetpts=PTS-STARTPTS,apad=pad_len={AFFTDN_DELAY}"));
        }
        if self.eq {
            for (hz, q, g) in [(250.0, 1.0, self.eq_low), (1200.0, 0.9, self.eq_mid), (4000.0, 0.9, self.eq_high)] {
                if g.abs() >= 0.05 { f.push(format!("equalizer=f={hz}:t=q:w={q}:g={g:.1}")); }
            }
        }
        if self.deess { f.push("deesser=i=0.4:m=0.5:f=0.5".into()); }
        if self.comp && self.comp_amt > 0.0 {
            let a = self.comp_amt / 100.0;
            f.push(format!("acompressor=threshold={:.4}:ratio={:.2}:attack=10:release=200:knee=2.8:makeup={:.3}", lin(-16.0 - 10.0 * a), 1.5 + 3.0 * a, lin(1.0 + 4.0 * a)));
        }
        f
    }
    fn gate_on(&self) -> bool { self.gate && self.gate_amt > 0.0 }
    /// 셋째 단계: 게이트. 앞 단계를 거친 소리의 말 사이 크기(floor_db)와 말 크기(loud_db)를 보고 문턱을 정한다
    pub fn gate_filter(&self, floor_db: f64, loud_db: f64) -> Option<String> {
        if !self.gate_on() { return None; }
        let lin = |db: f64| 10f64.powf(db / 20.0);
        let a = self.gate_amt / 100.0;
        // 말 사이 크기보다 4 ~ 10 dB 위에서 닫고, 말(큰 곳)보다 12dB 아래는 넘지 않는다. 6 ~ 24 dB 줄인다
        let th = (floor_db + 4.0 + 6.0 * a).min(loud_db - 12.0).clamp(-70.0, -20.0);
        Some(format!("agate=threshold={:.5}:range={:.4}:ratio={:.1}:attack=5:release=250:knee=2.8", lin(th), lin(-6.0 - 18.0 * a), 2.0 + 2.0 * a))
    }
    /// 같은 소리가 나오는 설정인지 비교할 글 (미리 정한 이름은 빼고)
    fn signature(&self) -> String {
        let mut v = self.to_value();
        v.as_object_mut().unwrap().remove("preset");
        v.to_string()
    }
}

pub fn dir() -> PathBuf { crate::youtube::cache_dir().join("voicefx") }

/// 이 원본·채널·설정으로 만들 wav 경로
pub fn output_path(source: &Path, channel: Channel, c: &Cleanup) -> PathBuf {
    let meta = std::fs::metadata(source).ok();
    let len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let mtime = meta.and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis()).unwrap_or(0);
    let key = format!("{VERSION}|{}|{len}|{mtime}|{}|{}", source.to_string_lossy(), channel.id(), c.signature());
    let hash: String = md5::Md5::digest(key.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    dir().join(format!("{hash}.wav"))
}

/// 진행: (0~1, 단계 이름)
pub type Progress<'a> = dyn Fn(f32, &str) + Sync + 'a;

/// 보정한 wav 를 만든다 (이미 있으면 바로). cancel 이 켜지면 멈춘다
pub fn render(source: &Path, duration: f64, channel: Channel, c: &Cleanup, progress: &Progress, cancel: &AtomicBool) -> Result<PathBuf, String> {
    let out = output_path(source, channel, c);
    // 이미 있으면 다른 것을 만드는 중이어도 바로 (wav 는 다 만든 뒤에만 이 이름이 된다)
    if out.exists() { touch(&out); return Ok(out); }
    // 미리보기와 내보내기가 동시에 불러도 하나씩
    static ONE: Mutex<()> = Mutex::new(());
    let _g = loop {
        if cancel.load(Ordering::Relaxed) { return Err(CANCELLED.into()); }
        match ONE.try_lock() {
            Ok(g) => break g,
            Err(std::sync::TryLockError::Poisoned(p)) => break p.into_inner(),
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(100)),
        }
    };
    if out.exists() { touch(&out); return Ok(out); }
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    let work = out.with_extension(format!("work-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let r = render_in(&work, &out, source, duration, channel, c, progress, cancel);
    let _ = std::fs::remove_dir_all(&work);
    r?;
    prune(&out);
    Ok(out)
}

fn render_in(work: &Path, out: &Path, source: &Path, duration: f64, channel: Channel, c: &Cleanup, progress: &Progress, cancel: &AtomicBool) -> Result<(), String> {
    let ai = c.ai && crate::deepfilter::installed();
    if c.ai && !ai { return Err("AI 잡음 제거를 아직 받지 않았습니다. [목소리] 탭에서 받거나 끄세요.".into()); }
    let dur = duration.max(0.1);
    // 1) 원본 → 채널·저음 자르기
    let base = work.join("base.wav");
    ffmpeg(&[("-i", source)], &["-vn", "-af", &c.first_filters(channel).join(","), "-ar", "48000", "-c:a", if ai { "pcm_s16le" } else { "pcm_f32le" }, "-rf64", "auto"], &base, dur, &|f| progress(f * 0.2, "소리 뽑는 중"), cancel)?;
    // 2) AI 잡음 제거
    let input = if ai {
        progress(0.2, "AI 잡음 제거 중");
        crate::deepfilter::run(&base, &work.join("ai"), dur, &|f| progress(0.2 + f * 0.35, "AI 잡음 제거 중"), cancel)?
    } else { base.clone() };
    let start = if ai { 0.55 } else { 0.2 };
    let rest = 1.0 - start;
    // 3) 크기 재기: 컴프·게이트가 녹음 크기와 상관없이 같게 듣도록 -20 LUFS 로
    let gain = if (c.comp && c.comp_amt > 0.0) || c.gate_on() {
        let i = integrated_lufs(&input, cancel)?;
        if i > -65.0 { (-20.0 - i).clamp(-15.0, 30.0) } else { 0.0 }
    } else { 0.0 };
    let floor = if c.denoise && c.noise_amt > 0.0 { let (floor, loud) = levels(&input, cancel)?; floor.min(loud - 6.0) } else { -60.0 };
    progress(start + rest * 0.15, "목소리 다듬는 중");
    // 4) 필터 + loudnorm 재기
    let mid = work.join("mid.wav");
    let mut f = c.main_filters(gain, floor);
    if f.is_empty() { f.push("anull".into()); }
    ffmpeg(&[("-i", &input)], &["-af", &f.join(","), "-ar", "48000", "-c:a", "pcm_f32le", "-rf64", "auto"], &mid, dur, &|p| progress(start + rest * (0.15 + p * 0.3), "목소리 다듬는 중"), cancel)?;
    // 말 사이 잡소리: 지금까지 처리한 소리를 재서 문턱을 정한다
    let mid = if c.gate_on() {
        let (floor, loud) = levels(&mid, cancel)?;
        let gated = work.join("gated.wav");
        let g = c.gate_filter(floor, loud).unwrap_or_else(|| "anull".into());
        ffmpeg(&[("-i", &mid)], &["-af", &g, "-ar", "48000", "-c:a", "pcm_f32le", "-rf64", "auto"], &gated, dur, &|p| progress(start + rest * (0.45 + p * 0.1), "말 사이 잡소리 줄이는 중"), cancel)?;
        gated
    } else { mid };
    // 5) 음량 맞춤
    let part = work.join("out.wav");
    let last = if c.loudness {
        let m = loudnorm_stats(&mid, cancel)?;
        progress(start + rest * 0.7, "음량 맞추는 중");
        match m {
            Some(m) => format!("loudnorm=I={TARGET_LUFS}:TP=-1.5:LRA=11:measured_I={}:measured_TP={}:measured_LRA={}:measured_thresh={}:offset={}:linear=true,aresample=48000", m[0], m[1], m[2], m[3], m[4]),
            // 거의 무음
            None => "anull".into(),
        }
    } else { "alimiter=limit=0.84:level=false:latency=true".into() };
    ffmpeg(&[("-i", &mid)], &["-af", &last, "-ar", "48000", "-c:a", "pcm_s16le", "-rf64", "auto"], &part, dur, &|p| progress(start + rest * (0.7 + p * 0.3), "음량 맞추는 중"), cancel)?;
    std::fs::rename(&part, out).map_err(|e| e.to_string())?;
    progress(1.0, "완료");
    Ok(())
}

fn touch(p: &Path) { if let Ok(f) = std::fs::File::options().append(true).open(p) { let _ = f.set_modified(std::time::SystemTime::now()); } }

/// 오래된 wav 지우기 (방금 만든 것 포함 KEEP 개)
fn prune(keep: &Path) {
    let Ok(rd) = std::fs::read_dir(dir()) else { return };
    let mut v: Vec<(std::time::SystemTime, PathBuf)> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "wav") && p != keep)
        .filter_map(|p| Some((p.metadata().ok()?.modified().ok()?, p))).collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, p) in v.into_iter().skip(KEEP - 1) { let _ = std::fs::remove_file(p); }
}

/// ffmpeg 한 번. progress(0~1), cancel 이면 끈다
fn ffmpeg(inputs: &[(&str, &Path)], args: &[&str], out: &Path, duration: f64, progress: &dyn Fn(f32), cancel: &AtomicBool) -> Result<(), String> {
    let mut c = crate::media::command("ffmpeg");
    c.args(["-hide_banner", "-v", "error", "-nostdin", "-y", "-progress", "pipe:1", "-nostats"]);
    for (flag, p) in inputs { c.arg(flag).arg(p); }
    c.args(args).arg(out).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().map_err(|e| format!("ffmpeg 를 실행하지 못했습니다: {e}"))?;
    let mut err = child.stderr.take().unwrap();
    let eh = std::thread::spawn(move || { let mut s = String::new(); let _ = err.read_to_string(&mut s); s });
    for line in BufReader::new(child.stdout.take().unwrap()).lines().map_while(Result::ok) {
        if cancel.load(Ordering::Relaxed) { let _ = child.kill(); break; }
        if let Some(us) = line.strip_prefix("out_time_ms=").and_then(|v| v.trim().parse::<f64>().ok()) { progress((us / 1e6 / duration).clamp(0.0, 1.0) as f32); }
    }
    let st = child.wait().map_err(|e| e.to_string())?;
    let err = eh.join().unwrap_or_default();
    if cancel.load(Ordering::Relaxed) { return Err(CANCELLED.into()); }
    if !st.success() { return Err(format!("목소리 보정에 실패했습니다. {}", tail(&err))); }
    Ok(())
}

fn tail(s: &str) -> String {
    let l: Vec<&str> = s.lines().filter(|l| !l.trim().is_empty()).collect();
    l[l.len().saturating_sub(2)..].join(" / ").chars().take(300).collect()
}

/// 소리를 읽기만 하는 재기용 ffmpeg 의 stderr
fn measure_run(input: &Path, filter: &str, cancel: &AtomicBool) -> Result<String, String> {
    let mut child = crate::media::command("ffmpeg").args(["-hide_banner", "-nostdin", "-nostats", "-i"]).arg(input).args(["-vn", "-af", filter, "-f", "null", "-"])
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let mut err = child.stderr.take().unwrap();
    let eh = std::thread::spawn(move || { let mut s = vec![]; let _ = err.read_to_end(&mut s); String::from_utf8_lossy(&s).to_string() });
    let st = loop {
        if cancel.load(Ordering::Relaxed) { let _ = child.kill(); let _ = child.wait(); return Err(CANCELLED.into()); }
        match child.try_wait().map_err(|e| e.to_string())? { Some(s) => break s, None => std::thread::sleep(std::time::Duration::from_millis(50)) }
    };
    let s = eh.join().unwrap_or_default();
    if !st.success() { return Err(format!("소리 크기를 재지 못했습니다. {}", tail(&s))); }
    Ok(s)
}

/// 전체 음량 (EBU R128 통합, LUFS)
pub fn integrated_lufs(input: &Path, cancel: &AtomicBool) -> Result<f64, String> {
    let s = measure_run(input, "ebur128=framelog=quiet", cancel)?;
    let at = s.rfind("Integrated loudness:").ok_or("음량을 재지 못했습니다")?;
    s[at..].lines().find_map(|l| l.trim().strip_prefix("I:")).and_then(|v| v.trim().trim_end_matches("LUFS").trim().parse().ok()).ok_or_else(|| "음량을 재지 못했습니다".into())
}

/// (바탕 크기, 말 크기) dB: 0.05초 조각을 크기순으로 놓고 아래 10% 자리와 90% 자리
fn levels(input: &Path, cancel: &AtomicBool) -> Result<(f64, f64), String> {
    let mut child = crate::media::command("ffmpeg").args(["-hide_banner", "-v", "error", "-nostdin", "-i"]).arg(input).args(["-vn", "-ac", "1", "-ar", "16000", "-f", "f32le", "-"])
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    let mut out = child.stdout.take().unwrap();
    let mut buf = [0u8; 800 * 4];
    let mut v: Vec<f32> = vec![];
    while out.read_exact(&mut buf).is_ok() {
        if cancel.load(Ordering::Relaxed) { let _ = child.kill(); let _ = child.wait(); return Err(CANCELLED.into()); }
        let p: f32 = buf.chunks_exact(4).map(|b| { let x = f32::from_le_bytes([b[0], b[1], b[2], b[3]]); x * x }).sum::<f32>() / 800.0;
        // 완전한 무음(편집으로 지운 곳)은 빼고
        if p > 1e-10 { v.push(10.0 * p.log10()); }
    }
    let _ = child.wait();
    if v.is_empty() { return Ok((-60.0, -20.0)); }
    v.sort_by(f32::total_cmp);
    let at = |q: usize| v[(v.len() - 1) * q / 100] as f64;
    Ok((at(10), at(90)))
}

/// loudnorm 첫 번째 재기: [I, TP, LRA, thresh, offset]. 무음이라 값이 없으면 None
fn loudnorm_stats(input: &Path, cancel: &AtomicBool) -> Result<Option<[f64; 5]>, String> {
    let s = measure_run(input, &format!("loudnorm=I={TARGET_LUFS}:TP=-1.5:LRA=11:print_format=json"), cancel)?;
    let (a, b) = (s.rfind('{').ok_or("음량을 재지 못했습니다")?, s.rfind('}').ok_or("음량을 재지 못했습니다")?);
    let j: Value = serde_json::from_str(&s[a..=b]).map_err(|e| e.to_string())?;
    let n = |k: &str| j[k].as_str().and_then(|x| x.parse::<f64>().ok()).filter(|x| x.is_finite());
    Ok(match (n("input_i"), n("input_tp"), n("input_lra"), n("input_thresh"), n("target_offset")) {
        (Some(i), Some(tp), Some(lra), Some(th), Some(off)) if i > -70.0 => Some([i.clamp(-99.0, 0.0), tp.clamp(-99.0, 99.0), lra.clamp(0.0, 99.0), th.clamp(-99.0, 0.0), off.clamp(-99.0, 99.0)]),
        _ => None,
    })
}
