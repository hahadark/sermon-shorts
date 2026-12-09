// 실제 유튜브 주소로 자막 판단을 확인: cargo run --example subs_live -- <주소>   (SS_YTDLP 로 yt-dlp 를 고를 수 있다)
fn main() {
    let url = std::env::args().nth(1).expect("주소");
    let t = std::time::Instant::now();
    match sermon_shorts::youtube::fetch_subs(&url, &sermon_shorts::youtube::never()) {
        Ok(sermon_shorts::youtube::Subs::Found(j)) => println!("자막 있음: {}줄 ({:.1}초)", sermon_shorts::youtube::parse_json3(&j).len(), t.elapsed().as_secs_f64()),
        Ok(sermon_shorts::youtube::Subs::Missing { fresh_live }) => println!("자막 없음 (라이브 직후: {fresh_live}) ({:.1}초)", t.elapsed().as_secs_f64()),
        Err(e) => println!("오류: {e}"),
    }
}
