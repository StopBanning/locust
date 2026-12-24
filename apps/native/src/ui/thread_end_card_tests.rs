use super::*;
use rune::{ElementInfo, FontSmoothing, Runtime};
use std::path::{Path, PathBuf};

const CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const ACTIVITY: &str = include_str!("../../../desktop/src/renderer/src/components/ActivityCard.tsx");

fn draw(s: State, smoothing: FontSmoothing) -> Runtime<State> {
    let mut fonts = rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono"));
    fonts.set_font_smoothing(smoothing);
    let mut rt = Runtime::with_text(s,
        |s, _| message_column(&s.ledger.as_ref().unwrap().items, "Codec", &Palette::new(true), s),
        (740.0, 1500.0), rune::Env::new(true, 1.0), fonts);
    rt.frame(0.0);
    rt.frame(0.02);
    rt
}

fn fixture() -> State {
    let mut s = State::default();
    crate::scenes::thread_end_scene(&mut s);
    s
}

fn painted(rt: &Runtime<State>, f: impl Fn(&ElementInfo) -> bool) -> ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && f(e)).expect("element in the finished turn")
}

fn ends(rt: &Runtime<State>, suffix: &str) -> ElementInfo {
    painted(rt, |e| e.key.as_ref().is_some_and(|k| k.ends_with(suffix)))
}

fn said(rt: &Runtime<State>, words: &str) -> ElementInfo {
    painted(rt, |e| e.text.as_deref() == Some(words))
}

fn press(rt: &mut Runtime<State>, e: &ElementInfo) {
    let [x,y,w,h] = e.rect;
    rt.pointer_down(x+w/2.0,y+h/2.0);
    rt.pointer_up(x+w/2.0,y+h/2.0);
    rt.frame(0.04);
    rt.frame(0.20);
}

fn row_button(rt: &Runtime<State>, label: &str) -> ElementInfo {
    painted(rt, |e| e.role == "button" && e.label.as_deref() == Some(label))
}

fn find_file_trace(s: &mut State) -> &mut locust_core::activity_trace::Trace {
    s.ledger.as_mut().unwrap().items.iter_mut().find_map(|i| match i { ledger::Item::Trace(t) => Some(t), _ => None }).unwrap()
}

// ActivityCard.tsx:412–424, 569–588 and shell.css:1967–1997, 2127–2156.
#[test]
fn the_finished_window_draws_one_card_with_names_statuses_and_no_partial_total() {
    assert!(CSS.contains(".lc-filerow__line:hover {\n  background: var(--lc-hover-surface);"));
    assert!(CSS.contains(".lc-filerow__name {\n  font-family: var(--lc-font-ui);"));
    assert!(ACTIVITY.contains("rowCountsList.every"));
    for mode in [FontSmoothing::On, FontSmoothing::Off] {
        let rt=draw(fixture(), mode);
        let card=ends(&rt,"/turn-foot");
        let head=said(&rt,"Edited 7 files");
        let name=said(&rt,"receipt.ts");
        assert!(head.rect[1] < name.rect[1] && card.rect[1] <= head.rect[1]);
        assert_eq!(card.radius, crate::look::tokens(true).px("radius-card"));
        assert_eq!(name.help.as_deref(), Some("src/receipt.ts"));
        assert!(said(&rt,"new").rect[1] > head.rect[1]);
        assert!(said(&rt,"deleted").rect[1] > head.rect[1]);
        let ink = crate::look::tokens(true);
        assert_eq!(said(&rt, "+1").text_color, Some(ink.color("diff-add-mark")));
        assert_eq!(said(&rt, "−1").text_color, Some(ink.color("diff-del-mark")));
        assert!(!rt.elements().iter().any(|e| e.text.as_ref().is_some_and(|v| v.contains("MODIFIED") || v.contains("ADDED"))));
        // ActivityCard.tsx:410-413: the unreported change is not a file row, so the six known rows are totalled, as
        // Electron's render of this fixture shows (+5 −5).
        let totals = rt.elements().into_iter().find(|e| e.key.as_ref().is_some_and(|k| k.ends_with("/files/totals"))).expect("the head totals");
        let inside: Vec<String> = rt.elements().into_iter().filter(|e| e.text.is_some() && e.rect[1] >= totals.rect[1] && e.rect[1] < totals.rect[1] + totals.rect[3] && e.rect[0] >= totals.rect[0] && e.rect[0] < totals.rect[0] + totals.rect[2]).filter_map(|e| e.text).collect();
        assert!(inside.iter().any(|t| t == "+5") && inside.iter().any(|t| t == "−5"), "{inside:?}");
        assert!(!rt.elements().iter().any(|e| e.key.as_ref().is_some_and(|k| k.contains("/trace/") && k.ends_with("/files"))));
    }
}

// case: leaves a fold that is only a row or two over alone
#[test]
fn seven_files_stay_whole_and_the_eighth_uses_the_quiet_more_line() {
    let rt = draw(fixture(), FontSmoothing::Off);
    assert!(!rt.elements().iter().any(|e| e.key.as_ref().is_some_and(|k| k.ends_with("/files/more"))));
    let eighth = || {
    let mut s=fixture();
    let pane=s.ledger.as_mut().unwrap();
    let row=pane.items.iter().find_map(|i| match i {
        ledger::Item::Tool { name,status,detail,.. } if detail.patch.is_some() => {
            let mut d=detail.clone();
            d.id="extra-file".into();
            let patch=d.patch.as_mut().unwrap();
            patch.text=patch.text.replace("src/receipt.ts","extra.ts");
            Some(ledger::Item::Tool{name:name.clone(),status:*status,detail:d,summary:"extra.ts".into()})
        }
        _=>None,
    }).unwrap();
    let at=pane.items.iter().position(|i| matches!(i, ledger::Item::Trace(_))).unwrap();
    pane.items.insert(at,row);
    s
    };
    let mut rt=draw(eighth(),FontSmoothing::Off);
    let more=row_button(&rt,"Show 3 more");
    assert_eq!(more.radius,0.0);
    press(&mut rt,&more);
    assert!(rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|v| v.contains("counts-unknown.txt"))));
    assert!(rt.state.activity_open.iter().any(|(k,v)| k.ends_with("/files/all") && *v));
    let mut rt = draw(eighth(), FontSmoothing::Off);
    let old = row_button(&rt, "Show 3 more");
    rt.update(|s,_| s.ledger.as_mut().unwrap().snapshot.tip = "a newer turn".into());
    press(&mut rt, &old);
    assert!(!rt.state.activity_open.iter().any(|(k,v)| k.ends_with("/files/all") && *v));
}

#[test]
fn pressing_a_file_discloses_its_actual_diff_and_a_replaced_turn_rejects_the_press() {
    let mut rt=draw(fixture(),FontSmoothing::Off);
    let row=row_button(&rt,"receipt.ts");
    press(&mut rt,&row);
    assert!(rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.trim() == "after")));
    let mut rt=draw(fixture(),FontSmoothing::Off);
    let row=row_button(&rt,"receipt.ts");
    rt.update(|s,_| s.ledger.as_mut().unwrap().snapshot.tip="replacement".into());
    press(&mut rt,&row);
    assert!(!rt.state.activity_open.iter().any(|(k,v)| k.contains("/foot/") && *v));
}

struct Scratch(PathBuf);
impl Drop for Scratch { fn drop(&mut self) { let _=std::fs::remove_dir_all(&self.0); } }

fn with_file() -> (Scratch, State) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir=Scratch(std::env::temp_dir().join(format!("thread-end-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))));
    std::fs::create_dir_all(dir.0.join("src")).unwrap();
    std::fs::write(dir.0.join("src/receipt.ts"),"the full saved file\n").unwrap();
    let mut s=fixture();
    s.ledger.as_mut().unwrap().header.folder=Some(dir.0.to_string_lossy().into_owned());
    (dir,s)
}

// case: offers Copy on a changed file's row, beside Open and Show
#[test]
fn the_three_icons_act_on_the_exact_current_file_and_not_an_old_turn() {
    let (dir,s)=with_file();
    let mut rt=draw(s,FontSmoothing::Off);
    let board=rune::clipboard::memory();
    rt.use_clipboard(&board);
    for label in ["Open src/receipt.ts","Copy src/receipt.ts","Show src/receipt.ts in the file manager"] {
        let button=row_button(&rt,label);
        assert_eq!([button.rect[2],button.rect[3]], [26.0,26.0]);
        press(&mut rt,&button);
    }
    rt.update(|s,_| crate::reply_actions::wait_for_file_open_test(s));
    rt.frame(0.016);
    assert_eq!(rt.state.file_view.as_ref().unwrap().0.path,"src/receipt.ts");
    assert_eq!(rt.state.file_view.as_ref().unwrap().1.as_deref(),Ok("the full saved file\n"));
    assert_eq!(board.text().map(|t| t.to_string()).as_deref(),Some("the full saved file\n"));
    assert_eq!(rt.state.handed_file_refusal.as_ref().map(|(_, path)| Path::new(path)), Some(dir.0.join("src/receipt.ts").as_path()));
    for label in ["Open src/receipt.ts","Copy src/receipt.ts","Show src/receipt.ts in the file manager"] {
        let (_stale_dir,mut s)=with_file();
        s.ledger.as_mut().unwrap().header.folder=Some(dir.0.to_string_lossy().into_owned());
        let mut rt=draw(s,FontSmoothing::Off);
        let board=rune::clipboard::memory();
        rt.use_clipboard(&board);
        let old=row_button(&rt,label);
        rt.update(|s,_| s.ledger.as_mut().unwrap().items.retain(|i| !matches!(i,ledger::Item::Tool { summary,.. } if summary == "src/receipt.ts")));
        press(&mut rt,&old);
        rt.update(|s,_| crate::reply_actions::wait_for_file_open_test(s));
        rt.frame(0.016);
        assert!(rt.state.file_view.is_none() && rt.state.handed_file_refusal.is_none() && board.text().is_none(),"{label} was stale");
    }
}

#[test]
fn complete_counts_sum_both_sides_once_and_the_copy_follows_the_trace() {
    for mode in [FontSmoothing::On, FontSmoothing::Off] {
        let mut s = fixture();
        s.ledger.as_mut().unwrap().items.retain(|i| !matches!(i, ledger::Item::Tool { summary,.. } if summary.ends_with("counts-unknown.txt")));
        let rt = draw(s, mode);
        let total = ends(&rt, "/files/totals");
        // The step line draws its own counts too (ActivityCard.tsx:510-514 `lc-steps__counts`): the totals' are the
        // ones on the totals' own line.
        let on_totals = |words: &'static str| painted(&rt, |e| e.text.as_deref() == Some(words)
            && e.rect[1] + e.rect[3] / 2.0 >= total.rect[1] && e.rect[1] + e.rect[3] / 2.0 <= total.rect[1] + total.rect[3]);
        let add = on_totals("+5");
        let del = on_totals("−5");
        assert!(total.rect[0] <= add.rect[0] && add.rect[0] < del.rect[0]);
        let duration = said(&rt,"7m 41s");
        let copy = painted(&rt, |e| e.key.as_ref().is_some_and(|k| k.contains("/trace-copy/")));
        assert!(copy.rect[0] > duration.rect[0] && total.rect[1] < duration.rect[1]);
    }
}

// ActivityCard.tsx:473–478, 571–574: only a name that repeats gets its parent folder.
#[test]
fn repeated_names_get_only_their_parent_and_keep_both_paths_on_hover() {
    for mode in [FontSmoothing::On, FontSmoothing::Off] {
        let mut s = fixture();
        for item in &mut s.ledger.as_mut().unwrap().items {
            if let ledger::Item::Tool { summary, detail, .. } = item && summary == "src/trace.ts" {
                *summary = "tests/receipt.ts".into();
                if let Some(patch) = &mut detail.patch {
                    patch.text = patch.text.replace("src/trace.ts", "tests/receipt.ts");
                }
            }
        }
        let rt=draw(s,mode);
        assert!(said(&rt, "src").rect[3] > 0.0);
        assert!(said(&rt, "tests").rect[3] > 0.0);
        for path in ["src/receipt.ts", "tests/receipt.ts"] {
            assert!(painted(&rt, |e| e.text.as_deref() == Some("receipt.ts") && e.help.as_deref() == Some(path)).rect[3] > 0.0);
        }
    }
}

// case: shows no counts and lets LARGE say it when true counts cannot be known
#[test]
fn a_cut_multi_file_diff_has_large_words_but_none_of_its_partial_counts() {
    let mut s = fixture();
    for item in &mut s.ledger.as_mut().unwrap().items {
        if let ledger::Item::Tool { summary,detail,.. } = item && summary == "src/receipt.ts"
            && let Some(patch) = &mut detail.patch
        {
            patch.truncated = true;
            let other = patch.text.replace("src/receipt.ts","src/cut.ts");
            patch.text.push_str(&other);
        }
    }
    let rt=draw(s,FontSmoothing::Off);
    let marked = said(&rt,"large");
    assert_eq!(marked.text_color,Some(crate::look::tokens(true).color("amber-text")));
    assert!(!rt.elements().iter().any(|e| e.key.as_ref().is_some_and(|k| k.ends_with("/files/totals"))));
    let affected = row_button(&rt,"receipt.ts");
    assert!(!rt.elements().iter().any(|e| {
        e.rect[1] >= affected.rect[1] && e.rect[1] + e.rect[3] <= affected.rect[1] + affected.rect[3]
            && matches!(e.text.as_deref(),Some("+1" | "−1"))
    }));
}

#[test]
fn the_runtime_note_is_below_the_trace_and_mutes_even_a_warning() {
    for mode in [FontSmoothing::On, FontSmoothing::Off] {
        let mut s=fixture();
        find_file_trace(&mut s).notices[0].level="warning".into();
        let rt=draw(s,mode);
        let notice=said(&rt,"Claude Code kept its setup note with this turn.");
        let source=said(&rt,"Claude Code");
        let footer=ends(&rt,"/turn-foot");
        let duration=said(&rt,"7m 41s");
        let host=painted(&rt,|e| e.help.as_deref()==Some("Claude Code called this a warning"));
        assert!(footer.rect[1]+footer.rect[3] <= duration.rect[1]);
        assert!(duration.rect[1]+duration.rect[3] <= notice.rect[1]);
        assert_eq!(notice.text_color,Some(crate::look::tokens(true).color("text-muted")));
        assert_eq!(source.rect[0]-host.rect[0],8.0);
        assert!((notice.rect[0]-(source.rect[0]+source.rect[2])-6.0).abs()<0.1);
        assert!(!rt.elements().iter().any(|e| e.text.as_deref()==Some("Runtime notices")));
    }
}

#[test]
fn locust_tv_without_a_native_change_record_never_claims_that_nothing_changed() {
    let mut s=fixture();
    let pane=s.ledger.as_mut().unwrap();
    pane.conversation.conversation_id=Some("locust.tv-import".into());
    pane.items.retain(|i| !matches!(i,ledger::Item::Tool { .. }));
    let t=find_file_trace(&mut s);
    t.changed_paths.clear();
    t.segments.push(locust_core::activity_trace::Segment { key:"files".into(),text:"no files changed".into(),tone:None });
    let rt=draw(s,FontSmoothing::Off);
    assert!(!rt.elements().iter().any(|e| e.text.as_deref()==Some("no files changed")));
    assert!(!rt.elements().iter().any(|e| e.key.as_ref().is_some_and(|k|k.ends_with("/turn-foot"))));
    assert!(said(&rt,"7m 41s").rect[3]>0.0);
}

#[test]
fn a_nonzero_recorded_count_still_reads_when_there_is_no_card() {
    let mut s = fixture();
    s.ledger.as_mut().unwrap().items.retain(|i| !matches!(i, ledger::Item::Tool { .. }));
    let trace = find_file_trace(&mut s);
    trace.segments.retain(|part| part.key != "files");
    trace.changed_paths.clear();
    trace.segments.push(locust_core::activity_trace::Segment { key: "files".into(), text: "2 files".into(), tone: None });
    let rt = draw(s, FontSmoothing::Off);
    assert!(said(&rt, "2 files").rect[3] > 0.0);
    assert!(said(&rt, "7m 41s").rect[3] > 0.0);
}

// Invisible to the test suite: explicitly run this one test in its own process to capture the two review frames.
#[test]
fn render_thread_end_for_review() {
    let Some(path)=std::env::var_os("LOCUST_THREAD_END_REVIEW") else { return };
    let dir=PathBuf::from(path);
    const SCENES: &[(&str,fn(&mut State))]=&[("thread-end",crate::scenes::thread_end_scene),("thread-end-light",crate::scenes::thread_end_light_scene)];
    let theme=std::env::var("LOCUST_THREAD_END_THEME").unwrap_or_else(|_|"thread-end".into());
    let mut args = vec!["--scene".into(),theme.clone(),
        "--snap".into(),dir.join(format!("{theme}.png")).to_string_lossy().into_owned(),"--at".into(),"2".into(),"--scale".into(),"1".into()];
    // Let a comparison use the same viewport as Electron, and measure shell.css:721–747 from
    // the same capture that produced the pixels. Keep the existing default viewport.
    if let Ok(size) = std::env::var("LOCUST_THREAD_END_SIZE") {
        args.extend(["--size".into(), size]);
    }
    args.extend(["--tree".into(), dir.join(format!("{theme}.tree.json")).to_string_lossy().into_owned()]);
    crate::picture_render(SCENES, args);
}

// Thread.tsx:700: an info notice is "a note" in its hover words, not "an info".
#[test]
fn an_info_notice_is_called_a_note() {
    let mut s=fixture();
    find_file_trace(&mut s).notices[0].level="info".into();
    let rt=draw(s,FontSmoothing::On);
    painted(&rt,|e| e.help.as_deref()==Some("Claude Code called this a note"));
    assert!(!rt.elements().iter().any(|e| e.help.as_deref()==Some("Claude Code called this a info")));
}
