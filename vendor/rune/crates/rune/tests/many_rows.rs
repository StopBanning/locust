//! A long list of memo rows costs in proportion to its length on each commit: keeping the reused
//! rows' places takes about four times the steps for four times the rows, not sixteen. The steps
//! are counted (`rune::memo::reuse_steps`), never timed.
use rune::{Env, Runtime, TextStyle, col, memo, row, text};

struct List { rows: usize, edited: usize, edits: u64 }

fn list(l: &List, _: &mut rune::Cx<List>) -> rune::El {
    col().w_full().children((0..l.rows).map(|i| {
        let version = if i == l.edited { l.edits } else { 0 };
        // A memo inside each row's memo, kept at its new place when the outer one is reused.
        memo(format!("row{i}"), version, || {
            row().key(format!("r{i}")).gap(4.0)
                .child(text(format!("row {i} edit {version}")).font(TextStyle::new(12.0, 400.0)))
                .child(memo(format!("badge{i}"), i, || text(format!("#{i}")).font(TextStyle::new(10.0, 400.0))))
        })
    }))
}

fn steps(f: impl FnOnce()) -> u64 {
    let before = rune::memo::reuse_steps();
    f();
    rune::memo::reuse_steps() - before
}

#[test]
fn a_commit_that_reuses_every_memo_row_but_one_grows_with_the_rows_not_their_square() {
    let edit = |rows: usize| {
        let mut rt = Runtime::new(List { rows, edited: rows / 2, edits: 0 }, list, (400.0, 20.0 * rows as f32 + 40.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let counted = steps(|| {
            for k in 1..=3 {
                // A different row each time: its badge was kept in place while other rows changed.
                rt.state.edited = rows / 2 + k as usize;
                rt.state.edits = k;
                rt.invalidate();
                rt.frame(1.0);
            }
        });
        let e = rt.elements();
        assert!(e.iter().any(|e| e.text.as_deref() == Some("row 0 edit 0")));
        assert!(e.iter().any(|e| e.text.as_deref() == Some(format!("row {} edit 3", rows / 2 + 3).as_str())), "the edited row was built again");
        assert!(e.iter().any(|e| e.text.as_deref() == Some(format!("#{}", rows - 1).as_str())));
        // The rows kept across commits draw what rows built afresh draw.
        let mut fresh = Runtime::new(List { rows, edited: rows / 2 + 3, edits: 3 }, list, (400.0, 20.0 * rows as f32 + 40.0), Env::new(true, 1.0));
        fresh.frame(0.0);
        fresh.frame(1.0);
        let drawn = |rt: &Runtime<List>| rt.instances.iter().map(|i| format!("{:?} {:?} {:?} {:?}", i.rect, i.fill, i.params, i.clip)).collect::<Vec<_>>();
        assert_eq!(drawn(&rt), drawn(&fresh), "{rows} rows");
        let boxes = |rt: &Runtime<List>| rt.elements().into_iter().map(|e| format!("{} {:?} {:?}", e.path, e.text, e.rect)).collect::<Vec<_>>();
        assert_eq!(boxes(&rt), boxes(&fresh), "{rows} rows");
        counted
    };
    let (small, big) = (edit(100), edit(400));
    eprintln!("100 rows: {small} steps, 400 rows: {big} steps");
    assert!(small > 0);
    let g = big as f64 / small as f64;
    assert!(g < 8.0, "four times the rows took {g:.1} times the steps");
}
