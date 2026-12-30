//! Locust's engine: everything the app does that is not drawing. It must never depend on the UI toolkit;
//! `cargo tree -p locust-core` shows no Rune.

pub mod about_you;
pub mod agents;
pub mod buddy;
pub mod discovery_service;
pub mod runtime_facts;
pub mod path_title;
pub mod antigravity_cascade;
pub mod antigravity_host;
pub mod antigravity_mission;
pub mod antigravity_usage;
pub mod approval;
pub mod approval_patch;
#[cfg(test)]
mod approval_patch_content_tests;
#[cfg(test)]
mod status_case_tests;
pub mod approval_record_note;
pub mod mode_facts;
pub mod composer_mode;
pub mod approval_rule_store;
pub mod approval_rules;
pub mod attachments;
pub mod attachments_for_run;
pub mod attention;
pub mod away;
#[cfg(test)]
mod away_when_tests;
pub mod benchmark;
pub mod browser;
pub mod browser_point;
pub mod browser_tools;
#[cfg(all(test, unix))]
#[path = "runtime/copilot_browser_grid_tests.rs"]
mod copilot_browser_grid_tests;
pub mod call_log;
pub mod carry_on;
pub mod chat_apps;
pub mod chat_discord;
pub mod chat_discord_fmt;
pub mod chat_host;
pub mod chat_http;
pub mod chat_link;
pub mod ledger_failure;
pub mod setup_notes;
pub mod chat_slack;
pub mod chat_slack_fmt;
mod chat_sleep;
pub mod chat_telegram;
pub mod chat_telegram_fmt;
#[cfg(test)]
mod chat_link_tests;
#[cfg(test)]
mod stores_fail_closed_tests;
#[cfg(test)]
mod saved_files_tests;
#[cfg(test)]
mod git_output_tests;
pub mod claude_app;
pub mod claude_background;
#[cfg(all(test, unix))]
#[path = "runtime/claude_host_grid_tests.rs"]
mod claude_host_grid_tests;
pub mod claude_cloud;
pub mod cloud_computer;
pub mod cloud_service;
pub mod cloud_tasks;
pub mod cloud_task_service;
pub mod cloud_turns;
pub mod cloud_turn_dispatch;
pub mod cloud_watch;
pub mod locust_link;
pub mod reply_page;
pub mod restored_folders;
pub mod runtime_artifacts;
pub mod runtime_setup;
pub mod remote_control;
pub mod remote_mcp;
pub mod agent_accounts;
pub mod agent_install;
pub mod teammate_keys;
pub mod text_files;
pub mod undone_note;
pub mod updates;
pub mod update_signature;
pub mod tool_fold;
pub mod turn_foot;
pub mod step_pictures;
pub mod reply_pictures;
pub mod speech_runs;
#[cfg(test)]
mod thinking_dots_tests;
#[cfg(test)]
mod model_limit_bar_tests;
#[cfg(test)]
mod thin_parts_tests;
#[cfg(test)]
mod first_hour_tests;
pub mod mcp_names;
pub mod usage_words;
pub mod agent_card;
pub mod path_words;
pub mod edit_earlier;
pub mod agent_updates;
pub mod published_links;
pub mod workroom;
pub mod peer_share;
pub mod briefing;
pub mod peer_exchange;
pub mod acp_agent;
pub mod acp_agents;
pub mod acp_capabilities;
pub mod cancellation;
pub mod cursor_config;
pub mod cursor_config_allow;
pub mod cursor_ignore;
pub mod own_models;
pub mod opencode_acp_models;
pub mod opencode_first_start;
pub mod opencode_skill_paths;
pub mod skill_library;
#[cfg(test)]
mod skill_row_tests;
pub mod endpoint_test;
pub mod changes;
#[cfg(test)]
mod changes_git_listed_tests;
pub mod document_change;
pub mod file_versions;
pub mod checkpoints;
pub mod checkpoint_reader;
pub mod command_guard;
pub mod command_plain;
pub mod command_reach;
pub mod commit_draft;
pub mod conversation_names;
pub mod panel_runs;
pub mod compare;
pub mod compare_chart;
pub mod compare_copies;
pub mod compare_judge;
pub mod compare_reruns;
pub mod compare_score;
pub mod compact_now;
pub mod auto_compact;
pub mod connector_add;
pub mod connector_reader;
pub mod connectors_off;
#[cfg(test)]
mod free_start_tests;
pub mod context_usage;
pub mod claude_context;
pub mod desk;
pub mod desk_actions;
pub mod desk_recovery;
pub mod desk_project;
pub mod desk_team;
pub mod desk_team_extra;
pub mod desk_local_extras;
pub mod desk_compare;
pub mod desk_cloud;
pub mod desk_maker_cloud;
#[cfg(test)]
mod desk_access_tests;
#[cfg(test)]
mod desk_decided_tests;
#[cfg(test)]
mod desk_settings_tests;
pub mod desk_host;
pub mod desk_history;
pub mod desk_live;
pub mod desk_reads;
mod voice_desk;
#[cfg(test)]
mod desk_host_tests;
pub mod desk_page;
#[cfg(test)]
mod desk_page_tests;
pub mod desk_snapshot;
#[cfg(test)]
mod desk_snapshot_tests;
pub mod disk_observation;
pub mod cli_client;
pub mod cli_sessions;
pub mod desktop_open;
pub mod door;
pub mod door_cloud;
pub mod door_tools;
pub mod mid_turn;
pub mod app_queue;
pub mod door_routines;
pub mod edit_check;
pub mod engine;
pub mod engine_api;
mod quit_receipt;
pub mod engine_process;
pub mod folder_commit;
pub mod diff_notes;
pub mod folders;
pub mod folder_line;
pub mod github_account;
pub mod github_issues;
pub mod home_cover;
pub mod home_folder;
pub mod live_sound;
pub mod cover_script;
pub mod home_team_state;
pub mod home_order;
pub mod groups;
pub mod hand_off;
pub mod history_cache;
pub mod image_files;
pub mod inspector;
pub mod installed_editors;
pub mod interview;
pub mod invariants;
pub mod judge_choices;
pub mod keep_awake;
pub mod kilo_models;
pub mod ledger;
pub mod ledger_fit;
pub mod ledger_write;
pub mod history_check;
// Soak tests spawn Unix-socket engine servers and signal them with libc.
#[cfg(all(test, unix))]
mod soak_tests;
pub mod long_answer_batch;
pub mod limits;
pub mod linux_install;
pub mod login_item;
pub mod mac_self_update;
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub mod update_exchange;
#[cfg(all(test, target_os = "macos"))]
mod bundle_mac_tests;
pub mod mission_export;
pub mod models;
pub mod model_lists;
pub mod named_files;
pub mod file_authority;
pub mod desk_files;
pub mod named_folder;
pub mod npm_check;
pub(crate) mod never_words;
pub mod native;
pub mod org_policy;
pub mod office;
pub mod own_command;
pub mod own_commands;
/// Conversations Electron starts while this app runs, told to the window like its own starts (ask 78).
mod other_app_starts;
pub mod page_preview;
pub mod page_still;
pub mod page_wheel;
pub mod pdf;
pub mod pdf_text;
pub mod people;
#[cfg(test)]
mod teammate_store_tests;
pub mod phone_alerts;
pub mod phone_alert_owner;
pub mod phone_anywhere;
#[cfg(test)]
mod phone_anywhere_tests;
pub mod phone_calls;
pub mod phone_host;
pub mod phone_page;
pub mod phone_server;
pub mod relay_crypto;
pub mod scout_away;
#[cfg(test)]
mod scout_away_tests;
pub mod web_push;
#[cfg(test)]
mod web_push_tests;
pub mod png_text;
pub mod profile_backup;
pub mod profile_sync;
#[cfg(test)]
mod profile_sync_tests;
pub mod your_account;
#[cfg(test)]
mod your_account_tests;
pub mod protocol_tags;
pub(crate) mod quiet_listener;
pub mod pull_requests;
pub mod qr;
pub mod question_keys;
pub mod quit_guard;
pub mod ran_on;
pub mod recovery;
pub mod references;
pub mod relay;
pub mod relay_socket;
pub mod build_info;
pub mod report_problem;
pub mod diagnostic_log;
pub mod window_run;
pub mod room_exchange;
pub mod room_history;
pub mod room_store;
pub mod room_task;
pub mod room_tasks;
pub mod rooms;
pub mod roster_dropped;
pub mod retention;
pub mod route_at_start;
pub mod routine_copy;
pub mod routine_file;
pub mod routine_files;
pub mod routine_hooks;
pub mod routine_host;
pub mod review_brief;
pub mod review_menu;
pub mod call_todos;
pub mod routine_draft;
pub mod routine_inputs;
pub mod routine_io;
pub mod routine_recovery;
pub mod routine_runner;
pub mod routine_templates;
pub mod routines;
pub mod run_cli;
pub mod run_end;
pub mod runtime;
pub mod runtime_commands;
pub mod runtime_terminal;
pub mod scout;
pub mod machine_words;
pub mod secrets;
pub mod session_import;
pub mod session_lock;
pub mod shell_path;
pub(crate) mod sed_words;
pub mod shell_words;
#[cfg(test)]
mod shell_wrapper_tests;
pub mod provider_error;
pub mod failure_words;
pub mod brief_sessions;
pub mod memory_file;
pub mod memory_recall;
pub mod memory_tidy;
pub mod codex_failure;
pub mod side_question;
pub mod skill_runtimes;
pub mod skills;
pub mod spend;
pub mod stop_press;
pub mod store;
#[cfg(windows)]
pub(crate) mod store_windows;
#[cfg(any(windows,test))]
mod store_windows_rules;
#[cfg(all(test, windows))]
mod store_windows_tests;
mod shared_write;
#[cfg(test)]
mod shared_write_tests;
pub mod team_card;
pub mod teammate_setup;
pub mod teammate_skills;
pub mod terminal;
pub mod time_marker;
#[cfg(test)]
mod clock_tests;
#[cfg(test)]
mod rail_clock_tests;
pub mod trash;
pub mod tune;
pub mod tune_lesson_store;
#[cfg(any(test, feature = "test-hooks"))]
pub mod test_isolation;
pub mod usage;
pub mod walkthrough;
pub mod what_locust_can_stop;
pub mod usage_ledger;
pub mod workspace_settings;
pub mod worktrees;

#[cfg(test)]
#[path = "helper_calls_tests.rs"]
mod helper_calls_tests;

pub mod thread_view;

pub mod command_outcomes;

pub mod activity_summary;

pub mod activity_entries;
#[cfg(test)]
mod tool_words_tests;
#[cfg(test)]
mod tool_vocabulary_tests;
pub mod activity_trace;
pub mod conversation_turns;
pub mod tagging;

pub mod peer_thread;

pub mod signal_rail;

#[cfg(test)]
mod assistant_text_tests;

#[cfg(test)]
mod changed_file_tests;
#[cfg(test)]
mod copilot_effort_levels_tests;

#[cfg(test)]
mod typed_prompt_tests;

#[cfg(test)]
mod handoff_brief_tests;

#[cfg(test)]
mod leave_out_brief_tests;

#[cfg(test)]
mod file_name_brief_tests;

#[cfg(test)]
mod switch_brief_tests;

#[cfg(test)]
mod provider_carry_on_tests;

#[cfg(test)]
mod plan_carry_on_tests;

#[cfg(test)]
mod workspace_brief_tests;

#[cfg(test)]
mod mission_mode_tests;

#[cfg(test)]
mod handover_note_tests;

#[cfg(test)]
mod route_at_start_tests;

#[cfg(test)]
mod model_lists_tests;

#[cfg(test)]
mod model_catalog_tests;

#[cfg(test)]
mod usage_readings_kept_tests;

#[cfg(test)]
mod mission_history_tests;

#[cfg(all(test, unix))]
mod permission_host_tests;

#[cfg(test)]
mod approval_channel_tests;

#[cfg(test)]
mod copilot_permission_tests;

#[cfg(test)]
mod approvals_from_the_window_tests;

// Real post-checkout hooks are made executable the Unix way.
#[cfg(all(test, unix))]
mod worktree_checkout_tests;

#[cfg(test)]
mod install_lock_tests;

#[cfg(test)]
mod plan_payload_tests;

#[cfg(test)]
mod plan_presentation_tests;

#[cfg(test)]
mod peer_only_reply_tests;

#[cfg(test)]
mod late_tool_target_tests;

#[cfg(test)]
mod runtime_helper_tests;

#[cfg(test)]
mod peer_message_tests;

#[cfg(test)]
mod runtime_notice_tests;

pub mod model_alias;

#[cfg(test)]
mod reply_session_tests;

#[cfg(test)]
mod turn_words_tests;

pub mod recent_cache;
pub mod recent_edits;
pub mod recent_routes;
pub mod start_timing;

#[cfg(test)]
mod thread_marker_case_tests;

pub mod relay_title;
pub mod decision_standing;

#[cfg(test)]
mod waiting_clock_tests;

pub mod bot_spec;

pub mod bot_rig;

pub mod buddy_rig;

pub mod buddy_moves;

pub mod teammate_tooltip;

pub mod git_quiet;
pub mod child_paths;
pub mod git_reads;

pub mod face_status;
pub mod face_legend;
pub mod face_life;
pub mod look_picker;
pub mod pet_library;
pub mod pet_gallery;
#[cfg(test)]
mod pet_gallery_tests;
pub mod pets;
pub mod pet_motion;
pub mod pet_puppets;
#[cfg(test)]
mod pet_library_tests;
#[cfg(test)]
mod pet_record_tests;
#[cfg(test)]
mod routine_lines_tests;
#[cfg(test)]
mod block_in_code_tests;
#[cfg(test)]
mod compare_points_tests;
#[cfg(test)]
mod example_file_tests;
#[cfg(test)]
mod notes_for_a_question_tests;
#[cfg(test)]
mod memory_round_tests;
#[cfg(test)]
mod ask_me_first_tests;
#[cfg(test)]
mod memory_reader_tests;
#[cfg(test)]
mod brief_sessions_tests;
#[cfg(test)]
mod approval_data_tests;
#[cfg(test)]
mod question_not_a_card_tests;
#[cfg(test)]
mod room_task_claims_tests;
#[cfg(test)]
mod step_budget_tests;
#[cfg(test)]
mod torn_tag_tests;
#[cfg(test)]
mod effort_choices_tests;
#[cfg(test)]
mod every_runtime_ledger_tests;
#[cfg(test)]
mod mission_store_records_tests;
#[cfg(test)]
mod checkpoint_reconcile_tests;
#[cfg(test)]
mod mission_store_ledger_tests;
#[cfg(test)]
mod schema_compat_tests;
#[cfg(test)]
mod shared_rules_tests;
pub mod cover_activity;

#[cfg(test)]
mod every_teammate_is_a_bot_tests;
#[cfg(test)]
mod face_ledger_tests;
#[cfg(test)]
mod cost_sentences_tests;
#[cfg(test)]
mod route_name_tests;
#[cfg(test)]
mod free_model_order_tests;
#[cfg(test)]
mod finished_toast_tests;
#[cfg(test)]
mod claude_route_name_tests;
#[cfg(test)]
mod handoff_route_tests;
#[cfg(test)]
mod compare_changes_line_tests;

#[cfg(test)]
pub(crate) mod load_waits;

#[cfg(test)]
mod renderer_eye_tests;

#[cfg(test)]
mod renderer_work_faces_tests;
#[cfg(test)]
mod screen_eye_weight_tests;
#[cfg(test)]
mod screen_holds_eyes_tests;

pub mod teammate_reach;

pub mod teammate_work;

pub mod teammate_month;
#[cfg(test)]
mod unknown_record_tests;
#[cfg(test)]
mod earlier_peer_only_tests;
#[cfg(test)]
mod finished_message_tests;
#[cfg(test)]
#[path = "long_turn_tests.rs"]
mod long_turn_tests;
#[cfg(test)]
#[path = "recorded_picker_tests.rs"]
mod recorded_picker_tests;
#[cfg(test)]
#[path = "recorded_routes_tests.rs"]
mod recorded_routes_tests;
#[cfg(test)]
mod recorded_words_tests;
#[cfg(test)]
mod recorded_steps_tests;
#[cfg(test)]
mod recorded_cost_tests;
#[cfg(test)]
mod recorded_failure_tests;
#[cfg(test)]
mod cancelled_run_cost_tests;
#[cfg(test)]
mod next_steps_cards_tests;
pub mod window_bounds;
pub mod voice_call_rules;
pub mod voice_call_folder;
pub mod voice_typing;
pub mod voice_host;
pub mod voice_http;
pub mod voice_transcript;
pub mod voice_audio;
pub mod voice_capture;
pub mod voice_assets;
pub mod voice_preview;
pub mod voice_greeting;
pub mod talk_shortcut;
#[cfg(test)]
mod window_bounds_tests;
#[cfg(test)]
mod window_bounds_screen_tests;
pub mod workspace_launch;
pub mod workspace_files;
#[cfg(test)]
mod workspace_launch_tests;
#[cfg(test)]
mod slow_agent_tests;
#[cfg(test)]
mod live_line_tests;
// Reasoning effort in words and as Claude Code's slider (exec/native-picker).
pub mod effort_levels;
pub mod run_effort;
// The model picker's rows: order, fold, free tag, the free model to offer (exec/native-picker).
pub mod route_rows;
pub mod mission_strip;
pub mod needs_you;
pub mod runtime_order;
pub mod sent_again;
#[cfg(test)]
mod sent_again_tests;
pub mod steps_fold;
#[cfg(test)]
mod steps_fold_tests;
#[cfg(test)]
mod thread_order_tests;
pub mod steps_line;
#[cfg(test)]
mod steps_line_tests;
#[cfg(test)]
mod long_command_line_tests;
pub mod thread_words;
#[cfg(test)]
mod thread_words_tests;
#[cfg(test)]
mod runtime_order_tests;
#[cfg(test)]
mod live2_claude_account_tests;
#[cfg(test)]
mod claude_context_kept_tests;
#[cfg(test)]
mod claude_context_read_tests;

#[cfg(test)]
mod own_command_boundary_parity_tests;

#[cfg(test)]
mod status_folded_effort_sweep_tests;

#[cfg(test)]
mod network_inventory_tests;

pub mod secure_random;

pub mod process_identity;
