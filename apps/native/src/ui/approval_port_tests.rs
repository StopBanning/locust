use super::*;
use locust_core::approval_patch::ToolPatch;
use rune::{Env, Runtime};

const CSS: &str = include_str!("../../tests/fixtures/approval-card-3f8b2e0b2.css");

fn rule(selector: &str) -> &str {
    CSS.split_once(&format!("{selector} {{")).unwrap().1.split_once('}').unwrap().0
}

fn request(detail: &str) -> approval::Request {
    approval::Request {
        approval_id: "ap_approval_port".into(),
        mission_id: "mission_1".into(),
        runtime: "codex".into(),
        kind: approval::Kind::Command,
        summary: "Run a command".into(),
        detail: detail.into(),
        cwd: Some("/work/app".into()),
        requested_at: "2026-11-30T00:00:00.000Z".into(),
        always_covers: None,
        always_key: None,
        data_sent_says: None,
        reversible_says: None,
        patch: None,
        skippable: false,
        answer_in: None,
        claude_input: None,
        questions: Vec::new(),
    }
}

fn render_state() -> State {
    let mut s = State::default();
    // A compound command cannot be saved as a rule. The Electron capture has no rule context.
    s.pending_approvals = vec![request("touch hello.txt; echo ready")];
    s
}

fn card_only(s: &State, _: &mut Cx<State>) -> El {
    let p = Palette::new(true);
    col().w_full().h_full().padding(20.0).fill(p.bg).child(approval_card(s, &p))
}

fn window(s: State, width: f32) -> Runtime<State> {
    let mut rt = Runtime::new(s, card_only, (width, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn item(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn press(rt: &mut Runtime<State>, key: &str) {
    // The longer “Deny and say why” moves Back. Let the virtual layout settle before pressing its center.
    super::approval_active_thread_tests::settle(rt);
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    assert!(rt.element_at(x, y).is_some_and(|hit| hit.key() == Some(key) || hit.path().contains(key)),
        "the current center must hit {key}");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    super::approval_active_thread_tests::settle(rt);
}

// No Electron component test covers denial field geometry; read the pinned .lc-input and .lc-approval__deny above.
#[test]
fn denial_has_its_input_beside_deny_and_back_and_does_not_answer_until_then() {
    assert!(rule(".lc-input").contains("height: 34px"));
    assert!(rule(".lc-input").contains("border: 1px solid var(--lc-border-card)"));
    assert!(rule(".lc-approval__reason").contains("flex: 1 1 260px"));
    assert!(rule(".lc-approval__actions").contains("flex-wrap: wrap"));
    let mut rt = window(render_state(), 900.0);
    press(&mut rt, "deny");
    let field = item(&rt, "approval-reason");
    let deny = item(&rt, "approval-confirm-denial");
    let back = item(&rt, "approval-denial-back");
    let l = crate::look::controls::Look::new(true);
    assert_eq!(field.rect[3], 34.0);
    assert_eq!(field.border_width, 1.0);
    assert_eq!(field.border, l.c("border-card"));
    assert_eq!(field.fill, l.c("bg-raised"));
    assert_eq!(field.label.as_deref(), Some("Why you are denying it"));
    assert!((field.rect[1] + field.rect[3] / 2.0 - deny.rect[1] - deny.rect[3] / 2.0).abs() < 1.0);
    assert!(field.rect[0] + field.rect[2] <= deny.rect[0] && deny.rect[0] < back.rect[0]);
    assert!(rt.state.pending_approvals.first().is_some(), "the reason step did not answer the card");
    assert!(rt.state.approval_forms[&rt.state.pending_approvals[0].approval_id].reason.focused, "the reason is ready for typing");
    rt.paste("That would change the wrong file");
    rt.frame(0.0);
    assert_eq!(rt.state.approval_forms[&rt.state.pending_approvals[0].approval_id].reason.text, "That would change the wrong file");
    press(&mut rt, "approval-denial-back");
    assert!(!rt.state.approval_forms[&rt.state.pending_approvals[0].approval_id].denying, "Back leaves the denial form");
    assert!(rt.find("approval-reason").is_none());
    assert!(rt.state.approval_forms[&rt.state.pending_approvals[0].approval_id].reason.text.is_empty());
    assert!(rt.state.pending_approvals.first().is_some(), "Back only cancels the draft");
}

// case: ApprovalCard.tsx:493–512, shell.css:10821–10830 — the input centers its text inside its own border.
#[test]
fn the_denial_caret_starts_inside_the_border_and_centers_on_the_line() {
    let _font = rune::text::with_families("Inter", "Inter");
    for smoothing in [rune::FontSmoothing::On, rune::FontSmoothing::Off] {
        let mut rt = window(render_state(), 900.0);
        rt.set_font_smoothing(smoothing);
        press(&mut rt, "deny");
        let field = item(&rt, "approval-reason");
        let [left, top, _, height] = field.rect;
        let [x, y, _, h] = field.caret.expect("the real input focuses on opening");
        assert!((x - left - 12.0).abs() < 0.5, "1px border + 11px pad: {field:?}");
        assert!((y + h / 2.0 - top - height / 2.0).abs() < 2.0, "the caret is vertically centered: {field:?}");
    }
}

// case: ApprovalCard.tsx:510–511 — the focused reason field limits the edit to 500 UTF-16 units.
#[test]
fn the_denial_field_enforces_the_browser_limit_before_a_reason_is_sent() {
    let mut rt = window(render_state(), 900.0);
    press(&mut rt, "deny");
    let prefix = "🟢".repeat(250);
    rt.paste(format!("{prefix}extra"));
    rt.frame(0.0);
    assert_eq!(rt.state.approval_forms[&rt.state.pending_approvals[0].approval_id].reason.text, prefix);
    assert_eq!(rt.state.approval_forms[&rt.state.pending_approvals[0].approval_id].reason.text.encode_utf16().count(), 500);
    assert!(rt.state.pending_approvals.first().is_some(), "typing does not decide");
}

// case: shell.css:10846–10862 — the focused denial field takes a neutral 1px edge and 3px glow.
#[test]
fn the_denial_field_uses_electrons_focus_edge_and_glow() {
    let css = include_str!("../../../desktop/src/renderer/src/shell.css");
    let focus = css.split_once(".lc-input:focus-visible {").unwrap().1.split_once('}').unwrap().0;
    assert!(focus.contains("border-color: var(--lc-focus-edge)"));
    assert!(focus.contains("box-shadow: 0 0 0 3px var(--lc-focus-glow)"));
    for dark in [true, false] {
        let mut rt = Runtime::new(render_state(), |s, cx| approval_card(s, &Palette::new(cx.system_dark())),
            (900.0, 800.0), Env::new(dark, 1.0));
        rt.frame(0.0);
        press(&mut rt, "deny");
        let l = crate::look::controls::Look::new(dark);
        for (width, token) in [(1.0, "focus-edge"), (3.0, "focus-glow")] {
            let color = l.c(token).premul(1.0);
            assert!(rt.instances.iter().any(|i| i.fill == [0.0; 4] && i.params[0] == width && i.border == color), "{token} in dark={dark}");
        }
    }
}

// The patch strip's geometry is not covered by Electron's runtime-attribution test.
#[test]
fn the_patch_has_a_single_rule_and_counts_at_its_far_edge() {
    assert!(rule(".lc-approval__patch").contains("border-top: 1px solid var(--lc-border-hairline)"));
    assert!(rule(".lc-approval__patchhead").contains("justify-content: space-between"));
    let mut req = request("hello.txt");
    req.kind = approval::Kind::FileChange;
    req.patch = Some(ToolPatch {
        text: "--- /dev/null\n+++ b/hello.txt\n@@ -0,0 +1 @@\n+hello\n".into(),
        added: 1,
        removed: 0,
        truncated: false,
    });
    let mut s = render_state();
    s.pending_approvals = vec![req];
    let rt = window(s, 900.0);
    let card = item(&rt, "approval-ap_approval_port").rect;
    let rule = item(&rt, "approval-patch-rule");
    let counts = item(&rt, "approval-patch-counts").rect;
    assert_eq!(rule.rect[3], 1.0);
    // shell.css:1891–1895,3945–3964: the ruled strip runs to the inside edges.
    assert_eq!(rule.rect[2], card[2] - 2.0, "the strip is flush inside the card border");
    assert_eq!(rule.fill, crate::look::controls::Look::new(true).c("border-hairline"));
    assert!((card[0] + card[2] - counts[0] - counts[2] - 13.0).abs() < 1.0);
    assert!(rt.find("approval-patch-file/hello.txt").is_some(), "the file stays named");
    let words: Vec<_> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(words.iter().any(|w| w == "+1"));
    assert!(words.iter().all(|w| w != "−0"), "LineCounts.tsx:17–20 omits zero counts");
}

// shell.css:15317–15323 and tokens.css:545. Verify the note geometry on the actual card.
#[test]
fn the_note_uses_description_size_and_the_cards_twelve_point_insets() {
    // Keep Rune’s measured font on this test thread while the window lays out.
    let _font = rune::text::with_families("Inter", "Inter");
    assert!(rule(".lc-approval__note").contains("font-size: var(--lc-text-description)"));
    assert!(CSS.contains("--lc-text-description: 13px"));
    let rt = window(render_state(), 900.0);
    let note = item(&rt, "approval-note");
    let card = item(&rt, "approval-ap_approval_port").rect;
    let l = crate::look::controls::Look::new(true);
    let face = type_::BODY.lh(13.0 * 1.55);
    let height = rune::text::measure(note.text.as_deref().unwrap(), &[], face, None).1;
    assert!((note.rect[3] - height).abs() < 0.5, "{:?}", note.rect);
    assert_eq!(note.text_color, Some(l.c("text-muted")));
    assert!((note.rect[0] - card[0] - 13.0).abs() < 0.5);
    assert!((card[1] + card[3] - note.rect[1] - note.rect[3] - 13.0).abs() < 0.5);
}

// ApprovalCard.tsx:387 uses a dl; shell.css:2826–2836 leaves the Chromium 1em block margins intact.
#[test]
fn receipt_keeps_the_definition_lists_margins_and_exact_value_column() {
    // Keep Rune’s measured font on this test thread while the window lays out.
    let _font = rune::text::with_families("Inter", "Inter");
    // Change 5 (Colin's yes, 26 Nov) shows the unknown Effects row only for a careful command, so measure one.
    let mut careful = State::default();
    careful.pending_approvals = vec![request("rm -rf build")];
    let rt = window(careful, 800.0);
    let head = item(&rt, "approval-head").rect;
    let receipt = item(&rt, "approval-receipt").rect;
    let actions = item(&rt, "approval-actions").rect;
    let effect = item(&rt, "approval-effects").rect;
    let face = type_::BODY.lh(13.0 * 1.55);
    assert!((receipt[1] - head[1] - head[3] - face.size).abs() < 0.5);
    assert!((actions[1] - receipt[1] - receipt[3] - face.size).abs() < 0.5);
    assert!((effect[2] - 60.0 * rune::text::advance("0", face)).abs() < 0.5);
}

// Only invoked with JOB47_RENDER_DIR set on a selected subprocess. No application setup or poll runs.
#[test]
fn render_approval_card_for_parity() {
    let Some(dir) = std::env::var_os("JOB47_RENDER_DIR") else { return };
    let dir = std::path::PathBuf::from(dir);
    let out = dir.join("approval.png");
    let app = App::new(AppSpec {
        fonts: crate::look::FONTS,
        families: crate::look::families_for("geist"),
        ..AppSpec::new("Approval card parity", (800.0, 800.0), render_state, card_only)
    });
    let args = ["--scale", "1", "--at", "1", "--snap", out.to_str().unwrap(), "--crop", "approval-ap_approval_port"];
    rune::tooling::headless(
        crate::main_window_look(app),
        rune::tooling::Args::parse_from(args.map(str::to_owned).into()),
    );
    assert!(out.is_file(), "the approval card was rendered");
}

// Press the old button in its last drawn frame, not a newer frame that has already hidden it.
#[test]
fn a_replaced_cards_buttons_cannot_answer_the_new_card_before_redraw() {
    let _engine = locust_core::native::hooks::no_saved_rules();
    for key in ["approve-once", "approve-always", "dont-ask-again", "deny",
        "approval-confirm-denial", "approval-save-deny", "approval-denial-back"] {
        let mut state = State::default();
        state.pending_approvals = vec![request("touch approval-fixture.txt")];
        state.approval_forms.entry(state.pending_approvals[0].approval_id.clone()).or_default().shown = std::time::Instant::now() - std::time::Duration::from_secs(2);
        let mut rt = window(state, 1200.0);
        if key.starts_with("approval-") {
            press(&mut rt, "deny");
        }
        super::approval_active_thread_tests::settle(&mut rt);
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        // Thread.tsx:1923–1933: request identities separate the old and replacement forms.
        let old_id = rt.state.pending_approvals[0].approval_id.clone();
        let denial_open = rt.state.approval_forms[&old_id].denying;
        rt.state.pending_approvals.first_mut().unwrap().approval_id = "replacement_approval_port".into();
        // No frame here. Capture and release still reach the rendered old request's actual callback.
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        super::approval_active_thread_tests::settle(&mut rt);
        let pending = rt.state.pending_approvals.first().expect("the replacement must remain");
        assert_eq!(pending.approval_id, "replacement_approval_port", "{key}");
        assert!(rt.state.approval_notice.is_none(), "{key} must not reach the approval boundary");
        assert_eq!(rt.state.approval_forms[&old_id].denying, denial_open, "{key} must not change the old card's form");
        assert!(!rt.state.approval_forms.contains_key(&pending.approval_id), "{key} must not change the new card's form");
    }
}

// ApprovalCard.tsx:449–450 has no focused test for an unreadable patch. Read .lc-settings__note in the pinned CSS.
#[test]
fn an_unreadable_patch_uses_electrons_description_ink_and_paragraph() {
    let css = include_str!("../../tests/fixtures/approval-card-3f8b2e0b2.css");
    assert!(css.contains(".lc-settings__note {\n  font-size: var(--lc-text-description);\n  color: var(--lc-text-secondary);"));
    let mut broken = request("");
    broken.kind = approval::Kind::FileChange;
    broken.patch = Some(ToolPatch { text: "not a unified diff".into(), added: 0, removed: 0, truncated: false });
    let mut state = State::default();
    state.pending_approvals = vec![broken];
    let rt = window(state, 900.0);
    let note = item(&rt, "approval-unreadable-patch");
    assert_eq!(note.text.as_deref(), Some("Codex sent a change this build could not read as a diff."));
    assert_eq!(note.text_color, Some(crate::look::controls::Look::new(true).c("text-secondary")));
    assert!((note.rect[3] - type_::BODY.line_height).abs() < 0.5);
}


// The real note and rule status are distinct call sites in ApprovalCard.tsx:559,580.
// Compare their final painted glyph line with independent greedy/pretty references.
#[inline(never)]
fn job236_approval_pretty_window() -> Box<Runtime<State>> {
    let mut s=render_state();
    s.pending_approvals[0].always_covers=Some("the named work files, local changes and their own drafts".into());
    let id=s.pending_approvals[0].approval_id.clone();
    s.approval_forms.entry(id).or_default().notice=Some("The saved rule was not changed. Your current approval is still here and your choice has not been sent.".into());
    let mut rt=Box::new(Runtime::with_text(s,card_only,(900.0,1000.0),Env::new(true,1.0),
        rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES)));
    rt.frame(0.0);
    rt
}

fn job236_assert_approval_note_pretty(key:&str) {
    let _families=rune::text::with_families(crate::look::FAMILIES.0,crate::look::FAMILIES.1);
    let mut rt=job236_approval_pretty_window();
    let mut reference=rune::text::TextSystem::new(crate::look::FONTS,crate::look::FAMILIES);
    for width in (380..=900).rev().step_by(4) {
        rt.set_viewport((width as f32,1000.0),1.0);
        rt.frame(0.0);
        let note=item(&rt,key);
        let text=note.text.as_deref().unwrap();
        let [x,y,w,h]=note.rect;
        let options=rune::text::RichLayoutOptions::new();
        let greedy=reference.layout_rich_with(text,&[],type_::BODY,1.0,Some(w),options);
        let pretty=reference.layout_rich_with(text,&[],type_::BODY,1.0,Some(w),options.pretty_lines());
        let g=greedy.lines().last().map(|l|l.metrics().advance-l.metrics().hanging_advance).unwrap_or_default();
        let p=pretty.lines().last().map(|l|l.metrics().advance-l.metrics().hanging_advance).unwrap_or_default();
        if p<=g+13.0 {continue}
        let last=y+h-type_::BODY.line_px();
        let (lo,hi)=rt.instances.iter().filter(|i|{
            let [left,top,wide,high]=i.rect;
            i.params[1]==rune::render::KIND_GLYPH && i.fill[3]>0.0 && left>=x-2.0 && left+wide<=x+w+2.0
                && top+high/2.0>=last && top+high/2.0<y+h
        }).fold((f32::INFINITY,f32::NEG_INFINITY),|(lo,hi),i|(lo.min(i.rect[0]),hi.max(i.rect[0]+i.rect[2])));
        assert!(lo.is_finite()&&hi.is_finite(),"missing last-line glyphs for {key}");
        let ink=hi-lo;
        assert!((ink-p).abs()<(ink-g).abs(),"{key} at {width}: actual ink {ink}, pretty {p}, greedy {g}");
        eprintln!("{key} at {width}: actual box {:?}, ink {ink}, pretty {p}, greedy {g}",note.rect);
        return;
    }
    panic!("no width distinguishes the painted {key} orphan");
}

#[test]
fn job236_approval_scope_note_paints_pretty_lines() { job236_assert_approval_note_pretty("approval-note"); }
#[test]
fn job236_approval_rule_status_paints_pretty_lines() { job236_assert_approval_note_pretty("approval-notice"); }
