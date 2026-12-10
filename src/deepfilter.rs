//! AI 잡음 제거 (다음 단계에서)
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
pub fn installed() -> bool { false }
pub fn run(_input: &Path, _out_dir: &Path, _duration: f64, _progress: &dyn Fn(f32), _cancel: &AtomicBool) -> Result<PathBuf, String> { Err("AI 잡음 제거가 없습니다".into()) }
