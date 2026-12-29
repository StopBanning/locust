use super::*;

pub(super) fn color(value: &str) -> Color {
    // Palette::new supplies only valid hex source literals.
    rune::color::hex(value).expect("valid Locust colour")
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum StatusTone {
    Muted,
    Green,
    Amber,
    Red,
}

/// The window's colours by name. `glass` says the page they are for is drawn in Liquid glass (`on_glass`).
#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub(super) dark: bool,
    pub(super) glass: bool,
    pub(super) bg: Color,
    pub(super) sidebar: Color,
    pub(super) raised: Color,
    pub(super) selected: Color,
    pub(super) your_bubble: Color,
    pub(super) field: Color,
    pub(super) hairline: Color,
    pub(super) text: Color,
    pub(super) secondary: Color,
    pub(super) muted: Color,
    pub(super) green: Color,
    pub(super) amber: Color,
    pub(super) red: Color,
    /// The words inside a reply's code marks and file names (`for_client`).
    pub(super) code: Color,
    /// A file named in a reply has its language's icon before it and opens when pressed (`for_client`).
    pub(super) names_files: bool,
}

impl Palette {
    /// The colours a reply is read in, by the client that wrote it: one layout for them all, and what each client's own
    /// app does with code. Antigravity draws code words in a soft blue and a file with its language's icon; Claude
    /// leaves both in the words' own ink, and so does every client whose app has shown nothing else.
    pub(super) fn for_client(self, runtime: &str) -> Self {
        if runtime != "antigravity" {
            return Self { code: self.text, names_files: false, ..self };
        }
        // The app's blue with a quarter of its grey in it, as muted as theirs: a full blue reads as a web link.
        let t = crate::look::tokens(self.dark);
        Self { code: t.color("blue-text").mix(t.color("text-muted"), 0.25), names_files: true, ..self }
    }

    pub(super) fn new(dark: bool) -> Self {
        let tokens = if dark {
            [
                "#121415", "#17191a", "#191c1d", "#1e2223", "#23282a", "#1a1d1e", "#f2efe9",
                "#c7c3bc", "#8b9190", "#7fc97f", "#e9b949", "#e4685d",
            ]
        } else {
            [
                "#faf9f6", "#f1f0ec", "#ffffff", "#e7e6e1", "#ebeae5", "#ffffff", "#1c1e1d",
                "#3a3e3d", "#5f6563", "#2e8540", "#b8790a", "#c9443a",
            ]
        };
        let [
            bg,
            sidebar,
            raised,
            selected,
            your_bubble,
            field,
            text,
            secondary,
            muted,
            green,
            amber,
            red,
        ] = tokens.map(color);

        Self {
            dark,
            glass: false,
            bg,
            sidebar,
            raised,
            selected,
            your_bubble,
            field,
            hairline: if dark {
                Color::WHITE.alpha(0.06)
            } else {
                text.alpha(0.08)
            },
            text,
            secondary,
            muted,
            green,
            amber,
            red,
            code: text,
            names_files: false,
        }
    }

    /// The same colours for a page drawn in Liquid glass: the window's ground is clear, and the raised, chosen, field
    /// and bubble grounds are washes over the glass (shell.css:25404,25407,25409,25410,25412 and, light,
    /// 25425,25427,25428,25430). `Look::of` reads the rest from `glass`.
    pub(super) fn on_glass(self) -> Self {
        let t = crate::look::glass_tokens(self.dark, crate::look::Glass::Page);
        Self {
            glass: true,
            bg: t.color("bg-window"),
            your_bubble: t.color("bg-bubble-user"),
            raised: t.color("bg-raised"),
            selected: t.color("bg-selected"),
            field: t.color("bg-field"),
            ..self
        }
    }

    pub(super) fn status(&self, tone: StatusTone) -> Color {
        match tone {
            StatusTone::Muted => self.muted,
            StatusTone::Green => self.green,
            StatusTone::Amber => self.amber,
            StatusTone::Red => self.red,
        }
    }
}

#[derive(Default)]
pub(super) struct Conversation {
    pub(super) conversation_id: Option<String>,
    pub(super) turns: Vec<(String, String)>,
}

// Tag each flight with its teammate ID, conversation ID, header, and tip so stale results are dropped.
pub(super) struct Flight {
    pub(super) teammate_id: String,
    pub(super) conversation_id: Option<String>,
    pub(super) header: Option<Teammate>,
    pub(super) after_tip: Option<String>,
    // Some only until start/send lands; reply failures must not restore sent text.
    pub(super) message: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct TurnPick {
    pub(super) model: String,
    pub(super) effort: Option<String>,
    /// Another agent than the teammate's own, picked for this turn: the reply runs there (a route switch, with the
    /// hand-over brief), as Electron's RoutePicker offers every installed agent.
    pub(super) runtime: Option<String>,
    /// Explicit account pick (`Some(None)` = this computer's sign-in, `Some(Some(id))` = added account).
    pub(super) account: Option<Option<String>>,
}

pub(super) struct OwnTurn {
    pub(super) conversation: String,
    pub(super) tip: Option<String>,
    pub(super) before: Option<String>,
}

/// Derived lookups are invalidated whenever the underlying history changes.
#[derive(Default)]
pub(super) struct LedgerSummaries {
    rows: HashMap<String, ledger::Summary>,
    pub(super) received_in: std::cell::OnceCell<HashMap<String, String>>,
    pub(super) unavailable_free: std::cell::OnceCell<HashMap<String, i64>>,
}

impl From<HashMap<String, ledger::Summary>> for LedgerSummaries {
    fn from(rows: HashMap<String, ledger::Summary>) -> Self {
        Self { rows, ..Self::default() }
    }
}

impl std::ops::Deref for LedgerSummaries {
    type Target = HashMap<String, ledger::Summary>;
    fn deref(&self) -> &Self::Target { &self.rows }
}

impl std::ops::DerefMut for LedgerSummaries {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.received_in.take();
        self.unavailable_free.take();
        &mut self.rows
    }
}

/// Runtime catalogues are kept as listed so a model can return after a later successful run.
pub(super) struct ModelCatalogues {
    listed: HashMap<String, Vec<engine::Models>>,
    visible: HashMap<String, Vec<engine::Models>>,
    retired: std::collections::HashSet<String>,
    scout_route: std::cell::OnceCell<Option<(locust_core::scout::ScoutRoute, String)>>,
}

impl Default for ModelCatalogues {
    fn default() -> Self {
        Self {
            listed: HashMap::new(),
            visible: HashMap::new(),
            scout_route: std::cell::OnceCell::new(),
            retired: locust_core::connectors_off::retired_free_models(&[]),
        }
    }
}

impl std::ops::Deref for ModelCatalogues {
    type Target = HashMap<String, Vec<engine::Models>>;

    fn deref(&self) -> &Self::Target {
        &self.visible
    }
}

impl ModelCatalogues {
    /// The catalogue as the runtime listed it, before hiding retired free models.
    /// App.tsx:2749–2754 tests the catalogue itself, not the filtered picker.
    pub(super) fn listed_runtime_has_models(&self, id: &str, runtime: &str) -> bool {
        self.listed.get(id).is_some_and(|rows| rows.iter().any(|row| {
            row.runtime == runtime && !row.models.is_empty()
        }))
    }

    // A catalogue may be asked repeatedly before a slow runtime lists its
    // models. Equality of the complete held answer (not merely its count)
    // lets this receipt leave every derived name and picker cache alone.
    pub(super) fn replace_if_changed(&mut self,id:String,models:Vec<engine::Models>)->bool{
        if self.listed.get(&id)==Some(&models){return false;}
        self.insert(id,models);
        true
    }

    pub(super) fn insert(&mut self, id: String, models: Vec<engine::Models>) {
        self.scout_route.take();
        self.visible.insert(id.clone(), self.visible_models(models.clone()));
        self.listed.insert(id, models);
        self.remember_names();
    }

    /// The chip and every row name a model as its runtime spells it (`rememberOwnModels` over every catalogue read).
    fn remember_names(&self) {
        locust_core::teammate_tooltip::remember_own_models(self.listed.values().flatten().flat_map(|a| {
            a.models.iter().map(move |m| (a.runtime.as_str(), m.id.as_str(), m.name.as_str()))
        }));
    }

    pub(super) fn remove(&mut self, id: &str) {
        self.scout_route.take();
        self.visible.remove(id);
        self.listed.remove(id);
        self.remember_names();
    }

    pub(super) fn update_retired(&mut self, retired: std::collections::HashSet<String>) {
        if self.retired != retired {
            self.scout_route.take();
            self.retired = retired;
            self.visible = self.listed.iter().map(|(id, models)| {
                (id.clone(), self.visible_models(models.clone()))
            }).collect();
        }
    }

    pub(super) fn scout_route(&self) -> Option<(locust_core::scout::ScoutRoute, String)> {
        self.scout_route.get_or_init(|| super::scout_cards::compute_scout_route(self.values().flatten())).clone()
    }

    fn visible_models(&self, mut models: Vec<engine::Models>) -> Vec<engine::Models> {
        for agent in &mut models {
            if agent.runtime == locust_core::connectors_off::FREE_START_RUNTIME {
                agent.models.retain(|model| !self.retired.contains(&model.id));
            }
        }
        models
    }

    #[cfg(test)]
    pub(super) fn get_mut(&mut self, id: &str) -> Option<&mut Vec<engine::Models>> {
        self.scout_route.take();
        self.visible.get_mut(id)
    }
}

pub(super) struct State {
    pub(super) page: crate::pages::Page,
    pub(super) page_visit: u64,
    pub(super) drawn_page_visit: u64,
    pub(super) window_fallback: crate::window_fallback::Boundary,
    pub(super) scout: crate::scout_cards::Panel,
    pub(super) background_runs: crate::background_runs::Panel,
    pub(super) cloud: crate::claude_cloud_panel::Cloud,
    pub(super) routines: crate::routines_panel::Panel,
    pub(super) browser: crate::browser_panel::Panel,
    pub(super) page_points: crate::page_points_ui::PagePoints,
    pub(super) terminal: crate::terminal_panel::Panel,
    pub(super) changes: crate::changes_panel::Panel,
    /// What is open in the diffs outside the Changes panel (diff_view.rs).
    pub(super) diff_folds: crate::diff_view::Folds,
    pub(super) changes_job: Latest<crate::changes_panel::ReadResult>,
    /// Undo of a turn, run off the window's thread.
    pub(super) undo_job: Latest<crate::changes_panel::UndoAnswer>,
    /// What each finished turn's foot may offer to put back (TurnUndo), read off the window's thread.
    pub(super) turn_undo: crate::turn_undo::Panel,
    pub(super) turn_undo_job: Latest<crate::turn_undo::Answer>,
    /// The tagged teammates' runs, started off the window's thread (`tag_send`).
    pub(super) tag_job: Latest<locust_core::tagging::Tagged>,
    pub(super) tag_active: bool,
    pub(super) tag_waiting: std::collections::VecDeque<crate::tag_send::CapturedTags>,
    pub(super) next_steps_starting: bool,
    pub(super) next_steps_job: Latest<crate::next_steps::StartAllAnswer>,
    pub(super) commit: crate::commit_panel::Panel,
    pub(super) commit_read_job: Latest<crate::commit_panel::ReadAnswer>,
    pub(super) commit_job: Latest<crate::commit_panel::CommitAnswer>,
    pub(super) commit_draft_job: Latest<crate::commit_panel::DraftAnswer>,
    pub(super) walk_job: Latest<crate::changes_panel::WalkAnswer>,
    pub(super) changes_repo_job: Latest<Option<(std::path::PathBuf, bool)>>,
    pub(super) changes_repo_root: Option<std::path::PathBuf>,
    pub(super) changes_repo: Option<(std::path::PathBuf, bool)>,
    pub(super) pr: crate::pull_request_chip::PrState,
    pub(super) side_chat: Option<crate::side_chat::SideChatState>,
    // Stops outlive an unmounted side panel, but its reply does not.
    pub(super) side_stop_jobs: Vec<crate::side_chat::StopJob>,
    pub(super) side_reply_jobs: Vec<crate::side_chat::ReplyJob>,
    pub(super) review: Option<crate::review_changes::Review>,
    pub(super) chat_apps: crate::chat_apps_section::ChatAppsState,
    pub(super) github: crate::github_section::Card,
    pub(super) claude_app: crate::claude_app_card::Card,
    /// The box holds a message a locust:// link brought, not yet sent or cleared.
    pub(super) from_link: bool,
    pub(super) link_words: Option<crate::link_open::LinkWords>,
    pub(super) pending_link: Option<(locust_core::locust_link::LocustLink, std::time::Instant)>,
    /// The folder a new conversation's `Folder:` line last named (folder_line_pick), so it is opened once.
    pub(super) folder_line_tried: Option<std::path::PathBuf>,
    pub(super) named_project: crate::named_project_send::Book,
    /// Claude Code's Remote Control server, as last read while Settings was open.
    pub(super) remote_control: Option<locust_core::remote_control::RemoteControlState>,
    pub(super) remote_control_read: crate::remote_control_card::ServerRead,
    /// Other apps from anywhere (Electron remote-mcp.ts): the switch, the apps with keys, a sign-in waiting on its card.
    pub(super) remote_mcp: Option<locust_core::remote_mcp::RemoteMcpState>,
    pub(super) remote_mcp_read: crate::remote_mcp_card::PairingRead,
    pub(super) agent_accounts: crate::agent_accounts_card::Card,
    /// The reply link last refused, and why (said beside it).
    pub(super) link_refusal: Option<(String, String)>,
    pub(super) desktop_link_request: u64,
    pub(super) reply_link_refusal: Option<crate::reply_actions::ReplyLinkRefusal>,
    /// Web links a test pressed, kept instead of opened.
    pub(super) opened_links: Vec<String>,
    /// Side answers belong to the side turn and card, not even to another card with the same question id.
    pub(super) side_question_answers: HashMap<(String, String), crate::question_card::Answers>,
    #[cfg(test)]
    pub(super) side_question_engine: Option<Arc<dyn locust_core::engine_api::EngineApi>>,
    /// Home's usage line: the last 30 days, read when Home opens.
    pub(super) usage_line: Option<locust_core::usage::UsageSummary>,
    pub(super) usage_line_job: Latest<Option<locust_core::usage::UsageSummary>>,
    /// Every account's latest usage reading (`usage_ledger::usage_windows`), for the model chip's card.
    pub(super) usage_readings: HashMap<String, String>,
    pub(super) late_usage_revision: u64,
    pub(super) usage_readings_job: Latest<HashMap<String, String>>,
    /// Which runtimes are at their usage limit, read from every ledger off the window's thread at launch (setup's
    /// `load_composer_store`), set into `limited_runtimes` by poll (main.rs `take_limits`).
    pub(super) limits_job: Latest<HashMap<String, String>>,
    /// Turns that ended while the app is open, and what their records say of their agents' plans (picker_limits.rs).
    pub(super) ended_turns: Vec<String>,
    pub(super) ended_turns_job: Latest<HashMap<String, locust_core::limits::LastSaid>>,
    pub(super) picker_usage_job: Latest<Option<String>>,
    pub(super) picker_reset_wake: Option<(i64, std::time::Instant)>,
    /// The pointer is on the model chip.
    pub(super) chip_hover: bool,
    /// The pointer is on the message box: its rim in Liquid glass is lighter (`window_glass::liquid_composer`).
    pub(super) composer_hover: bool,
    pub(super) mode_chip_hover: bool,
    pub(super) folder_chip_hover: bool,
    pub(super) chat_mode_chip_hover: bool,
    pub(super) hover: crate::hover::HoverState,
    /// The conversation whose run the person stopped from this window.
    /// Person-pressed Stop, by admitted mission ID, for this window session.
    pub(super) stopped_by_you: std::collections::HashSet<String>,
    /// The open conversation was opened from its record and has not run since (App.tsx `liveRun.restored`): only then
    /// does its newest turn close with the durable receipt. Any run seen while it is open clears it
    /// (`failed_turn_cards::note_live`), until the conversation is opened again (`begin_ledger`).
    pub(crate) ledger_restored: bool,
    pub(super) own_models: crate::own_models_card::Card,
    /// Settings › AI agents › Your own agents: the saved ACP agents, the form, and a Test or Add under way.
    pub(super) own_agents: crate::settings_panel::own_agents_section::Card,
    /// Why a sign-in window could not be opened.
    pub(super) agents_sign_in_said: Option<String>,
    /// Sign-ins a test pressed, kept instead of opened.
    #[cfg(test)]
    pub(super) agents_signed_in: Vec<String>,
    /// Where each row's sign-in button stands (SignInButton): asking before signing in again, or its window open.
    pub(super) agents_sign_in_rows: HashMap<String, crate::agents_section::SignInRow>,
    /// The agent being installed from its row, npm's latest line, and how the last install ended.
    pub(super) agents_install: crate::agents_section::Installing,
    pub(super) agent_setup_notes: crate::agents_section::SetupNotesJob,
    pub(super) agents_install_job: Latest<crate::agents_section::InstallAnswer>,
    /// Teammates' key names, the key card's boxes, and the change in flight (teammate_keys).
    pub(super) keys: crate::key_card::Keys,
    pub(super) keys_job: Latest<crate::key_card::Answer>,
    /// Each runtime's own slash commands, as the engine kept them, and the context ring's menu.
    pub(super) runtime_commands: crate::runtime_commands_ui::Commands,
    pub(super) runtime_commands_job: Latest<std::collections::BTreeMap<String, Vec<locust_core::runtime_commands::CommandInfo>>>,
    /// The person's own commands (Markdown files in their commands folder and the conversation folder's), as read.
    pub(super) own_commands: crate::own_commands_ui::Own,
    pub(super) own_commands_job: Latest<Vec<locust_core::own_commands::StoredCommand>>,
    /// A chosen command, expanded off the window's thread (App.tsx `chooseOwnCommand`, `allowCommandAsk`).
    pub(super) own_commands_expand_job: Latest<(crate::own_commands_ui::Chosen, locust_core::own_commands::Expanded)>,
    /// Codex and Copilot kept current: what the service says, and the job that asks it (agents_section.rs).
    pub(super) agent_updates: crate::agents_section::Keeping,
    pub(super) agent_updates_job: Latest<crate::agents_section::UpdatesAnswer>,
    pub(super) diff_notes: crate::diff_notes_ui::Notes,
    pub(super) issues: crate::issue_list::Picker,
    pub(super) issues_job: Latest<crate::issue_list::Answer>,
    pub(super) connectors: crate::connectors_section::Card,
    pub(super) connectors_job: Latest<Option<Vec<locust_core::connector_reader::Connector>>>,
    pub(super) github_job: Latest<crate::github_section::Answer>,
    /// Settings › Teammates › Skills from GitHub: the shelf, a look and what is kept.
    pub(super) skills_from_github: crate::skills_from_github::Shelf,
    pub(super) skills_job: Latest<crate::skills_from_github::Answer>,
    pub(super) claude_app_job: Latest<crate::claude_app_card::Answer>,
    pub(super) review_job: Latest<crate::review_changes::Answer>,
    pub(super) review_pair_receipt: Option<crate::review_action::PairReceipt>,
    #[cfg(test)]
    pub(super) review_send_hook: Option<crate::review_action::SendHook>,
    pub(super) review_settling: Option<crate::review_changes::Settlement>,
    /// A closed panel whose landing or resolve is still being made.
    pub(super) review_finishing: Option<crate::review_changes::Review>,
    /// Where the landing message's field writes in the frame its panel goes.
    pub(super) review_gone: rune::TextEdit,
    #[cfg(test)]
    pub(super) review_test_host: Option<crate::review_changes::TestHost>,
    pub(super) selection_ask: Option<crate::side_chat::SelectionAskState>,
    /// Window rect of the selected reply when its Ask offer is first drawn.
    pub(super) selection_ask_rect: Option<[f32; 4]>,
    pub(super) people_panel: crate::people_panel::Panel,
    /// The Conversations screen (Ctrl 1).
    pub(super) missions: crate::missions_screen::Screen,
    /// The Pets row of the look picker (PetPicks.tsx).
    pub(super) pet_picks: crate::pet_picks::PetPicks,
    /// Worn pets drawn as faces: their sheets, cut into cells (PetSprite.tsx).
    pub(super) pet_faces: crate::pet_faces::PetFaces,
    pub(super) settings_panel: crate::settings_panel::Panel,
    /// The agent (and model) a stopped turn's card offers to carry on with: the person's pick, else the first ready.
    pub(super) carry_offer: Option<(String, Option<String>, Option<String>)>,
    pub(super) usage_panel: crate::usage_panel::Panel,
    pub(super) keyboard_sheet: crate::keyboard_sheet::Panel,
    pub(super) save_record: crate::save_record::Panel,
    pub(super) record_writes: Vec<crate::save_record::RecordWrite>,
    pub(super) import_dialog: crate::import_dialog::Panel,
    pub(super) feedback_dialog: crate::feedback_dialog::Panel,
    /// The cloud computer in the window, off unless LOCUST_NATIVE_CLOUD=1 (cloud_window.rs).
    pub(super) cloud_computer: crate::cloud_window::CloudWindow,
    pub(super) quit_guard: crate::quit_guard_dialog::Panel,
    /// Where the sidebar/rail `+` button was laid out, so the add menu hangs from it.
    pub(super) add_menu_at: [f32; 4],
    pub(super) session_places: Option<locust_core::session_import::SessionPlaces>,
    pub(super) home: crate::home_panel::Panel,
    /// Amber macOS keychain note — never reads the keychain itself.
    pub(super) keychain_asking: bool,
    // Which engine this window runs on, shown in the status line. None until the team has loaded.
    pub(super) engine: Option<Kind>,
    pub(super) teammates: Vec<Teammate>,
    pub(super) selected: usize,
    // Fix: histories and conversation IDs survive team reordering and reloads.
    pub(super) conversations: HashMap<String, Conversation>,
    pub(super) folder_question: Option<crate::folder_confirmation::Question>,
    pub(super) draft: TextEdit,
    /// A tracker status in a reply being changed: its strip of other statuses is open (reply_actions::StatusChange).
    pub(super) status_change: Option<crate::reply_actions::StatusChange>,
    pub(super) picks: HashMap<String, TurnPick>,
    pub(super) page_picks: HashMap<(crate::pages::Page, String), TurnPick>,
    pub(super) page_modes: HashMap<crate::pages::Page, String>,
    pub(super) saved_home_setup: Option<(TurnPick, String)>,
    pub(super) models: ModelCatalogues,
    pub(super) limited_runtimes: HashMap<String, String>,
    /// When each of those was last said by a turn that ended here.
    pub(super) limits_said_at: std::collections::HashMap<String, String>,
    pub(super) model_menu: Option<String>,
    pub(super) handoff_menu: Option<crate::live_handoff::Source>,
    pub(super) handoff_effort: Option<String>,
    pub(super) handoff_source: Option<crate::live_handoff::Source>,
    pub(super) handoff_job: Latest<Result<locust_core::native::live_handoff::Accepted, String>>,
    /// What the person typed in the model picker's search.
    pub(super) model_query: TextEdit,
    /// Where the effort thumb is while the pointer holds it (effort_slider.rs); None when it rests on its stop.
    pub(super) effort_held: Option<f32>,
    /// Whether the model picker's Older versions fold is open.
    pub(super) older_models_open: bool,
    /// The conversation's reference folders on screen, the conversation they were read for, and the chips' menus.
    pub(super) reference_items: Vec<locust_core::references::Item>,
    pub(super) references_key: String,
    pub(super) reference_menu: bool,
    pub(super) reference_picker: bool,
    pub(super) reference_note: Option<String>,
    /// The picker's GitHub box and the downloads it starts (reference_chips::Work).
    pub(super) reference_work: crate::reference_chips::Work,
    /// Whether Locust's window is the one in front; the turns and cards already told; finishes gathering.
    pub(super) window_focused: bool,
    /// When motion rests (useCoverActivity's rule): made at the first poll, fed by `cover_watch::observe`.
    pub(super) cover: Option<locust_core::cover_activity::CoverActivity>,
    pub(super) cover_work_inputs: Option<crate::cover_watch::WorkInputs>,
    /// The platform's last input (`rune::last_input`) the cover has been told of.
    pub(super) cover_input_seen: Option<rune::time::Instant>,
    pub(super) told_cards: std::collections::HashSet<String>,
    pub(super) live_turns: std::collections::HashSet<String>,
    pub(super) attention_reads: crate::attention_watch::EndReads,
    pub(super) finishes: Vec<(String, String)>,
    /// Each room's changes, held two minutes from its first and then said as one toast (attention.ts `roomChanged`).
    pub(super) room_toasts: locust_core::attention::RoomToasts,
    pub(super) finish_ids: Vec<String>,
    /// A conversation to open once the recent list has it (a pressed notification's), and until when to keep looking.
    pub(super) open_when_listed: Option<(String, std::time::Instant)>,
    pub(super) finishes_due: Option<std::time::Instant>,
    /// Settings › Appearance › Sidebar (`auto`, `wide`, `compact`), whether this window drew the rail last, and the
    /// rail's card: whose it is, whether a press pinned it, where the pointer is, and when it left.
    /// The turns running or waiting in this process at the last look: when the set changes (a turn another app started
    /// through the door, one ending), the recent list is read again so the sidebar and Board show it.
    pub(super) seen_live: Vec<String>,
    /// The engine's last *known* presentation answer. Invalidating a read
    /// never invalidates the drawing or counts as a turn ending.
    pub(crate) engine_presentation: Option<std::sync::Arc<locust_core::engine_api::PresentationReads>>,
    pub(crate) engine_presentation_known: bool,
    pub(crate) engine_presentation_poll: bool,
    /// The window's clock at its last poll, in seconds (the `now` Rune hands poll), taken to the start of its step
    /// (`working_shimmer::on_step`): where a working row's band and the live word's sweep stand.
    pub(crate) frame_clock: f64,
    /// Frozen wall time for made-up live scenes; real turns always use the window's live clock.
    pub(super) scene_live_now_ms: Option<i64>,
    /// The band's and the sweep's next step this window has a wake for (`working_shimmer::next_step_wake`).
    pub(crate) band_wake: Option<i64>,
    /// Where the band and the sweep stand, painted with no rebuild (`working_shimmer::Peaks`).
    pub(crate) peaks: crate::working_shimmer::Peaks,
    /// Whether the live word and elapsed caption respectively intersect the thread's scroll clip.
    pub(crate) live_word_on_screen: bool,
    pub(crate) live_clock_on_screen: bool,
    /// The whole second the live line's clock last showed, and the one a wake is asked for (`messages::live_clock_second`).
    pub(crate) live_clock_shown: Option<u64>,
    /// Of the ledger read that just landed, only the arriving reply's words are new (`Tx::only_arrived`).
    pub(crate) only_words_arrived: bool,
    pub(crate) live_clock_wake: Option<u64>,
    /// The minute the clock-reading words last showed while something moved (`poll`, once a minute).
    pub(crate) ages_minute: Option<i64>,
    /// The minute an open conversation's started label has a wake for (`ledger_tick`, `working_shimmer::next_grid_wake`).
    pub(crate) minute_wake: Option<i64>,
    /// The mode chosen on the message box for the turns sent from here (Electron's composer mode); None is the
    /// teammate's own. Picking another teammate goes back to theirs.
    pub(super) composer_mode: Option<String>,
    pub(super) mode_menu: bool,
    pub(super) mode_digit_menu: std::cell::RefCell<Option<thread_view::ModeDigitMenu>>,
    /// The message box's + menu (Attach files, Choose a folder).
    pub(super) plus_menu: bool,
    pub(super) plus_dip: crate::thread_view::PlusDip,
    /// The Attach files picker still owns its answer (including cancellation).
    pub(super) attaching: bool,
    pub(super) text_attachment_jobs: Vec<crate::composer_wiring::TextAttachmentJob>,
    pub(super) layout_pref: String,
    pub(super) layout_compact: std::cell::Cell<bool>,
    /// Current whole-window scale for native traffic-light clearance and anchors.
    pub(super) chrome_zoom: std::cell::Cell<f32>,
    pub(super) chrome_leading: std::cell::Cell<f32>,
    pub(super) rail_open: Option<String>,
    pub(super) rail_pinned: bool,
    pub(super) rail_over_face: Option<String>,
    pub(super) rail_over_card: bool,
    pub(super) rail_delay: Option<crate::rail::HoverDelay>,
    pub(super) rail_clock: f64,
    pub(super) sidebar_snooze: crate::sidebar::SnoozeClock,
    pub(super) model_job: Latest<(String, Result<Vec<engine::Models>, String>)>,
    pub(super) own_turn: Option<OwnTurn>,
    pub(super) stopping: Latest<(String, Result<String, String>)>,
    pub(super) stopping_receipt_pending: bool,
    // Stop's accepted transport reply does not finish the run. Keep its exact run key until the record settles.
    pub(super) stop_acknowledged: Option<String>,
    pub(super) status: String,
    pub(super) workspace_notice: Option<String>,
    pub(super) status_tone: StatusTone,
    pub(super) row_notices: crate::row_notices::Panel,
    pub(super) load_error: Option<String>,
    pub(super) flight: Option<Flight>,
    /// Per-press correlator, until the send receipt gives this window the mission id.
    pub(super) window_send_id: Option<String>,
    pub(super) demo: bool,
    // None follows the system; snapshot scenes explicitly choose an appearance.
    pub(super) appearance: Option<bool>,
    pub(super) native_appearance: Option<fn(locust_core::workspace_settings::ThemeChoice)>,
    /// The window is on a Mac's glass (window_glass.rs): set once by the real window, never in a headless run.
    pub(super) mac_glass: bool,
    /// macOS would not make the glass view when Liquid was last asked for (window_glass.rs `attach_glass`).
    pub(super) glass_refused: bool,
    /// The kit gallery scene (look::gallery) instead of the app.
    pub(super) gallery: bool,
    /// Each teammate's look (hue, seeded parts, picked bot, pet), read beside the roster (native::load_looks).
    pub(super) looks: std::collections::HashMap<String, locust_core::native::FaceLook>,
    /// Rig animation scheduler for visible bots (steps only when active/transitioning; 0 wakes at rest).
    pub(super) bot_stage: crate::look::bot_stage::BotStage,
    /// What one build of the window derives more than once, kept for that build only (view_memo.rs).
    pub(super) view_memo: crate::view_memo::ViewMemo,
    /// Last observed system reduced-motion setting from `Cx::is_reduced_motion()`.
    pub(super) reduced_motion: std::cell::Cell<bool>,
    /// The pointer is on the send button: its metal flows (MetalSend.tsx `awake`; still at rest).
    pub(super) send_metal_awake: bool,
    /// Keyboard or pointer focus is on Send (MetalSend's `focused`).
    pub(super) send_metal_focused: bool,
    /// The icon gallery scene (look::gallery::icons_view).
    pub(super) icon_gallery: bool,
    pub(super) activity_open: HashMap<String, bool>,
    pub(super) plan_peek_hover: Option<crate::messages::PlanPeekHover>,
    pub(super) recent: Vec<ConversationRow>,
    pub(super) recent_error: Option<String>,
    pub(super) opening_teammate: Option<String>,
    pub(super) opening_conversation: Option<String>,
    pub(super) waiting_target: Option<(String, String)>,
    pub(super) recents: crate::ledger_warming::RecentReads,
    pub(super) auto_names: crate::auto_names::AutoNames,
    pub(super) recent_route_keys: Vec<String>,
    pub(super) resolved_model_names: HashMap<String, String>,
    pub(super) ledger_summaries: LedgerSummaries,
    pub(super) ledger_available: bool,
    pub(super) ledger: Option<LedgerPane>,
    /// The active pane's worker-prepared step index, bound to its displayed
    /// items allocation. Retained while the reader itself is on the worker.
    pub(super) ledger_history: Option<((usize, usize), std::sync::Arc<locust_core::steps_fold::HistoryProjection>)>,
    /// Conversations shown earlier and left, newest last, so opening one again draws it at once while its reader
    /// catches up: Electron keeps every run it has drawn in `runs` (App.tsx openMission), never reading it again.
    pub(super) parked_ledgers: Vec<LedgerPane>,
    pub(super) ledger_job: Latest<LedgerAnswer>,
    /// When an idle open conversation's record is next checked for changes on disk (`poll`).
    pub(super) ledger_disk_check_at: f64,
    /// A stamp-only check, not a second reader of the conversation.
    pub(super) ledger_disk_job: Latest<ledger::DiskProbe>,
    #[cfg(test)]
    pub(super) ledger_disk_test: Option<Box<dyn FnOnce(&ledger::DiskProbe) -> bool + Send>>,
    pub(super) calls: crate::call_words::ThreadCalls,
    pub(super) voice: crate::voice_panel::Panel,
    pub(super) opening: Latest<Result<Reply, String>>,
    pub(super) team: Latest<Result<(Kind, Vec<Teammate>, Option<serde_json::Value>), String>>,
    #[cfg(test)]
    pub(super) team_read_hold: Option<Box<dyn FnOnce() + Send>>,
    pub(super) sending: Latest<Result<Started, String>>,
    pub(super) send_waker: Option<Waker>,
    pub(super) send_origin: Option<send_away::Origin>,
    pub(super) send_admitted_rows: Vec<send_away::AdmittedRow>,
    pub(super) detached_sends: Vec<send_away::Detached>,
    /// The turn the Stop in `stopping` was pressed on, by its own id. Locust's door is asked by the conversation's.
    pub(super) stopping_turn: Option<String>,
    // Unlike stopping_turn, this never contains a legacy conversation alias.
    pub(super) stopping_person_turn: Option<String>,
    /// Stops sent for starts the person had left, and any other that failed, each until its turn is known to be over.
    pub(super) away_stops: Vec<send_away::AwayStop>,
    /// The send on screen as its own start, and how many this window has made (App.tsx:5771 `pendingKeyCounter`).
    pub(super) send_start: send_away::Start,
    pub(super) send_starts: u64,
    pub(super) send_refusals: HashMap<String, String>,
    pub(super) first_send_refusals: HashMap<String, send_away::FirstRefusal>,
    /// Messages whose send was never answered, kept beside the box they were written in.
    pub(super) unanswered: Vec<crate::send_away::Unanswered>,
    /// Why a pressed Carry on was refused, by the turn it was for, whatever is on screen when the answer comes.
    pub(super) carry_refusals: std::sync::Arc<std::sync::Mutex<HashMap<String, String>>>,
    /// What to say when the ledger folder could not be shown.
    pub(super) ledger_reveal: Latest<Option<String>>,
    pub(super) draft_return_note: Option<String>,
    /// Why the last refused send was refused: beside the box, these words are a failure and not a note.
    pub(super) send_refusal: Option<String>,
    /// The reasons sends came back with to the box they were written in, wherever the person was by then: read beside
    /// that box later, they are still failures.
    pub(super) refused_notes: std::collections::HashSet<String>,
    #[cfg(test)]
    pub(super) test_send: Option<Arc<dyn Fn(Option<String>, String) -> Result<Started, String> + Send + Sync>>,
    pub(super) waiting: Latest<Result<Reply, String>>,
    /// All requests for the shown turn, ordered by arrival.
    pub(super) pending_approvals: Vec<approval::Request>,
    pub(super) approval_forms: HashMap<String, crate::approval_card::Form>,
    pub(super) approval_replies: HashMap<String, Latest<Result<(), String>>>,
    #[cfg(test)]
    pub(super) before_approval_reply: Option<Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>>,
    /// A successful response can land before the engine's next waiting snapshot.
    pub(super) approval_delivered: std::collections::HashSet<String>,
    pub(super) approval_notice: Option<String>,
    // --- M4b composer (Electron Composer.tsx) ---
    pub(super) drafts: composer::Drafts,
    pub(super) attached: Vec<String>,
    pub(super) tagged: Vec<String>,
    pub(super) queue_rows: Vec<composer::QueuedRow>,
    pub(super) queue_io: crate::composer_wiring::QueueIo,
    pub(super) queue_error: Option<String>,
    pub(super) queue_send_now: Option<(String,String)>,
    /// A queued message given to the running turn by Send now, and the rows it took off the queue: put back as they
    /// were if the run did not take it (App.tsx@3dd0bca:11202-11216).
    pub(super) steering: Latest<(Vec<composer::QueuedRow>, locust_core::mid_turn::Given)>,
    /// What apps queued behind working turns (app_queue.rs), as the file last read.
    pub(super) app_queued: Vec<locust_core::app_queue::Row>,
    pub(super) app_queue_job: Latest<Result<(Vec<locust_core::app_queue::Row>, bool), String>>,
    /// The conversation the app queue was last read for, and whether a message of it was on its way then.
    pub(super) app_queue_read_for: Option<String>,
    pub(super) app_queue_sending: bool,
    pub(super) app_queue_read: Option<std::time::Instant>,
    /// The queued row the queue just sent, until its send lands: refused as busy, it goes back in line (retried_after_busy).
    pub(super) queue_in_flight: Option<composer::QueuedRow>,
    pub(super) queue_originals: Vec<composer::QueuedRow>,
    pub(super) composer_note: Option<String>,
    /// A choice sent from a decision card, until its send lands (App.tsx:10700-10705).
    pub(super) decision_press: Option<crate::decision_card::DecisionPress>,
    /// Why a choice on that card was not sent, for that card only (App.tsx `answerRefusal`).
    pub(super) decision_refusal: Option<(crate::decision_card::DecisionSource, String)>,
    pub(super) slash_at: usize,
    pub(super) at_at: usize,
    pub(super) at_dismissed: Option<String>,
    pub(super) project_files: Vec<String>,
    pub(super) files_partial: bool,
    pub(super) files_job: Latest<(Vec<String>, bool)>,
    pub(super) files_root: Option<std::path::PathBuf>,
    pub(super) files_asked: Option<std::time::Instant>,
    pub(super) sent_history: Vec<String>,
    pub(super) recall_at: isize,
    /// Scene / discovery flags for placeholders and disabled-send.
    pub(super) nothing_installed: bool,
    pub(super) selected_ready: bool,
    pub(super) route_can_run: bool,
    /// Native data folder for queue + pasted attachments (never Electron's).
    pub(super) data: Option<store::Store>,
    /// Off-queue edit strip (Composer: Edit took words back into the box).
    pub(super) off_the_queue: bool,
    /// Popup forced open for snap scenes.
    pub(super) scene_popup: ComposerScenePopup,
    // --- P4 conversation organization ---
    pub(super) org: org::OrgState,
    pub(super) sidebar_query: TextEdit,
    pub(super) sidebar_search: crate::conversation_search::SidebarSearch,
    /// Which conversations the sidebar lists, and whether its menu is open (Sidebar.tsx `sourceFilter`).
    pub(super) sidebar_source: crate::conversation_list::ConversationSource,
    pub(super) sidebar_source_open: bool,
    /// The source select's highlight while open (Select.tsx `highlighted`), and the letters typed into it with when.
    pub(super) sidebar_source_active: i64,
    pub(super) sidebar_source_typed: (String, Option<std::time::Instant>),
    /// How many rows of the long ungrouped conversation list are drawn (ListWindow.tsx `listBudget`).
    pub(super) sidebar_list_budget: usize,
    pub(super) find_open: bool,
    pub(super) find_query: TextEdit,
    pub(super) prompt_rail: prompt_rail::PromptRailState,
    pub(super) thread_away: bool,
    pub(super) jump_hover: bool,
    /// The matches marked in the conversation, as the page last found them.
    pub(super) find_hits: Vec<rune::FindSpan>,
    pub(super) find_index: usize,
    pub(super) find_show: Option<thread_find_bar::FindShow>,
    /// The message box had the cursor when the bar opened, and gets it back.
    pub(super) find_return_to_draft: bool,
    /// Full path of the control focused when Cmd+F opened Find.
    pub(super) find_return_path: Option<String>,
    /// The conversation a bar drawn alone looks in.
    #[cfg(test)]
    pub(super) find_pieces: Vec<String>,
    #[cfg(test)]
    pub(super) find_earlier_turns: usize,
    pub(super) palette_open: bool,
    pub(super) palette_query: TextEdit,
    pub(super) palette_index: usize,
    pub(super) palette_actions: Vec<command_palette::PaletteAction>,
    pub(super) beside: Option<beside::BesideState>,
    pub(super) beside_job: Latest<beside::BesideAnswer>,
    pub(super) rename_id: Option<String>,
    pub(super) rename_draft: TextEdit,
    pub(super) org_menu_id: Option<String>,
    /// The right-click menu open over the window (context_menu.rs).
    pub(super) row_menu: Option<crate::context_menu::MenuState>,
    /// Where the conversation header's `⋯` was laid out, so its menu opens under it.
    pub(super) header_menu_at: [f32; 4],
    pub(super) folded_groups: std::collections::HashSet<String>,
    pub(super) group_settings: crate::group_settings_dialog::Panel,
    pub(super) file_view: Option<(reply_actions::FileTarget, Result<String, String>)>,
    /// The exact installed PDF/workbook/office reading, not a path-keyed process-wide cache.
    pub(super) file_document: Option<reply_actions::ViewerDocument>,
    pub(super) file_view_generation: u64,
    pub(super) file_open: reply_actions::FileReads,
    #[cfg(test)]
    pub(super) file_open_hold: Option<Box<dyn FnOnce() + Send>>,
    /// Current zoom and pan of a picture open in the file viewer (ZoomableImage.tsx `view`).
    pub(super) file_view_draft: Option<String>,
    pub(super) file_view_folder: Option<std::path::PathBuf>,
    pub(super) file_view_page: crate::file_view_page::FilePage,
    pub(super) page_cards: crate::page_card_ui::PageCards,
    pub(super) file_view_history: reply_actions::history::History,
    pub(super) viewer_image_view: Option<crate::step_pictures::ImageView>,
    /// The picture pane's size as it was last laid out (ZoomableImage.tsx `size`, which a ResizeObserver keeps).
    pub(super) viewer_pane: Option<(f32, f32)>,
    /// Where the picture stood when a drag to pan it began (ZoomableImage.tsx `drag`).
    pub(super) viewer_grab: Option<(f64, f64)>,
    /// Last Copy press feedback (`Copied` / `Not copied`), keyed by body.
    pub(super) copy_feedback: Option<reply_actions::CopyFeedback>,
    pub(super) shell_output_copied: HashMap<String, crate::activity_drawers::ShellOutputCopy>,
    /// ReplyDiagram Code tab is selected when true; keyed by fence source hash.
    pub(super) diagram_code_tab: HashMap<u64, bool>,
    /// The pages in replies whose Code tab is selected (ReplyPage.tsx `tab`), by their stage's key.
    pub(super) reply_page_code: std::collections::HashSet<String>,
    /// Decodes math/PDF/attachment PNGs for Markdown images (set in setup).
    pub(super) image_cache: Option<std::sync::Arc<rune::ImageCache>>,
    /// Pictures a step or reply draws, by (conversation folder, path as written): the handle keeps the decode alive
    /// between frames, and None remembers a refusal so the disk is asked once (`step_pictures.rs`).
    pub(super) thread_pictures: std::cell::RefCell<HashMap<(std::path::PathBuf, String), Option<rune::Image>>>,
    /// Pictures a finished reply links to, by (conversation folder, path the link names), or the host's refusal, said on
    /// the link's hover; None while a teammate's records are still being asked about one outside the folder, off the
    /// frame (`step_pictures::link_picture`, 1 Dec 2026).
    pub(super) link_pictures: LinkPictures,
    pub(super) pdf_cards: pdf_pages_ui::PdfCards,
    pub(super) picture_checks: step_pictures::PictureChecks,
    /// The last answer to whether the idle teammate's folder holds nothing yet: the folder, when it was asked, and the
    /// answer (idle_teammate::folder_holds_nothing_yet).
    pub(super) folder_empty_seen: std::cell::RefCell<Option<(std::path::PathBuf, std::time::Instant, bool)>>,
    pub(super) folder_empty_read: idle_teammate::FolderEmptyRead,
    /// Suggested tasks the person put away (`NextSteps.tsx` `gone`).
    pub(super) next_steps_gone: std::collections::HashSet<String>,
    /// Last handed-file reveal refusal, keyed by message scope.
    pub(super) handed_file_refusal: Option<(String, String)>,
    pub(super) handed_file_actions: Vec<crate::handed_files::FileActionJob>,
    pub(super) handed_copy_jobs: Vec<crate::handed_files::CopyJob>,
    pub(super) handed_copy_checks: Vec<crate::handed_files::CopyCheckJob>,
    /// Post-edit checks currently running on the engine: `mission_id -> command`.
    pub(super) running_checks: HashMap<String, String>,
    /// Expanded "What Locust sent" disclosures on `CheckFixLine` items.
    pub(super) open_check_fix_prompts: std::collections::HashSet<String>,
    pub(super) last_restore: Option<locust_core::profile_backup::RestoreOutcome>,
    pub(super) window_crash_notice: window_crash_notice::Notice,
    /// "Find your folders on this computer": the restored folders missing here, and what was chosen for each.
    pub(super) restore_folders: crate::restored_folders_card::Finding,
    pub(super) restore_apply: Latest<crate::restored_folders_card::ApplyReceipt>,
    /// Folder origins read off-thread; one latest receipt per exact folder.
    pub(super) folder_remote_jobs: HashMap<String, Latest<()>>,
    pub(super) restore_scan: Option<crate::restored_folders_card::Scan>,
    #[cfg(test)]
    pub(super) restore_scan_hold: Option<Box<dyn FnOnce()+Send>>,
    #[cfg(test)]
    pub(super) restore_scan_home: Option<std::path::PathBuf>,
    pub(super) restore_applying: bool,
    pub(super) inspector_open: bool,
    pub(super) inspector_tab: crate::inspector_panel::Tab,
    pub(super) inspector_turn: Option<usize>,
    pub(super) inspector_artifact_refusal: Option<(std::path::PathBuf, String, String)>,
    pub(super) connector_names: Vec<String>,
    pub(super) teammate_connectors: HashMap<String, Vec<String>>,
    pub(super) dropped_problem: Option<(String, String)>,
    pub(super) setup_card: Option<crate::setup_card::SetupCard>,
    pub(super) setup_card_job: Latest<crate::setup_card::SetupAnswer>,
    pub(super) instructions_card: crate::instructions_card::InstructionsCardState,
    pub(super) tune_card: Option<crate::tune_teammate::TuneCardState>,
    pub(super) tune_preparing: Option<(u128, Latest<Option<crate::tune_teammate::Prepared>>)>,
    pub(super) tune_run_check: Option<crate::tune_teammate::RunCheck>,
    #[cfg(test)]
    pub(super) tune_run_hold: Option<Box<dyn FnOnce() + Send>>,
    pub(super) tune_admissions: Vec<crate::tune_teammate::Admission>,
    pub(super) tune_stops: Vec<Latest<()>>,
    pub(super) tune_ledger: crate::tune_teammate::DraftLedger,
    #[cfg(test)]
    pub(super) tune_test_engine: Option<std::sync::Arc<dyn locust_core::engine_api::EngineApi>>,
    pub(super) compare: crate::compare_view::CompareState,
    pub(super) rooms: crate::room_screen::RoomsState,
    pub(super) workroom_messages: HashMap<String, locust_core::workroom::Message>,
    /// Handoffs heard from the workroom, held for their moment (`handoff_glances.rs`).
    pub(super) handoff_glances: crate::handoff_glances::HandoffGlances,
    /// Live runs the list was read too early to know, read again for (`live_list.rs`).
    pub(super) unlisted_runs: crate::live_list::UnlistedRuns,
    /// What each live run is doing and who just finished, for the faces (`teammate_faces.rs`).
    pub(super) live_faces: crate::teammate_faces::LiveFaces,
    pub(super) mission_owners: HashMap<String, String>,
    pub(super) mission_owners_known: bool,
    /// The recent row opened before the profile owner answer. The boolean
    /// asks for the existing history reader only if no answer was underway.
    pub(super) pending_open_owner: Option<(String, bool)>,
    /// A named run's own owner was known before a sidebar open. Prefer
    /// that exact run over the profile snapshot until a different tip.
    pub(super) opened_live_owner: Option<(String, String)>,
    pub(super) relay_live: native::RelayLiveState,
    pub(super) ledger_failures: std::collections::BTreeMap<String, String>,
    #[cfg(test)]
    pub(super) ledger_reveal_test: Option<std::sync::Arc<dyn Fn(std::path::PathBuf) + Send + Sync>>,
    #[cfg(test)]
    pub(super) ledger_reveal_test_requests: usize,
    pub(super) relay_hop_cap: u32,
    /// How many conversations the records keep, when more than the list shows (native::MAX_LISTED_MISSIONS).
    pub(super) recent_total: Option<usize>,
    /// What the records say about their own damage, under the list (native::ListDamage).
    pub(super) recent_damage: native::ListDamage,
    pub(super) left_out_by_you: Vec<String>,
    /// The handoff preview under the box, as the send would compose it, and what it was composed for (the
    /// conversation, the runtime the reply goes to, the leave-outs and the exact draft).
    pub(super) handoff_preview: Option<(crate::handoff_divider::PreviewKey, Option<String>)>,
    pub(super) handoff_preview_clock: crate::handoff_divider::PreviewClock,
    #[cfg(test)]
    pub(super) handoff_preview_reader: Option<crate::handoff_divider::PreviewReader>,
    pub(super) edit: crate::edit_message::Panel,
    pub(super) exchange_open: Option<String>,
    pub(super) exchange_stopping: bool,
    pub(super) exchange_stop_job: Latest<()>,
    pub(super) conversation_delete: Latest<crate::sidebar::DeleteReceipt>,
    pub(super) conversation_delete_waiting: bool,
    pub(super) conversation_delete_error: Option<String>,
    pub(super) own_copy_list_after_remove: Option<String>,
    pub(super) own_copy_list: Option<crate::own_copies::CopyListJob>,
    pub(super) own_copy_removals: HashMap<(String, String), Latest<Result<(), crate::own_copies::Answer>>>,
    pub(super) folder_open: crate::header_menu::FolderOpen,
    pub(super) desktop_open_ui: crate::desktop_open_ui::Lane,
    pub(super) earlier_turn_budgets: HashMap<String, usize>,
    pub(super) peer_thread_open: HashMap<String, bool>,
    /// A Stop pressed while the run was still starting, remembered against its key until the start names it.
    pub(super) stop_when_named: Option<String>,
    pub(super) unconfirmed_stops: std::collections::HashSet<String>,
    pub(super) elsewhere_cover: crate::elsewhere_cover::ElsewhereCover,
    /// The sidebar list narrowed to one teammate's conversations, from that face's card (Sidebar.tsx `faceFilter`).
    pub(super) sidebar_face_filter: Option<String>,
    /// "Your phone" From anywhere settings (PhoneAnywhereSettings).
    pub(super) phone_anywhere: Option<locust_core::phone_anywhere::PhoneAnywhereSettings>,
    /// Live "From anywhere" relay link, owned by the window while enabled (`phone_section::PhoneAnywhereLink`).
    pub(super) phone_anywhere_link: crate::phone_section::PhoneAnywhereLink,
    /// When phone is off, whether the person picked "Only on this Wi-Fi" instead of "From anywhere".
    pub(super) phone_picked_wifi: bool,
    /// Startup switches for Remote MCP ("Use from anywhere" Keep it running, Electron StayingReachable).
    pub(super) remote_mcp_stay: Option<crate::remote_mcp_card::StayingReachable>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum ComposerScenePopup {
    #[default]
    None,
    Slash,
    Blocked,
}

impl Default for State {
    fn default() -> Self {
        Self {
            window_fallback: Default::default(),
            engine: None,
            page: crate::pages::Page::Conversation,
            page_visit: 0,
            drawn_page_visit: 0,
            routines: crate::routines_panel::Panel::default(),
            people_panel: crate::people_panel::Panel::default(),
            missions: crate::missions_screen::Screen::default(),
            pet_picks: crate::pet_picks::PetPicks::default(),
            pet_faces: crate::pet_faces::PetFaces::default(),
            browser: crate::browser_panel::Panel::default(),
            page_points: Default::default(),
            terminal: crate::terminal_panel::Panel::default(),
            settings_panel: crate::settings_panel::Panel::default(),
            chat_apps: Default::default(),
            carry_offer: None,
            usage_panel: crate::usage_panel::Panel::default(),
            keyboard_sheet: crate::keyboard_sheet::Panel::default(),
            save_record: crate::save_record::Panel::default(),
            record_writes: Vec::new(),
            import_dialog: crate::import_dialog::Panel::default(),
            feedback_dialog: crate::feedback_dialog::Panel::default(),
            cloud_computer: crate::cloud_window::CloudWindow::default(),
            quit_guard: crate::quit_guard_dialog::Panel::default(),
            add_menu_at: [0.0; 4],
            session_places: None,
            home: crate::home_panel::Panel::default(),
            keychain_asking: false,
            changes: crate::changes_panel::Panel::default(),
            diff_folds: crate::diff_view::Folds::default(),
            changes_job: Latest::default(),
            undo_job: Latest::default(),
            turn_undo: crate::turn_undo::Panel::default(),
            turn_undo_job: Latest::default(),
            tag_job: Latest::default(),
            tag_active: false,
            tag_waiting: Default::default(),
            next_steps_starting: false,
            next_steps_job: Latest::default(),
            commit: crate::commit_panel::Panel::default(),
            commit_read_job: Latest::default(),
            commit_job: Latest::default(),
            commit_draft_job: Latest::default(),
            walk_job: Latest::default(),
            changes_repo_job: Latest::default(),
            changes_repo_root: None,
            changes_repo: None,
            pr: crate::pull_request_chip::PrState::default(),
            side_chat: None,
            side_stop_jobs: Vec::new(),
            side_reply_jobs: Vec::new(),
            review: None,
            github: Default::default(),
            claude_app: Default::default(),
            from_link: false,
            link_words: None,
            pending_link: None,
            folder_line_tried: None,
            named_project: Default::default(),
            remote_control: None,
            remote_control_read: Default::default(),
            remote_mcp: None,
            remote_mcp_read: Default::default(),
            agent_accounts: Default::default(),
            link_refusal: None,
            desktop_link_request: 0,
            reply_link_refusal: None,
            opened_links: Vec::new(),
            side_question_answers: Default::default(),
            #[cfg(test)]
            side_question_engine: None,
            usage_line: None,
            usage_line_job: Latest::default(),
            usage_readings: HashMap::new(),
            late_usage_revision: 0,
            usage_readings_job: Latest::default(),
            limits_job: Latest::default(),
            ended_turns: Vec::new(),
            ended_turns_job: Latest::default(),
            picker_usage_job: Latest::default(),
            picker_reset_wake: None,
            chip_hover: false,
            composer_hover: false,
            mode_chip_hover: false,
            folder_chip_hover: false,
            chat_mode_chip_hover: false,
            hover: Default::default(),
            stopped_by_you: Default::default(),
            ledger_restored: true,
            own_models: Default::default(),
            own_agents: Default::default(),
            agents_sign_in_said: None,
            #[cfg(test)]
            agents_signed_in: Vec::new(),
            agents_sign_in_rows: HashMap::new(),
            agents_install: Default::default(),
            agent_setup_notes: Default::default(),
            agents_install_job: Latest::default(),
            keys: Default::default(),
            keys_job: Latest::default(),
            runtime_commands: Default::default(),
            runtime_commands_job: Latest::default(),
            own_commands: Default::default(),
            own_commands_job: Latest::default(),
            own_commands_expand_job: Latest::default(),
            agent_updates: Default::default(),
            agent_updates_job: Latest::default(),
            diff_notes: Default::default(),
            issues: Default::default(),
            issues_job: Latest::default(),
            connectors: Default::default(),
            connectors_job: Latest::default(),
            github_job: Latest::default(),
            skills_from_github: Default::default(),
            skills_job: Latest::default(),
            claude_app_job: Latest::default(),
            review_job: Latest::default(),
            review_pair_receipt: None,
            #[cfg(test)]
            review_send_hook: None,
            review_settling: None,
            review_finishing: None,
            review_gone: rune::TextEdit::default(),
            #[cfg(test)]
            review_test_host: None,
            selection_ask: None,
            selection_ask_rect: None,
            teammates: Vec::new(),
            selected: 0,
            conversations: HashMap::new(),
            folder_question: None,
            draft: TextEdit::new(""),
            status_change: None,
            picks: HashMap::new(),
            page_picks: HashMap::new(),
            page_modes: HashMap::new(),
            saved_home_setup: None,
            models: ModelCatalogues::default(),
            limited_runtimes: HashMap::new(),
            limits_said_at: Default::default(),
            model_menu: None,
            handoff_menu: None,
            handoff_effort: None,
            handoff_source: None,
            handoff_job: Latest::default(),
            model_query: TextEdit::default(),
            effort_held: None,
            older_models_open: false,
            reference_items: Vec::new(),
            references_key: String::new(),
            reference_menu: false,
            reference_picker: false,
            reference_note: None,
            reference_work: Default::default(),
            window_focused: true,
            cover: None,
            cover_work_inputs: None,
            cover_input_seen: None,
            told_cards: std::collections::HashSet::new(),
            live_turns: std::collections::HashSet::new(),
            attention_reads: Default::default(),
            finishes: Vec::new(),
            room_toasts: Default::default(),
            finish_ids: Vec::new(),
            open_when_listed: None,
            finishes_due: None,
            seen_live: Vec::new(),
            engine_presentation: None,
            engine_presentation_known: false,
            engine_presentation_poll: false,
            frame_clock: 0.0,
            scene_live_now_ms: None,
            band_wake: None,
            peaks: Default::default(),
            live_word_on_screen: false,
            live_clock_on_screen: false,
            live_clock_shown: None,
            only_words_arrived: false,
            live_clock_wake: None,
            ages_minute: None,
            minute_wake: None,
            composer_mode: None,
            mode_menu: false,
            mode_digit_menu: Default::default(),
            plus_menu: false,
            plus_dip: Default::default(),
            attaching: false,
            text_attachment_jobs: Vec::new(),
            layout_pref: "auto".into(),
            layout_compact: std::cell::Cell::new(false),
            chrome_zoom: std::cell::Cell::new(1.0),
            chrome_leading: std::cell::Cell::new(0.0),
            rail_open: None,
            rail_pinned: false,
            rail_over_face: None,
            rail_over_card: false,
            rail_delay: None,
            rail_clock: 0.0,
            sidebar_snooze: Default::default(),
            model_job: Latest::default(),
            own_turn: None,
            stopping: Latest::default().own_workers(),
            stopping_receipt_pending: false,
            stop_acknowledged: None,
            status: "Loading teammates…".into(),
            workspace_notice: None,
            status_tone: StatusTone::Muted,
            row_notices: Default::default(),
            load_error: None,
            flight: None,
            window_send_id: None,
            demo: false,
            appearance: None,
            native_appearance: None,
            mac_glass: false,
            glass_refused: false,
            gallery: false,
            looks: std::collections::HashMap::new(),
            bot_stage: crate::look::bot_stage::BotStage::default(),
            view_memo: Default::default(),
            reduced_motion: std::cell::Cell::new(false),
            send_metal_awake: false,
            send_metal_focused: false,
            icon_gallery: false,
            activity_open: HashMap::new(),
            plan_peek_hover: None,
            recent: Vec::new(),
            recent_error: None,
            opening_teammate: None,
            opening_conversation: None,
            waiting_target: None,
            recents: Default::default(),
            auto_names: Default::default(),
            ledger_summaries: LedgerSummaries::default(),
            resolved_model_names: HashMap::new(),
            recent_route_keys: Vec::new(),
            ledger_available: false,
            ledger: None,
            ledger_history: None,
            parked_ledgers: Vec::new(),
            ledger_job: Latest::default(),
            beside_job: Latest::default(),
            ledger_disk_check_at: 0.0,
            ledger_disk_job: Latest::default(),
            #[cfg(test)]
            ledger_disk_test: None,
            calls: crate::call_words::ThreadCalls::default(),
            voice: crate::voice_panel::Panel::live(),
            opening: Latest::default(),
            team: Latest::default(),
            #[cfg(test)]
            team_read_hold: None,
            // A start is held until its host answers, so a few of them would fill the workers everything else shares.
            sending: Latest::default().own_workers(),
            send_waker: None,
            send_origin: None,
            send_admitted_rows: Vec::new(),
            detached_sends: Vec::new(),
            stopping_turn: None,
            stopping_person_turn: None,
            away_stops: Vec::new(),
            send_start: send_away::Start::default(),
            send_starts: 0,
            send_refusals: HashMap::new(),
            first_send_refusals: HashMap::new(),
            unanswered: Vec::new(),
            carry_refusals: Default::default(),
            ledger_reveal: Latest::default(),
            draft_return_note: None,
            send_refusal: None,
            refused_notes: Default::default(),
            #[cfg(test)]
            test_send: None,
            waiting: Latest::default(),
            pending_approvals: Vec::new(),
            approval_forms: HashMap::new(),
            approval_replies: HashMap::new(),
            #[cfg(test)]
            before_approval_reply: None,
            approval_delivered: Default::default(),
            approval_notice: None,
            drafts: composer::Drafts::default(),
            attached: Vec::new(),
            tagged: Vec::new(),
            queue_rows: Vec::new(),
            queue_io: Default::default(),
            queue_error: None,
            queue_send_now: None,
            steering: Latest::default(),
            app_queued: Vec::new(),
            app_queue_job: Latest::default(),
            app_queue_read: None,
            app_queue_read_for: None,
            app_queue_sending: false,
            queue_in_flight: None,
            queue_originals: Vec::new(),
            composer_note: None,
            decision_press: None,
            decision_refusal: None,
            slash_at: 0,
            at_at: 0,
            at_dismissed: None,
            project_files: Vec::new(),
            files_partial: false,
            files_job: Latest::default(),
            files_root: None,
            files_asked: None,
            sent_history: Vec::new(),
            recall_at: -1,
            nothing_installed: false,
            selected_ready: true,
            route_can_run: true,
            data: None,
            off_the_queue: false,
            scene_popup: ComposerScenePopup::None,
            org: org::OrgState::default(),
            sidebar_query: TextEdit::new(""),
            sidebar_search: Default::default(),
            sidebar_source: Default::default(),
            sidebar_source_open: false,
            sidebar_source_active: -1,
            sidebar_source_typed: (String::new(), None),
            sidebar_list_budget: crate::sidebar::LIST_PAGE,
            find_open: false,
            find_query: TextEdit::new(""),
            prompt_rail: prompt_rail::PromptRailState::default(),
            thread_away: false,
            jump_hover: false,
            find_hits: Vec::new(),
            find_index: 0,
            find_show: None,
            find_return_to_draft: false,
            find_return_path: None,
            #[cfg(test)]
            find_pieces: Vec::new(),
            #[cfg(test)]
            find_earlier_turns: 0,
            palette_open: false,
            palette_query: TextEdit::new(""),
            palette_index: 0,
            palette_actions: Vec::new(),
            beside: None,
            rename_id: None,
            rename_draft: TextEdit::new(""),
            org_menu_id: None,
            row_menu: None,
            header_menu_at: [0.0; 4],
            folded_groups: std::collections::HashSet::new(),
            group_settings: crate::group_settings_dialog::Panel::default(),
            file_view: None,
            file_document: None,
            file_view_generation: 0,
            file_open: Default::default(),
            #[cfg(test)]
            file_open_hold: None,
            file_view_draft: None,
            file_view_folder: None,
            file_view_page: Default::default(),
            page_cards: Default::default(),
            file_view_history: Default::default(),
            viewer_image_view: None,
            viewer_pane: None,
            viewer_grab: None,
            copy_feedback: None,
            shell_output_copied: HashMap::new(),
            diagram_code_tab: HashMap::new(),
            reply_page_code: Default::default(),
            image_cache: None,
            thread_pictures: std::cell::RefCell::new(HashMap::new()),
            link_pictures: LinkPictures::default(),
            pdf_cards: pdf_pages_ui::PdfCards::default(),
            picture_checks: step_pictures::PictureChecks::default(),
            folder_empty_seen: std::cell::RefCell::new(None),
            folder_empty_read: Default::default(),
            next_steps_gone: std::collections::HashSet::new(),
            handed_file_refusal: None,
            handed_file_actions: Vec::new(),
            handed_copy_jobs: Vec::new(),
            handed_copy_checks: Vec::new(),
            running_checks: HashMap::new(),
            open_check_fix_prompts: std::collections::HashSet::new(),
            last_restore: None,
            window_crash_notice: Default::default(),
            restore_folders: Default::default(),
            restore_apply: Latest::default().own_workers(),
            folder_remote_jobs: HashMap::new(),
            restore_scan: None,
            #[cfg(test)]
            restore_scan_hold: None,
            #[cfg(test)]
            restore_scan_home: None,
            restore_applying: false,
            inspector_open: false,
            inspector_tab: crate::inspector_panel::Tab::Activity,
            inspector_turn: None,
            inspector_artifact_refusal: None,
            connector_names: Vec::new(),
            teammate_connectors: HashMap::new(),
            dropped_problem: None,
            setup_card: None,
            setup_card_job: Latest::default(),
            instructions_card: crate::instructions_card::InstructionsCardState::default(),
            tune_card: None,
            tune_preparing: None,
            tune_run_check: None,
            #[cfg(test)]
            tune_run_hold: None,
            tune_admissions: Vec::new(),
            tune_stops: Vec::new(),
            tune_ledger: Default::default(),
            #[cfg(test)]
            tune_test_engine: None,
            compare: crate::compare_view::CompareState::default(),
            rooms: crate::room_screen::RoomsState::new(),
            workroom_messages: HashMap::new(),
            handoff_glances: Default::default(),
            unlisted_runs: Default::default(),
            live_faces: Default::default(),
            mission_owners: HashMap::new(),
            mission_owners_known: false,
            pending_open_owner: None,
            opened_live_owner: None,
            relay_live: native::RelayLiveState::default(),
            ledger_failures: Default::default(),
            #[cfg(test)]
            ledger_reveal_test: None,
            #[cfg(test)]
            ledger_reveal_test_requests: 0,
            relay_hop_cap: locust_core::workspace_settings::DEFAULT_RELAY_HOP_CAP,
            recent_total: None,
            recent_damage: native::ListDamage::default(),
            left_out_by_you: Vec::new(),
            handoff_preview: None,
            handoff_preview_clock: Default::default(),
            #[cfg(test)]
            handoff_preview_reader: None,
            edit: crate::edit_message::Panel::default(),
            exchange_open: None,
            exchange_stopping: false,
            exchange_stop_job: Latest::default(),
            conversation_delete: Latest::default().own_workers(),
            conversation_delete_waiting: false,
            conversation_delete_error: None,
            own_copy_list_after_remove: None,
            own_copy_list: None,
            own_copy_removals: HashMap::new(),
            folder_open: Default::default(),
            desktop_open_ui: Default::default(),
            earlier_turn_budgets: HashMap::new(),
            peer_thread_open: HashMap::new(),
            scout: crate::scout_cards::Panel::default(),
            stop_when_named: None,
            unconfirmed_stops: Default::default(),
            elsewhere_cover: crate::elsewhere_cover::ElsewhereCover::default(),
            sidebar_face_filter: None,
            background_runs: crate::background_runs::Panel::default(),
            phone_anywhere: None,
            phone_anywhere_link: crate::phone_section::PhoneAnywhereLink::default(),
            phone_picked_wifi: false,
            remote_mcp_stay: None,
            cloud: crate::claude_cloud_panel::Cloud::default(),
        }
    }
}

/// The window's answers about the pictures replies link to (see `State::link_pictures`): shared with the thread that asks
/// a teammate's records about a picture outside the folder.
pub(super) type LinkPictures =
    std::sync::Arc<std::sync::Mutex<HashMap<(std::path::PathBuf, String), Option<Result<rune::Image, &'static str>>>>>;
