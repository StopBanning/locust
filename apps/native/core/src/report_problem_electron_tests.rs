//! Referee: Electron 0.883.1 (af9822642); only synthetic report text, no URL is opened.

use super::*;

fn facts(version: &str, release: &str, arch: &str, platform: Option<&str>) -> ReportFacts {
    ReportFacts { version: version.into(), commit: "dev".into(), release: release.into(), arch: arch.into(), platform: platform.map(str::to_owned) }
}

fn report(text: &str, conversation: Option<&str>) -> FeedbackReport {
    FeedbackReport { description: text.into(), conversation: conversation.map(str::to_owned) }
}

fn windows() -> ReportFacts {
    facts("0.306.0", "10.0.19045", "x64", None)
}

fn support_facts() -> ReportFacts {
    facts("0.593.0", "10.0.26100", "x64", Some("win32"))
}

fn sample_issue() -> String {
    feedback_url(&windows(), &report("The plan card stayed empty.", Some("You: list the files\n\nWren (Codex): data.csv has the most lines.")))
}

fn part(url: &str, key: &str) -> String {
    Url::parse(url).unwrap().query_pairs().find(|(k, _)| k == key).unwrap().1.into_owned()
}

#[test]
fn feedback_opens_the_single_new_issue_destination() {
    // apps/desktop/src/main/report-problem.test.ts:23–27
    // case: opens the one destination, as a new report
    let url = Url::parse(&sample_issue()).unwrap();
    assert_eq!(REPORT_DESTINATION, "https://github.com/StopBanning/locust/issues/new"); // public-guard: allow
    assert_eq!(format!("{}{}", url.origin().ascii_serialization(), url.path()), REPORT_DESTINATION);
    assert_eq!(url.query_pairs().map(|(k, _)| k.into_owned()).collect::<Vec<_>>(), ["body"], "the issue has only the body query");
}

#[test]
fn feedback_contains_words_facts_and_conversation() {
    // apps/desktop/src/main/report-problem.test.ts:29–33
    // case: carries the words, which Locust and which Windows, and the conversation
    let body = part(&sample_issue(), "body");
    assert!(body.starts_with("The plan card stayed empty."));
    // Native also includes its build commit, as required by the existing report contract.
    assert!(body.contains("Locust 0.306.0 (dev) on Windows 10, build 19045 (x64)"));
    assert!(body.contains("Wren (Codex): data.csv has the most lines."));
}

#[test]
fn feedback_does_not_attach_machine_data_and_names_the_manual_log() {
    // apps/desktop/src/main/report-problem.test.ts:35–38
    // case: carries nothing from the machine beyond that, and says how to add the log by hand
    let body = part(&sample_issue(), "body");
    assert!(!regex::Regex::new(r"[A-Za-z]:\\|\\Users\\|locust-errors\.log|AppData").unwrap().is_match(&body));
    assert!(body.contains("Nothing else was attached. To add the log: Settings > Report a problem > Show the log, then drag the file into this box."));
}

#[test]
fn feedback_omits_the_conversation_heading_when_none_was_selected() {
    // apps/desktop/src/main/report-problem.test.ts:40–43
    // case: without a conversation, says nothing about one
    let plain = feedback_url(&windows(), &report("Settings would not open.", None));
    let body = part(&plain, "body");
    assert!(body.starts_with("Settings would not open."));
    assert!(!body.contains("conversation it was sent from"));
    assert!(!body.contains("<details>"));
}

#[test]
fn public_report_keeps_the_end_within_the_address_budget() {
    // apps/desktop/src/main/report-problem.test.ts:45–54
    // case: keeps a long conversation's END, and the whole address under the limit
    let long = (0..400).map(|i| format!("line {i}: {}", "é".repeat(20))).collect::<Vec<_>>().join("\n");
    let cut = feedback_url(&windows(), &report("It froze.", Some(&long)));
    assert!(cut.len() <= MAX_REPORT_URL, "public issue stays within the address budget");
    let body = part(&cut, "body");
    assert!(body.contains("line 399:"), "the public issue keeps the end");
    assert!(!body.contains("line 0:"));
    assert!(body.contains("(its latest part)"));
    assert!(body.starts_with("It froze."));
}

#[test]
fn windows_eleven_is_named_by_its_build() {
    // apps/desktop/src/main/report-problem.test.ts:56–60
    // case: names Windows 11 by its build, since both say 10.0
    assert_eq!(windows_name("10.0.22631", "x64"), "Windows 11, build 22631 (x64)", "shared 10.0 version is split at the build boundary");
    assert_eq!(windows_name("10.0.19045", "arm64"), "Windows 10, build 19045 (arm64)");
    assert_eq!(windows_name("6.1.7601", "x64"), "Windows 6.1.7601 (x64)");
}

#[test]
fn reports_say_macos_on_mac_and_keep_the_legacy_windows_fallback() {
    // apps/desktop/src/main/report-problem.test.ts:74–78
    // case: is macOS on a Mac, and Windows as before
    assert_eq!(system_name(&facts("0.306.0", "24.1.0", "arm64", Some("darwin"))), "macOS (Darwin 24.1.0, arm64)");
    assert_eq!(system_name(&facts("0.306.0", "10.0.26200", "x64", Some("win32"))), "Windows 11, build 26200 (x64)");
    assert_eq!(system_name(&windows()), "Windows 10, build 19045 (x64)");
}

#[test]
fn report_names_the_project_support_address_and_public_issue_route() {
    // apps/desktop/src/main/a-report-can-reach-support-by-email-or-file.test.ts:17–24
    // case: is a real address on the project domain, not a placeholder
    assert!(regex::Regex::new(r"^[a-z][a-z0-9._-]*@locust\.lol$").unwrap().is_match(SUPPORT_ADDRESS));
    assert!(!regex::Regex::new(r"(?i)example|placeholder|todo|changeme|someone|your").unwrap().is_match(SUPPORT_ADDRESS));
    let file = report_file_text(&support_facts(), &report("It froze.", None));
    assert!(file.contains(&format!("Send it to {SUPPORT_ADDRESS}")));
    assert!(file.contains(REPORT_DESTINATION));
}

#[test]
fn email_preview_contains_subject_words_facts_and_fitting_conversation() {
    // apps/desktop/src/main/a-report-can-reach-support-by-email-or-file.test.ts:28–38
    // case: carries the subject, the words, the version and the system, and the conversation when it fits
    let words = "The thread stopped drawing after a long run.";
    let mail = support_mailto_url(&support_facts(), &report(words, Some("Wren: starting\nWren: done")));
    assert!(mail.starts_with(&format!("mailto:{SUPPORT_ADDRESS}?subject=")));
    assert_eq!(part(&mail, "subject"), "Locust 0.593.0: The thread stopped drawing after a long run.");
    let body = part(&mail, "body");
    assert!(body.contains(words));
    assert!(body.contains("Locust 0.593.0 (dev) on Windows 11, build 26100 (x64)"));
    assert!(body.contains("Wren: done"));
    assert!(mail.len() <= MAX_MAILTO_URL);
}

#[test]
fn email_preview_keeps_the_end_or_explains_that_only_file_can_fit_it() {
    // apps/desktop/src/main/a-report-can-reach-support-by-email-or-file.test.ts:40–53
    // case: keeps the END of a long conversation while it fits, and when none fits says the file carries it
    let long = (0..400).map(|i| format!("line {i}: the teammate said something here")).collect::<Vec<_>>().join("\n");
    let mail = support_mailto_url(&support_facts(), &report("Slow.", Some(&long)));
    assert!(mail.len() <= MAX_MAILTO_URL);
    let body = part(&mail, "body");
    assert!(body.contains("line 399:"), "email keeps the end while the conversation fits");
    assert!(!body.contains("line 0:"));
    assert!(body.contains("(its latest part)"));
    let full = "The composer stopped taking keys after the third run. ".repeat(34);
    let none = part(&support_mailto_url(&support_facts(), &report(&full, Some(&long))), "body");
    assert!(none.contains("The conversation did not fit in an email; \"Save this report as a file\" in Locust carries it whole."));
    assert!(!none.contains("line 399:"));
}

#[test]
fn email_subject_keeps_the_first_words_or_names_a_problem() {
    // apps/desktop/src/main/a-report-can-reach-support-by-email-or-file.test.ts:55–58
    // case: subjects a long description by its first words, and a blank one as a problem
    assert_eq!(report_subject(&support_facts(), &"A".repeat(100)), format!("Locust 0.593.0: {}...", "A".repeat(57)), "long subject keeps the first words");
    assert_eq!(report_subject(&support_facts(), "   "), "Locust 0.593.0: a problem");
}

#[test]
fn saved_report_keeps_both_conversation_ends_and_the_log_instruction() {
    // apps/desktop/src/main/a-report-can-reach-support-by-email-or-file.test.ts:62–69
    // case: is whole: the words, the facts, the conversation uncut, and the log line
    let long = (0..400).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n");
    let file = report_file_text(&support_facts(), &report("Slow.", Some(&long)));
    assert!(file.contains("Slow."));
    assert!(file.contains("Locust 0.593.0 (dev) on Windows 11, build 26100 (x64)"));
    assert!(file.contains(&long));
    assert!(!file.contains("(its latest part)"));
    assert!(file.contains("To add the log:"));
}
