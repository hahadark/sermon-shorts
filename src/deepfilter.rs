//! AI 잡음 제거 (DeepFilterNet 의 `deep-filter` 실행 파일, MIT 또는 Apache-2.0, 모델이 실행 파일 안에 들어 있음).
//! 앱에는 넣지 않고 사용자가 [받기]를 누를 때만 공식 GitHub 릴리스에서 받는다 (SHA256 확인). yt-dlp 처럼 runtime/bin 에 둔다.
//! https://github.com/Rikorose/DeepFilterNet
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::cleanup::CANCELLED;

pub const VERSION: &str = "0.5.6";

/// (릴리스 파일 이름, 크기(바이트), SHA256). 이 컴퓨터용이 없으면 None
pub const ASSET: Option<(&str, u64, &str)> = if cfg!(all(windows, target_arch = "x86_64")) {
    Some(("deep-filter-0.5.6-x86_64-pc-windows-msvc.exe", 26_912_256, "75e11fa16445f560cb6b021521ddb89e89270d13b83089705d98776f58fd7915"))
} else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    Some(("deep-filter-0.5.6-aarch64-apple-darwin", 27_877_081, "4601e7f4e4c03e59a4c5b5000216ef3add3e808799cfccd95e14e83ea4611081"))
} else {
    None
};

/// 단추에 적을 크기 (MB)
pub fn size_mb() -> u64 { ASSET.map(|a| (a.1 + 500_000) / 1_000_000).unwrap_or(0) }

pub fn path() -> PathBuf { crate::youtube::runtime_dir().join("bin").join(if cfg!(windows) { "deep-filter.exe" } else { "deep-filter" }) }

pub fn installed() -> bool { ASSET.is_some_and(|a| std::fs::metadata(path()).is_ok_and(|m| m.len() == a.1)) }

fn hex(b: &[u8]) -> String { b.iter().map(|b| format!("{b:02x}")).collect() }

/// 공식 릴리스에서 받아 크기·SHA256 을 확인한 뒤 제자리에. progress 0~1
pub fn download(progress: &dyn Fn(f32), cancel: &AtomicBool) -> Result<(), String> {
    use sha2::Digest;
    let (name, size, sha) = ASSET.ok_or("이 컴퓨터에서는 AI 잡음 제거를 쓸 수 없습니다.")?;
    let dest = path();
    std::fs::create_dir_all(dest.parent().unwrap()).map_err(|e| e.to_string())?;
    let url = format!("https://github.com/Rikorose/DeepFilterNet/releases/download/v{VERSION}/{name}");
    let agent = ureq::AgentBuilder::new().timeout_connect(std::time::Duration::from_secs(20)).timeout_read(std::time::Duration::from_secs(60)).build();
    let resp = agent.get(&url).call().map_err(|e| format!("받지 못했습니다. 인터넷 연결을 확인하세요. ({e})"))?;
    let tmp = dest.with_extension("download");
    let r = (|| -> Result<(), String> {
        let mut file = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
        let mut body = resp.into_reader().take(size + 1);
        let mut hash = sha2::Sha256::new();
        let (mut buf, mut got) = (vec![0u8; 64 * 1024], 0u64);
        loop {
            if cancel.load(Ordering::Relaxed) { return Err(CANCELLED.into()); }
            let n = body.read(&mut buf).map_err(|e| format!("받다가 끊겼습니다. 다시 눌러 주세요. ({e})"))?;
            if n == 0 { break; }
            hash.update(&buf[..n]);
            file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            got += n as u64;
            progress((got as f64 / size as f64).min(1.0) as f32);
        }
        if got != size || hex(&hash.finalize()) != sha { return Err("받은 파일이 올바르지 않습니다. 다시 눌러 주세요.".into()); }
        Ok(())
    })();
    if let Err(e) = r { let _ = std::fs::remove_file(&tmp); return Err(e); }
    #[cfg(unix)] { use std::os::unix::fs::PermissionsExt; std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?; }
    let _ = std::fs::remove_file(&dest);
    std::fs::rename(&tmp, &dest).map_err(|e| e.to_string())
}

const SR: u64 = 48000;
/// 긴 설교도 메모리를 적게 쓰고 진행이 보이게 이만큼씩 나눠 처리 (초)
const CHUNK: u64 = 120;
/// 나눈 곳에서 티가 나지 않게 앞뒤로 더 넣는 길이 (초)
const LEAD: u64 = 1;

/// 48kHz wav 에서 잡음을 없앤 wav(두 채널 같은 소리)를 work 안에 만든다. 길이와 시각은 그대로
pub fn run(input: &Path, work: &Path, duration: f64, progress: &dyn Fn(f32), cancel: &AtomicBool) -> Result<PathBuf, String> {
    if !installed() { return Err("AI 잡음 제거를 아직 받지 않았습니다.".into()); }
    let _ = duration;
    std::fs::create_dir_all(work).map_err(|e| e.to_string())?;
    let total = (crate::media::probe(input).map_err(|e| e.to_string())?.duration * SR as f64).round() as u64;
    let chunks = total.div_ceil(CHUNK * SR).max(1);
    let mut list = String::new();
    for i in 0..chunks {
        let start = i * CHUNK;
        let lead = if i == 0 { 0 } else { LEAD };
        let len = (total - (start * SR).min(total)).min(CHUNK * SR).max(1);
        let name = format!("c{i:04}.wav");
        let piece = work.join(&name);
        let (ss, t) = ((start - lead).to_string(), (lead + CHUNK + LEAD).to_string());
        // 목소리만 남기는 처리라 한 채널로 (두 배 빠름). 끝에 여유를 붙여 둔다
        ffmpeg(crate::media::command("ffmpeg").args(["-v", "error", "-nostdin", "-y", "-ss", &ss, "-t", &t, "-i"]).arg(input)
            .args(["-ac", "1", "-ar", "48000", "-af", "apad=pad_dur=0.2", "-c:a", "pcm_s16le"]).arg(&piece), cancel)?;
        let out_dir = work.join("out");
        // -D: 처리하면서 밀리는 시간을 되돌린다
        ffmpeg(crate::media::command_path(&path()).args(["-D", "-o"]).arg(&out_dir).arg(&piece), cancel)?;
        let _ = std::fs::remove_file(&piece);
        let trimmed = work.join(format!("t{i:04}.wav"));
        let cut = format!("atrim=start_sample={},asetpts=PTS-STARTPTS,apad=whole_len={len},atrim=end_sample={len}", lead * SR);
        ffmpeg(crate::media::command("ffmpeg").args(["-v", "error", "-nostdin", "-y", "-i"]).arg(out_dir.join(&name)).args(["-af", &cut, "-c:a", "pcm_s16le"]).arg(&trimmed), cancel)?;
        let _ = std::fs::remove_file(out_dir.join(&name));
        list.push_str(&format!("file 't{i:04}.wav'\n"));
        progress((i + 1) as f32 / chunks as f32 * 0.97);
    }
    let list_file = work.join("list.txt");
    std::fs::write(&list_file, list).map_err(|e| e.to_string())?;
    let out = work.join("ai.wav");
    ffmpeg(crate::media::command("ffmpeg").args(["-v", "error", "-nostdin", "-y", "-f", "concat", "-safe", "0", "-i"]).arg(&list_file)
        .args(["-af", "pan=stereo|c0=c0|c1=c0", "-c:a", "pcm_s16le", "-rf64", "auto"]).arg(&out), cancel)?;
    progress(1.0);
    Ok(out)
}

/// 명령 하나 실행. cancel 이 켜지면 끈다
fn ffmpeg(c: &mut std::process::Command, cancel: &AtomicBool) -> Result<(), String> {
    let mut child = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| format!("AI 잡음 제거를 실행하지 못했습니다: {e}"))?;
    let mut err = child.stderr.take().unwrap();
    let eh = std::thread::spawn(move || { let mut s = vec![]; let _ = err.read_to_end(&mut s); String::from_utf8_lossy(&s).to_string() });
    let st = loop {
        if cancel.load(Ordering::Relaxed) { let _ = child.kill(); let _ = child.wait(); return Err(CANCELLED.into()); }
        match child.try_wait().map_err(|e| e.to_string())? { Some(s) => break s, None => std::thread::sleep(std::time::Duration::from_millis(50)) }
    };
    let s = eh.join().unwrap_or_default();
    if !st.success() { return Err(format!("AI 잡음 제거에 실패했습니다. {}", s.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").chars().take(300).collect::<String>())); }
    Ok(())
}
