//! The buddies in plain text, for whoever likes theirs that way: one drawing each, thirteen characters by six, and what
//! each pose changes in it. They move by `moves`, as the pictures do.
use super::moves::Pose;

pub const COLUMNS: usize = 13;
pub const LINES: usize = 6;

/// Each buddy's drawing: `1` and `2` are its eyes, `3` its mouth. The first and last columns are clear from the second
/// line to the fifth, where its arms go.
const DRAWINGS: [(&str, [&str; LINES]); 10] = [
    ("furry", ["   .-----.   ", "  / .---. \\  ", " { |1   2| } ", " { '--3--' } ", " {         } ", "  'v-v-v-v'  "]),
    ("duck", ["   .-----.   ", "  /   ,   \\  ", " [|  1 2  |] ", "  \\  <3>  /  ", "  (       )  ", "   '-m-m-'   "]),
    ("cat", ["  /\\     /\\  ", " /  '---'  \\ ", " |   1 2   | ", " | =  3  = | ", "  \\       /  ", "   'u---u'~  "]),
    ("robot", ["      o      ", "   .--+--.   ", " [|  1 2  |] ", "  |   3   |  ", "  |_[:::]_|  ", "    d   b    "]),
    ("frog", ["   _     _   ", "  (1)---(2)  ", " /         \\ ", " |  '-3-'  | ", "  \\_/| |\\_/  ", "   \"'   '\"   "]),
    ("ladybug", ["   o     o   ", "    \\.-./    ", "  .-'   '-.  ", " /   1 2   \\ ", " | o  3  o | ", "  '-.___.-'  "]),
    ("hamster", ["  .-.   .-.  ", "  (  '-'  )  ", " (   1 2   ) ", " ( *  3  * ) ", "  \\ (   ) /  ", "   'u---u'   "]),
    ("axolotl", [" \\\\ .---. // ", " -=/ 1 2 \\=- ", " //\\  3  /\\\\ ", "   /'---'\\   ", "  ( + + + )  ", "   'u---u'   "]),
    ("crab", ["(\\/) 1 2 (\\/)", "  \\ |___| /  ", "  .'     '.  ", " (    3    ) ", "  '._____.'  ", "   /\\/ \\/\\   "]),
    ("ghost", ["    .---.    ", "  .'     '.  ", "  |  1 2  |  ", "  |   3   |  ", "  |       |  ", "  '~-~-~-~'  "]),
];

/// Its left eye, its right eye and its mouth in `pose`.
fn face(pose: Pose) -> (char, char, char) {
    match pose {
        Pose::Stand => ('o', 'o', 'u'),
        Pose::Blink => ('-', '-', 'u'),
        Pose::Joy | Pose::Jump => ('^', '^', 'v'),
        Pose::Sleep => ('-', '-', '.'),
        Pose::WaveLow | Pose::WaveHigh => ('o', 'o', 'v'),
        Pose::Sad => (';', ';', '~'),
        Pose::TypeLeft | Pose::TypeRight => ('o', 'o', '-'),
        Pose::Ask => ('O', 'O', 'o'),
        Pose::Think => ('o', '-', '~'),
    }
}

/// The buddy `id` in `pose`, line by line; `None` when it has no drawing.
pub fn lines(id: &str, pose: Pose) -> Option<[String; LINES]> {
    let (_, drawing) = DRAWINGS.iter().find(|(own, _)| *own == id)?;
    let (left, right, mouth) = face(pose);
    // A duck has a beak for a mouth.
    let mouth = match (id, mouth) {
        ("duck", '.') => '-',
        ("duck", 'u' | '-' | 'o') => '=',
        (_, mouth) => mouth,
    };
    let mut grid: Vec<Vec<char>> = drawing
        .iter()
        .map(|line| line.chars().map(|c| match c { '1' => left, '2' => right, '3' => mouth, c => c }).collect())
        .collect();
    let last = COLUMNS - 1;
    match pose {
        Pose::Joy | Pose::Jump => (grid[2][0], grid[2][last]) = ('\\', '/'),
        Pose::WaveLow => grid[3][last] = '-',
        Pose::WaveHigh => grid[2][last] = '/',
        Pose::Ask => (grid[1][last], grid[2][last]) = ('!', '/'),
        Pose::Think => grid[0][last] = '?',
        // A laptop over its lower half, one hand up and one on the keys.
        Pose::TypeLeft | Pose::TypeRight => {
            let (a, b) = if pose == Pose::TypeLeft { ('"', 'm') } else { ('m', '"') };
            grid[4] = format!("  .-{a}---{b}-.  ").chars().collect();
            grid[5] = "  \\_______/  ".chars().collect();
        }
        Pose::Stand | Pose::Blink | Pose::Sleep | Pose::Sad => {}
    }
    let mut lines = grid.into_iter().map(|line| line.into_iter().collect::<String>());
    Some(std::array::from_fn(|_| lines.next().unwrap_or_default()))
}

#[cfg(test)]
#[path = "every_buddy_has_an_ascii_drawing_for_every_pose_tests.rs"]
mod every_buddy_has_an_ascii_drawing_for_every_pose_tests;
