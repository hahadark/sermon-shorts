//! 도움말 → 라이선스 정보: licenses 폴더의 문서를 보여 주고 열게 한다.
use crate::*;

/// (파일 이름, 설명)
pub(crate) const DOCS: &[(&str, &str)] = &[
    ("LICENSE", "앱 자체의 저작권·사용 조건"),
    ("THIRD_PARTY_NOTICES.md", "함께 배포하는 제3자 구성 요소 목록과 라이선스"),
    ("FFMPEG-SOURCE.txt", "ffmpeg·ffprobe 의 라이선스(GPL)·빌드 구성·소스 받는 곳"),
    ("FFMPEG-GPLv3.txt", "GNU GPL v3 전문 (ffmpeg)"),
    ("YTDLP-SOURCE.txt", "yt-dlp 의 라이선스와 출처"),
    ("YTDLP-LICENSE.txt", "yt-dlp 의 Unlicense 전문"),
    ("DEEPFILTERNET.txt", "AI 잡음 제거(DeepFilterNet, 누를 때만 받음)의 출처와 라이선스"),
    ("RUST-LIBRARIES.html", "실행 파일에 들어간 Rust 라이브러리의 라이선스 (웹 브라우저로 열림)"),
];

impl App {
    pub(crate) fn licenses_ui(&mut self, ctx: &egui::Context) {
        if !self.licenses_open { return; }
        let dir = sermon_shorts::licenses_dir();
        let mut close = false;
        let frame = egui::Frame::new().fill(style::PANEL).corner_radius(CornerRadius::same(24)).inner_margin(egui::Margin::same(18));
        egui::Modal::new(egui::Id::new("licenses-modal")).frame(frame).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() * 0.9).min(680.0) - 36.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("라이선스 정보").size(18.0).family(style::bold()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { if style::icon_btn(ui, "x", 18.0, style::FAINT, "닫기").clicked() { close = true; } });
            });
            ui.add_space(6.0);
            ui.add(egui::Label::new(RichText::new("설교 쇼츠 편집기는 ffmpeg(GPL)·yt-dlp(Unlicense)·pdf.js·글꼴·Rust 라이브러리 등을 함께 씁니다. 각자의 라이선스 문서입니다.").size(13.0).color(style::TEXT2)).wrap());
            ui.add_space(10.0);
            match &dir {
                Some(d) => {
                    for (name, desc) in DOCS {
                        let p = d.join(name);
                        ui.horizontal(|ui| {
                            let has = p.is_file();
                            ui.add_enabled_ui(has, |ui| { if ui.button(RichText::new("열기").size(13.0)).clicked() { sermon_shorts::open_folder_file(&p); } });
                            ui.vertical(|ui| {
                                ui.label(RichText::new(*name).size(13.5).family(style::bold()));
                                ui.label(RichText::new(if has { desc.to_string() } else { format!("{desc} — 이 설치본에 없음") }).size(12.5).color(style::TEXT2));
                            });
                        });
                        ui.add_space(4.0);
                    }
                    ui.add_space(6.0);
                    ui.label(RichText::new(format!("폴더: {}", d.display())).size(11.5).color(style::FAINT));
                    ui.add_space(6.0);
                    if ui.button(RichText::new("폴더 열기").size(13.0)).clicked() { sermon_shorts::open_folder(d); }
                }
                None => {
                    ui.label(RichText::new("licenses 폴더를 찾지 못했습니다. 같은 문서가 저장소에 있습니다.").size(13.0));
                    if ui.button(RichText::new("웹에서 보기").size(13.0)).clicked() { sermon_shorts::ytupload::open_url("https://github.com/hahadark/sermon-shorts/blob/rust/docs/THIRD_PARTY_NOTICES.md"); }
                }
            }
        });
        if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) { self.licenses_open = false; }
    }
}
