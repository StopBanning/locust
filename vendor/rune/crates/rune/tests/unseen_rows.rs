//! Plain rows out of sight take a short road through the paint pass. It must leave no trace: the same picture, the same
//! presses and the same places for every row, whatever moves above them. `check` runs both roads for each such row and
//! panics where they differ.
use std::sync::{Mutex, MutexGuard};

use rune::{Color, Cx, El, Env, Runtime, ScrollSpec, col, el, row, set_unseen_road, text};

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// The road is the whole process's, so the tests here take turns, and leave it as they found it.
struct Road(#[allow(dead_code)] MutexGuard<'static, ()>);
fn road(name: &str) -> Road {
    let turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    set_unseen_road(name);
    Road(turn)
}
impl Drop for Road {
    fn drop(&mut self) { set_unseen_road("on"); }
}

#[derive(Clone, Copy, Default)]
struct List {
    rows: usize,
    tall: bool,
    pale: bool,
    more: usize,
}

const INK: Color = Color { r: 0.9, g: 0.9, b: 0.9, a: 1.0 };

/// One of each kind the pass treats apart: plain text, a filled box, a hovered row, a clipped one, a scaled one and a
/// faded one, each with children, so the plain ones sit under both plain and special parents.
fn one(k: usize, s: &List) -> El {
    let words = || text(format!("row {k} says a few words")).color(INK);
    let h = if s.tall && k == 2 { 160.0 } else { 40.0 };
    let r = col().key(format!("r{k}")).w_full().h(h);
    match k % 6 {
        0 => r.child(words()),
        1 => r.fill(Color { r: 0.2, g: 0.2, b: 0.3, a: 1.0 }).child(row().child(words()).child(el().size(8.0, 8.0).fill(INK))),
        2 => r.hover(Color { r: 0.3, g: 0.3, b: 0.3, a: 1.0 }).child(row().child(words())),
        3 => r.clip_soft(0.0).child(col().child(words())),
        4 => r.scale(0.9).child(col().child(words())),
        _ => r.opacity(if s.pale { 0.0 } else { 0.8 }).child(col().child(words())),
    }
}

fn view(s: &List, _: &mut Cx<List>) -> El {
    let rows: Vec<El> = (0..s.rows + s.more).map(|k| one(k, s)).collect();
    col().size(300.0, 400.0)
        .child(col().key("scroll").size(300.0, 200.0).scroll(ScrollSpec { stick_bottom: false }).child(col().key("list").w_full().children(rows)))
        .child(text("under the list").color(INK))
}

fn list(rows: usize) -> Runtime<List> {
    let mut rt = Runtime::new(List { rows, ..List::default() }, view, (300.0, 400.0), Env::new(true, 2.0));
    rt.frame(0.0);
    rt
}

/// Everything the short road could have got wrong, after a walk that moves the rows in every way a person does.
fn walk(rt: &mut Runtime<List>) -> Vec<String> {
    let mut told = Vec::new();
    let mut look = |rt: &mut Runtime<List>, frames: usize| {
        for _ in 0..frames { rt.frame(1.0 / 60.0); }
        told.push(format!("{:?}", rt.instances));
        told.push(rt.elements().iter().map(|e| format!("{:?} {:?} {} {} {}\n", e.key, e.rect, e.opacity, e.scale, e.blur)).collect());
    };
    look(rt, 2);
    rt.wheel(100.0, 100.0, -330.0);
    look(rt, 3);
    look(rt, 60);
    rt.update(|s, _| s.tall = true);
    look(rt, 4);
    look(rt, 60);
    rt.update(|s, _| (s.pale, s.more) = (true, 5));
    look(rt, 5);
    look(rt, 60);
    rt.set_view_zoom(1.25);
    look(rt, 2);
    rt.set_view_zoom(1.0);
    rt.update(|_, tx| tx.scroll_to_instant("scroll", 0.0, 1_000.0));
    look(rt, 3);
    rt.pointer_move(60.0, 90.0);
    look(rt, 20);
    told
}

#[test]
fn the_picture_and_every_rows_place_are_the_same_on_both_roads() {
    let long = { let _road = road("off"); walk(&mut list(60)) };
    let short = { let _road = road("on"); walk(&mut list(60)) };
    assert_eq!(long.len(), short.len());
    for (k, (long, short)) in long.iter().zip(&short).enumerate() { assert!(long == short, "look {k} differs"); }
}

#[test]
fn the_two_roads_agree_row_by_row() {
    let _road = road("check");
    let mut rt = list(60);
    walk(&mut rt);
    assert!(rt.unseen_rows > 40, "only {} of the rows took the short road", rt.unseen_rows);
}

#[test]
fn most_of_a_long_list_takes_the_short_road_and_no_row_in_sight_does() {
    let _road = road("on");
    let rt = list(600);
    let hidden = rt.unseen_rows;
    let all = rt.elements().len();
    assert!(hidden * 2 > all, "{hidden} of {all} elements");
    let mut few = list(5);
    few.frame(1.0 / 60.0);
    assert_eq!(few.unseen_rows, 0, "all five rows are in sight");
}
