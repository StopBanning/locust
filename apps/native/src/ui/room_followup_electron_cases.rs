use super::*;

fn member(id: &str, name: &str) -> MentionMember {
    MentionMember { teammate_id: id.into(), name: name.into() }
}
fn members() -> [MentionMember; 3] {
    [member("tm_wren", "Wren"), member("tm_pip", "Pip"), member("tm_pippa", "Pippa")]
}
fn fixture_post(id: &str, runs: &[(&str, &str)], to: &[&str]) -> RoomPost {
    RoomPost {
        post_id: id.into(), text: "A fruit each.".into(), at: "2026-09-26T05:01:00.000Z".into(),
        missions: runs.iter().map(|&(id, run)| (id.into(), run.into())).collect(),
        queued: Vec::new(), starting: Vec::new(), refused: BTreeMap::new(), to: to.iter().map(|id| (*id).into()).collect(),
    }
}
fn fixture(
    posts: Vec<RoomPost>,
    answers: &[(&str, &str, &str)],
    people: &[(&str, &str)],
    columns: bool,
) -> Runtime<State> {
    let mut s = State::default();
    s.teammates = people.iter().map(|&(id, name)| tm(id, name)).collect();
    s.rooms.answer_clock_ms = Some(1788584400000);
    s.rooms.active = RoomView::Room("room_pair".into());
    s.rooms.rooms = vec![PublicRoom {
        room_id: "room_pair".into(), name: "pair".into(),
        teammate_ids: people.iter().map(|&(id, _)| id.into()).collect(),
        created_at: "2026-09-26T05:00:00.000Z".into(), posts, tasks: Vec::new(),
    }];
    s.rooms.side_by_side = columns;
    s.rooms.transcripts = answers.iter().map(|&(id, body, phase)| (id.into(), tr(body, phase))).collect();
    crate::pages::show(&mut s, crate::pages::Page::Rooms);
    let mut rt = Runtime::new(s, |s, _| view(s, &Palette::new(true)), (1100.0, 960.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}
fn pair(second: Option<&str>, columns: bool) -> Runtime<State> {
    let mut runs = vec![("tm_wren", "m1")];
    let mut answers = vec![("m1", "apple", "completed")];
    if let Some(phase) = second {
        runs.push(("tm_pip", "m2"));
        answers.push(("m2", if phase == "running" { "" } else { "pear" }, phase));
    }
    fixture(vec![fixture_post("p", &runs, &[])], &answers, &[("tm_wren", "Wren"), ("tm_pip", "Pip")], columns)
}
fn targeted() -> Runtime<State> {
    fixture(
        vec![
            fixture_post("all", &[("tm_wren", "m1"), ("tm_pip", "m2")], &[]),
            fixture_post("wren", &[("tm_wren", "m3")], &["tm_wren"]),
        ],
        &[("m1", "apple", "completed"), ("m2", "pear", "completed"), ("m3", "More.", "completed")],
        &[("tm_wren", "Wren"), ("tm_pip", "Pip"), ("tm_booty", "Booty")], false,
    )
}
fn exists(rt: &Runtime<State>, id: &str) -> bool { rt.presented(id).is_some() }

// case: offers Build on and Merge on each
// Electron apps/desktop/src/renderer/src/room-round-two.test.tsx:67–70.
#[test]
fn both_finished_cards_offer_both_second_round_actions() {
    let rt = pair(Some("completed"), false);
    for name in ["tm_wren", "tm_pip"] {
        assert!(exists(&rt, &format!("room-answer-build-p-{name}")), "Build on belongs to {name}");
        assert!(exists(&rt, &format!("room-answer-merge-p-{name}")), "Merge belongs to {name}");
    }
}

// case: opens one under another, with the side-by-side switch off
// Electron apps/desktop/src/renderer/src/room-round-two.test.tsx:72–77.
#[test]
fn room_answers_default_to_a_stack_and_an_unchecked_switch() {
    let rt = pair(Some("completed"), false);
    let tree = rt.accessibility_tree();
    let toggle = &tree.nodes.iter().find(|(_, n)| n.author_id() == Some("room-side-by-side")).unwrap().1;
    assert_eq!(toggle.label(), Some("Answers side by side"));
    assert_eq!(toggle.toggled(), Some(rune::accesskit::Toggled::False));
    assert!(!exists(&rt, "room-post-answers-columns-p"));
    assert!(job107_item(&rt, "room-answer-p-tm_pip").rect[1] > job107_item(&rt, "room-answer-p-tm_wren").rect[1]);
}

// case: offers Build on only on the finished one, and no Merge -- there is one answer to merge
// Electron apps/desktop/src/renderer/src/room-round-two.test.tsx:82–85.
#[test]
fn a_live_second_reply_does_not_offer_build_or_merge() {
    let rt = pair(Some("running"), false);
    assert!(exists(&rt, "room-answer-p-tm_pip"));
    assert!(exists(&rt, "room-answer-build-p-tm_wren"));
    assert!(!exists(&rt, "room-answer-build-p-tm_pip"), "a live card cannot offer Build on");
    assert!(!exists(&rt, "room-answer-merge-p-tm_wren"));
    assert!(!exists(&rt, "room-answer-merge-p-tm_pip"));
}

// case: Build on asks everyone and names whose answer
// Electron apps/desktop/src/renderer/src/room-round-two.test.tsx:89–91.
#[test]
fn build_on_click_retargets_everyone_and_names_the_answer() {
    let mut rt = pair(Some("completed"), false);
    rt.update(|s, _| s.rooms.ask_to = vec!["tm_pip".into()]);
    rt.frame(0.0);
    job107_press(&mut rt, "room-answer-build-p-tm_wren");
    assert!(rt.state.rooms.ask_to.is_empty());
    assert_eq!(rt.state.rooms.draft.text, "Build on Wren’s answer above: ", "actual Build on button writes the visible draft");
}

// case: Merge asks the one teammate, and asks for agreement, difference and whose
// Electron apps/desktop/src/renderer/src/room-round-two.test.tsx:93–96.
#[test]
fn merge_click_targets_only_the_named_merger_and_says_what_to_keep() {
    let mut rt = pair(Some("completed"), false);
    job107_press(&mut rt, "room-answer-merge-p-tm_pip");
    assert_eq!(rt.state.rooms.ask_to, ["tm_pip"]);
    assert_eq!(rt.state.rooms.draft.text, "Merge the answers to my last post into one: keep what they agree on, say plainly where they differ, and name whose each part was.");
}

// case: neither sends anything
// Electron apps/desktop/src/renderer/src/room-round-two.test.tsx:98–101.
#[test]
fn second_round_buttons_only_draft_even_with_a_real_local_store() {
    for action in ["build", "merge"] {
        let (_temp, store) = crate::org::tests::temp_store();
        let mut rt = pair(Some("completed"), false);
        rt.update(|s, _| s.data = Some(store));
        rt.frame(0.0);
        job107_press(&mut rt, &format!("room-answer-{action}-p-tm_wren"));
        assert!(!rt.state.rooms.draft.text.is_empty(), "{action} wrote a draft");
        assert!(!rt.state.rooms.action_job.is_pending(), "{action} does not start a post job");
        assert!(rt.state.rooms.action_job.take().is_none(), "{action} did not send even a refused post");
        assert_eq!(rt.state.rooms.rooms[0].posts.len(), 1);
    }
}

// case: columns only when there is more than one answer
// Electron apps/desktop/src/renderer/src/room-round-two.test.tsx:103–105.
#[test]
fn the_columns_preference_only_applies_to_multiple_drawn_answers() {
    let alone = pair(None, true);
    assert!(exists(&alone, "room-answer-p-tm_wren"));
    assert!(!exists(&alone, "room-post-answers-columns-p"), "one answer cannot mount multiple columns");
    let two = pair(Some("completed"), true);
    assert!(exists(&two, "room-post-answers-columns-p"));
}

// case: is found at the caret, at the start or after a space
// Electron apps/desktop/src/renderer/src/a-room-post-can-ask-one-teammate.test.ts:15–19.
#[test]
fn mention_uses_the_caret_with_a_word_boundary() {
    for (draft, caret, start, query) in [("@", 1, 0, ""), ("@Wr", 3, 0, "Wr"), ("hi @P", 5, 3, "P")] {
        assert_eq!(mention_at(draft, caret), Some(MentionMatch { start, query: query.into() }));
        let mut rt = targeted();
        rt.update(|s, _| {
            s.rooms.draft.replace_text(draft);
            s.rooms.draft.anchor = caret;
            s.rooms.draft.focus = caret;
        });
        rt.frame(0.0);
        assert!(exists(&rt, "room-mention-popup"), "the real composer offers a mention at the caret");
    }
}

// case: is not an address, a finished word, or a word the caret is not in
// Electron apps/desktop/src/renderer/src/a-room-post-can-ask-one-teammate.test.ts:21–26.
#[test]
fn no_mention_for_mail_or_a_word_outside_the_caret() {
    for (draft, caret) in [("mail pip@example.com", 20), ("@Wren ", 6), ("@Wren and more", 14), ("plain text", 10)] {
        assert_eq!(mention_at(draft, caret), None, "{draft} is not an active @ word");
    }
}

// case: is every member not already asked whose name starts with what was typed, in the room’s order
// Electron apps/desktop/src/renderer/src/a-room-post-can-ask-one-teammate.test.ts:30–35.
#[test]
fn mention_choices_are_room_ordered_prefix_matches_without_existing_recipients() {
    let all = members();
    for (held, query, expected) in [
        (&[][..], "", &["Wren", "Pip", "Pippa"][..]), (&[][..], "pi", &["Pip", "Pippa"][..]),
        (&["tm_pip".to_owned()][..], "pi", &["Pippa"][..]), (&[][..], "x", &[][..]),
    ] {
        assert_eq!(mention_choices(&all, held, query).iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), expected);
    }
}

// case: takes the @-word out, leaving one space and none at the start
// Electron apps/desktop/src/renderer/src/a-room-post-can-ask-one-teammate.test.ts:39–44.
#[test]
fn picking_a_mention_leaves_the_surrounding_sentence_and_the_caret() {
    for (draft, start, query, text, caret) in [
        ("@Wr", 0, "Wr", "", 0), ("@Wren tell me", 0, "Wren", "tell me", 0),
        ("so @Pi what now", 3, "Pi", "so what now", 3), ("ask @Pip", 4, "Pip", "ask ", 4),
    ] {
        assert_eq!(without_mention(draft, &MentionMatch { start, query: query.into() }), (text.into(), caret));
    }
    // Mount the editable composer with the single-room fixture, not the multi-post
    // history fixture whose moving scroll viewport can cover the mention row.
    let mut rt = job107_room_window();
    rt.update(|s, _| {
        s.rooms.draft.replace_text("so @Pi what now");
        s.rooms.draft.anchor = 6;
        s.rooms.draft.focus = 6;
    });
    rt.frame(0.016);
    let option = job107_item(&rt, "room-mention-choice-tm_pip");
    assert_eq!(option.role, "option");
    job107_press(&mut rt, "room-mention-choice-tm_pip");
    assert_eq!(rt.state.rooms.ask_to, ["tm_pip"]);
    assert_eq!((rt.state.rooms.draft.text.as_str(), rt.state.rooms.draft.focus), ("so what now", 3));
}

// case: happens by itself when a whole name is typed and then a space
// Electron apps/desktop/src/renderer/src/a-room-post-can-ask-one-teammate.test.ts:46–55.
#[test]
fn whole_name_completion_runs_on_the_real_editor_and_only_on_space_once() {
    let all = members();
    let (person, selection) = mention_completed(&all, &[], "@pip ", 5).unwrap();
    assert_eq!(person.teammate_id, "tm_pip");
    assert_eq!(selection, MentionMatch { start: 0, query: "pip".into() });
    for (held, draft, caret) in [
        (&[][..], "@Pi ", 4), (&["tm_pip".to_owned()][..], "@Pip ", 5),
        (&[][..], "@Pip", 4), (&[][..], "@Pipx", 5),
    ] {
        assert!(mention_completed(&all, held, draft, caret).is_none());
    }
    let mut rt = targeted();
    job107_press(&mut rt, "room-composer");
    rt.paste("@pip ");
    rt.frame(0.016);
    assert_eq!(rt.state.rooms.ask_to, ["tm_pip"], "editor immediately picks a whole typed recipient");
    assert!(rt.state.rooms.draft.text.is_empty());
}

// case: reads as a person would write it
// Electron apps/desktop/src/renderer/src/a-room-post-can-ask-one-teammate.test.ts:59–64.
#[test]
fn names_join_in_reading_order_without_a_stray_comma() {
    for (names, expected) in [
        (&["Wren"][..], "Wren"), (&["Wren", "Pip"][..], "Wren and Pip"),
        (&["Wren", "Pip", "Pippa"][..], "Wren, Pip and Pippa"), (&[][..], ""),
    ] {
        assert_eq!(names_said(&names.iter().map(|name| (*name).into()).collect::<Vec<_>>()), expected);
    }
}

// case: draws every answer, each with a Reply beside its Open
// Electron apps/desktop/src/renderer/src/a-room-names-who-it-asked.test.tsx:68–72.
#[test]
fn each_rendered_answer_gets_its_own_reply_and_open_controls() {
    let rt = targeted();
    for (post, id, name) in [("all", "tm_wren", "Wren"), ("all", "tm_pip", "Pip"), ("wren", "tm_wren", "Wren")] {
        assert!(exists(&rt, &format!("room-answer-{post}-{id}")));
        assert_eq!(job107_item(&rt, &format!("room-answer-reply-{post}-{id}")).label.as_deref(), Some(format!("Reply to {name}").as_str()));
        assert!(exists(&rt, &format!("room-answer-open-{post}-{id}")));
    }
    assert_eq!(rt.elements().iter().filter(|e| e.key.as_ref().is_some_and(|k| k.starts_with("room-answer-reply-"))).count(), 3);
}

// case: says who the post was put to, beside its time, and only on that post
// Electron apps/desktop/src/renderer/src/a-room-names-who-it-asked.test.tsx:74–77.
#[test]
fn only_a_targeted_post_names_its_target_at_the_time() {
    let mut rt = targeted();
    // RoomScreen.tsx:1004–1015 puts recipient and time inside the person's
    // bubble, while :1023–1049 puts the run counts in the separate sticky head.
    // shell.css:4289–4293,14074–14076: mono caption, recipient secondary,
    // clock muted. These were one mixed header in the old Native fixture.
    rt.update(|_,tx|tx.scroll_to_instant("room-thread-scroll",0.0,10000.0));
    rt.settle_all();rt.frame(0.016);
    let caption = job107_item(&rt, "room-post-caption-wren");
    let all = job107_item(&rt, "room-post-caption-all");
    assert!(caption.text.as_deref().unwrap().starts_with("To Wren · "), "the recipient starts the post time line");
    assert!(!all.text.as_deref().unwrap().contains("To Wren"));
    let said=job107_item(&rt,"room-post-words-wren");
    let head=job107_item(&rt,"room-post-time-wren");
    assert!(!head.text.as_deref().unwrap().contains("To Wren"),"the separate counts never repeat addressee");
    assert!(caption.rect[1]>=said.rect[1]+said.rect[3]-0.5 && caption.rect[1]+caption.rect[3]<=head.rect[1]+0.5,
        "the caption is after the person's words and before the post's counts");
    let ink=Look::new(true);
    assert_eq!(caption.text_style.unwrap().size,11.5);
    assert_eq!(caption.text_color,Some(ink.c("text-muted")));
    let glyphs=rt.instances.iter().filter(|g|{
        let x=g.rect[0]+g.rect[2]*0.5;let y=g.rect[1]+g.rect[3]*0.5;
        g.params[1]==rune::render::KIND_GLYPH && x>=caption.rect[0]&&x<=caption.rect[0]+caption.rect[2]&&
        y>=caption.rect[1]&&y<=caption.rect[1]+caption.rect[3]
    }).collect::<Vec<_>>();
    let has_ink=|g:&rune::render::Instance,c:rune::Color|[c.premul(1.0),c.premul_srgb(1.0)].iter()
        .any(|want|g.fill.iter().zip(want).all(|(a,b)|(a-b).abs()<0.002));
    let recipient=glyphs.iter().min_by(|a,b|a.rect[0].total_cmp(&b.rect[0])).expect("painted recipient");
    let clock=glyphs.iter().max_by(|a,b|a.rect[0].total_cmp(&b.rect[0])).expect("painted clock");
    assert!(has_ink(recipient,ink.c("text-secondary"))&&has_ink(clock,ink.c("text-muted")),"address and time are separately painted in reading order");
    let named = rt.elements().iter().filter(|e| e.text.as_deref().is_some_and(|t| t.contains("To Wren"))).count();
    assert_eq!(named, 1, "on that post, once");
}

// case: does not report the others as not asked on the post put to Wren -- but still does on a post to everyone
// Electron apps/desktop/src/renderer/src/a-room-names-who-it-asked.test.tsx:79–84.
#[test]
fn intentionally_unaddressed_members_are_not_in_the_absent_report() {
    let rt = targeted();
    assert_eq!(job107_item(&rt, "room-post-absent-all").text.as_deref(), Some("Booty was not asked."));
    assert!(!exists(&rt, "room-post-absent-wren"), "an intentionally untargeted person is not a failed delivery");
}

// case: keeps the members it was not put to in the head’s strip, dim and not failed
// Electron apps/desktop/src/renderer/src/a-room-names-who-it-asked.test.tsx:86–92.
#[test]
fn three_unasked_faces_are_dimmed_not_failed_in_the_post_heads() {
    let rt = targeted();
    let answered = job107_item(&rt, "room-posthead-face-all-tm_wren");
    let mut count = 0;
    for face in rt.elements().into_iter().filter(|e| e.key.as_ref().is_some_and(|k| k.starts_with("room-posthead-face-"))) {
        let label = face.label.unwrap_or_default();
        assert!(!label.contains("failed"));
        if label.ends_with(", not asked") {
            assert!(face.opacity < answered.opacity, "{label} is dimmer than an answer");
            count += 1;
        }
    }
    assert_eq!(count, 3);
    assert_eq!(job107_item(&rt, "room-posthead-face-wren-tm_pip").label.as_deref(), Some("Pip, not asked"));
}

// case: asks everyone until someone is named
// Electron apps/desktop/src/renderer/src/a-room-names-who-it-asked.test.tsx:94–97.
#[test]
fn room_composer_starts_addressed_to_everyone_without_a_recipient_chip() {
    let rt = targeted();
    assert_eq!(job107_item(&rt, "room-composer").label.as_deref(), Some("Post to pair"));
    let tree = rt.accessibility_tree();
    let composer = &tree.nodes.iter().find(|(_, n)| n.author_id() == Some("room-composer")).unwrap().1;
    assert_eq!(composer.placeholder(), Some("Post to pair…"));
    assert!(!exists(&rt, "room-ask-to"));
}

fn room_125_create_window(picked: usize) -> Runtime<State> {
    let mut s = State::default();
    s.teammates = (0..MAX_ROOM_TEAMMATES + 3)
        .map(|i| tm(&format!("tm_{i}"), &format!("Member {i}")))
        .collect();
    s.rooms.create_name.replace_text("Standup");
    for i in 0..picked {
        s.rooms.create_picks.push(format!("tm_{i}"));
    }
    s.rooms.active = RoomView::List;
    crate::pages::show(&mut s, crate::pages::Page::Rooms);
    let mut rt = Runtime::new(s, |s, _| view(s, &Palette::new(true)), (1100.0, 960.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

// case: is a state a person can actually get into
// Electron apps/desktop/src/renderer/src/room-too-big-to-make.test.tsx:73–82.
#[test]
fn oversize_room_can_be_reached_through_the_visible_roster_picker() {
    let mut rt = room_125_create_window(MAX_ROOM_TEAMMATES);
    assert_eq!(rt.state.rooms.create_picks.len(), MAX_ROOM_TEAMMATES);
    job107_press(&mut rt, &format!("room-create-pick-tm_{MAX_ROOM_TEAMMATES}"));
    assert_eq!(rt.state.rooms.create_picks.len(), MAX_ROOM_TEAMMATES + 1);
    assert_eq!(job107_item(&rt, "room-full-note").text.as_deref(),
        Some("A room holds 8 teammates. Untick 1 to make this one."));
}

// case: says what is wrong and what to do about it
// Electron apps/desktop/src/renderer/src/room-too-big-to-make.test.tsx:84–89.
#[test]
fn oversize_room_names_the_exact_number_to_untick_in_the_form() {
    for (extra, words) in [
        (1, "A room holds 8 teammates. Untick 1 to make this one."),
        (3, "A room holds 8 teammates. Untick 3 to make this one."),
    ] {
        let rt = room_125_create_window(MAX_ROOM_TEAMMATES + extra);
        assert_eq!(job107_item(&rt, "room-full-note").text.as_deref(), Some(words));
    }
}

// case: stays quiet at and under the limit
// Electron apps/desktop/src/renderer/src/room-too-big-to-make.test.tsx:91–97.
#[test]
fn oversize_warning_is_absent_at_the_cap_and_below() {
    for picked in [MAX_ROOM_TEAMMATES, 1] {
        let rt = room_125_create_window(picked);
        assert!(rt.find("room-create-submit").is_some());
        assert!(rt.find("room-full-note").is_none(), "{picked} fits");
    }
    assert_eq!(room_full_note(0), None); // No cap warning; the empty form instead asks for at least one teammate.
}

// case: no longer claims a full room will not all start
// Electron apps/desktop/src/renderer/src/room-too-big-to-make.test.tsx:99–119.
#[test]
fn full_room_is_drawn_with_submit_and_without_an_over_capacity_claim() {
    assert!(MAX_ROOM_TEAMMATES <= locust_core::native::MAX_LIVE_TURNS);
    let people: Vec<_> = (0..MAX_ROOM_TEAMMATES).map(|i| (format!("tm_{i}"), format!("Member {i}"))).collect();
    let members: Vec<_> = people.iter().map(|(id, name)| (id.as_str(), name.as_str())).collect();
    let rt = fixture(vec![], &[], &members, false);
    assert!(rt.elements().iter().any(|e| e.label.as_deref() == Some("Post to pair")));
    assert!(!rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t|
        t.contains("will not start") || t.contains("will not all start"))));
}

// case: are one row that scrolls sideways
// Electron apps/desktop/src/main/room-answers-side-by-side.test.ts:19–23.
#[test]
fn column_answers_share_top_and_horizontal_wheel_moves_on_overflow() {
    let mut rt = pair(Some("completed"), true);
    rt.set_viewport((540.0, 960.0), 1.0);
    rt.frame(0.016);
    let wren = job107_item(&rt, "room-answer-p-tm_wren").rect;
    let pip = job107_item(&rt, "room-answer-p-tm_pip").rect;
    let [x, y, w, h] = job107_item(&rt, "room-post-answers-columns-p").rect;
    assert_eq!(wren[1], pip[1]);
    assert!(pip[0] > wren[0]);
    assert!(pip[0] + pip[2] > x + w);
    rt.wheel_xy(x + w / 2.0, y + h / 2.0, -95.0, 0.0);
    rt.frame(0.016);
    let moved_wren = job107_item(&rt, "room-answer-p-tm_wren").rect;
    let moved_pip = job107_item(&rt, "room-answer-p-tm_pip").rect;
    assert!(moved_wren[0] < wren[0], "the column strip, not the page, takes the wheel");
    assert_eq!(moved_pip[0] - pip[0], moved_wren[0] - wren[0]);
    assert_eq!(moved_wren[1], wren[1]);
}

// case: keep a reading width each
// Electron apps/desktop/src/main/room-answers-side-by-side.test.ts:25–29.
#[test]
fn column_answers_keep_the_electron_320_point_width_when_overflowing() {
    let mut rt = pair(Some("completed"), true);
    rt.set_viewport((540.0, 960.0), 1.0);
    rt.frame(0.016);
    for id in ["tm_wren", "tm_pip"] {
        assert_eq!(job107_item(&rt, &format!("room-answer-p-{id}")).rect[2], 320.0);
    }
}

// case: give an answer’s buttons a line of their own, together -- the first packaged drive found them broken in two around the route
// Electron apps/desktop/src/main/room-answers-side-by-side.test.ts:31–38; shell.css:4676–4694.
#[test]
fn column_answer_buttons_share_a_dedicated_trailing_line_below_the_route() {
    let rt = pair(Some("completed"), true);
    let head = job107_item(&rt, "room-answer-head-p-tm_wren");
    let group = job107_item(&rt, "room-answer-actions-p-tm_wren");
    assert!(group.rect[1] >= head.rect[1] + head.rect[3]);
    let buttons = ["reply", "build", "merge", "open"]
        .map(|name| job107_item(&rt, &format!("room-answer-{name}-p-tm_wren")));
    assert!(buttons.iter().all(|button| button.path.starts_with(&group.path)
        && button.rect[1] == buttons[0].rect[1]));
    assert!(buttons.windows(2).all(|pair| pair[0].rect[0] < pair[1].rect[0]));
    let last = &buttons[3].rect;
    assert!((last[0] + last[2] - group.rect[0] - group.rect[2]).abs() < 1.0);
}

// case: build on the one-under-another column, which is flex
// Electron apps/desktop/src/main/room-answers-side-by-side.test.ts:40–42.
#[test]
fn default_answers_remain_stacked_in_the_same_column() {
    let rt = pair(Some("completed"), false);
    assert!(rt.find("room-post-answers-p").is_some());
    let wren = job107_item(&rt, "room-answer-p-tm_wren").rect;
    let pip = job107_item(&rt, "room-answer-p-tm_pip").rect;
    assert_eq!(wren[0], pip[0]);
    assert_eq!(wren[2], pip[2]);
    assert!(pip[1] >= wren[1] + wren[3]);
}
