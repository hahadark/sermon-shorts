//! 고른 곳에 저장하기 (사관님 보고 "저장도 폴더 쓰기 권한 때문인지 다른 폴더에 잘 안 돼"):
//! 프로젝트·SRT·내보낸 영상이 사용자가 고른 폴더(한글·공백, 아직 없는 하위 폴더, 다른 드라이브)에 저장되는지,
//! 쓸 수 없는 곳이면 다른 곳에 몰래 쓰지 않고 이유와 할 일을 한국어로 알리는지.
//!
//! Windows '제어된 폴더 액세스'가 실제로 막는 폴더로도 재 보려면 (이 PC: 문서·동영상 폴더)
//! `SS_TEST_PROTECTED_DIR=C:\Users\<사용자>\Documents cargo test --release --test savefile` (시험 실행 파일은 허용 목록에 없어 막힌다).
//! 다른 드라이브로 옮기기는 `SS_TEST_OTHER_DRIVE_DIR=F:\…` 를 주면 잰다.
use serde_json::{json, Value};
use sermon_shorts::{edl, export, model::{EditSettings, Overrides, Word}, project::Project, savefile, theme};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ss_savefile_{}_{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn leftovers(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir).map(|r| r.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".tmp")).collect()).unwrap_or_default()
}
fn project() -> Project {
    let words: Vec<Word> = (0..3).map(|i| serde_json::from_value(json!({ "id": i, "text": format!("말{i}"), "start": i as f64, "end": i as f64 + 0.5 })).unwrap()).collect();
    Project { source_path: "C:/영상/설교 원본.mp4".into(), words, settings: EditSettings::default(), ..Default::default() }
}

#[test]
fn saves_into_new_korean_folder_with_spaces_and_overwrites() {
    let base = scratch("ko");
    // 아직 없는 하위 폴더 두 단계 + 한글·공백
    let p = base.join("설교 쇼츠").join("11월 30일 작업").join("고난은 마침표가 아닙니다.sshorts");
    project().save(&p).expect("저장");
    let back = Project::load(&p).expect("다시 열기");
    assert_eq!(back.words.len(), 3);
    // 덮어쓰기
    let mut pr = project(); pr.words.pop();
    pr.save(&p).expect("덮어쓰기");
    assert_eq!(Project::load(&p).unwrap().words.len(), 2);
    assert!(leftovers(p.parent().unwrap()).is_empty(), "임시 파일이 남으면 안 됨");
    // SRT 같은 다른 파일도
    let srt = p.with_extension("srt");
    savefile::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\n말\n".as_bytes()).unwrap();
    assert!(std::fs::read_to_string(&srt).unwrap().contains("말"));
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn place_moves_finished_file_and_cleans_up() {
    let base = scratch("place");
    let src = base.join("out.mp4");
    std::fs::write(&src, b"video").unwrap();
    let dest = base.join("내보내기 폴더").join("쇼츠 영상.mp4");
    savefile::place(&src, &dest).expect("옮기기");
    assert!(!src.exists() && std::fs::read(&dest).unwrap() == b"video");
    // 같은 이름이 있으면 바꿔 끼운다
    std::fs::write(&src, b"video2").unwrap();
    savefile::place(&src, &dest).unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), b"video2");
    assert!(leftovers(dest.parent().unwrap()).is_empty());
    // 다른 드라이브 (주어졌을 때만): 이름 바꾸기가 안 되는 곳 → 복사
    if let Ok(d) = std::env::var("SS_TEST_OTHER_DRIVE_DIR") {
        std::fs::write(&src, b"video3").unwrap();
        let far = PathBuf::from(d).join(format!("ss_savefile_{}", std::process::id())).join("한글 폴더").join("쇼츠.mp4");
        savefile::place(&src, &far).expect("다른 드라이브로 옮기기");
        assert!(!src.exists() && std::fs::read(&far).unwrap() == b"video3");
        let _ = std::fs::remove_dir_all(far.parent().unwrap().parent().unwrap());
    }
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn explains_failures_in_korean_without_writing_elsewhere() {
    let base = scratch("explain");
    // 폴더가 있는데 '파일을 찾을 수 없음' (Windows 제어된 폴더 액세스가 막을 때 돌려주는 오류)
    let e = std::io::Error::from_raw_os_error(2);
    let m = savefile::explain(&base.join("a.sshorts"), &e);
    assert!(m.contains(&base.display().to_string()), "{m}");
    if cfg!(windows) { assert!(m.contains("제어된 폴더 액세스") && m.contains("다른 폴더"), "{m}"); }
    // 드라이브·폴더가 정말 없으면 그렇게 알린다 (USB 가 빠진 경우 등)
    let gone = if cfg!(windows) { ('D'..='Z').map(|c| PathBuf::from(format!("{c}:\\"))).find(|p| !p.exists()).map(|p| p.join("없는 폴더").join("a.sshorts")) } else { Some(PathBuf::from("/없는_폴더_ss/하위/a.sshorts")) };
    if let Some(g) = gone { let m = savefile::explain(&g, &std::io::Error::from(std::io::ErrorKind::NotFound)); assert!(m.contains("폴더가 없습니다"), "{m}"); }
    // 권한 없음·열린 파일
    let m = savefile::explain(&base.join("a.mp4"), &std::io::Error::from(std::io::ErrorKind::PermissionDenied));
    assert!(m.contains("다른 이름") || m.contains("다른 폴더"), "{m}");
    // 공간 부족
    assert!(savefile::explain(&base.join("a.mp4"), &std::io::Error::from(std::io::ErrorKind::StorageFull)).contains("공간이 부족"));
    let _ = std::fs::remove_dir_all(&base);
}

/// 읽기 전용 파일을 덮어쓰려 하면 (Windows: 바꿔 끼우기·복사 모두 막힘) 이유를 알리고, 원래 파일·임시 파일은 그대로/남지 않음
#[cfg(windows)]
#[test]
fn read_only_target_is_reported() {
    let base = scratch("ro");
    let p = base.join("잠긴 프로젝트.sshorts");
    std::fs::write(&p, b"old").unwrap();
    let mut perm = std::fs::metadata(&p).unwrap().permissions(); perm.set_readonly(true); std::fs::set_permissions(&p, perm).unwrap();
    let r = project().save(&p);
    let msg = r.expect_err("읽기 전용은 실패해야").to_string();
    assert!(msg.contains("읽기 전용") && msg.contains("저장하지 못했습니다"), "{msg}");
    assert_eq!(std::fs::read(&p).unwrap(), b"old");
    assert!(leftovers(&base).is_empty());
    assert!(savefile::check(&p).is_err(), "미리 보기(check)도 막힘을 알아야 함");
    let mut perm = std::fs::metadata(&p).unwrap().permissions(); #[allow(clippy::permissions_set_readonly_false)] perm.set_readonly(false); std::fs::set_permissions(&p, perm).unwrap();
    let _ = std::fs::remove_dir_all(&base);
}

/// 실제 보호 폴더 (SS_TEST_PROTECTED_DIR 이 있을 때만): 막히면 제어된 폴더 액세스 안내, 그 폴더에도 다른 곳에도 파일이 생기지 않음
#[test]
fn protected_folder_gives_clear_message() {
    let Ok(d) = std::env::var("SS_TEST_PROTECTED_DIR") else { return };
    let p = PathBuf::from(&d).join(format!("ss_savefile_{}.sshorts", std::process::id()));
    match project().save(&p) {
        Ok(()) => { let _ = std::fs::remove_file(&p); panic!("보호 폴더인데 저장됨 (허용 목록에 있거나 보호가 꺼짐): {d}"); }
        Err(e) => {
            let m = e.to_string();
            assert!(m.contains("제어된 폴더 액세스") && m.contains(&d), "{m}");
            assert!(!p.exists());
        }
    }
    // 하위 폴더 만들기도 한 번만 시도하고 바로 알림 (끝없이 다시 시도하며 멈추지 않음)
    let t0 = std::time::Instant::now();
    let q = PathBuf::from(&d).join("ss_새 폴더").join("a.sshorts");
    let m = savefile::write(&q, b"x").expect_err("보호 폴더 하위 폴더");
    assert!(m.contains("제어된 폴더 액세스") && t0.elapsed().as_secs_f64() < 5.0, "{m}");
}

// ---------------------------------------------------------------- 내보내기 (ffmpeg 가 있을 때)

fn have_ffmpeg() -> bool { sermon_shorts::media::command("ffmpeg").arg("-version").output().is_ok_and(|o| o.status.success()) }

fn small_request(dir: &Path, out: PathBuf) -> export::Request {
    let src = dir.join("원본 영상.mp4");
    let o = sermon_shorts::media::command("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=0x1e3a5f:s=640x360:r=30:d=3", "-f", "lavfi", "-i", "sine=f=300:d=3",
        "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"]).arg(&src).output().unwrap();
    assert!(o.status.success());
    let ws: Vec<Word> = ["오늘", "말씀", "나눕니다"].iter().enumerate().map(|(i, s)| serde_json::from_value(json!({ "id": i, "text": s, "start": i as f64 * 0.8 + 0.2, "end": i as f64 * 0.8 + 0.8 })).unwrap()).collect();
    let s = EditSettings::default();
    let segs = edl::build_segments(&ws, &s, &Overrides::default(), Some(3.0), None);
    let lines = edl::build_lines(&ws, &segs, &s);
    let th = theme::normalize(Some(&serde_json::from_str::<Value>(include_str!("../assets/themes/basic-blank.json")).unwrap()));
    export::Request { source: src, out, words: ws, segs, lines, theme: th, crop: export::Crop::default(), fade_ms: s.fade_ms,
        meta: export::Meta { title: "저장 시험".into(), verse: String::new(), speaker: String::new(), church: String::new() },
        encoder: export::Encoder::X264, voice: None, bgm: None, bgm_file: None, bgm_plan: None, audio_offset: 0.0, sound: Default::default() }
}

#[test]
fn export_lands_in_chosen_new_folder() {
    if !have_ffmpeg() { eprintln!("ffmpeg 가 없어 건너뜀"); return; }
    let base = scratch("export");
    let out = base.join("내보낸 영상").join("12월 쇼츠").join("고난은 마침표가 아닙니다.mp4");
    let progress = Arc::new(Mutex::new(export::Progress::default()));
    let d = export::run(small_request(&base, out.clone()), progress.clone()).expect("내보내기");
    assert_eq!(d.out, out);
    assert!(out.metadata().unwrap().len() > 1000 && d.srt.exists() && d.srt.parent() == out.parent());
    assert!(std::fs::read_to_string(&d.srt).unwrap().contains("오늘"));
    assert!(progress.lock().unwrap().pending.is_none());
    let _ = std::fs::remove_dir_all(&base);
}

/// 쓸 수 없는 곳이면 영상을 만들기 전에 (몇 분 기다리기 전에) 이유를 알린다
#[cfg(windows)]
#[test]
fn export_to_unwritable_place_fails_fast() {
    if !have_ffmpeg() { return; }
    let base = scratch("export_ro");
    let out = base.join("잠긴 영상.mp4");
    std::fs::write(&out, b"old").unwrap();
    let mut perm = std::fs::metadata(&out).unwrap().permissions(); perm.set_readonly(true); std::fs::set_permissions(&out, perm).unwrap();
    let t0 = std::time::Instant::now();
    let e = export::run(small_request(&base, out.clone()), Arc::new(Mutex::new(export::Progress::default()))).expect_err("읽기 전용 자리");
    assert!(e.contains("저장하지 못했습니다") && t0.elapsed().as_secs_f64() < 3.0, "{e}");
    assert_eq!(std::fs::read(&out).unwrap(), b"old");
    let mut perm = std::fs::metadata(&out).unwrap().permissions(); #[allow(clippy::permissions_set_readonly_false)] perm.set_readonly(false); std::fs::set_permissions(&out, perm).unwrap();
    let _ = std::fs::remove_dir_all(&base);
}

/// 다 만든 뒤 옮기지 못한 영상은 다시 만들지 않고 새로 고른 곳에 저장할 수 있다 (save_pending)
#[test]
fn pending_export_can_be_saved_elsewhere() {
    let base = scratch("pending");
    let tmpdir = base.join("sshorts_export_x");
    std::fs::create_dir_all(&tmpdir).unwrap();
    let mp4 = tmpdir.join("out.mp4");
    std::fs::write(&mp4, b"finished").unwrap();
    let p = export::Pending { mp4: mp4.clone(), temp_dir: tmpdir.clone(), srt: "1\n00:00:00,000 --> 00:00:01,000\n말\n".into(), duration: 1.0, secs: 2.0 };
    let out = base.join("다시 고른 폴더").join("쇼츠.mp4");
    let d = export::save_pending(&p, &out).expect("다시 저장");
    assert_eq!(std::fs::read(&d.out).unwrap(), b"finished");
    assert!(d.srt.exists() && !tmpdir.exists());
    let _ = std::fs::remove_dir_all(&base);
}
