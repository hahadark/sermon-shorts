// 시험용 가짜 yt-dlp: FAKE_DIR/scenario.json 대로 -J 정보를 내고, 자막 받기 호출에는 파일을 쓰거나 오류를 낸다.
// scenario: { info: {...}, sleep: bool, subs: [{lang, content}], fail: "stderr", fail_first: n, code: n,
//             playlist: [{id, lang, content}] }
// playlist: 진짜 yt-dlp 처럼 주소에 list= 가 있고 --no-playlist 가 없으면 재생목록으로 처리한다
// (-J 는 재생목록 정보, 자막 받기는 목록의 다른 영상 자막까지 쓴다)
use std::io::Write;
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = std::path::PathBuf::from(std::env::var("FAKE_DIR").unwrap());
    let sc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("scenario.json")).unwrap()).unwrap();
    let n = { let p = dir.join("calls.txt"); let c = std::fs::read_to_string(&p).unwrap_or_default().lines().count(); let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&p).unwrap(); writeln!(f, "{}", args.join(" ")).unwrap(); c };
    if args.iter().any(|a| a == "--version") { println!("2026.10.26"); return; }
    if sc["sleep"].as_bool() == Some(true) {
        let mut i = 0u64;
        loop { i += 1; std::fs::write(dir.join("heartbeat.txt"), i.to_string()).ok(); std::thread::sleep(std::time::Duration::from_millis(50)); }
    }
    let as_list = args.last().is_some_and(|u| u.contains("list=")) && !args.iter().any(|a| a == "--no-playlist") && sc["playlist"].is_array();
    if args.iter().any(|a| a == "-J") {
        if let Some(f) = sc["info_fail"].as_str() { eprintln!("{f}"); std::process::exit(1); }
        if as_list {
            let entries: Vec<serde_json::Value> = sc["playlist"].as_array().unwrap().iter().map(|e| serde_json::json!({ "id": e["id"], "title": "다른 영상" })).collect();
            println!("{}", serde_json::json!({ "_type": "playlist", "id": "PLfake", "entries": entries })); return;
        }
        println!("{}", sc["info"]); return;
    }
    // 자막 받기
    let fail_first = sc["fail_first"].as_u64().unwrap_or(0);
    if (n as u64) <= fail_first && fail_first > 0 { eprintln!("{}", sc["fail"].as_str().unwrap_or("ERROR: boom")); std::process::exit(1); }
    if let Some(f) = sc["fail"].as_str() { if fail_first == 0 { eprintln!("{f}"); std::process::exit(sc["code"].as_i64().unwrap_or(1) as i32); } }
    let o = args.iter().position(|a| a == "-o").map(|i| args[i + 1].clone()).unwrap();
    let id = sc["info"]["id"].as_str().unwrap();
    let want = args.iter().position(|a| a == "--sub-langs").map(|i| args[i + 1].clone()).unwrap_or_default();
    for s in sc["subs"].as_array().into_iter().flatten() {
        let lang = s["lang"].as_str().unwrap();
        if lang != want { continue; }
        let path = o.replace("%(id)s", id).replace("%(ext)s", &format!("{lang}.json3"));
        std::fs::write(path, s["content"].as_str().unwrap()).unwrap();
    }
    if as_list {
        for e in sc["playlist"].as_array().unwrap() {
            let lang = e["lang"].as_str().unwrap();
            let path = o.replace("%(id)s", e["id"].as_str().unwrap()).replace("%(ext)s", &format!("{lang}.json3"));
            std::fs::write(path, e["content"].as_str().unwrap()).unwrap();
        }
    }
}
