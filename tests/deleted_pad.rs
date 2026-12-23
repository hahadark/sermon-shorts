//! 지운 말 옆 경계: 자동 여유가 지운 말 소리 안으로 넘지 않는지, 미세 조정 값이 최종인지, 프레임 맞춤이 경계 밖으로 나가지 않는지.
//! 재현(261129 설교 '고난은 마침표가 아닙니다', 12:53 자동 저장본): '우리가 | 하나님 때문에(지움) | 하나님을 믿는' 에서
//! '우리가' 뒤 여유 0.15초가 지운 '하나님' 첫소리 0.13초를 싣고 나와 '하'가 두 번 들렸고,
//! '부탁드리겠습니다. | 말씀 정리하겠습니다(지움)' 에서도 '말' 0.13초가 미리보기·내보내기에 남았다.
use sermon_shorts::{edl, export, model::{EditSettings, Overrides, Word}};

fn w(id: i64, text: &str, start: f64, end: f64, del: bool) -> Word { Word { id, text: text.into(), start, end, del, ..Default::default() } }
fn st() -> EditSettings { EditSettings { pad_before: 0.1, pad_after: 0.15, ..Default::default() } }
fn segs_of(ws: &[Word], ov: &Overrides, order: Option<&[i64]>) -> Vec<(f64, f64)> { edl::build_segments(ws, &st(), ov, Some(1000.0), order).iter().map(|s| (s.start, s.end)).collect() }
fn near(a: f64, b: f64) -> bool { (a - b).abs() < 1e-9 }
fn same(a: &[(f64, f64)], b: &[(f64, f64)]) -> bool { a.len() == b.len() && a.iter().zip(b).all(|(x, y)| near(x.0, y.0) && near(x.1, y.1)) }

/// 그 저장본의 두 자리 (단어 시각 그대로, 번호만 0부터)
fn real() -> Vec<Word> {
    vec![
        w(0, "것입니다.", 47.315666666667, 48.075666666667, false),
        w(1, "우리가", 48.215666666667, 48.795666666667, false),
        w(2, "하나님", 48.815666666667, 49.395666666667, true),
        w(3, "때문에", 49.415666666667, 50.005666666667, true),
        w(4, "하나님을", 50.114666666667, 50.695666666667, false),
        w(5, "믿는", 50.715666666667, 51.135666666667, false),
        w(6, "부탁드리겠습니다.", 83.416666666667, 84.796666666667, false),
        w(7, "말씀", 84.816666666667, 84.996666666667, true),
        w(8, "정리하겠습니다.", 85.016666666667, 85.896666666667, true),
        w(9, "여러분", 85.916666666667, 86.506666666667, true),
        w(10, "우리의", 87.316666666667, 87.496666666667, false),
    ]
}

/// 남긴 구간 어디에도 지운 말 소리 [start, end) 가 들지 않는다
fn no_deleted_audio(ws: &[Word], segs: &[(f64, f64)]) {
    for d in ws.iter().filter(|w| w.del) {
        for &(a, b) in segs { assert!(b <= d.start + 1e-9 || a >= d.end - 1e-9, "지운 '{}' [{:.3},{:.3}] 이 구간 [{:.3},{:.3}] 에 듦", d.text, d.start, d.end, a, b); }
    }
}

#[test]
fn real_project_cuts_stop_at_deleted_words() {
    let ws = real();
    let mut ov = Overrides::new();
    ov.insert("e:0".into(), 47.888); ov.insert("s:1".into(), 48.179385666667); // 공백 컷 (그대로 있어야 함)
    // 원래 사이에 다른 단어들이 있어 따로 잘리던 자리는 컷으로
    let mut wb = ws.clone(); wb[1].cut_before = true; wb[6].cut_before = true;
    let sg = segs_of(&wb, &ov, None);
    no_deleted_audio(&wb, &sg);
    // '우리가' 는 지운 '하나님' 시작에서, '부탁드리겠습니다.' 는 지운 '말씀' 시작에서 끝난다 (예전: 각각 0.13초 넘침)
    let ends: Vec<f64> = sg.iter().map(|s| s.1).collect();
    assert!(ends.iter().any(|&e| near(e, 48.815666666667)), "{sg:?}");
    assert!(ends.iter().any(|&e| near(e, 84.816666666667)), "{sg:?}");
    // 지운 말 뒤 남긴 말의 앞 여유는 그대로 0.1초 (지운 '때문에' 끝 50.006 보다 뒤)
    assert!(sg.iter().any(|s| near(s.0, 50.114666666667 - 0.1)), "{sg:?}");
    // 미세 조정 값은 그대로
    assert!(near(sg[0].1, 47.888) && near(sg[1].0, 48.179385666667), "{sg:?}");
}

#[test]
fn pad_is_clamped_both_sides_but_overrides_are_final() {
    // 남김 [1.0,1.5] · 지움 [1.55,2.0] · 남김 [2.05,2.5]
    let ws = vec![w(0, "가", 1.0, 1.5, false), w(1, "음", 1.55, 2.0, true), w(2, "나", 2.05, 2.5, false)];
    assert!(same(&segs_of(&ws, &Overrides::new(), None), &[(0.9, 1.55), (2.0, 2.65)]), "{:?}", segs_of(&ws, &Overrides::new(), None));
    // 세부 조정으로 정한 경계는 여유·제한과 상관없이 그 값 (지운 말 안으로 넣는 것도 사용자 뜻)
    let mut ov = Overrides::new();
    ov.insert("e:0".into(), 1.52); ov.insert("s:2".into(), 2.06);
    assert!(same(&segs_of(&ws, &ov, None), &[(0.9, 1.52), (2.06, 2.65)]));
    let mut ov = Overrides::new();
    ov.insert("e:0".into(), 1.7);
    assert!(same(&segs_of(&ws, &ov, None), &[(0.9, 1.7), (2.0, 2.65)]));
    // 멀리 떨어진 지운 말이면 여유 그대로
    let ws = vec![w(0, "가", 1.0, 1.5, false), w(1, "음", 2.0, 2.4, true), w(2, "나", 3.0, 3.5, false)];
    assert!(same(&segs_of(&ws, &Overrides::new(), None), &[(0.9, 1.65), (2.9, 3.65)]));
    // 지운 말이 남긴 말과 겹쳐 있으면 남긴 말 끝까지는 남긴다
    let ws = vec![w(0, "가", 1.0, 1.5, false), w(1, "음", 1.45, 2.0, true)];
    assert!(same(&segs_of(&ws, &Overrides::new(), None), &[(0.9, 1.5)]));
    // 시각 없는 단어는 건너뛰고 본다
    let ws = vec![w(0, "가", 1.0, 1.5, false), w(1, "", f64::NAN, f64::NAN, false), w(2, "음", 1.55, 2.0, true)];
    assert!(same(&segs_of(&ws, &Overrides::new(), None), &[(0.9, 1.55)]));
}

#[test]
fn order_pieces_also_respect_deleted_neighbour_outside_piece() {
    // 조각 [0..2) 뒤 원본 바로 옆 단어(2)는 지운 말: 조각 끝 여유가 그 소리로 넘지 않는다
    let ws = vec![w(0, "가", 1.0, 1.4, false), w(1, "나", 1.45, 1.9, false), w(2, "음", 1.95, 2.3, true), w(3, "다", 2.35, 2.8, false), w(4, "라", 2.85, 3.2, false)];
    let order = [3i64, 0];
    let sg = segs_of(&ws, &Overrides::new(), Some(&order));
    no_deleted_audio(&ws, &sg);
    assert!(same(&sg, &[(2.3, 3.35), (0.9, 1.95)]), "{sg:?}");
}

#[test]
fn frame_align_stays_inside_and_is_idempotent() {
    let g = export::FrameGrid { fps: 60.0, t0: 0.0 };
    let ws = real();
    let mut wb = ws.clone(); wb[1].cut_before = true; wb[6].cut_before = true;
    let mut ov = Overrides::new(); ov.insert("e:0".into(), 47.888); ov.insert("s:1".into(), 48.179385666667);
    let raw = edl::build_segments(&wb, &st(), &ov, Some(1000.0), None);
    let (al, _) = export::frame_align(&raw, &[], g);
    assert_eq!(al.len(), raw.len());
    for (a, r) in al.iter().zip(&raw) {
        // 안쪽으로만, 한 프레임 안에서
        assert!(a.start >= r.start - 1e-9 && a.start - r.start < 1.0 / 60.0 + 1e-9, "{a:?} / {r:?}");
        assert!(a.end <= r.end + 1e-9 && r.end - a.end < 1.0 / 60.0 + 1e-9, "{a:?} / {r:?}");
        // 프레임 경계
        for t in [a.start, a.end] { assert!(((t * 60.0) - (t * 60.0).round()).abs() < 1e-6); }
    }
    let pairs: Vec<(f64, f64)> = al.iter().map(|s| (s.start, s.end)).collect();
    no_deleted_audio(&wb, &pairs);
    // 다시 맞춰도 그대로 (미리보기에서 맞춘 구간을 내보내기가 또 맞춘다)
    let (al2, _) = export::frame_align(&al, &[], g);
    assert_eq!(al, al2);
    // 이미 경계인 값: 2.5초 = 150 프레임 → 그대로
    assert_eq!(g.inner(2.5, 3.0), (150, 180));
    // 한 프레임보다 짧은 구간도 한 프레임은 남는다
    let (k0, k1) = g.inner(1.001, 1.005);
    assert_eq!(k1 - k0, 1);
}

/// 재현(261213 설교 '우연은 없습니다', 34번 자막): 미세 조정에서 '그리'를 나눠 앞 빈 조각을 지웠는데,
/// 나누기 전에 넣은 '대단해' 시작 미세 조정 값(s:121, 빈 조각 안)이 구간 합치기에서 시작을 끌어당겨
/// 지운 빈 조각 0.68초가 미리보기·내보내기에 남았다. 뒤 묶음 시작이 앞 묶음 시작보다 앞이면 앞 묶음 시작을 둔다
#[test]
fn stale_start_override_does_not_reach_back_into_deleted_split_piece() {
    let mut ws = vec![
        w(116, "하나님은", 77.28, 77.88, false),
        w(117, "일상의", 77.88, 78.42, false),
        w(118, "사건과", 78.42, 79.01394314289094, false),
        w(119, "", 79.01394314289094, 80.07575815439225, true),
        w(120, "그리", 80.07575815439225, 80.46, false),
        w(121, "대단해", 80.46, 81.06, false),
        w(122, "보이지", 81.06, 81.54, false),
    ];
    ws[0].cut_before = true;
    ws[5].cut_before = true;
    let ov: Overrides = [("s:116".to_string(), 77.39103954315186), ("e:120".to_string(), 79.02428566666666), ("s:121".to_string(), 79.39299366666667)].into_iter().collect();
    let segs = segs_of(&ws, &ov, None);
    no_deleted_audio(&ws, &segs);
    assert_eq!(segs.len(), 2, "{segs:?}");
    assert!(near(segs[1].0, 80.07575815439225), "'그리' 구간 시작 {:.3}", segs[1].0);
}

/// 같은 유형 전체: 나누기·지우기 전에 넣은 미세 조정 값(공백 컷, 앞 단어 안까지 당긴 시작, 늘린 끝)이 남아 있어도
/// 단어를 어디서 나누고 어느 조각을 지우든 지운 빈 조각의 소리는 어느 구간에도 들지 않고, 구간은 시간 순서대로다
#[test]
fn stale_overrides_never_leak_into_deleted_split_pieces() {
    use sermon_shorts::word_trim;
    let base = || -> (Vec<Word>, Overrides) {
        let mut ws: Vec<Word> = ["하나님은", "일상의", "사건과", "그리", "대단해", "보이지", "않는"].iter().enumerate()
            .map(|(i, t)| w(i as i64, t, 10.0 + i as f64 * 0.7, 10.0 + i as f64 * 0.7 + (if i == 3 { 1.2 } else { 0.55 }), false)).collect();
        // '그리'(3)는 인식이 길게 잡힌 말: 뒤 단어들을 밀어 둔다
        for k in 4..ws.len() { ws[k].start += 0.8; ws[k].end += 0.8; }
        let mut ov = Overrides::new();
        for a in 0..ws.len() - 1 { word_trim::cut_gap(&mut ws, &mut ov, a, a + 1, 0.04); }
        // 사용자가 컷 자리를 앞 단어 안으로 당겨 둔 값 (34번 자막의 s:대단해 = '그리' 안)
        let (s3, e3) = (ws[3].start, ws[3].end);
        ov.insert("e:3".into(), s3 + 0.1);
        ov.insert("s:4".into(), (s3 + e3) / 2.0);
        ov.insert("e:5".into(), ws[6].start + 0.2);
        (ws, ov)
    };
    let mut cases = 0;
    let (n, _) = base();
    for i in 0..n.len() {
        for frac in [0.2, 0.5, 0.8] {
            for text_first in [true, false] {
                for del_blank in [true, false] {
                    let (mut ws, mut ov) = base();
                    let t = ws[i].start + (ws[i].end - ws[i].start) * frac;
                    let mut order = None;
                    word_trim::split(&mut ws, &mut ov, &mut order, i, t, text_first).expect("나누기");
                    let blank_i = if text_first { i + 1 } else { i };
                    // 빈 조각을 지우거나, 글자 조각을 지우고 빈 조각도 지운다
                    word_trim::set_del(&mut ws, &mut ov, &st(), blank_i, true);
                    if !del_blank { let other = if text_first { i } else { i + 1 }; ws[other].del = true; }
                    let segs = segs_of(&ws, &ov, None);
                    for d in ws.iter().filter(|d| d.del && d.text.is_empty()) {
                        for &(a, b) in &segs { assert!(b <= d.start + 1e-9 || a >= d.end - 1e-9, "단어 {i} {frac} {text_first} {del_blank}: 지운 빈 조각 [{:.3},{:.3}] 이 구간 [{a:.3},{b:.3}] 에 듦 {segs:?}", d.start, d.end); }
                    }
                    for p in segs.windows(2) { assert!(p[0].1 <= p[1].0 + 1e-9, "구간이 겹치거나 거꾸로: {segs:?}"); }
                    cases += 1;
                }
            }
        }
    }
    assert_eq!(cases, n.len() * 12);
}

fn gap(mut w: Word) -> Word { w.cut_before = true; w.extra.insert("gapCut".into(), serde_json::json!(true)); w }

/// 재현(같은 261213 설교): 자동 정리가 '황당하고 ✂ 마음' 사이 무음을 자르며 s:마음 = 102.351 을 넣었다 (인식 시각이 어긋나 무음이 '황당하고' 안에 있음).
/// 그 뒤 '황당하고'를 지웠는데 값이 남아, 지운 '황당하고'가 0.85초 그대로 들렸다
#[test]
fn deleting_a_word_after_gap_cut_removes_its_sound() {
    let mut ws = vec![w(154, "잃어버리고", 101.16, 102.06, false), w(155, "황당하고", 102.06, 103.2, false), gap(w(156, "마음", 103.2, 103.74, false)), gap(w(157, "아픈", 103.74, 104.1, false))];
    let ov: Overrides = [("e:155", 102.151), ("s:156", 102.351), ("e:156", 103.234), ("s:157", 103.363)].into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    let before = segs_of(&ws, &ov, None);
    assert!(near(before[1].0, 102.351), "둘 다 남아 있으면 정리한 자리 그대로 {before:?}");
    ws[1].del = true;
    no_deleted_audio(&ws, &segs_of(&ws, &ov, None));
    // 되살리면 정리한 자리로 돌아온다 (값을 지우지 않는다)
    ws[1].del = false;
    assert!(same(&segs_of(&ws, &ov, None), &before));
    // 지운 뒤 사용자가 미세 조정에서 직접 정한 값은 지운 말 안이어도 그대로 (인식 시각이 틀린 곳을 살리는 길)
    ws[1].del = true;
    sermon_shorts::word_trim::own_cut(&mut ws, 2);
    assert!(near(segs_of(&ws, &ov, None)[1].0, 102.351));
}

/// 끝 쪽도 같다: 뒤 단어를 지우기 전에 넣은 끝 값, 뒤 묶음 끝을 지나 그 뒤 지운 말까지 늘어난 끝 값
#[test]
fn stale_end_override_does_not_reach_forward_into_deleted_word() {
    let mut ws = vec![w(0, "가", 1.0, 1.5, false), gap(w(1, "나", 1.6, 2.4, false)), w(2, "다", 3.0, 3.5, false)];
    let ov: Overrides = [("e:0".to_string(), 1.9), ("s:1".to_string(), 1.95)].into_iter().collect();
    ws[1].del = true;
    no_deleted_audio(&ws, &segs_of(&ws, &ov, None));
    let ws = vec![w(0, "가", 1.0, 1.5, false), gap(w(1, "나", 1.5, 1.8, false)), w(2, "음", 1.85, 2.4, true), w(3, "다", 3.0, 3.5, false)];
    let ov: Overrides = [("e:0".to_string(), 2.2)].into_iter().collect();
    no_deleted_audio(&ws, &segs_of(&ws, &ov, None));
}

/// 자동 정리(실제 plan_gap_cuts)로 공백을 자른 뒤 이어진 단어 몇 개를 지우는 모든 경우: 무음이 단어 안 어디에 있든 지운 말은 남지 않는다
#[test]
fn tidy_then_delete_any_run_never_leaks() {
    use sermon_shorts::tidy::{plan_gap_cuts, Silence};
    let mut cases = 0;
    for shift in [-0.3, -0.1, 0.0, 0.1, 0.3] {
        let mut ws: Vec<Word> = (0..8).map(|i| w(i, "말", 10.0 + i as f64 * 0.8, 10.8 + i as f64 * 0.8, false)).collect();
        let sil: Vec<Silence> = (1..8).map(|i| { let c = 10.0 + i as f64 * 0.8 + shift; Silence { start: c - 0.15, end: c + 0.15 } }).collect();
        let segs = edl::build_segments(&ws, &st(), &Overrides::new(), Some(1000.0), None);
        let plan = plan_gap_cuts(&ws, &segs, &sil, 0.05, 0.07, 0.08);
        assert!(plan.cuts >= 6);
        for &i in &plan.cut_before { ws[i] = gap(ws[i].clone()); }
        for a in 0..8 { for b in a + 1..=8 {
            let mut x = ws.clone();
            for d in &mut x[a..b] { d.del = true; }
            no_deleted_audio(&x, &segs_of(&x, &plan.overrides, None));
            cases += 1;
        } }
    }
    assert_eq!(cases, 5 * 36);
}
