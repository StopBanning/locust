//! Native animation timings and frame cadences, named by role. Equal timings
//! are separate when the effects can change independently. Values are unchanged
//! from the drawing code; durations use the units stated in each name.

/// tokens.css:586 (--lc-motion-hover).
pub const ACCOUNT_CONTROL_HOVER_SECONDS: f32 = 0.14;
pub const BACKGROUND_RUNNING_DOT_BREATH_DELAY_SECONDS: f64 = 0.0;
pub const BACKGROUND_RUNNING_DOT_BREATH_SECONDS: f64 = 1.8;
/// shell.css:19851.
pub const BOOT_CARET_BLINK_SECONDS: f32 = 1.0;
pub const BOOT_CYCLE_FPS: f32 = 30.0;
/// shell.css:19450.
pub const BOOT_GLASS_FLICKER_SECONDS: f32 = 5.0;
pub const BOOT_LINE_APPEAR_SECONDS: f32 = 0.18;
/// shell.css:19489.
pub const BOOT_SCAN_SWEEP_SECONDS: f64 = 7.0;
/// shell.css:19801.
pub const BOOT_WAIT_PULSE_SECONDS: f32 = 0.9;
/// shell.css:5467; steps(3) applies between every pair of authored bounce keyframes.
pub const TEAMMATE_BOUNCE_SECONDS: f32 = 1.5;
pub const TEAMMATE_BOUNCE_STEPS: u16 = 3;
pub const TEAMMATE_BOUNCE_FPS: f32 = TEAMMATE_BOUNCE_STEPS as f32 / (0.0575 * TEAMMATE_BOUNCE_SECONDS);
pub const BOT_STAGE_FULL_FRAME_MS: u64 = 33;
pub const BOT_STAGE_HOVER_PEEK_SECONDS: f64 = 2.6;
pub const BOT_STAGE_SUBTLE_FRAME_MS: u64 = 66;
pub const CHAT_PAIR_COPY_RECEIPT_HOLD: std::time::Duration = std::time::Duration::from_millis(2_500);
/// tokens.css:586 (--lc-motion-hover).
pub const CLAUDE_CLOUD_CONTROL_HOVER_SECONDS: f32 = 0.14;
/// The CLI artifacts fold, shell.css:2947–2956 at 3f8b2e0b2.
pub const CLI_ARTIFACTS_DISCLOSURE_SECONDS: f32 = 0.12;
pub const CLOUD_TASK_BREATH_DELAY_SECONDS: f64 = 0.0;
/// shell.css:22701.
pub const CLOUD_TASK_BREATH_SECONDS: f64 = 1.8;
/// tokens.css:586 (--lc-motion-hover).
pub const CLOUD_TURN_CONTROL_HOVER_SECONDS: f32 = 0.14;
/// Big Brother M4 (2026-12-07): the command palette's height follows its list over about 120 ms while its top stays
/// put. Electron's `.lc-palette` (shell.css:13285-13294) and `.lc-palette__list` (13333-13337) set no transition, so
/// this time is Big Brother's.
pub const COMMAND_PALETTE_HEIGHT_SECONDS: f32 = 0.12;
/// tokens.css:770 (--lc-ease-out), the curve the palette already rises in on (shell.css:13293, `lcDialogIn`).
pub const COMMAND_PALETTE_HEIGHT_EASE: rune::Easing = rune::Easing::cubic(0.22, 0.8, 0.24, 1.0);
pub const COMPARE_COPY_RECEIPT_HOLD: std::time::Duration = std::time::Duration::from_millis(1_600);
pub const CONNECTOR_DISCLOSURE_SECONDS: f32 = 0.12;
/// tokens.css:586 (--lc-motion-hover).
pub const CONTROL_HOVER_SECONDS: f32 = 0.14;
pub const EFFORT_TRACK_SETTLE_SECONDS: f32 = 0.32;
pub const FACE_FRAME_INTERVAL: std::time::Duration = std::time::Duration::from_millis(33);
/// tokens.css:586 (--lc-motion-hover).
pub const FEEDBACK_CONTROL_HOVER_SECONDS: f32 = 0.14;
pub const FEEDBACK_DISCLOSURE_SECONDS: f32 = 0.12;
pub const FETCHING_PET_CYCLE_FPS: f32 = 5.0;
pub const FETCHING_PET_CYCLE_SECONDS: f32 = 2.4;
pub const HOME_COVER_BEAT_WAKE_PAD_SECONDS: f64 = 0.03;
/// shell.css:5393.
pub const HOME_COVER_BOT_FLOAT_SECONDS: f64 = 3.8;
pub const HOME_COVER_DOZE_WAKE_PAD_MS: u64 = 20;
pub const HOME_COVER_LIGHTING_FRAME_FPS: f64 = 30.0;
/// shell.css:5084.
pub const HOME_COVER_SPINNER_TURN_SECONDS: f64 = 4.0;
/// How often a slow glow or breath is drawn: it takes seconds to change, so a fast screen's full rate shows nothing more.
pub const SLOW_LOOP_FPS: f32 = 30.0;
/// shell.css:10309 (.lc-sweep).
pub const LIVE_WORD_SWEEP_SECONDS: f64 = 2.0;
/// shell.css:5683.
pub const LOCKUP_POWER_SECONDS: f64 = 2.6;
/// shell.css:5687.
pub const LOCKUP_RELIGHT_SECONDS: f64 = 2.2;
/// shell.css:5697.
pub const LOCKUP_SWEEP_DELAY_SECONDS: f64 = 0.25;
/// shell.css:5697.
pub const LOCKUP_SWEEP_SECONDS: f64 = 1.2;
/// shell.css:5692.
pub const LOCKUP_TUBE_SECONDS: f64 = 2.4;
/// Electron frameBeat.ts:41 and Orb.tsx:219.
pub const ORB_FRAME_FPS: f64 = 30.0;
pub const ORB_STILL_SAMPLE_SECONDS: f64 = 0.6;
pub const PET_FACE_MIN_FRAME_SPACING_SECONDS: f64 = 0.016;
pub const PLAN_DOT_CYCLE_FPS: f32 = 30.0;
pub const PLAN_DOT_CYCLE_SECONDS: f32 = 1.6;
/// PlusMenu.tsx:41,124–134 and shell.css:21969,22105–22120.
pub const PLUS_ANTICIPATION_SECONDS: f64 = 0.7;
pub const PLUS_ANTICIPATION_PEAK: f32 = 0.30;
pub const PLUS_ANTICIPATION_EASE: rune::Easing = rune::Easing::cubic(0.22, 1.0, 0.36, 1.0);
pub const PROMPT_RAIL_HIT_FLASH_MS: u64 = 2400;
/// tokens.css:586 (--lc-motion-hover).
pub const PULL_REQUEST_CHIP_HOVER_SECONDS: f32 = 0.14;
pub const PUPPET_FRAME_INTERVAL: std::time::Duration = std::time::Duration::from_millis(33);
pub const RAIL_FLYOUT_CLOSE_MS: u128 = 160;
/// tokens.css:586 (--lc-motion-hover).
pub const RECOVERY_CONTROL_HOVER_SECONDS: f32 = 0.14;
pub const REPLY_COPY_FAILURE_HOLD: std::time::Duration = std::time::Duration::from_millis(4_000);
pub const REPLY_COPY_SUCCESS_HOLD: std::time::Duration = std::time::Duration::from_millis(1_600);
/// tokens.css:586 (--lc-motion-hover).
pub const ROUTINE_CONTROL_HOVER_SECONDS: f32 = 0.14;
/// Electron MetalSend.tsx glowGain.
pub const SEND_METAL_FADE_FRAMES: i64 = 4;
/// metal-fx 2.0.10 capture.
pub const SEND_METAL_FRAME_FPS: f64 = 15.0;
/// shell.css:5435 (.lc-stopbeam).
pub const STOP_BEAM_TURN_SECONDS: f64 = 1.96;
/// shell.css:18814,18835.
pub const SWITCH_HOVER_SECONDS: f32 = 0.16;
/// shell.css:18835.
pub const SWITCH_KNOB_SLIDE_SECONDS: f32 = 0.18;
pub const THINKING_DOT_CYCLE_FPS: f32 = 30.0;
/// shell.css:10450 (3f8b2e0b2).
pub const THINKING_DOT_CYCLE_SECONDS: f32 = 1.2;
/// shell.css:10453–10458 (3f8b2e0b2).
pub const THINKING_FIRST_DOT_DELAY_SECONDS: f32 = 0.0;
/// shell.css:10453–10458 (3f8b2e0b2).
pub const THINKING_SECOND_DOT_DELAY_SECONDS: f32 = 0.2;
/// shell.css:10453–10458 (3f8b2e0b2).
pub const THINKING_THIRD_DOT_DELAY_SECONDS: f32 = 0.4;
// Job248 A2: keep the six-point 1.6s fade; let the existing 20Hz band
// own its pictures when visible. The capped loop still asks on its own.
pub const TITLEBAR_WORKING_DOT_CYCLE_FPS: f32 = 20.0;
/// shell.css:479.
pub const TITLEBAR_WORKING_DOT_CYCLE_SECONDS: f32 = 1.6;
/// A tooltip (`El::help`, look/tooltip.rs) fades in over this, on --lc-ease (tokens.css:588). Electron's one drawn
/// tooltip, `.lc-promptrail__tip` (shell.css:822-835), has no transition, so this is Big Brother's (6 Dec, M6).
pub const TOOLTIP_FADE_SECONDS: f32 = 0.1;
pub const TOOLTIP_OPEN_DELAY: std::time::Duration = std::time::Duration::from_millis(500);
pub const WORKING_SHIMMER_FRAME_MS: u64 = 50;
/// shell.css:20136 (.lc-conv__title.is-working).
pub const WORKING_SHIMMER_PASS_SECONDS: f64 = 2.0;
/// shell.css:21898 (.lc-spark).
pub const WORKING_SPARK_CYCLE_SECONDS: f64 = 1.44; // shell.css:21805
/// shell.css:21808–21821: twelve equal steps over one spark turn.
pub const WORKING_SPARK_SLOTS: u16 = 12;

/// Fallback only: Home still reads --lc-motion-hover (tokens.css:586).
pub const HOME_TEAM_HOVER_FALLBACK_MS: f32 = 140.0;

pub(crate) fn seconds_from_millis(ms: f32) -> f32 {
    ms / 1000.0
}

/// Electron bootView.ts:25.
pub const BOOT_SETTLE_DELAY_MS: u64 = 200;
/// Electron bootView.ts:26.
pub const BOOT_SETTLE_MS: u64 = 420;
/// Electron bootView.ts:27.
pub const BOOT_SETTLED_HOLD_MS: u64 = 350;
/// Electron bootView.ts:28.
pub const BOOT_DISSOLVE_MS: u64 = 260;

/// Electron components/PoweredLockup.tsx:54–56 (the next relight is between 7 and 10 seconds away).
pub const LOCKUP_RELIGHT_MIN_WAIT_MS: u64 = 7_000;
pub const LOCKUP_RELIGHT_WAIT_SPREAD_MS: f64 = 3_000.0;

/// tokens.css:585 (--lc-motion-press), the time Electron gives a press to let go (`.lc-primarybutton`'s `transform
/// var(--lc-motion-press) var(--lc-ease)`, shell.css:11336). The quiet controls' own rules name no release, so Big
/// Brother's ~120 ms (M1) rides on this token: the pressed wash and the pressed scale go out over it (`look::press`).
pub const PRESS_RELEASE_SECONDS: f32 = 0.12;
/// tokens.css:586 (--lc-motion-hover) on `.lc-conv`'s `transition: background … var(--lc-ease)` (shell.css:20039),
/// in and out. Its `⋯` fades on the same 140 ms (`.lc-teammate__missionmenu`, shell.css:11402).
pub const CONVERSATION_ROW_HOVER_SECONDS: f32 = 0.14;
/// tokens.css:586 (--lc-motion-hover) on `.lc-headicon`'s `transition: background …` (shell.css:15976), in and out.
pub const HEAD_ICON_HOVER_SECONDS: f32 = 0.14;
/// tokens.css:586 (--lc-motion-hover) on `.lc-segmented > .lc-button`'s `transition: background …` (shell.css:3624).
pub const SEGMENT_HOVER_SECONDS: f32 = 0.14;
/// Older versions disclosure wash, ink and chevron turn (shell.css:14203,14223).
pub const PICKER_FOLD_HOVER_SECONDS: f32 = SEGMENT_HOVER_SECONDS;
/// tokens.css:586 (--lc-motion-hover) on the same rule's `background` and `box-shadow` (shell.css:3624): Electron moves
/// the chosen segment's raised look (shell.css:3630-3635) from one segment to the next over it, so the thumb slides over
/// it (Big Brother M10 asked for ~150 ms only where Electron had none).
pub const SEGMENT_THUMB_SLIDE_SECONDS: f32 = 0.14;
/// tokens.css:586 (--lc-motion-hover) on `.lc-composer__box`'s `transition: box-shadow …` (shell.css:8714): the focus
/// glow is that box-shadow (`:focus-within`, shell.css:8723-8741), so the message box's rim fades in and out over it.
pub const COMPOSER_FOCUS_FADE_SECONDS: f32 = 0.14;
/// Big Brother M2: the under-box chips (`.lc-composer__under .lc-control--boxed`, shell.css:25234-25254, over
/// `.lc-control`, shell.css:9104-9121) name no transition, so the review's fade in, on Electron's `--lc-ease`.
pub const COMPOSER_CHIP_HOVER_IN_SECONDS: f32 = 0.08;
/// Big Brother M2: the same chips' fade out.
pub const COMPOSER_CHIP_HOVER_OUT_SECONDS: f32 = 0.15;

/// Chat menu item background transition (shell.css:13413, tokens.css:600).
pub const CHAT_MODE_ITEM_HOVER_SECONDS: f32 = 0.14;
/// shell.css:8867-8869 (`.lc-send:not(:disabled):active { transform: scale(0.94) }`).
pub const SEND_PRESS_SCALE: f32 = 0.94;
/// shell.css:706-708 (`.lc-button:active:not(:disabled) { transform: scale(0.98) }`), which a segment inherits
/// (`.lc-segmented > .lc-button`, shell.css:3614).
pub const SEGMENT_PRESS_SCALE: f32 = 0.98;

/// shell.css:478–480: the busy exchange dot repeats every 1.6 seconds.
pub const EXCHANGE_STRIP_PULSE_SECONDS: f32 = 1.6;
/// Headless review and the ordinary 60-frame presentation cadence; CSS names no lower cap.
pub const EXCHANGE_STRIP_PULSE_FPS: f32 = 60.0;
/// shell.css:12458: the Settings “How it works” markers change transform over 120ms ease.
pub const SETTINGS_MORE_DISCLOSURE_SECONDS: f32 = 0.12;
pub const CHAT_APPS_MORE_DISCLOSURE_SECONDS: f32 = SETTINGS_MORE_DISCLOSURE_SECONDS;

#[cfg(test)]
#[path = "motion_tests.rs"]
mod motion_tests;

/// StarterList's reveals, shell.css:6577,6624,25589–25591 and tokens.css:600.
pub(crate) const HOME_STARTER_HOVER_SECONDS: f32 = 0.140;

/// .lc-iconbutton:active:not(:disabled), shell.css:267–269.
pub(crate) const ICON_BUTTON_ACTIVE_SCALE: f32 = 0.94;


// Command palette entry and scrim, shell.css:10670–10690,13284; tokens.css:784.
pub(crate) const COMMAND_PALETTE_ENTRY: rune::Curve =
    rune::Curve::tween(0.200, COMMAND_PALETTE_HEIGHT_EASE);
pub(crate) const COMMAND_PALETTE_SCRIM_ENTRY: rune::Curve =
    rune::Curve::tween(0.160, COMMAND_PALETTE_HEIGHT_EASE);
pub(crate) const COMMAND_PALETTE_ENTRY_Y: f32 = 8.0;
pub(crate) const COMMAND_PALETTE_ENTRY_SCALE: f32 = 0.98;

// .lc-dialog mounts with lcDialogIn, shell.css:10678–10682,10716.
pub(crate) const DIALOG_ENTRY: rune::Curve =
    rune::Curve::tween(0.220, COMMAND_PALETTE_HEIGHT_EASE);

/// How the dim, a dialog and the palette come and go: `effect` played in on `curve`, and nothing on the way out, since a
/// CSS `animation` plays once on mounting and React takes the element away at once. With Reduce Motion they "are simply
/// there" (shell.css:10684-10691).
pub(crate) fn entry(effect: rune::Transition, curve: rune::Curve, reduced: bool) -> rune::Transition {
    if reduced {
        return rune::Transition::none();
    }
    rune::Transition::asymmetric(effect, rune::Transition::none()).springs(rune::SpringPair::NONE).entry_curve(curve)
}

/// `.lc-scrim`'s `lcScrimIn 160ms var(--lc-ease-out)` (shell.css:10670,10673-10676): the dim fades in.
pub(crate) fn dims_in(scrim: rune::El, reduced: bool) -> rune::El {
    scrim.transition(entry(rune::Transition::opacity(), COMMAND_PALETTE_SCRIM_ENTRY, reduced))
}

/// `.lc-dialog`'s `lcDialogIn 220ms var(--lc-ease-out)` (shell.css:10678-10682,10716): it fades in over the fading dim,
/// rising 8 points and growing from .98, and is still with Reduce Motion. What is in it moves with it and plays no
/// entrance of its own: the animation is the dialog's alone, where Rune would fade each new element in it by itself
/// (`El::transition`'s default), a second fade over the dialog's.
pub(crate) fn rises_in(dialog: rune::El, reduced: bool) -> rune::El {
    let from = rune::Transition::opacity()
        .combined(rune::Transition::offset(0.0, COMMAND_PALETTE_ENTRY_Y))
        .combined(rune::Transition::scale(COMMAND_PALETTE_ENTRY_SCALE));
    dialog.transition(entry(from, DIALOG_ENTRY, reduced)).instant_changes()
}

/// VoicePlay.tsx:32–37 receives an audio completion callback; the Native Playback lease
/// exposes a completion flag. Only a playing preview asks the window to observe it.
pub(crate) const VOICE_PREVIEW_COMPLETION_POLL: std::time::Duration = std::time::Duration::from_millis(50);

/// shell.css:11898–11914.
pub const TEAM_ROSTER_ACTIONS_SECONDS: f32 = 0.12;


// FirstLaunch.tsx:749,753, shell.css:7627–7635: discovery's muted dot pulses while checking.
pub const HOME_RUNTIME_CHECK_SECONDS: f32 = 1.0;
pub const HOME_RUNTIME_CHECK_FPS: f32 = 30.0;
