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
