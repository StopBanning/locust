use super::*;

struct Scratch(std::path::PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

fn long_answers() -> Vec<JudgedAnswer> {
    ["A", "B", "C"].into_iter().map(|letter| JudgedAnswer {
        letter: letter.into(), text: format!("<!DOCTYPE html>\n<html><body><canvas></canvas><script>{}</script></body></html>", "x();".repeat(2_000)),
        diff: None, file: None, check: None,
    }).collect()
}

// apps/desktop/src/main/a-long-judge-reads-files.test.ts:22
// case: three long answers quoted do not fit one message
#[test]
fn three_quoted_answers_exceed_the_judge_message_limit() {
    let brief = judge_prompt("make a small arcade game", &long_answers(), None, None, None, false);
    assert!(brief.len() > MAX_PROMPT_LENGTH, "three quotes cannot fit one judge message");
}

// apps/desktop/src/main/a-long-judge-reads-files.test.ts:26
// case: named as files, they do, and the judge is told to read each one
#[test]
fn three_filed_answers_fit_and_stay_blind() {
    let filed: Vec<_> = long_answers().into_iter().map(|mut a| {
        a.file = Some(format!(".locust/attachments/judge-cmp_x-{}.md", a.letter));
        a
    }).collect();
    let brief = judge_prompt("make a small arcade game", &filed, Some("fun to play"), None, None, false);
    assert!(brief.len() < MAX_PROMPT_LENGTH);
    for a in &filed {
        assert!(brief.contains(&format!("Answer {} is in the file {}", a.letter, a.file.as_deref().unwrap())));
    }
    assert!(brief.contains("Read each answer's file below in full"));
    assert!(brief.contains("Do not guess which model wrote which."));
    assert!(!brief.contains("x();"));
}

// apps/desktop/src/main/a-long-judge-reads-files.test.ts:37
// case: the host switches to files only when the quoted message is too long
#[test]
fn judge_host_uses_files_only_above_the_inline_message_limit() {
    let scratch = Scratch(std::env::temp_dir().join(format!("locust-judge-file-{}-{}", std::process::id(), crate::invariants::unique_nanos())));
    fs::create_dir(&scratch.0).unwrap();
    let attachments = scratch.0.join(".locust/attachments");
    let tiny = vec![JudgedAnswer { letter: "A".into(), text: "short answer".into(), diff: None, file: None, check: None }];
    let base = judge_prompt("x", &tiny, None, None, None, false).len();
    let at_limit = "a".repeat(MAX_PROMPT_LENGTH - base + 1);
    let inline = build_judge_brief(Some(&scratch.0), &at_limit, &tiny, None, None, None, false).unwrap();
    assert_eq!(inline.len(), MAX_PROMPT_LENGTH);
    assert!(inline.contains("short answer"));
    assert!(!attachments.exists(), "a prompt at the limit must not write attachments");

    let answers = long_answers();
    let brief = build_judge_brief(Some(&scratch.0), "make a small arcade game", &answers, None, None, None, false).unwrap();
    assert!(brief.len() < MAX_PROMPT_LENGTH, "overflow must switch to paths before launch");
    let mut files: Vec<_> = fs::read_dir(attachments).unwrap().map(|entry| entry.unwrap().path()).collect();
    files.sort();
    assert_eq!(files.len(), 3);
    for (answer, file) in answers.iter().zip(files) {
        let name = file.file_name().unwrap().to_str().unwrap();
        assert!(name.ends_with(&format!("-{}.md", answer.letter)));
        assert!(brief.contains(&format!("Answer {} is in the file .locust/attachments/{name}", answer.letter)));
        assert!(fs::read_to_string(file).unwrap().contains(&answer.text), "file must include the untruncated original");
    }
}

#[test]
fn a_question_that_fills_the_message_is_filed_beside_the_answers() {
    let scratch = Scratch(std::env::temp_dir().join(format!("locust-judge-question-{}-{}", std::process::id(), crate::invariants::unique_nanos())));
    fs::create_dir(&scratch.0).unwrap();
    // Two units each to the engine, one character to a count of characters.
    for question in ["why ".repeat(1_975), "\u{1F41D}".repeat(3_950)] {
        let brief = build_judge_brief(Some(&scratch.0), &question, &long_answers(), None, None, None, false).unwrap();
        assert!(brief.encode_utf16().count() <= MAX_PROMPT_LENGTH, "the engine refuses anything longer");
        let named = brief.split("It is in the file ").nth(1).unwrap().split(". Read it").next().unwrap();
        assert_eq!(fs::read_to_string(scratch.0.join(named)).unwrap().trim(), question.trim());
        assert!(brief.contains("Answer C is in the file"));
    }
}

#[test]
fn answers_filed_in_a_repository_stay_out_of_its_commits() {
    let scratch = Scratch(std::env::temp_dir().join(format!("locust-judge-git-{}-{}", std::process::id(), crate::invariants::unique_nanos())));
    fs::create_dir_all(scratch.0.join(".git/info")).unwrap();
    build_judge_brief(Some(&scratch.0), "make a small arcade game", &long_answers(), None, None, None, false).unwrap();
    let exclude = fs::read_to_string(scratch.0.join(".git/info/exclude")).unwrap();
    assert!(exclude.lines().any(|line| line.contains(".locust/")), "{exclude}");
}

// Making a link needs a right most Windows accounts do not have.
#[cfg(unix)]
#[test]
fn answers_are_not_written_through_a_link() {
    let scratch = Scratch(std::env::temp_dir().join(format!("locust-judge-link-{}-{}", std::process::id(), crate::invariants::unique_nanos())));
    let (project, elsewhere) = (scratch.0.join("project"), scratch.0.join("elsewhere"));
    fs::create_dir_all(&project).unwrap();
    fs::create_dir_all(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, project.join(".locust")).unwrap();
    assert!(build_judge_brief(Some(&project), "make a small arcade game", &long_answers(), None, None, None, false).is_err());
    assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
}
