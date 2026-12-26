//! Disabled-send reasons — port of `sendBlockedReason` in `renderer/src/status.ts`
//! (tested by `a-disabled-send-says-why.test.ts`).

#[derive(Clone, Copy, Debug, Default)]
pub struct SendBlocked {
    pub nothing_installed: bool,
    /// The list of agents to install stands above the box: Home's own.
    pub install_list_above: bool,
    pub runtime_ready: bool,
    pub route_can_run: bool,
    pub busy: bool,
    pub empty: bool,
}

/// Why Send is grey, or `None` when it is live. Priority matches Electron, and so do the words but one: away from Home
/// there is no list above the box, so the person is sent to Settings (Electron names the list there too).
pub fn send_blocked_reason(blocked: SendBlocked) -> Option<&'static str> {
    if blocked.nothing_installed {
        return Some(if blocked.install_list_above {
            "Nothing can run yet — install an AI agent from the list above."
        } else {
            "Nothing can run yet — install an AI agent in Settings."
        });
    }
    if !blocked.runtime_ready {
        return Some(
            "The model this is set to is not ready on this machine. Pick another above, or set it up in Settings.",
        );
    }
    if !blocked.route_can_run {
        return Some(
            "This mode cannot run on the model this is set to. Pick another mode or model above.",
        );
    }
    if blocked.busy {
        return Some("Something else is starting. This goes as soon as it settles.");
    }
    if blocked.empty {
        return Some("Write a message first.");
    }
    None
}

/// Live Send title when nothing blocks it (Composer.tsx).
pub const SEND_LIVE_TITLE: &str = "Send — Shift+Enter for a new line";

#[cfg(test)]
mod tests {
    use super::*;

    fn clear() -> SendBlocked {
        SendBlocked {
            nothing_installed: false,
            install_list_above: true,
            runtime_ready: true,
            route_can_run: true,
            busy: false,
            empty: false,
        }
    }

    // apps/desktop/src/renderer/src/a-disabled-send-says-why.test.ts:25
    // case: says nothing when the button is live
    #[test]
    fn live_when_clear() {
        assert_eq!(send_blocked_reason(clear()), None);
    }

    // apps/desktop/src/renderer/src/a-disabled-send-says-why.test.ts:29
    // case: names the install when there is nothing to run on
    #[test]
    fn install_first() {
        assert!(
            send_blocked_reason(SendBlocked {
                nothing_installed: true,
                ..clear()
            })
            .unwrap()
            .contains("install an AI agent")
        );
    }

    #[test]
    fn a_box_with_no_list_above_it_points_to_settings() {
        let alone = SendBlocked { nothing_installed: true, ..clear() };
        assert_eq!(send_blocked_reason(alone), Some("Nothing can run yet — install an AI agent from the list above."));
        let alone = SendBlocked { install_list_above: false, ..alone };
        assert_eq!(send_blocked_reason(alone), Some("Nothing can run yet — install an AI agent in Settings."));
        // Installed but signed out is its own sentence, which already points there.
        assert_eq!(send_blocked_reason(SendBlocked { nothing_installed: false, runtime_ready: false, ..alone }),
            Some("The model this is set to is not ready on this machine. Pick another above, or set it up in Settings."));
    }

    // apps/desktop/src/renderer/src/a-disabled-send-says-why.test.ts:33
    // case: names an empty box only when that is the real reason
    #[test]
    fn empty_only_when_real_reason() {
        assert_eq!(
            send_blocked_reason(SendBlocked {
                empty: true,
                ..clear()
            }),
            Some("Write a message first.")
        );
    }

    // apps/desktop/src/renderer/src/a-disabled-send-says-why.test.ts:37
    // case: names the install first when everything is wrong at once
    #[test]
    fn install_wins_when_everything_wrong() {
        let all = SendBlocked {
            nothing_installed: true,
            install_list_above: true,
            runtime_ready: false,
            route_can_run: false,
            busy: true,
            empty: false,
        };
        assert!(
            send_blocked_reason(all)
                .unwrap()
                .contains("install an AI agent")
        );
        assert!(
            send_blocked_reason(SendBlocked { empty: true, ..all })
                .unwrap()
                .contains("install an AI agent")
        );
    }

    // apps/desktop/src/renderer/src/a-disabled-send-says-why.test.ts:47
    // case: separates a route that is not ready from a mode that cannot run on it
    #[test]
    fn separates_ready_from_mode() {
        assert!(
            send_blocked_reason(SendBlocked {
                runtime_ready: false,
                ..clear()
            })
            .unwrap()
            .contains("not ready on this machine")
        );
        assert!(
            send_blocked_reason(SendBlocked {
                route_can_run: false,
                ..clear()
            })
            .unwrap()
            .contains("This mode cannot run")
        );
    }
}
