//! 유튜브 자막 판단 경로 시험: 가짜 yt-dlp 출력으로 '있음 · 정말 없음 · 있는데 못 받음 · 깨진 캐시 · 429 · 취소'
use serde_json::{json, Value};
use sermon_shorts::youtube as yt;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Mutex;

static LOCK: Mutex<()> = Mutex::new(());

const GOOD: &str = r#"{"events":[{"tStartMs":0,"dDurationMs":2000,"segs":[{"utf8":"안녕하세요"}]},{"tStartMs":2000,"dDurationMs":2000,"segs":[{"utf8":"여러분"}]}]}"#;

fn tracks(auto: &[&str], manual: &[&str]) -> Value {
    let m = |ks: &[&str]| { let mut o = serde_json::Map::new(); for k in ks { o.insert((*k).into(), json!([{ "ext": "json3", "url": "x" }])); } Value::Object(o) };
    json!({ "automatic_captions": m(auto), "subtitles": m(manual) })
}

#[test]
fn pick_track_order() {
    let t = |a: &[&str], m: &[&str]| yt::ko_tracks(&tracks(a, m));
    assert_eq!(yt::pick_ko_track(&t(&["ko-orig", "ko"], &[]), "ko"), Some((true, "ko-orig".into())));
    assert_eq!(yt::pick_ko_track(&t(&["ko-orig", "ko"], &["ko"]), "ko"), Some((false, "ko".into())));
    assert_eq!(yt::pick_ko_track(&t(&["ko"], &[]), ""), Some((true, "ko".into())));
    // 외국어 영상의 자동 'ko' 는 기계 번역: 자막 없음으로 본다
    assert_eq!(yt::pick_ko_track(&t(&["ko", "en-orig"], &[]), "en"), None);
    assert_eq!(yt::pick_ko_track(&t(&["en", "kok"], &[]), "ko"), None);
    assert_eq!(yt::pick_ko_track(&t(&[], &["ko-KR"]), "ko"), Some((false, "ko-KR".into())));
}

#[test]
fn fresh_live_window() {
    let now = 1_800_000_000i64;
    let j = |st: &str, start: i64, dur: i64| json!({ "live_status": st, "release_timestamp": start, "duration": dur });
    assert!(yt::fresh_live(&j("was_live", now - 7200 - 3600, 3600), now)); // 끝난 지 2시간
    assert!(!yt::fresh_live(&j("was_live", now - 5 * 86400, 3600), now));
    assert!(yt::fresh_live(&j("post_live", 0, 0), now));
    assert!(!yt::fresh_live(&j("not_live", now - 100, 60), now));
}

#[test]
fn update_suggestions() {
    let s = |e: &str, age: Option<i64>| yt::suggests_update_with(e, age);
    assert!(s("유튜브가 다운로드를 거부했습니다(403). 다운로드 프로그램을…", Some(1)));
    assert!(s(&yt::yt_error(1, "ERROR: [youtube] abc: Requested format is not available. Use --list-formats"), Some(1)));
    assert!(s(&yt::yt_error(1, "ERROR: nsig extraction failed: Some formats may be missing"), Some(1)));
    assert!(s("유튜브 자막이 목록에는 있는데 받지 못했습니다 (…)", Some(1)));
    // 일반적인 실패 글은 yt-dlp 가 오래됐을 때만
    assert!(s("유튜브에서 영상을 받지 못했습니다 (자세히: …)", Some(40)));
    assert!(!s("유튜브에서 영상을 받지 못했습니다 (자세히: …)", Some(3)));
    assert!(!s(&yt::yt_error(1, "ERROR: Private video. Sign in if you've been granted access"), Some(90)));
    assert!(!s(yt::CANCELLED, Some(90)));
    // '형식을 못 받음'을 '삭제·지역 제한'으로 잘못 안내하지 않는다
    assert!(!yt::yt_error(1, "ERROR: Requested format is not available").contains("삭제"));
    assert_eq!(yt::version_age_days("2026.10.26", yt::days_from_civil(2026, 12, 9)), Some(44));
    assert_eq!(yt::version_age_days("", 100), None);
}

struct Fake { dir: PathBuf }
impl Fake {
    /// 시나리오 하나로 가짜 yt-dlp (examples/fake_ytdlp.rs) 를 yt-dlp 로 쓰게 한다
    fn new(name: &str, scenario: Value) -> Fake {
        let dir = std::env::temp_dir().join(format!("ss_ytsubs_{}_{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("runtime")).unwrap();
        std::fs::write(dir.join("scenario.json"), scenario.to_string()).unwrap();
        let exe = std::env::current_exe().unwrap().parent().unwrap().parent().unwrap().join("examples").join(if cfg!(windows) { "fake_ytdlp.exe" } else { "fake_ytdlp" });
        if !exe.exists() {
            let st = std::process::Command::new(std::env::var("CARGO").unwrap_or("cargo".into())).args(["build", "--example", "fake_ytdlp"]).current_dir(env!("CARGO_MANIFEST_DIR")).status().unwrap();
            assert!(st.success() && exe.exists(), "가짜 yt-dlp 를 만들지 못했습니다: {}", exe.display());
        }
        // SAFETY: 이 파일의 시험은 LOCK 으로 한 번에 하나씩만 돈다
        unsafe { std::env::set_var("SS_YTDLP", &exe); std::env::set_var("FAKE_DIR", &dir); std::env::set_var("SS_RUNTIME_DIR", dir.join("runtime")); }
        Fake { dir }
    }
    fn calls(&self) -> Vec<String> { std::fs::read_to_string(self.dir.join("calls.txt")).unwrap_or_default().lines().map(String::from).collect() }
    fn sub_calls(&self) -> usize { self.calls().iter().filter(|c| c.contains("--sub-langs")).count() }
}
fn info(id: &str, auto: &[&str], manual: &[&str]) -> Value {
    let mut v = tracks(auto, manual);
    v["id"] = json!(id); v["title"] = json!("시험 설교"); v["duration"] = json!(1800.0); v["language"] = json!("ko"); v["live_status"] = json!("not_live");
    v
}
fn subs_of(r: Result<yt::Subs, String>) -> Value { match r { Ok(yt::Subs::Found(v)) => v, Ok(yt::Subs::Missing { .. }) => panic!("자막 없음으로 나왔다"), Err(e) => panic!("오류: {e}") } }

#[test]
fn subtitle_decisions() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // 1) 자동 자막이 있고 받아짐 → ko-orig 만 받는다 (번역 자막을 같이 요청해 429 를 부르지 않는다)
    let f = Fake::new("ok", json!({ "info": info("vid00000001", &["ko-orig", "ko", "en"], &[]), "subs": [{ "lang": "ko-orig", "content": GOOD }, { "lang": "ko", "content": GOOD }] }));
    let v = subs_of(yt::fetch_subs("https://www.youtube.com/watch?v=vid00000001", &yt::never()));
    assert_eq!(yt::parse_json3(&v).len(), 2);
    let c = f.calls().into_iter().find(|c| c.contains("--sub-langs")).unwrap();
    assert!(c.contains("--sub-langs ko-orig ") && c.contains("--write-auto-subs") && !c.contains("ko.*"), "{c}");
    // 같은 영상을 다시 부르면 캐시를 쓴다 (자막 받기 호출이 늘지 않는다)
    subs_of(yt::fetch_subs("https://www.youtube.com/watch?v=vid00000001", &yt::never()));
    assert_eq!(f.sub_calls(), 1);

    // 2) 목록에는 한국어 자동 자막이 있는데 yt-dlp 는 오류 없이 끝났고 파일이 없다 → '자막 없음'이 아니라 실패 + 모듈 업데이트 안내
    let f = Fake::new("listed_no_file", json!({ "info": info("vid00000002", &["ko-orig", "ko"], &[]), "subs": [] }));
    let r = yt::fetch_subs("https://www.youtube.com/watch?v=vid00000002", &yt::never());
    let e = match r { Err(e) => e, Ok(yt::Subs::Missing { .. }) => panic!("목록에 있는 자막을 '없음'으로 처리했다"), Ok(_) => panic!("받아졌다") };
    assert!(e.contains("목록에는 있는데") && yt::suggests_update(&e), "{e}");
    assert_eq!(f.sub_calls(), 1); // 시험용 yt-dlp 는 업데이트하지 않으므로 같은 자리에서 멈춘다

    // 3) 목록에 한국어가 정말 없다 → 없음 (라이브 직후 아님)
    let _f = Fake::new("none", json!({ "info": info("vid00000003", &["en", "ja"], &[]), "subs": [] }));
    assert!(matches!(yt::fetch_subs("https://www.youtube.com/watch?v=vid00000003", &yt::never()), Ok(yt::Subs::Missing { fresh_live: false })));

    // 4) 방송이 끝난 지 얼마 안 됐고 자막이 아직 없다 → 없음 + 라이브 직후 안내
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    let mut i = info("vid00000004", &[], &[]); i["live_status"] = json!("was_live"); i["release_timestamp"] = json!(now - 3600 - 1800); i["duration"] = json!(1800.0);
    let _f = Fake::new("fresh", json!({ "info": i, "subs": [] }));
    assert!(matches!(yt::fetch_subs("https://www.youtube.com/watch?v=vid00000004", &yt::never()), Ok(yt::Subs::Missing { fresh_live: true })));

    // 5) 빈·깨진 캐시는 버리고 다시 받는다
    let f = Fake::new("badcache", json!({ "info": info("vid00000005", &["ko-orig"], &[]), "subs": [{ "lang": "ko-orig", "content": GOOD }] }));
    let cdir = yt::yt_cache_root().join("vid00000005");
    std::fs::create_dir_all(&cdir).unwrap();
    std::fs::write(cdir.join("vid00000005.ko-orig.json3"), r#"{"events":[]}"#).unwrap();
    let v = subs_of(yt::fetch_subs("https://www.youtube.com/watch?v=vid00000005", &yt::never()));
    assert_eq!(yt::parse_json3(&v).len(), 2);
    assert_eq!(f.sub_calls(), 1);
    std::fs::write(cdir.join("vid00000005.ko-orig.json3"), "깨진 파일{").unwrap();
    subs_of(yt::fetch_subs("https://www.youtube.com/watch?v=vid00000005", &yt::never()));
    assert_eq!(f.sub_calls(), 2);

    // 6) 직접 올린 한국어 자막이 있으면 그것을 (--write-subs)
    let f = Fake::new("manual", json!({ "info": info("vid00000006", &["ko-orig"], &["ko"]), "subs": [{ "lang": "ko", "content": GOOD }] }));
    subs_of(yt::fetch_subs("https://www.youtube.com/watch?v=vid00000006", &yt::never()));
    let c = f.calls().into_iter().find(|c| c.contains("--sub-langs")).unwrap();
    assert!(c.contains("--write-subs") && c.contains("--sub-langs ko "), "{c}");

    // 7) 429: 잠시 쉰 뒤 한 번 더 해서 받아진다
    let f = Fake::new("429", json!({ "info": info("vid00000007", &["ko-orig"], &[]), "fail": "ERROR: Unable to download video subtitles for 'ko-orig': HTTP Error 429: Too Many Requests", "fail_first": 1, "subs": [{ "lang": "ko-orig", "content": GOOD }] }));
    // calls.txt 의 첫 줄(-J)이 0번, 자막 받기 첫 호출이 1번 → fail_first 1 이면 첫 호출만 실패
    subs_of(yt::fetch_subs("https://www.youtube.com/watch?v=vid00000007", &yt::never()));
    assert_eq!(f.sub_calls(), 2);
}

#[test]
fn cancel_kills_ytdlp() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let f = Fake::new("cancel", json!({ "sleep": true, "info": {} }));
    let c = yt::never();
    let c2 = c.clone();
    std::thread::spawn(move || { std::thread::sleep(std::time::Duration::from_millis(600)); c2.store(true, Ordering::Relaxed); });
    let t = std::time::Instant::now();
    let r = yt::fetch_info_c("https://www.youtube.com/watch?v=vid00000008", &c);
    assert_eq!(r.unwrap_err(), yt::CANCELLED);
    assert!(t.elapsed().as_secs_f32() < 8.0, "취소가 늦다: {:?}", t.elapsed());
    // 프로세스가 실제로 끝났다: 심장 박동 파일이 더는 바뀌지 않는다
    std::thread::sleep(std::time::Duration::from_millis(300));
    let a = std::fs::read_to_string(f.dir.join("heartbeat.txt")).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(600));
    let b = std::fs::read_to_string(f.dir.join("heartbeat.txt")).unwrap();
    assert_eq!(a, b, "취소했는데 yt-dlp 가 계속 돈다");
}
