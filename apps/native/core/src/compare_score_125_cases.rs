use super::*;

// apps/desktop/src/shared/a-judge-scores-each-answer.test.ts:11
// case: are the person's, one a line, a list's bullet or number taken off, eight at most
#[test]
fn score_points_use_the_persons_clean_bounded_lines() {
    assert_eq!(
        criteria_lines(Some("- Exactly four lines\n2. About a swarm at dusk\n\n* Rhymes")),
        vec!["Exactly four lines", "About a swarm at dusk", "Rhymes"]
    );
    let many = (1..=12).map(|i| format!("Point {i}")).collect::<Vec<_>>().join("\n");
    assert_eq!(criteria_lines(Some(&many)).len(), 8, "compare-score.ts:14");
    assert!(criteria_lines(None).is_empty());
    assert!(criteria_lines(Some("  \n ")).is_empty());
}

// apps/desktop/src/shared/a-judge-scores-each-answer.test.ts:18
// case: are asked for after the judge's view: the person's numbered, or three of its own to set first
#[test]
fn judge_request_puts_numbered_or_authored_points_last() {
    let given = scorecard_request(&["Exactly four lines".into(), "Rhymes".into()], &["A", "B"]);
    assert!(given.contains("1. Exactly four lines\n2. Rhymes"));
    assert!(given.contains("SCORE A 1: met. <why, in at most twelve words>"));
    assert!(given.contains("SCORE B 1: not met. <why, in at most twelve words>"));

    let own = scorecard_request(&[], &["A", "B", "C"]);
    assert!(own.contains(&format!("First set {JUDGE_POINTS} points")));
    assert!(own.contains("POINT 1: <a point, in at most ten words>\nPOINT 2: <a point, in at most ten words>\nPOINT 3: <a point, in at most ten words>"));
    assert!(given.starts_with("Last, after your view, a scorecard."));
}

// apps/desktop/src/shared/a-judge-scores-each-answer.test.ts:44
// case: is read loosely -- bold, bullets, "Answer A", "point 2", a dash -- and kept strictly
#[test]
fn judge_scorecard_keeps_only_real_slots_and_the_first_verdict() {
    let said = [
        "Answer A keeps to four lines and rhymes throughout. Answer B rhymes only half the time.",
        "I would keep Answer A.",
        "",
        "**Scorecard**",
        "- **SCORE A 1: met.** Four lines exactly.",
        "- SCORE Answer A, point 2 - met - every pair rhymes",
        "SCORE B 1: met. Four lines.",
        "SCORE B 2: not met. Lines 1 and 3 do not rhyme.",
        "SCORE B 2: met. A second verdict on the same cell is not read.",
        "SCORE C 1: met. There is no column C.",
        "SCORE A 3: met. There is no point 3.",
    ]
    .join("\n");
    let card = parse_scorecard(
        &said,
        &["a", "b"],
        &["Exactly four lines".into(), "Each pair rhymes".into()],
    )
    .unwrap();
    assert!(!card.by_judge);
    assert_eq!(card.points, vec!["Exactly four lines", "Each pair rhymes"]);
    assert_eq!(
        card.verdicts["a"],
        vec![
            Some(ScoreVerdict { met: true, why: "Four lines exactly.".into(), votes: None }),
            Some(ScoreVerdict { met: true, why: "every pair rhymes".into(), votes: None }),
        ]
    );
    assert_eq!(
        card.verdicts["b"],
        vec![
            Some(ScoreVerdict { met: true, why: "Four lines.".into(), votes: None }),
            Some(ScoreVerdict { met: false, why: "Lines 1 and 3 do not rhyme.".into(), votes: None }),
        ]
    );
    assert!(!card.verdicts.contains_key("c"));
}

// apps/desktop/src/shared/a-judge-scores-each-answer.test.ts:53
// case: takes the judge's own points, in order from one, when the person wrote none
#[test]
fn judge_supplied_points_follow_numeric_order_with_unknown_cells() {
    let own_text = "POINT 1: Four lines\nPOINT 3: Out of order\nPOINT 2: About a swarm\nSCORE A 1: met. Yes.\nSCORE A 2: not met. A field, not a swarm.";
    let own_card = parse_scorecard(own_text, &["a", "b"], &[]).unwrap();
    assert!(own_card.by_judge);
    assert_eq!(own_card.points, vec!["Four lines", "About a swarm"]);
    assert_eq!(own_card.verdicts["b"], vec![None, None]);
    assert_eq!(own_card.verdicts["a"].iter().map(|v| v.as_ref().map(|v| (v.met, v.why.as_str()))).collect::<Vec<_>>(), [Some((true, "Yes.")), Some((false, "A field, not a swarm."))]);
}

// apps/desktop/src/shared/a-judge-scores-each-answer.test.ts:63
// case: is nothing when the judge gave none to read: its view still stands on its own
#[test]
fn judge_view_with_no_complete_card_is_not_given_a_scorecard() {
    assert!(parse_scorecard("I would keep Answer A.", &["a", "b"], &["Four lines".into()]).is_none());
    assert!(parse_scorecard("SCORE A 1: met. Yes.", &["a", "b"], &[]).is_none());
}

// apps/desktop/src/shared/a-judge-scores-each-answer.test.ts:68
// case: counts what each column met, of every point
#[test]
fn each_column_counts_all_points_even_missing_cells() {
    assert_eq!(
        score_of(
            Some(&[
                Some(ScoreVerdict { met: true, why: "".into(), votes: None }),
                Some(ScoreVerdict { met: false, why: "".into(), votes: None }),
                None
            ]),
            None
        ),
        (1, 3)
    );
    assert_eq!(score_of(None, None), (0, 0));
}

// apps/desktop/src/shared/a-judge-scores-each-answer.test.ts:75
// case: is drawn without its scorecard, which the table says -- and without a line of it still being written
#[test]
fn judge_view_does_not_draw_scorecard_or_its_partial_line() {
    assert_eq!(
        without_scorecard("Answer A is better.\n\n**Scorecard**\nSCORE A 1: met. Yes.\nPOINT 1: Four lines"),
        "Answer A is better."
    );
    assert_eq!(
        without_scorecard("Answer A is better.\n\nSCORE B 2: no"),
        "Answer A is better."
    );
    assert_eq!(
        without_scorecard("Score aside, both read well."),
        "Score aside, both read well."
    );
}
