//! [목소리] 탭의 "목소리 보정": 끄기 / 자연스럽게 / 또렷하게 / 강하게, 세부 조정, 보정 전/후 비교.
//! 설정이 바뀌면 뒤에서 보정한 wav 를 새로 만들고(cleanup::render), 다 되면 미리보기가 그 소리를 튼다. 내보내기도 같은 wav 를 쓴다.
use crate::*;
use sermon_shorts::cleanup::{self, Cleanup, Preset};
use sermon_shorts::deepfilter;
use sermon_shorts::player::AudioSrc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// 설정이 이만큼 그대로면 만들기 시작 (밀대를 끄는 동안 계속 만들지 않게)
const SETTLE_MS: u128 = 600;
/// 전/후 비교에서 번갈아 듣는 길이 (초)
const COMPARE_SECS: f64 = 5.0;

pub(crate) struct Job {
    target: PathBuf,
    rx: Receiver<Result<PathBuf, String>>,
    progress: Arc<Mutex<(f32, String)>>,
    cancel: Arc<AtomicBool>,
}
impl Drop for Job { fn drop(&mut self) { self.cancel.store(true, Ordering::Relaxed); } }

/// AI 잡음 제거를 받는 중
pub(crate) struct Download {
    rx: Receiver<Result<(), String>>,
    progress: Arc<Mutex<f32>>,
    cancel: Arc<AtomicBool>,
}
impl Drop for Download { fn drop(&mut self) { self.cancel.store(true, Ordering::Relaxed); } }

/// 같은 구간을 보정 전 → 후 → 전 … 번갈아
#[derive(Clone, Copy, Debug)]
pub(crate) struct Compare { pub from: f64, pub to: f64, pub after: bool, pub turns: u32 }

#[derive(Default)]
pub(crate) struct State {
    pub job: Option<Job>,
    pub download: Option<Download>,
    pub download_err: Option<String>,
    /// 만들지 못한 것: (대상, 이유)
    pub err: Option<(PathBuf, String)>,
    /// 만들 대상이 마지막으로 바뀐 때
    settle: Option<(PathBuf, Instant)>,
    pub details: bool,
    pub compare: Option<Compare>,
    /// 마지막으로 크기를 다시 재게 한 보정 파일
    measured_for: Option<PathBuf>,
    /// 단추 자리 (시험용)
    pub rects: Vec<(&'static str, egui::Rect)>,
    /// 밀대를 끄는 중
    dragging: bool,
}

impl App {
    /// 지금 목소리 보정 설정 (프로젝트 cleanup)
    pub(crate) fn cleanup(&self) -> Cleanup { Cleanup::of(&self.project.rest) }
    /// 지금 설정으로 만들 wav (보정을 껐거나 영상에 소리가 없으면 None)
    fn cleanup_target(&self) -> Option<PathBuf> {
        let c = self.cleanup();
        (c.is_on() && self.player.path.is_some() && self.player.probe.has_audio).then(|| cleanup::output_path(&self.project.source_path, self.channel(), &c))
    }
    /// 다 만들어진 보정 소리
    pub(crate) fn cleaned_file(&self) -> Option<PathBuf> { self.cleanup_target().filter(|p| p.exists()) }
    /// 미리보기가 읽을 소리: 보정한 wav (비교의 '전' 차례와 만드는 중에는 원본 + 고른 채널)
    pub(crate) fn preview_audio_src(&self) -> AudioSrc {
        if self.clean.compare.is_none_or(|c| c.after) { if let Some(f) = self.cleaned_file() { return AudioSrc { file: Some(f), filter: None }; } }
        AudioSrc { file: None, filter: self.channel().filter().map(String::from) }
    }

    /// 설정 바꾸기 (되돌리기 기록·저장 표시)
    pub(crate) fn change_cleanup(&mut self, f: impl FnOnce(&mut Cleanup)) {
        let mut c = self.cleanup();
        f(&mut c);
        if c == self.cleanup() { return; }
        self.push_undo();
        self.project.rest.insert(cleanup::KEY.into(), c.to_value());
        self.push_undo();
        self.unsaved = true;
        self.forget_loudness();
        if !c.is_on() { self.stop_compare(); }
    }

    /// AI 잡음 제거 받기 (단추를 눌렀을 때만)
    pub(crate) fn download_ai(&mut self) {
        if self.clean.download.is_some() { return; }
        let progress = Arc::new(Mutex::new(0f32));
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = std::sync::mpsc::channel();
        let (p2, c2) = (progress.clone(), cancel.clone());
        std::thread::spawn(move || { let _ = tx.send(deepfilter::download(&|f| *p2.lock().unwrap() = f, &c2)); });
        self.clean.download = Some(Download { rx, progress, cancel });
        self.clean.download_err = None;
    }
    /// AI 잡음 제거 켜기·끄기. 켜면 기본 잡음 줄이기(afftdn) 대신 쓴다
    pub(crate) fn set_ai(&mut self, on: bool) {
        self.clean.err = None;
        self.change_cleanup(|c| {
            if on && !c.is_on() { *c = c.choose(Preset::Natural); }
            c.ai = on;
            c.denoise = !on;
        });
    }

    /// 매 화면: 필요하면 보정한 소리 만들기 · 다 되면 알리기 · 전/후 비교 넘기기
    pub(crate) fn cleanup_tick(&mut self, ctx: &egui::Context) {
        if let Some(d) = &self.clean.download {
            match d.rx.try_recv() {
                Ok(r) => {
                    self.clean.download = None;
                    match r {
                        // 받자마자 켠다
                        Ok(()) => { self.set_ai(true); self.toast("AI 잡음 제거를 받았습니다".to_string()); }
                        Err(e) => { self.clean.download_err = Some(e); }
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => { self.clean.download = None; }
                Err(_) => ctx.request_repaint_after(std::time::Duration::from_millis(150)),
            }
        }
        if let Some(j) = &self.clean.job {
            match j.rx.try_recv() {
                Ok(r) => {
                    let target = j.target.clone();
                    self.clean.job = None;
                    match r { Ok(_) => self.clean.err = None, Err(e) if e == cleanup::CANCELLED => {} Err(e) => { self.toast(e.clone()); self.clean.err = Some((target, e)); } }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => { self.clean.job = None; }
                Err(_) => ctx.request_repaint_after(std::time::Duration::from_millis(150)),
            }
        }
        let want = self.cleanup_target();
        // 다른 것을 만드는 중이면 멈춘다
        if self.clean.job.as_ref().is_some_and(|j| Some(&j.target) != want.as_ref()) { self.clean.job = None; }
        if let Some(want) = want {
            if want.exists() {
                // 보정한 소리가 준비되면 자동 맞춤 크기를 그 소리로 다시 잰다
                if self.clean.measured_for.as_ref() != Some(&want) { self.clean.measured_for = Some(want); if self.voice().mode == "auto" { self.measure_voice(false); } }
            } else if self.clean.job.is_none() && !self.clean.dragging && self.clean.err.as_ref().is_none_or(|e| e.0 != want) {
                match &self.clean.settle {
                    Some((p, t)) if *p == want && t.elapsed().as_millis() >= SETTLE_MS => self.start_cleanup(want),
                    Some((p, _)) if *p == want => ctx.request_repaint_after(std::time::Duration::from_millis(150)),
                    _ => { self.clean.settle = Some((want, Instant::now())); ctx.request_repaint_after(std::time::Duration::from_millis(150)); }
                }
            }
        }
        self.compare_tick();
    }

    fn start_cleanup(&mut self, target: PathBuf) {
        let (src, dur, ch, c) = (self.project.source_path.clone(), self.player.probe.duration, self.channel(), self.cleanup());
        let progress = Arc::new(Mutex::new((0f32, "준비 중".to_string())));
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = std::sync::mpsc::channel();
        let (p2, c2) = (progress.clone(), cancel.clone());
        std::thread::spawn(move || { let _ = tx.send(cleanup::render(&src, dur, ch, &c, &|f, s| *p2.lock().unwrap() = (f, s.to_string()), &c2)); });
        self.clean.job = Some(Job { target, rx, progress, cancel });
    }

    pub(crate) fn toggle_compare(&mut self) {
        if self.clean.compare.is_some() { self.stop_compare(); return; }
        if self.cleaned_file().is_none() { return; }
        if self.audio.slow.is_some() { self.toggle_slow_loop(); }
        if self.dirty { self.recompute(); }
        let dur = self.player.duration();
        let from = self.player.out_t.min(dur - COMPARE_SECS - 0.1).max(0.0);
        let to = (from + COMPARE_SECS).min(dur - 0.1).max(from + 0.3);
        self.player.stop();
        self.trim_loop = None;
        self.clean.compare = Some(Compare { from, to, after: false, turns: 0 });
        let src = self.preview_audio_src();
        self.player.set_audio_src(src);
        self.player.seek(from);
        self.player.play();
    }
    pub(crate) fn stop_compare(&mut self) {
        if self.clean.compare.take().is_some() { self.player.stop(); let src = self.preview_audio_src(); self.player.set_audio_src(src); }
    }
    fn compare_tick(&mut self) {
        let Some(c) = self.clean.compare else { return };
        // 사용자가 멈췄거나 다른 곳으로 옮겼으면 비교 끝
        if self.cleaned_file().is_none() || self.trim_loop.is_some() || (!self.player.playing() && self.player.out_t < c.to - 0.3) || self.player.out_t < c.from - 0.5 || self.player.out_t > c.to + 1.0 {
            self.clean.compare = None;
            return;
        }
        if self.player.out_t >= c.to || !self.player.playing() {
            self.player.stop();
            self.clean.compare = Some(Compare { after: !c.after, turns: c.turns + 1, ..c });
            let src = self.preview_audio_src();
            self.player.set_audio_src(src);
            self.player.seek(c.from);
            self.player.play();
        }
    }

    /// [목소리] 탭의 "목소리 보정" 묶음
    pub(crate) fn cleanup_section(&mut self, ui: &mut egui::Ui, label_w: f32) {
        let c = self.cleanup();
        let mut rects: Vec<(&'static str, egui::Rect)> = vec![];
        let indent = |ui: &mut egui::Ui| ui.add_space(label_w + ui.spacing().item_spacing.x);
        let mut pick = None;
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(egui::vec2(label_w, 32.0), egui::Layout::left_to_right(egui::Align::Center), |ui| ui.label(RichText::new("목소리 보정").size(13.0).color(style::MUTED)));
            egui::Frame::new().fill(style::PANEL3).corner_radius(CornerRadius::same(10)).inner_margin(egui::Margin::same(3)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.spacing_mut().button_padding.x = 6.0;
                for p in Preset::MAIN {
                    let on = c.preset == p;
                    let tip = match p { Preset::Off => "원본 소리 그대로", Preset::Natural => "잡음을 조금 줄이고 크기를 맞춤. 원래 목소리 느낌 유지", Preset::Clear => "말이 또렷하게 들리도록 (보통 이것)", _ => "잡음이 많거나 웅웅거리는 녹음" };
                    let r = ui.add(egui::Button::new(RichText::new(p.label()).size(12.5).family(if on { style::bold() } else { style::semi() }).color(if on { style::TEXT } else { style::MUTED }))
                        .fill(if on { Color32::WHITE } else { Color32::TRANSPARENT }).stroke(Stroke::NONE).corner_radius(CornerRadius::same(8)).min_size(egui::vec2(0.0, 28.0))).on_hover_text(tip);
                    rects.push((p.id(), r.rect));
                    if r.clicked() && !on { pick = Some(p); }
                }
            });
        });
        if let Some(p) = pick { self.change_cleanup(|x| *x = x.choose(p)); }
        let c = self.cleanup();
        // AI 잡음 제거: 받지 않았으면 받기 단추, 받았으면 켜기
        let (mut get, mut ai) = (false, None);
        if deepfilter::ASSET.is_some() {
            ui.horizontal_wrapped(|ui| {
                indent(ui);
                if let Some(d) = &self.clean.download {
                    let f = *d.progress.lock().unwrap();
                    ui.add(egui::Spinner::new().size(11.0).color(style::PRIMARY));
                    ui.label(RichText::new(format!("AI 잡음 제거 받는 중 {:.0}% (약 {} MB)", f * 100.0, deepfilter::size_mb())).size(11.5).color(style::TEXT2));
                } else if deepfilter::installed() {
                    let mut on = c.is_on() && c.ai;
                    let r = ui.checkbox(&mut on, RichText::new("AI 잡음 제거").size(12.5)).on_hover_text("DeepFilterNet 으로 말소리만 남깁니다. 켜면 기본 '잡음 줄이기' 대신 씁니다. 긴 영상은 시간이 걸립니다");
                    rects.push(("ai", r.rect));
                    if r.changed() { ai = Some(on); }
                } else {
                    let r = ui.add(egui::Button::new(RichText::new(format!("AI 잡음 제거 받기 (약 {} MB)", deepfilter::size_mb())).size(12.0).color(style::TEXT2)).fill(Color32::WHITE).stroke(Stroke::new(1.0, style::BORDER_STRONG)).corner_radius(CornerRadius::same(8)).min_size(egui::vec2(0.0, 26.0)))
                        .on_hover_text("에어컨·선풍기·웅성거림처럼 큰 잡음에 좋습니다. 한 번만 받으면 됩니다 (DeepFilterNet, 무료 공개 도구)");
                    rects.push(("ai-get", r.rect));
                    get = r.clicked();
                    if c.ai && ui.small_button("AI 없이 쓰기").clicked() { ai = Some(false); }
                }
            });
            if let Some(e) = &self.clean.download_err { ui.horizontal_wrapped(|ui| { indent(ui); ui.add(egui::Label::new(RichText::new(e).size(11.5).color(Color32::from_rgb(0xb9, 0x1c, 0x1c))).wrap()); }); }
        }
        if get { self.download_ai(); }
        if let Some(on) = ai { self.set_ai(on); }
        let c = self.cleanup();
        // 만드는 중·준비됨·실패
        let mut retry = false;
        if c.is_on() && self.player.path.is_some() {
            ui.horizontal_wrapped(|ui| {
                indent(ui);
                if !self.player.probe.has_audio { ui.label(RichText::new("이 영상에는 소리가 없습니다").size(11.5).color(style::MUTED)); }
                else if let Some(j) = &self.clean.job {
                    let (f, s) = j.progress.lock().map(|p| p.clone()).unwrap_or_default();
                    ui.add(egui::Spinner::new().size(11.0).color(style::PRIMARY));
                    ui.label(RichText::new(format!("보정한 소리 만드는 중 {:.0}% ({s})", f * 100.0)).size(11.5).color(style::TEXT2));
                } else if self.cleaned_file().is_some() {
                    ui.label(RichText::new(format!("{}보정한 소리로 들립니다. 내보낸 영상도 같습니다", if c.preset == Preset::Custom { "직접 조정 · " } else { "" })).size(11.5).color(style::PRIMARY));
                } else if let Some((_, e)) = &self.clean.err {
                    ui.add(egui::Label::new(RichText::new(e).size(11.5).color(Color32::from_rgb(0xb9, 0x1c, 0x1c))).wrap());
                    retry = ui.small_button("다시").clicked();
                } else { ui.label(RichText::new("곧 보정한 소리를 만듭니다…").size(11.5).color(style::MUTED)); }
            });
        }
        if retry { self.clean.err = None; }
        let (mut compare, mut details) = (false, false);
        ui.horizontal(|ui| {
            indent(ui);
            let on = self.clean.compare.is_some();
            let r = ui.add_enabled(on || self.cleaned_file().is_some(), egui::Button::image_and_text(icons::img(if on { "pause" } else { "play" }, 12.0, if on { Color32::WHITE } else { style::TEXT2 }), RichText::new(if on { "비교 끝내기" } else { "보정 전/후 비교" }).size(12.0).color(if on { Color32::WHITE } else { style::TEXT2 }))
                .fill(if on { style::PRIMARY } else { Color32::WHITE }).stroke(Stroke::new(1.0, style::BORDER_STRONG)).corner_radius(CornerRadius::same(8)).min_size(egui::vec2(0.0, 26.0)))
                .on_hover_text("같은 5초를 보정 전 → 보정 후로 번갈아 들려줍니다");
            rects.push(("compare", r.rect));
            compare = r.clicked();
            let r = ui.add(egui::Button::new(RichText::new(if self.clean.details { "세부 조정 ▲" } else { "세부 조정 ▼" }).size(12.0).color(style::TEXT2)).fill(Color32::WHITE).stroke(Stroke::new(1.0, style::BORDER_STRONG)).corner_radius(CornerRadius::same(8)).min_size(egui::vec2(0.0, 26.0)));
            rects.push(("details", r.rect));
            details = r.clicked();
        });
        if compare { self.toggle_compare(); }
        if details { self.clean.details = !self.clean.details; }
        if let Some(cmp) = self.clean.compare {
            ui.horizontal(|ui| {
                indent(ui);
                let (t, fill) = if cmp.after { ("지금: 보정 후", style::PRIMARY) } else { ("지금: 보정 전", style::NAVY) };
                style::pill(ui, t, fill, Color32::WHITE);
            });
        }
        self.clean.rects = rects;
        if self.clean.details { self.cleanup_details(ui); }
    }

    fn cleanup_details(&mut self, ui: &mut egui::Ui) {
        let c = self.cleanup();
        let mut n = c.clone();
        let (mut live, mut done) = (false, false);
        let mut rects = vec![];
        egui::Frame::new().fill(style::PANEL2).corner_radius(CornerRadius::same(12)).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add_enabled_ui(c.is_on(), |ui| {
                if !c.is_on() { ui.label(RichText::new("위에서 보정을 켜면 바꿀 수 있습니다").size(11.5).color(style::MUTED)); }
                ui.label(RichText::new("단계별 켜기 (위에서부터 차례로)").size(11.5).color(style::MUTED));
                egui::Grid::new("cleanup-stages").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
                    let stages: [(&'static str, &mut bool, &str, &str); 7] = [
                        ("st-highpass", &mut n.highpass, "저음 자르기", "80Hz 아래의 바람·진동 소리를 자름"),
                        ("st-denoise", &mut n.denoise, "잡음 줄이기", "쉬- 하는 바탕 잡음을 줄임"),
                        ("st-eq", &mut n.eq, "음색(EQ)", "웅웅거림(250Hz)을 줄이고 또렷함(4kHz)을 올림"),
                        ("st-deess", &mut n.deess, "치찰음 줄이기", "'스' '츠' 소리가 쏘지 않게"),
                        ("st-comp", &mut n.comp, "고르게(컴프)", "큰 소리는 누르고 작은 말은 올림"),
                        ("st-gate", &mut n.gate, "말 사이 잡소리", "말하지 않는 동안의 소리를 줄임(게이트)"),
                        ("st-loudness", &mut n.loudness, "음량 -14 LUFS", "유튜브 기준 크기에 맞춤"),
                    ];
                    for (i, (key, v, label, tip)) in stages.into_iter().enumerate() {
                        let r = ui.checkbox(v, RichText::new(label).size(12.5)).on_hover_text(tip);
                        rects.push((key, r.rect));
                        if i % 2 == 1 { ui.end_row(); }
                    }
                });
                ui.add_space(6.0);
                let mut slider = |ui: &mut egui::Ui, key: &'static str, label: &str, v: &mut f64, range: std::ops::RangeInclusive<f64>, step: f64, unit: &str, enabled: bool| {
                    ui.add_enabled_ui(enabled, |ui| ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(egui::vec2(92.0, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| ui.label(RichText::new(label).size(12.0).color(style::TEXT2)));
                        ui.spacing_mut().slider_width = (ui.available_width() - 62.0).max(80.0);
                        let r = ui.add(egui::Slider::new(v, range).step_by(step).show_value(false));
                        rects.push((key, r.rect));
                        live |= r.dragged();
                        done |= r.drag_stopped() || (r.changed() && !r.dragged());
                        ui.label(RichText::new(if unit == "dB" { format!("{}{:.0} dB", if *v > 0.0 { "+" } else { "" }, v) } else { format!("{v:.0}") }).size(12.0).color(style::TEXT2));
                    }));
                };
                slider(ui, "eq-low", "EQ 저음", &mut n.eq_low, -9.0..=9.0, 1.0, "dB", n.eq);
                slider(ui, "eq-mid", "EQ 중음", &mut n.eq_mid, -9.0..=9.0, 1.0, "dB", n.eq);
                slider(ui, "eq-high", "EQ 고음", &mut n.eq_high, -9.0..=9.0, 1.0, "dB", n.eq);
                slider(ui, "comp", "컴프 세기", &mut n.comp_amt, 0.0..=100.0, 5.0, "", n.comp);
                slider(ui, "gate", "게이트 세기", &mut n.gate_amt, 0.0..=100.0, 5.0, "", n.gate);
                slider(ui, "noise", "잡음 줄이기", &mut n.noise_amt, 0.0..=100.0, 5.0, "", n.denoise);
            });
        });
        self.clean.rects.extend(rects);
        if n == c { if self.clean.dragging && !live { self.clean.dragging = false; self.push_undo(); } return; }
        n.preset = Preset::Custom;
        if live {
            // 끄는 동안에는 값만 (놓을 때 되돌리기 기록·다시 만들기)
            if !self.clean.dragging { self.push_undo(); self.clean.dragging = true; }
            self.project.rest.insert(cleanup::KEY.into(), n.to_value());
        } else if self.clean.dragging && done {
            self.clean.dragging = false;
            self.project.rest.insert(cleanup::KEY.into(), n.to_value());
            self.push_undo(); self.unsaved = true; self.forget_loudness();
        } else {
            self.change_cleanup(|x| *x = n);
        }
    }
}
