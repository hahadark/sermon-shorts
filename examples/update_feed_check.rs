// 실제 GitHub 릴리스 목록에서 업데이트 고르기만 (받지 않음)
// cargo run --release --example update_feed_check -- 0.4.1 0.4.3   (인자 없으면 0.4.0-beta.1 0.4.0-beta.2 0.4.0)
fn main() {
    let t = ureq::get("https://api.github.com/repos/hahadark/sermon-shorts/releases?per_page=30").set("User-Agent", "SermonShorts").call().unwrap().into_string().unwrap();
    let list: serde_json::Value = serde_json::from_str(&t).unwrap();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let curs: Vec<String> = if args.is_empty() { ["0.4.0-beta.1", "0.4.0-beta.2", "0.4.0"].iter().map(|s| s.to_string()).collect() } else { args };
    for cur in &curs {
        for label in ["win-x64", "mac-arm64", "mac-intel"] {
            let r = sermon_shorts::updater::pick_release(&list, label, cur);
            match r {
                Some(r) => println!("{cur} {label}: {} {} ({} B) sums={} manifest={} parts={:?}", r.version, r.zip_name, r.zip_size, r.sums_url.rsplit('/').next().unwrap_or(""),
                    r.manifest_url.as_deref().and_then(|u| u.rsplit('/').next()).unwrap_or("-"), r.parts.iter().map(|p| (p.0.as_str(), p.2)).collect::<Vec<_>>()),
                None => println!("{cur} {label}: 없음"),
            }
        }
    }
}
