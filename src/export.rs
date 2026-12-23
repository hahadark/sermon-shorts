//! 내보내기 (기존 src/renderer/exporter.js + src/main/render.js).
//! 제목·꼬리말·자막 줄마다 투명 PNG 를 그리고, ffmpeg 한 번으로 구간 잇기·자르기·겹치기를 해서 1080×1920 MP4 + SRT 를 만든다.
use crate::edl::{self, Line, Segment};
use crate::model::Word;
use crate::template::{self, Params};
use crate::textfx;
use crate::theme::{self, nn, num, s};
use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug)]
pub struct Crop { pub scale: f64, pub x: f64, pub y: f64 }
impl Default for Crop { fn default() -> Self { Crop { scale: 1.0, x: 0.5, y: 0.5 } } }
impl Crop {
    pub fn from_value(v: &Value) -> Crop {
        Crop { scale: num(&v["scale"]).filter(|x| *x > 0.0).unwrap_or(1.0), x: num(&v["x"]).unwrap_or(0.5), y: num(&v["y"]).unwrap_or(0.5) }
    }
}

#[derive(Clone)]
pub struct Meta { pub title: String, pub verse: String, pub speaker: String, pub church: String }

impl Meta {
    /// 프로젝트 meta + 앱 설정(교회 이름·기본 설교자)
    pub fn of(project_meta: &Value, settings: &Value) -> Meta {
        let speaker = project_meta["speaker"].as_str().filter(|x| !x.is_empty()).map(String::from)
            .or_else(|| settings["defaultSpeaker"].as_str().filter(|x| !x.is_empty()).map(String::from))
            .or_else(|| settings["speakers"][0].as_str().map(String::from)).unwrap_or_default();
        let church = settings["template"]["churchName"].as_str().filter(|x| !x.is_empty()).or(settings["churchName"].as_str()).unwrap_or("").to_string();
        Meta { title: s(&project_meta["title"], "").into(), verse: s(&project_meta["verse"], "").into(), speaker, church }
    }
}

pub struct Request {
    pub source: PathBuf,
    pub out: PathBuf,
    pub words: Vec<Word>,
    pub segs: Vec<Segment>,
    pub lines: Vec<Line>,
    pub theme: Value,
    pub crop: Crop,
    pub fade_ms: f64,
    pub meta: Meta,
    /// 하드웨어 인코더 먼저 (실패하면 libx264)
    pub encoder: Encoder,
    /// 목소리 크기 맞춤 (프로젝트 voice 와 같은 모양, 없으면 그대로)
    pub voice: Option<Value>,
    /// 배경음악 (프로젝트 bgm 과 같은 모양, 없으면 없음)
    pub bgm: Option<Value>,
    /// run() 이 채운다: 받아 둔 음악 파일과 배치 (렌더러가 아무 파일이나 넣지 못하게 id 로만 받는다)
    pub bgm_file: Option<PathBuf>,
    pub bgm_plan: Option<crate::bgm::Plan>,
    /// 음성 싱크 오프셋 (초, + 는 소리를 늦춤, 프로젝트 audioOffset). 0 이면 인자가 Electron 과 똑같다.
    /// segs·lines 는 소리 기준 시각이고, 화면을 원본 + 오프셋에서 가져온다 (sync)
    pub audio_offset: f64,
    /// 소리 다듬기 (채널 고르기·목소리 보정). 기본값이면 원본 소리 그대로
    pub sound: Sound,
}

/// 내보낼 때 원본 소리에 할 일
#[derive(Clone, Default)]
pub struct Sound {
    pub channel: crate::audio_ch::Channel,
    /// 목소리 보정 (켜져 있으면 run 이 보정한 wav 를 만들어 file 에 넣는다)
    pub cleanup: crate::cleanup::Cleanup,
    /// 보정한 소리 파일 (원본과 같은 시각, 채널 고르기까지 들어 있음). 있으면 원본 소리 대신 쓴다
    pub file: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Encoder { Nvenc, X264 }

#[derive(Default, Clone)]
pub struct Progress { pub pct: f32, pub stage: String, pub done: Option<Result<Done, String>>, /// [멈추기]를 눌렀으면 true
    pub cancel: bool,
    /// 영상은 다 만들었는데 고른 곳에 옮기지 못했을 때: 만든 영상(임시 폴더)과 SRT 글. 화면에서 [다른 폴더에 저장]으로 다시 옮긴다 (save_pending)
    pub pending: Option<Pending> }

/// 다 만든 뒤 옮기지 못한 영상
#[derive(Clone, Debug)]
pub struct Pending { pub mp4: PathBuf, pub temp_dir: PathBuf, pub srt: String, pub duration: f64, pub secs: f64 }

/// 다 만든 영상(옮기지 못한 것)을 사용자가 새로 고른 곳에 저장한다. 성공하면 임시 폴더를 지운다
pub fn save_pending(p: &Pending, out: &Path) -> Result<Done, String> {
    crate::savefile::place(&p.mp4, out)?;
    let srt = srt_path_of(out);
    let r = crate::savefile::write(&srt, p.srt.as_bytes()).map_err(|e| format!("영상은 저장했지만 SRT 는 저장하지 못했습니다. {e}"));
    let _ = std::fs::remove_dir_all(&p.temp_dir);
    r?;
    Ok(Done { out: out.to_path_buf(), srt, duration: p.duration, secs: p.secs })
}
/// 옮기지 못한 영상을 버린다 (임시 폴더 지우기)
pub fn drop_pending(p: &Pending) { let _ = std::fs::remove_dir_all(&p.temp_dir); }
/// 멈췄을 때의 오류 글 (화면에서 오류 창 대신 알림만)
pub const CANCELLED: &str = "내보내기를 멈췄습니다.";
#[derive(Clone, Debug)]
pub struct Done { pub out: PathBuf, pub srt: PathBuf, pub duration: f64, pub secs: f64 }

pub fn srt_path_of(out: &Path) -> PathBuf {
    let s = out.to_string_lossy();
    let base = if s.to_lowercase().ends_with(".mp4") { &s[..s.len() - 4] } else { &s[..] };
    PathBuf::from(format!("{base}.srt"))
}

/// 파일 이름에 못 쓰는 글자를 뺀 기본 이름
pub fn default_name(title: &str) -> String {
    let re = regex::Regex::new(r"\s+/\s+").unwrap();
    let t: String = re.replace_all(title, " ").chars().filter(|c| !"\\/:*?\"<>|".contains(*c)).collect();
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("{}.mp4", if t.is_empty() { "쇼츠" } else { &t })
}

fn blur_background_filter(b: &Value) -> String {
    let amount = num(&b["amount"]).map(|x| x.max(0.0)).unwrap_or(30.0);
    let dim = num(&b["dim"]).map(|x| x.clamp(0.0, 0.95)).unwrap_or(0.55);
    let r = (((amount / 4.0 / std::f64::consts::SQRT_2 * 12f64.sqrt() - 1.0) / 2.0).round()).clamp(1.0, 60.0) as i64;
    let mut f = format!("scale=270:480:force_original_aspect_ratio=increase,crop=270:480,boxblur=luma_radius={r}:luma_power=2:chroma_radius={}:chroma_power=2,scale=1080:1920", r.min(60));
    if dim > 0.0 { let k = format!("{:.3}", 1.0 - dim); f += &format!(",format=gbrp,colorchannelmixer=rr={k}:gg={k}:bb={k}"); }
    f
}

/// JS toFixed (반올림, 0.5 는 위로)
fn fx(x: f64, d: usize) -> String { format!("{:.*}", d, x) }

/// 자막 그림 한 장: 이름과 출력 시각
#[derive(Clone, Debug)]
pub struct LineImage { pub name: String, pub start: f64, pub end: f64 }

/// render.js buildExportArgs 와 같은 ffmpeg 인자. lines_images[i] 가 비어 있으면 line_{i}.png 한 장
/// 원본 영상의 프레임 자리 (고정 프레임률일 때): 내보내기에서 구간을 프레임 경계로 자른다 (frame_align)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameGrid { pub fps: f64, /// 영상 흐름 시작 시각 (프레임 k 는 t0 + k/fps)
    pub t0: f64 }
impl FrameGrid {
    /// 원본 시각 → 가장 가까운 프레임 경계 번호
    pub fn index(&self, t: f64) -> i64 { ((t - self.t0) * self.fps).round() as i64 }
    pub fn time(&self, k: i64) -> f64 { self.t0 + k as f64 / self.fps }
    /// 구간 [start, end] 안쪽의 프레임 경계 (시작은 올림, 끝은 내림): 맞춘 구간이 편집한 경계 밖으로 나가지 않는다.
    /// 이미 프레임 경계인 값은 그대로 (두 번 맞춰도 같다). 한 프레임보다 짧으면 한 프레임
    pub fn inner(&self, start: f64, end: f64) -> (i64, i64) {
        const TOL: f64 = 1e-4;
        let k0 = (((start - self.t0) * self.fps) - TOL).ceil().max(0.0) as i64;
        let k1 = ((((end - self.t0) * self.fps) + TOL).floor() as i64).max(k0 + 1);
        (k0, k1)
    }
    /// 소리 구간 [start, end] 에 맞출 화면 프레임 번호 (d: 음성 싱크 초). d 가 있으면 번호가 0 보다 작을 수 있다 (첫 장면 붙들기)
    pub fn frames_of(&self, start: f64, end: f64, d: f64) -> (i64, i64) {
        if d == 0.0 { return self.inner(start, end); }
        const TOL: f64 = 1e-4;
        // 소리 시각이 0 보다 앞으로 가지 않게
        let k0 = (((start.max(0.0) + d - self.t0) * self.fps) - TOL).ceil() as i64;
        let k1 = ((((end + d - self.t0) * self.fps) + TOL).floor() as i64).max(k0 + 1);
        (k0, k1)
    }
}
/// 원본 영상의 프레임 자리 (고정 프레임률일 때만). 미리보기(App::recompute)와 내보내기(run)가 같은 것을 쓴다
pub fn grid_of(p: &crate::media::Probe) -> Option<FrameGrid> {
    (p.has_video && p.cfr && p.fps > 1.0 && p.fps < 241.0).then(|| FrameGrid { fps: p.fps, t0: p.video_start })
}

/// 내보낼 구간을 원본 프레임 경계에 맞추고 자막 줄 시각도 그 구간으로 옮긴다.
/// 왜: 영상 조각은 프레임 단위로 잘려 소리 조각보다 조금 길어질 수 있고, concat 필터가 그만큼 소리 사이에 무음을 넣어
/// 컷마다 소리가 밀렸다 (261129 설교 57컷: 25초에서 0.04초, 끝에서 0.18초 늦음 → 편집한 곳보다 소리가 더 뒤까지 나옴).
/// 경계를 프레임에 맞추면 영상·소리 조각 길이가 같아진다. 경계는 구간 안쪽으로만 (한 프레임 안에서) 움직인다:
/// 가장 가까운 프레임으로 맞추면 반 프레임까지 편집한 경계 밖(지운 말 소리)으로 나갔다.
/// 미리보기도 이 구간을 쓴다 (App::recompute). 이미 맞춘 구간을 다시 맞춰도 그대로다
pub fn frame_align(segs: &[edl::Segment], lines: &[edl::Line], g: FrameGrid) -> (Vec<edl::Segment>, Vec<edl::Line>) { frame_align_offset(segs, lines, g, 0.0) }

/// 음성 싱크(d 초)가 있을 때: segs 는 소리 시각이고 화면은 +d 자리라, 화면 시각(+d)이 프레임 경계가 되게 맞춘다
pub fn frame_align_offset(segs: &[edl::Segment], lines: &[edl::Line], g: FrameGrid, d: f64) -> (Vec<edl::Segment>, Vec<edl::Line>) {
    let mut out: Vec<edl::Segment> = segs.iter().map(|sg| {
        let (k0, k1) = g.frames_of(sg.start, sg.end, d);
        edl::Segment { start: (g.time(k0) - d).max(0.0), end: g.time(k1) - d, ..sg.clone() }
    }).collect();
    out.retain(|sg| sg.end > sg.start);
    // 줄 시각: 예전 출력 시각 → (구간, 원본 시각) → 새 출력 시각
    let (mut o1, mut o2) = (vec![], vec![]);
    let (mut a, mut b) = (0.0, 0.0);
    for (x, y) in segs.iter().zip(&out) { o1.push(a); o2.push(b); a += x.end - x.start; b += y.end - y.start; }
    let total2 = b;
    let map = |t: f64, end: bool| -> f64 {
        // 구간 경계에 걸친 시각은 끝이면 앞 구간, 시작이면 뒤 구간으로
        let i = (0..segs.len()).rev().find(|&i| if end { o1[i] < t - 1e-9 } else { o1[i] <= t + 1e-9 }).unwrap_or(0);
        let src = segs[i].start + (t - o1[i]);
        (o2[i] + (src - out[i].start).clamp(0.0, out[i].end - out[i].start)).clamp(0.0, total2)
    };
    let lines = if out.len() == segs.len() {
        lines.iter().map(|l| edl::Line { out_start: map(l.out_start, false), out_end: map(l.out_end, true), ..l.clone() }).collect()
    } else { lines.to_vec() };
    (out, lines)
}

pub fn build_args(r: &Request, temp: &Path, line_images: &[Vec<LineImage>], encoder: Encoder) -> Result<(Vec<String>, String), String> {
    build_args_grid(r, temp, line_images, encoder, None)
}

/// grid 가 있으면 (구간은 frame_align 으로 맞춘 것) 영상은 프레임 번호로, 소리는 같은 길이로 정확히 자른다
pub fn build_args_grid(r: &Request, temp: &Path, line_images: &[Vec<LineImage>], encoder: Encoder, grid: Option<FrameGrid>) -> Result<(Vec<String>, String), String> {
    let segs = &r.segs;
    if segs.is_empty() { return Err("남은 영상 구간이 없습니다.".into()); }
    if segs.iter().any(|s| !s.start.is_finite() || !s.end.is_finite() || s.start < 0.0 || s.end <= s.start) { return Err("영상 구간 시각이 올바르지 않습니다.".into()); }
    let t = &r.theme;
    let v = &t["video"];
    let (vx, vy, vw, vh) = (num(&v["x"]).unwrap_or(0.0), num(&v["y"]).unwrap_or(0.0), num(&v["width"]).unwrap_or(0.0), num(&v["height"]).unwrap_or(0.0));
    if !(vw > 0.0 && vh > 0.0) { return Err("테마 영상 영역이 올바르지 않습니다.".into()); }
    let fade_ms = if r.fade_ms.is_finite() { r.fade_ms.max(0.0) } else { 10.0 };
    let start_t = (segs.iter().map(|s| s.start).fold(f64::MAX, f64::min) - 1.0).max(0.0);
    let end_t = segs.iter().map(|s| s.end).fold(f64::MIN, f64::max) + 1.0;
    let ms = |x: f64| (x * 1000.0).round() as i64;
    let entry = |file: &str, a: f64, b: f64| format!("file '{file}'\nduration {}\n", fx((ms(b) - ms(a)) as f64 / 1000.0, 3));
    let mut concat = String::new();
    let mut last = 0.0;
    for (i, l) in r.lines.iter().enumerate() {
        if l.out_start > last { concat += &entry("empty.png", last, l.out_start); }
        let imgs: Vec<&LineImage> = line_images.get(i).map(|v| v.iter().filter(|im| im.end > im.start).collect()).unwrap_or_default();
        if !imgs.is_empty() {
            let mut at = l.out_start;
            for (j, im) in imgs.iter().enumerate() { let end = if j == imgs.len() - 1 { l.out_end } else { at.max(l.out_end.min(im.end)) }; concat += &entry(&im.name, at, end); at = end; }
        } else {
            concat += &entry(&format!("line_{i}.png"), l.out_start, l.out_end);
        }
        last = l.out_end;
    }
    // 자막이 하나도 없으면(출력 자막을 모두 비움) 영상 길이만큼 빈 그림을 먼저 둔다: 목록이 아래 한 줄뿐이면 ffmpeg 가 끝나지 않았다
    if r.lines.is_empty() { concat += &entry("empty.png", 0.0, edl::segments_duration(segs)); }
    concat += "file 'empty.png'\nduration 9999\n";
    std::fs::write(temp.join("lines.txt"), concat).map_err(|e| e.to_string())?;

    let loop_t = fx(end_t - start_t, 3);
    let p = |n: &str| temp.join(n).to_string_lossy().to_string();
    let d = crate::sync::clamp(r.audio_offset);
    let (v_start, v_end) = ((start_t + d).max(0.0), (end_t + d).max((start_t + d).max(0.0) + 1.0));
    let mut args: Vec<String> = vec!["-y".into(), "-ss".into(), fx(v_start, 3), "-to".into(), fx(v_end, 3), "-i".into(), r.source.to_string_lossy().into()];
    for n in ["top.png", "footer.png"] { args.extend(["-loop".into(), "1".into(), "-t".into(), loop_t.clone(), "-i".into(), p(n)]); }
    args.extend(["-f".into(), "concat".into(), "-safe".into(), "0".into(), "-i".into(), p("lines.txt")]);
    let layers = theme::export_layers(t);
    let mut next = 4;
    let mut add_image = |args: &mut Vec<String>, name: &str| { args.extend(["-loop".into(), "1".into(), "-t".into(), loop_t.clone(), "-i".into(), p(name)]); next += 1; next - 1 };
    let bg_in = if layers.bg_image { add_image(&mut args, "bg.png") } else { -1 };
    let under_in = if layers.under { add_image(&mut args, "under.png") } else { -1 };
    let mask_in = if layers.mask { add_image(&mut args, "mask.png") } else { -1 };
    // 음성 싱크: 영상 입력(0번)은 화면 자리(+d)에서 열고, 소리는 같은 원본을 한 번 더 열어 제자리에서 가져온다.
    // 보정한 소리 파일이 있으면 그 파일에서
    let audio_in = if d != 0.0 || r.sound.file.is_some() {
        let a = r.sound.file.as_deref().unwrap_or(&r.source);
        args.extend(["-ss".into(), fx(start_t, 3), "-to".into(), fx(end_t, 3), "-i".into(), a.to_string_lossy().into()]);
        next += 1; next - 1
    } else { 0 };

    let mut fg = String::new();
    // 입력의 -ss 와 같은 ms 반올림 값
    let ss: f64 = fx(start_t, 3).parse().unwrap_or(start_t);
    let vss: f64 = fx(v_start, 3).parse().unwrap_or(v_start);
    for (i, seg) in segs.iter().enumerate() {
        let (s0, e0) = (fx((seg.start - start_t).max(0.0), 3), fx((seg.end - start_t).max(0.0), 3));
        let fade = (fade_ms / 1000.0).min((seg.end - seg.start) / 2.0);
        let f = fx(fade, 3);
        let fo = fx(seg.end - seg.start - fade, 3);
        let fades = format!("afade=t=in:d={f},afade=t=out:st={fo}:d={f}");
        match grid {
            // 프레임 번호로: -ss 뒤 첫 프레임(ss 이상인 첫 프레임)이 0번. 소리는 같은 프레임 시각을 µs 단위로 (조각 길이가 영상과 같다)
            Some(g) => {
                let first = ((vss - g.t0) * g.fps - 1e-6).ceil() as i64;
                let (k0, k1) = g.frames_of(seg.start, seg.end, d);
                if d == 0.0 {
                    let (a, b) = ((g.time(k0) - ss).max(0.0), g.time(k1) - ss);
                    fg += &format!("[0:v]trim=start_frame={}:end_frame={},setpts=PTS-STARTPTS[v{i}]; ", (k0 - first).max(0), (k1 - first).max(1));
                    // 보정한 파일은 끝이 몇 샘플 짧을 수 있어 길이를 채운다
                    let pad = if audio_in != 0 { format!("apad,atrim=end={},", fx(b - a, 6)) } else { String::new() };
                    fg += &format!("[{audio_in}:a]atrim=start={}:end={},asetpts=PTS-STARTPTS,{pad}{fades}[a{i}]; ", fx(a, 6), fx(b, 6));
                } else {
                    let n = (k1 - k0).max(1);
                    // 원본에 없는 앞쪽 장면 수 (첫 장면을 붙든다), 끝이 모자라면 마지막 장면을 붙든다
                    let pad = (first - k0).clamp(0, n);
                    let head = if pad > 0 { format!("tpad=start={pad}:start_mode=clone,") } else { String::new() };
                    fg += &format!("[0:v]trim=start_frame={}:end_frame={},setpts=PTS-STARTPTS,{head}tpad=stop={n}:stop_mode=clone,trim=end_frame={n},setpts=PTS-STARTPTS[v{i}]; ", (k0 - first).max(0), (k1 - first).max(1));
                    let a = (g.time(k0) - d - ss).max(0.0);
                    fg += &format!("[{audio_in}:a]atrim=start={}:end={},asetpts=PTS-STARTPTS,apad,atrim=end={},{fades}[a{i}]; ", fx(a, 6), fx(a + n as f64 / g.fps, 6), fx(n as f64 / g.fps, 6));
                }
            }
            None => {
                if d == 0.0 {
                    fg += &format!("[0:v]trim=start={s0}:end={e0},setpts=PTS-STARTPTS[v{i}]; ");
                } else {
                    let w = crate::sync::video_window(seg.start, seg.end, d);
                    let len = fx(seg.end - seg.start, 3);
                    let head = if w.lead >= 0.0005 { format!("tpad=start_duration={}:start_mode=clone,", fx(w.lead, 3)) } else { String::new() };
                    fg += &format!("[0:v]trim=start={}:end={},setpts=PTS-STARTPTS,{head}tpad=stop_duration={len}:stop_mode=clone,trim=end={len},setpts=PTS-STARTPTS[v{i}]; ", fx((w.src_start - vss).max(0.0), 3), fx((w.src_end - vss).max(0.001), 3));
                }
                fg += &format!("[{audio_in}:a]atrim=start={s0}:end={e0},asetpts=PTS-STARTPTS,{fades}[a{i}]; ");
            }
        }
    }
    let ins: String = (0..segs.len()).map(|i| format!("[v{i}][a{i}]")).collect();
    fg += &format!("{ins}concat=n={}:v=1:a=1[vcat][acat]; ", segs.len());
    let aspect = vw / vh;
    let a4 = format!("{:.4}", aspect);
    let base_w = format!("min(in_w,in_h*{a4})");
    let crop_w = format!("({base_w}/{})", js_num(r.crop.scale));
    let crop_h = format!("({crop_w}/{a4})");
    let crop_x = format!("(in_w*{}-{crop_w}/2)", js_num(r.crop.x));
    let crop_y = format!("(in_h*{}-{crop_h}/2)", js_num(r.crop.y));
    let mut vsrc = "[vcat]";
    if layers.blur { fg += "[vcat]split=2[vmain][vbgsrc]; "; vsrc = "[vmain]"; }
    let contain = v["fit"].as_str() == Some("contain");
    if contain {
        // 맞추기(contain): 미리보기(template::placement)와 같은 계산. 원본을 상자 안에 들어가게 줄인 뒤 확대하고,
        // 상자보다 크면 위치(x·y)대로 잘라 내고, 작으면 가운데 두고 남는 곳은 비워 둔다(아래 배경이 보임)
        let (w, h, z) = (js_num(vw), js_num(vh), js_num(r.crop.scale.max(1.0)));
        let sc = format!("min({w}/iw,{h}/ih)*{z}");
        fg += &format!("{vsrc}scale=w='round(iw*{sc})':h='round(ih*{sc})',crop=w='min(iw,{w})':h='min(ih,{h})':x='clip(iw*{}-{w}/2,0,iw-ow)':y='clip(ih*{}-{h}/2,0,ih-oh)',format=rgba,pad={w}:{h}:x='(ow-iw)/2':y='(oh-ih)/2':color=black@0[vcrop]; ", js_num(r.crop.x.clamp(0.0, 1.0)), js_num(r.crop.y.clamp(0.0, 1.0)));
    } else {
        fg += &format!("{vsrc}crop=w='{crop_w}':h='{crop_h}':x='{crop_x}':y='{crop_y}',scale={}:{}[vcrop]; ", js_num(vw), js_num(vh));
    }
    let mut vlabel = "[vcrop]";
    if mask_in >= 0 {
        if contain {
            // 빈 곳(투명)은 그대로 두고 모서리만 둥글게: 투명도 × 모서리 그림
            fg += &format!("[vcrop]split=2[vrgba][vpa]; [vpa]alphaextract[valpha]; [{mask_in}:v]scale={}:{},format=gray[vmask0]; [valpha][vmask0]blend=all_mode=multiply[vmask]; [vrgba][vmask]alphamerge[vround]; ", js_num(vw), js_num(vh));
        } else {
            fg += &format!("[vcrop]format=rgba[vrgba]; [{mask_in}:v]scale={}:{},format=gray[vmask]; [vrgba][vmask]alphamerge[vround]; ", js_num(vw), js_num(vh));
        }
        vlabel = "[vround]";
    }
    if layers.blur { fg += &format!("[vbgsrc]{}[base]; ", blur_background_filter(&t["canvas"]["blur"])); }
    else if bg_in >= 0 { fg += &format!("[{bg_in}:v]format=rgba[base]; "); }
    else { fg += &format!("color=c={}:s=1080x1920:d=1[base]; ", s(&t["canvas"]["background"], "#000000").replace('#', "0x")); }
    let mut base_label = "[base]".to_string();
    if under_in >= 0 { fg += &format!("[base][{under_in}:v]overlay=x=0:y=0[baseu]; "); base_label = "[baseu]".into(); }
    fg += &format!("{base_label}{vlabel}overlay=x={}:y={}[basev]; ", js_num(vx), js_num(vy));
    let fade_in = nn(&t["fadeInSec"], 1.0);
    let footer_filter = if fade_in > 0.0 { format!("format=rgba,fade=t=in:st=0:d={}:alpha=1", js_num(fade_in)) } else { "format=rgba".into() };
    fg += &format!("[basev][1:v]overlay=x=0:y=0:shortest=1[ovl1]; [2:v]{footer_filter}[footer]; [ovl1][footer]overlay=x=0:y=0:shortest=1[ovl2]; ");
    fg += "[ovl2][3:v]overlay=x=0:y=0:shortest=1,format=yuv420p[vout]";
    // 채널 고르기 → 목소리 크기: (작은 말소리 고르게) → 키우기 → 리미터. 배경음악은 그 뒤에 얹는다
    let mut speech = "[acat]".to_string();
    if let Some(c) = r.sound.channel.filter().filter(|_| r.sound.file.is_none()) { fg += &format!("; [acat]{c}[ach]"); speech = "[ach]".into(); }
    if let Some(v) = &r.voice {
        let vf = crate::voice::ffmpeg_filter(&crate::voice::normalize(v), &speech, "[avox]");
        if !vf.is_empty() { fg += &format!("; {vf}"); speech = "[avox]".into(); }
    }
    let mut audio_out = speech.clone();
    // 배경음악: 고른 구간을 자르고 페이드·크기·시작 시각(맞춤)을 적용해 말소리 위에 얹는다
    if let (Some(f), Some(pl)) = (&r.bgm_file, &r.bgm_plan) {
        if pl.length > 0.0 {
            let bgm_in = next;
            args.extend(["-i".into(), f.to_string_lossy().into()]);
            fg += &format!("; {}", crate::bgm::ffmpeg_filter(pl, bgm_in as usize, &speech));
            audio_out = "[aout]".into();
        }
    }
    args.extend(["-filter_complex".into(), fg.clone(), "-map".into(), "[vout]".into(), "-map".into(), audio_out]);
    args.extend(["-t".into(), fx(edl::segments_duration(segs), 6)]);
    let enc: &[&str] = match encoder { Encoder::Nvenc => &["-c:v", "h264_nvenc", "-preset", "p5", "-rc", "vbr", "-cq", "19", "-b:v", "0"], Encoder::X264 => &["-c:v", "libx264", "-preset", "medium", "-crf", "18"] };
    args.extend(enc.iter().map(|x| x.to_string()));
    args.extend(["-c:a", "aac", "-b:a", "192k", "-ar", "48000", "-r", "30", "-movflags", "+faststart", "-progress", "pipe:1"].iter().map(|x| x.to_string()));
    args.push(r.out.to_string_lossy().into());
    Ok((args, fg))
}

/// JS 숫자 → 문자열 (정수는 소수점 없이)
fn js_num(x: f64) -> String { if x.fract() == 0.0 && x.abs() < 1e15 { format!("{}", x as i64) } else { format!("{}", x) } }

/// 그림 파일들 (exporter.js 와 같은 이름) → 줄마다 가라오케 그림 목록
pub fn render_images(r: &Request, temp: &Path, prog: &(dyn Fn(f32) + Sync)) -> Result<Vec<Vec<LineImage>>, String> {
    let t = &r.theme;
    let logo = template::theme_logo(t);
    let base = |sub: String, groups: Option<Vec<String>>, k: Option<i64>| Params { title: r.meta.title.clone(), verse: r.meta.verse.clone(), speaker: r.meta.speaker.clone(), church_name: r.meta.church.clone(), subtitle_text: sub, subtitle_groups: groups, karaoke_index: k, theme: t, logo: logo.clone() };
    let save = |name: &str, layers: &[&str], p: &Params| -> Result<(), String> {
        let mut pm = tiny_skia::Pixmap::new(template::W, template::H).unwrap();
        if !layers.is_empty() { template::draw_template(&mut pm, layers, p); }
        pm.save_png(temp.join(name)).map_err(|e| format!("{name}: {e}"))
    };
    let layers = theme::export_layers(t);
    let p0 = base(String::new(), None, None);
    if layers.bg_image { save("bg.png", &["background"], &p0)?; }
    if layers.under { save("under.png", &["under"], &p0)?; }
    if layers.mask { if let Some(m) = template::video_mask(&t["video"]) { m.save_png(temp.join("mask.png")).map_err(|e| e.to_string())?; } }
    save("top.png", &["top"], &p0)?;
    save("footer.png", &["footer"], &p0)?;
    save("empty.png", &[], &p0)?;
    // 줄 그림: 여러 스레드로 나눠 그린다
    let karaoke = template::uses_karaoke(t);
    let jobs: Vec<(usize, Option<textfx::Karaoke>)> = r.lines.iter().enumerate().map(|(i, l)| (i, if karaoke { Some(textfx::karaoke_of(l, &r.words, &r.segs)) } else { None })).collect();
    let out: Mutex<Vec<Vec<LineImage>>> = Mutex::new(vec![vec![]; r.lines.len()]);
    let err: Mutex<Option<String>> = Mutex::new(None);
    let done = std::sync::atomic::AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 8);
    let total = jobs.len().max(1);
    std::thread::scope(|sc| {
        for k in 0..threads {
            let (jobs, out, err, done, save, base) = (&jobs, &out, &err, &done, &save, &base);
            sc.spawn(move || {
                for (i, kar) in jobs.iter().skip(k).step_by(threads) {
                    let text = r.lines[*i].text.clone();
                    let res: Result<Vec<LineImage>, String> = (|| {
                        match kar {
                            Some(kk) if !kk.frames.is_empty() => {
                                let mut v = vec![];
                                for (j, f) in kk.frames.iter().enumerate() {
                                    let name = format!("line_{i}_{j}.png");
                                    save(&name, &["subtitle"], &base(text.clone(), Some(kk.groups.clone()), Some(f.index as i64)))?;
                                    v.push(LineImage { name, start: f.start, end: f.end });
                                }
                                Ok(v)
                            }
                            _ => { save(&format!("line_{i}.png"), &["subtitle"], &base(text.clone(), None, None))?; Ok(vec![]) }
                        }
                    })();
                    match res { Ok(v) => out.lock().unwrap()[*i] = v, Err(e) => { *err.lock().unwrap() = Some(e); return; } }
                    let n = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                    prog(n as f32 / total as f32);
                }
            });
        }
    });
    if let Some(e) = err.into_inner().unwrap() { return Err(e); }
    Ok(out.into_inner().unwrap())
}

fn friendly_error(raw: &str) -> String {
    if raw.contains("Error opening output") { return "저장할 폴더를 찾을 수 없습니다. 폴더가 있는지 확인하고 다시 내보내 주세요.".into(); }
    let l = raw.to_lowercase();
    if l.contains("permission denied") || l.contains("access is denied") { return "이 위치에 저장할 수 없습니다. 같은 이름의 영상이 다른 프로그램(재생기 등)에서 열려 있거나 쓰기 권한이 없습니다. 닫거나 다른 이름·폴더로 저장해 주세요.".into(); }
    if l.contains("no space left") { return "저장 공간이 부족합니다.".into(); }
    let tail: Vec<&str> = raw.lines().filter(|l| !l.trim().is_empty()).collect();
    let tail = tail[tail.len().saturating_sub(4)..].join(" / ");
    let tail: String = { let c: Vec<char> = tail.chars().collect(); c[c.len().saturating_sub(400)..].iter().collect() };
    format!("영상 만들기에 실패했습니다. {tail}")
}

fn run_ffmpeg(args: &[String], total: f64, prog: &dyn Fn(f32), progress: &Arc<Mutex<Progress>>) -> Result<(), String> {
    let mut cmd = crate::media::command("ffmpeg");
    cmd.args(args).stdout(Stdio::piped()).stderr(Stdio::piped()).stdin(Stdio::null());
    let mut child = cmd.spawn().map_err(|e| format!("ffmpeg 를 실행하지 못했습니다: {e}"))?;
    let stderr = child.stderr.take().unwrap();
    let err_thread = std::thread::spawn(move || { let mut s = String::new(); let _ = std::io::Read::read_to_string(&mut BufReader::new(stderr), &mut s); s });
    // [멈추기]: ffmpeg 를 끝낸다
    let finished = Arc::new(std::sync::atomic::AtomicBool::new(false));
    { let (f2, p2, pid) = (finished.clone(), progress.clone(), child.id());
      std::thread::spawn(move || { while !f2.load(std::sync::atomic::Ordering::SeqCst) { if p2.lock().map(|p| p.cancel).unwrap_or(false) { kill_pid(pid); break; } std::thread::sleep(std::time::Duration::from_millis(150)); } }); }
    for line in BufReader::new(child.stdout.take().unwrap()).lines().map_while(Result::ok) {
        if let Some(v) = line.strip_prefix("out_time_ms=") { if let Ok(us) = v.trim().parse::<f64>() { prog(((us / 1e6) / total).clamp(0.0, 1.0) as f32); } }
    }
    let status = child.wait().map_err(|e| e.to_string());
    finished.store(true, std::sync::atomic::Ordering::SeqCst);
    let status = status?;
    let err = err_thread.join().unwrap_or_default();
    if progress.lock().map(|p| p.cancel).unwrap_or(false) { return Err(CANCELLED.into()); }
    if status.success() { Ok(()) } else { Err(err) }
}
fn kill_pid(pid: u32) {
    #[cfg(windows)] { use std::os::windows::process::CommandExt; let _ = std::process::Command::new("taskkill").args(["/T", "/F", "/PID", &pid.to_string()]).creation_flags(0x0800_0000).stdout(Stdio::null()).stderr(Stdio::null()).status(); }
    #[cfg(not(windows))] { let _ = std::process::Command::new("kill").args(["-9", &pid.to_string()]).status(); }
}

/// 전체 내보내기 (다른 스레드에서 부른다). progress 에 단계·퍼센트를 쓴다
pub fn run(mut r: Request, progress: Arc<Mutex<Progress>>) -> Result<Done, String> {
    let t0 = std::time::Instant::now();
    let set = |pct: f32, stage: &str| { let mut p = progress.lock().unwrap(); p.pct = pct; p.stage = stage.into(); };
    if r.segs.is_empty() { return Err("남은 영상 구간이 없습니다. 지운 단어를 먼저 되살려 주세요.".into()); }
    // 구간을 원본 프레임 경계에 맞춘다 (고정 프레임률일 때만): 영상·소리 조각 길이를 같게 해 컷마다 소리가 밀리지 않게
    let grid = crate::media::probe(&r.source).ok().as_ref().and_then(grid_of);
    if let Some(g) = grid { let (s2, l2) = frame_align_offset(&r.segs, &r.lines, g, crate::sync::clamp(r.audio_offset)); r.segs = s2; r.lines = l2; }
    // 고른 곳에 쓸 수 있는지 먼저 본다 (몇 분 걸려 만든 뒤에 실패하지 않게): 영상·SRT 자리 모두
    crate::savefile::check(&r.out)?;
    crate::savefile::check(&srt_path_of(&r.out))?;
    // 배경음악은 목록(id)으로만 받는다: 받은 파일 경로는 여기서 정한다
    r.bgm_file = None; r.bgm_plan = None;
    if let Some(b) = r.bgm.clone().filter(|b| b["id"].as_str().is_some_and(|s| !s.is_empty())) {
        let out_dur = edl::segments_duration(&r.segs);
        let track = crate::bgm::track_of(b["id"].as_str().unwrap())?;
        let mut bb = b.clone();
        if track.duration_sec > 0.0 { bb["duration"] = serde_json::json!(track.duration_sec); }
        r.bgm_plan = crate::bgm::plan(&bb, out_dur);
        if r.bgm_plan.is_some() {
            set(0.0, "배경음악 받는 중");
            r.bgm_file = Some(crate::bgm::ensure(&track.id, &|g, n| { if n > 0 { set(0.0, &format!("배경음악 받는 중 {}%", g * 100 / n)); } })?);
        }
    }
    // 목소리 보정: 미리보기에서 만들어 둔 것이 있으면 바로 쓴다
    r.sound.file = None;
    if r.sound.cleanup.is_on() {
        set(0.0, "목소리 보정 중");
        let stop = std::sync::atomic::AtomicBool::new(false);
        let dur = crate::media::probe(&r.source).map(|p| p.duration).map_err(|e| e.to_string())?;
        let file = crate::cleanup::render(&r.source, dur, r.sound.channel, &r.sound.cleanup, &|f, _| {
            if progress.lock().map(|p| p.cancel).unwrap_or(false) { stop.store(true, std::sync::atomic::Ordering::Relaxed); }
            set(0.0, &format!("목소리 보정 중 {:.0}%", f * 100.0));
        }, &stop).map_err(|e| if e == crate::cleanup::CANCELLED { CANCELLED.to_string() } else { e })?;
        r.sound.file = Some(file);
    }
    // 목소리 자동 맞춤: 잰 값이 지금 편집과 다르면 내보내기 전에 다시 잰다
    if let Some(v) = &r.voice {
        let mut n = crate::voice::normalize(v);
        let segs: Vec<(f64, f64)> = r.segs.iter().map(|s| (s.start, s.end)).collect();
        if n.mode == "auto" && !crate::voice::measured_fits(&n, &crate::voice::seg_key(&segs)) {
            set(0.0, "목소리 크기 재는 중");
            let (from, pre) = match &r.sound.file { Some(f) => (f.as_path(), None), None => (r.source.as_path(), r.sound.channel.filter()) };
            n.measured = Some(crate::voice::analyze(from, &segs, &n, pre)?);
        }
        r.voice = Some(n.to_json());
    }
    let temp = std::env::temp_dir().join(format!("sshorts_export_{}_{}", std::process::id(), t0.elapsed().as_nanos() ^ (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0))));
    std::fs::create_dir_all(&temp).map_err(|e| e.to_string())?;
    // ffmpeg 는 임시 폴더에 만들고, 다 되면 앱이 고른 곳으로 옮긴다 (보호 폴더에서 ffmpeg 만 막히는 일이 없게, 실패 이유를 앱이 정확히 알게)
    let dest = std::mem::replace(&mut r.out, temp.join("out.mp4"));
    let mut keep_temp = false;
    let cancelled = || progress.lock().map(|p| p.cancel).unwrap_or(false);
    let result = (|| {
        if cancelled() { return Err(CANCELLED.to_string()); }
        set(0.0, "자막 그림 만드는 중");
        let imgs = render_images(&r, &temp, &|f| set(f * 10.0, "자막 그림 만드는 중"))?;
        if cancelled() { return Err(CANCELLED.to_string()); }
        let total = edl::segments_duration(&r.segs);
        let enc_prog = |f: f32| set(10.0 + f * 90.0, "영상 만드는 중");
        let (args, _) = build_args_grid(&r, &temp, &imgs, r.encoder, grid)?;
        let mut res = run_ffmpeg(&args, total, &enc_prog, &progress);
        if res.is_err() && r.encoder != Encoder::X264 && !cancelled() {
            set(10.0, "영상 만드는 중 (소프트웨어 인코더)");
            let (args, _) = build_args_grid(&r, &temp, &imgs, Encoder::X264, grid)?;
            res = run_ffmpeg(&args, total, &enc_prog, &progress);
        }
        if cancelled() { let _ = std::fs::remove_file(&r.out); return Err(CANCELLED.to_string()); }
        res.map_err(|e| friendly_error(&e))?;
        set(99.5, "저장하는 중");
        let srt_text = edl::to_srt(&r.lines);
        if let Err(e) = crate::savefile::place(&r.out, &dest) {
            if let Ok(mut p) = progress.lock() { p.pending = Some(Pending { mp4: r.out.clone(), temp_dir: temp.clone(), srt: srt_text, duration: total, secs: t0.elapsed().as_secs_f64() }); }
            keep_temp = true;
            return Err(format!("{e}

영상은 다 만들어 두었습니다. [다른 폴더에 저장]을 누르면 다시 만들지 않고 바로 저장합니다."));
        }
        let srt = srt_path_of(&dest);
        crate::savefile::write(&srt, srt_text.as_bytes()).map_err(|e| format!("영상은 {} 에 저장했지만 SRT 는 저장하지 못했습니다. {e}", dest.display()))?;
        set(100.0, "완료");
        Ok(Done { out: dest.clone(), srt, duration: total, secs: t0.elapsed().as_secs_f64() })
    })();
    if std::env::var("SS_KEEP_EXPORT_TEMP").is_ok() { eprintln!("임시 폴더: {}", temp.display()); }
    else if !keep_temp { let _ = std::fs::remove_dir_all(&temp); }
    result
}
