//! Named corner radii for Native drawing. Values preserve the existing surfaces.
//! Theme-provided radii remain in the theme; clip and border share a token when paired.

/// A round element takes its radius from its diameter.
pub(crate) const fn disc_radius(diameter: f32) -> f32 {
    diameter / 2.0
}

pub(crate) const ACTIVITY_DRAWERS_ACTIVITY_ITEM_WITH_FILES_CARD: f32 = 7.0;
pub(crate) const ACTIVITY_DRAWERS_ACTIVITY_ITEM_WITH_FILES_CORNER: f32 = 8.0;
pub(crate) const ACTIVITY_DRAWERS_DOC_OPEN_PILL: f32 = 999.0;
/// A disclosure's opening clip (activity_drawers.rs `opens_inside`): square, its own drawn rect.
pub(crate) const ACTIVITY_DRAWERS_OPENING_CLIP: f32 = 0.0;
pub(crate) const ACTIVITY_DRAWERS_FILE_BADGE_BADGE: f32 = 3.0;
pub(crate) const ACTIVITY_DRAWERS_PLAN_CARD_MARK: f32 = 3.0;
// Existing Electron reference: shell.css:21718-21723.
pub(crate) const ACTIVITY_DRAWERS_PLAN_CARD_MARKER: f32 = 8.0;
pub(crate) const ACTIVITY_DRAWERS_PLAN_CARD_SURFACE: f32 = 10.0;
pub(crate) const ACTIVITY_DRAWERS_REACH_BADGE_BADGE: f32 = 5.0;
pub(crate) const ACTIVITY_DRAWERS_SANDBOX_BADGE_BADGE: f32 = 5.0;
pub(crate) const ADD_CONNECTOR_SECTION_CORNER: f32 = 7.0;
pub(crate) const AGENTS_SECTION_COPY_LINE_CORNER: f32 = 4.0;
/// `.lc-code__lang` border-radius, shell.css:16291: the file viewer's language chip.
pub(crate) const CODE_LANGUAGE_CHIP_CORNER: f32 = 4.0;
pub(crate) const AGENTS_SECTION_NODEJS_MISSING_NOTE_CORNER: f32 = 4.0;
// Existing Electron reference: shell.css:25890–25906.
pub(crate) const AGENTS_SECTION_SECTION_INNER_AGENTS_SETTINGS_LIST: f32 = 12.0;
pub(crate) const AGENTS_SECTION_SECTION_INNER_CORNER: f32 = 6.0;
pub(crate) const AGENTS_SECTION_SECTION_INNER_CORNER_DETAIL: f32 = 4.0;
pub(crate) const AGENTS_SECTION_SECTION_INNER_PILL: f32 = 999.0;
// FirstLaunch's .lc-runtimepanel and .lc-runtimecell, shell.css:6323–6367.
pub(crate) const HOME_RUNTIME_PANEL_EDGE: f32 = 1.0;
pub(crate) const HOME_RUNTIME_PANEL_RADIUS_TOKEN: &str = "radius-card";
pub(crate) const HOME_RUNTIME_CELL_EDGE: f32 = 1.0;
pub(crate) const HOME_RUNTIME_CELL_HEIGHT: f32 = 44.0;
pub(crate) const HOME_RUNTIME_CELL_X: f32 = 14.0;
pub(crate) const HOME_RUNTIME_CELL_Y: f32 = 8.0;
pub(crate) const HOME_RUNTIME_CELL_GAP: f32 = 12.0;
pub(crate) const HOME_RUNTIME_DOT: f32 = 6.0;
pub(crate) const HOME_RUNTIME_NAME_WIDTH: f32 = 128.0; // shell.css:6388–6395.

// Thread's left-ruled .lc-rerun note, shell.css:16494–16505.
pub(crate) const THREAD_FAILURE_NOTE_INDENT: f32 = 36.0;
pub(crate) const THREAD_FAILURE_NOTE_LEFT_PAD: f32 = 10.0;
pub(crate) const THREAD_FAILURE_NOTE_RULE: f32 = 2.0;
// Native wraps the reply column with this extra gutter (messages.rs message_column).
pub(crate) const THREAD_FAILURE_NOTE_GUTTER: f32 = 24.0;
pub(crate) const AGENT_ACCOUNTS_CARD_REMOVE_CONFIRMATION_ASKED: f32 = 8.0;
// Existing Electron reference: shell.css:26194.
pub(crate) const ATTACHMENT_SATELLITE_LABEL: f32 = 9.0;
pub(crate) const BACKGROUND_RUNS_RUN_ROW_BG_DOT: f32 = 3.5;
pub(crate) const BACKUP_SECTION_ACTION_BUTTON_CORNER: f32 = 6.0;
// Existing Electron reference: shell.css:13177–13218.
pub(crate) const BACKUP_SECTION_NETWORK_RECEIPT_PRIVACY_NETWORK_FOLD: f32 = 4.0;
pub(crate) const BENCHMARKS_PANEL_RENDER_ROW_BENCHMARK_METER: f32 = 2.0;
pub(crate) const BENCHMARKS_PANEL_RENDER_ROW_BENCHMARK_SCORE: f32 = 2.0;
pub(crate) const BOOT_SCREEN_BOOT_BEZEL: f32 = 24.0;
pub(crate) const BOOT_SCREEN_BOOT_GLASS: f32 = 12.0;
pub(crate) const BOOT_SCREEN_BOOT_LED: f32 = 2.5;
pub(crate) const BOOT_SCREEN_RUNTIME_ROW_BOOT_DOT: f32 = 3.0;
// Existing Electron reference: shell.css:24689.
pub(crate) const BROWSER_PANEL_HUE_DOT_CORNER: f32 = 3.0;
pub(crate) const CALL_WORDS_CALL_HEAD_CALL_HIDE: f32 = 4.0;
pub(crate) const CALL_WORDS_CALL_HEAD_CALL_LIVE_DOT: f32 = 3.0;
pub(crate) const CALL_WORDS_CALL_HEAD_CALL_WAVE_MARK: f32 = 15.0;
pub(crate) const CALL_WORDS_TODO_PILL_PILL: f32 = 999.0;
// Existing Electron reference: shell.css:26183–26189.
pub(crate) const CANCELLATION_CARD_CARD_STOPPED_DOT: f32 = 3.0;
pub(crate) const CARDS_FOR_MISSION_PEER_THREAD: f32 = 8.0;
pub(crate) const CARD_HANDED_OUT: f32 = 8.0;
pub(crate) const CHANGES_PANEL_CHANGES_ORDER: f32 = 9.0;
pub(crate) const CHANGES_PANEL_DOCUMENT_CHANGE_CORNER: f32 = 3.0;
pub(crate) const CHANGES_PANEL_HEAD_SURFACE: f32 = 7.0;
pub(crate) const CHANGES_PANEL_MORE_MENU_CHANGES_MENU: f32 = 11.0;
pub(crate) const CHANGES_PANEL_MORE_MENU_CORNER: f32 = 7.0;
pub(crate) const CHANGES_PANEL_VERSION_STRIP_BUTTON: f32 = 6.0;
pub(crate) const CHANGES_PANEL_VERSION_STRIP_CORNER: f32 = 6.0;
pub(crate) const CHANGES_PANEL_VIEWER_ACTION_CORNER: f32 = 7.0;
// Existing Electron reference: shell.css:24670–24671.
pub(crate) const CHAT_APPS_SECTION_PAIRING_CODE_CHAT_APP_DIGITS: f32 = 8.0;
// Existing Electron reference: shell.css:24637–24640.
pub(crate) const CHAT_APPS_SECTION_TELEGRAM_QR_PHONE_CODE: f32 = 10.0;
pub(crate) const CHIP_MARK_EL_CHIP_MARK: f32 = 3.5;
pub(crate) const CLAUDE_CLOUD_PANEL_TASK_STATE_CLOUD_TASK_PENDING_DOT: f32 = 3.5;
pub(crate) const COMMAND_PALETTE_ON_COMMAND_PALETTE: f32 = 14.0;
pub(crate) const COMMIT_PANEL_CARD: f32 = 11.0;
pub(crate) const COMPARE_CHART_SCORE_CHART_BENCHMARK_POINT: f32 = 5.0;
pub(crate) const COMPARE_VIEW_COMPARE_JUDGEBADGE: f32 = 999.0;
pub(crate) const COMPARE_VIEW_COMPARE_KEPT: f32 = 6.0;
pub(crate) const COMPARE_VIEW_COMPARE_STATE: f32 = 999.0;
pub(crate) const COMPARE_VIEW_COPY_ANSWER_BUTTON: f32 = 6.0;
pub(crate) const COMPARE_VIEW_CRITERION_INPUT: f32 = 6.0;
// Existing Electron reference: shell.css:18270-18275.
pub(crate) const COMPOSER_POPUP_MENU: f32 = 11.0;
// Existing Electron reference: shell.css:26143–26175.
pub(crate) const CONNECTORS_SECTION_CONNECTOR_ROW_TONE_DOT: f32 = 3.0;
// Existing Electron reference: shell.css:16020-16037.
pub(crate) const CONTEXT_MENU_ROW: f32 = 5.0;
// Existing Electron reference: shell.css:16007,20893.
pub(crate) const CONTEXT_MENU_SURFACE: f32 = 8.0;
// Existing Electron reference: shell.css:25141–25161.
pub(crate) const CONTEXT_RING_CONTROL_CONTEXT_RING_DISC: f32 = 6.0;
pub(crate) const CONTROLS_CHIP_PILL: f32 = 999.0;
pub(crate) const CONTROLS_COMPOSER_BOX_CORNER: f32 = 20.0;
pub(crate) const CONTROLS_COMPOSER_FOOTER_ROW_CORNER: f32 = 6.0;
/// The effort joined to its model, the other half of that chip: shell.css:6715–6721.
pub(crate) const COMPARE_EFFORT_JOINED: [f32; 4] = [0.0, CONTROLS_COMPOSER_FOOTER_ROW_CORNER, CONTROLS_COMPOSER_FOOTER_ROW_CORNER, 0.0];
/// The tick box of a model being picked to compare, `.lc-picker__check`: shell.css:14362–14372.
pub(crate) const COMPARE_PICK_CHECK: f32 = 4.0;
/// One bar of `.lc-effortmeter`: shell.css:6732–6737.
pub(crate) const COMPARE_EFFORT_BAR: f32 = 1.0;
/// A compared model's chip with its effort joined on its right: shell.css:6709–6712 squares that side.
pub(crate) const COMPARE_SLOT_JOINED: [f32; 4] = [CONTROLS_COMPOSER_FOOTER_ROW_CORNER, 0.0, 0.0, CONTROLS_COMPOSER_FOOTER_ROW_CORNER];
pub(crate) const CONTROLS_COMPOSER_ROUTE_CHIP_MODEL_CHIP_FREE: f32 = 4.0;
// Existing Electron reference: shell.css:10705–10795.
pub(crate) const CONTROLS_DIALOG_SURFACE: f32 = 14.0;
pub(crate) const CONTROLS_SEND_CIRCLE_PILL: f32 = 999.0;
pub(crate) const CONTROLS_SWITCH_KNOB: f32 = 7.0;
pub(crate) const CONTROLS_SWITCH_TRACK: f32 = 999.0;
/// Empty-screen glyph tile (shell.css:11575–11584).
pub(crate) const BOARD_EMPTY_TILE: f32 = 12.0;
pub(crate) const CONVERSATION_BOARD_BOARD_COLUMN_TITLE: f32 = 3.5;
pub(crate) const CONVERSATION_BOARD_CONV_CARD_TILE: f32 = 10.0;
pub(crate) const DECISION_CARD_CARD_CORNER: f32 = 5.0;
pub(crate) const DIFF_NOTES_UI_ROW_EXTRAS_CORNER: f32 = 6.0;
pub(crate) const DIFF_NOTES_UI_ROW_EXTRAS_DIFF_NOTE_ADD: f32 = 4.0;
pub(crate) const DIFF_NOTES_UI_SENT_NOTES_CORNER: f32 = 4.0;
pub(crate) const DIFF_NOTES_UI_TILE_PILL: f32 = 999.0;
pub(crate) const DIFF_VIEW_CODE_ROW_CORNER: f32 = 2.0;
/// A removed line's hatch is cut square at its own row.
pub(crate) const DIFF_VIEW_EDGE_CLIP: f32 = 0.0;
pub(crate) const EDIT_MESSAGE_LINE_EDIT_LINE: f32 = 9.0;
// Existing Electron reference: shell.css:18330–18340.
pub(crate) const EFFORT_SLIDER_EFFORT_PANEL_EFFORT_WHAT: f32 = 8.0;
pub(crate) const EFFORT_SLIDER_EFFORT_PANEL_MARK: f32 = 1.0;
pub(crate) const EXCHANGE_STRIP_MARK: f32 = 3.0;
pub(crate) const FACES_TILE_CORNER: f32 = 10.0;
// Existing Electron reference: shell.css:20560–20570.
pub(crate) const FEEDBACK_DIALOG_CONVERSATION_CHECKBOX_BOX: f32 = 2.0;
// `.lc-diagnostic__action`, shell.css:10630–10642.
pub(crate) const FREE_OFFER_NOTE_PRESS_HEIGHT: f32 = 26.0;
pub(crate) const FREE_OFFER_NOTE_PRESS_PILL: f32 = 999.0;
// Existing Electron reference: shell.css:20635–20687.
pub(crate) const GROUP_SETTINGS_DIALOG_GROUP_SETTINGS_ROUTE_DOT: f32 = 3.0;
pub(crate) const HANDED_FILES_PILL: f32 = 999.0;
pub(crate) const HANDED_OUT_CHIP_CORNER: f32 = 4.0;
pub(crate) const HANDOFF_DIVIDER_COMPOSER_OMISSIONS_HANDOFF_OMISSIONS: f32 = 6.0;
pub(crate) const HOME_PANEL_CHIP_BUTTON_PILL: f32 = 50.0;
pub(crate) const HOME_PANEL_COVER_GLASS: f32 = 10.0;
pub(crate) const HOME_PANEL_COVER_HOME_COVER_GLASS: f32 = 10.0;
pub(crate) const HOME_PANEL_COVER_MACHINE: f32 = 18.0;
pub(crate) const HOME_PANEL_HOME_TEAM_CARD_EYE: f32 = 6.0;
// Existing Electron reference: shell.css:6112–6114.
pub(crate) const HOME_PANEL_SPLASH_WHATS_NEW_SPLASH: f32 = 14.0;
pub(crate) const HOME_PANEL_STATE_PILL_HOME_CARD_STATE_DOT: f32 = 3.0;
pub(crate) const HOME_PANEL_STATE_PILL_PILL: f32 = 999.0;
pub(crate) const IMPORT_DIALOG_VIEW_AT_IMPORT_DIALOG_LIST: f32 = 8.0;
pub(crate) const INSPECTOR_PANEL_BUTTON: f32 = 6.0;
pub(crate) const INSPECTOR_PANEL_INSPECTOR_PERMISSIONS: f32 = 9.0;
pub(crate) const INSPECTOR_PANEL_INSPECTOR_RECOVERY: f32 = 6.0;
pub(crate) const INSPECTOR_PANEL_SIGNAL_RAIL_INSPECTOR_EVENT_LINE: f32 = 3.5;
pub(crate) const JUMP_TO_BOTTOM_THINKING_DOTS_MARK: f32 = 2.0;
pub(crate) const JUMP_TO_BOTTOM_TILE: f32 = 15.0;
pub(crate) const KEYBOARD_SHEET_CAPS_CORNER: f32 = 6.0;
pub(crate) const KEYBOARD_SHEET_VIEW_ON_CORNER: f32 = 14.0;
pub(crate) const LOOK_PICKER_SEGMENT_EL: f32 = 7.0;
pub(crate) const LOOK_PICKER_SWATCHES_TEAM_HUES: f32 = 12.0;
// Existing Electron reference: shell.css:26086-26094.
pub(crate) const MEMORY_SECTION_CARD: f32 = 12.0;
pub(crate) const MESSAGES_LIVE_PLAN_CARD: f32 = 8.0;
pub(crate) const MESSAGES_MESSAGE_COLUMN_CORNER: f32 = 10.0;
pub(crate) const MESSAGES_PLAN_PEEK_LIVE_STEP_PEEK_WORDS: f32 = 999.0;
pub(crate) const MESSAGES_SAID_MID_TURN_CORNER: f32 = 10.0;
pub(crate) const MESSAGES_SENT_FILES_ROW_PILL: f32 = 999.0;
pub(crate) const MISSIONS_SCREEN_MISSIONS_ROWS: f32 = 12.0;
pub(crate) const MISSIONS_SCREEN_MISSION_ROW_MISSIONS: f32 = 3.5;
pub(crate) const MISSIONS_SCREEN_MISSION_ROW_MISSIONS_PICK: f32 = 3.0;
pub(crate) const NOTICED_ROWS_ROW_CORNER: f32 = 8.0;
pub(crate) const PDF_PAGES_UI_CARD_PDF_CARD: f32 = 3.0;
pub(crate) const PEOPLE_PANEL_ACCOUNT_ROW_CORNER: f32 = 6.0;
pub(crate) const PEOPLE_PANEL_EDIT_FORM_DIALOG: f32 = 14.0;
pub(crate) const PEOPLE_PANEL_EDIT_FORM_SURFACE: f32 = 9.0;
pub(crate) const PEOPLE_PANEL_ROLE_SECTION_TEAM_ROLE: f32 = 9.0;
pub(crate) const PEOPLE_PANEL_SAVED_APPROVALS: f32 = 12.0;
pub(crate) const PEOPLE_PANEL_SAVED_APPROVALS_DOT: f32 = 3.0;
// Electron shell.css:22291, the pictured card rather than its enclosing dialog.
pub(crate) const PEOPLE_PANEL_SHARE_CARD_BOX_EL: f32 = 16.0;
pub(crate) const PEOPLE_PANEL_TEAM_CARD_TEAM_MODE: f32 = 999.0;
pub(crate) const PEOPLE_PANEL_TEAM_GRID_TEAM_SECTION: f32 = 3.5;
// Existing Electron reference: shell.css:15908–15934.
pub(crate) const PEOPLE_PANEL_TEAM_MISSION_BUTTON_DOT: f32 = 3.0;
// Existing Electron reference: shell.css:12150–12183.
pub(crate) const PEOPLE_PANEL_TEAM_NEW_PLUS: f32 = 9.0;
pub(crate) const PET_PICKS_PICTURE_TEAM_PET_PLACEHOLDER: f32 = 11.0;
pub(crate) const PET_PICKS_ROW_OF_PETS_CORNER: f32 = 8.0;
pub(crate) const PET_PICKS_ROW_OF_PETS_TEAM_PET_TICK: f32 = 8.0;
pub(crate) const PHONE_SECTION_QR_PHONE_CODE: f32 = 10.0;
pub(crate) const PROJECT_FOLDER_SETTINGS_NUMERIC_CHOICE_CELL: f32 = 7.0;
// Existing Electron reference: shell.css:26156–26189.
pub(crate) const PROJECT_FOLDER_SETTINGS_TAG_CORNER: f32 = 3.0;
pub(crate) const PROMPT_RAIL_MARK: f32 = 7.0;
pub(crate) const PULL_REQUEST_CHIP_CHIP_PR_CHIP_STATE: f32 = 3.0;
#[cfg(test)]
pub(crate) const PULL_REQUEST_CHIP_ISSUE_LINK_CHIP: f32 = 999.0;
#[cfg(test)]
pub(crate) const PULL_REQUEST_CHIP_ISSUE_LINK_CHIP_ISSUE_LINK_STATE: f32 = 3.0;
#[cfg(test)]
pub(crate) const PULL_REQUEST_CHIP_PULL_LINK_CHIP_PR_LINK_CHIP: f32 = 999.0;
#[cfg(test)]
pub(crate) const PULL_REQUEST_CHIP_PULL_LINK_CHIP_PR_LINK_MARK: f32 = 3.0;
pub(crate) const QUESTION_CARD_QUESTION_FIELDS_LINE: f32 = 6.0;
pub(crate) const QUICK_CORNER: f32 = 10.0;
pub(crate) const QUICK_PANEL: f32 = 16.0;
pub(crate) const QUICK_TILE: f32 = 11.0;
pub(crate) const QUIT_GUARD_DIALOG_CORNER: f32 = 10.0;
pub(crate) const RAIL_CORNER: f32 = 9.0;
pub(crate) const RAIL_CORNER_BG_RAISED_2: f32 = 7.0;
pub(crate) const RAIL_FLYOUT_CONVERSATION_ROW: f32 = 7.0;
pub(crate) const RAIL_FLYOUT_CORNER: f32 = 4.0;
pub(crate) const RAIL_FLYOUT_DESTINATION_ROW: f32 = 7.0;
pub(crate) const RAIL_FLYOUT_MARK: f32 = 3.0;
pub(crate) const RAIL_FLYOUT_RAIL_FLYOUT: f32 = 12.0;
pub(crate) const RAIL_HOME_BUTTON: f32 = 7.0;
pub(crate) const RAIL_MARK: f32 = 1.0;
pub(crate) const RAIL_NEEDS_YOU_ROW: f32 = 7.0;
pub(crate) const RAIL_PLACE_CORNER: f32 = 7.0;
// Existing Electron reference: shell.css:21845–21875.
pub(crate) const REFERENCE_CHIPS_PICKER_BUTTON_PILL: f32 = 50.0;
// Existing Electron reference: shell.css:25876–25892.
pub(crate) const REMOTE_CONTROL_CARD_SECTION_REMOTE_CONTROL: f32 = 12.0;
// Existing Electron reference: shell.css:25607–25622.
pub(crate) const REMOTE_MCP_CARD_IN_DOOR_BOX_REMOTE_MCP_DOOR_BOX: f32 = 12.0;
// `.lc-replypage__tab` (shell.css:23155-23165).
pub(crate) const REPLY_ACTIONS_REPLY_MARKDOWN_DIAGRAM_MODE_TAB: f32 = 6.0;
/// `.lc-replypage__tabs` (shell.css:23147-23153).
pub(crate) const REPLY_DIAGRAM_TAB_TRACK: f32 = 8.0;
/// The drawing's stage is square: its frame's own corners round it.
pub(crate) const REPLY_DIAGRAM_STAGE: f32 = 0.0;
pub(crate) const REPLY_ACTIONS_REPLY_STYLE_OVERLAY: f32 = 8.0;
pub(crate) const REPLY_ACTIONS_STATUS_STRIP_CORNER: f32 = 3.0;
// Existing Electron reference: shell.css:21020–21057.
pub(crate) const REVIEW_CHANGES_EL: f32 = 6.0;
// Existing Electron reference: shell.css:20978–20998.
pub(crate) const REVIEW_CHANGES_LAND_CARD_CARD: f32 = 8.0;
pub(crate) const REVIEW_CHANGES_NOTE_SURFACE: f32 = 8.0;
pub(crate) const ROOM_SCREEN_VIEW_ANSWER_CARD_ROOM_ANSWER: f32 = 8.0;
pub(crate) const ROOM_SCREEN_VIEW_COMPOSER_CORNER: f32 = 6.0;
pub(crate) const ROOM_SCREEN_VIEW_COMPOSER_INPUT_ROW: f32 = 10.0;
pub(crate) const ROOM_SCREEN_VIEW_COMPOSER_ROOM_MENTION_POPUP: f32 = 8.0;
pub(crate) const ROOM_SCREEN_VIEW_POST_ROOM_POST: f32 = 10.0;
pub(crate) const ROOM_SCREEN_VIEW_POST_ROOM_POST_WAITING: f32 = 6.0;
pub(crate) const ROOM_SCREEN_VIEW_ROOM_ROOM_EMPTY_POSTS: f32 = 8.0;
pub(crate) const ROOM_SCREEN_VIEW_ROOM_ROOM_RENAME_INPUT: f32 = 6.0;
pub(crate) const ROOM_SCREEN_VIEW_ROOM_ROOM_SIDE_BY_SIDE: f32 = 6.0;
pub(crate) const ROOM_SCREEN_VIEW_TASK_BOARD_ROOM_TASKS: f32 = 8.0;
pub(crate) const ROOM_SCREEN_VIEW_TASK_BOARD_ROOM_TASK_ADD_INPUT: f32 = 6.0;
pub(crate) const ROOM_SCREEN_VIEW_TASK_ROW_ROOM_TASK_ACTIONS: f32 = 6.0;
pub(crate) const ROUTINES_PANEL_HOOK_LINK_ROUTINE_HOOK_SECTION: f32 = 6.0;
pub(crate) const ROUTINES_PANEL_INPUTS_EDITOR_ITEM: f32 = 6.0;
pub(crate) const RUNTIME_COMMANDS_UI_AUTO_COMPACT_SECTION_AUTO_COMPACT_RECOMMENDED: f32 = 999.0;
// Existing Electron reference: shell.css:18270–18275.
pub(crate) const RUNTIME_COMMANDS_UI_MENU_CONTEXT_RING_MENU: f32 = 11.0;
pub(crate) const SAVE_RECORD_DIALOG: f32 = 12.0;
pub(crate) const SCOUT_CARDS_HOME_SECTION_MODEL_NOTICE: f32 = 8.0;
pub(crate) const SCOUT_CARDS_HOME_SECTION_WATCHING_RECEIPT: f32 = 8.0;
pub(crate) const SCOUT_CARDS_INVITE_DIALOG_CORNER: f32 = 12.0;
pub(crate) const SCOUT_CARDS_INVITE_TEAM_TILE_CORNER: f32 = 10.0;
pub(crate) const SCOUT_CARDS_INVITE_TEAM_TILE_DISMISS_BTN: f32 = 6.0;
/// Scout cards emit ordinary .lc-status pills (shell.css:8235–8242 at 3f8b2e0b2).
pub(crate) const SCOUT_CARDS_RENDER_CARD_ACTION_CHIP: f32 = 999.0;
pub(crate) const SCOUT_CARDS_RENDER_CARD_CORNER: f32 = 8.0;
pub(crate) const SCOUT_CARDS_RENDER_CARD_POST_BOX: f32 = 8.0;
pub(crate) const SCOUT_CARDS_RENDER_CARD_QUOTATION: f32 = 6.0;
pub(crate) const SCOUT_CARDS_RENDER_CARD_SCOUT_POST_INPUT: f32 = 6.0;
pub(crate) const SCOUT_CARDS_RENDER_FIX_LINE_BOX_EL: f32 = 6.0;
pub(crate) const SCOUT_SETTING_SCOUT_SAW_SECTION_ITEM: f32 = 6.0;
pub(crate) const SEGMENTED_CONTROL_CHOICE: f32 = 7.0;
// Existing Electron reference: shell.css:3608–3618.
pub(crate) const SEGMENTED_CONTROL_TRACK: f32 = 9.0;
pub(crate) const SEND_STOP_MARK: f32 = 3.0;
pub(crate) const SETTINGS_COMPONENTS_SELECT_MENU_SURFACE: f32 = 11.0;
// Existing Electron reference: shell.css:25606–25623.
pub(crate) const SETTINGS_COMPONENTS_SETTINGS_BOX_CORNER: f32 = 12.0;
// The measured 4px UA list disc in organizationPolicy.tsx:30.
pub(crate) const ORGANIZATION_POLICY_LIST_MARKER: f32 = 2.0;
// Existing Electron reference: shell.css:25620–25624.
pub(crate) const SETTINGS_PANEL_BETWEEN_TEAMMATES_SETTINGS_RELAY_BOX: f32 = 12.0;
pub(crate) const SETTINGS_PANEL_BETWEEN_TEAMMATES_SETTINGS_RELAY_CAP: f32 = 7.0;
pub(crate) const SETTINGS_PANEL_BY_HAND_FOLD_BUTTON: f32 = 4.0;
pub(crate) const SETTINGS_PANEL_CARRY_POLICY_MORE_POLICIES: f32 = 3.0;
// Existing Electron reference: shell.css:13096–13123.
pub(crate) const SETTINGS_PANEL_FACE_LEGEND_BUTTON: f32 = 8.0;
// Existing Electron reference: shell.css:5974–5988.
pub(crate) const SETTINGS_PANEL_SETTINGS_NAV: f32 = 9.0;
pub(crate) const SETUP_CARD: f32 = 14.0;
pub(crate) const SHEET_VIEW_SHEET_PILL: f32 = 999.0;
pub(crate) const SIDEBAR_CLEAR_BUTTON: f32 = 7.0;
pub(crate) const SIDEBAR_CONVERSATION_ROW: f32 = 7.0;
pub(crate) const SIDEBAR_CORNER: f32 = 8.0;
pub(crate) const SIDEBAR_FACES_STRIP_MARK: f32 = 3.0;
pub(crate) const SIDEBAR_FACES_STRIP_TEAMMATE: f32 = 7.0;
pub(crate) const SIDEBAR_FOOTER_ROW: f32 = 7.0;
pub(crate) const SIDEBAR_FOOTER_SIDEBAR_READY_DOT: f32 = 3.0;
pub(crate) const SIDEBAR_GROUP_MENU: f32 = 4.0;
pub(crate) const SIDEBAR_GROUP_MENU_PANEL: f32 = 8.0;
pub(crate) const SIDEBAR_MISSION_ROW_CONVERSATION_RUNTIME: f32 = 4.0;
pub(crate) const SIDEBAR_PLACE_ROW: f32 = 7.0;
pub(crate) const SIDEBAR_ROOMS_ROOM_ROW_CORNER: f32 = 8.0;
pub(crate) const SIDEBAR_SIDEBAR_HEAD_SIDEBAR_HOME_BUTTON: f32 = 6.0;
pub(crate) const SIDEBAR_TEAM_FACE_TILE: f32 = 7.0;
pub(crate) const SIDEBAR_VS_BADGE: f32 = 4.0;
pub(crate) const SIDE_CHAT_RENDER_PANEL_BTN: f32 = 999.0;
pub(crate) const SIDE_CHAT_RENDER_PANEL_CARD: f32 = 8.0;
pub(crate) const SIDE_CHAT_RENDER_PANEL_CORNER: f32 = 8.0;
pub(crate) const SIDE_CHAT_RENDER_PANEL_CORNER_BG_RAISED: f32 = 10.0;
pub(crate) const SIDE_CHAT_RENDER_PANEL_SIDE_CHAT_STOP: f32 = 999.0;
pub(crate) const SIDE_CHAT_RENDER_PANEL_SIDE_CHAT_STOP_SQUARE: f32 = 2.0;
pub(crate) const SIDE_CHAT_SELECTION_ASK_CHIP_SELECTION_ASK: f32 = 999.0;
pub(crate) const SKILLS_FROM_GITHUB_LOOK_BOX_SURFACE: f32 = 8.0;
pub(crate) const SKILLS_FROM_GITHUB_SECTION_LIST: f32 = 10.0;
pub(crate) const SKILLS_FROM_GITHUB_SKILL_ROW_CHECK: f32 = 3.0;
pub(crate) const SKILLS_FROM_GITHUB_SKILL_ROW_SURFACE: f32 = 7.0;
pub(crate) const STEP_PICTURES_CARD_PICTURE: f32 = 4.0; // shell.css:23404
/// A closed step line's preview inside its one-point frame, so the two curves run together.
pub(crate) const STEP_PICTURES_SMALL_INNER: f32 = STEP_PICTURES_CARD_PICTURE - 1.0;
pub(crate) const STEP_PICTURES_REPLY_LINK_STRIP_FRAME: f32 = 6.0;
pub(crate) const TERMINAL_PANEL_VIEW_IN_TERMINAL_SCREEN: f32 = 0.0;
pub(crate) const THREAD_VIEW_ATTACHMENT_CHIP: f32 = 4.0;
pub(crate) const THREAD_VIEW_COMPLETION_ITEM: f32 = 6.0;
pub(crate) const THREAD_VIEW_COMPLETION_MENU: f32 = 9.0;
pub(crate) const THREAD_VIEW_COMPOSER_NOTE: f32 = 9.0;
pub(crate) const COMPOSER_TAGGED_CHIP: f32 = 999.0;
pub(crate) const THREAD_VIEW_MODEL_PICKER_MODEL_MENU: f32 = 4.0;
pub(crate) const THREAD_VIEW_REPLACEMENT_MODEL_BUTTON: f32 = 6.0;
pub(crate) const THREAD_VIEW_THREAD_VIEW_WITH_LAYOUT_APP_QUEUED: f32 = 9.0;
pub(crate) const THREAD_VIEW_THREAD_VIEW_WITH_LAYOUT_MODEL_CHIP_DOT: f32 = 2.5;
pub(crate) const THREAD_VIEW_THREAD_VIEW_WITH_LAYOUT_QUEUED: f32 = 9.0;
pub(crate) const THREAD_VIEW_THREAD_VIEW_WITH_LAYOUT_RETRY: f32 = 8.0;
pub(crate) const TUNE_TEAMMATE_TUNE_ASK: f32 = 8.0;
pub(crate) const TUNE_TEAMMATE_TUNE_CLOSE: f32 = 8.0;
pub(crate) const TUNE_TEAMMATE_TUNE_CURRENT_INPUT: f32 = 8.0;
pub(crate) const TUNE_TEAMMATE_TUNE_KNOW_INPUT: f32 = 8.0;
// Existing Electron reference: shell.css:10705–10735.
pub(crate) const TUNE_TEAMMATE_TUNE_MODAL: f32 = 14.0;
pub(crate) const TUNE_TEAMMATE_TUNE_WORK_INPUT: f32 = 8.0;
pub(crate) const USAGE_LINE_LINE_SPARK: f32 = 1.0;
pub(crate) const USAGE_METER_FILL: f32 = 2.0;
pub(crate) const USAGE_METER_TRACK: f32 = 2.0;
// shell.css:24234–24240 (Usage heat cell, including today's outside ring).
pub(crate) const USAGE_PANEL_HEATMAP_MONTHS: f32 = 3.0;
pub(crate) const USAGE_PANEL_PLAN_METER_CORNER: f32 = 3.0; // shell.css:24126
/// The rounded Models share track and its fill (shell.css:24389–24401).
pub(crate) const USAGE_MODEL_SHARE_RADIUS: f32 = 3.0;
// The usage dialog's interior clip: its 14px corner (shell.css:10713) inside the 1px dialog edge.
pub(crate) const USAGE_PANEL_DIALOG_CLIP: f32 = CONTROLS_DIALOG_SURFACE - 1.0;
pub(crate) const VOICE_PANEL_CONNECTOR_CARDS_VOICE_QUESTION: f32 = 8.0;
// shell.css:23661, .lc-voice__ask and .lc-voice__message.
pub(crate) const VOICE_PANEL_NOTICES_VOICE_CONSENT: f32 = 12.0;
// Existing Electron reference: shell.css:26142–26175.
// Chromium's <summary> focus outline, captured against shell.css:12515–12518.
pub(crate) const STOP_SUMMARY_FOCUS_CORNER: f32 = 2.0;
pub(crate) const WHAT_LOCUST_CAN_STOP_UI_DETAILS_STOPS: f32 = 3.0;
pub(crate) const WINDOW_GLASS_PANE: f32 = 16.0;

// Native macOS Quick Ask window chrome.
pub(crate) const QUICK_ASK_NATIVE_WINDOW: f32 = 16.0;

// Code Buddy, the floating companion (buddy_view.rs). Rust-only: no Electron surface, so these keep its drawn values.
pub(crate) const BUDDY_ROW_OPEN_CORNER: f32 = 14.0;
/// The bubble's Open capsule sits this much shorter than the bubble.
pub(crate) const BUDDY_OPEN_INSET: f32 = 12.0;
pub(crate) const BUDDY_CARD_CORNER: f32 = 20.0;
pub(crate) const BUDDY_CARD_WHAT_CORNER: f32 = 8.0;
pub(crate) const BUDDY_PANEL_CORNER: f32 = 14.0;
pub(crate) const BUDDY_GLASS_PANEL_CORNER: f32 = 18.0;
pub(crate) const BUDDY_STATE_DOT: f32 = 8.0;
pub(crate) const BUDDY_SETUP_ROW_CORNER: f32 = 8.0;
pub(crate) const BUDDY_PLAIN_BUTTON_CORNER: f32 = 8.0;

/// CompareBenchmark run pills: Electron shell.css:14844–14856 at 3f8b2e0b2.
pub const BENCHMARK_RUN_PILL: f32 = 999.0;

// shell.css:15110–15115: the fixed comparison feet clip the sideways-moving tracks.
pub(crate) const COMPARE_FEET_CLIP: f32 = 0.0;

/// A scorecard vote dot is a disc (Electron shell.css:14650–14655).
pub(crate) const COMPARE_VOTE_DOT: f32 = 3.0;

/// Square overflow clip on the CLI inventory (Electron shell.css:2919–2926).
pub(crate) const CLI_ARTIFACTS_OVERFLOW_CLIP: f32 = 0.0;

/// StarterList's Compare control, shell.css:6610–6622.
pub(crate) const HOME_STARTER_COMPARE_CORNER: f32 = 999.0;

/// Browser live activity pip, Electron shell.css:470–475, BrowserPanel.tsx:394.
pub(crate) const BROWSER_ACTIVITY_DOT: f32 = 6.0;

/// PdfPages.tsx paper and waiting surface; Electron shell.css:24514–24521.
pub(crate) const PDF_VIEWER_PAGE: f32 = 4.0;

/// Rooms and Routines in the sidebar's row of places are square, so the line on their left stays straight
/// (`.lc-sidebar__places button + button`, Electron shell.css:9584).
pub(crate) const SIDEBAR_PLACE_AFTER_A_LINE: f32 = 0.0;
