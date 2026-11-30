//! 사용자가 고른 곳에 파일 저장하기 (프로젝트 · 내보낸 영상 · SRT · 교인 자료 · 테마).
//!
//! - 늘 사용자가 고른 경로에만 쓴다. 안 되면 다른 곳에 몰래 쓰지 않고, 어디가 왜 안 되는지와 할 일을 한국어로 돌려준다.
//! - 쓰기는 같은 폴더의 임시 파일에 쓴 뒤 바꿔 끼운다 (쓰다 끊겨도 원래 파일이 깨지지 않게). 바꿔 끼우기가 안 되면 복사.
//! - 다 만든 파일 옮기기(place)는 다른 드라이브면 복사한다 (내보내기: ffmpeg 는 임시 폴더에 만들고 앱이 옮긴다.
//!   그래서 Windows '제어된 폴더 액세스'에 앱 하나만 허용하면 되고, ffmpeg 오류가 아니라 앱이 정확한 이유를 알 수 있다).
//! - Windows '제어된 폴더 액세스'(랜섬웨어 방지)가 막으면 Windows 는 '권한 없음'이 아니라 "지정된 파일을 찾을 수 없습니다"(os error 2)를 돌려준다
//!   (2026-11-30 이 PC 에서 문서·동영상 폴더로 확인). 폴더가 있는데 '없음'이 나오면 이것으로 보고 안내한다.
//! - 폴더 만들기는 한 번만 한다 (보호된 폴더에서 다시 시도하며 멈추지 않게).
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// 보여 줄 폴더 이름 (경로 전체)
fn folder_of(path: &Path) -> String {
    path.parent().filter(|d| !d.as_os_str().is_empty()).map(|d| d.display().to_string()).unwrap_or_else(|| path.display().to_string())
}

/// 이 경로에서 가장 가까운, 실제로 있는 폴더
fn nearest_existing(path: &Path) -> Option<PathBuf> {
    let mut p = path.parent();
    while let Some(d) = p { if d.is_dir() { return Some(d.to_path_buf()); } p = d.parent(); }
    None
}

/// 이 앱 실행 파일 (안내에 쓸 이름)
fn exe_name() -> String {
    std::env::current_exe().ok().map(|p| p.display().to_string()).unwrap_or_else(|| "SermonShorts".into())
}

/// Windows '제어된 폴더 액세스' 안내
pub fn cfa_hint() -> String {
    format!("Windows 보안의 '제어된 폴더 액세스'(랜섬웨어 방지)가 이 폴더에 쓰는 것을 막은 것으로 보입니다. \
        다른 폴더(예: 다운로드 폴더, D:·F: 같은 다른 드라이브)를 고르거나, Windows 보안 → 바이러스 및 위협 방지 → 랜섬웨어 방지 관리 → \
        '제어된 폴더 액세스를 통해 앱 허용'에서 이 앱({})을 추가한 뒤 다시 저장해 주세요.", exe_name())
}

/// 저장 실패를 사용자에게 보일 글로. path = 쓰려던 파일
pub fn explain(path: &Path, e: &std::io::Error) -> String {
    let dir = folder_of(path);
    let os = e.raw_os_error();
    let why = match e.kind() {
        // 폴더가 있는데 '없음' → 보호 기능이 막은 것 (Windows). 폴더가 정말 없으면 그대로 알림
        ErrorKind::NotFound => match nearest_existing(path) {
            Some(_) if cfg!(windows) => cfa_hint(),
            Some(d) if Some(d.as_path()) == path.parent() => "이 폴더에 쓸 수 없습니다. 다른 폴더를 골라 주세요.".into(),
            _ => "폴더가 없습니다. 폴더가 있는지(USB·네트워크 드라이브가 빠지지 않았는지) 확인하고 다시 저장해 주세요.".into(),
        },
        // 맥: EPERM(1) = 개인정보 보호(파일 및 폴더 접근)가 막음. EACCES(13) = 권한 없음
        ErrorKind::PermissionDenied if cfg!(target_os = "macos") && os == Some(1) =>
            "macOS 가 이 폴더 접근을 막았습니다. 시스템 설정 → 개인정보 보호 및 보안 → 파일 및 폴더(또는 전체 디스크 접근 권한)에서 SermonShorts 를 켜거나, 다른 폴더를 골라 주세요.".into(),
        ErrorKind::PermissionDenied if cfg!(windows) =>
            "같은 이름의 파일이 다른 프로그램(재생기·탐색기 미리 보기 등)에서 열려 있거나, 읽기 전용 파일이거나, 이 폴더에 쓸 권한이 없습니다. 그 파일을 닫거나 다른 이름·다른 폴더로 저장해 주세요.".into(),
        ErrorKind::PermissionDenied => "이 폴더에 쓸 권한이 없거나 같은 이름의 파일이 잠겨 있습니다. 다른 이름·다른 폴더로 저장해 주세요.".into(),
        ErrorKind::ReadOnlyFilesystem => "읽기 전용 드라이브입니다(잠긴 SD 카드·CD 등). 다른 드라이브를 골라 주세요.".into(),
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => "저장 공간이 부족합니다. 공간을 비우거나 다른 드라이브를 골라 주세요.".into(),
        ErrorKind::InvalidFilename => "파일 이름이나 경로에 쓸 수 없는 글자가 있거나 경로가 너무 깁니다. 이름을 짧게 바꿔 주세요.".into(),
        _ if os == Some(112) => "저장 공간이 부족합니다. 공간을 비우거나 다른 드라이브를 골라 주세요.".into(),
        _ => format!("({e})"),
    };
    format!("{dir} 에 저장하지 못했습니다. {why}")
}

/// 저장할 폴더 준비: 없으면 한 번 만든다
fn ensure_dir(path: &Path) -> Result<(), String> {
    let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) else { return Ok(()) };
    if dir.is_dir() { return Ok(()); }
    std::fs::create_dir_all(dir).map_err(|e| explain(path, &e))
}

fn tmp_next_to(path: &Path) -> PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "file".into());
    path.with_file_name(format!(".{name}.{}.tmp", std::process::id()))
}

/// 파일 쓰기: 같은 폴더 임시 파일 → 바꿔 끼우기 (안 되면 복사). 실패하면 사용자에게 보일 글
pub fn write(path: &Path, data: &[u8]) -> Result<(), String> {
    ensure_dir(path)?;
    let tmp = tmp_next_to(path);
    if let Err(e) = std::fs::write(&tmp, data) {
        let _ = std::fs::remove_file(&tmp);
        return Err(explain(path, &e));
    }
    if std::fs::rename(&tmp, path).is_err() {
        let r = std::fs::copy(&tmp, path);
        let _ = std::fs::remove_file(&tmp);
        r.map_err(|e| explain(path, &e))?;
    }
    Ok(())
}

/// 다 만든 파일 src 를 dest 로 옮긴다 (같은 드라이브면 이름 바꾸기, 아니면 dest 옆 임시 파일로 복사 → 바꿔 끼우기). 성공하면 src 는 없어진다
pub fn place(src: &Path, dest: &Path) -> Result<(), String> {
    ensure_dir(dest)?;
    if std::fs::rename(src, dest).is_ok() { return Ok(()); }
    let tmp = tmp_next_to(dest);
    if let Err(e) = std::fs::copy(src, &tmp) {
        let _ = std::fs::remove_file(&tmp);
        return Err(explain(dest, &e));
    }
    if let Err(e) = std::fs::rename(&tmp, dest) {
        // 같은 이름 파일이 열려 있으면 여기서 막힌다
        let _ = std::fs::remove_file(&tmp);
        return Err(explain(dest, &e));
    }
    let _ = std::fs::remove_file(src);
    Ok(())
}

/// 이 파일 자리(의 폴더)에 쓸 수 있는지 미리 본다 (오래 걸리는 내보내기 전에): 작은 임시 파일을 만들고 지운다
pub fn check(path: &Path) -> Result<(), String> {
    ensure_dir(path)?;
    let tmp = tmp_next_to(path);
    let r = std::fs::write(&tmp, b"").map_err(|e| explain(path, &e));
    let _ = std::fs::remove_file(&tmp);
    r?;
    // 같은 이름 파일이 있으면 덮어쓸 수 있는지 (재생기에서 열려 있는지)
    if path.exists() {
        std::fs::OpenOptions::new().append(true).open(path).map_err(|e| explain(path, &e))?;
    }
    Ok(())
}
