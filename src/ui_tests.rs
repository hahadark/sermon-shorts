//! 자동 시험 (--test 이름 --report 경로): 재생 끊김, 편집 흐름, 칸 순서, 화면 찍기
use crate::*;
use crate::ui_import::Dlg;

impl App {
    pub(crate) fn run_test(&mut self, ctx: &egui::Context) {
        let Some(mut test) = self.test.take() else { return };
        let t = &mut test;
        // 시험이 어디서 멈췄는지 보기: SS_TEST_DEBUG_DIR 이 있으면 20초마다 앱 화면을 step_<단계>_<초>.png 로
        if let Ok(d) = std::env::var("SS_TEST_DEBUG_DIR") {
            use std::sync::atomic::{AtomicU64, Ordering};
            static LAST: AtomicU64 = AtomicU64::new(0);
            static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
            let secs = START.get_or_init(Instant::now).elapsed().as_secs();
            if secs >= LAST.load(Ordering::Relaxed) + 20 { LAST.store(secs, Ordering::Relaxed); shot(ctx, Some(PathBuf::from(d).join(format!("step_{}_{secs:04}.png", t.step))), false); }
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
        match (t.name.as_str(), t.step) {
            ("skipgap", 0) => {
                let mut last = self.project.words.first().map(|w| w.start).unwrap_or(0.0);
                for w in self.project.words.iter_mut() { if w.start - last > 3.0 { w.del = true; if w.end - last > 3.6 { last = w.end; } } }
                self.edited = true; self.recompute();
                self.player.seek(0.0); self.player.play();
                t.t0 = Instant::now(); t.step = 1;
            }
            ("skipgap", 1) if t.t0.elapsed().as_secs_f64() > 20.0 => {
                self.player.stop();
                let mut s: Vec<f64> = t.log.windows(2).map(|w| (w[1].0 - w[0].0) * 1000.0).collect();
                s.sort_by(|a, b| a.partial_cmp(b).unwrap());
                let q = |p: f64| s.get(((s.len() as f64 - 1.0) * p) as usize).copied().unwrap_or(0.0);
                let r = serde_json::json!({ "segments": self.segs.len(), "fps": t.log.len() as f64 / 20.0, "frameGapMs": { "median": q(0.5), "p95": q(0.95), "max": s.last().copied().unwrap_or(0.0) }, "underruns": self.player.underruns() });
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&r).unwrap()); }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 9;
            }
            // 편집 흐름: 지우기 → 되돌리기 → 다시 → 자막 고치기 → 저장 → 다시 열어 비교
            ("editflow", 0) if t.t0.elapsed().as_secs_f64() > 3.0 => {
                let mut r = serde_json::Map::new();
                let dur = |a: &App| a.segs.iter().map(|s| s.end - s.start).sum::<f64>();
                let key = |a: &App| serde_json::to_string(&a.project.words).unwrap_or_default();
                let (n0, d0, k0) = (self.lines.len(), dur(self), key(self));
                let b0 = self.blocks.iter().find(|b| b.line.is_some()).map(|b| (b.from, b.to)).unwrap();
                self.toggle_words(b0.0, b0.1, true); self.recompute();
                let (n1, d1, k1) = (self.lines.len(), dur(self), key(self));
                r.insert("delete".into(), serde_json::json!({ "linesBefore": n0, "linesAfter": n1, "durBefore": d0, "durAfter": d1, "ok": n1 + 1 == n0 && d1 < d0 }));
                self.undo(); self.recompute();
                r.insert("undo".into(), serde_json::json!({ "ok": key(self) == k0 && self.lines.len() == n0 }));
                self.redo(); self.recompute();
                r.insert("redo".into(), serde_json::json!({ "ok": key(self) == k1 }));
                self.undo(); self.recompute();
                let line = self.lines[1].clone();
                let want = format!("{} 고침", line.text);
                self.project.words = caption_edit::apply(&self.project.words, &line, &want); self.commit(); self.recompute();
                r.insert("editLine".into(), serde_json::json!({ "want": want, "got": self.lines[1].text, "ok": self.lines[1].text == want }));
                let deleted_before = self.project.words.iter().filter(|w| w.del).count();
                if let Some(rep) = &t.report {
                    let sp = std::path::Path::new(rep).with_extension("sshorts");
                    self.project_path = Some(sp.clone()); self.save_project(false);
                    match Project::load(&sp) {
                        Ok(p2) => {
                            let same = serde_json::to_string(&p2.words).ok() == serde_json::to_string(&self.project.words).ok() && p2.order == self.project.order && p2.overrides == self.project.overrides;
                            let l2 = edl::build_lines(&p2.words, &self.final_segments(&p2.words, &p2.settings, &p2.overrides, p2.order.as_deref()), &p2.settings);
                            r.insert("saveReload".into(), serde_json::json!({ "file": sp, "deleted": deleted_before, "ok": same && !self.unsaved && l2.len() == self.lines.len() && l2[1].text == want }));
                        }
                        Err(e) => { r.insert("saveReload".into(), serde_json::json!({ "error": e.to_string(), "ok": false })); }
                    }
                    let all = r.values().all(|v| v["ok"].as_bool() == Some(true));
                    r.insert("pass".into(), all.into());
                    let _ = std::fs::write(rep, serde_json::to_string_pretty(&serde_json::Value::Object(r)).unwrap());
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 9;
            }            // 칸 순서: 첫 칸을 한 칸 아래로 → 줄 순서 확인 → 맨 위 칸 위로(안 움직임) → 되돌리기·다시 → 저장·다시 열기
            ("reorder", 0) if t.t0.elapsed().as_secs_f64() > 3.0 => {
                let mut r = serde_json::Map::new();
                let texts = |a: &App| a.blocks.iter().filter_map(|b| b.line.map(|li| a.lines[li].text.clone())).collect::<Vec<_>>();
                let o0 = self.project.order.clone(); let t0 = texts(self);
                let first = self.blocks.iter().position(|b| b.line.is_some()).unwrap();
                let moved = self.step_block(first, 1);
                let t1 = texts(self);
                let mut want = t0.clone(); want.swap(0, 1);
                r.insert("down".into(), serde_json::json!({ "moved": moved, "before": &t0[..3], "after": &t1[..3], "ok": moved && t1 == want }));
                let first2 = self.blocks.iter().position(|b| b.line.is_some()).unwrap();
                r.insert("topUp".into(), serde_json::json!({ "ok": !self.step_block(first2, -1) }));
                let dur_moved: f64 = self.segs.iter().map(|s| s.end - s.start).sum();
                self.undo(); self.recompute();
                r.insert("undo".into(), serde_json::json!({ "ok": self.project.order == o0 && texts(self) == t0 }));
                self.redo(); self.recompute();
                let dur_redo: f64 = self.segs.iter().map(|s| s.end - s.start).sum();
                r.insert("redo".into(), serde_json::json!({ "ok": texts(self) == want && (dur_redo - dur_moved).abs() < 1e-6 }));
                if let Some(rep) = &t.report {
                    let sp = std::path::Path::new(rep).with_extension("sshorts");
                    self.project_path = Some(sp.clone()); self.save_project(false);
                    let ok = Project::load(&sp).map(|p2| p2.order == self.project.order).unwrap_or(false);
                    r.insert("saveReload".into(), serde_json::json!({ "order": self.project.order, "ok": ok }));
                    let all = r.values().all(|v| v["ok"].as_bool() == Some(true));
                    r.insert("pass".into(), all.into());
                    let _ = std::fs::write(rep, serde_json::to_string_pretty(&serde_json::Value::Object(r)).unwrap());
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 9;
            }
            // 라이선스 정보 창: 열고 → 화면 찍기, 문서가 실제로 있는지 보고
            ("licenses", 0) if t.t0.elapsed().as_secs_f64() > 3.0 => { self.open_licenses(); t.step = 1; t.t0 = Instant::now(); }
            ("licenses", 1) if t.t0.elapsed().as_secs_f64() > 1.5 => {
                let d = sermon_shorts::licenses_dir();
                let files: Vec<_> = crate::ui_licenses::DOCS.iter().map(|(n, _)| json!({ "name": n, "exists": d.as_ref().map(|d| d.join(n).is_file()).unwrap_or(false) })).collect();
                let all = d.is_some() && files.iter().all(|f| f["exists"].as_bool() == Some(true));
                if let Some(p) = &t.report { let _ = std::fs::write(p.with_extension("json"), serde_json::to_string_pretty(&json!({ "open": self.licenses_open, "dir": d.map(|d| d.display().to_string()), "files": files, "pass": all && self.licenses_open })).unwrap()); }
                shot(ctx, t.report.clone(), true); t.step = 9;
            }
            // 디자인 화면 찍기: 제목·구절을 넣고 자막이 나오는 곳으로 → 찍기 → (SS_SHOT2 가 있으면) 설정 열고 칸 체크·단어 고르고 한 번 더
            ("uishot", 0) if t.t0.elapsed().as_secs_f64() > 3.0 => {
                self.title = "오늘의 말씀 / 하나님 중심의 *기도*".into();
                self.verse = "마태복음 6:13".into();
                self.player.seek_src(std::env::var("SS_SHOT_AT").ok().and_then(|v| v.parse().ok()).unwrap_or(13.0));
                t.step = 1; t.t0 = Instant::now();
            }
            ("uishot", 1) if t.t0.elapsed().as_secs_f64() > 3.0 => {
                let second = std::env::var("SS_SHOT2").ok();
                shot(ctx, t.report.clone(), second.is_none());
                t.step = if second.is_some() { 2 } else { 9 }; t.t0 = Instant::now();
            }
            ("uishot", 2) if t.t0.elapsed().as_secs_f64() > 1.5 => {
                self.cap_settings_open = true;
                if let Some(b) = self.blocks.iter().find(|b| b.line.is_some()).cloned() { for i in b.from..b.to { let w = &self.project.words[i]; if !w.del { self.checked.insert(w.id); } } }
                if let Some(b) = self.blocks.iter().filter(|b| b.line.is_some()).nth(2).cloned() { self.sel_anchor = Some(b.from); self.caret = (b.from + 2).min(b.to); self.selection = Some((b.from, self.caret)); }
                t.step = 3; t.t0 = Instant::now();
            }
            ("uishot", 3) if t.t0.elapsed().as_secs_f64() > 2.0 => {
                shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), true);
                t.step = 9;
            }            // 자동 정리: 실제 소리로 군말·공백 정리 → 결과 확인 → Ctrl+Z 한 번에 처음대로
            ("tidyflow", 0) if t.t0.elapsed().as_secs_f64() > 3.0 => {
                t.log = vec![(edl::segments_duration(&self.segs), self.segs.len() as f64)];
                self.test_words = serde_json::to_string(&self.project.words).unwrap_or_default();
                self.cmd_tidy();
                t.step = 1; t.t0 = Instant::now();
            }
            ("tidyflow", 1) if self.tidy.is_none() => {
                let (d0, n0) = t.log[0];
                let d1 = edl::segments_duration(&self.segs);
                let gap_cuts = self.project.words.iter().filter(|w| w.extra.get("gapCut").is_some()).count();
                let fillers = self.project.words.iter().filter(|w| w.del && sermon_shorts::tidy::is_filler(&w.text)).count();
                if let Ok(p) = std::env::var("SS_TIDY_DUMP") {
                    let del: Vec<i64> = self.project.words.iter().filter(|w| w.del).map(|w| w.id).collect();
                    let cb: Vec<usize> = self.project.words.iter().enumerate().filter(|(_, w)| w.extra.get("gapCut").is_some()).map(|(i, _)| i).collect();
                    let _ = std::fs::write(p, serde_json::to_string_pretty(&json!({ "del": del, "cutBefore": cb, "overrides": self.project.overrides, "durAfter": d1, "segsAfter": self.segs.len() })).unwrap());
                }
                self.undo(); self.recompute();
                let undone = serde_json::to_string(&self.project.words).unwrap_or_default() == self.test_words;
                let r = json!({ "secs": t.t0.elapsed().as_secs_f64(), "durBefore": d0, "durAfter": d1, "segsBefore": n0, "segsAfter": self.final_segments(&self.project.words, &self.project.settings, &self.project.overrides, self.project.order.as_deref()).len(), "gapCuts": gap_cuts, "fillers": fillers, "undo": undone, "pass": undone && d1 < d0 && gap_cuts > 0 });
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&r).unwrap()); }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 9;
            }            // 자막 나누기·합치기 (Electron caption-split 시험과 같은 순서)
            ("splitflow", 0) if t.t0.elapsed().as_secs_f64() > 3.0 => {
                let mut r = serde_json::Map::new();
                let mut ok_all = true;
                let mut chk = |name: &str, ok: bool, extra: Value| { ok_all &= ok; r.insert(name.into(), json!({ "ok": ok, "extra": extra })); };
                let n0 = self.lines.len();
                // 1) 단어 사이
                let li = self.lines.iter().position(|l| l.text.split(' ').count() >= 3).unwrap();
                let before = self.lines[li].text.clone();
                let third = before.chars().count() / 3;
                let cut = before.char_indices().map(|(i, _)| i).enumerate().filter(|(_, b)| before[*b..].starts_with(' ')).map(|(ci, _)| ci).find(|ci| *ci >= third).unwrap();
                self.split_line(li, before.clone(), cut);
                let left: String = before.chars().take(cut).collect(); let right: String = before.chars().skip(cut).collect();
                chk("자막이 하나 늘었다", self.lines.len() == n0 + 1, json!([n0, self.lines.len()]));
                chk("앞 자막", self.lines[li].text == left.trim(), json!(self.lines[li].text));
                chk("뒤 자막", self.lines[li + 1].text == right.trim(), json!(self.lines[li + 1].text));
                chk("커서가 뒤 자막 맨 앞으로", self.focus_line.is_some_and(|(a, c)| c == 0 && self.lines[li + 1].parts.first().is_some_and(|p| p.id == a.id && p.from == a.from)), json!(null));
                self.focus_line = None;
                // 2) 단어 가운데
                let li2 = self.lines.iter().position(|l| l.text.split(' ').any(|tk| tk.chars().count() >= 4)).unwrap();
                let v2 = self.lines[li2].text.clone();
                let tok = v2.split(' ').find(|tk| tk.chars().count() >= 4).unwrap().to_string();
                let at = v2[..v2.find(&tok).unwrap()].chars().count() + 2;
                let n1 = self.lines.len();
                self.split_line(li2, v2.clone(), at);
                chk("단어 가운데 앞", self.lines[li2].text == v2.chars().take(at).collect::<String>().trim(), json!(self.lines[li2].text));
                chk("단어 가운데 뒤", self.lines[li2 + 1].text == v2.chars().skip(at).collect::<String>().trim(), json!(self.lines[li2 + 1].text));
                chk("단어에 나눈 자리 기록", self.project.words.iter().any(|w| w.caption_splits.as_ref().is_some_and(|v| !v.is_empty())), json!(null));
                // 3) 맨 끝 Enter: 다음 자막으로
                let n2 = self.lines.len(); let e = self.lines[li2 + 1].text.clone();
                self.split_line(li2 + 1, e.clone(), e.chars().count());
                chk("맨 끝은 다음 칸으로", self.lines.len() == n2 && self.focus_line.is_some_and(|(a, _)| self.lines[li2 + 2].parts.first().is_some_and(|p| p.id == a.id && p.from == a.from)), json!(n1));
                self.focus_line = None;
                // 4) 되돌리기 두 번 → 처음 개수
                self.undo(); self.recompute(); self.undo(); self.recompute();
                chk("되돌리기", self.lines.len() == n0, json!([self.lines.len(), n0]));
                // 5) 다시 → SRT 에 나뉜 자막
                self.redo(); self.recompute();
                let srt = edl::to_srt(&self.lines);
                chk("SRT 에 나뉜 자막", srt.contains(&format!("\n{}\n", right.trim())), json!(null));
                // 6) 합치기 → 수동 병합 → 글자 수대로 다시
                let n3 = self.lines.len();
                self.merge_lines(li + 1, true, None);
                let merged = self.lines.iter().find(|l| l.manual_merge).cloned();
                chk("합치기", self.lines.len() == n3 - 1 && merged.as_ref().is_some_and(|m| m.text == before), json!(merged.as_ref().map(|m| m.text.clone())));
                if let Some(m) = merged { let words = sermon_shorts::caption_edit::unmerge(&self.project.words, &m); self.project.words = words; self.commit(); self.recompute(); }
                chk("글자 수대로 다시 나누기", !self.lines.iter().any(|l| l.manual_merge), json!(null));
                r.insert("pass".into(), ok_all.into());
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&Value::Object(r)).unwrap()); }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 9;
            }            // 시작·끝 미세 조정: 열기 → 소리 받기 → 찍기 → 밀기·원래대로·무음 맞추기·되돌리기·다음 자막
            // 출력 자막 합치기를 실제 키로: 출력 자막 칸을 눌러 Home → Backspace(위와 합치기) → End → Delete(아래와 합치기) → 저장·다시 열기 → 되돌리기.
            // STT 원문·단어 시각·영상 구간은 그대로, 합친 줄은 앞 줄 시작부터 뒤 줄 끝까지
            ("mergekeys", 0) if t.t0.elapsed().as_secs_f64() > 3.0 => {
                let li = 2usize.min(self.lines.len().saturating_sub(3));
                let snap = |a: &App| json!({ "lines": a.lines.len(), "stt": a.project.words.iter().map(sermon_shorts::caption_edit::source_text).collect::<Vec<_>>(), "times": a.project.words.iter().map(|w| [w.start, w.end]).collect::<Vec<_>>(), "segs": a.segs.iter().map(|s| [s.start, s.end]).collect::<Vec<_>>(), "texts": a.lines.iter().map(|l| l.text.clone()).collect::<Vec<_>>(), "spans": a.lines.iter().map(|l| [l.out_start, l.out_end]).collect::<Vec<_>>() });
                self.test_words = json!({ "li": li, "before": snap(self) }).to_string();
                let from = self.blocks.iter().find(|b| b.line == Some(li)).map(|b| b.from);
                if let Some(r) = from.and_then(|f| self.out_rects.iter().find(|(x, _)| *x == f).map(|x| x.1)) {
                    self.t_click(r.center(), egui::Modifiers::NONE);
                    self.t_key(egui::Key::Home, egui::Modifiers::NONE);
                    self.t_key(egui::Key::Backspace, egui::Modifiers::NONE);
                }
                t.step = 1; t.t0 = Instant::now();
            }
            ("mergekeys", 1) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.8 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let li = info["li"].as_u64().unwrap() as usize;
                let b = info["before"].clone();
                let (pt, ct) = (b["texts"][li - 1].as_str().unwrap().to_string(), b["texts"][li].as_str().unwrap().to_string());
                let m = self.lines.get(li - 1).cloned();
                let stt: Vec<String> = self.project.words.iter().map(sermon_shorts::caption_edit::source_text).collect();
                let times: Vec<[f64; 2]> = self.project.words.iter().map(|w| [w.start, w.end]).collect();
                let segs: Vec<[f64; 2]> = self.segs.iter().map(|s| [s.start, s.end]).collect();
                info["upDbg"] = json!({ "pt": pt, "ct": ct, "sttSame": json!(stt) == b["stt"], "timesSame": json!(times) == b["times"], "segsSame": json!(segs) == b["segs"], "spanA": b["spans"][li - 1][0], "spanB": b["spans"][li][1] });
                info["up"] = json!({
                    "lines": self.lines.len(), "text": m.as_ref().map(|l| l.text.clone()), "manual": m.as_ref().map(|l| l.manual_merge),
                    "span": m.as_ref().map(|l| [l.out_start, l.out_end]), "caret": self.focus_line.map(|(_, c)| c),
                    "ok": self.lines.len() + 1 == b["lines"].as_u64().unwrap() as usize
                        && m.as_ref().is_some_and(|l| l.manual_merge && (l.text == format!("{pt} {ct}") || l.text == format!("{pt}{ct}")) && (l.out_start - b["spans"][li - 1][0].as_f64().unwrap()).abs() < 1e-6 && (l.out_end - b["spans"][li][1].as_f64().unwrap()).abs() < 1e-6)
                        && json!(stt) == b["stt"] && json!(times) == b["times"] && json!(segs) == b["segs"],
                });
                shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false);
                self.test_words = info.to_string();
                t.step = 2; t.t0 = Instant::now();
            }
            ("mergekeys", 2) if t.t0.elapsed().as_secs_f64() > 0.8 => {
                // 합친 줄 끝에서 Delete: 아래 줄과 합치기
                let info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let li = info["li"].as_u64().unwrap() as usize - 1;
                self.focus_line = None;
                let from = self.blocks.iter().find(|b| b.line == Some(li)).map(|b| b.from);
                if let Some(r) = from.and_then(|f| self.out_rects.iter().find(|(x, _)| *x == f).map(|x| x.1)) {
                    self.t_click(r.center(), egui::Modifiers::NONE);
                    self.t_key(egui::Key::End, egui::Modifiers::NONE);
                    self.t_key(egui::Key::Delete, egui::Modifiers::NONE);
                }
                t.step = 3; t.t0 = Instant::now();
            }
            ("mergekeys", 3) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.8 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let li = info["li"].as_u64().unwrap() as usize;
                let b = info["before"].clone();
                let want: String = [li - 1, li, li + 1].iter().map(|k| b["texts"][*k].as_str().unwrap().replace(' ', "")).collect();
                let m = self.lines.get(li - 1).cloned();
                let stt: Vec<String> = self.project.words.iter().map(sermon_shorts::caption_edit::source_text).collect();
                info["downDbg"] = json!({ "want": want, "sttSame": json!(stt) == b["stt"] });
                info["down"] = json!({
                    "lines": self.lines.len(), "text": m.as_ref().map(|l| l.text.clone()), "span": m.as_ref().map(|l| [l.out_start, l.out_end]),
                    "ok": self.lines.len() + 2 == b["lines"].as_u64().unwrap() as usize
                        && m.as_ref().is_some_and(|l| l.manual_merge && l.text.replace(' ', "") == want && (l.out_start - b["spans"][li - 1][0].as_f64().unwrap()).abs() < 1e-6 && (l.out_end - b["spans"][li + 1][1].as_f64().unwrap()).abs() < 1e-6)
                        && json!(stt) == b["stt"],
                });
                shot(ctx, std::env::var("SS_SHOT3").ok().map(PathBuf::from), false);
                // SRT 에 합친 줄 한 개
                let srt = edl::to_srt(&self.lines);
                info["srt"] = json!({ "ok": m.as_ref().is_some_and(|l| srt.contains(&format!("\n{}\n", l.text))) });
                // 저장 → 다시 열기: 합친 기록(captionMerges)이 남는다
                if let Some(rep) = &t.report {
                    let sp = std::path::Path::new(rep).with_extension("sshorts");
                    self.project_path = Some(sp.clone()); self.save_project(false);
                    let ok = Project::load(&sp).ok().is_some_and(|p2| {
                        let l2 = edl::build_lines(&p2.words, &self.final_segments(&p2.words, &p2.settings, &p2.overrides, p2.order.as_deref()), &p2.settings);
                        l2.len() == self.lines.len() && l2.get(li - 1).is_some_and(|l| Some(&l.text) == m.as_ref().map(|x| &x.text) && l.manual_merge)
                    });
                    info["saveReload"] = json!({ "ok": ok });
                }
                // 되돌리기 두 번 → 처음 그대로
                self.focus_line = None;
                self.undo(); self.recompute(); self.undo(); self.recompute();
                let texts: Vec<String> = self.lines.iter().map(|l| l.text.clone()).collect();
                info["undo"] = json!({ "ok": json!(texts) == b["texts"] });
                let pass = ["up", "down", "srt", "saveReload", "undo"].iter().all(|k| info[*k]["ok"] == true);
                info["pass"] = json!(pass);
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 9;
            }
            // 배경음악 목록의 ▶ 를 실제로 눌러: 듣기 → 다시 누르면 멈춤(자리 그대로) → 다시 누르면 그 자리부터 → 다른 곡 ▶ 는 앞 곡을 멈추고 → 창 닫으면 멈춤
            ("bgmplay", 0) if t.t0.elapsed().as_secs_f64() > 3.0 => { self.design_tab = DesignTab::Music; self.open_bgm_lib(); t.step = 1; t.t0 = Instant::now(); }
            ("bgmplay", 1) if t.t0.elapsed().as_secs_f64() > 1.0 => {
                let first = self.bgm.play_rects.first().cloned();
                if let Some(r) = self.t_stable("bgmplay1", first.as_ref().map(|x| x.1)) {
                    let id = first.unwrap().0;
                    self.test_words = json!({ "id": id }).to_string();
                    self.t_click(r.center(), egui::Modifiers::NONE);
                    t.step = 2; t.t0 = Instant::now();
                } else if t.t0.elapsed().as_secs_f64() > 20.0 { self.test_words = json!({ "noRows": true }).to_string(); t.step = 7; }
            }
            ("bgmplay", 2) => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let id = info["id"].as_str().unwrap_or("").to_string();
                let (loading, on) = self.listening(&id);
                if loading && info["sawLoading"].is_null() { info["sawLoading"] = json!(true); self.test_words = info.to_string(); }
                let pos = self.bgm.listen.as_ref().map(|l| l.player.src_now()).unwrap_or(0.0);
                if on && info["startSecs"].is_null() { info["startSecs"] = json!(t.t0.elapsed().as_secs_f64()); self.test_words = info.to_string(); }
                if (on && pos > 1.5) || t.t0.elapsed().as_secs_f64() > 60.0 {
                    info["play"] = json!({ "on": on, "pos": pos, "secs": t.t0.elapsed().as_secs_f64(), "toast": self.toast.as_ref().map(|x| x.0.clone()), "ok": on && pos > 1.5 });
                    shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false);
                    if let Some(r) = self.bgm.play_rects.iter().find(|x| x.0 == id).map(|x| x.1) { self.t_click(r.center(), egui::Modifiers::NONE); }
                    self.test_words = info.to_string();
                    t.step = 3; t.t0 = Instant::now();
                }
            }
            ("bgmplay", 3) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.5 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let id = info["id"].as_str().unwrap_or("").to_string();
                let (_, on) = self.listening(&id);
                info["pause"] = json!({ "on": on, "pos": self.bgm.listen.as_ref().map(|l| l.player.src_now()) });
                self.test_words = info.to_string();
                t.step = 4; t.t0 = Instant::now();
            }
            ("bgmplay", 4) if t.t0.elapsed().as_secs_f64() > 1.5 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let id = info["id"].as_str().unwrap_or("").to_string();
                let (_, on) = self.listening(&id);
                let p0 = info["pause"]["pos"].as_f64().unwrap_or(-1.0);
                let p1 = self.bgm.listen.as_ref().map(|l| l.player.src_now()).unwrap_or(-2.0);
                info["pause"]["later"] = json!(p1);
                info["pause"]["ok"] = json!(info["pause"]["on"] == false && !on && (p1 - p0).abs() < 0.05 && p0 >= info["play"]["pos"].as_f64().unwrap_or(0.0) - 0.05);
                shot(ctx, std::env::var("SS_SHOT3").ok().map(PathBuf::from), false);
                if let Some(r) = self.bgm.play_rects.iter().find(|x| x.0 == id).map(|x| x.1) { self.t_click(r.center(), egui::Modifiers::NONE); }
                self.test_words = info.to_string();
                t.step = 5; t.t0 = Instant::now();
            }
            ("bgmplay", 5) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 1.5 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let id = info["id"].as_str().unwrap_or("").to_string();
                let (_, on) = self.listening(&id);
                let p0 = info["pause"]["pos"].as_f64().unwrap_or(0.0);
                let p = self.bgm.listen.as_ref().map(|l| l.player.src_now()).unwrap_or(0.0);
                info["resume"] = json!({ "on": on, "pos": p, "local": self.bgm.listen.as_ref().map(|l| !l.src_is_url()), "ok": on && p > p0 + 0.3 && p < p0 + 4.0 });
                // 다른 곡 ▶
                let other = self.bgm.play_rects.iter().find(|x| x.0 != id).cloned();
                if let Some((oid, r)) = other { info["other"] = json!({ "id": oid }); self.t_click(r.center(), egui::Modifiers::NONE); }
                self.test_words = info.to_string();
                t.step = 6; t.t0 = Instant::now();
            }
            ("bgmplay", 6) => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let (id, oid) = (info["id"].as_str().unwrap_or("").to_string(), info["other"]["id"].as_str().unwrap_or("").to_string());
                let (_, on2) = self.listening(&oid);
                if on2 || t.t0.elapsed().as_secs_f64() > 60.0 {
                    let (l1, on1) = self.listening(&id);
                    info["other"]["secs"] = json!(t.t0.elapsed().as_secs_f64());
                    info["other"]["ok"] = json!(on2 && !on1 && !l1);
                    self.t_key(egui::Key::Escape, egui::Modifiers::NONE);
                    self.test_words = info.to_string();
                    t.step = 7; t.t0 = Instant::now();
                }
            }
            ("bgmplay", 7) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.5 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["close"] = json!({ "ok": self.bgm.lib.is_none() && self.bgm.listen.is_none() });
                let pass = ["play", "pause", "resume", "other", "close"].iter().all(|k| info[*k]["ok"] == true);
                info["pass"] = json!(pass);
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 9;
            }
            ("trimflow", 0) if t.t0.elapsed().as_secs_f64() > 3.0 => {
                let b = self.blocks.iter().filter(|b| b.line.is_some()).nth(2).cloned().unwrap();
                self.open_fine(b.from, b.to - 1);
                t.step = 1; t.t0 = Instant::now();
            }
            ("trimflow", 1) if self.trim.as_ref().is_some_and(|x| x.pcm.is_some()) && t.t0.elapsed().as_secs_f64() > 1.0 => {
                shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false);
                t.step = 2; t.t0 = Instant::now();
            }
            ("trimflow", 2) if t.t0.elapsed().as_secs_f64() > 1.5 => {
                let mut r = serde_json::Map::new();
                let mut all = true;
                let mut chk = |n: &str, ok: bool, v: Value| { all &= ok; r.insert(n.into(), json!({ "ok": ok, "v": v })); };
                let seg_of = |a: &App| { let id = a.project.words[a.trim.as_ref().unwrap().idx_b].id; a.segs.iter().find(|s| s.first_word_id == id).map(|s| s.start) };
                let s0 = seg_of(self);
                let words0 = serde_json::to_string(&self.project.words).unwrap();
                let ov0 = self.project.overrides.clone();
                if let Some(x) = &mut self.trim { x.active = 'B'; }
                self.nudge(0.05);
                let s1 = seg_of(self);
                chk("시작 0.05초 밀기", matches!((s0, s1), (Some(a), Some(b)) if (b - a - 0.05).abs() < 0.002) || (self.b_start() - self.trim.as_ref().unwrap().center_b - 0.05).abs() < 1e-9, json!([s0, s1, self.b_start()]));
                self.reset_trim();
                chk("원래대로", self.project.overrides == ov0, json!(self.project.overrides.len()));
                self.snap_trim("silence");
                let snapped = self.b_start();
                chk("무음에 맞추기", (snapped - self.trim.as_ref().unwrap().center_b).abs() <= 0.16, json!(snapped));
                self.undo(); self.recompute(); self.undo(); self.recompute(); self.undo(); self.recompute();
                chk("되돌리기", serde_json::to_string(&self.project.words).unwrap() == words0 && self.project.overrides == ov0, json!(null));
                let before = self.trim.as_ref().unwrap().idx_b;
                self.step_trim(1);
                chk("다음 자막", self.trim.as_ref().is_some_and(|x| x.idx_b > before), json!([before, self.trim.as_ref().map(|x| x.idx_b)]));
                r.insert("pass".into(), all.into());
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&Value::Object(r)).unwrap()); }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 9;
            }            // 단어별 조정: 칸 끝 단어 다음 말을 지우고 미세 조정 열기 → 단어 막대 누르기 → 끝 손잡이를 실제 마우스로 끌기 → 단어 시각·구간 변화 → Ctrl+Z → Ctrl+Y → 저장·다시 열기
            ("wordtrim", 0) if t.t0.elapsed().as_secs_f64() > 3.0 => {
                let b = self.blocks.iter().filter(|b| b.line.is_some()).nth(2).cloned().unwrap();
                let li = (b.from..b.to).rev().find(|&k| !self.project.words[k].del).unwrap();
                // 칸 끝 단어 다음 말을 지운다 (지운 말 경계 조정이 구간에 따라오는지 보려고)
                if li + 1 < self.project.words.len() && !self.project.words[li + 1].del { self.toggle_words(li + 1, li + 2, true); self.recompute(); }
                self.open_fine(b.from, li);
                self.test_words = json!({ "li": li, "hist0": self.hist_at }).to_string();
                t.step = 1; t.t0 = Instant::now();
            }
            ("wordtrim", 1) if self.trim.as_ref().is_some_and(|x| x.wpcm.is_some() && !x.wrects.is_empty()) && t.t0.elapsed().as_secs_f64() > 1.0 => {
                let info: Value = serde_json::from_str(&self.test_words).unwrap();
                let li = info["li"].as_u64().unwrap() as usize;
                let bar = self.trim.as_ref().unwrap().wrects.iter().find(|(i, _)| *i == li).map(|x| x.1);
                if self.t_stable("wordbar", bar).is_none() { return self.test = Some(test); }
                self.t_click(bar.unwrap().center(), egui::Modifiers::NONE);
                t.step = 2; t.t0 = Instant::now();
            }
            ("wordtrim", 2) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.5 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap();
                let li = info["li"].as_u64().unwrap() as usize;
                let tr = self.trim.as_ref().unwrap();
                let w = &self.project.words[li];
                let seg_end = self.segs.iter().find(|s| s.last_word_id == w.id).map(|s| s.end);
                let (r, (v0, v1)) = (tr.wstrip, tr.wview);
                let x_of = |tt: f64| r.left() + (((tt - v0) / (v1 - v0)) as f32) * r.width();
                let (xs, xe) = (x_of(w.start), x_of(w.end));
                let dx = (40.0f32).min((xe - xs) * 0.45).floor();
                info["selected"] = json!(tr.word == Some(li));
                info["e0"] = json!(w.end); info["s0"] = json!(w.start); info["seg0"] = json!(seg_end);
                info["next0"] = json!(self.project.words.get(li + 1).map(|n| n.start));
                info["delta"] = json!(dx as f64 * (v1 - v0) / r.width() as f64);
                info["hist1"] = json!(self.hist_at); info["rect2"] = json!([r.left(), r.top(), r.width(), v0, v1, xs, xe, dx]);
                self.test_words = info.to_string();
                // 끝 손잡이를 실제 마우스로 끌기 (누르기 → 8번 옮기기 → 놓기)
                let n = egui::Modifiers::NONE;
                let p0 = egui::pos2(xe, r.center().y + 12.0);
                self.t_queue(vec![egui::Event::PointerMoved(p0)], n);
                self.t_press(p0, n, true);
                for k in 1..=8 { self.t_queue(vec![egui::Event::PointerMoved(p0 - egui::vec2(dx * k as f32 / 8.0, 0.0))], n); }
                self.t_press(p0 - egui::vec2(dx, 0.0), n, false);
                self.t_queue(vec![], n); self.t_queue(vec![egui::Event::PointerMoved(egui::pos2(5.0, 5.0))], n); self.t_queue(vec![], n);
                t.step = 3; t.t0 = Instant::now();
            }
            ("wordtrim", 3) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.8 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap();
                let li = info["li"].as_u64().unwrap() as usize;
                let (e0, s0, delta) = (info["e0"].as_f64().unwrap(), info["s0"].as_f64().unwrap(), info["delta"].as_f64().unwrap());
                let w = self.project.words[li].clone();
                let seg1 = self.segs.iter().find(|s| s.last_word_id == w.id).map(|s| s.end);
                let seg0 = info["seg0"].as_f64();
                let next0 = info["next0"].as_f64().unwrap_or(f64::INFINITY);
                // 맞닿아 있던 다음 말(지운 말)은 끝을 줄일 때 같이 따라와 빈 곳이 생기지 않는다
                let next1 = self.project.words.get(li + 1).map(|n| n.start).unwrap_or(f64::INFINITY);
                let touching0 = next0 - e0 <= sermon_shorts::word_trim::JOIN_GAP;
                info["noGap"] = json!({ "ok": !touching0 || (next1 - w.end).abs() < 1e-9, "touching": touching0, "next": next1 });
                let want_seg = (w.end + self.project.settings.pad_after).min(next1);
                info["e1"] = json!(w.end); info["seg1"] = json!(seg1); { let tr = self.trim.as_ref().unwrap(); info["rect3"] = json!([tr.wstrip.left(), tr.wstrip.top(), tr.wstrip.width(), tr.wview.0, tr.wview.1]); } info["wantSeg"] = json!(want_seg);
                info["orig"] = json!(sermon_shorts::word_trim::original(&w));
                info["drag"] = json!({ "ok": (w.end - (e0 - delta)).abs() < 0.006 && (w.start - s0).abs() < 1e-9 && (sermon_shorts::word_trim::original(&w).1 - e0).abs() < 1e-9 });
                info["segFollows"] = json!({ "ok": matches!((seg0, seg1), (Some(a), Some(b)) if b < a - 0.01 && b <= want_seg + 1e-6 && want_seg - b < 1.0 / self.player.probe.fps.max(1.0) + 1e-6) });
                info["oneUndoStep"] = json!({ "ok": self.hist_at == info["hist1"].as_u64().unwrap() as usize + 1 });
                info["bar"] = json!({ "ok": self.trim.as_ref().is_some_and(|x| x.word == Some(li) && x.wdrag.is_none() && x.wbase.is_none()) });
                self.test_words = info.to_string();
                shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false);
                t.step = 6; t.t0 = Instant::now();
            }
            ("wordtrim", 6) if t.t0.elapsed().as_secs_f64() > 1.0 => { self.t_key(egui::Key::Z, egui::Modifiers::COMMAND); t.step = 4; t.t0 = Instant::now(); }
            ("wordtrim", 4) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.5 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap();
                let li = info["li"].as_u64().unwrap() as usize;
                if self.dirty { self.recompute(); }
                let w = &self.project.words[li];
                let seg = self.segs.iter().find(|s| s.last_word_id == w.id).map(|s| s.end);
                info["undo"] = json!({ "ok": (w.end - info["e0"].as_f64().unwrap()).abs() < 1e-9 && !w.extra.contains_key("sttEnd") && matches!((seg, info["seg0"].as_f64()), (Some(a), Some(b)) if (a - b).abs() < 1e-9), "end": w.end, "seg": seg, "w": serde_json::to_value(w).unwrap(), "hist": [self.hist_at, self.history.len()] });
                self.test_words = info.to_string();
                self.t_key(egui::Key::Y, egui::Modifiers::COMMAND);
                t.step = 5; t.t0 = Instant::now();
            }
            ("wordtrim", 5) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.5 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap();
                let li = info["li"].as_u64().unwrap() as usize;
                if self.dirty { self.recompute(); }
                let e1 = info["e1"].as_f64().unwrap();
                info["redo"] = json!({ "ok": (self.project.words[li].end - e1).abs() < 1e-9 });
                if let Some(rep) = &t.report {
                    let sp = std::path::Path::new(rep).with_extension("sshorts");
                    self.project_path = Some(sp.clone()); self.save_project(false);
                    match Project::load(&sp) {
                        Ok(p2) => {
                            let w2 = &p2.words[li];
                            let segs2 = self.final_segments(&p2.words, &p2.settings, &p2.overrides, p2.order.as_deref());
                            let ok = (w2.end - e1).abs() < 1e-9 && (sermon_shorts::word_trim::original(w2).1 - info["e0"].as_f64().unwrap()).abs() < 1e-9 && p2.overrides == self.project.overrides && segs2 == self.segs;
                            info["saveReload"] = json!({ "ok": ok, "file": sp, "end": w2.end });
                        }
                        Err(e) => { info["saveReload"] = json!({ "ok": false, "error": e.to_string() }); }
                    }
                }
                let all = ["drag", "noGap", "segFollows", "oneUndoStep", "bar", "undo", "redo", "saveReload"].iter().all(|k| info[*k]["ok"].as_bool() == Some(true)) && info["selected"].as_bool() == Some(true);
                info["pass"] = json!(all);
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                self.unsaved = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 9;
            }
            // 고른 폴더에 저장 (사관님 보고 "다른 폴더에 잘 안 돼"): SS_TEST_SAVE_TARGETS='폴더1|폴더2|…' 마다 프로젝트 저장 + 내보내기(MP4·SRT).
            // 앞 20초만 남겨 짧게 내보낸다. 폴더마다 화면을 SS_SHOT_DIR/save_<번호>.png 로 (오류 창이 뜨면 그 창)
            ("savefolders", 0) if t.t0.elapsed().as_secs_f64() > 3.0 => {
                let first = self.project.words.iter().find(|w| !w.del).map(|w| w.start).unwrap_or(0.0);
                for w in self.project.words.iter_mut() { if w.start > first + 20.0 { w.del = true; } }
                // 시험 사용자 폴더에는 그 배경음악 파일이 없다
                self.project.rest.remove("bgm");
                self.commit(); self.recompute();
                self.test_words = json!({ "i": 0, "results": [] }).to_string();
                t.step = 1; t.t0 = Instant::now();
            }
            ("savefolders", 1) if t.t0.elapsed().as_secs_f64() > 0.5 => {
                let info: Value = serde_json::from_str(&self.test_words).unwrap();
                let i = info["i"].as_u64().unwrap() as usize;
                let targets: Vec<String> = std::env::var("SS_TEST_SAVE_TARGETS").unwrap_or_default().split('|').filter(|s| !s.trim().is_empty()).map(String::from).collect();
                let Some(dir) = targets.get(i).map(PathBuf::from) else {
                    let mut info = info;
                    // 폴더마다: 둘 다 저장되었거나, 둘 다 이유를 알리고 그 자리에 아무것도 만들지 않았거나
                    let ok = info["results"].as_array().is_some_and(|rs| !rs.is_empty() && rs.iter().all(|r| (r["projectSaved"] == true && r["exported"] == true)
                        || (r["saveError"].as_str().is_some_and(|e| e.contains("저장하지 못했습니다")) && r["exportError"].as_str().is_some_and(|e| e.contains("저장하지 못했습니다")) && r["nothingWritten"] == true)));
                    info["pass"] = json!(ok);
                    if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                    self.unsaved = false; ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 9;
                    return self.test = Some(test);
                };
                self.save_error = None; self.export_error = None;
                self.project_path = Some(dir.join("설교 쇼츠 시험.sshorts"));
                self.save_project(false);
                self.export_to(dir.join("쇼츠 시험 영상.mp4"));
                t.step = 2; t.t0 = Instant::now();
            }
            ("savefolders", 2) if self.export.is_none() && t.t0.elapsed().as_secs_f64() > 0.5 => {
                // 결과 창(완성 영상·오류)이 그려진 뒤 찍는다
                t.step = 3; t.t0 = Instant::now();
            }
            ("savefolders", 3) if t.t0.elapsed().as_secs_f64() > 1.2 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap();
                let i = info["i"].as_u64().unwrap() as usize;
                let targets: Vec<String> = std::env::var("SS_TEST_SAVE_TARGETS").unwrap_or_default().split('|').filter(|s| !s.trim().is_empty()).map(String::from).collect();
                let dir = PathBuf::from(&targets[i]);
                let (pj, mp4) = (dir.join("설교 쇼츠 시험.sshorts"), dir.join("쇼츠 시험 영상.mp4"));
                let r = json!({ "dir": dir, "projectSaved": pj.exists() && self.save_error.is_none(), "saveError": self.save_error.as_ref().map(|e| e.0.clone()),
                    "exported": mp4.exists() && export::srt_path_of(&mp4).exists() && self.export_view.is_some(), "exportError": self.export_error, "pending": self.export_pending.is_some(),
                    "nothingWritten": !pj.exists() && !mp4.exists(), "mp4Bytes": mp4.metadata().map(|m| m.len()).unwrap_or(0) });
                info["results"].as_array_mut().unwrap().push(r);
                info["i"] = json!(i + 1);
                self.test_words = info.to_string();
                if let Ok(d) = std::env::var("SS_SHOT_DIR") { shot(ctx, Some(PathBuf::from(d).join(format!("save_{i}.png"))), false); }
                t.step = 4; t.t0 = Instant::now();
            }
            ("savefolders", 4) if t.t0.elapsed().as_secs_f64() > 1.0 => {
                if let Some(v) = self.export_view.take() { drop(v); }
                self.save_error = None; self.export_error = None;
                if let Some(p) = self.export_pending.take() { export::drop_pending(&p); }
                t.step = 1; t.t0 = Instant::now();
            }
            // 나누기 글자 쪽 (실제 설교로 재현): SS_TEST_SPLIT_AT 초가 든 단어의 칸을 열고 파형의 그 자리를 눌러 X → 글자가 간 조각 · 빈 조각 Delete → 저장·SRT.
            // SS_TEST_SPLIT_WANT=first|second 면 글자가 그 조각에 가야 통과
            ("splitside", 0) if t.t0.elapsed().as_secs_f64() > 3.0 => {
                let at: f64 = std::env::var("SS_TEST_SPLIT_AT").ok().and_then(|v| v.parse().ok()).unwrap_or(f64::NAN);
                let ws = &self.project.words;
                let k = (0..ws.len()).find(|&k| ws[k].timed() && !ws[k].del && ws[k].start < at && ws[k].end > at);
                let b = k.and_then(|k| self.blocks.iter().find(|b| b.line.is_some() && k >= b.from && k < b.to).cloned());
                let (Some(k), Some(b)) = (k, b) else { if let Some(p) = &t.report { let _ = std::fs::write(p, json!({ "pass": false, "why": "그 시각의 남긴 단어·자막 칸이 없음" }).to_string()); } ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 9; return self.test = Some(test); };
                let li = (b.from..b.to).rev().find(|&j| !self.project.words[j].del).unwrap();
                self.open_fine(b.from, li);
                let w = &self.project.words[k];
                self.test_words = json!({ "at": at, "k": k, "word": [w.text, w.start, w.end, sermon_shorts::word_trim::original(w)], "n0": self.project.words.len() }).to_string();
                t.step = 1; t.t0 = Instant::now();
            }
            ("splitside", 1) if self.trim.as_ref().is_some_and(|x| x.wpcm.is_some() && !x.wrects.is_empty()) && t.t0.elapsed().as_secs_f64() > 1.0 => {
                let info: Value = serde_json::from_str(&self.test_words).unwrap();
                let at = info["at"].as_f64().unwrap();
                let (r, (v0, v1)) = { let tr = self.trim.as_ref().unwrap(); (tr.wstrip, tr.wview) };
                if self.t_stable("splitside", Some(r)).is_none() { return self.test = Some(test); }
                let x = r.left() + (((at - v0) / (v1 - v0)) as f32) * r.width();
                self.t_click(egui::pos2(x, r.center().y + 14.0), egui::Modifiers::NONE);
                t.step = 2; t.t0 = Instant::now();
            }
            ("splitside", 2) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.5 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap();
                info["cursor"] = json!(self.trim.as_ref().and_then(|x| x.wcur));
                self.test_words = info.to_string();
                shot(ctx, std::env::var("SS_SHOT1").ok().map(PathBuf::from), false);
                self.t_key(egui::Key::X, egui::Modifiers::NONE);
                t.step = 3; t.t0 = Instant::now();
            }
            ("splitside", 3) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.8 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap();
                if self.dirty { self.recompute(); }
                let k = info["k"].as_u64().unwrap() as usize;
                let ws = &self.project.words;
                let ok_n = ws.len() == info["n0"].as_u64().unwrap() as usize + 1;
                let (a, b) = (&ws[k], &ws[(k + 1).min(ws.len() - 1)]);
                let side = if !sermon_shorts::word_trim::blank(a) { "first" } else { "second" };
                info["split"] = json!({ "ok": ok_n, "side": side, "pieces": [[a.text, a.start, a.end, sermon_shorts::word_trim::original(a)], [b.text, b.start, b.end, sermon_shorts::word_trim::original(b)]], "selected": self.trim.as_ref().and_then(|x| x.word) });
                info["lines"] = json!(self.lines.iter().filter(|l| l.words.contains(&(k as i64)) || l.words.contains(&(k as i64 + 1))).map(|l| json!([l.text, l.out_start, l.out_end])).collect::<Vec<_>>());
                self.test_words = info.to_string();
                shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false);
                t.step = 31; t.t0 = Instant::now();
            }
            // (화면이 찍힌 뒤) SS_TEST_SPLIT_T=1 이면 [글자 여기로](T) 로 글자를 빈 조각에 옮겨 본 뒤 되돌리고, 골라 둔 빈 조각을 Delete 로 지운다 (안내대로)
            ("splitside", 31) if t.t0.elapsed().as_secs_f64() > 0.8 => {
                if std::env::var("SS_TEST_SPLIT_T").is_ok_and(|v| v == "1") {
                    let mut info: Value = serde_json::from_str(&self.test_words).unwrap();
                    info["tButton"] = json!(self.trim.as_ref().map(|x| x.wbtn[3].is_positive()));
                    self.test_words = info.to_string();
                    self.t_key(egui::Key::T, egui::Modifiers::NONE);
                    t.step = 32; t.t0 = Instant::now();
                } else {
                    self.t_key(egui::Key::Delete, egui::Modifiers::NONE);
                    t.step = 4; t.t0 = Instant::now();
                }
            }
            ("splitside", 32) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.8 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap();
                if self.dirty { self.recompute(); }
                let k = info["k"].as_u64().unwrap() as usize;
                let ws = &self.project.words;
                info["moved"] = json!([[ws[k].text, ws[k].start, ws[k].end], [ws[k + 1].text, ws[k + 1].start, ws[k + 1].end]]);
                info["movedLines"] = json!(self.lines.iter().filter(|l| l.words.contains(&(k as i64)) || l.words.contains(&(k as i64 + 1))).map(|l| json!([l.text, l.out_start, l.out_end])).collect::<Vec<_>>());
                self.test_words = info.to_string();
                shot(ctx, std::env::var("SS_SHOT4").ok().map(PathBuf::from), false);
                t.step = 33; t.t0 = Instant::now();
            }
            ("splitside", 33) if t.t0.elapsed().as_secs_f64() > 0.8 => {
                // 되돌리고 (글자 원래 쪽으로) 빈 조각 지우기
                self.t_key(egui::Key::Z, egui::Modifiers::COMMAND);
                t.step = 34; t.t0 = Instant::now();
            }
            ("splitside", 34) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.6 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap();
                let k = info["k"].as_u64().unwrap() as usize;
                info["undoMove"] = json!(self.project.words.get(k + 1).map(|w| w.text.clone()));
                self.test_words = info.to_string();
                if let Some(tr) = &mut self.trim { tr.word = Some(k); tr.wfocus = true; }
                self.t_key(egui::Key::Delete, egui::Modifiers::NONE);
                t.step = 4; t.t0 = Instant::now();
            }
            ("splitside", 4) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.8 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap();
                if self.dirty { self.recompute(); }
                let k = info["k"].as_u64().unwrap() as usize;
                let ws = &self.project.words;
                let pieces: Vec<Value> = (k..=(k + 1).min(ws.len() - 1)).map(|j| { let w = &ws[j]; let kept: f64 = self.segs.iter().map(|s| (s.end.min(w.end) - s.start.max(w.start)).max(0.0)).sum(); json!([w.text, w.start, w.end, w.del, kept]) }).collect();
                info["afterDelete"] = json!(pieces);
                info["lines2"] = json!(self.lines.iter().filter(|l| l.words.contains(&(k as i64)) || l.words.contains(&(k as i64 + 1))).map(|l| json!([l.text, l.out_start, l.out_end])).collect::<Vec<_>>());
                shot(ctx, std::env::var("SS_SHOT3").ok().map(PathBuf::from), false);
                if let Some(rep) = &t.report {
                    let sp = std::path::Path::new(rep).with_extension("sshorts");
                    self.project_path = Some(sp.clone()); self.save_project(false);
                    let _ = std::fs::write(std::path::Path::new(rep).with_extension("srt"), edl::to_srt(&self.lines));
                }
                let want = std::env::var("SS_TEST_SPLIT_WANT").ok();
                info["pass"] = json!(info["split"]["ok"].as_bool() == Some(true) && want.as_deref().is_none_or(|w| info["split"]["side"].as_str() == Some(w)));
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                t.step = 5; t.t0 = Instant::now();
            }
            ("splitside", 5) if t.t0.elapsed().as_secs_f64() > 0.8 => { self.unsaved = false; ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 9; }
            // 단어별 조정의 조각 도구: 파형을 눌러 자를 자리 → [나누기] → [지우기] → 되돌리기·다시 하기 → 빈 곳 누르고 [공백 없애기] → 저장·다시 열기
            ("wordsplit", 0) if t.t0.elapsed().as_secs_f64() > 3.0 => {
                let b = self.blocks.iter().filter(|b| b.line.is_some()).nth(2).cloned().unwrap();
                let li = (b.from..b.to).rev().find(|&k| !self.project.words[k].del).unwrap();
                self.open_fine(b.from, li);
                let text: Vec<String> = self.lines.iter().map(|l| l.text.clone()).collect();
                self.test_words = json!({ "n0": self.project.words.len(), "dur0": edl::segments_duration(&self.segs), "text0": text.join("|"), "ib0": b.from, "ia0": li, "hist0": self.hist_at }).to_string();
                t.step = 1; t.t0 = Instant::now();
            }
            ("wordsplit", 1) if self.trim.as_ref().is_some_and(|x| x.wpcm.is_some() && !x.wrects.is_empty()) && t.t0.elapsed().as_secs_f64() > 1.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap();
                // 칸 안에서 막대가 가장 긴 남긴 단어의 가운데(파형 쪽)를 누른다
                let (pick, cy) = { let tr = self.trim.as_ref().unwrap(); (tr.wrects.iter().filter(|(i, _)| *i >= tr.idx_b && *i <= tr.idx_a && !self.project.words[*i].del).max_by(|x, y| x.1.width().total_cmp(&y.1.width())).map(|x| (x.0, x.1)), tr.wstrip.center().y) };
                if self.t_stable("splitbar", pick.map(|x| x.1)).is_none() { return self.test = Some(test); }
                let (li, bar) = pick.unwrap();
                let w = &self.project.words[li];
                info["li"] = json!(li); info["w0"] = json!([w.start, w.end]); info["word"] = json!(w.text);
                self.test_words = info.to_string();
                self.t_click(egui::pos2(bar.center().x, cy + 14.0), egui::Modifiers::NONE);
                t.step = 2; t.t0 = Instant::now();
            }
            ("wordsplit", 2) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.5 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap();
                let li = info["li"].as_u64().unwrap() as usize;
                let tr = self.trim.as_ref().unwrap();
                let (s, e) = (info["w0"][0].as_f64().unwrap(), info["w0"][1].as_f64().unwrap());
                info["cursor"] = json!({ "ok": tr.word == Some(li) && tr.wcur.is_some_and(|c| c > s + 0.04 && c < e - 0.04), "at": tr.wcur });
                self.test_words = info.to_string();
                let btn = tr.wbtn[0];
                if !btn.is_positive() { return self.test = Some(test); }
                self.t_click(btn.center(), egui::Modifiers::NONE);
                t.step = 3; t.t0 = Instant::now();
            }
            ("wordsplit", 3) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.6 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap();
                let li = info["li"].as_u64().unwrap() as usize;
                let n0 = info["n0"].as_u64().unwrap() as usize;
                let at = info["cursor"]["at"].as_f64().unwrap_or(-1.0);
                if self.dirty { self.recompute(); }
                let ws = &self.project.words;
                let ok_n = ws.len() == n0 + 1 && ws.iter().enumerate().all(|(k, w)| w.id == k as i64);
                let (a, b) = (&ws[li], &ws[(li + 1).min(ws.len() - 1)]);
                let blank_i = if sermon_shorts::word_trim::blank(a) { li } else { li + 1 };
                let ok_pieces = ok_n && (a.end - at).abs() < 1e-9 && (b.start - at).abs() < 1e-9 && (sermon_shorts::word_trim::blank(a) != sermon_shorts::word_trim::blank(b)) && [a, b].iter().any(|w| w.text == info["word"].as_str().unwrap_or("?"));
                let text: Vec<String> = self.lines.iter().map(|l| l.text.clone()).collect();
                let dur = edl::segments_duration(&self.segs);
                let tr = self.trim.as_ref().unwrap();
                info["split"] = json!({ "ok": ok_pieces, "n": ws.len(), "blank": blank_i, "pieces": [[a.start, a.end, a.text], [b.start, b.end, b.text]] });
                info["sameResult"] = json!({ "ok": (dur - info["dur0"].as_f64().unwrap()).abs() < 1e-6 && text.join("|") == info["text0"].as_str().unwrap(), "dur": dur });
                info["blankPicked"] = json!({ "ok": tr.word == Some(blank_i) && tr.wcur.is_none(), "word": tr.word });
                // 빈 조각은 글자 있는 조각과 같은 자막 칸에 남고, 미세 조정 칸도 같은 단어들을 계속 맡는다
                let same_block = self.blocks.iter().any(|b| b.line.is_some() && li >= b.from && li + 1 < b.to);
                info["blockKept"] = json!({ "ok": same_block && self.blocks.iter().filter(|b| b.line.is_none()).all(|b| (b.from..b.to).all(|k| ws[k].del)) && tr.idx_b as u64 == info["ib0"].as_u64().unwrap() && tr.idx_a as u64 == info["ia0"].as_u64().unwrap() + 1, "range": [tr.idx_b, tr.idx_a] });
                info["blankLen"] = json!(ws[blank_i].end - ws[blank_i].start);
                self.test_words = info.to_string();
                shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false);
                let btn = tr.wbtn[1];
                self.t_click(btn.center(), egui::Modifiers::NONE);
                t.step = 4; t.t0 = Instant::now();
            }
            ("wordsplit", 4) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.6 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap();
                let bi = info["split"]["blank"].as_u64().unwrap() as usize;
                if self.dirty { self.recompute(); }
                let dur = edl::segments_duration(&self.segs);
                let gone = info["dur0"].as_f64().unwrap() - dur;
                let bl = info["blankLen"].as_f64().unwrap();
                let w = &self.project.words[bi];
                // 지운 조각 소리가 하나도 남지 않는다
                let leak = self.segs.iter().any(|s| s.start < w.end - 1e-6 && s.end > w.start + 1e-6);
                let text: Vec<String> = self.lines.iter().map(|l| l.text.clone()).collect();
                // 자막 글은 그대로 (쉼이 줄어 줄 나눔은 달라질 수 있다)
                let same_text = text.join(" ") == info["text0"].as_str().unwrap().replace('|', " ");
                info["delete"] = json!({ "ok": w.del && !leak && gone > bl - 1e-6 && same_text, "gone": gone, "leak": leak, "sameText": same_text });
                info["dur1"] = json!(dur);
                self.test_words = info.to_string();
                shot(ctx, std::env::var("SS_SHOT3").ok().map(PathBuf::from), false);
                t.step = 11; t.t0 = Instant::now();
            }
            // (화면 그림이 찍힌 뒤에) 되돌리기 두 번: 지우기 → 나누기
            ("wordsplit", 11) if t.t0.elapsed().as_secs_f64() > 0.5 => {
                self.t_key(egui::Key::Z, egui::Modifiers::COMMAND);
                self.t_key(egui::Key::Z, egui::Modifiers::COMMAND);
                t.step = 5; t.t0 = Instant::now();
            }
            ("wordsplit", 5) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.8 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap();
                if self.dirty { self.recompute(); }
                let tr = self.trim.as_ref();
                let dur = edl::segments_duration(&self.segs);
                info["undo"] = json!({ "ok": self.project.words.len() == info["n0"].as_u64().unwrap() as usize && (dur - info["dur0"].as_f64().unwrap()).abs() < 1e-9 && self.project.overrides.keys().all(|k| k[2..].parse::<usize>().is_ok_and(|i| i < self.project.words.len()))
                    && tr.is_some_and(|x| x.idx_b as u64 == info["ib0"].as_u64().unwrap() && x.idx_a as u64 == info["ia0"].as_u64().unwrap()), "range": tr.map(|x| [x.idx_b, x.idx_a]), "n": self.project.words.len() });
                self.test_words = info.to_string();
                self.t_key(egui::Key::Y, egui::Modifiers::COMMAND);
                self.t_key(egui::Key::Y, egui::Modifiers::COMMAND);
                t.step = 6; t.t0 = Instant::now();
            }
            ("wordsplit", 6) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.8 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap();
                if self.dirty { self.recompute(); }
                let bi = info["split"]["blank"].as_u64().unwrap() as usize;
                let dur = edl::segments_duration(&self.segs);
                info["redo"] = json!({ "ok": self.project.words.len() == info["n0"].as_u64().unwrap() as usize + 1 && self.project.words[bi].del && (dur - info["dur1"].as_f64().unwrap()).abs() < 1e-9 && self.trim.is_some() });
                // 공백 준비: 칸 안에서 이어진 남긴 두 단어 사이를 벌려 둔다 (인식 결과에 쉼이 있는 경우와 같음. 막대 끝을 끄는 것으로는 빈 곳이 생기지 않는다)
                let (ib, ia) = self.trim.as_ref().map(|x| (x.idx_b, x.idx_a)).unwrap();
                let ws = &self.project.words;
                let pair = (ib..ia).find(|&k| !ws[k].del && !ws[k + 1].del && !sermon_shorts::word_trim::blank(&ws[k]) && ws[k].end - ws[k].start > 0.3);
                let Some(k) = pair else { info["gap"] = json!({ "ok": false, "why": "이어진 남긴 단어 쌍이 없음" }); info["pass"] = json!(false); if let Some(p) = &t.report { let _ = std::fs::write(p, info.to_string()); } self.unsaved = false; ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 9; return self.test = Some(test); };
                let to = ws[k].end - (0.3f64).min((ws[k].end - ws[k].start) * 0.5);
                self.project.words[k].end = to; self.commit(); self.recompute();
                info["gk"] = json!(k); info["dur2"] = json!(edl::segments_duration(&self.segs));
                info["gapLen"] = json!(self.project.words[k + 1].start - self.project.words[k].end);
                self.test_words = info.to_string();
                t.step = 7; t.t0 = Instant::now();
            }
            ("wordsplit", 7) if t.t0.elapsed().as_secs_f64() > 0.6 => {
                let info: Value = serde_json::from_str(&self.test_words).unwrap();
                let k = info["gk"].as_u64().unwrap() as usize;
                let tr = self.trim.as_ref().unwrap();
                let (r, (v0, v1)) = (tr.wstrip, tr.wview);
                let mid = (self.project.words[k].end + self.project.words[k + 1].start) / 2.0;
                let x = r.left() + (((mid - v0) / (v1 - v0)) as f32) * r.width();
                // 빈 곳을 누른다 → 자를 자리가 공백 안
                self.t_click(egui::pos2(x, r.center().y + 14.0), egui::Modifiers::NONE);
                t.step = 8; t.t0 = Instant::now();
            }
            ("wordsplit", 8) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.5 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap();
                let k = info["gk"].as_u64().unwrap() as usize;
                let tr = self.trim.as_ref().unwrap();
                let (e, s) = (self.project.words[k].end, self.project.words[k + 1].start);
                info["gapCursor"] = json!({ "ok": tr.wcur.is_some_and(|c| c > e && c < s), "at": tr.wcur });
                self.test_words = info.to_string();
                shot(ctx, std::env::var("SS_SHOT4").ok().map(PathBuf::from), false);
                let c = tr.wbtn[2].center();
                self.t_click(c, egui::Modifiers::NONE);
                t.step = 10; t.t0 = Instant::now();
            }
            ("wordsplit", 10) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.6 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap();
                let k = info["gk"].as_u64().unwrap() as usize;
                if self.dirty { self.recompute(); }
                let dur = edl::segments_duration(&self.segs);
                let (gone, gap) = (info["dur2"].as_f64().unwrap() - dur, info["gapLen"].as_f64().unwrap());
                let w = &self.project.words[k + 1];
                let keep = sermon_shorts::word_trim::GAP_KEEP.min(gap * 0.25) * 2.0;
                info["gap"] = json!({ "ok": w.cut_before && w.extra.get("gapCut").and_then(|v| v.as_bool()) == Some(true) && (gone - (gap - keep)).abs() < 1e-6, "gone": gone, "gapLen": gap });
                shot(ctx, std::env::var("SS_SHOT5").ok().map(PathBuf::from), false);
                if let Some(rep) = &t.report {
                    let sp = std::path::Path::new(rep).with_extension("sshorts");
                    self.project_path = Some(sp.clone()); self.save_project(false);
                    match Project::load(&sp) {
                        Ok(p2) => {
                            let segs2 = self.final_segments(&p2.words, &p2.settings, &p2.overrides, p2.order.as_deref());
                            let lines2: Vec<String> = edl::build_lines(&p2.words, &segs2, &p2.settings).iter().map(|l| l.text.clone()).collect();
                            let lines1: Vec<String> = self.lines.iter().map(|l| l.text.clone()).collect();
                            info["saveReload"] = json!({ "ok": p2.words.len() == self.project.words.len() && p2.overrides == self.project.overrides && segs2 == self.segs && lines1 == lines2, "file": sp });
                        }
                        Err(e) => { info["saveReload"] = json!({ "ok": false, "error": e.to_string() }); }
                    }
                }
                let all = ["cursor", "split", "sameResult", "blankPicked", "blockKept", "delete", "undo", "redo", "gapCursor", "gap", "saveReload"].iter().all(|k| info[*k]["ok"].as_bool() == Some(true));
                info["pass"] = json!(all);
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                self.unsaved = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 9;
            }
            // 미리보기 = 내보내기: 원본 시각 SS_TEST_SEEK 의 미리보기 찍기(SS_SHOT2) → 휠로 확대·끌어서 위치 바꾸고 찍기(SS_SHOT3) → 그대로 내보내기.
            // 보고에 무대 자리·영상 위치·구간을 적어 찍은 화면과 영상 프레임을 밖에서 견준다
            ("wysiwyg", 0) if t.t0.elapsed().as_secs_f64() > 3.0 => {
                let src = std::env::var("SS_TEST_SEEK").ok().and_then(|s| s.parse().ok()).unwrap_or(0.0);
                self.player.seek_src(src);
                t.step = 1; t.t0 = Instant::now();
            }
            ("wysiwyg", 1) if t.t0.elapsed().as_secs_f64() > 2.0 => {
                self.test_words = json!({ "crop0": [self.crop.scale, self.crop.x, self.crop.y] }).to_string();
                shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false);
                t.step = 2; t.t0 = Instant::now();
            }
            ("wysiwyg", 2) if t.t0.elapsed().as_secs_f64() > 1.0 => {
                let c = self.test_stable["stage"].center();
                let n = egui::Modifiers::NONE;
                self.t_queue(vec![egui::Event::PointerMoved(c), egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -500.0), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: n }], n);
                for _ in 0..30 { self.t_queue(vec![], n); }
                self.t_press(c, n, true);
                for i in 1..=10 { self.t_queue(vec![egui::Event::PointerMoved(c + egui::vec2(3.0, -1.5) * i as f32)], n); }
                self.t_press(c + egui::vec2(30.0, -15.0), n, false);
                self.t_queue(vec![egui::Event::PointerMoved(egui::pos2(5.0, 5.0))], n);
                t.step = 3; t.t0 = Instant::now();
            }
            ("wysiwyg", 3) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 2.0 => {
                shot(ctx, std::env::var("SS_SHOT3").ok().map(PathBuf::from), false);
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let r = self.test_stable["stage"];
                info["crop1"] = json!([self.crop.scale, self.crop.x, self.crop.y]);
                info["stage"] = json!([r.min.x, r.min.y, r.width(), r.height()]); info["ppp"] = json!(ctx.pixels_per_point());
                info["outT"] = json!(self.player.out_t); info["srcT"] = json!(self.player.src_now());
                info["segs"] = json!(self.segs.iter().map(|s| json!([s.start, s.end, s.first_word_id, s.last_word_id])).collect::<Vec<_>>());
                self.test_words = info.to_string();
                t.step = 4; t.t0 = Instant::now();
            }
            ("wysiwyg", 4) if t.t0.elapsed().as_secs_f64() > 1.0 => {
                self.export_to(PathBuf::from(t.report.clone().unwrap()).with_extension("mp4"));
                t.step = 5; t.t0 = Instant::now();
            }
            ("wysiwyg", 5) if self.export_view.is_some() || (self.export.is_none() && t.t0.elapsed().as_secs_f64() > 5.0) => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["exported"] = json!(t.report.as_ref().is_some_and(|p| PathBuf::from(p).with_extension("mp4").is_file()));
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                self.unsaved = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 9;
            }
            // 내보내기 → 완성 영상 창 → (가짜) 유튜브 올리기 → 업로드 기록
            ("exportflow", 0) if t.t0.elapsed().as_secs_f64() > 3.0 => {
                self.title = "오늘의 말씀 / 하나님 중심의 *기도*".into();
                let out = PathBuf::from(t.report.clone().unwrap()).with_extension("mp4");
                let _ = std::fs::remove_file(&out);
                self.export_to(out);
                t.step = 1; t.t0 = Instant::now();
            }
            ("exportflow", 1) if self.export_view.is_some() && t.t0.elapsed().as_secs_f64() > 1.0 => {
                if let Some(v) = &mut self.export_view { v.checks = [true; 3]; }
                shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false);
                t.step = 2; t.t0 = Instant::now();
            }
            ("exportflow", 2) if t.t0.elapsed().as_secs_f64() > 1.5 => {
                // 시험에서는 절대 실제로 올리지 않는다 (SS_TEST_YTFAKE 가 없으면 업로드 단계를 건너뛰고 실패로)
                if sermon_shorts::ytupload::fake() { self.start_upload(); } else if let Some(v) = &mut self.export_view { v.hint = "SS_TEST_YTFAKE 없음: 실제 업로드를 막았습니다".into(); }
                t.step = 3; t.t0 = Instant::now();
            }
            ("exportflow", 3) if self.export_view.as_ref().is_some_and(|v| v.result.is_some() || !v.hint.is_empty()) || t.t0.elapsed().as_secs_f64() > 20.0 => {
                let v = self.export_view.as_ref();
                let res = v.and_then(|v| v.result.clone());
                let mp4 = v.map(|v| v.done.out.clone());
                let srt_ok = mp4.as_ref().is_some_and(|p| export::srt_path_of(p).exists());
                let uploads = self.project.rest.get("uploads").and_then(|u| u.as_array()).map(|a| a.len()).unwrap_or(0);
                let r = json!({ "exported": mp4.as_ref().is_some_and(|p| p.exists()), "srt": srt_ok, "uploaded": res.as_ref().map(|u| json!({ "url": u.url, "title": u.title, "privacy": u.privacy })), "uploadsRecorded": uploads, "hint": v.map(|v| v.hint.clone()),
                    "pass": mp4.as_ref().is_some_and(|p| p.exists()) && srt_ok && res.as_ref().is_some_and(|u| u.title.ends_with("#Shorts") && u.url.starts_with("https://youtu.be/")) && uploads == 1 });
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&r).unwrap()); }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 9;
            }
            // 유튜브 가져오기 전체 흐름 (기존 import.js ytpart 시험과 같은 영상·같은 판정)
            ("ytimport", 0) => {
                let url = std::env::var("SS_TEST_YTURL").unwrap_or_else(|_| "https://www.youtube.com/watch?v=9Tmjg3ESEyc".into());
                let (a, b) = (1415.0, std::env::var("SS_TEST_YTEND").ok().and_then(|s| s.parse().ok()).unwrap_or(1450.0));
                let st = self.test_import_step(&url, a, b);
                if let Ok(p) = std::env::var("SS_YT_TRACE") { if self.test_words != st { let _ = std::fs::OpenOptions::new().create(true).append(true).open(&p).and_then(|mut f| { use std::io::Write; writeln!(f, "{:.1}s {st}", t.t0.elapsed().as_secs_f64()) }); self.test_words = st.to_string(); } }
                if st == "picked" { if let Some(Dlg::Picker(p)) = &mut self.import.dlg { p.player.seek(a); } self.test_words = json!({ "resolveSecs": t.t0.elapsed().as_secs_f64() }).to_string(); t.step = 1; t.t0 = Instant::now(); }
                else if t.t0.elapsed().as_secs_f64() > 180.0 { if let Some(p) = &t.report { let _ = std::fs::write(p, json!({ "pass": false, "stuck": st }).to_string()); } ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 9; }
            }
            ("ytimport", 1) if t.t0.elapsed().as_secs_f64() > 3.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["picker"] = self.test_import_info();
                self.test_words = info.to_string();
                shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false);
                t.step = 2; t.t0 = Instant::now();
            }
            ("ytimport", 2) if t.t0.elapsed().as_secs_f64() > 1.0 => { self.test_import_ok(); t.step = 3; t.t0 = Instant::now(); }
            ("ytimport", 3) => {
                let done = self.import.dlg.is_none() && self.tidy.is_none();
                if (done && !self.project.words.is_empty()) || t.t0.elapsed().as_secs_f64() > 600.0 || (done && t.t0.elapsed().as_secs_f64() > 5.0) {
                    let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                    let src = self.project.rest.get("source").cloned().unwrap_or(Value::Null);
                    let off = src["offset"].as_f64().unwrap_or(0.0);
                    let path = self.project.source_path.to_string_lossy().to_string();
                    let first = self.project.words.first().cloned();
                    let keep = self.project.words.iter().find(|w| !w.del).cloned();
                    let cur = self.player.src_now();
                    let ok_file = regex::Regex::new(r"part_\d+_\d+\.mp4$").unwrap().is_match(&path);
                    let ok_off = off > 1380.0 && off <= 1415.0;
                    let first_orig = first.as_ref().map(|w| w.start + off).unwrap_or(f64::NAN);
                    let ok_first = (1413.0..1425.0).contains(&first_orig);
                    let ok_seek = [first.as_ref(), keep.as_ref()].iter().flatten().any(|w| (cur - w.start).abs() < 1.0);
                    info["result"] = json!({ "file": path, "offset": off, "words": self.project.words.len(), "deleted": self.project.words.iter().filter(|w| w.del).count(), "first": first.as_ref().map(|w| w.text.clone()), "firstOrig": first_orig, "cur": cur, "duration": self.player.probe.duration, "lines": self.lines.len(), "source": src, "secs": t.t0.elapsed().as_secs_f64(), "toast": self.toast.as_ref().map(|x| x.0.clone()) });
                    info["assert"] = json!({ "file": ok_file, "offset": ok_off, "firstWord": ok_first, "seek": ok_seek });
                    info["pass"] = json!(ok_file && ok_off && ok_first && ok_seek && !self.project.words.is_empty());
                    if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                    if let Ok(p) = std::env::var("SS_SHOT3") { shot(ctx, Some(PathBuf::from(p)), true); } else { ctx.send_viewport_cmd(egui::ViewportCommand::Close); }
                    t.step = 9;
                }
            }            // 원본 되살리기: 원본이 없는 프로젝트 → 묻기 창 → 다시 받기 → 시각 옮김 확인
            ("recoverflow", 0) if t.t0.elapsed().as_secs_f64() > 1.0 => {
                let dir = sermon_shorts::youtube::yt_cache_root().join("9Tmjg3ESEyc");
                let words: Vec<Value> = (0..12).map(|i| json!({ "id": i, "text": format!("말{i}"), "start": 5.0 + i as f64, "end": 5.6 + i as f64 })).collect();
                let proj = json!({ "version": 1, "source": { "path": dir.join("part_1415_1450_gone.mp4"), "offset": 1400.0, "url": "https://www.youtube.com/watch?v=9Tmjg3ESEyc", "title": "시험 영상", "duration": 63.0, "fetch": { "kind": "part", "start": 1415.0, "end": 1450.0 } },
                    "words": words, "overrides": { "s:2": 7.1 }, "playhead": 6.0, "settings": { "padBefore": 0.1, "padAfter": 0.15, "fadeMs": 10, "maxLineChars": 14 }, "meta": { "title": "되살리기 시험" } });
                let p = PathBuf::from("target/t_recover.sshorts");
                let _ = std::fs::write(&p, serde_json::to_string_pretty(&proj).unwrap());
                self.settings["sourceMissing"] = json!("ask");
                self.open_project(std::fs::canonicalize(&p).unwrap_or(p));
                t.step = 1; t.t0 = Instant::now();
            }
            ("recoverflow", 1) if t.t0.elapsed().as_secs_f64() > 1.5 => {
                let asked = matches!(&self.import.dlg, Some(Dlg::Recover(_)));
                self.test_words = json!({ "asked": asked }).to_string();
                shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false);
                t.step = 2; t.t0 = Instant::now();
            }
            ("recoverflow", 2) if t.t0.elapsed().as_secs_f64() > 1.0 => {
                if let Some(Dlg::Recover(r)) = &mut self.import.dlg { Self::recover_download(r); }
                t.step = 3; t.t0 = Instant::now();
            }
            ("recoverflow", 3) if self.import.dlg.is_none() || t.t0.elapsed().as_secs_f64() > 180.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let src = self.project.rest.get("source").cloned().unwrap_or(Value::Null);
                let off = src["offset"].as_f64().unwrap_or(0.0);
                let w0 = self.project.words.first().map(|w| w.start).unwrap_or(f64::NAN);
                let want = 5.0 + 1400.0 - off;
                let ov = self.project.overrides.get("s:2").copied();
                // 저장하면 새 원본 위치가 기록되는지
                let saved_ok = { self.save_project(false); std::fs::read_to_string("target/t_recover.sshorts").ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()).is_some_and(|v| v["source"]["path"].as_str().is_some_and(|p| p.ends_with("part_1415_1450.mp4")) && v["source"]["fetch"]["kind"] == "part") };
                info["result"] = json!({ "source": src, "firstStart": w0, "want": want, "override": ov, "playhead": self.player.src_now(), "toast": self.toast.as_ref().map(|x| x.0.clone()), "savedPath": saved_ok, "secs": t.t0.elapsed().as_secs_f64() });
                info["pass"] = json!(info["asked"] == true && (w0 - want).abs() < 1e-6 && ov.is_some_and(|o| (o - (7.1 + 1400.0 - off)).abs() < 1e-6) && self.project.source_path.exists() && saved_ok && off > 1380.0);
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                if let Ok(p) = std::env::var("SS_SHOT3") { shot(ctx, Some(PathBuf::from(p)), true); } else { ctx.send_viewport_cmd(egui::ViewportCommand::Close); }
                t.step = 9;
            }            // 자동 저장: 편집 → 4초 뒤 저장 → 작업본 → 갑자기 꺼짐 흉내 → 묻기 창 → 과거 작업본 열기 (SS_USER_DATA_DIR 임시 폴더에서)
            ("autosaveflow", 0) if t.t0.elapsed().as_secs_f64() > 2.5 => {
                let b0 = self.blocks.iter().find(|b| b.line.is_some()).map(|b| (b.from, b.to)).unwrap();
                self.test_words = json!({ "pausedAfterStart": self.asv.paused, "crashAsked": self.asv.browser.is_some() }).to_string();
                self.toggle_words(b0.0, b0.1, true); self.recompute();
                t.step = 1; t.t0 = Instant::now();
            }
            ("autosaveflow", 1) if self.asv.last_at > 0.0 || t.t0.elapsed().as_secs_f64() > 12.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["firstWriteSecs"] = json!(t.t0.elapsed().as_secs_f64());
                info["status"] = json!(self.autosave_status());
                let list = sermon_shorts::autosave::list();
                info["afterFirst"] = json!({ "entries": list.len(), "versions": list.first().map(|e| e.versions.len()), "summary": list.first().map(|e| e.summary.clone()), "title": list.first().map(|e| e.title.clone()) });
                // 두 번째 편집: 작업본은 2분이 안 지나 새로 남지 않는다
                let b1 = self.blocks.iter().filter(|b| b.line.is_some()).nth(1).map(|b| (b.from, b.to)).unwrap();
                self.toggle_words(b1.0, b1.1, true); self.recompute();
                self.test_words = info.to_string();
                t.step = 2; t.t0 = Instant::now();
            }
            ("autosaveflow", 2) if t.t0.elapsed().as_secs_f64() > 5.5 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let v2 = sermon_shorts::autosave::list().first().map(|e| e.versions.len());
                self.asv_save_now(true);
                let e = sermon_shorts::autosave::list().into_iter().next();
                info["afterSecond"] = json!({ "versions": v2, "writes": self.asv.stats.0, "skips": self.asv.stats.1 });
                info["afterForce"] = json!({ "versions": e.as_ref().map(|e| e.versions.len()) });
                let idle = self.asv_save_now(false).is_none(); info["idleSkip"] = json!(idle);
                // 갑자기 꺼진 실행 흉내: 없는 프로세스의 실행 표시
                let key = e.as_ref().map(|e| e.key.clone()).unwrap_or_default();
                let sess = sermon_shorts::theme::user_data_dir().join("autosave").join("sessions").join("999991.json");
                let _ = std::fs::write(&sess, json!({ "pid": 999991, "startedAt": sermon_shorts::autosave::now_ms() - 60000.0, "keys": [key] }).to_string());
                if let Some(c) = &mut self.asv.core { c.crashed = sermon_shorts::autosave::scan_sessions(); }
                self.check_crash_now();
                info["crashBrowser"] = json!(self.asv.browser.as_ref().map(|b| (b.crash, b.entries.as_ref().map(|e| e.len()))));
                self.test_words = info.to_string();
                t.step = 3; t.t0 = Instant::now();
            }
            ("autosaveflow", 3) if t.t0.elapsed().as_secs_f64() > 1.5 => {
                shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false);
                t.step = 4; t.t0 = Instant::now();
            }
            ("autosaveflow", 4) if t.t0.elapsed().as_secs_f64() > 1.0 => {
                // 첫 작업본(첫 편집만 한 상태)으로 열기
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let e = sermon_shorts::autosave::list().into_iter().next().unwrap();
                let oldest = e.versions.last().unwrap().file.clone();
                let dels_before = self.project.words.iter().filter(|w| w.del).count();
                self.open_saved(&e.key, &oldest, false);
                let dels_after = self.project.words.iter().filter(|w| w.del).count();
                let saved: Value = serde_json::from_str(&std::fs::read_to_string(sermon_shorts::theme::user_data_dir().join("autosave").join(&e.key).join(&oldest)).unwrap()).unwrap();
                let want = saved["words"].as_array().unwrap().iter().filter(|w| w["del"] == true).count();
                info["openVersion"] = json!({ "file": oldest, "delsBefore": dels_before, "delsAfter": dels_after, "want": want, "toast": self.toast.as_ref().map(|x| x.0.clone()), "browserClosed": self.asv.browser.is_none(), "paused": self.asv.paused });
                let ok = info["idleSkip"] == true && info["pausedAfterStart"] == 0 && info["crashAsked"] == false && info["afterFirst"]["entries"] == 1 && info["afterFirst"]["versions"] == 2
                    && info["afterSecond"]["versions"] == 2 && info["afterForce"]["versions"] == 3 && info["crashBrowser"][0] == true && dels_after == want && dels_after < dels_before && self.asv.browser.is_none();
                info["pass"] = json!(ok);
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                t.step = 9;
            }            // 설정 창: 탭 화면 찍기 → 값 바꿔 저장 → 정리 규칙·암호문 보존 확인 (SS_USER_DATA_DIR 임시 폴더)
            ("prefsflow", 0) if t.t0.elapsed().as_secs_f64() > 2.0 => {
                let before = sermon_shorts::settings::load();
                self.test_words = json!({ "ytRefreshLen": before["ytRefreshEnc"].as_str().map(|s| s.len()), "geminiLen": before["geminiApiKeyEnc"].as_str().map(|s| s.len()) }).to_string();
                self.open_settings("general");
                t.step = 1; t.t0 = Instant::now();
            }
            // 찍은 화면은 그 프레임이 끝난 뒤 담기므로, 탭은 다음 단계에서 바꾼다
            ("prefsflow", s @ 1..=3) if t.t0.elapsed().as_secs_f64() > 1.2 => {
                let (env, tab) = match s { 1 => ("SS_SHOT_GENERAL", "general"), 2 => ("SS_SHOT_CHURCH", if std::env::var("SS_PREFS_CHAT").is_ok() { "chat" } else { "church" }), _ => ("SS_SHOT_YT", "youtube") };
                if t.log.is_empty() { self.test_prefs_tab(tab); t.log.push((0.0, 0.0)); t.t0 = Instant::now(); }
                else { shot(ctx, std::env::var(env).ok().map(PathBuf::from), false); t.log.clear(); t.step = s + 1; t.t0 = Instant::now(); }
            }
            ("prefsflow", 4) if t.t0.elapsed().as_secs_f64() > 1.0 => {
                self.test_prefs_edit();
                let saved = self.test_prefs_save();
                let after = sermon_shorts::settings::load();
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let ok = saved && after["recentYoutubeMax"] == 3 && after["autosave"]["everyMin"] == 5 && after["editDefaults"]["maxLineChars"] == 16 && after["editDefaults"]["padBefore"] == 0.2 && after["editDefaults"]["autoTidy"] == false
                    && after["template"]["churchName"] == "시험교회" && after["defaultSpeaker"] == "시험 목사" && after["template"]["defaultSpeaker"] == "시험 목사" && after["churchTerms"] == "구역장, 셀모임, 사관"
                    && after["ytRefreshEnc"].as_str().map(|s| s.len()) == info["ytRefreshLen"].as_u64().map(|x| x as usize) && after["geminiApiKeyEnc"].as_str().map(|s| s.len()) == info["geminiLen"].as_u64().map(|x| x as usize)
                    && self.church == "시험교회" && self.prefs.open.is_none();
                info["after"] = json!({ "recentYoutubeMax": after["recentYoutubeMax"], "everyMin": after["autosave"]["everyMin"], "editDefaults": after["editDefaults"], "church": after["template"]["churchName"], "speakers": after["speakers"], "defaultSpeaker": after["defaultSpeaker"], "terms": after["churchTerms"], "ytRefreshLen": after["ytRefreshEnc"].as_str().map(|s| s.len()), "geminiLen": after["geminiApiKeyEnc"].as_str().map(|s| s.len()), "toast": self.toast.as_ref().map(|x| x.0.clone()) });
                info["pass"] = json!(ok);
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                t.step = 9;
            }            // 목소리 크기: 자동 맞춤 재기 → 되돌리기 → 직접 +12dB 재생(미터·리미터) → 자동 맞춤으로 내보내 실제 크기 재기
            ("voiceflow", 0) if t.t0.elapsed().as_secs_f64() > 3.0 => {
                self.design_tab = DesignTab::Voice;
                self.change_voice(|v| v.mode = "auto".into(), true);
                t.step = 1; t.t0 = Instant::now();
            }
            ("voiceflow", 1) if (!self.voice_measuring() && self.voice().measured.is_some() && t.t0.elapsed().as_secs_f64() > 1.0) || t.t0.elapsed().as_secs_f64() > 90.0 => {
                let v = self.voice();
                let mut info = json!({ "measured": v.measured.as_ref().map(|m| json!({ "i": m.i, "tp": m.tp, "lra": m.lra, "key": m.key })), "gain": sermon_shorts::voice::gain_db(&v), "describe": sermon_shorts::voice::describe(&v), "err": self.audio.measure_err, "measureSecs": t.t0.elapsed().as_secs_f64() });
                shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false);
                self.undo(); let after_undo = self.voice().mode;
                self.redo(); let after_redo = self.voice().mode;
                info["undo"] = json!({ "afterUndo": after_undo, "afterRedo": after_redo });
                self.change_voice(|v| { v.mode = "manual".into(); v.gain_db = 12.0; }, true);
                self.audio.max_peak_db = -100.0;
                self.player.seek(0.0); self.player.play();
                self.test_words = info.to_string();
                t.step = 2; t.t0 = Instant::now();
            }
            ("voiceflow", 2) if t.t0.elapsed().as_secs_f64() > 5.0 => {
                self.player.stop();
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["manual12"] = json!({ "maxPeakDb": self.audio.max_peak_db });
                self.change_voice(|v| v.mode = "auto".into(), true);
                let out = PathBuf::from(t.report.clone().unwrap()).with_extension("mp4");
                let _ = std::fs::remove_file(&out);
                self.export_to(out);
                self.test_words = info.to_string();
                t.step = 3; t.t0 = Instant::now();
            }
            ("voiceflow", 3) if self.export_view.is_some() || self.export_error.is_some() || t.t0.elapsed().as_secs_f64() > 180.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let out = PathBuf::from(t.report.clone().unwrap()).with_extension("mp4");
                // 내보낸 파일을 막 닫은 직후라 한 번에 못 읽을 수 있어 몇 번 다시 잰다
                let mut ln = None;
                for _ in 0..4 {
                    let o = sermon_shorts::media::command("ffmpeg").args(["-hide_banner", "-nostats", "-i"]).arg(&out).args(["-vn", "-af", "loudnorm=I=-14:TP=-1.5:LRA=11:print_format=json", "-f", "null", "-"]).output();
                    ln = o.ok().and_then(|o| sermon_shorts::voice::parse_loudnorm(&String::from_utf8_lossy(&o.stderr)));
                    if ln.is_some() { break; }
                    std::thread::sleep(std::time::Duration::from_millis(1500));
                }
                info["exported"] = json!({ "ok": out.exists(), "err": self.export_error, "i": ln.map(|x| x.0), "tp": ln.map(|x| x.1) });
                let m = info["measured"]["i"].as_f64().unwrap_or(f64::NAN);
                let pass = m.is_finite() && m < -5.0 && m > -45.0 && info["undo"]["afterUndo"] == "off" && info["undo"]["afterRedo"] == "auto"
                    && info["manual12"]["maxPeakDb"].as_f64().is_some_and(|p| p <= -1.3 && p > -12.0)
                    && ln.is_some_and(|(i, tp, _)| (i + 14.0).abs() < 2.0 && tp <= -0.9);
                info["pass"] = json!(pass);
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                t.step = 9;
            }            // 배경음악: 고르기 창 → 쓰기 → 받기·풀기 → 구간·맞추기·크기 → 영상과 함께 재생(섞임) → 빼기 되돌리기 → 출처 → 내보내기
            ("bgmflow", 0) if t.t0.elapsed().as_secs_f64() > 3.0 => { self.design_tab = DesignTab::Music; self.open_bgm_lib(); t.step = 1; t.t0 = Instant::now(); }
            ("bgmflow", 1) if t.t0.elapsed().as_secs_f64() > 1.5 => { shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false); t.step = 2; t.t0 = Instant::now(); }
            ("bgmflow", 2) if t.t0.elapsed().as_secs_f64() > 1.0 => { self.use_bgm("meditation-impromptu-01"); t.step = 3; t.t0 = Instant::now(); }
            ("bgmflow", 3) if self.player.bgm.lock().map(|b| b.is_some()).unwrap_or(false) || t.t0.elapsed().as_secs_f64() > 90.0 => {
                let ready = t.t0.elapsed().as_secs_f64();
                self.change_bgm_test(12.5, "end", 0.35);
                let plan = self.bgm_value().and_then(|b| sermon_shorts::bgm::plan(&b, sermon_shorts::edl::segments_duration(&self.segs)));
                self.test_words = json!({ "readySecs": ready, "mixReady": self.player.bgm.lock().map(|b| b.is_some()).unwrap_or(false), "plan": plan.map(|p| p.to_json()), "bgm": self.bgm_value() }).to_string();
                // 끝에 맞춘 음악이 나오는 곳에서 재생 (영상 끝에서 8초 전)
                let od = sermon_shorts::edl::segments_duration(&self.segs);
                self.audio.max_bgm_peak = 0.0;
                self.player.seek((od - 8.0).max(0.0)); self.player.play();
                t.step = 4; t.t0 = Instant::now();
            }
            ("bgmflow", 4) if t.t0.elapsed().as_secs_f64() > 4.0 => {
                self.player.stop();
                shot(ctx, std::env::var("SS_SHOT3").ok().map(PathBuf::from), false);
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["mixedPeak"] = json!(self.audio.max_bgm_peak);
                // 빼기 → 되돌리기
                self.push_undo(); self.project.rest.remove("bgm"); self.push_undo();
                let removed = self.bgm_value().is_none();
                self.undo();
                info["undo"] = json!({ "removed": removed, "back": self.bgm_value().map(|b| b["id"].clone()) });
                info["credit"] = json!(self.bgm_credit());
                let out = PathBuf::from(t.report.clone().unwrap()).with_extension("mp4");
                let _ = std::fs::remove_file(&out);
                self.export_to(out);
                self.test_words = info.to_string();
                t.step = 5; t.t0 = Instant::now();
            }
            ("bgmflow", 5) if self.export_view.is_some() || self.export_error.is_some() || t.t0.elapsed().as_secs_f64() > 180.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let out = PathBuf::from(t.report.clone().unwrap()).with_extension("mp4");
                let pr = sermon_shorts::media::probe(&out).ok();
                // 내보낸 영상의 마지막 8초 소리 크기 (음악이 섞였으면 말소리만보다 크다)
                let vol = |p: &std::path::Path, ss: f64| -> Option<f64> { let o = sermon_shorts::media::command("ffmpeg").args(["-hide_banner", "-ss", &format!("{ss:.3}"), "-i"]).arg(p).args(["-vn", "-af", "volumedetect", "-f", "null", "-"]).output().ok()?; let s = String::from_utf8_lossy(&o.stderr).to_string(); s.split("mean_volume:").nth(1)?.split("dB").next()?.trim().parse().ok() };
                let od = pr.as_ref().map(|p| p.duration).unwrap_or(0.0);
                info["exported"] = json!({ "ok": out.exists(), "duration": od, "err": self.export_error, "meanTailDb": vol(&out, (od - 8.0).max(0.0)) });
                // 고른 구간(200.5초)이 영상보다 길고 끝에 맞추므로: 지연 없이 곡 끝에서 영상 길이만큼
                let plan_ok = info["plan"]["delay"].as_f64() == Some(0.0) && info["plan"]["from"].as_f64().zip(info["plan"]["length"].as_f64()).is_some_and(|(f, l)| (f + l - 213.0).abs() < 1e-6) && info["plan"]["volume"] == 0.35;
                info["pass"] = json!(info["mixReady"] == true && plan_ok && info["mixedPeak"].as_f64().is_some_and(|p| p > 0.01) && info["undo"]["removed"] == true && info["undo"]["back"] == "meditation-impromptu-01"
                    && info["credit"].as_str().is_some_and(|c| c.contains("Kevin MacLeod")) && out.exists() && od > 100.0);
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                t.step = 9;
            }            // 배경음악 관리: 내 파일 넣기 → 유튜브 받기 → 이름·분위기 바꾸기 → 쓰기 → 지우기 (SS_BGM_LIBRARY 임시 보관함)
            ("bgmmgr", 0) if t.t0.elapsed().as_secs_f64() > 2.0 => {
                self.open_bgm_manager();
                let tone = std::env::temp_dir().join("ss 시험 음악.mp3");
                let _ = sermon_shorts::media::command("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=330:duration=6", "-ac", "2"]).arg(&tone).output();
                let r = sermon_shorts::bgm::import_file(&tone);
                self.test_words = json!({ "file": r.as_ref().map(|(t, _)| t.title.clone()).map_err(|e| e.clone()) }).to_string();
                self.reload_custom();
                self.mgr_add_urls("https://www.youtube.com/watch?v=jNQXAC9IVRw");
                t.step = 1; t.t0 = Instant::now();
            }
            ("bgmmgr", 1) if (!self.bgm.shared.queue.lock().unwrap().iter().any(|x| matches!(x.state, crate::ui_bgm::QState::Wait | crate::ui_bgm::QState::Busy)) && t.t0.elapsed().as_secs_f64() > 1.0) || t.t0.elapsed().as_secs_f64() > 120.0 => {
                self.reload_custom();
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let q = self.bgm.shared.queue.lock().unwrap().clone();
                info["queue"] = json!(q.iter().map(|x| json!({ "title": x.title, "state": format!("{:?}", x.state), "msg": x.msg })).collect::<Vec<_>>());
                let tracks = self.bgm.custom.clone();
                info["tracks"] = json!(tracks.iter().map(|t| json!({ "id": t.id, "title": t.title, "kind": t.kind, "dur": t.duration_sec, "file": t.file.as_ref().map(|f| f.file_name().unwrap_or_default().to_string_lossy().to_string()) })).collect::<Vec<_>>());
                // 이름·분위기 바꾸기
                if let Some(f) = tracks.iter().find(|t| t.kind == "file") {
                    let r = sermon_shorts::bgm::update_custom(&f.id, Some("새 이름 시험곡"), Some("찬송가 연주"));
                    info["renamed"] = json!(r.as_ref().map(|t| json!({ "title": t.title, "mood": t.mood, "file": t.file.as_ref().map(|x| x.file_name().unwrap_or_default().to_string_lossy().to_string()), "exists": t.file.as_ref().is_some_and(|x| x.exists()) })).map_err(|e| e.clone()));
                }
                self.reload_custom();
                t.step = 2; t.t0 = Instant::now();
                self.test_words = info.to_string();
            }
            ("bgmmgr", 2) if t.t0.elapsed().as_secs_f64() > 1.5 => { shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false); t.step = 3; t.t0 = Instant::now(); }
            ("bgmmgr", 3) if t.t0.elapsed().as_secs_f64() > 1.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let yt = self.bgm.custom.iter().find(|t| t.kind == "youtube").cloned();
                if let Some(y) = &yt { self.use_bgm(&y.id); }
                info["used"] = json!(self.bgm_value().map(|b| b["id"].clone()));
                let f = self.bgm.custom.iter().find(|t| t.kind == "file").cloned();
                let removed = f.as_ref().map(|f| { let file = f.file.clone(); let ok = sermon_shorts::bgm::remove_custom(&f.id); (ok, file.is_some_and(|x| !x.exists())) });
                self.reload_custom();
                info["removed"] = json!(removed);
                info["after"] = json!(self.bgm.custom.len());
                let ok = info["file"]["Ok"].is_string() && info["tracks"].as_array().is_some_and(|a| a.len() == 2) && info["renamed"]["Ok"]["title"] == "새 이름 시험곡" && info["renamed"]["Ok"]["mood"] == "찬송가 연주"
                    && info["renamed"]["Ok"]["file"].as_str().is_some_and(|f| f.starts_with("새 이름 시험곡")) && info["renamed"]["Ok"]["exists"] == true
                    && yt.as_ref().is_some_and(|y| info["used"] == json!(y.id) && y.file.as_ref().is_some_and(|f| f.file_name().unwrap_or_default().to_string_lossy().starts_with("Me at the zoo"))) && info["removed"] == json!([true, true]) && info["after"] == 1;
                info["pass"] = json!(ok);
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                t.step = 9;
            }            // 재생 중 목록 따라가기: 휠로 직접 움직이면 멈추고 [재생 위치로] 단추 → 누르면 다시 따라감 (기존 editor.js)
            ("followflow", 0) if t.t0.elapsed().as_secs_f64() > 3.0 => {
                self.t_key(egui::Key::Space, egui::Modifiers::NONE);
                t.step = 1; t.t0 = Instant::now();
            }
            ("followflow", 1) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 1.0 => {
                let c = self.list_rect.center();
                self.test_words = json!({ "playing": self.player.playing(), "follow0": self.follow_play }).to_string();
                self.t_queue(vec![egui::Event::PointerMoved(c)], egui::Modifiers::NONE);
                for _ in 0..3 { self.t_queue(vec![egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -400.0), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: egui::Modifiers::NONE }], egui::Modifiers::NONE); }
                t.step = 2; t.t0 = Instant::now();
            }
            ("followflow", 2) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.8 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["afterWheel"] = json!(self.follow_play);
                shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false);
                let w = 10.0 + 14.0 + 5.0 + 62.0 + 10.0;
                let p = egui::pos2(self.list_rect.right() - 34.0 - w / 2.0, self.list_rect.bottom() - 26.0 - 14.0);
                self.t_click(p, egui::Modifiers::NONE);
                self.test_words = info.to_string();
                t.step = 3; t.t0 = Instant::now();
            }
            ("followflow", 3) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 1.5 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["afterButton"] = json!(self.follow_play);
                // 지금 재생 중인 칸이 보이는지
                let now = self.player.src_now();
                let vis = self.word_rects.iter().filter(|(i, r)| { let w = &self.project.words[*i]; !w.del && now >= w.start - 0.3 && now <= w.end + 0.3 && self.list_rect.intersects(*r) }).count();
                info["activeVisible"] = json!(vis > 0);
                shot(ctx, std::env::var("SS_SHOT3").ok().map(PathBuf::from), false);
                self.player.stop();
                info["pass"] = json!(info["playing"] == true && info["follow0"] == true && info["afterWheel"] == false && info["afterButton"] == true && info["activeVisible"] == true);
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }            // 파형: 재생 중 누르면 멈추고 그 자리로 → 끌면 따라오고 → 놓으면 다시 재생. 멈춘 채 누르면 그 자리로 (기존 waveform.js·app.js)
            ("waveflow", 0) if t.t0.elapsed().as_secs_f64() > 3.0 => {
                self.t_key(egui::Key::Space, egui::Modifiers::NONE);
                t.step = 1; t.t0 = Instant::now();
            }
            ("waveflow", 1) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.8 => {
                let r = self.wave.rect.unwrap();
                let x_of = |s: &App, tt: f64| r.left() + ((tt - s.wave.view_start) / s.wave.view_dur) as f32 * r.width();
                let y = r.center().y + 20.0;
                let (p1, p2) = (egui::pos2(x_of(self, 60.0), y), egui::pos2(x_of(self, 90.0), y));
                self.test_words = json!({ "playing0": self.player.playing(), "x1": p1.x, "x2": p2.x }).to_string();
                let n = egui::Modifiers::NONE;
                self.t_queue(vec![egui::Event::PointerMoved(p1)], n);
                self.t_queue(vec![egui::Event::PointerButton { pos: p1, button: egui::PointerButton::Primary, pressed: true, modifiers: n }], n);
                t.step = 2; t.t0 = Instant::now();
            }
            ("waveflow", 2) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.4 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["pressPaused"] = json!(!self.player.playing());
                info["pressAt"] = json!(self.player.src_now());
                let y = self.wave.rect.unwrap().center().y + 20.0;
                let x2 = info["x2"].as_f64().unwrap() as f32; let x1 = info["x1"].as_f64().unwrap() as f32;
                for k in 1..=6 { let x = x1 + (x2 - x1) * k as f32 / 6.0; self.t_queue(vec![egui::Event::PointerMoved(egui::pos2(x, y))], egui::Modifiers::NONE); }
                self.test_words = info.to_string();
                t.step = 3; t.t0 = Instant::now();
            }
            ("waveflow", 3) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.4 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["dragPaused"] = json!(!self.player.playing());
                info["dragAt"] = json!(self.wave.scrub_t);
                let p = egui::pos2(info["x2"].as_f64().unwrap() as f32, self.wave.rect.unwrap().center().y + 20.0);
                self.t_queue(vec![egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE }], egui::Modifiers::NONE);
                self.test_words = info.to_string();
                t.step = 4; t.t0 = Instant::now();
            }
            ("waveflow", 4) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.5 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["releasePlaying"] = json!(self.player.playing());
                info["releaseAt"] = json!(self.player.src_now());
                self.player.stop();
                // 멈춘 채 누르기 → 그 자리로 (재생은 안 함)
                let r = self.wave.rect.unwrap();
                let x = r.left() + ((30.0 - self.wave.view_start) / self.wave.view_dur) as f32 * r.width();
                self.t_click(egui::pos2(x, r.center().y + 20.0), egui::Modifiers::NONE);
                self.test_words = info.to_string();
                t.step = 5; t.t0 = Instant::now();
            }
            ("waveflow", 5) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.5 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["clickAt"] = json!(self.player.src_now());
                info["clickPlaying"] = json!(self.player.playing());
                let near = |k: &str, v: f64, tol: f64| info[k].as_f64().is_some_and(|x| (x - v).abs() < tol);
                let ok = info["playing0"] == true && info["pressPaused"] == true && near("pressAt", 60.0, 0.6) && info["dragPaused"] == true && near("dragAt", 90.0, 0.6)
                    && info["releasePlaying"] == true && near("releaseAt", 90.0, 1.2) && near("clickAt", 30.0, 0.6) && info["clickPlaying"] == false;
                info["pass"] = json!(ok);
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }            // 창 바깥 어두운 곳을 누르면 닫힘 (창 안에서 누르고 바깥에서 놓으면 안 닫힘) — 기존 app.js
            ("backdropflow", 0) if t.t0.elapsed().as_secs_f64() > 3.0 => {
                self.t_key(egui::Key::F1, egui::Modifiers::NONE);
                t.step = 1; t.t0 = Instant::now();
            }
            ("backdropflow", 1) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.6 => {
                self.test_words = json!({ "helpOpen": self.help_open }).to_string();
                // 창 안 가운데에서 누르고 바깥(왼쪽 아래)에서 놓기
                let sr = ctx.content_rect();
                let (inside, outside) = (sr.center(), egui::pos2(sr.left() + 30.0, sr.bottom() - 30.0));
                let n = egui::Modifiers::NONE;
                self.t_queue(vec![egui::Event::PointerMoved(inside)], n);
                self.t_queue(vec![egui::Event::PointerButton { pos: inside, button: egui::PointerButton::Primary, pressed: true, modifiers: n }], n);
                self.t_queue(vec![egui::Event::PointerMoved(outside)], n);
                self.t_queue(vec![egui::Event::PointerButton { pos: outside, button: egui::PointerButton::Primary, pressed: false, modifiers: n }], n);
                self.t_queue(vec![], n);
                t.step = 2; t.t0 = Instant::now();
            }
            ("backdropflow", 2) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.6 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["afterDragOut"] = json!(self.help_open);
                let sr = ctx.content_rect();
                self.t_click(egui::pos2(sr.left() + 30.0, sr.bottom() - 30.0), egui::Modifiers::NONE);
                self.test_words = info.to_string();
                t.step = 3; t.t0 = Instant::now();
            }
            ("backdropflow", 3) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.6 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["afterBackdrop"] = json!(self.help_open);
                self.open_settings("general");
                self.test_words = info.to_string();
                t.step = 4; t.t0 = Instant::now();
            }
            ("backdropflow", 4) if t.t0.elapsed().as_secs_f64() > 0.8 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["prefsOpen"] = json!(self.prefs.open.is_some());
                let sr = ctx.content_rect();
                self.t_click(egui::pos2(sr.left() + 30.0, sr.bottom() - 30.0), egui::Modifiers::NONE);
                self.test_words = info.to_string();
                t.step = 5; t.t0 = Instant::now();
            }
            ("backdropflow", 5) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.6 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["prefsAfter"] = json!(self.prefs.open.is_some());
                self.cmd_youtube();
                self.test_words = info.to_string();
                t.step = 6; t.t0 = Instant::now();
            }
            ("backdropflow", 6) if t.t0.elapsed().as_secs_f64() > 0.8 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["urlOpen"] = json!(self.import.dlg.is_some());
                let sr = ctx.content_rect();
                self.t_click(egui::pos2(sr.left() + 30.0, sr.bottom() - 30.0), egui::Modifiers::NONE);
                self.test_words = info.to_string();
                t.step = 7; t.t0 = Instant::now();
            }
            ("backdropflow", 7) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.6 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["urlAfter"] = json!(self.import.dlg.is_some());
                info["pass"] = json!(info["helpOpen"] == true && info["afterDragOut"] == true && info["afterBackdrop"] == false && info["prefsOpen"] == true && info["prefsAfter"] == false && info["urlOpen"] == true && info["urlAfter"] == false);
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }            // 메뉴: 파일을 눌러 연 뒤 편집 위로 마우스만 옮기면 편집 메뉴가 열린다 (기존 layout.js)
            ("menuflow", 0) if t.t0.elapsed().as_secs_f64() > 3.0 => {
                self.t_click(egui::pos2(237.0, 31.0), egui::Modifiers::NONE);
                t.step = 1; t.t0 = Instant::now();
            }
            ("menuflow", 1) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.6 => {
                self.test_words = json!({ "fileOpen": egui::Popup::is_any_open(ctx) }).to_string();
                shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false);
                for k in 0..6 { self.t_queue(vec![egui::Event::PointerMoved(egui::pos2(237.0 + 9.0 * (k + 1) as f32, 31.0))], egui::Modifiers::NONE); }
                t.step = 2; t.t0 = Instant::now();
            }
            ("menuflow", 2) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.6 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["afterHover"] = json!(egui::Popup::is_any_open(ctx));
                shot(ctx, std::env::var("SS_SHOT3").ok().map(PathBuf::from), false);
                info["pass"] = json!(info["fileOpen"] == true && info["afterHover"] == true);
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }            // AI 연결: 왼쪽 [AI 연결] 누르기 → 상태 카드 → 제미나이에 틀린 키 저장(돈 안 드는 오류 확인) → 챗GPT [이 AI 로 대화하기] → 닫기 (임시 SS_USER_DATA_DIR 복사본)
            // 시스템 점검: 메뉴 → 점검 창 → (빈 런타임 폴더라 엔진 없음) [엔진 설치] → 실제 설치 스크립트를 -DryRun 으로 돌린 진행·완료 글 → 닫기
            ("sysflow", 0) if t.t0.elapsed().as_secs_f64() > 1.5 => {
                self.open_syscheck();
                t.step = 1; t.t0 = Instant::now();
            }
            ("sysflow", 1) if !self.sys.rows.is_empty() && self.test_words.is_empty() => { self.test_words = "rows".into(); t.t0 = Instant::now(); }
            ("sysflow", 1) if self.test_words == "rows" && self.sys.rects.iter().any(|x| x.0.ends_with(":install-engine")) && t.t0.elapsed().as_secs_f64() > 0.8 || t.step == 1 && t.t0.elapsed().as_secs_f64() > 40.0 => {
                shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false);
                let rows: Vec<Value> = self.sys.rows.iter().map(sermon_shorts::syscheck::row_json).collect();
                let mut info = json!({ "open": self.sys.open, "rows": rows, "progress": [] });
                let clip = self.sys.rects.iter().find(|x| x.0 == "clip").map(|x| x.1).unwrap_or(egui::Rect::EVERYTHING);
                match self.sys.rects.iter().find(|x| x.0.ends_with(":install-engine")).map(|x| x.1) {
                    Some(r) if !clip.contains_rect(r) && t.t0.elapsed().as_secs_f64() < 20.0 => {
                        self.t_queue(vec![egui::Event::PointerMoved(clip.center()), egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -120.0), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: egui::Modifiers::NONE }], egui::Modifiers::NONE);
                        self.t_queue(vec![], egui::Modifiers::NONE);
                        return self.test = Some(test);
                    }
                    Some(r) => self.t_click(r.center(), egui::Modifiers::NONE),
                    None => { info["noInstallBtn"] = json!(true); }
                }
                self.test_words = info.to_string();
                t.step = 2; t.t0 = Instant::now();
            }
            ("sysflow", 2) => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let id = self.sys.rows.iter().find(|r| r.actions.iter().any(|a| a.contains("engine"))).map(|r| r.id.to_string()).unwrap_or_else(|| "python".into());
                if let Some((None, m)) = self.sys.results.get(&id) { let p = info["progress"].as_array_mut().unwrap(); if p.last().and_then(|x| x.as_str()) != Some(m.as_str()) { p.push(json!(m)); } }
                info["installingSeen"] = json!(info["installingSeen"].as_bool().unwrap_or(false) || self.sys.installing);
                let done = matches!(self.sys.results.get(&id), Some((Some(_), _))) && !self.sys.installing && self.sys.rx.is_none();
                if done && info["doneSeen"] != true { info["doneSeen"] = json!(true); t.t0 = Instant::now(); }
                if done && info["doneSeen"] == true && t.t0.elapsed().as_secs_f64() > 0.8 && !self.sys.rows.is_empty() || t.t0.elapsed().as_secs_f64() > 90.0 {
                    info["result"] = json!(self.sys.results.get(&id).map(|r| json!([r.0, r.1])));
                    shot(ctx, std::env::var("SS_SHOT3").ok().map(PathBuf::from), false);
                    if let Some(r) = self.sys.rects.iter().find(|x| x.0 == "close").map(|x| x.1) { self.t_click(r.center(), egui::Modifiers::NONE); }
                    t.step = 3; t.t0 = Instant::now();
                }
                self.test_words = info.to_string();
            }
            ("sysflow", 3) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.8 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["closed"] = json!(!self.sys.open);
                let eng = info["rows"].as_array().and_then(|a| a.iter().find(|r| r["actions"].as_array().is_some_and(|x| x.iter().any(|y| y == "install-engine")))).cloned().unwrap_or(json!(null));
                info["pass"] = json!(info["open"] == true && eng["status"] != "ok" && info["installingSeen"] == true
                    && info["result"][0] == true && info["result"][1].as_str().unwrap_or("").contains("DryRun")
                    && info["progress"].as_array().is_some_and(|p| !p.is_empty()) && info["closed"] == true);
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            // AI 편집 대화: 편집기 영상(유튜브 주소 있음)으로 대화 → [구간 추천] → 후보 [이 구간으로 만들기] → 편집기 반영(공백 줄이기 포함) → 같은 구간이면 제목만 → [새로](자동 저장·다시 열기). AI 답은 SS_TEST_LLM_ANSWERS 의 가짜 답
            ("chatflow", 0) if t.t0.elapsed().as_secs_f64() > 2.0 => {
                if let Some(s) = self.project.rest.get_mut("source") { s["url"] = json!("https://youtu.be/uSE5pZB3gtQ"); s["title"] = json!("시험 설교"); }
                let ok = self.chat_use_editor_video();
                self.test_words = json!({ "useEditor": ok, "words": self.chat.video.as_ref().map(|v| v.words), "total": self.project.words.len() }).to_string();
                t.step = 1; t.t0 = Instant::now();
            }
            ("chatflow", 1) if t.t0.elapsed().as_secs_f64() > 1.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                match self.chat.rects.iter().find(|x| x.0 == "act:recommend").map(|x| x.1) { Some(r) => self.t_click(r.center(), egui::Modifiers::NONE), None => { info["noRecommend"] = json!(true); } }
                self.test_words = info.to_string();
                t.step = 2; t.t0 = Instant::now();
            }
            ("chatflow", 2) if self.test_input.is_empty() && !self.chat_busy() && self.chat.rects.iter().any(|x| x.0 == "pick:1") && t.t0.elapsed().as_secs_f64() > 1.5 || t.step == 2 && t.t0.elapsed().as_secs_f64() > 30.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["cands"] = json!(self.chat.msgs.iter().filter(|m| matches!(m, crate::ui_chat::M::Cand { .. })).count());
                shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false);
                match self.t_stable_rect("pick:1") { Some(r) => self.t_click(r.center(), egui::Modifiers::NONE), None if t.t0.elapsed().as_secs_f64() < 25.0 => return self.test = Some(test), None => { info["noPick"] = json!(true); } }
                self.test_words = info.to_string();
                t.step = 3; t.t0 = Instant::now();
            }
            ("chatflow", 3) if self.test_input.is_empty() && !self.chat_busy() && self.chat.rects.iter().any(|x| x.0 == "act:title") && t.t0.elapsed().as_secs_f64() > 1.5 || t.step == 3 && t.t0.elapsed().as_secs_f64() > 90.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let w = &self.project.words;
                info["kept"] = json!(w.iter().filter(|x| !x.del).count());
                info["outsideKept"] = json!(w.iter().enumerate().filter(|(i, x)| !x.del && !((12..=40).contains(i) || (50..=80).contains(i))).count());
                info["corr"] = json!(w.get(13).map(|x| x.text.clone()));
                info["title"] = json!(self.title); info["verse"] = json!(self.verse);
                info["gapCuts"] = json!(w.iter().filter(|x| x.extra.contains_key("gapCut")).count());
                info["dur"] = json!(edl::segments_duration(&self.segs));
                info["msgs"] = json!(self.chat.msgs.iter().map(|m| serde_json::to_value(m).ok().and_then(|v| v["k"].as_str().map(String::from)).unwrap_or_default()).collect::<Vec<_>>());
                info["replayText"] = json!(self.chat.msgs.iter().rev().find_map(|m| if let crate::ui_chat::M::Replay { t, .. } = m { Some(t.clone()) } else { None }));
                info["edited"] = json!(self.chat.video.as_ref().map(|v| v.edited));
                match self.t_stable_rect("act:title") { Some(r) => self.t_click(r.center(), egui::Modifiers::NONE), None if t.t0.elapsed().as_secs_f64() < 80.0 => return self.test = Some(test), None => { info["noTitleBtn"] = json!(true); } }
                self.test_words = info.to_string();
                t.step = 30; t.t0 = Instant::now();
            }
            // 하나만 고른 뒤 [한번에 적용] (다듬기 버튼은 고르기만 한다)
            ("chatflow", 30) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.7 => {
                match self.t_stable_rect("act:apply-picked") { Some(r) => self.t_click(r.center(), egui::Modifiers::NONE), None if t.t0.elapsed().as_secs_f64() < 20.0 => return self.test = Some(test), None => {} }
                t.step = 4; t.t0 = Instant::now();
            }
            ("chatflow", 4) if self.test_input.is_empty() && !self.chat_busy() && t.t0.elapsed().as_secs_f64() > 1.5 || t.step == 4 && t.t0.elapsed().as_secs_f64() > 30.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["title2"] = json!(self.title);
                info["kept2"] = json!(self.project.words.iter().filter(|x| !x.del).count());
                info["lastSys"] = json!(self.chat.msgs.iter().rev().find_map(|m| if let crate::ui_chat::M::Sys { t } = m { Some(t.clone()) } else { None }));
                shot(ctx, std::env::var("SS_SHOT3").ok().map(PathBuf::from), false);
                self.test_words = info.to_string();
                t.step = 40; t.t0 = Instant::now();
            }
            // 다듬기 여러 개 고르기 → [한번에 적용]: 늘어지지 않게 · 군말·반복 빼기 · 제목 다시 → 요청 한 번
            ("chatflow", s @ 40..=42) if self.test_input.is_empty() && !self.chat_busy() && t.t0.elapsed().as_secs_f64() > 0.7 => {
                let key = ["act:tight", "act:filler", "act:title"][(s - 40) as usize];
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                match self.t_stable_rect(key) { Some(r) => { info[format!("click{s}")] = json!([r.center().x, r.center().y, self.chat.picked.clone()]); self.t_click(r.center(), egui::Modifiers::NONE) }, None if t.t0.elapsed().as_secs_f64() < 20.0 => return self.test = Some(test), None => { info[format!("miss{s}")] = json!(true); } }
                self.test_words = info.to_string();
                t.step = s + 1; t.t0 = Instant::now();
            }
            ("chatflow", 43) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.7 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["picked"] = json!(self.chat.picked);
                shot(ctx, std::env::var("SS_SHOT4").ok().map(PathBuf::from), false);
                match self.t_stable_rect("act:apply-picked") { Some(r) => self.t_click(r.center(), egui::Modifiers::NONE), None if t.t0.elapsed().as_secs_f64() < 20.0 => return self.test = Some(test), None => {} }
                self.test_words = info.to_string();
                t.step = 44; t.t0 = Instant::now();
            }
            ("chatflow", 44) if self.test_input.is_empty() && !self.chat_busy() && t.t0.elapsed().as_secs_f64() > 2.0 || t.step == 44 && t.t0.elapsed().as_secs_f64() > 30.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let sent = std::fs::read_to_string(std::env::temp_dir().join("ss_llm_sent3.txt")).unwrap_or_default();
                info["multiPrompt"] = json!(sent.contains("3가지를 한 번에 모두 반영") && sent.contains("1. 늘어지지 않게") && sent.contains("2. \"그…\"") && sent.contains("3. 제목을 다시") && !sent.contains("구간은 그대로 둡니다"));
                info["pickedAfter"] = json!(self.chat.picked.len());
                info["title3"] = json!(self.title);
                let label = self.chat.msgs.iter().rev().find_map(|m| if let crate::ui_chat::M::User { t, .. } = m { Some(t.clone()) } else { None });
                info["multiLabel"] = json!(label);
                match self.t_stable_rect("new") { Some(r) => self.t_click(r.center(), egui::Modifiers::NONE), None if t.t0.elapsed().as_secs_f64() < 25.0 => return self.test = Some(test), None => { info["noNew"] = json!(true); } }
                self.test_words = info.to_string();
                t.step = 5; t.t0 = Instant::now();
            }
            ("chatflow", 5) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 1.5 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["videoAfterNew"] = json!(self.chat.video.is_some());
                let reopen = self.chat.msgs.iter().rev().find_map(|m| if let crate::ui_chat::M::Divider { reopen, .. } = m { reopen.clone() } else { None });
                info["reopenExists"] = json!(reopen.as_ref().is_some_and(|p| std::path::Path::new(p).exists()));
                info["logSaved"] = json!(sermon_shorts::theme::user_data_dir().join("chat_log.json").exists());
                let sent = std::fs::read_to_string(std::env::temp_dir().join("ss_llm_sent1.txt")).unwrap_or_default();
                info["pickPrompt"] = json!(sent.contains("1번 후보(#10~#90") && sent.contains("[편집 조건]") && sent.contains("[설교 자막]") && sent.contains("#0 ["));
                let kept = info["kept"].as_u64().unwrap_or(0);
                info["pass"] = json!(info["useEditor"] == true && info["cands"] == 2 && kept >= 40 && kept <= 60 && info["outsideKept"] == 0 && info["corr"] == "고침"
                    && info["title"] == "기도의 / 시작" && info["verse"] == "마태복음 6:13" && info["edited"] == true && info["replayText"].as_str().unwrap_or("").contains("편집기에 반영했습니다")
                    && info["title2"] == "새 제목" && info["kept2"] == info["kept"] && info["lastSys"].as_str().unwrap_or("").contains("구간은 그대로")
                    && info["videoAfterNew"] == false && info["reopenExists"] == true && info["logSaved"] == true && info["pickPrompt"] == true
                    && info["picked"] == json!(["tight", "filler", "title"]) && info["multiPrompt"] == true && info["pickedAfter"] == 0 && info["title3"] == "다듬은 제목");
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            // 정밀 인식: 실제 유튜브 자막으로 대화 → (가짜 AI 답) 두 구간 → 필요한 부분 받기 → 위스퍼로 다시 알아듣기 → 편집기
            ("chatprecise", 0) if t.t0.elapsed().as_secs_f64() > 1.5 => {
                // SS_TEST_YTURL 로 다른 주소 (예: 재생목록 주소 …&list=…&index=13 — 사관님 보고 '다른 영상 자막·위스퍼 싱크')
                self.chat_load(std::env::var("SS_TEST_YTURL").unwrap_or_else(|_| "https://www.youtube.com/watch?v=9Tmjg3ESEyc".into()));
                t.step = 1; t.t0 = Instant::now();
            }
            ("chatprecise", 1) if !self.chat_busy() && self.chat.video.is_some() && t.t0.elapsed().as_secs_f64() > 1.0 => {
                let g = self.chat.shared.lock().unwrap();
                let w = g.as_ref().map(|s| s.words.clone()).unwrap_or_default();
                drop(g);
                let yt = |a: usize, b: usize| w[a..=b.min(w.len() - 1)].iter().map(|x| json!([x.text, x.start, x.end])).collect::<Vec<_>>();
                self.test_words = json!({ "ytWords": w.len(), "precisePref": self.chat.prefs["precise"], "engine": sermon_shorts::stt::engine_label(), "yt1": yt(1500, 1560), "yt2": yt(1580, 1620) }).to_string();
                self.chat_send("1번 구간으로 만들어 줘".into(), None);
                t.step = 2; t.t0 = Instant::now();
            }
            ("chatprecise", 2) if !self.chat_busy() && self.chat.msgs.iter().any(|m| matches!(m, crate::ui_chat::M::Replay { .. })) && t.t0.elapsed().as_secs_f64() > 1.0 || t.step == 2 && t.t0.elapsed().as_secs_f64() > 900.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                if self.dirty { self.recompute(); }
                let w = &self.project.words;
                let kept: Vec<&Word> = w.iter().filter(|x| !x.del).collect();
                let norm = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>();
                let yt_text: String = ["yt1", "yt2"].iter().flat_map(|k| info[*k].as_array().cloned().unwrap_or_default()).map(|x| norm(x[0].as_str().unwrap_or(""))).collect();
                let new_text: String = kept.iter().map(|x| norm(&x.text)).collect();
                // 글자 겹침 (두 글의 공통 글자 비율, 순서 무시 어림)
                let mut pool: HashMap<char, i64> = HashMap::new();
                for c in yt_text.chars() { *pool.entry(c).or_default() += 1; }
                let mut common = 0;
                for c in new_text.chars() { if let Some(v) = pool.get_mut(&c) { if *v > 0 { *v -= 1; common += 1; } } }
                let sim = common as f64 / yt_text.chars().count().max(1) as f64;
                let replay = self.chat.msgs.iter().rev().find_map(|m| if let crate::ui_chat::M::Replay { t, .. } = m { Some(t.clone()) } else { None }).unwrap_or_default();
                info["replay"] = json!(replay);
                info["kept"] = json!(kept.len()); info["words"] = json!(w.len());
                info["sim"] = json!(sim);
                info["sample"] = json!(kept.iter().take(14).map(|x| json!([x.text, (x.start * 1000.0).round() / 1000.0, (x.end * 1000.0).round() / 1000.0, x.stt_text])).collect::<Vec<_>>());
                info["segs"] = json!(self.segs.len());
                info["sane"] = json!(w.iter().all(|x| x.timed() && x.end > x.start) && w.windows(2).all(|p| p[1].start >= p[0].start - 1e-6));
                info["src"] = json!(self.project.source_path);
                let ok = replay.contains("다시 맞췄습니다") && sim > 0.6 && info["sane"] == true && kept.len() > 30 && self.segs.len() >= 2;
                info["pass"] = json!(ok);
                // 두 번째 자막 칸 미세 조정을 열어 단어 막대와 파형을 화면에 (눈으로 확인용)
                if let Some(b) = self.blocks.iter().filter(|b| b.line.is_some()).nth(3).cloned() { let li = (b.from..b.to).rev().find(|&k| !self.project.words[k].del).unwrap_or(b.from); self.open_fine(b.from, li); }
                self.test_words = info.to_string();
                t.step = 3; t.t0 = Instant::now();
            }
            ("chatprecise", 3) if self.trim.as_ref().is_some_and(|x| x.wpcm.is_some()) && t.t0.elapsed().as_secs_f64() > 1.5 || t.step == 3 && t.t0.elapsed().as_secs_f64() > 20.0 => {
                shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false);
                if let Some(p) = &t.report { let v: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({})); let _ = std::fs::write(p, serde_json::to_string_pretty(&v).unwrap()); }
                self.unsaved = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 9;
            }            // AI 쇼츠 추천·용어 교정: 추천 창 → [분석](실제 유튜브 정보·자막 + 가짜 제미나이 답) → 후보 [이 구간으로 만들기](구간 받기·자막) → 제목·본문·구간 → [용어 교정](가짜 답)
            ("recflow", 0) if t.t0.elapsed().as_secs_f64() > 1.5 => {
                if !self.rec.open { self.cmd_ai_recommend(); self.rec.url = "https://www.youtube.com/watch?v=9Tmjg3ESEyc".into(); return self.test = Some(test); }
                let ar = self.rec.rects.iter().find(|x| x.0 == "analyze").map(|x| x.1); if let Some(r) = self.t_stable("analyze", ar) { self.t_click(r.center(), egui::Modifiers::NONE); t.step = 1; t.t0 = Instant::now(); }
            }
            ("recflow", 1) if self.rec.result.is_some() && t.t0.elapsed().as_secs_f64() > 1.0 || t.step == 1 && t.t0.elapsed().as_secs_f64() > 120.0 => {
                let res = self.rec.result.clone().unwrap_or(json!({}));
                let cands = res["candidates"].as_array().cloned().unwrap_or_default();
                let idx = cands.iter().position(|c| c["shortsTitle"] == "시험 후보");
                let mut info = json!({ "cands": cands.len(), "order": cands.iter().map(|c| c["score"].clone()).collect::<Vec<_>>(), "idx": idx, "sermon": res["sermon"]["title"], "video": res["videoTitle"] });
                let sent = std::fs::read_to_string(std::env::temp_dir().join("ss_gemini_sent0.json")).unwrap_or_default();
                info["promptOk"] = json!(sent.contains("[추천 조건]") && sent.contains("- 길이: 각 60~90초") && sent.contains("responseSchema"));
                shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false);
                let sr = idx.and_then(|i| self.rec.rects.iter().find(|x| x.0 == format!("select:{i}")).map(|x| x.1));
                match self.t_stable("select", sr) { Some(r) => self.t_click(r.center(), egui::Modifiers::NONE), None if t.t0.elapsed().as_secs_f64() < 20.0 => return self.test = Some(test), None => { info["noSelect"] = json!(true); } }
                self.test_words = info.to_string();
                t.step = 2; t.t0 = Instant::now();
            }
            ("recflow", 2) if self.import.dlg.is_none() && self.rec.pending.is_none() && self.tidy.is_none() && !self.project.words.is_empty() && t.t0.elapsed().as_secs_f64() > 4.0 || t.step == 2 && t.t0.elapsed().as_secs_f64() > 300.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["title"] = json!(self.title); info["verse"] = json!(self.verse);
                info["words"] = json!(self.project.words.len()); info["kept"] = json!(self.project.words.iter().filter(|w| !w.del).count());
                info["srcUrl"] = self.project.rest.get("source").map(|s| s["url"].clone()).unwrap_or(Value::Null);
                self.cmd_ai_correct();
                self.test_words = info.to_string();
                t.step = 3; t.t0 = Instant::now();
            }
            ("recflow", 3) if self.ai_can_correct() && t.t0.elapsed().as_secs_f64() > 1.0 || t.step == 3 && t.t0.elapsed().as_secs_f64() > 30.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let w = &self.project.words;
                info["corrected"] = json!(w.iter().filter(|x| x.text == "교정됨").count());
                info["delCorrected"] = json!(w.iter().filter(|x| x.del && x.text == "교정됨").count());
                info["toast"] = json!(self.toast.as_ref().map(|x| x.0.clone()));
                shot(ctx, std::env::var("SS_SHOT3").ok().map(PathBuf::from), false);
                let kept = info["kept"].as_u64().unwrap_or(0);
                info["pass"] = json!(info["cands"] == 2 && info["order"] == json!([9, 7]) && info["promptOk"] == true && info["title"] == "시험 후보" && info["verse"] == "행 5:27-32"
                    && kept > 20 && info["srcUrl"] == "https://www.youtube.com/watch?v=9Tmjg3ESEyc" && info["corrected"].as_u64().unwrap_or(0) > 0 && info["delCorrected"] == 0
                    && info["toast"].as_str().unwrap_or("").starts_with("교정 완료"));
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            // 자동 업데이트: [업데이트 확인] → 받기·해시·풀기 → 위쪽 알림 줄 → 창 닫기 → 바꿔 끼우기 (로컬 가짜 릴리스, tools\update_e2e.ps1 -PrepareOnly)
            ("updflow", 0) if t.t0.elapsed().as_secs_f64() > 1.0 => {
                self.test_words = json!({ "before": format!("{:?}", self.upd.u.status()) }).to_string();
                self.cmd_update_check();
                t.step = 1; t.t0 = Instant::now();
            }
            ("updflow", 1) if !self.upd.u.busy() && t.t0.elapsed().as_secs_f64() > 1.0 || t.step == 1 && t.t0.elapsed().as_secs_f64() > 60.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["status"] = json!(format!("{:?}", self.upd.u.status()));
                info["toast"] = json!(self.toast.as_ref().map(|x| x.0.clone()));
                shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false);
                info["pass"] = json!(info["status"].as_str().unwrap_or("").starts_with("Ready") && info["toast"].as_str().unwrap_or("").contains("준비됨"));
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                t.step = 2; t.t0 = Instant::now();
            }
            ("updflow", 2) if t.t0.elapsed().as_secs_f64() > 1.0 => { ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 3; }
            // 부드러운 미리보기: 유튜브에서 받은 영상(기준 화면 드묾)을 열면 미리보기용 영상을 만들어 바꾼다 → 지운 곳 건너뛰며 재생
            ("smoothpreview", 0) => {
                if self.proxy.using.is_some() || t.t0.elapsed().as_secs_f64() > 240.0 {
                    let mut last = self.project.words.first().map(|w| w.start).unwrap_or(0.0);
                    for w in self.project.words.iter_mut() { if w.start - last > 3.0 { w.del = true; if w.end - last > 3.6 { last = w.end; } } }
                    self.edited = true; self.recompute();
                    self.test_words = json!({ "proxySecs": t.t0.elapsed().as_secs_f64(), "using": self.proxy.using.as_ref().map(|p| p.to_string_lossy().to_string()), "playerPath": self.player.path.as_ref().map(|p| p.to_string_lossy().to_string()), "status": self.proxy.status.as_ref().map(|s| s.0.clone()), "source": self.project.source_path.to_string_lossy() }).to_string();
                    shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false);
                    self.player.seek(0.0); self.player.play();
                    t.log.clear(); t.t0 = Instant::now(); t.step = 1;
                } else { ctx.request_repaint_after(std::time::Duration::from_millis(300)); }
            }
            ("smoothpreview", 1) if t.t0.elapsed().as_secs_f64() > 15.0 => {
                self.player.stop();
                let mut s: Vec<f64> = t.log.windows(2).map(|w| (w[1].0 - w[0].0) * 1000.0).collect();
                s.sort_by(|a, b| a.partial_cmp(b).unwrap());
                let q = |p: f64| s.get(((s.len() as f64 - 1.0) * p) as usize).copied().unwrap_or(0.0);
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["fps"] = json!(t.log.len() as f64 / 15.0); info["gapMs"] = json!({ "median": q(0.5), "p95": q(0.95), "max": s.last().copied().unwrap_or(0.0) }); info["underruns"] = json!(self.player.underruns());
                let using = info["using"].as_str().unwrap_or("").to_string();
                info["pass"] = json!(!using.is_empty() && info["playerPath"] == info["using"] && std::path::Path::new(&using).exists() && info["source"] != info["using"] && info["status"] == "부드러운 미리보기" && info["fps"].as_f64().unwrap_or(0.0) > 20.0);
                // 표시를 눌러 끄기 → 원본으로
                if let Some(r) = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("proxy-badge"))) { self.t_click(r.center(), egui::Modifiers::NONE); }
                self.test_words = info.to_string();
                t.step = 2; t.t0 = Instant::now();
            }
            ("smoothpreview", 2) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 1.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["afterOff"] = json!({ "player": self.player.path.as_ref().map(|p| p.to_string_lossy().to_string()), "status": self.proxy.status.as_ref().map(|s| s.0.clone()), "setting": sermon_shorts::settings::load()["previewProxy"] });
                let ok_off = info["afterOff"]["player"] == info["source"] && info["afterOff"]["status"].is_null() && info["afterOff"]["setting"] == false;
                info["pass"] = json!(info["pass"] == true && ok_off);
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 9;
            }
            // 단어 수정 칸: 글을 고친 뒤 Enter 없이 다른 곳을 눌러도 적용 (맥 한글 입력기), Esc 는 취소
            ("wordblur", 0) if t.t0.elapsed().as_secs_f64() > 3.0 => {
                let wid = self.project.words.iter().position(|w| !w.del).unwrap_or(0);
                self.caret = wid; self.edit_word();
                self.test_words = json!({ "wid": wid, "before": self.project.words[wid].text }).to_string();
                t.step = 1; t.t0 = Instant::now();
            }
            ("wordblur", 1) if t.t0.elapsed().as_secs_f64() > 0.8 => { self.t_text("고친말"); t.step = 2; t.t0 = Instant::now(); }
            ("wordblur", 2) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.6 => {
                let c = ctx.content_rect().center_top() + egui::vec2(0.0, 30.0);
                self.t_click(c, egui::Modifiers::NONE);
                t.step = 3; t.t0 = Instant::now();
            }
            ("wordblur", 3) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.8 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let wid = info["wid"].as_u64().unwrap_or(0) as usize;
                info["afterBlur"] = json!(self.project.words[wid].text);
                info["editOpen"] = json!(self.word_edit.is_some());
                // 두 번째: 고친 뒤 Esc → 그대로
                self.caret = wid; self.edit_word();
                self.test_words = info.to_string();
                t.step = 4; t.t0 = Instant::now();
            }
            ("wordblur", 4) if t.t0.elapsed().as_secs_f64() > 0.8 => { self.t_text("취소될말"); self.t_key(egui::Key::Escape, egui::Modifiers::NONE); t.step = 5; t.t0 = Instant::now(); }
            ("wordblur", 5) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.8 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let wid = info["wid"].as_u64().unwrap_or(0) as usize;
                info["afterEsc"] = json!(self.project.words[wid].text);
                // 세 번째: 맥 한글 입력기처럼 마지막 글자가 아직 조합 중(Preedit)일 때 다른 곳을 누름 (맥은 이때 아무 사건도 안 보냄)
                self.caret = wid; self.edit_word();
                self.test_words = info.to_string();
                t.step = 6; t.t0 = Instant::now();
            }
            ("wordblur", 6) if t.t0.elapsed().as_secs_f64() > 0.8 => {
                let n = egui::Modifiers::NONE;
                self.t_queue(vec![egui::Event::Ime(egui::ImeEvent::Enabled)], n);
                self.t_queue(vec![egui::Event::Ime(egui::ImeEvent::Preedit { text: "ㅅ".into(), active_range_chars: Some(1..1) })], n);
                self.t_queue(vec![egui::Event::Ime(egui::ImeEvent::Preedit { text: "새".into(), active_range_chars: Some(1..1) })], n);
                self.t_queue(vec![egui::Event::Ime(egui::ImeEvent::Preedit { text: "".into(), active_range_chars: None }), egui::Event::Ime(egui::ImeEvent::Commit("새".into()))], n);
                self.t_queue(vec![egui::Event::Ime(egui::ImeEvent::Preedit { text: "ㅁ".into(), active_range_chars: Some(1..1) })], n);
                self.t_queue(vec![egui::Event::Ime(egui::ImeEvent::Preedit { text: "말".into(), active_range_chars: Some(1..1) })], n);
                t.step = 7; t.t0 = Instant::now();
            }
            ("wordblur", 7) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.5 => {
                let c = ctx.content_rect().center_top() + egui::vec2(0.0, 30.0);
                self.t_click(c, egui::Modifiers::NONE);
                t.step = 8; t.t0 = Instant::now();
            }
            ("wordblur", 8) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.8 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let wid = info["wid"].as_u64().unwrap_or(0) as usize;
                info["afterPreeditBlur"] = json!(self.project.words[wid].text);
                // 네 번째: 출력 자막 칸에서도 같은 맥 순서 (끝에 ‘끝’을 조합 중인 채로 다른 곳 누르기)
                let b = self.blocks.iter().find(|b| b.line.is_some()).cloned().unwrap();
                info["lineBefore"] = json!(self.lines[b.line.unwrap()].text);
                info["blockFrom"] = json!(b.from);
                self.focus_line = self.lines[b.line.unwrap()].parts.first().map(|p| (crate::caption_edit::Anchor { id: p.id, from: p.from }, self.lines[b.line.unwrap()].text.chars().count()));
                self.test_words = info.to_string();
                t.step = 10; t.t0 = Instant::now();
            }
            ("wordblur", 10) if t.t0.elapsed().as_secs_f64() > 0.8 => {
                let n = egui::Modifiers::NONE;
                self.t_queue(vec![egui::Event::Ime(egui::ImeEvent::Enabled)], n);
                self.t_queue(vec![egui::Event::Ime(egui::ImeEvent::Preedit { text: "ㄷ".into(), active_range_chars: Some(1..1) })], n);
                self.t_queue(vec![egui::Event::Ime(egui::ImeEvent::Preedit { text: "끝".into(), active_range_chars: Some(1..1) })], n);
                t.step = 11; t.t0 = Instant::now();
            }
            ("wordblur", 11) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.5 => {
                let c = ctx.content_rect().center_top() + egui::vec2(0.0, 30.0);
                self.t_click(c, egui::Modifiers::NONE);
                t.step = 12; t.t0 = Instant::now();
            }
            ("wordblur", 12) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.8 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let from = info["blockFrom"].as_u64().unwrap_or(0) as usize;
                let line = self.blocks.iter().find(|b| b.from == from).and_then(|b| b.line).map(|li| self.lines[li].text.clone());
                info["lineAfter"] = json!(line);
                let want = format!("{}끝", info["lineBefore"].as_str().unwrap_or(""));
                info["pass"] = json!(info["afterBlur"] == "고친말" && info["editOpen"] == false && info["afterEsc"] == "고친말" && info["afterPreeditBlur"] == "새말" && info["lineAfter"].as_str() == Some(want.as_str()));
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                self.unsaved = false; ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 13;
            }
            // 테마 편집기: 기본 테마를 고친 뒤 [이 테마 사용] → 복제 물음(예) → 이름(Enter) → 복제본이 저장·적용돼야 한다
            ("themeapply", 0) if t.t0.elapsed().as_secs_f64() > 1.0 => { self.cmd_edit_theme(); t.step = 1; t.t0 = Instant::now(); }
            ("themeapply", 1) if self.theme_ed.ed.as_ref().is_some_and(|e| e.rendered) && t.t0.elapsed().as_secs_f64() > 1.0 => {
                if let Some(e) = self.theme_ed.ed.as_mut() { let y = e.theme["title"]["y"].as_f64().unwrap_or(0.0); e.theme["title"]["y"] = json!(y + 40.0); e.dirty = true; }
                let r = self.theme_ed.ed.as_ref().and_then(|e| e.rects.iter().find(|x| x.0 == "apply").map(|x| x.1));
                let Some(r) = self.t_stable("ta-apply", r) else { return self.test = Some(test) };
                self.test_words = json!({ "id0": self.theme["id"] }).to_string();
                self.t_click(r.center(), egui::Modifiers::NONE);
                t.step = 2; t.t0 = Instant::now();
            }
            ("themeapply", 2) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.8 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["asked"] = json!(self.theme_ed.ed.as_ref().is_some_and(|e| e.ask_open()));
                shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false);
                self.test_words = info.to_string();
                self.t_key(egui::Key::Enter, egui::Modifiers::NONE);
                t.step = 3; t.t0 = Instant::now();
            }
            ("themeapply", 3) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 1.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["active"] = self.theme["id"].clone();
                info["activeName"] = self.theme["name"].clone();
                info["saved"] = sermon_shorts::settings::load()["activeThemeId"].clone();
                let id = self.theme["id"].as_str().unwrap_or("").to_string();
                info["file"] = json!(sermon_shorts::theme::user_data_dir().join("themes").join(format!("{id}.json")).exists());
                info["pass"] = json!(info["asked"] == true && id.starts_with("user-") && info["saved"] == info["active"] && info["file"] == true && info["activeName"].as_str().unwrap_or("").contains("복사본"));
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 9;
            }
            // 메인 화면에서 고른 로고가 내보낸 영상에도 나오는지 (빨간 네모 로고 → 내보내기 → 화면 한 장의 로고 자리 색)
            ("logoexport", 0) if t.t0.elapsed().as_secs_f64() > 3.0 => {
                let red = std::env::temp_dir().join("ss_red_logo.png");
                let _ = image::RgbaImage::from_pixel(200, 200, image::Rgba([230, 20, 20, 255])).save(&red);
                self.choose_logo_file(&red);
                self.theme["logo"]["show"] = json!(true); self.theme["churchName"]["show"] = json!(true); self.theme["logo"]["path"] = json!("assets/images/logo-default.png");
                let out = PathBuf::from(t.report.clone().unwrap()).with_extension("mp4");
                let _ = std::fs::remove_file(&out);
                self.test_words = json!({ "logoPath": self.logo_path(), "themeLogo": self.theme["logo"], "settingsLogo": self.settings["template"]["logoPath"] }).to_string();
                self.export_to(out);
                t.step = 1; t.t0 = Instant::now();
            }
            ("logoexport", 1) if self.export_view.is_some() || t.t0.elapsed().as_secs_f64() > 200.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let mp4 = self.export_view.as_ref().map(|v| v.done.out.clone());
                let png = std::env::temp_dir().join("ss_logo_frame.png");
                let _ = std::fs::remove_file(&png);
                if let Some(m) = &mp4 { let _ = sermon_shorts::media::command("ffmpeg").args(["-y", "-v", "error", "-ss", "1", "-i"]).arg(m).args(["-frames:v", "1"]).arg(&png).status(); }
                // 로고 자리: 테마의 logo x·y·height 또는 묶음(교회 이름 옆) — 아래쪽 25% 안의 빨간 화소 수로 본다
                let reds = image::open(&png).ok().map(|im| { let im = im.to_rgb8(); let (w, h) = im.dimensions(); let mut n = 0u64; for y in (h * 3 / 4)..h { for x in 0..w { let p = im.get_pixel(x, y).0; if p[0] > 180 && p[1] < 80 && p[2] < 80 { n += 1; } } } n });
                info["redPixels"] = json!(reds);
                info["frame"] = json!(png.to_string_lossy());
                info["pass"] = json!(reds.unwrap_or(0) > 1500);
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                self.unsaved = false; ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 9;
            }
            // 내보내기 멈추기: 내보내기 시작 → 영상 만드는 중 [멈추기] → 파일 없음·오류 창 없음·다시 내보낼 수 있음
            ("exportstop", 0) if t.t0.elapsed().as_secs_f64() > 3.0 => {
                let out = PathBuf::from(t.report.clone().unwrap()).with_extension("mp4");
                let _ = std::fs::remove_file(&out);
                self.test_words = json!({ "out": out.to_string_lossy() }).to_string();
                self.export_to(out);
                t.step = 1; t.t0 = Instant::now();
            }
            ("exportstop", 1) if self.export.as_ref().is_some_and(|j| j.progress.lock().map(|p| p.stage.contains("영상") && p.pct > 15.0).unwrap_or(false)) || t.t0.elapsed().as_secs_f64() > 60.0 => {
                let r = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("export-stop")));
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["pctAtStop"] = json!(self.export.as_ref().map(|j| j.progress.lock().map(|p| p.pct).unwrap_or(0.0)));
                if let Some(r) = r { self.t_click(r.center(), egui::Modifiers::NONE); } else { info["noStopBtn"] = json!(true); }
                self.test_words = info.to_string();
                t.step = 2; t.t0 = Instant::now();
            }
            ("exportstop", 2) if self.export.is_none() && t.t0.elapsed().as_secs_f64() > 0.5 || t.step == 2 && t.t0.elapsed().as_secs_f64() > 30.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let out = PathBuf::from(info["out"].as_str().unwrap_or(""));
                info["stopSecs"] = json!(t.t0.elapsed().as_secs_f64());
                info["fileLeft"] = json!(out.exists());
                info["errorWindow"] = json!(self.export_error.is_some() || self.export_view.is_some());
                info["toast"] = json!(self.toast.as_ref().map(|x| x.0.clone()));
                info["pass"] = json!(self.export.is_none() && !out.exists() && info["errorWindow"] == false && info["toast"] == sermon_shorts::export::CANCELLED && info["stopSecs"].as_f64().unwrap_or(99.0) < 10.0);
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                self.unsaved = false; ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 9;
            }
            // AI 편집 대화 접기 → 오른쪽 띠가 보이고 접은 상태가 저장됨 → 띠를 눌러 다시 펼침
            ("chatfold", 0) if t.t0.elapsed().as_secs_f64() > 3.0 => {
                match self.t_stable_rect("fold") { Some(r) => self.t_click(r.center(), egui::Modifiers::NONE), None if t.t0.elapsed().as_secs_f64() < 20.0 => return self.test = Some(test), None => {} }
                t.step = 1; t.t0 = Instant::now();
            }
            ("chatfold", 1) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.8 => {
                let strip = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("chat-strip-rect")));
                let saved = std::fs::read_to_string(sermon_shorts::theme::user_data_dir().join("layout.json")).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).map(|v| v["chat_hidden"].clone()).unwrap_or(Value::Null);
                self.test_words = json!({ "openAfterFold": self.chat_open, "strip": strip.map(|r| [r.left(), r.top(), r.width(), r.height()]), "savedHidden": saved }).to_string();
                shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false);
                if let Some(r) = strip { self.t_click(r.center(), egui::Modifiers::NONE); }
                t.step = 2; t.t0 = Instant::now();
            }
            ("chatfold", 2) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.8 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["openAfterClick"] = json!(self.chat_open);
                info["pass"] = json!(info["openAfterFold"] == false && info["strip"].is_array() && info["savedHidden"] == true && self.chat_open);
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 9;
            }
            // 처음 쓰는 사람: 영상을 불러온 뒤 입력 칸을 비운 채 [보내기] → 구간 추천이 시작돼 후보 카드가 나온다
            ("chatsend", 0) if t.t0.elapsed().as_secs_f64() > 2.0 => {
                if let Some(s) = self.project.rest.get_mut("source") { s["url"] = json!("https://youtu.be/uSE5pZB3gtQ"); s["title"] = json!("시험 설교"); }
                let ok = self.chat_use_editor_video();
                self.chat_input.clear();
                self.test_words = json!({ "useEditor": ok }).to_string();
                t.step = 1; t.t0 = Instant::now();
            }
            ("chatsend", 1) if t.t0.elapsed().as_secs_f64() > 1.0 => {
                match self.t_stable_rect("send") { Some(r) => self.t_click(r.center(), egui::Modifiers::NONE), None if t.t0.elapsed().as_secs_f64() < 15.0 => return self.test = Some(test), None => {} }
                t.step = 2; t.t0 = Instant::now();
            }
            ("chatsend", 2) if self.test_input.is_empty() && !self.chat_busy() && self.chat.rects.iter().any(|x| x.0 == "pick:1") && t.t0.elapsed().as_secs_f64() > 1.5 || t.step == 2 && t.t0.elapsed().as_secs_f64() > 30.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["cands"] = json!(self.chat.msgs.iter().filter(|m| matches!(m, crate::ui_chat::M::Cand { .. })).count());
                let sent = std::fs::read_to_string(std::env::temp_dir().join("ss_llm_sent0.txt")).unwrap_or_default();
                info["recommendPrompt"] = json!(sent.contains("추천해 줘"));
                info["userBubble"] = json!(self.chat.msgs.iter().rev().find_map(|m| if let crate::ui_chat::M::User { t } = m { Some(t.clone()) } else { None }));
                shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false);
                info["pass"] = json!(info["useEditor"] == true && info["cands"] == 2 && info["recommendPrompt"] == true);
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                self.unsaved = false; ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 9;
            }
            // 칸 크기 끌기: 왼쪽 칸 +80, 대화 칸 60 넓게, 파형 60 높게, 디자인 탭 50 높게 → layout.json 저장 → 왼쪽 손잡이 두 번 누르기는 기본으로
            ("panes", 0) if t.t0.elapsed().as_secs_f64() > 3.0 => {
                let ids = ["left", "chat", "wave", "tabs"];
                let rs: Vec<Option<egui::Rect>> = ids.iter().map(|i| crate::ui_panes::rect_of(ctx, i)).collect();
                if rs.iter().any(|r| r.is_none()) || self.t_stable("pane-left", rs[0]).is_none() { return self.test = Some(test); }
                self.test_words = json!({ "before": [self.panes.left, self.panes.chat, self.panes.wave, self.panes.tabs], "rects": rs.iter().map(|r| { let r = r.unwrap(); json!([r.left(), r.top(), r.right(), r.bottom()]) }).collect::<Vec<_>>() }).to_string();
                let n = egui::Modifiers::NONE;
                for (r, dv) in [(rs[0].unwrap(), egui::vec2(80.0, 0.0)), (rs[1].unwrap(), egui::vec2(-60.0, 0.0)), (rs[2].unwrap(), egui::vec2(0.0, -60.0)), (rs[3].unwrap(), egui::vec2(0.0, -50.0))] {
                    let p0 = r.center();
                    self.t_queue(vec![egui::Event::PointerMoved(p0)], n);
                    self.t_press(p0, n, true);
                    for k in 1..=8 { self.t_queue(vec![egui::Event::PointerMoved(p0 + dv * (k as f32 / 8.0))], n); }
                    self.t_press(p0 + dv, n, false);
                    self.t_queue(vec![], n);
                    self.t_queue(vec![], n);
                }
                t.step = 1; t.t0 = Instant::now();
            }
            ("panes", 1) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.8 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["after"] = json!([self.panes.left, self.panes.chat, self.panes.wave, self.panes.tabs]);
                info["saved"] = std::fs::read_to_string(sermon_shorts::theme::user_data_dir().join("layout.json")).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).unwrap_or(Value::Null);
                shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false);
                self.test_words = info.to_string();
                if let Some(r) = crate::ui_panes::rect_of(ctx, "left") { self.t_dbl(r.center()); }
                t.step = 2; t.t0 = Instant::now();
            }
            ("panes", 2) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.8 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["afterReset"] = json!(self.panes.left);
                let b: Vec<f64> = info["before"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
                let a: Vec<f64> = info["after"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
                let near = |x: f64, y: f64| (x - y).abs() < 3.0;
                info["pass"] = json!(near(a[0], b[0] + 80.0) && near(a[1], b[1] + 60.0) && near(a[2], b[2] + 60.0) && near(a[3], b[3] + 50.0) && info["saved"]["left"].as_f64().is_some_and(|x| near(x, a[0])) && near(self.panes.left as f64, 440.0));
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 3;
            }
            // 체크 상자 Shift 범위 선택: 1번 칸 누르기 → Shift+3번 (1~3 선택) → Shift+2번 다시 누르기 (2~3 해제, 1은 그대로)
            ("checkrange", 0) if t.t0.elapsed().as_secs_f64() > 3.0 => {
                let r = self.check_rects.first().map(|x| x.1);
                let Some(r) = self.t_stable("chk1", r) else { return self.test = Some(test) };
                self.t_click(r.center(), egui::Modifiers::NONE);
                t.step = 1; t.t0 = Instant::now();
            }
            ("checkrange", 1) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.6 => {
                let r = self.check_rects.get(2).map(|x| x.1);
                let Some(r) = self.t_stable("chk4", r) else { return self.test = Some(test) };
                self.t_click(r.center(), egui::Modifiers::SHIFT);
                t.step = 2; t.t0 = Instant::now();
            }
            ("checkrange", 2) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.6 => {
                let st = |a: &App| -> Vec<bool> { a.check_rects.iter().take(7).map(|(f, _)| { let b = a.blocks.iter().find(|b| b.from == *f).unwrap(); let live: Vec<_> = (b.from..b.to).filter(|&i| !a.project.words[i].del).collect(); !live.is_empty() && live.iter().all(|&i| a.checked.contains(&a.project.words[i].id)) }).collect() };
                let mut info0: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({})); info0["afterShift"] = json!(st(self)); info0["anchor2"] = json!(self.check_anchor); self.test_words = info0.to_string();
                let r = self.check_rects.get(1).map(|x| x.1);
                let Some(r) = self.t_stable("chk2", r) else { return self.test = Some(test) };
                shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false);
                self.t_click(r.center(), egui::Modifiers::SHIFT);
                t.step = 3; t.t0 = Instant::now();
            }
            ("checkrange", 3) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.6 => {
                let st = |a: &App| -> Vec<bool> { a.check_rects.iter().take(7).map(|(f, _)| { let b = a.blocks.iter().find(|b| b.from == *f).unwrap(); let live: Vec<_> = (b.from..b.to).filter(|&i| !a.project.words[i].del).collect(); !live.is_empty() && live.iter().all(|&i| a.checked.contains(&a.project.words[i].id)) }).collect() };
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["afterShift2"] = json!(st(self));
                let a = info["afterShift"].clone();
                let b = info["afterShift2"].clone();
                info["pass"] = json!(a == json!([true, true, true, false, false, false, false]) && b == json!([true, false, false, false, false, false, false]));
                shot(ctx, std::env::var("SS_SHOT3").ok().map(PathBuf::from), false);
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                t.step = 4; t.t0 = Instant::now();
            }
            ("checkrange", 4) if t.t0.elapsed().as_secs_f64() > 0.8 => { self.unsaved = false; ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 5; }
            // 교인 자료: 화면 열기(편집 중인 자막을 원고로) → 요약·묵상카드·소그룹 고르고 [만들기] (가짜 AI 답, 설교와 대조까지)
            //  → 만든 자료 미리보기 → 글 고치기가 미리보기에 반영 → PDF·카드 PNG·홈페이지 글 저장 → 설교 전달 점검
            ("materialsflow", 0) if t.t0.elapsed().as_secs_f64() > 1.5 => {
                self.page = Page::Materials;
                t.step = 1; t.t0 = Instant::now();
            }
            ("materialsflow", 1) if t.t0.elapsed().as_secs_f64() > 1.0 => {
                let r = self.materials.rects.iter().find(|x| x.0 == "go").map(|x| x.1);
                let Some(r) = self.t_stable("mat-go", r) else { return self.test = Some(test) };
                let sermon = self.mstore()["sermon"].as_str().unwrap_or("").chars().count();
                self.mstore()["selected"] = json!(["summary", "cards", "smallgroup"]);
                shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false);
                self.test_words = json!({ "sermonChars": sermon, "note": self.mstore()["sourceNote"] }).to_string();
                self.t_click(r.center(), egui::Modifiers::NONE);
                t.step = 2; t.t0 = Instant::now();
            }
            ("materialsflow", 2) if self.materials.page == ui_materials::MPage::Results && self.materials.status.values().all(|s| s == "done" || s.starts_with("err")) && t.t0.elapsed().as_secs_f64() > 1.0 || t.step == 2 && t.t0.elapsed().as_secs_f64() > 60.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let res = self.mstore()["results"].clone();
                info["made"] = json!(res.as_object().map(|o| o.keys().cloned().collect::<Vec<_>>()).unwrap_or_default());
                info["checked"] = json!(res.as_object().map(|o| o.values().filter(|v| v["check"]["ok"] == true).count()).unwrap_or(0));
                info["status"] = json!(self.materials.status);
                info["err"] = json!(self.materials.err);
                info["unsaved"] = json!(self.unsaved);
                self.materials.current = "summary".into();
                self.test_words = info.to_string();
                t.step = 3; t.t0 = Instant::now();
            }
            // 미리보기가 그려지면 제목을 고친다 → 다시 그려지는지
            ("materialsflow", 3) if !self.materials.prev_tex.is_empty() || t.t0.elapsed().as_secs_f64() > 40.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["previewSize"] = json!(self.materials.prev_tex.first().map(|x| x.size()));
                info["previewSecs"] = json!(t.t0.elapsed().as_secs_f64());
                info["tex0"] = json!(format!("{:?}", self.materials.prev_tex.first().map(|x| x.id())));
                self.mstore()["results"]["summary"]["data"]["title"] = json!("고친 제목입니다");
                self.test_words = info.to_string();
                t.step = 4; t.t0 = Instant::now();
            }
            ("materialsflow", 4) if t.t0.elapsed().as_secs_f64() > 1.0 && self.materials.prev_rx_idle() || t.t0.elapsed().as_secs_f64() > 40.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["rerendered"] = json!(self.materials.prev_key == self.materials.prev_want);
                shot(ctx, std::env::var("SS_SHOT3").ok().map(PathBuf::from), false);
                self.test_words = info.to_string();
                let c = ctx.clone();
                self.mat_act_test("pdf", &c);
                t.step = 5; t.t0 = Instant::now();
            }
            ("materialsflow", 5) if self.materials.busy_label.is_empty() && t.t0.elapsed().as_secs_f64() > 0.5 || t.step == 5 && t.t0.elapsed().as_secs_f64() > 60.0 => {
                let c = ctx.clone();
                self.mat_act_test("homepage", &c);
                self.materials.current = "cards".into();
                self.mat_act_test("png", &c);
                t.step = 6; t.t0 = Instant::now();
            }
            ("materialsflow", 6) if self.materials.busy_label.is_empty() && t.t0.elapsed().as_secs_f64() > 0.5 || t.step == 6 && t.t0.elapsed().as_secs_f64() > 60.0 => {
                self.materials.page = ui_materials::MPage::Delivery;
                self.mat_delivery_run();
                t.step = 7; t.t0 = Instant::now();
            }
            ("materialsflow", 7) if t.t0.elapsed().as_secs_f64() > 1.5 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let dir = PathBuf::from(std::env::var("SS_TEST_SAVE_DIR").unwrap_or_default());
                let files: Vec<(String, u64)> = std::fs::read_dir(&dir).map(|d| d.flatten().map(|e| (e.file_name().to_string_lossy().to_string(), e.metadata().map(|m| m.len()).unwrap_or(0))).collect()).unwrap_or_default();
                info["files"] = json!(files);
                let r = self.materials.dl.as_ref();
                info["delivery"] = json!(r.map(|r| json!({ "cpm": r.cpm, "bins": r.bins.len(), "pauses": r.pauses.len(), "fillers": r.fillers.len(), "repeats": r.repeats.len(), "words": r.word_count })));
                let pdf = files.iter().any(|f| f.0.ends_with(".pdf") && f.1 > 10_000);
                let pngs = files.iter().filter(|f| f.0.ends_with(".png") && f.1 > 10_000).count();
                let md = files.iter().any(|f| f.0.ends_with(".md") && f.1 > 100);
                info["pass"] = json!(info["sermonChars"].as_u64().unwrap_or(0) > 200 && info["made"].as_array().map(|a| a.len()) == Some(3) && info["checked"] == 3
                    && info["previewSize"].is_array() && info["rerendered"] == true && pdf && pngs == 3 && md && r.is_some_and(|r| r.cpm > 0 && !r.bins.is_empty()));
                shot(ctx, std::env::var("SS_SHOT4").ok().map(PathBuf::from), false);
                self.test_words = info.to_string();
                // 홈페이지 묶음 (요약·소그룹 자료가 있으니 카드 문장·나눔지 PDF)
                self.mat_bundle();
                t.step = 8; t.t0 = Instant::now();
            }
            // 음성으로 듣기: 요약을 한국어 음성으로 → 재생 → MP3 저장
            ("materialsflow", 8) if self.materials.busy_label.is_empty() && t.t0.elapsed().as_secs_f64() > 0.5 || t.step == 8 && t.t0.elapsed().as_secs_f64() > 60.0 => {
                self.materials.page = ui_materials::MPage::Results;
                self.materials.current = "summary".into();
                self.mat_listen();
                self.sp_make();
                t.step = 9; t.t0 = Instant::now();
            }
            ("materialsflow", 9) if self.materials.sp.make_rx.is_none() && t.t0.elapsed().as_secs_f64() > 0.5 || t.step == 9 && t.t0.elapsed().as_secs_f64() > 120.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["speechWav"] = json!(self.materials.sp.wav.as_ref().and_then(|w| std::fs::metadata(w).ok()).map(|m| m.len()));
                info["speechStatus"] = json!(self.materials.sp.status);
                info["voices"] = json!(match &self.materials.sp.voices { Some(Ok(v)) => v.iter().map(|x| format!("{} {}", x.name, x.lang)).collect::<Vec<_>>(), Some(Err(e)) => vec![e.clone()], None => vec![] });
                self.sp_toggle();
                info["speechPlaying"] = json!(self.materials.sp.player.as_ref().is_some_and(|p| p.playing()));
                self.sp_save();
                self.test_words = info.to_string();
                t.step = 10; t.t0 = Instant::now();
            }
            // 샘플 설교 체험: 예시 자료 9종 → 설교 PPT 저장 → 원래 자료로
            ("materialsflow", 10) if self.materials.busy_label.is_empty() && t.t0.elapsed().as_secs_f64() > 1.5 || t.step == 10 && t.t0.elapsed().as_secs_f64() > 60.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                self.sp_toggle();
                self.mat_sample_toggle();
                info["demoResults"] = json!(self.mstore()["results"].as_object().map(|o| o.len()));
                info["demoMode"] = self.mstore()["demoMode"].clone();
                self.materials.current = "slides".into();
                self.mat_pptx();
                self.test_words = info.to_string();
                t.step = 11; t.t0 = Instant::now();
            }
            ("materialsflow", 11) if self.materials.busy_label.is_empty() && !self.materials.prev_tex.is_empty() && t.t0.elapsed().as_secs_f64() > 1.0 || t.step == 11 && t.t0.elapsed().as_secs_f64() > 60.0 => {
                shot(ctx, std::env::var("SS_SHOT5").ok().map(PathBuf::from), false);
                t.step = 12; t.t0 = Instant::now();
            }
            ("materialsflow", 12) if t.t0.elapsed().as_secs_f64() > 1.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                self.mat_sample_toggle();
                info["afterLeave"] = json!(self.mstore()["results"].as_object().map(|o| o.len()));
                info["demoAfter"] = self.mstore()["demoMode"].clone();
                let dir = PathBuf::from(std::env::var("SS_TEST_SAVE_DIR").unwrap_or_default());
                let walk = |d: &std::path::Path| -> Vec<(String, u64)> { let mut v = vec![]; for e in std::fs::read_dir(d).into_iter().flatten().flatten() { let p = e.path(); if p.is_dir() { for e2 in std::fs::read_dir(&p).into_iter().flatten().flatten() { v.push((format!("{}/{}", e.file_name().to_string_lossy(), e2.file_name().to_string_lossy()), e2.metadata().map(|m| m.len()).unwrap_or(0))); } } else { v.push((e.file_name().to_string_lossy().to_string(), e.metadata().map(|m| m.len()).unwrap_or(0))); } } v };
                let files = walk(&dir);
                info["files"] = json!(files);
                let bundle = files.iter().find(|f| f.0.ends_with("/bundle.json")).map(|f| f.0.clone());
                info["bundle"] = bundle.as_ref().and_then(|b| std::fs::read_to_string(dir.join(b)).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok()).unwrap_or(Value::Null);
                let has = |suffix: &str, min: u64| files.iter().any(|f| f.0.ends_with(suffix) && f.1 > min);
                let voices_ok = info["voices"].as_array().is_some_and(|a| a.iter().any(|v| v.as_str().is_some_and(|s| s.contains(" ko-"))));
                // 한국어 음성이 없는 PC 에서는 음성 부분을 확인할 수 없다 (그때는 안내 글이 나와야 함)
                let speech_ok = if voices_ok { info["speechWav"].as_u64().unwrap_or(0) > 10_000 && info["speechPlaying"] == true && has(".mp3", 5_000) } else { info["speechStatus"].as_str().unwrap_or("").contains("한국어 음성이 없습니다") };
                info["pass"] = json!(info["pass"] == true && has("/나눔지.pdf", 10_000) && info["bundle"]["cardLine"].as_str().is_some_and(|s| !s.is_empty()) && info["bundle"]["service"].is_string()
                    && speech_ok && info["demoResults"] == 9 && info["demoMode"] == true && has(".pptx", 5_000) && info["afterLeave"] == 3 && info["demoAfter"].is_null());
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                t.step = 13; t.t0 = Instant::now();
            }
            ("materialsflow", 13) if t.t0.elapsed().as_secs_f64() > 1.0 => { self.unsaved = false; ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 14; }
            // 테마 편집기: 열기 → 그림 → 제목 끌기(아래로 100) → Ctrl+Z → 저장(기본 테마 → 복제 이름 묻기 → Enter) → 이 테마 사용
            ("themeflow", 0) if t.t0.elapsed().as_secs_f64() > 1.0 => { self.cmd_edit_theme(); t.step = 1; t.t0 = Instant::now(); }
            ("themeflow", 1) if self.theme_ed.ed.as_ref().is_some_and(|e| e.rendered) && t.t0.elapsed().as_secs_f64() > 1.0 => {
                let e = self.theme_ed.ed.as_ref().unwrap().clone_view();
                let canvas = e.rects.iter().find(|x| x.0 == "canvas").map(|x| x.1);
                let (tx, ty, tw) = (e.theme["title"]["x"].as_f64().unwrap_or(0.0), e.theme["title"]["y"].as_f64().unwrap_or(0.0), e.theme["title"]["width"].as_f64().unwrap_or(0.0));
                let info = json!({ "id0": e.theme["id"], "y0": ty, "align": e.theme["title"]["align"] });
                let Some(c) = self.t_stable("te-canvas", canvas) else { return self.test = Some(test) };
                shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false);
                let s = c.width() / 1080.0;
                let left = if e.theme["title"]["align"].as_str() == Some("center") { tx - tw / 2.0 } else { tx };
                let p0 = egui::pos2(c.left() + ((left + tw * 0.5) as f32) * s, c.top() + (ty as f32) * s);
                let n = egui::Modifiers::NONE;
                self.t_queue(vec![egui::Event::PointerMoved(p0)], n);
                self.t_press(p0, n, true);
                for k in 1..=10 { self.t_queue(vec![egui::Event::PointerMoved(p0 + egui::vec2(0.0, 100.0 * s * k as f32 / 10.0))], n); }
                self.t_press(p0 + egui::vec2(0.0, 100.0 * s), n, false);
                self.t_queue(vec![], n);
                self.test_words = info.to_string();
                t.step = 2; t.t0 = Instant::now();
            }
            ("themeflow", 2) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.8 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let e = self.theme_ed.ed.as_ref().unwrap();
                info["y1"] = e.theme["title"]["y"].clone(); info["dirty1"] = json!(e.dirty);
                self.test_words = info.to_string();
                self.t_key(egui::Key::Z, egui::Modifiers::COMMAND);
                t.step = 3; t.t0 = Instant::now();
            }
            ("themeflow", 3) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.8 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["yUndo"] = self.theme_ed.ed.as_ref().unwrap().theme["title"]["y"].clone();
                self.t_key(egui::Key::Z, egui::Modifiers::COMMAND | egui::Modifiers::SHIFT);
                self.test_words = info.to_string();
                t.step = 4; t.t0 = Instant::now();
            }
            ("themeflow", 4) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.8 => {
                let r = self.theme_ed.ed.as_ref().and_then(|e| e.rects.iter().find(|x| x.0 == "save").map(|x| x.1));
                let Some(r) = self.t_stable("te-save", r) else { return self.test = Some(test) };
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["yRedo"] = self.theme_ed.ed.as_ref().unwrap().theme["title"]["y"].clone();
                self.test_words = info.to_string();
                self.t_click(r.center(), egui::Modifiers::NONE);
                t.step = 5; t.t0 = Instant::now();
            }
            // 이름 묻는 창에서 Enter
            ("themeflow", 5) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.8 => { self.t_key(egui::Key::Enter, egui::Modifiers::NONE); t.step = 6; t.t0 = Instant::now(); }
            ("themeflow", 6) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.8 => {
                let r = self.theme_ed.ed.as_ref().and_then(|e| e.rects.iter().find(|x| x.0 == "apply").map(|x| x.1));
                let Some(r) = self.t_stable("te-apply", r) else { return self.test = Some(test) };
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let e = self.theme_ed.ed.as_ref().unwrap();
                info["id1"] = e.theme["id"].clone(); info["name1"] = e.theme["name"].clone(); info["dirtyAfterSave"] = json!(e.dirty);
                let id = e.theme["id"].as_str().unwrap_or("").to_string();
                info["fileSaved"] = json!(sermon_shorts::theme::user_data_dir().join("themes").join(format!("{id}.json")).exists());
                self.test_words = info.to_string();
                self.t_click(r.center(), egui::Modifiers::NONE);
                t.step = 7; t.t0 = Instant::now();
            }
            ("themeflow", 7) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 1.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["activeId"] = self.theme["id"].clone();
                info["savedActive"] = sermon_shorts::settings::load()["activeThemeId"].clone();
                info["activeTitleY"] = self.theme["title"]["y"].clone();
                shot(ctx, std::env::var("SS_SHOT3").ok().map(PathBuf::from), false);
                let y0 = info["y0"].as_f64().unwrap_or(0.0);
                info["pass"] = json!((info["y1"].as_f64().unwrap_or(0.0) - y0 - 100.0).abs() < 3.0 && info["yUndo"].as_f64() == Some(y0) && (info["yRedo"].as_f64().unwrap_or(0.0) - y0 - 100.0).abs() < 3.0
                    && info["id1"].as_str().unwrap_or("").starts_with("user-") && info["fileSaved"] == true && info["dirtyAfterSave"] == false
                    && info["activeId"] == info["id1"] && info["savedActive"] == info["id1"] && (info["activeTitleY"].as_f64().unwrap_or(0.0) - y0 - 100.0).abs() < 3.0);
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            // 미리보기 직접 편집: 켜기 → 제목 아래로 100 끌기 → Shift+→ 10 → 되돌리기 두 번(테마도) → 교회 이름 끌기(묶음 → 개별 좌표)
            ("peflow", 0) if t.t0.elapsed().as_secs_f64() > 2.0 => {
                self.title = "시험 제목".into(); self.verse = "마태복음 6:13".into();
                // 로고·교회 이름 묶음이 보이는 기본 테마 (설정은 바꾸지 않음)
                if let Some(e) = self.themes.iter().find(|e| e.id == "dark-band-handwriting") { let mut th = sermon_shorts::theme::normalize(Some(&e.json)); th["id"] = json!(e.id); th["name"] = json!(e.name); self.theme = th; self.project_theme = false; self.theme_changed(); }
                self.cmd_preview_edit(); t.step = 1; t.t0 = Instant::now(); }
            ("peflow", 1) if self.pe.stage.is_some() && self.pe_hits().iter().any(|h| h.key == "title") && t.t0.elapsed().as_secs_f64() > 1.5 => {
                let (st, k) = self.pe.stage.unwrap();
                let h = self.pe_hits().into_iter().find(|h| h.key == "title").unwrap();
                let info = json!({ "keys": self.pe_hits().iter().map(|h| h.key.clone()).collect::<Vec<_>>(), "y0": self.theme["title"]["y"], "x0": self.theme["title"]["x"], "proj0": self.project_theme, "logoFree0": self.theme["logo"]["free"] });
                let p0 = egui::pos2(st.left() + ((h.x0 + h.x1) / 2.0) as f32 * k, st.top() + ((h.y0 + h.y1) / 2.0) as f32 * k);
                let n = egui::Modifiers::NONE;
                self.t_queue(vec![egui::Event::PointerMoved(p0)], n);
                self.t_press(p0, n, true);
                for i in 1..=10 { self.t_queue(vec![egui::Event::PointerMoved(p0 + egui::vec2(0.0, 100.0 * k * i as f32 / 10.0))], n); }
                self.t_press(p0 + egui::vec2(0.0, 100.0 * k), n, false);
                self.t_queue(vec![], n);
                self.test_words = info.to_string();
                t.step = 2; t.t0 = Instant::now();
            }
            ("peflow", 2) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 1.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["y1"] = self.theme["title"]["y"].clone(); info["sel"] = json!(self.pe.sel); info["proj1"] = json!(self.project_theme);
                shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false);
                self.t_key(egui::Key::ArrowRight, egui::Modifiers::SHIFT);
                self.test_words = info.to_string();
                t.step = 3; t.t0 = Instant::now();
            }
            ("peflow", 3) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 1.2 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["x2"] = self.theme["title"]["x"].clone();
                self.t_key(egui::Key::Z, egui::Modifiers::COMMAND);
                self.test_words = info.to_string();
                t.step = 4; t.t0 = Instant::now();
            }
            ("peflow", 4) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.8 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["xUndo1"] = self.theme["title"]["x"].clone(); info["yUndo1"] = self.theme["title"]["y"].clone();
                self.t_key(egui::Key::Z, egui::Modifiers::COMMAND);
                self.test_words = info.to_string();
                t.step = 5; t.t0 = Instant::now();
            }
            ("peflow", 5) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 1.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["yUndo2"] = self.theme["title"]["y"].clone(); info["projUndo2"] = json!(self.project_theme);
                let (st, k) = self.pe.stage.unwrap();
                match self.pe_hits().into_iter().find(|h| h.key == "churchName") {
                    Some(h) => {
                        info["churchMode"] = json!(h.mode);
                        let p0 = egui::pos2(st.left() + ((h.x0 + h.x1) / 2.0) as f32 * k, st.top() + ((h.y0 + h.y1) / 2.0) as f32 * k);
                        let n = egui::Modifiers::NONE;
                        self.t_queue(vec![egui::Event::PointerMoved(p0)], n);
                        self.t_press(p0, n, true);
                        for i in 1..=6 { self.t_queue(vec![egui::Event::PointerMoved(p0 + egui::vec2(0.0, -60.0 * k * i as f32 / 6.0))], n); }
                        self.t_press(p0 + egui::vec2(0.0, -60.0 * k), n, false);
                        self.t_queue(vec![], n);
                    }
                    None => { info["noChurch"] = json!(true); }
                }
                self.test_words = info.to_string();
                t.step = 6; t.t0 = Instant::now();
            }
            ("peflow", 6) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 1.2 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["logoFree"] = self.theme["logo"]["free"].clone();
                info["churchAlign"] = self.theme["churchName"]["align"].clone();
                shot(ctx, std::env::var("SS_SHOT3").ok().map(PathBuf::from), false);
                let y0 = info["y0"].as_f64().unwrap_or(0.0);
                info["pass"] = json!(info["keys"].as_array().is_some_and(|a| a.iter().any(|k| k == "title") && a.iter().any(|k| k == "subtitle") && a.iter().any(|k| k == "video"))
                    && info["proj0"] == false && (info["y1"].as_f64().unwrap_or(0.0) - y0 - 100.0).abs() < 3.0 && info["sel"] == "title" && info["proj1"] == true
                    && info["x2"].as_f64() == info["x0"].as_f64().map(|x| x + 10.0) && info["xUndo1"] == info["x0"] && (info["yUndo1"].as_f64().unwrap_or(0.0) - y0 - 100.0).abs() < 3.0
                    && info["yUndo2"].as_f64() == Some(y0) && info["projUndo2"] == info["proj0"] && info["logoFree"] == true);
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ("aiflow", 0) if t.t0.elapsed().as_secs_f64() > 2.0 => {
                self.t_click(egui::pos2(44.0, 460.0), egui::Modifiers::NONE);
                t.step = 1; t.t0 = Instant::now();
            }
            ("aiflow", 1) if self.test_input.is_empty() && self.ai.status.is_some() && !self.ai.rects.is_empty() && t.t0.elapsed().as_secs_f64() > 1.0 => {
                let s = self.ai.status.clone().unwrap();
                if self.test_words.is_empty() { shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false); }
                self.test_words = json!({ "open": self.ai.open, "page": format!("{:?}", self.page), "chip0": self.ai_chip().0,
                    "status": { "active": s.active, "gpt": [s.chatgpt.connected, s.chatgpt.plan_enabled], "claude": [s.claude.installed, s.claude.logged_in], "gemini": s.gemini.has_key, "openrouter": s.openrouter.has_key } }).to_string();
                let r = self.ai.rects.iter().find(|x| x.0 == "gemKey").map(|x| x.1).unwrap();
                let clip = self.ai.rects.iter().find(|x| x.0 == "clip").map(|x| x.1).unwrap();
                // 제미나이 칸이 보일 때까지 창 안을 휠로 내린다
                if !clip.contains_rect(r.expand2(egui::vec2(0.0, 40.0))) {
                    self.t_queue(vec![egui::Event::PointerMoved(clip.center()), egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -120.0), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: egui::Modifiers::NONE }], egui::Modifiers::NONE);
                    self.t_queue(vec![], egui::Modifiers::NONE);
                    t.t0 = Instant::now(); // 부드러운 스크롤이 끝날 때까지
                    return self.test = Some(test);
                }
                self.t_click(r.center(), egui::Modifiers::NONE);
                self.t_text("AIzaInvalidKeyForTest000000000000000000");
                let sb = self.ai.rects.iter().find(|x| x.0 == "gmSave").map(|x| x.1).unwrap();
                self.t_click(sb.center(), egui::Modifiers::NONE);
                t.step = 2; t.t0 = Instant::now();
            }
            ("aiflow", 2) if self.test_input.is_empty() && self.ai.busy.is_none() && t.t0.elapsed().as_secs_f64() > 1.0 || t.step == 2 && t.t0.elapsed().as_secs_f64() > 60.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["gemMsg"] = json!(self.ai.msg);
                info["rects"] = json!(self.ai.rects.iter().map(|(n, r)| json!([n, r.left(), r.top(), r.right(), r.bottom()])).collect::<Vec<_>>());
                info["ppp"] = json!(ctx.pixels_per_point());
                info["focused"] = json!(ctx.memory(|m| m.focused().is_some()));
                let clip = self.ai.rects.iter().find(|x| x.0 == "clip").map(|x| x.1).unwrap();
                match self.ai.rects.iter().find(|x| x.0 == "use:chatgpt").map(|x| x.1) {
                    Some(r) if !clip.contains_rect(r) => {
                        self.t_queue(vec![egui::Event::PointerMoved(clip.center()), egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, 120.0), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: egui::Modifiers::NONE }], egui::Modifiers::NONE);
                        self.t_queue(vec![], egui::Modifiers::NONE);
                        self.test_words = info.to_string();
                        t.t0 = Instant::now();
                        return self.test = Some(test);
                    }
                    Some(r) => self.t_click(r.center(), egui::Modifiers::NONE),
                    None => { info["noUseBtn"] = json!(true); }
                }
                self.test_words = info.to_string();
                t.step = 3; t.t0 = Instant::now();
            }
            ("aiflow", 3) if self.test_input.is_empty() && self.ai.busy.is_none() && t.t0.elapsed().as_secs_f64() > 1.0 || t.step == 3 && t.t0.elapsed().as_secs_f64() > 40.0 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["activeAfter"] = json!(self.ai.status.as_ref().and_then(|s| s.active.clone()));
                info["savedProvider"] = sermon_shorts::settings::load()["aiProvider"].clone();
                shot(ctx, std::env::var("SS_SHOT3").ok().map(PathBuf::from), false);
                let r = self.ai.rects.iter().find(|x| x.0 == "close").map(|x| x.1).unwrap();
                self.t_click(r.center(), egui::Modifiers::NONE);
                self.test_words = info.to_string();
                t.step = 4; t.t0 = Instant::now();
            }
            ("aiflow", 4) if self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.8 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["closed"] = json!(!self.ai.open);
                info["chip"] = json!(self.ai_chip().0);
                let gm = info["gemMsg"].as_str().unwrap_or("");
                info["pass"] = json!(info["open"] == true && info["page"] == "Editor" && info["status"]["gpt"] == json!([true, true])
                    && gm.contains("연결 확인에 실패") && gm.contains("제미나이 키가 올바르지 않습니다")
                    && info["activeAfter"] == "chatgpt" && info["savedProvider"] == "chatgpt" && info["closed"] == true && info["chip"] == "챗GPT 연결됨");
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }            // 누르기·두 번 누르기·단축키 (실제 입력과 같은 사건을 넣는다): 기존 editor.js·caption-blocks.js·keymap.js 동작
            ("clickflow", 0) if t.t0.elapsed().as_secs_f64() > 3.0 => {
                let b = self.blocks.iter().filter(|b| b.line.is_some()).nth(1).cloned().unwrap();
                let i = b.from;
                let r = self.t_word(i).unwrap();
                self.test_words = json!({ "block": [b.from, b.to], "i": i }).to_string();
                self.t_click(egui::pos2(r.left() + r.width() * 0.25, r.center().y), egui::Modifiers::NONE);
                t.step = 1; t.t0 = Instant::now();
            }
            ("clickflow", s) if (1..=13).contains(&s) && self.test_input.is_empty() && t.t0.elapsed().as_secs_f64() > 0.6 => {
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let i = info["i"].as_u64().unwrap() as usize;
                let (bf, bt) = (info["block"][0].as_u64().unwrap() as usize, info["block"][1].as_u64().unwrap() as usize);
                let half = |r: egui::Rect, right: bool| egui::pos2(if right { r.left() + r.width() * 0.8 } else { r.left() + r.width() * 0.2 }, r.center().y);
                let nm = egui::Modifiers::NONE;
                match s {
                    1 => { info["click"] = json!({ "caret": self.caret, "sel": self.selection.is_none(), "seek": (self.player.src_now() - self.project.words[i].start).abs() < 0.06 }); let r = self.t_word(i + 1).unwrap(); self.t_click(half(r, true), nm); }
                    2 => { info["right"] = json!(self.caret == i + 2); let r = self.t_word(i + 3).unwrap(); info["dbg2"] = json!([r.left(), r.top()]); self.t_click(half(r, true), egui::Modifiers::SHIFT); }
                    3 => { info["shift"] = json!(self.selection); info["dbg3"] = json!({ "caret": self.caret, "anchor": self.sel_anchor, "trim": self.trim.is_some(), "w3": self.t_word(i + 3).map(|r| [r.left(), r.top()]) }); let r = self.t_word(i).unwrap(); self.t_dbl(r.center()); }
                    4 => { info["dblWord"] = json!(self.trim.as_ref().map(|tr| (tr.range, tr.idx_a, tr.idx_b))); self.t_key(egui::Key::Enter, nm); }
                    5 => { info["dbg5"] = json!({ "outRect": self.out_rects.iter().find(|(f, _)| *f == bf).map(|x| [x.1.left(), x.1.top()]) }); info["enterTrim"] = json!(self.trim.is_none() && self.player.playing() && self.trim_loop.is_some()); let r = self.out_rects.iter().find(|(f, _)| *f == bf).unwrap().1; self.t_dbl(egui::pos2(r.left() + 30.0, r.center().y)); }
                    6 => {
                        info["dblOut"] = json!(self.trim.as_ref().map(|tr| (tr.range, tr.idx_a, tr.idx_b)));
                        info["outBlur"] = json!(ctx.memory(|m| m.focused()).is_none());
                        info["dbg6"] = json!({ "playing": self.player.playing(), "toast": self.toast.as_ref().map(|x| x.0.clone()), "trim": self.trim.is_some(), "outRect": self.out_rects.iter().find(|(f, _)| *f == bf).map(|x| [x.1.left(), x.1.top()]) });
                        if self.trim.is_some() { info["h0"] = json!(self.a_end() + self.b_start()); }
                        self.t_key(egui::Key::ArrowRight, nm);
                        let nb = self.blocks.iter().filter(|b| b.line.is_some()).nth(2).cloned().unwrap();
                        info["nextBlock"] = json!(nb.from);
                    }
                    7 => {
                        info["arrowNudge"] = json!(self.trim.is_some() && info["h0"].as_f64().is_some_and(|h0| (self.a_end() + self.b_start() - h0).abs() > 0.005));
                        self.t_key(egui::Key::Escape, nm);
                        let nf = info["nextBlock"].as_u64().unwrap() as usize;
                        let r = self.out_rects.iter().find(|(f, _)| *f == nf).unwrap().1;
                        self.t_click(egui::pos2(r.left() + 30.0, r.center().y), nm);
                    }
                    8 => {
                        info["escTrim"] = json!(self.trim.is_none());
                        let nf = info["nextBlock"].as_u64().unwrap() as usize;
                        let li = self.blocks.iter().find(|b| b.from == nf).and_then(|b| b.line).unwrap();
                        let want = edl::out_to_src(&self.segs, self.lines[li].out_start).map(|x| x.1).unwrap_or(0.0);
                        info["outFocus"] = json!({ "seek": (self.player.src_now() - want).abs() < 0.06, "paused": !self.player.playing() });
                        self.t_key(egui::Key::Escape, nm);
                        let r = self.t_word(i).unwrap(); self.t_click(half(r, false), nm);
                        self.t_key(egui::Key::ArrowRight, nm); self.t_key(egui::Key::ArrowRight, nm);
                    }
                    9 => { info["arrows"] = json!(self.caret == i + 2); self.t_key(egui::Key::D, nm); }
                    10 => { info["dKey"] = json!(self.project.words[i + 2].del); info["hide0"] = json!(self.hide_deleted); self.t_key(egui::Key::Z, egui::Modifiers::COMMAND); self.t_key(egui::Key::H, nm); }
                    11 => { info["undo"] = json!(!self.project.words[i + 2].del); info["hKey"] = json!(self.hide_deleted != info["hide0"].as_bool().unwrap_or(false)); self.t_key(egui::Key::H, nm); self.t_key(egui::Key::F1, nm); }
                    12 => { info["help"] = json!(self.help_open); shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false); self.t_key(egui::Key::Escape, nm); self.t_key(egui::Key::F, egui::Modifiers::COMMAND); self.t_queue(vec![], nm); self.t_text("영광"); }
                    _ => {
                        let f = self.find.as_ref();
                        info["find"] = json!({ "open": f.is_some(), "matches": f.map(|f| f.matches.len()), "caret": self.caret, "first": f.and_then(|f| f.matches.first().copied()) });
                        info["helpClosed"] = json!(!self.help_open);
                        shot(ctx, std::env::var("SS_SHOT3").ok().map(PathBuf::from), false);
                        let ok = info["click"]["caret"] == i && info["click"]["sel"] == true && info["click"]["seek"] == true && info["right"] == true && info["shift"] == json!([i + 2, i + 4])
                            && info["dblWord"][0] == true && info["dblWord"][1] == bf && info["dblWord"][2].as_u64() == Some((bt - 1) as u64) && info["escTrim"] == true && info["enterTrim"] == true && info["hKey"] == true && info["outBlur"] == true && info["arrowNudge"] == true
                            && info["dblOut"][0] == true && info["dblOut"][1] == bf && info["outFocus"]["seek"] == true && info["arrows"] == true && info["dKey"] == true && info["undo"] == true && info["help"] == true
                            && info["find"]["open"] == true && info["find"]["matches"].as_u64().is_some_and(|n| n > 0) && info["find"]["caret"] == info["find"]["first"] && info["helpClosed"] == true;
                        info["pass"] = json!(ok);
                        if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
                self.test_words = info.to_string();
                t.step = s + 1; t.t0 = Instant::now();
            }            // 음성 싱크: [목소리] 탭 단추 → 되돌리기·다시 → 재생 중 바꾸면 플레이어가 새 값으로 → 저장 → 다시 열기 → 숫자 칸 입력
            // 소리 채널 (한쪽이 무음인 영상): 여는 즉시 묻는 창 → [오른쪽만 쓰기] → 미리보기 필터 → 되돌리기 → 저장 → 다시 열면 안 묻는다
            ("channelflow", s) if s < 99 => {
                let rect = |a: &App, k: &str| a.audio.ch_rects.iter().find(|x| x.0 == k).map(|x| x.1);
                let el = t.t0.elapsed().as_secs_f64();
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let idle = self.test_input.is_empty();
                let filter = |a: &App| a.player.audio_src().filter.clone().unwrap_or_default();
                let mut next = None;
                let mut finish = false;
                match s {
                    0 if el > 5.0 => {
                        info["asked"] = json!({ "question": self.audio.ch_ask.as_ref().map(|x| x.1.clone()), "levels": self.audio.ch_levels, "ok": self.audio.ch_ask.as_ref().is_some_and(|x| x.1 == "왼쪽 소리가 거의 없습니다. 오른쪽만 쓸까요?") });
                        self.design_tab = DesignTab::Voice; self.panes.tabs = 600.0;
                        next = Some(1);
                    }
                    1 if el > 1.0 => { shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false); next = Some(2); }
                    2 if el > 0.8 => { if let Some(r) = rect(self, "ask-yes") { self.t_click(r.center(), egui::Modifiers::NONE); } next = Some(3); }
                    3 if idle && el > 1.0 => {
                        info["chose"] = json!({ "channel": self.channel().id(), "filter": filter(self), "askClosed": self.audio.ch_ask.is_none(), "ok": self.channel().id() == "right" && filter(self).contains("c0=c1") && self.audio.ch_ask.is_none() && self.unsaved });
                        self.player.seek(0.0); self.player.play(); self.audio.max_peak_db = -100.0;
                        next = Some(4);
                    }
                    4 if el > 4.0 => {
                        info["playing"] = json!({ "peakDb": self.audio.max_peak_db, "ok": self.player.playing() && self.audio.max_peak_db > -30.0 });
                        shot(ctx, std::env::var("SS_SHOT3").ok().map(PathBuf::from), false);
                        next = Some(5);
                    }
                    5 if el > 0.8 => {
                        self.player.stop();
                        self.undo();
                        next = Some(6);
                    }
                    6 if el > 0.8 => {
                        info["undo"] = json!({ "channel": self.channel().id(), "filter": filter(self), "ok": self.channel().id() == "stereo" && filter(self).is_empty() });
                        self.redo();
                        let sp = PathBuf::from(t.report.clone().unwrap()).with_extension("sshorts");
                        self.project_path = Some(sp.clone()); self.save_project(false);
                        let raw: Value = std::fs::read(&sp).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
                        info["saved"] = json!({ "raw": raw["audioChannel"], "ok": raw["audioChannel"] == "right" });
                        self.open_project(sp);
                        next = Some(7);
                    }
                    7 if el > 5.0 => {
                        info["reopen"] = json!({ "channel": self.channel().id(), "asked": self.audio.ch_ask.is_some(), "filter": filter(self), "ok": self.channel().id() == "right" && self.audio.ch_ask.is_none() && filter(self).contains("c0=c1") });
                        finish = true;
                    }
                    _ => {}
                }
                self.test_words = info.to_string();
                if finish || el > 60.0 {
                    let all = ["asked", "chose", "playing", "undo", "saved", "reopen"].iter().all(|k| info[*k]["ok"] == true);
                    info["pass"] = json!(all);
                    info["stepAtEnd"] = json!(s);
                    if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    t.step = 99;
                } else if let Some(n) = next { t.step = n; t.t0 = Instant::now(); }
            }
            // 목소리 보정 (잡음 섞인 영상): [또렷하게] → 보정한 wav → 전/후 비교가 번갈아 → 세부 조정에서 게이트 끄기 → 되돌리기 → 저장·다시 열기 → 끄기
            ("cleanflow", s) if s < 99 => {
                use sermon_shorts::cleanup::Preset;
                let rect = |a: &App, k: &str| a.clean.rects.iter().find(|x| x.0 == k).map(|x| x.1);
                let el = t.t0.elapsed().as_secs_f64();
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let idle = self.test_input.is_empty();
                let src_file = |a: &App| a.player.audio_src().file.clone();
                let ready = |a: &App| a.cleaned_file().is_some() && a.player.audio_src().file == a.cleaned_file();
                let mut next = None;
                let mut finish = false;
                match s {
                    0 if el > 4.0 => { self.design_tab = DesignTab::Voice; self.panes.tabs = 760.0; info["start"] = json!({ "preset": self.cleanup().preset.id(), "ok": self.cleanup().preset == Preset::Off && src_file(self).is_none() }); next = Some(1); }
                    1 => {
                        let r = rect(self, "clear");
                        if let Some(r) = self.t_stable("clean-clear", r) { self.t_click(r.center(), egui::Modifiers::NONE); info["t0"] = json!(true); next = Some(2); }
                        else if el > 20.0 { info["err"] = json!("단추가 없음"); finish = true; }
                    }
                    2 if idle && el > 1.0 && ready(self) => {
                        info["clear"] = json!({ "preset": self.cleanup().preset.id(), "seconds": el, "file": src_file(self), "ok": self.cleanup().preset == Preset::Clear && self.unsaved });
                        self.player.seek(2.0); next = Some(3);
                    }
                    3 if el > 1.0 => { shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false); if let Some(r) = rect(self, "compare") { self.t_click(r.center(), egui::Modifiers::NONE); } next = Some(4); }
                    4 if idle && el > 1.5 => {
                        let c = self.clean.compare;
                        info["compareBefore"] = json!({ "after": c.map(|c| c.after), "file": src_file(self), "playing": self.player.playing(), "ok": c.is_some_and(|c| !c.after) && src_file(self).is_none() && self.player.playing() });
                        next = Some(5);
                    }
                    5 if self.clean.compare.is_some_and(|c| c.after) && el > 1.5 => {
                        let c = self.clean.compare.unwrap();
                        info["compareAfter"] = json!({ "from": c.from, "to": c.to, "at": self.player.out_t, "playing": self.player.playing(), "ok": ready(self) && self.player.playing() && self.player.out_t >= c.from - 0.1 && self.player.out_t <= c.to + 0.3 });
                        shot(ctx, std::env::var("SS_SHOT3").ok().map(PathBuf::from), false);
                        next = Some(6);
                    }
                    6 if self.clean.compare.is_some_and(|c| c.turns >= 2) && el > 1.0 => {
                        let c = self.clean.compare.unwrap();
                        info["compareAgain"] = json!({ "turns": c.turns, "ok": !c.after && src_file(self).is_none() && self.player.playing() });
                        if let Some(r) = rect(self, "compare") { self.t_click(r.center(), egui::Modifiers::NONE); }
                        next = Some(7);
                    }
                    7 if idle && el > 0.8 => {
                        info["compareStop"] = json!({ "ok": self.clean.compare.is_none() && !self.player.playing() && ready(self) });
                        if let Some(r) = rect(self, "details") { self.t_click(r.center(), egui::Modifiers::NONE); }
                        next = Some(16);
                    }
                    16 if idle && el > 0.8 => { self.t_scroll_voice(-150.0); next = Some(8); }
                    8 => {
                        let r = rect(self, "st-gate");
                        if let Some(r) = self.t_stable("clean-gate", r) { if el > 0.8 { self.t_click(egui::pos2(r.left() + 9.0, r.center().y), egui::Modifiers::NONE); next = Some(9); } }
                        else if el > 20.0 { info["err"] = json!("세부 조정이 없음"); finish = true; }
                    }
                    9 if idle && el > 1.5 && ready(self) => {
                        let c = self.cleanup();
                        info["gateOff"] = json!({ "preset": c.preset.id(), "gate": c.gate, "ok": c.preset == Preset::Custom && !c.gate });
                        // 밀대가 보이게 아래로
                        if let Some(r) = rect(self, "st-comp") { self.t_queue(vec![egui::Event::PointerMoved(r.center()), egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -260.0), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: egui::Modifiers::NONE }], egui::Modifiers::NONE); }
                        next = Some(10);
                    }
                    10 if idle && el > 1.5 => { shot(ctx, std::env::var("SS_SHOT4").ok().map(PathBuf::from), false); next = Some(15); }
                    15 if el > 0.8 => { self.undo(); next = Some(11); }
                    11 if el > 0.8 && ready(self) => {
                        info["undo"] = json!({ "preset": self.cleanup().preset.id(), "gate": self.cleanup().gate, "ok": self.cleanup().preset == Preset::Clear && self.cleanup().gate });
                        self.redo();
                        let sp = PathBuf::from(t.report.clone().unwrap()).with_extension("sshorts");
                        self.project_path = Some(sp.clone()); self.save_project(false);
                        let raw: Value = std::fs::read(&sp).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
                        info["saved"] = json!({ "raw": raw["cleanup"], "ok": raw["cleanup"]["preset"] == "custom" && raw["cleanup"]["gate"] == false });
                        self.open_project(sp);
                        next = Some(12);
                    }
                    12 if el > 3.0 && ready(self) => {
                        info["reopen"] = json!({ "preset": self.cleanup().preset.id(), "ok": self.cleanup().preset == Preset::Custom && !self.cleanup().gate });
                        self.design_tab = DesignTab::Voice; self.clean.details = false;
                        next = Some(17);
                    }
                    17 if el > 0.8 => { self.t_scroll_voice(1500.0); next = Some(13); }
                    13 if el > 1.0 => { if let Some(r) = rect(self, "off") { self.t_click(r.center(), egui::Modifiers::NONE); } next = Some(14); }
                    14 if idle && el > 1.0 => {
                        info["off"] = json!({ "preset": self.cleanup().preset.id(), "file": src_file(self), "ok": self.cleanup().preset == Preset::Off && src_file(self).is_none() });
                        finish = true;
                    }
                    _ => {}
                }
                self.test_words = info.to_string();
                if finish || el > 90.0 {
                    let all = ["start", "clear", "compareBefore", "compareAfter", "compareAgain", "compareStop", "gateOff", "undo", "saved", "reopen", "off"].iter().all(|k| info[*k]["ok"] == true);
                    info["pass"] = json!(all);
                    info["stepAtEnd"] = json!(s);
                    if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    t.step = 99;
                } else if let Some(n) = next { t.step = n; t.t0 = Instant::now(); }
            }
            // AI 잡음 제거: [받기] 단추 → 실제로 받기(인터넷) → 켜진 채로 보정한 소리 → 끄면 기본 잡음 줄이기로
            ("deepflow", s) if s < 99 => {
                let rect = |a: &App, k: &str| a.clean.rects.iter().find(|x| x.0 == k).map(|x| x.1);
                let el = t.t0.elapsed().as_secs_f64();
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let idle = self.test_input.is_empty();
                let ready = |a: &App| a.cleaned_file().is_some() && a.player.audio_src().file == a.cleaned_file();
                let mut next = None;
                let mut finish = false;
                match s {
                    0 if el > 4.0 => { self.design_tab = DesignTab::Voice; self.panes.tabs = 760.0; next = Some(1); }
                    1 => {
                        let r = rect(self, "ai-get");
                        if let Some(r) = self.t_stable("ai-get", r) {
                            info["button"] = json!({ "installed": sermon_shorts::deepfilter::installed(), "mb": sermon_shorts::deepfilter::size_mb(), "ok": !sermon_shorts::deepfilter::installed() });
                            if el > 1.0 { shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false); self.t_click(r.center(), egui::Modifiers::NONE); next = Some(2); }
                        } else if el > 20.0 { info["err"] = json!("받기 단추가 없음"); finish = true; }
                    }
                    2 if idle && sermon_shorts::deepfilter::installed() && self.clean.download.is_none() && ready(self) => {
                        let c = self.cleanup();
                        info["downloaded"] = json!({ "seconds": el, "preset": c.preset.id(), "ai": c.ai, "denoise": c.denoise, "ok": c.ai && !c.denoise && c.is_on() });
                        next = Some(3);
                    }
                    3 if el > 1.5 => { shot(ctx, std::env::var("SS_SHOT3").ok().map(PathBuf::from), false); next = Some(4); }
                    4 if el > 0.8 => { if let Some(r) = rect(self, "ai") { self.t_click(egui::pos2(r.left() + 9.0, r.center().y), egui::Modifiers::NONE); } next = Some(5); }
                    5 if idle && el > 1.0 && ready(self) => {
                        let c = self.cleanup();
                        info["off"] = json!({ "ai": c.ai, "denoise": c.denoise, "ok": !c.ai && c.denoise });
                        finish = true;
                    }
                    _ => {}
                }
                self.test_words = info.to_string();
                if finish || el > 120.0 {
                    let all = ["button", "downloaded", "off"].iter().all(|k| info[*k]["ok"] == true);
                    info["pass"] = json!(all);
                    info["stepAtEnd"] = json!(s);
                    info["downloadError"] = json!(self.clean.download_err);
                    if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    t.step = 99;
                } else if let Some(n) = next { t.step = n; t.t0 = Instant::now(); }
            }
            ("syncflow", s) if s < 99 => {
                let rect = |a: &App, k: &str| a.audio.sync_rects.iter().find(|x| x.0 == k).map(|x| x.1);
                let el = t.t0.elapsed().as_secs_f64();
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let idle = self.test_input.is_empty();
                let mut next = None;
                let mut finish = false;
                match s {
                    0 if el > 3.0 => { self.design_tab = DesignTab::Voice; self.panes.tabs = 600.0; info["start"] = json!({ "offset": self.audio_offset(), "player": self.player.audio_offset() }); next = Some(20); }
                    // 소리 위치 줄은 보정 묶음 아래: 보이게 굴린다
                    20 if el > 1.0 => { self.t_scroll_voice(-600.0); next = Some(1); }
                    1 if idle && el > 1.5 => {
                        let r = rect(self, "+0.1");
                        if let (Some(p), Some(m)) = (self.t_stable("sync+0.1", r), rect(self, "-0.01")) {
                            self.t_click(p.center(), egui::Modifiers::NONE); self.t_click(p.center(), egui::Modifiers::NONE); self.t_click(m.center(), egui::Modifiers::NONE);
                            next = Some(2);
                        } else if el > 20.0 { info["err"] = json!("단추가 없음"); finish = true; }
                    }
                    2 if idle && el > 0.8 => {
                        info["clicks"] = json!({ "offset": self.audio_offset(), "player": self.player.audio_offset(), "unsaved": self.unsaved, "ok": (self.audio_offset() - 0.19).abs() < 1e-9 && (self.player.audio_offset() - 0.19).abs() < 1e-9 && self.unsaved });
                        self.undo(); next = Some(3);
                    }
                    3 if el > 0.5 => { info["undo"] = json!({ "offset": self.audio_offset(), "player": self.player.audio_offset(), "ok": (self.audio_offset() - 0.2).abs() < 1e-9 && (self.player.audio_offset() - 0.2).abs() < 1e-9 }); self.redo(); next = Some(4); }
                    4 if el > 0.5 => {
                        info["redo"] = json!({ "offset": self.audio_offset(), "player": self.player.audio_offset(), "ok": (self.audio_offset() - 0.19).abs() < 1e-9 && (self.player.audio_offset() - 0.19).abs() < 1e-9 });
                        self.player.seek(0.0); self.player.play(); next = Some(5);
                    }
                    5 if el > 1.5 => {
                        info["playing"] = json!({ "running": self.player.running_offset(), "ok": self.player.running_offset().is_some_and(|x| (x - 0.19).abs() < 1e-9) });
                        // 재생 중에 0 으로 되돌리고 −0.1 을 세 번 → −0.3초
                        if let (Some(z), Some(m)) = (rect(self, "reset"), rect(self, "-0.1")) { self.t_click(z.center(), egui::Modifiers::NONE); for _ in 0..3 { self.t_click(m.center(), egui::Modifiers::NONE); } }
                        next = Some(6);
                    }
                    6 if idle && el > 1.0 => {
                        info["whilePlaying"] = json!({ "offset": self.audio_offset(), "running": self.player.running_offset(), "playing": self.player.playing(), "ok": (self.audio_offset() + 0.3).abs() < 1e-9 && self.player.running_offset().is_some_and(|x| (x + 0.3).abs() < 1e-9) });
                        self.player.stop();
                        let sp = PathBuf::from(t.report.clone().unwrap()).with_extension("sshorts");
                        self.project_path = Some(sp.clone()); self.save_project(false);
                        let saved = Project::load(&sp).map(|p| sermon_shorts::sync::of(&p.rest)).unwrap_or(f64::NAN);
                        let raw: Value = std::fs::read(&sp).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
                        info["saved"] = json!({ "file": sp, "value": saved, "raw": raw[sermon_shorts::sync::KEY], "unsaved": self.unsaved, "ok": (saved + 0.3).abs() < 1e-9 && !self.unsaved });
                        // 다른 값으로 바꾼 뒤 파일을 다시 열어 되돌아오는지
                        self.change_sync(0.0);
                        self.open_project(sp);
                        next = Some(7);
                    }
                    7 if el > 2.5 => {
                        info["reopen"] = json!({ "offset": self.audio_offset(), "player": self.player.audio_offset(), "unsaved": self.unsaved, "ok": (self.audio_offset() + 0.3).abs() < 1e-9 && (self.player.audio_offset() + 0.3).abs() < 1e-9 && !self.unsaved });
                        shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), false);
                        next = Some(8);
                    }
                    8 if el > 1.0 => {
                        // 숫자 칸에 직접 넣기: 눌러서 고치기 → 전체 선택 → 120 → Enter
                        if let Some(v) = rect(self, "value") { self.t_click(v.center(), egui::Modifiers::NONE); self.t_key(egui::Key::A, egui::Modifiers::COMMAND); self.t_text("0.12"); self.t_key(egui::Key::Enter, egui::Modifiers::NONE); }
                        next = Some(9);
                    }
                    9 if idle && el > 1.0 => {
                        info["typed"] = json!({ "offset": self.audio_offset(), "player": self.player.audio_offset(), "unsaved": self.unsaved, "ok": (self.audio_offset() - 0.12).abs() < 1e-9 && (self.player.audio_offset() - 0.12).abs() < 1e-9 && self.unsaved });
                        // 0.5배속 반복 듣기
                        if let Some(r) = rect(self, "slow") { self.t_click(r.center(), egui::Modifiers::NONE); }
                        next = Some(10);
                    }
                    10 if idle && el > 2.0 => {
                        info["slowOn"] = json!({ "speed": self.player.speed(), "playing": self.player.playing(), "loop": self.audio.slow, "outT": self.player.out_t, "ok": self.player.speed() == 0.5 && self.player.playing() && self.audio.slow.is_some_and(|(a, b)| self.player.out_t >= a - 0.05 && self.player.out_t <= b + 0.05) });
                        shot(ctx, std::env::var("SS_SHOT3").ok().map(PathBuf::from), false);
                        next = Some(11);
                    }
                    // 4초 구간을 0.5배속이면 8초: 9초 뒤에도 되풀이 중이어야
                    11 if el > 9.0 => {
                        info["slowLoop"] = json!({ "playing": self.player.playing(), "outT": self.player.out_t, "ok": self.player.playing() && self.audio.slow.is_some_and(|(a, b)| self.player.out_t >= a - 0.05 && self.player.out_t <= b + 0.05) });
                        if let Some(r) = rect(self, "slow") { self.t_click(r.center(), egui::Modifiers::NONE); }
                        next = Some(12);
                    }
                    12 if idle && el > 0.8 => {
                        info["slowOff"] = json!({ "speed": self.player.speed(), "playing": self.player.playing(), "ok": self.player.speed() == 1.0 && !self.player.playing() && self.audio.slow.is_none() });
                        finish = true;
                    }
                    _ => {}
                }
                if finish || el > 120.0 {
                    let all = ["clicks", "undo", "redo", "playing", "whilePlaying", "saved", "reopen", "typed", "slowOn", "slowLoop", "slowOff"].iter().all(|k| info[*k]["ok"] == true);
                    info["pass"] = json!(all);
                    info["stepAtEnd"] = json!(s);
                    if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    t.step = 99;
                } else if let Some(n) = next { t.step = n; t.t0 = Instant::now(); }
                self.test_words = info.to_string();
            }
            // 유튜브 불러오기 오래 걸림: 가짜 yt-dlp(응답 없음) → '오래 걸립니다' 안내 + [취소]/[다시 불러오기] → 취소하면 yt-dlp 프로세스가 끝나고 창은 그대로 (SS_YTDLP, FAKE_DIR, SS_LOAD_SLOW_SECS)
            ("ytslow", 0) if t.t0.elapsed().as_secs_f64() > 1.0 => { self.cmd_load_url("https://www.youtube.com/watch?v=vid00000099".into()); t.step = 1; t.t0 = Instant::now(); }
            ("ytslow", 1) if t.t0.elapsed().as_secs_f64() > 5.5 => {
                self.test_words = json!({ "beforeCancel": self.test_url_state() }).to_string();
                shot(ctx, std::env::var("SS_SHOT1").ok().map(PathBuf::from), false);
                t.step = 2; t.t0 = Instant::now();
            }
            ("ytslow", 2) if t.t0.elapsed().as_secs_f64() > 1.0 => {
                let hb = || std::fs::read_to_string(std::path::Path::new(&std::env::var("FAKE_DIR").unwrap_or_default()).join("heartbeat.txt")).unwrap_or_default();
                self.test_url_stop();
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                info["hbAtCancel"] = json!(hb());
                self.test_words = info.to_string();
                t.step = 3; t.t0 = Instant::now();
            }
            ("ytslow", 3) if t.t0.elapsed().as_secs_f64() > 1.5 => {
                let hb = std::fs::read_to_string(std::path::Path::new(&std::env::var("FAKE_DIR").unwrap_or_default()).join("heartbeat.txt")).unwrap_or_default();
                let mut info: Value = serde_json::from_str(&self.test_words).unwrap_or(json!({}));
                let at = info["hbAtCancel"].as_str().unwrap_or("").to_string();
                let slow_shown = info["beforeCancel"]["loading"] == true && info["beforeCancel"]["secs"].as_u64().unwrap_or(0) >= crate::ui_chat::load_slow_secs();
                info["afterCancel"] = self.test_url_state();
                // 취소한 뒤 심장 박동이 더 이어지면 yt-dlp 가 안 끝난 것 (취소 클릭 직후 한두 번은 더 찍힐 수 있어 1초 뒤 값과 비교)
                info["hbAfter"] = json!(hb);
                std::thread::sleep(std::time::Duration::from_millis(700));
                let hb2 = std::fs::read_to_string(std::path::Path::new(&std::env::var("FAKE_DIR").unwrap_or_default()).join("heartbeat.txt")).unwrap_or_default();
                let killed = hb == hb2 && !hb.is_empty();
                info["pass"] = json!(slow_shown && killed && info["afterCancel"]["loading"] == false && self.import.dlg.is_some());
                info["detail"] = json!({ "slowShown": slow_shown, "killed": killed });
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&info).unwrap()); }
                shot(ctx, std::env::var("SS_SHOT2").ok().map(PathBuf::from), true);
                t.step = 9;
            }
            // 유튜브 불러오기 실패가 모듈 문제로 보이면 [업데이트] 안내 (가짜 yt-dlp 가 403 을 낸다)
            ("ytupdate", 0) if t.t0.elapsed().as_secs_f64() > 1.0 => { self.cmd_load_url("https://www.youtube.com/watch?v=vid00000098".into()); t.step = 1; t.t0 = Instant::now(); }
            ("ytupdate", 1) if t.t0.elapsed().as_secs_f64() > 4.0 => {
                let st = self.test_url_state();
                shot(ctx, std::env::var("SS_SHOT1").ok().map(PathBuf::from), false);
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&json!({ "state": st, "pass": st["suggestsUpdate"] == true && st["loading"] == false })).unwrap()); }
                t.step = 2; t.t0 = Instant::now();
            }
            ("ytupdate", 2) if t.t0.elapsed().as_secs_f64() > 1.0 => { ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 9; }
            // 유튜브 자막이 정말 없는 영상: AI 대화에서 불러오면 '이 PC에서 음성 인식으로 자막을 만들까요?' 창
            ("ytnosubs", 0) if t.t0.elapsed().as_secs_f64() > 1.0 => { self.chat_load("https://www.youtube.com/watch?v=vid00000097".into()); t.step = 1; t.t0 = Instant::now(); }
            ("ytnosubs", 1) if t.t0.elapsed().as_secs_f64() > 6.0 => {
                let asked = self.chat.ask_stt.is_some();
                shot(ctx, std::env::var("SS_SHOT1").ok().map(PathBuf::from), false);
                if let Some(p) = &t.report { let _ = std::fs::write(p, serde_json::to_string_pretty(&json!({ "asked": asked, "pass": asked })).unwrap()); }
                t.step = 2; t.t0 = Instant::now();
            }
            ("ytnosubs", 2) if t.t0.elapsed().as_secs_f64() > 1.0 => { ctx.send_viewport_cmd(egui::ViewportCommand::Close); t.step = 9; }
            // 화면 찍기: 다른 창에 가려져도 앱이 그린 그대로 PNG 로 (--test shot --report 경로.png)
            ("shot", 0) if t.t0.elapsed().as_secs_f64() > 5.0 => {
                let out = t.report.clone(); let c2 = ctx.clone();
                ctx.request_screenshot(move |img| {
                    if let Some(p) = out { let [w, h] = img.size; let mut buf = Vec::with_capacity(w * h * 4); for px in &img.pixels { buf.extend_from_slice(&px.to_array()); }
                        let _ = image::save_buffer(&p, &buf, w as u32, h as u32, image::ColorType::Rgba8); }
                    c2.send_viewport_cmd(egui::ViewportCommand::Close);
                });
                t.step = 1;
            }
            _ => {}
        }
        self.test = Some(test);
    }
}

/// 앱이 그린 화면을 PNG 로 (close 면 찍은 뒤 창을 닫는다)
pub(crate) fn shot(ctx: &egui::Context, out: Option<PathBuf>, close: bool) {
    let c2 = ctx.clone();
    ctx.request_screenshot(move |img| {
        if let Some(p) = out { let [w, h] = img.size; let mut buf = Vec::with_capacity(w * h * 4); for px in &img.pixels { buf.extend_from_slice(&px.to_array()); }
            let _ = image::save_buffer(&p, &buf, w as u32, h as u32, image::ColorType::Rgba8); }
        if close { c2.send_viewport_cmd(egui::ViewportCommand::Close); }
    });
}

/// 시험용 가짜 입력 (한 화면에 한 묶음씩)
impl App {
    /// [목소리] 탭 안에서 굴리기 (보정 단추 자리에 마우스를 두고)
    fn t_scroll_voice(&mut self, dy: f32) {
        let Some(r) = self.clean.rects.iter().find(|x| x.0 == "details").map(|x| x.1) else { return };
        let at = egui::pos2(r.center().x, r.center().y.clamp(500.0, 700.0));
        self.t_queue(vec![egui::Event::PointerMoved(at), egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, dy), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel, modifiers: egui::Modifiers::NONE }], egui::Modifiers::NONE);
        self.t_queue(vec![], egui::Modifiers::NONE);
    }

    fn t_queue(&mut self, ev: Vec<egui::Event>, mods: egui::Modifiers) { self.test_input.push_back((ev, mods)); }
    fn t_press(&mut self, p: egui::Pos2, mods: egui::Modifiers, pressed: bool) { self.t_queue(vec![egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: mods }], mods); }
    pub(crate) fn t_click(&mut self, p: egui::Pos2, mods: egui::Modifiers) {
        self.t_queue(vec![egui::Event::PointerMoved(p)], mods);
        self.t_press(p, mods, true); self.t_press(p, mods, false);
        self.t_queue(vec![], egui::Modifiers::NONE);
    }
    pub(crate) fn t_dbl(&mut self, p: egui::Pos2) {
        let n = egui::Modifiers::NONE;
        self.t_queue(vec![egui::Event::PointerMoved(p)], n);
        self.t_press(p, n, true); self.t_press(p, n, false); self.t_press(p, n, true); self.t_press(p, n, false);
        self.t_queue(vec![], n);
    }
    pub(crate) fn t_key(&mut self, key: egui::Key, mods: egui::Modifiers) {
        self.t_queue(vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: mods }], mods);
        self.t_queue(vec![egui::Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers: mods }], egui::Modifiers::NONE);
    }
    /// 대화 칸 단추 자리가 직전 화면과 같을 때만 (스크롤·칸 높이가 바뀌는 중에는 누르지 않는다)
    pub(crate) fn t_stable_rect(&mut self, name: &str) -> Option<egui::Rect> {
        let r = self.chat.rects.iter().find(|x| x.0 == name).map(|x| x.1)?;
        let key = format!("stable:{name}");
        let prev = self.test_stable.get(&key).copied();
        self.test_stable.insert(key, r);
        (prev == Some(r)).then_some(r)
    }    /// 아무 단추 자리: 직전 화면과 같을 때만 (창이 처음 크기를 잡는 중에는 누르지 않는다)
    pub(crate) fn t_stable(&mut self, key: &str, r: Option<egui::Rect>) -> Option<egui::Rect> {
        let r = r?;
        let prev = self.test_stable.insert(format!("s2:{key}"), r);
        (prev == Some(r)).then_some(r)
    }    pub(crate) fn t_text(&mut self, s: &str) { self.t_queue(vec![egui::Event::Text(s.into())], egui::Modifiers::NONE); }
    fn t_word(&self, i: usize) -> Option<egui::Rect> { self.word_rects.iter().find(|(j, _)| *j == i).map(|x| x.1) }
}