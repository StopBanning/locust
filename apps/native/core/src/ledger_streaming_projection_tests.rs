use super::*;
use std::io::Write;

fn reader(temp: &Temp, id: &str) -> Session {
    Session::new(temp.0.clone(), id.into())
        .with_headless_replay(Some("2026-01-01T00:03:00Z".parse().unwrap()), true)
        .with_history_projection()
}

fn append_bytes(path: &Path, bytes: &[u8]) {
    OpenOptions::new()
        .append(true)
        .open(path)
        .unwrap()
        .write_all(bytes)
        .unwrap();
}

fn check_replay(temp: &Temp, kept: &mut Session, shown: &mut Snapshot) {
    match kept.poll_update(false).unwrap() {
        SnapshotUpdate::Full(snapshot) => *shown = *snapshot,
        SnapshotUpdate::Words(words) => words.apply_to(shown),
        SnapshotUpdate::Unchanged => {}
    }
    let mut fresh = reader(temp, kept.anchor());
    let replayed = fresh.poll().unwrap();
    assert_eq!(*shown, replayed, "{}", kept.anchor());
    assert_eq!(kept.snapshot(), Some(&replayed));
    assert_eq!(*shown.person_turns(), *person_turn_indices(&shown.turn_metas));
    let warm = kept.history_projection().unwrap();
    let cold = fresh.history_projection().unwrap();
    for running in [false, true] {
        let warm_rows = warm.view(running);
        let cold_rows = cold.view(running);
        assert!(warm_rows.pieces().eq(cold_rows.pieces()));
    }
    let warm = &kept.readers.last().unwrap().transcript;
    let cold = &fresh.readers.last().unwrap().transcript;
    assert_eq!(warm.items, cold.items);
    assert!(warm.events_in_view().eq(cold.events_in_view()));
}

fn reply_piece(sequence: u64, id: &str, text: &str, final_: bool) -> Value {
    let mut record = delta(sequence, text, "append", final_);
    record["event"]["payload"]["itemId"] = json!(id);
    record
}

#[test]
fn streamed_snapshots_match_replay_after_every_piece_in_both_conversations() {
    let temp = Temp::new();
    let ids = ["alpha", "beta"];
    let mut sessions = ids.map(|id| reader(&temp, id));
    let mut shown = ids.map(|_| Snapshot::default());
    for (index, id) in ids.into_iter().enumerate() {
        let tip = format!("{id}-tip");
        write(&temp.path(id), &[
            created(id, "Earlier prompt"),
            delta(1, "Earlier settled reply", "replace", true),
            event(2, "run.completed", json!({})),
        ]);
        let mut head = created(&tip, "Current prompt");
        head["metadata"]["continuesFrom"] = json!({"missionId": id, "reason": "follow-up"});
        write(&temp.path(&tip), &[head]);
        check_replay(&temp, &mut sessions[index], &mut shown[index]);
    }

    let mut sequence = 0;
    let mut feed = |kind: &dyn Fn(u64) -> Value| {
        sequence += 1;
        let line = format!("{}\n", kind(sequence));
        for (index, id) in ids.into_iter().enumerate() {
            let path = temp.path(&format!("{id}-tip"));
            let (first, second) = line.as_bytes().split_at(line.len() / 2);
            for piece in [first, second] {
                append_bytes(&path, piece);
                check_replay(&temp, &mut sessions[index], &mut shown[index]);
            }
        }
    };
    feed(&|n| event(n, "tool.started", json!({"itemId":"read", "name":"Read", "command":"notes.md"})));
    feed(&|n| reply_piece(n, "one", "The first part of the answer", false));
    for _ in 0..72 {
        feed(&|n| reply_piece(n, "one", " and a few more words.", false));
    }
    feed(&|n| event(n, "tool.completed", json!({"itemId":"read", "output":"Done"})));
    feed(&|n| reply_piece(n, "one", ".", true));
    feed(&|n| event(n, "step.started", json!({"itemId":"think", "stepKind":"reasoning"})));
    feed(&|n| event(n, "step.completed", json!({"itemId":"think", "stepKind":"reasoning", "message":"Considered the result"})));
    feed(&|n| reply_piece(n, "two", "Now consider the next part", false));
    for _ in 0..72 {
        feed(&|n| reply_piece(n, "two", " with another couple of words.", false));
    }
    feed(&|n| reply_piece(n, "two", " Bear", false));
    feed(&|n| reply_piece(n, "two", "er exampletoken.", false));
    for words in ["<locust-next>\nCheck again :: Review the result.\n</locust-next>", "Back to the reply."] {
        feed(&|n| {
            let mut record = reply_piece(n, "two", words, false);
            record["event"]["payload"]["operation"] = json!("replace");
            record
        });
    }

    let failed = event(sequence + 1, "run.failed", json!({"message":"The synthetic run failed"}));
    append_bytes(&temp.path("alpha-tip"), format!("{failed}\n").as_bytes());
    check_replay(&temp, &mut sessions[0], &mut shown[0]);
    assert!(shown[0].failed);

    let stop = event(sequence + 1, "run.cancelled", json!({}));
    append_bytes(&temp.path("beta-tip"), format!("{stop}\n").as_bytes());
    append_bytes(&temp.path("beta-tip"), b"{\"schemaVersion\":27,\"reco");
    check_replay(&temp, &mut sessions[1], &mut shown[1]);
    assert_eq!(shown[1].run_end, Some(RunEnd::Cancelled));
    assert!(!sessions[1].readers.last().unwrap().tail.lines.pending.is_empty());

    let replacement = temp.0.join("shorter");
    let mut head = created("beta-tip", "Replacement prompt");
    head["metadata"]["continuesFrom"] = json!({"missionId": "beta", "reason": "follow-up"});
    write(&replacement, &[head, delta(1, "New shorter answer", "replace", false)]);
    fs::rename(replacement, temp.path("beta-tip")).unwrap();
    check_replay(&temp, &mut sessions[1], &mut shown[1]);
    let next = delta(2, " with fresh words", "append", false);
    append_bytes(&temp.path("beta-tip"), format!("{next}\n").as_bytes());
    check_replay(&temp, &mut sessions[1], &mut shown[1]);
    check_replay(&temp, &mut sessions[0], &mut shown[0]);
    assert!(shown[1].running);
    assert!(shown[0].failed);
}

#[test]
fn appending_words_and_rechecking_the_snapshot_do_no_work_on_old_rows() {
    let measure = |prior_tools, reply_bytes| {
        let temp = Temp::new();
        let mut rows = vec![created("work", "Synthetic prompt")];
        for n in 1..=prior_tools {
            rows.push(event(n, "tool.completed", json!({"itemId": format!("call-{n}"), "name":"Read"})));
        }
        rows.push(delta(prior_tools + 1, &"x".repeat(reply_bytes), "append", false));
        let path = temp.path("work");
        write(&path, &rows);
        let mut session = reader(&temp, "work");
        assert!(matches!(session.poll_update(false).unwrap(), SnapshotUpdate::Full(_)));
        let history = session.history_projection().unwrap();
        let builds = session.builds;
        PROJECTION_EVENT_VISITS.set(0);
        SNAPSHOT_ITEM_COPIES.set(0);
        REPLY_SCRUB_BYTES.set(0);
        FRAGMENT_VISITS.set(0);
        for n in 2..=9 {
            let piece = delta(prior_tools + n, " more words.", "append", false);
            append_bytes(&path, format!("{piece}\n").as_bytes());
        }
        assert!(matches!(session.poll_update(false).unwrap(), SnapshotUpdate::Words(_)));
        assert!(matches!(session.poll_update(false).unwrap(), SnapshotUpdate::Unchanged));
        assert_eq!(session.builds, builds);
        assert!(std::sync::Arc::ptr_eq(&history, &session.history_projection().unwrap()));
        (FRAGMENT_VISITS.get(), PROJECTION_EVENT_VISITS.get(), REPLY_SCRUB_BYTES.get(), SNAPSHOT_ITEM_COPIES.get())
    };
    assert_eq!(measure(8, 100), (8, 0, 0, 0));
    assert_eq!(measure(500, 60_000), (8, 0, 0, 0));
}

#[test]
fn person_turn_lookup_reuses_the_index_and_skips_check_fixes() {
    let temp = Temp::new();
    let mut expected = Vec::new();
    for n in 0..64 {
        let id = format!("turn-{n}");
        let mut head = created(&id, "Synthetic prompt");
        if n > 0 {
            head["metadata"]["continuesFrom"] = json!({"missionId": format!("turn-{}", n - 1), "reason":"follow-up"});
        }
        if n % 3 == 1 {
            head["metadata"]["startedBy"] = json!({"kind":"check-fix", "command":"check", "fix":1, "of":2});
        } else {
            expected.push(n);
        }
        write(&temp.path(&id), &[head, event(1, "run.completed", json!({}))]);
    }
    PERSON_TURN_INDEX_VISITS.set(0);
    let mut session = reader(&temp, "turn-0");
    let snapshot = session.poll().unwrap();
    assert_eq!(snapshot.turn_metas.len(), 64);
    assert_eq!(PERSON_TURN_INDEX_VISITS.get(), 64);
    for _ in 0..5 {
        for (ui, at) in expected.iter().enumerate() {
            assert_eq!(snapshot.person_turns().get(ui), Some(at));
        }
        assert_eq!(snapshot.person_turns().get(expected.len()), None);
    }
    assert_eq!(PERSON_TURN_INDEX_VISITS.get(), 64);
    assert!(matches!(session.poll_update(false).unwrap(), SnapshotUpdate::Unchanged));
    assert_eq!(PERSON_TURN_INDEX_VISITS.get(), 64);
}

/// Whatever arrives, in whatever pieces, a reader that followed along shows what one opening the file now shows.
#[test]
fn any_mix_of_pieces_shows_what_a_fresh_read_shows() {
    const WORDS: &[&str] = &[
        "Words", " and more", "", " ", "\n\n- a list\n", "é漢字🦗", "<locust-next>\nGo :: On.\n</locust-next>", "<", "sk-", "sk-abcdefgh", // public-guard: allow
        "ijklmnopqrst", " Bear", "er abcdefghijkl", "pass", "word", "=hunter2hunter2", ": \"", "api", "_key", "ghp", "_abcdefghijklmnopqrstuvwx",
        "12345", "678:AA", "abcdefghijklmnopqrstuvwxyzabcdefghij", "-----BEGIN ", "PRIVATE KEY-----", "MIIabc", "-----END PRIVATE KEY-----",
        "Mabcdefghijklmnopqrstuvw", ".abcdef", ".abcdefghijklmnopqrstuvwxyz01234", "\u{0}", "eyJabcdefgh", ".eyJabcdefgh.abcdefgh",
    ];
    for seed in 1..=60u64 {
        let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut pick = move |below: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % below) as usize
        };
        let temp = Temp::new();
        let mut head = created("tip", "Current prompt");
        head["metadata"]["continuesFrom"] = json!({"missionId": "root", "reason": "follow-up"});
        write(&temp.path("root"), &[created("root", "Earlier prompt"), delta(1, "Earlier answer", "replace", true), event(2, "run.completed", json!({}))]);
        write(&temp.path("tip"), &[head]);
        let mut kept = reader(&temp, "root");
        let mut shown = Snapshot::default();
        check_replay(&temp, &mut kept, &mut shown);
        let (mut sequence, mut reply) = (0, 0);
        for step in 0..70 {
            let mut lines = String::new();
            for _ in 0..=pick(4) {
                sequence += 1;
                let mut record = match pick(24) {
                    0 => event(sequence, "tool.started", json!({"itemId": format!("t{sequence}"), "name": "Read", "command": "notes.md"})),
                    1 => event(sequence, "tool.completed", json!({"itemId": format!("t{}", sequence.saturating_sub(1)), "output": "Done"})),
                    2 => event(sequence, "step.started", json!({"itemId": format!("s{sequence}"), "stepKind": "reasoning"})),
                    3 => event(sequence, "step.completed", json!({"itemId": format!("s{sequence}"), "stepKind": "reasoning", "message": "Thought it over"})),
                    4 => event(sequence, "adapter.diagnostic", json!({"level": "warning", "message": "A remark"})),
                    5 => { reply += 1; reply_piece(sequence, &format!("r{reply}"), WORDS[pick(WORDS.len() as u64)], false) }
                    6 => reply_piece(sequence, &format!("r{reply}"), WORDS[pick(WORDS.len() as u64)], true),
                    7 => {
                        let mut record = reply_piece(sequence, &format!("r{reply}"), WORDS[pick(WORDS.len() as u64)], false);
                        record["event"]["payload"]["operation"] = json!("replace");
                        record
                    }
                    8 if reply > 0 => reply_piece(sequence, &format!("r{}", reply - 1), WORDS[pick(WORDS.len() as u64)], false),
                    _ => reply_piece(sequence, &format!("r{reply}"), WORDS[pick(WORDS.len() as u64)], false),
                };
                record["event"]["occurredAt"] = json!(format!("2026-01-01T00:0{}:{:02}Z", sequence / 60 % 3, sequence % 60));
                lines.push_str(&format!("{record}\n"));
            }
            append_bytes(&temp.path("tip"), lines.as_bytes());
            let before = shown.clone();
            match kept.poll_update(false).unwrap() {
                SnapshotUpdate::Full(snapshot) => shown = *snapshot,
                SnapshotUpdate::Words(words) => {
                    assert!(words.fits(&shown.items));
                    words.apply_to(&mut shown);
                }
                SnapshotUpdate::Unchanged => {}
            }
            let fresh = reader(&temp, "root").poll().unwrap();
            assert_eq!(shown, fresh, "seed {seed}, step {step}, after {lines}\nbefore {:?}", before.items.last());
            assert_eq!(kept.snapshot(), Some(&fresh), "seed {seed}, step {step}");
        }
    }
}

#[test]
fn a_reply_longer_than_is_shown_stops_where_a_fresh_read_stops() {
    let temp = Temp::new();
    write(&temp.path("long"), &[created("long", "Prompt"), reply_piece(1, "r", &"x".repeat(MAX_ASSISTANT - 6), false)]);
    let mut kept = reader(&temp, "long");
    let mut shown = Snapshot::default();
    check_replay(&temp, &mut kept, &mut shown);
    for (n, words) in ["abc", " \u{1f997}\u{1f997}", " and on", " and on"].into_iter().enumerate() {
        append_bytes(&temp.path("long"), format!("{}\n", reply_piece(n as u64 + 2, "r", words, false)).as_bytes());
        check_replay(&temp, &mut kept, &mut shown);
    }
    let Some(Item::Assistant { text, .. }) = shown.items.last() else { panic!("no reply") };
    assert!(text.encode_utf16().count() <= MAX_ASSISTANT);
}

/// A new minute changes what the start's label says, also when only words arrived, or nothing did.
#[test]
fn a_new_minute_is_a_whole_new_picture() {
    let temp = Temp::new();
    write(&temp.path("work"), &[created("work", "Prompt"), reply_piece(1, "r", "Words", false)]);
    let mut kept = reader(&temp, "work");
    kept.poll_update(false).unwrap();
    let mut sequence = 1;
    for (minute, words) in [(4, true), (5, false), (6, true)] {
        let now = Some(format!("2026-01-01T00:0{minute}:00Z").parse().unwrap());
        kept.replay_now = now;
        if words {
            sequence += 1;
            append_bytes(&temp.path("work"), format!("{}\n", reply_piece(sequence, "r", " more", false)).as_bytes());
        }
        let SnapshotUpdate::Full(shown) = kept.poll_update(false).unwrap() else { panic!("minute {minute} kept the old picture") };
        let mut fresh = reader(&temp, "work");
        fresh.replay_now = now;
        assert_eq!(*shown, fresh.poll().unwrap(), "minute {minute}");
        assert!(matches!(kept.poll_update(false).unwrap(), SnapshotUpdate::Unchanged));
    }
}

/// The follow-ups an agent offers in its reply are not words of it: nothing on screen may count them as such.
#[test]
fn offered_follow_ups_are_not_arriving_words() {
    let temp = Temp::new();
    write(&temp.path("work"), &[created("work", "Prompt"), reply_piece(1, "r", "Words", false)]);
    let mut kept = reader(&temp, "work");
    let mut shown = Snapshot::default();
    check_replay(&temp, &mut kept, &mut shown);
    append_bytes(&temp.path("work"), format!("{}\n", reply_piece(2, "r", " and more", false)).as_bytes());
    assert!(matches!(kept.poll_update(false).unwrap(), SnapshotUpdate::Words(words) if matches!(words.edit, ReplyEdit::Append(_))));
    append_bytes(&temp.path("work"), format!("{}\n", reply_piece(3, "r", "<locust-next>\nGo :: On.\n</locust-next>", false)).as_bytes());
    assert!(matches!(kept.poll_update(false).unwrap(), SnapshotUpdate::Words(words) if matches!(words.edit, ReplyEdit::Replace { .. })));
}

/// An earlier turn can still get a note while the newest one is answering, and another agent can take a turn over.
#[test]
fn a_late_note_and_a_handoff_show_beside_arriving_words() {
    let temp = Temp::new();
    write(&temp.path("m1"), &[created("m1", "First ask"), delta(1, "First answer", "replace", true), event(2, "run.completed", json!({}))]);
    let mut second = created("m2", "Second ask");
    second["metadata"]["continuesFrom"] = json!({"missionId": "m1", "reason": "follow-up"});
    write(&temp.path("m2"), &[second, reply_piece(1, "r", "Words", false)]);
    let mut kept = reader(&temp, "m1");
    let mut shown = Snapshot::default();
    check_replay(&temp, &mut kept, &mut shown);
    let note = event(3, "adapter.diagnostic", json!({"level": "warning", "message": "A late remark"}));
    append_bytes(&temp.path("m1"), format!("{note}\n").as_bytes());
    append_bytes(&temp.path("m2"), format!("{}\n", reply_piece(2, "r", " more", false)).as_bytes());
    check_replay(&temp, &mut kept, &mut shown);

    // The next agent starts once the turn before it has ended.
    append_bytes(&temp.path("m2"), format!("{}\n", event(3, "run.completed", json!({}))).as_bytes());
    check_replay(&temp, &mut kept, &mut shown);
    let mut handed = created("m3", "Briefing");
    handed["metadata"]["continuesFrom"] = json!({"missionId": "m2", "reason": "route-switch"});
    write(&temp.path("m3"), &[handed, reply_piece(1, "s", "From the next agent", false)]);
    check_replay(&temp, &mut kept, &mut shown);
    for n in 2..5 {
        append_bytes(&temp.path("m3"), format!("{}\n", reply_piece(n, "s", " and on", false)).as_bytes());
        check_replay(&temp, &mut kept, &mut shown);
        append_bytes(&temp.path("m3"), format!("{}\n", event(n + 10, "tool.started", json!({"itemId": format!("t{n}"), "name": "Read"}))).as_bytes());
        check_replay(&temp, &mut kept, &mut shown);
    }
    assert_eq!(shown.turn_metas.len(), 2);
}
