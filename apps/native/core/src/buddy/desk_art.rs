//! What is drawn on the computer's screen, one small picture per thing Claude can be doing: flat rectangles on a grid of
//! [`WIDTH`] by [`HEIGHT`] pixels, and the same in characters for the ASCII look. Pure: a screen and how long it has been
//! up give the picture, so a screen that is not moving is drawn once.
use super::desk::Screen;

pub const WIDTH: i32 = 30;
pub const HEIGHT: i32 = 20;
/// One step of a moving screen.
pub const STEP_MS: u64 = 180;

pub type Ink = [u8; 3];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Px {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub ink: Ink,
}

const NIGHT: Ink = [34, 32, 52];
const PAPER: Ink = [255, 246, 228];
const GREY: Ink = [118, 116, 146];
const RULE: Ink = [196, 184, 168];
const SKY: Ink = [118, 196, 255];
const MINT: Ink = [104, 226, 176];
const GOLD: Ink = [255, 205, 92];
const PINK: Ink = [255, 138, 158];
const LILAC: Ink = [190, 164, 255];
const LEAF: Ink = [38, 152, 98];
const BERRY: Ink = [204, 58, 78];
const AMBER: Ink = [255, 182, 56];
const PEACH: Ink = [255, 206, 112];
const DARK: Ink = [70, 38, 30];

/// The little light under the screen.
pub fn light(screen: Screen) -> Ink {
    match screen {
        Screen::Asking => AMBER,
        Screen::Stuck => BERRY,
        _ => MINT,
    }
}

/// Colours that tell the helpers' bars apart.
const BARS: [Ink; 5] = [SKY, GOLD, MINT, PINK, LILAC];

struct Page(Vec<Px>);

impl Page {
    fn new(ink: Ink) -> Page {
        Page(vec![Px { x: 0, y: 0, w: WIDTH, h: HEIGHT, ink }])
    }

    /// A rectangle, cut to the screen.
    fn put(&mut self, x: i32, y: i32, w: i32, h: i32, ink: Ink) {
        let (left, top) = (x.max(0), y.max(0));
        let (right, bottom) = ((x + w).min(WIDTH), (y + h).min(HEIGHT));
        if right > left && bottom > top {
            self.0.push(Px { x: left, y: top, w: right - left, h: bottom - top, ink });
        }
    }

    /// A small drawing, each `#` a square of `size`.
    fn stamp(&mut self, x: i32, y: i32, size: i32, rows: &[&str], ink: Ink) {
        for (down, row) in rows.iter().enumerate() {
            for (across, _) in row.char_indices().filter(|(_, c)| *c == '#') {
                self.put(x + across as i32 * size, y + down as i32 * size, size, size, ink);
            }
        }
    }
}

/// A made-up but steady number from 0 to `n - 1`.
fn pick(seed: i32, n: i32) -> i32 {
    (seed.wrapping_mul(37).wrapping_add(11) ^ (seed >> 2)).rem_euclid(n)
}

/// The picture `t` ms after the screen came up, with `helpers` at work.
pub fn picture(screen: Screen, t: u64, helpers: usize) -> Vec<Px> {
    let step = (t / STEP_MS) as i32 & 0xffff;
    match screen {
        Screen::Thinking => thinking(step),
        Screen::Command => command(step),
        Screen::Edit => edit(step),
        Screen::Read => read(step),
        Screen::Web => web(step),
        Screen::Tool => tool(step),
        Screen::Team => team(step, helpers),
        Screen::Packing => packing(step),
        Screen::Asking => {
            let mut page = Page::new(if step / 3 % 2 == 0 { AMBER } else { PEACH });
            page.stamp(10, 3, 2, &[" ### ", "#   #", "    #", "  ## ", "  #  ", "     ", "  #  "], DARK);
            page
        }
        Screen::Stuck => {
            let mut page = Page::new(BERRY);
            page.stamp(10, 5, 2, &["#   #", " # # ", "  #  ", " # # ", "#   #"], PAPER);
            page
        }
        Screen::Done => {
            let mut page = Page::new(LEAF);
            // The tick is drawn from its short end.
            let tick = [(8, 9), (10, 11), (12, 13), (14, 11), (16, 9), (18, 7), (20, 5)];
            for (x, y) in tick.into_iter().take(step as usize * 2 + 1) {
                page.put(x, y, 3, 3, PAPER);
            }
            page
        }
    }
    .0
}

/// Three dots, one up at a time.
fn thinking(step: i32) -> Page {
    let mut page = Page::new(NIGHT);
    let up = step / 2 % 4;
    for dot in 0..3 {
        let lifted = dot == up;
        page.put(6 + dot * 7, if lifted { 6 } else { 9 }, 4, 4, if lifted { SKY } else { GREY });
    }
    page
}

/// A command types itself, answers, and scrolls up.
fn command(step: i32) -> Page {
    let mut page = Page::new(NIGHT);
    let (round, at) = (step / 14, step % 14);
    let line = |page: &mut Page, y: i32, n: i32| {
        // Each command and the two lines it answers with.
        match n.rem_euclid(3) {
            0 => {
                page.stamp(1, y, 1, &["# ", " #", "# "], MINT);
                page.put(5, y, 6 + pick(n, 5), 2, PAPER);
                page.put(18, y, 3 + pick(n + 5, 6), 2, PAPER);
            }
            1 => page.put(1, y, 12 + pick(n, 14), 2, GREY),
            _ => {
                page.put(1, y, 4, 2, GOLD);
                page.put(6, y, 8 + pick(n, 12), 2, GREY);
            }
        }
    };
    let answers = (at - 9).clamp(0, 2);
    for row in 0..3 - answers {
        line(&mut page, 2 + row * 4, round * 3 + row + answers);
    }
    let typing = 2 + (3 - answers) * 4;
    page.stamp(1, typing, 1, &["# ", " #", "# "], MINT);
    let typed = at.min(8) * 2;
    page.put(5, typing, typed, 2, PAPER);
    if at < 9 {
        page.put(6 + typed, typing - 1, 2, 4, MINT);
    }
    for row in 0..answers {
        line(&mut page, typing + 4 + row * 4, round * 3 + 4 + row);
    }
    page
}

/// A line goes out red, and its green one is typed in.
fn edit(step: i32) -> Page {
    let mut page = Page::new(NIGHT);
    let (round, at) = (step / 16, step % 16);
    let (row, new) = (1 + pick(round, 3), 10 + pick(round + 3, 9));
    for n in 0..5 {
        let (y, indent) = (1 + n * 4, [0, 3, 6, 3, 0][n as usize]);
        page.put(1, y, 1, 2, GREY);
        if n != row {
            page.put(4 + indent, y, 5, 2, [LILAC, SKY, GOLD, SKY, LILAC][n as usize]);
            page.put(10 + indent, y, 6 + pick(n + 2, 7), 2, GREY);
            continue;
        }
        if at < 5 {
            page.put(0, y - 1, WIDTH, 4, [96, 38, 58]);
            page.put(4 + indent, y, 14, 2, PINK);
        } else {
            let typed = ((at - 4) * 2).min(new);
            page.put(0, y - 1, WIDTH, 4, [28, 78, 66]);
            page.put(4 + indent, y, typed, 2, MINT);
            page.put(5 + indent + typed, y - 1, 1, 4, PAPER);
        }
    }
    page
}

/// A page, with a marker going down its lines.
fn read(step: i32) -> Page {
    let mut page = Page::new(PAPER);
    let at = step / 3 % 5;
    for n in 0..5 {
        let y = 1 + n * 4;
        if n == at {
            page.put(1, y - 1, WIDTH - 2, 4, GOLD);
        }
        page.put(3, y, [24, 20, 23, 17, 21][n as usize], 2, if n == at { DARK } else { RULE });
    }
    page
}

/// A page loads under its address bar: a picture, then its words.
fn web(step: i32) -> Page {
    let mut page = Page::new(PAPER);
    let at = step % 22;
    page.put(0, 0, WIDTH, 5, LILAC);
    page.put(1, 1, 3, 3, PINK);
    page.put(6, 1, 22, 3, PAPER);
    if at < 10 {
        page.put(0, 5, (at + 1) * 3, 1, BERRY);
    }
    if at >= 3 {
        page.put(2, 7, 11, 11, SKY);
        page.put(9, 8, 3, 3, GOLD);
        page.put(2, 14, 11, 4, LEAF);
        page.put(4, 12, 5, 2, LEAF);
    }
    for (n, w) in [12, 9, 11].into_iter().enumerate() {
        if at >= 5 + n as i32 * 2 {
            page.put(16, 8 + n as i32 * 4, w, 2, RULE);
        }
    }
    page
}

/// Eight lights go round.
fn tool(step: i32) -> Page {
    let mut page = Page::new(NIGHT);
    let ring = [(0, 0), (1, 0), (2, 0), (2, 1), (2, 2), (1, 2), (0, 2), (0, 1)];
    for (n, (x, y)) in ring.into_iter().enumerate() {
        let behind = (step - n as i32).rem_euclid(8);
        page.put(7 + x * 6, 2 + y * 6, 4, 4, match behind { 0 => GOLD, 1 => PEACH, 2 => LILAC, _ => GREY });
    }
    page
}

/// A bar for each helper, up to five, each filling at its own pace.
fn team(step: i32, helpers: usize) -> Page {
    let mut page = Page::new(NIGHT);
    let rows = helpers.clamp(1, 5) as i32;
    let top = (HEIGHT - rows * 4) / 2 + 1;
    for n in 0..rows {
        let (y, ink) = (top + n * 4, BARS[n as usize]);
        page.put(2, y, 2, 2, ink);
        page.put(6, y, 22, 2, [58, 56, 84]);
        page.put(6, y, 3 + (step / (2 + n % 2) + n * 7).rem_euclid(20), 2, ink);
    }
    page
}

/// Lines are pressed together into one, which is put away; then the next lot.
fn packing(step: i32) -> Page {
    let mut page = Page::new(NIGHT);
    let at = step % 10;
    let gap = (4 - at / 2).max(0);
    if gap > 0 {
        for n in -2..=2 {
            page.put(6, 9 + n * gap, 18, 2, BARS[(n + 2) as usize]);
        }
        page.put(4, 9 - 2 * gap - 3, 22, 1, PAPER);
        page.put(4, 9 + 2 * gap + 4, 22, 1, PAPER);
    } else {
        page.put(9, 7, 12, 7, GOLD);
        page.put(9, 9, 12, 1, DARK);
        page.put(14, 7, 2, 7, DARK);
    }
    page
}

/// How long the picture stays as it is `t` ms in; `None` for good.
pub fn holds_ms(screen: Screen, t: u64) -> Option<u64> {
    let every = |steps: u64| Some(STEP_MS * steps - t % (STEP_MS * steps));
    match screen {
        Screen::Stuck => None,
        Screen::Done => (t < STEP_MS * 3).then(|| STEP_MS - t % STEP_MS),
        Screen::Thinking => every(2),
        Screen::Asking | Screen::Read => every(3),
        _ => every(1),
    }
}

/// The ASCII computer's screen: three lines of [`COLUMNS`] characters.
pub const COLUMNS: usize = 11;

pub fn lines(screen: Screen, t: u64, helpers: usize) -> [String; 3] {
    let step = (t / STEP_MS) as usize & 0xffff;
    // `words` typed up to `n` characters.
    let typed = |words: &str, n: usize| words.chars().take(n).collect::<String>();
    let made: [String; 3] = match screen {
        Screen::Thinking => [String::new(), format!("   {}", [". . .", "o . .", ". o .", ". . o"][step / 2 % 4]), String::new()],
        Screen::Command => {
            let at = step % 14;
            ["$ ls -a".into(), " ok".into(), format!("$ {}{}", typed("run test", at), if at < 9 { "_" } else { "" })]
        }
        Screen::Edit => {
            let at = step % 16;
            [" fn go() {".into(), if at < 5 { "-  old();".into() } else { format!("+  {}|", typed("new();", at - 4)) }, " }".into()]
        }
        Screen::Read => std::array::from_fn(|n| format!("{} {}", if n == step / 3 % 3 { '>' } else { ' ' }, ["~~~~~~~~", "~~~~~~", "~~~~~~~"][n])),
        Screen::Web => ["(o) www...".into(), format!("[{:<8}]", "#".repeat(step % 11)), " ~~~~ ~~".into()],
        Screen::Tool => [String::new(), format!("    [{}]", ['|', '/', '-', '\\'][step % 4]), String::new()],
        Screen::Team => {
            let bar = |n: usize| format!(" {} {}", ['a', 'b', 'c'][n], "=".repeat(1 + (step / (2 + n % 2) + n * 3) % 7));
            std::array::from_fn(|n| if n < helpers.max(1) { bar(n) } else { String::new() })
        }
        Screen::Packing => {
            let gap = 3 - (step % 8 / 2).min(3);
            [String::new(), format!("{:^11}", format!(">{0}={0}<", " ".repeat(gap))), String::new()]
        }
        Screen::Asking => [String::new(), if step / 3 % 2 == 0 { "   ( ? )".into() } else { "   (( ? ))".into() }, String::new()],
        Screen::Stuck => [String::new(), "    x_x".into(), String::new()],
        Screen::Done => [String::new(), "   [ok]".into(), String::new()],
    };
    made.map(|line| format!("{:<11}", typed(&line, COLUMNS)))
}

#[cfg(test)]
#[path = "every_screen_on_the_desk_says_what_it_is_tests.rs"]
mod every_screen_on_the_desk_says_what_it_is_tests;
