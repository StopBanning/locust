//! The buddy's own settings: one small JSON file in Locust's native data folder.
//! The buddy has no Electron counterpart, so nothing here is ever seeded from Electron's folder.

use super::listener::DEFAULT_PORT;
use super::spot::Spot;
use crate::store::Store;
use serde_json::{json, Map, Value};
use std::io::Read;

pub const FILE: &str = "buddy.json";
const MAX_FILE_BYTES: u64 = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Look {
    Pet,
    DotOnly,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Corner {
    BottomRight,
    BottomLeft,
    TopRight,
    TopLeft,
}

/// Quiet hours as minutes of the day. They run across midnight when `from_min` is after `to_min`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quiet {
    pub from_min: u16,
    pub to_min: u16,
}

/// How loud the buddy plays its voice folder's lines: the gain `afplay -v` takes, 1 being the file as recorded. Levels
/// only go down from the file: afplay's volume tops out at 1, so a line is made loud enough in the file itself.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Volume {
    Quiet,
    Medium,
    Full,
}

impl Volume {
    pub fn gain(self) -> f32 {
        match self {
            Volume::Quiet => 0.3,
            Volume::Medium => 0.6,
            Volume::Full => 1.0,
        }
    }

    /// The next level the menu steps to: full, quiet, medium, round again.
    pub fn next(self) -> Volume {
        match self {
            Volume::Full => Volume::Quiet,
            Volume::Quiet => Volume::Medium,
            Volume::Medium => Volume::Full,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Volume::Quiet => "quiet",
            Volume::Medium => "medium",
            Volume::Full => "full",
        }
    }

    fn from_name(name: &str) -> Option<Volume> {
        [Volume::Quiet, Volume::Medium, Volume::Full].into_iter().find(|v| v.name() == name)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BuddySettings {
    pub look: Look,
    /// Which way the bubble and panels open; with no `spot`, also the main screen's corner the pet sits in.
    pub corner: Corner,
    /// Where the person dragged the pet, on any screen; `None` keeps it in its corner.
    pub spot: Option<Spot>,
    /// (source, id) as the pet library names a pet.
    pub pet: Option<(String, String)>,
    /// The buddy drawn in characters, whichever it is. An installed pet has no such drawing and stays a picture.
    pub ascii: bool,
    /// The computer and the helpers beside the buddy while Claude works.
    pub desk: bool,
    pub speak: bool,
    /// How loud recorded lines play (Colin, 1 Dec: "a volume slider ... It's a little low").
    pub volume: Volume,
    pub quiet: Option<Quiet>,
    pub port: u16,
}

impl Default for BuddySettings {
    fn default() -> Self {
        BuddySettings { look: Look::Pet, corner: Corner::BottomRight, spot: None, pet: None, ascii: false, desk: true, speak: false, volume: Volume::Full, quiet: None, port: DEFAULT_PORT }
    }
}

/// Ten at night to eight in the morning: what the settings offer when the person turns quiet hours on.
pub const QUIET_DEFAULT: Quiet = Quiet { from_min: 22 * 60, to_min: 8 * 60 };

const MINUTES_IN_A_DAY: u16 = 24 * 60;

impl Look {
    fn name(self) -> &'static str {
        match self {
            Look::Pet => "pet",
            Look::DotOnly => "dot",
        }
    }
    fn from_name(name: &str) -> Option<Look> {
        match name {
            "pet" => Some(Look::Pet),
            "dot" => Some(Look::DotOnly),
            _ => None,
        }
    }
}

impl Corner {
    fn name(self) -> &'static str {
        match self {
            Corner::BottomRight => "bottom-right",
            Corner::BottomLeft => "bottom-left",
            Corner::TopRight => "top-right",
            Corner::TopLeft => "top-left",
        }
    }
    fn from_name(name: &str) -> Option<Corner> {
        match name {
            "bottom-right" => Some(Corner::BottomRight),
            "bottom-left" => Some(Corner::BottomLeft),
            "top-right" => Some(Corner::TopRight),
            "top-left" => Some(Corner::TopLeft),
            _ => None,
        }
    }
}

/// Reads the settings. A missing or unreadable file gives the defaults; so does each field that is missing or the
/// wrong kind of value, while the other fields keep what was saved.
pub fn load(store: &Store) -> BuddySettings {
    read_file(store).map(|value| from_json(&value)).unwrap_or_default()
}

fn read_file(store: &Store) -> Option<Value> {
    let file = std::fs::File::open(store.root().join(FILE)).ok()?;
    let mut text = String::new();
    file.take(MAX_FILE_BYTES + 1).read_to_string(&mut text).ok()?;
    if text.len() as u64 > MAX_FILE_BYTES {
        return None;
    }
    serde_json::from_str(&text).ok()
}

fn from_json(value: &Value) -> BuddySettings {
    let default = BuddySettings::default();
    let field = |name: &str| value.get(name);
    BuddySettings {
        look: field("look").and_then(Value::as_str).and_then(Look::from_name).unwrap_or(default.look),
        corner: field("corner").and_then(Value::as_str).and_then(Corner::from_name).unwrap_or(default.corner),
        spot: field("spot").and_then(spot_from_json),
        pet: field("pet").and_then(pet_from_json),
        ascii: field("ascii").and_then(Value::as_bool).unwrap_or(default.ascii),
        desk: field("desk").and_then(Value::as_bool).unwrap_or(default.desk),
        speak: field("speak").and_then(Value::as_bool).unwrap_or(default.speak),
        volume: field("volume").and_then(Value::as_str).and_then(Volume::from_name).unwrap_or(default.volume),
        quiet: field("quiet").and_then(quiet_from_json),
        port: field("port").and_then(Value::as_u64).filter(|port| (1..=u64::from(u16::MAX)).contains(port)).map_or(default.port, |port| port as u16),
    }
}

fn pet_from_json(value: &Value) -> Option<(String, String)> {
    let source = value.get("source")?.as_str()?;
    let id = value.get("id")?.as_str()?;
    Some((source.to_string(), id.to_string()))
}

fn spot_from_json(value: &Value) -> Option<Spot> {
    let point = |name: &str| value.get(name)?.as_f64().map(|v| v as f32).filter(|v| v.is_finite());
    Some(Spot { x: point("x")?, y: point("y")? })
}

fn quiet_from_json(value: &Value) -> Option<Quiet> {
    let minute = |name: &str| value.get(name)?.as_u64().filter(|m| *m < u64::from(MINUTES_IN_A_DAY)).map(|m| m as u16);
    Some(Quiet { from_min: minute("from")?, to_min: minute("to")? })
}

pub fn save(store: &Store, settings: &BuddySettings) -> Result<(), String> {
    let mut object = Map::new();
    object.insert("look".into(), json!(settings.look.name()));
    object.insert("corner".into(), json!(settings.corner.name()));
    object.insert("spot".into(), settings.spot.map_or(Value::Null, |spot| json!({ "x": spot.x, "y": spot.y })));
    object.insert("pet".into(), settings.pet.as_ref().map_or(Value::Null, |(source, id)| json!({ "source": source, "id": id })));
    object.insert("ascii".into(), json!(settings.ascii));
    object.insert("desk".into(), json!(settings.desk));
    object.insert("speak".into(), json!(settings.speak));
    object.insert("volume".into(), json!(settings.volume.name()));
    object.insert("quiet".into(), settings.quiet.map_or(Value::Null, |q| json!({ "from": q.from_min, "to": q.to_min })));
    object.insert("port".into(), json!(settings.port));
    store.save_json(FILE, &Value::Object(object))
}

/// Whether `minute_of_day` (0..1440) falls inside the quiet hours. No quiet hours, or the same minute for both ends,
/// is never quiet. The start is inside and the end is outside: 22:00-08:00 is quiet at 22:00 and not at 08:00.
pub fn quiet_now(quiet: Option<Quiet>, minute_of_day: u16) -> bool {
    let Some(Quiet { from_min, to_min }) = quiet else { return false };
    match from_min.cmp(&to_min) {
        std::cmp::Ordering::Equal => false,
        std::cmp::Ordering::Less => (from_min..to_min).contains(&minute_of_day),
        std::cmp::Ordering::Greater => minute_of_day >= from_min || minute_of_day < to_min,
    }
}

#[cfg(test)]
#[path = "the_buddy_is_quiet_unless_asked_tests.rs"]
mod the_buddy_is_quiet_unless_asked_tests;
