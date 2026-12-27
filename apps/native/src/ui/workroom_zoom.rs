//! Workroom page zoom: Electron's View roles (mac-menu.ts:32) advance by
//! half a Chromium zoom level, not by one Reply text size choice. This owner
//! touches only the Rune viewport, never the OS frame or a page's own zoom.
use super::*;

const STEP: f64 = 0.5;

/// Hold the factor beside the persisted level, updating them only together.
/// A normal window and every settled zoom perform only a factor comparison
/// per poll: logarithms/powers belong to a real change, never paint.
pub(super) struct Scale {
    level: f64,
    factor: f32,
}
impl Default for Scale {
    fn default() -> Self { Self { level: 0.0, factor: 1.0 } }
}
impl Scale {
    pub(super) fn level(&self) -> f64 { self.level }
    pub(super) fn set(&mut self, level: f64) {
        if self.level == level { return; }
        self.level = level;
        self.factor = if level == 0.0 { 1.0 } else { workspace_settings::view_zoom_factor(level) };
    }
}


fn change(s: &mut State, tx: &mut Tx, step: Option<f64>) {
    let level = workspace_settings::clamp_view_zoom(
        step.map_or(0.0, |delta| s.settings_panel.view_zoom.level() + delta));
    crate::settings_panel::change_view_zoom(s, level);
    sync(s, tx);
}

pub(super) fn sync(s: &State, tx: &mut Tx) {
    let factor = s.settings_panel.view_zoom.factor;
    if tx.view_zoom() != factor { tx.set_view_zoom(factor); }
}

pub(super) fn reset(s: &mut State, tx: &mut Tx) { change(s, tx, None); }
pub(super) fn larger(s: &mut State, tx: &mut Tx) { change(s, tx, Some(STEP)); }
pub(super) fn smaller(s: &mut State, tx: &mut Tx) { change(s, tx, Some(-STEP)); }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action { Reset, Larger, Smaller }

fn action(event: &KeyEvent, physical: Option<rune::PhysicalKeyCode>, mac: bool) -> Option<Action> {
    let mods = event.mods;
    // Command on a Mac, Control elsewhere. Neither AltGr nor an unrelated
    // Ctrl+Command/Super chord belongs to View. The plus key may need Shift.
    if !mods.cmd || mods.alt || (if mac { mods.ctrl } else { mods.logo }) { return None; }
    use rune::PhysicalKeyCode as Code;
    match physical {
        Some(Code::NumpadAdd) => return Some(Action::Larger),
        Some(Code::NumpadSubtract) if !mods.shift => return Some(Action::Smaller),
        Some(Code::Numpad0) if !mods.shift => return Some(Action::Reset),
        _ => {}
    }
    match event.key {
        Key::Command('=' | '+') => Some(Action::Larger),
        Key::Command('-') if !mods.shift => Some(Action::Smaller),
        Key::Command('0') if !mods.shift => Some(Action::Reset),
        _ => None,
    }
}

pub(super) fn key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    match action(event, tx.physical_key(), cfg!(target_os="macos")) {
        Some(Action::Reset) => reset(s, tx),
        Some(Action::Larger) => larger(s, tx),
        Some(Action::Smaller) => smaller(s, tx),
        None => return false,
    }
    true
}

#[cfg(test)]
#[path = "workroom_zoom_tests.rs"]
mod tests;
