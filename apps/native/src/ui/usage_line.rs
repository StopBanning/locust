//! Usage on Home (Electron `UsageLine.tsx`, 0.714): one line, the last 30 days' turns, tokens and money, a bar a day,
//! and Details, which opens the usage dialog. Drawn only once there is something to count, so a new person's Home is
//! unchanged. The ledgers are read off the window's thread when Home opens.

use super::*;
use locust_core::usage::{UsageRange, UsageSummary, day_label, plural, spark_bars, usage_line_facts, usage_summary};

const OPEN_TITLE: &str = "Every agent and model: limits, activity and what each used";

/// Read the last 30 days, once per opening of Home.
pub(super) fn request(s: &mut State) {
    let Some(store) = s.data.clone() else { return };
    if s.usage_line_job.is_pending() {
        return;
    }
    s.usage_line_job.request(store, |store| {
        locust_core::usage_ledger::usage_turns_with_carried(&store).ok().map(|turns| usage_summary(&turns, UsageRange::Days30, chrono::Local::now()))
    });
}

pub(super) fn poll(s: &mut State) -> bool {
    let Some(summary) = s.usage_line_job.take() else { return false };
    // It could not be read this time: what was there stays.
    if summary.is_none() { return false; }
    s.usage_line = summary;
    true
}

/// UsageLine.tsx:45–55: the full line and folded chip mount the same Spark.
/// shell.css:23888–23915 sets the geometry and today's ink for both.
fn spark(summary: &UsageSummary, l: &crate::look::controls::Look) -> El {
    let tall = 14.0_f32;
    let mut spark = row().gap(1.0).h(tall).items_end().key("usage-line-spark").a11y_hidden();
    for bar in spark_bars(&summary.days, &summary.today) {
        let h = if bar.turns == 0 { 2.0 } else { ((bar.height * 100.0).round() as f32 * 0.01 * tall).max(2.0) };
        let colour = if bar.today { l.c("text-secondary") } else if bar.turns == 0 { l.c("border-strong") } else { l.c("text-faint") };
        let title = format!("{}: {}", day_label(&bar.date), plural(bar.turns, "turn"));
        spark = spark.child(el().w(3.0).h(h).radius(crate::look::shape::USAGE_LINE_LINE_SPARK).fill(colour)
            .key(format!("usage-line-day-{}", bar.date)).label(title.clone()).help(title));
    }
    spark
}

/// UsageChip is the same summary action, in the folded accounts header.
/// FirstLaunch.tsx:690, UsageLine.tsx:82–89, shell.css:23928–23963.
pub(super) fn chip(s: &State, l: &crate::look::controls::Look) -> Option<El> {
    if !s.home.usage_chip.get() { return None; }
    let summary = s.usage_line.as_ref().filter(|u| u.turns > 0)?;
    let title = format!("{} in the last 30 days. {OPEN_TITLE}", usage_line_facts(summary));
    let hover = rune::Curve::tween(crate::look::motion::CONTROL_HOVER_SECONDS, rune::Easing::EASE);
    let open = |s: &mut State, _: &mut Tx| crate::usage_panel::open(s);
    Some(row().key("usage-chip").role("button").label("Usage")
        .help(title.clone()).description(title).focusable(true)
        .cursor(rune::Cursor::Pointer)
        .focus_ring(1.5, 0.0, l.c("focus-edge"))
        .radius(l.t.px("radius-control")).shrink_weight(0.0)
        .gap(8.0).px(6.0).py(1.0).center_y()
        .hover(l.c("hover-surface")).hover_group_focus().hover_motion(hover, hover)
        .child(spark(summary, l))
        .child(text("Usage").key("usage-chip-word").font(type_::BODY)
            .color(l.c("text-secondary")).group_color(l.c("text-primary")))
        .on_press_tx(open)
        .on_key(crate::sidebar::enter_on_conversation_button(open)))
}

pub(super) fn line(s: &State, l: &crate::look::controls::Look) -> Option<El> {
    if s.home.usage_chip.get() { return None; }
    let summary: &UsageSummary = s.usage_line.as_ref().filter(|u| u.turns > 0)?;
    let facts = usage_line_facts(summary);
    let spark = spark(summary, l);
    Some(
        row()
            .w_full()
            .gap(9.0)
            .center_y()
            .key("usage-line")
            .child(text("Usage").key("usage-line-label").font(type_::HOME_SECTION_HEAD.lh(type_::HOME_SECTION_HEAD.size * type_::LEADING)).color(l.c("text-secondary")))
            .child(text("last 30 days").key("usage-line-note").font(type_::HOME_ACCOUNTS_NOTE).color(l.c("text-muted")))
            .child(rune::spacer())
            .child(
                row()
                    .gap(10.0)
                    .center_y()
                    .key("usage-line-open")
                    .role("button")
                    .label(format!("{facts} Details"))
                    .description(OPEN_TITLE)
                    .help(format!("{facts} in the last 30 days. {OPEN_TITLE}"))
                    .focusable(true)
                    .child(text(facts).font(l.ty.body).color(l.c("text-secondary")))
                    .child(spark)
                    .child(text("Details").font(l.ty.body).color(l.c("text-primary")))
                    .child(crate::look::controls::glyph(l, &crate::look::icons::CHEVRON_RIGHT, 12.0, Some(l.c("text-muted"))))
                    .on_press(crate::usage_panel::open),
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Local, TimeZone};
    use locust_core::usage::UsageTurn;
    use rune::{Env, Runtime, accesskit::{Action, Role}};

    fn drawn(dark: bool) -> Runtime<State> {
        let now = Local.with_ymd_and_hms(2026, 10, 9, 18, 0, 0).single().unwrap();
        let turn = UsageTurn {
            conversation: "usage-fixture".into(), at: now.to_rfc3339(), runtime: "claude".into(),
            model: "claude-opus-4-6".into(), input_tokens: Some(5_000), output_tokens: Some(500),
            cache_read_tokens: None, cache_write_tokens: None, usd: None, premium_requests: None, plan: false,
        };
        let mut state = State::default();
        state.usage_line = Some(usage_summary(&[turn], UsageRange::Days30, now));
        let mut rt = Runtime::new(state, |s, cx| col().w_full().children(line(s, &crate::look::controls::Look::new(cx.system_dark()))),
            (1215., 800.), Env::new(dark, 1.));
        rt.frame(0.);
        rt
    }

    #[test]
    fn a_read_that_fails_leaves_the_last_usage_line() {
        let mut rt = drawn(true);
        let held = rt.state.usage_line.clone();
        rt.state.usage_line_job.request((), |()| None);
        let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while rt.state.usage_line_job.is_pending() {
            assert!(std::time::Instant::now() < until);
            std::thread::yield_now();
        }
        assert!(!poll(&mut rt.state));
        assert!(held.is_some() && rt.state.usage_line.is_some());
    }

    // UsageLine.tsx:45–68, shell.css:6467–6492,23888–23915,26060.
    #[test]
    fn job233_f_the_full_usage_line_uses_home_heading_and_shared_spark() {
        for dark in [true,false] {
            let rt=drawn(dark);let els=rt.elements();let l=crate::look::controls::Look::new(dark);
            let get=|key:&str|els.iter().find(|e|e.key.as_deref()==Some(key)).unwrap();
            let label=get("usage-line-label");let note=get("usage-line-note");
            let heading=label.text_style.unwrap();let note_style=note.text_style.unwrap();
            assert_eq!((heading.size,heading.weight,heading.family),(13.0,600.0,type_::BODY.family));
            assert_eq!(label.text_color,Some(l.c("text-secondary")));
            assert_eq!((note_style.size,note_style.family),(11.0,type_::HOME_ACCOUNTS_NOTE.family));
            assert!((note.target[0]-label.target[0]-label.target[2]-9.0).abs()<0.1);
            let first=get("usage-line-day-2026-09-10");let second=get("usage-line-day-2026-09-11");let today=get("usage-line-day-2026-10-09");
            assert_eq!(&first.target[2..],&[3.0,2.0]);assert!((second.target[0]-first.target[0]-4.0).abs()<0.1);
            assert_eq!(first.fill,l.c("border-strong"));assert_eq!(today.fill,l.c("text-secondary"));
        }
    }

    // case: UsageLine.tsx:60,69–76: the facts and Details name the button; the explanation is its title.
    #[test]
    fn usage_details_names_the_facts_and_opens_from_its_focusable_button() {
        for dark in [true, false] {
            let mut rt = drawn(dark);
            let tree = rt.accessibility_tree();
            let button = tree.nodes.iter().find_map(|(_, n)| (n.author_id() == Some("usage-line-open")).then_some(n)).unwrap();
            assert_eq!(button.role(), Role::Button);
            assert_eq!(button.label(), Some("1 turn · 5.5k tokens Details"));
            assert_eq!(button.description(), Some("Every agent and model: limits, activity and what each used"));
            // UsageLine.tsx:85: the pointer title retains the period and the facts.
            assert_eq!(rt.elements().into_iter().find(|e| e.key.as_deref() == Some("usage-line-open")).unwrap().help.as_deref(),
                Some("1 turn · 5.5k tokens in the last 30 days. Every agent and model: limits, activity and what each used"));
            assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some("usage-line-open") && e.focusable));
            assert!(!rt.state.usage_panel.open);
            assert!(rt.accessibility_action("usage-line-open", Action::Click, None));
            rt.frame(0.);
            assert!(rt.state.usage_panel.open, "Details opens the usage dialog");
            assert_eq!(rt.state.usage_panel.range, UsageRange::Days30);
        }
    }

    // case: UsageLine.tsx:45–55: decorative daily bars stay out of accessibility but have per-day pointer titles.
    #[test]
    fn usage_spark_keeps_daily_titles_without_thirty_accessibility_nodes() {
        for dark in [true, false] {
            let mut rt = drawn(dark);
            let items = rt.elements();
            let bars: Vec<_> = items.iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("usage-line-day-"))).collect();
            assert_eq!(bars.len(), 30);
            for (bar, expected) in [
                (bars[0], ("usage-line-day-2026-09-10", "Sep 10: 0 turns")),
                (bars[28], ("usage-line-day-2026-10-08", "Oct 8: 0 turns")),
                (bars[29], ("usage-line-day-2026-10-09", "Oct 9: 1 turn")),
            ] {
                assert_eq!((bar.key.as_deref(), bar.help.as_deref()), (Some(expected.0), Some(expected.1)));
            }
            let tree = rt.accessibility_tree();
            assert!(tree.nodes.iter().all(|(_, n)| {
                !n.author_id().is_some_and(|k| k == "usage-line-spark" || k.starts_with("usage-line-day-"))
                    && !n.label().is_some_and(|l| l.starts_with("Oct 9:"))
            }));
            let [x, y, w, h] = bars[29].rect;
            rt.pointer_move(x + w / 2., y + h / 2.);
            rt.frame(0.);
            rt.frame(1.);
            assert_eq!(rt.help_tooltip().map(|(title, _)| title), Some("Oct 9: 1 turn"));
        }
    }

    // UsageLine.tsx:82–89, FirstLaunch.tsx:690, shell.css:23888–23963.
    // One real Home, its measured window breakpoint, its drawn accounts
    // row, and the actual mouse and keyboard roads into the same dialog.
    #[inline(never)]
    fn mounted_short_home(dark: bool) {
        use locust_core::agents::{Auth, Found, Probe};
        let now = Local.with_ymd_and_hms(2026, 10, 9, 18, 0, 0).single().unwrap();
        let turn = UsageTurn {
            conversation: "usage-fixture".into(), at: now.to_rfc3339(), runtime: "claude".into(),
            model: "claude-opus-4-6".into(), input_tokens: Some(5_000), output_tokens: Some(500),
            cache_read_tokens: None, cache_write_tokens: None, usd: None, premium_requests: None, plan: false,
        };
        let mut earlier = turn.clone();
        earlier.at = (now - chrono::Duration::days(2)).to_rfc3339();
        earlier.conversation = "usage-fixture-earlier".into();
        earlier.input_tokens = None;
        earlier.output_tokens = None;
        let summary = usage_summary(&[earlier, turn.clone(), turn], UsageRange::Days30, now);
        let mut s = State::default();
        s.demo = true;
        s.browser.initialized = true;
        s.appearance = Some(dark);
        s.settings_panel.agents = Some(vec![Found {
            id: "opencode".into(), display_name: "OpenCode".into(), installed: true,
            version: Some("2.1.0".into()), auth: Auth::NotApplicable, ready: true, status: Probe::Ready,
            unsupported_note: None, through_cli: false, checking: false,
        }]);
        crate::pages::show(&mut s, crate::pages::Page::Home);
        let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
        let mut fonts = rune::text::TextSystem::new(crate::look::BASE_FONTS, crate::look::FAMILIES);
        fonts.set_font_smoothing(type_::SMOOTHING);
        let mut rt = Box::new(Runtime::with_text(s, crate::view, (1120.0, 720.0), Env::new(dark, 1.0), fonts));
        rt.on_key = Some(crate::on_key);
        rt.set_tab_visits_controls(true);
        rt.window_focus(true);
        let land = |rt: &mut Runtime<State>| {
            for _ in 0..6 { rt.settle_all(); rt.frame(0.016); }
        };
        let item = |rt: &Runtime<State>, key: &str| rt.elements().into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key));
        let visible = |rt: &Runtime<State>, key: &str| item(rt, key)
            .unwrap_or_else(|| panic!("Home has no drawn {key}"));
        let close_to = |a: f32, b: f32| assert!((a - b).abs() < 0.21, "{a} != {b}");
        let absent = |rt: &Runtime<State>| {
            assert!(item(rt, "usage-chip").is_none());
            assert!(item(rt, "usage-line").is_none());
        };
        let click = |rt: &mut Runtime<State>, key: &str| {
            let (x,y)=rt.find(key).unwrap();
            rt.pointer_down(x,y);rt.pointer_up(x,y);land(rt);
        };
        land(&mut rt);absent(&rt);
        rt.update(|s,_|s.usage_line=Some(usage_summary(&[],UsageRange::Days30,now)));
        land(&mut rt);absent(&rt);
        rt.update(|s,_|s.usage_line=Some(summary));
        land(&mut rt);
        let l=crate::look::controls::Look::new(dark);
        let chip=visible(&rt,"usage-chip");
        let head=visible(&rt,"home-agents-folded");
        let mark=visible(&rt,"home-agents-mark-opencode");
        let show=visible(&rt,"home-agents-show-all");
        let spark=visible(&rt,"usage-line-spark");
        let word=visible(&rt,"usage-chip-word");
        assert!(item(&rt,"usage-line").is_none(),"no full usage line below 741px");
        assert!(chip.path.starts_with(&(head.path.clone()+"/")),"chip belongs to the real folded accounts row");
        assert!(mark.rect[0]+mark.rect[2] <= chip.rect[0]+0.21 && chip.rect[0]+chip.rect[2]<=show.rect[0]+0.21,
            "mark, chip, Show all are in Electron's order");
        assert_eq!((chip.role, chip.label.as_deref()),("button",Some("Usage")));
        assert!(chip.focusable && chip.visible[2]>0.0 && chip.visible[3]>0.0);
        assert_eq!(chip.help.as_deref(),Some("3 turns · 11k tokens in the last 30 days. Every agent and model: limits, activity and what each used"));
        assert_eq!(chip.fill.a,0.0);
        close_to(chip.radius,l.t.px("radius-control"));
        close_to(spark.rect[2],119.0);close_to(spark.rect[3],14.0);
        close_to(spark.rect[0]-chip.rect[0],6.0);
        close_to(word.rect[0]-(spark.rect[0]+spark.rect[2]),8.0);
        close_to(chip.rect[0]+chip.rect[2]-word.rect[0]-word.rect[2],6.0);
        close_to(chip.rect[3]-word.rect[3],2.0);
        close_to(word.text_style.unwrap().size,13.0);
        assert_eq!(word.text_color,Some(l.c("text-secondary")));
        assert_eq!(word.text.as_deref(),Some("Usage"));
        let days: Vec<_>=rt.elements().into_iter().filter(|e|!e.exiting&&e.key.as_deref().is_some_and(|k|k.starts_with("usage-line-day-"))).collect();
        assert_eq!(days.len(),30);
        for day in &days { close_to(day.rect[2],3.0);close_to(day.radius,1.0); }
        for pair in days.windows(2) { close_to(pair[1].rect[0]-pair[0].rect[0]-pair[0].rect[2],1.0); }
        for (key,height,color) in [("usage-line-day-2026-10-07",7.0,"text-faint"),
            ("usage-line-day-2026-10-08",2.0,"border-strong"),("usage-line-day-2026-10-09",14.0,"text-secondary")] {
            let bar=visible(&rt,key);close_to(bar.rect[3],height);assert_eq!(bar.fill,l.c(color));
        }
        let tree=rt.accessibility_tree();
        let button=tree.nodes.iter().find_map(|(_,n)|(n.author_id()==Some("usage-chip")).then_some(n)).unwrap();
        assert_eq!(button.role(),Role::Button);
        assert_eq!(button.label(),Some("Usage"));
        assert_eq!(button.description(),chip.help.as_deref());
        assert!(tree.nodes.iter().all(|(_,n)|!n.author_id().is_some_and(|k|k.starts_with("usage-line-day-"))));
        // Rune's ElementInfo.fill/text_color are the underlying colours,
        // not its separate hover overlay or inherited group ink. Measure
        // the actual painted fill and the actual glyph instances instead.
        let painted_chip = |rt: &Runtime<State>, expected_fill: Color, expected_ink: Color| {
            let wanted = expected_fill.premul(1.0);
            let painted = rt.painted_fill("usage-chip").expect("chip's drawn fill").premul(1.0);
            assert!(painted.iter().zip(wanted).all(|(a,b)|(a-b).abs()<0.002),
                "chip's painted wash: {painted:?} != {wanted:?}");
            let r = visible(rt,"usage-chip-word").rect;
            let glyphs = rt.instances.iter().filter(|i| i.params[1] == rune::render::KIND_GLYPH
                && i.rect[0]>=r[0]-0.5 && i.rect[0]<r[0]+r[2]
                && i.rect[1]>=r[1]-1.0 && i.rect[1]<r[1]+r[3]).collect::<Vec<_>>();
            assert_eq!(glyphs.len(),"Usage".len(),"all five real letters are drawn");
            assert!(glyphs.iter().all(|g| [expected_ink.premul(1.0),expected_ink.premul_srgb(1.0)].iter()
                .any(|c|c.iter().zip(g.fill).all(|(a,b)|(a-b).abs()<0.002))),
                "chip's actual glyph ink is not {expected_ink:?}");
        };
        painted_chip(&rt,Color::TRANSPARENT,l.c("text-secondary"));
        let (x,y)=rt.find("usage-chip-word").unwrap();
        rt.pointer_move(x,y);
        for _ in 0..16 { rt.frame(0.02); }
        assert!(visible(&rt,"usage-chip").hover>0.999,"the real chip is hovered");
        painted_chip(&rt,l.c("hover-surface"),l.c("text-primary"));
        click(&mut rt,"usage-chip");
        assert!(item(&rt,"usage-dialog").is_some(),"the real chip press opens Usage");
        click(&mut rt,"usage-close-head");
        rt.pointer_leave();land(&mut rt);
        // A returned pointer focus is not keyboard focus-visible; actually
        // move with Tab even if closing the dialog restored its opener.
        rt.key(rune::Key::Tab.into());land(&mut rt);
        for _ in 0..80 {
            if visible(&rt,"usage-chip").focused {break;}
            rt.key(rune::Key::Tab.into());land(&mut rt);
        }
        assert!(visible(&rt,"usage-chip").focused,"Tab reaches Usage");
        for _ in 0..16 { rt.frame(0.02); }
        painted_chip(&rt,l.c("hover-surface"),l.c("text-primary"));
        rt.key(rune::Key::Enter.into());land(&mut rt);
        assert!(item(&rt,"usage-dialog").is_some(),"the actual keyboard button opens Usage");
        click(&mut rt,"usage-close-head");rt.pointer_leave();
        rt.set_viewport((1120.0,740.0),1.0);land(&mut rt);
        assert!(item(&rt,"usage-chip").is_some()&&item(&rt,"usage-line").is_none(),"740px is inclusive");
        rt.set_viewport((1120.0,741.0),1.0);land(&mut rt);
        assert!(item(&rt,"usage-chip").is_none()&&item(&rt,"usage-line").is_some(),"741px uses the full line");
        assert!(item(&rt,"usage-line-open").is_some());
        rt.set_viewport((1120.0,860.0),1.0);land(&mut rt);
        assert!(item(&rt,"usage-chip").is_none()&&item(&rt,"usage-line").is_some(),"the 860px cover cutoff isn't the chip cutoff");
        rt.set_viewport((1120.0,720.0),1.0);land(&mut rt);
        assert!(item(&rt,"usage-chip").is_some());
        click(&mut rt,"home-agents-show-all");absent(&rt);
        rt.set_viewport((1120.0,900.0),1.0);land(&mut rt);
        assert!(item(&rt,"usage-chip").is_none()&&item(&rt,"usage-line").is_some(),"the expanded list has the full line again when tall");
    }

    #[test]
    fn job228_home_usage_chip_folds_at_740_and_opens_from_mouse_and_keys() {
        mounted_short_home(true);
        mounted_short_home(false);
    }

}
