//! 설교 쇼츠 편집기 (Rust 판) 핵심 계산. 화면(main.rs)과 시험이 함께 쓴다.
pub mod edl;
pub mod linebreak;
pub mod model;
pub mod media;
pub mod player;
pub mod project;
pub mod caption_edit;
pub mod peaks;
pub mod blocks;
pub mod word_trim;
pub mod theme;
pub mod textfx;
pub mod template;
pub mod export;
pub mod tidy;
pub mod secret;
pub mod ytupload;
pub mod youtube;
pub mod stt;

/// 앱 자료(글꼴·테마·그림) 폴더: SS_ASSETS → 실행 파일 옆 assets → 개발 중 저장소 assets
pub fn assets_dir() -> std::path::PathBuf {
    if let Ok(p) = std::env::var("SS_ASSETS") { return p.into(); }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            let a = d.join("assets"); if a.join("fonts").exists() { return a; }
            // 맥 앱 묶음: Contents/MacOS/실행 파일 → Contents/Resources/assets
            let r = d.join("..").join("Resources").join("assets"); if r.join("fonts").exists() { return r; }
        }
    }
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets")
}
/// 라이선스 문서 폴더: 실행 파일 옆 licenses (Windows) → 맥 앱 묶음 Contents/Resources/licenses → 개발 중에는 저장소의 licenses
pub fn licenses_dir() -> Option<std::path::PathBuf> {
    if let Ok(p) = std::env::var("SS_LICENSES") { let p = std::path::PathBuf::from(p); return if p.is_dir() { Some(p) } else { None }; }
    let mut c: Vec<std::path::PathBuf> = vec![];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() { c.push(d.join("licenses")); c.push(d.join("..").join("Resources").join("licenses")); }
    }
    c.push(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("licenses"));
    c.into_iter().find(|p| p.is_dir())
}
pub mod chat_plan;
pub mod retime;
pub mod chat;
pub mod ai;
pub mod delta;
pub mod materials;
pub mod materials_file;
pub mod pptx;
pub mod proxy;
pub mod speech;
pub mod matrender;
pub mod delivery;
pub mod updater;
pub mod source_fetch;
pub mod autosave;
pub mod settings;
pub mod voice;
pub mod vox_dsp;
pub mod sync;
pub mod audio_ch;
pub mod cleanup;
pub mod deepfilter;
pub mod savefile;
pub mod bgm;
pub mod llm;
pub mod syscheck;

/// 사용자 홈 폴더 (Windows: USERPROFILE, 맥: HOME)
pub fn home_dir() -> std::path::PathBuf {
    let v = if cfg!(windows) { std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) } else { std::env::var("HOME") };
    v.map(std::path::PathBuf::from).unwrap_or_default()
}
/// 문서 폴더
pub fn documents_dir() -> std::path::PathBuf { home_dir().join("Documents") }
/// 탐색기·Finder 로 폴더 열기
pub fn open_folder(p: &std::path::Path) {
    let _ = std::fs::create_dir_all(p);
    #[cfg(windows)] { let _ = std::process::Command::new("explorer.exe").arg(p).spawn(); }
    #[cfg(target_os = "macos")] { let _ = std::process::Command::new("open").arg(p).spawn(); }
    #[cfg(all(not(windows), not(target_os = "macos")))] { let _ = std::process::Command::new("xdg-open").arg(p).spawn(); }
}
/// 파일을 기본 프로그램으로 열기 (txt·md·html)
pub fn open_folder_file(p: &std::path::Path) {
    #[cfg(windows)] { let _ = std::process::Command::new("explorer.exe").arg(p).spawn(); }
    #[cfg(target_os = "macos")] { let _ = std::process::Command::new("open").arg(p).spawn(); }
    #[cfg(all(not(windows), not(target_os = "macos")))] { let _ = std::process::Command::new("xdg-open").arg(p).spawn(); }
}
/// 파일을 고른 채로 폴더 보이기
pub fn reveal_file(p: &std::path::Path) {
    #[cfg(windows)] { let _ = std::process::Command::new("explorer.exe").arg(format!("/select,{}", p.display())).spawn(); }
    #[cfg(target_os = "macos")] { let _ = std::process::Command::new("open").arg("-R").arg(p).spawn(); }
    #[cfg(all(not(windows), not(target_os = "macos")))] { if let Some(d) = p.parent() { open_folder(d); } }
}
