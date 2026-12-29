//! A "never" rule stops the program, however the line spells it; what only mentions the program goes on as before.
use crate::approval_rules::{ApprovalRule, RuleContext, RuleEffect, RuleKind, RuledAction, decide_by_rules};

fn rule(effect: RuleEffect, pattern: &str) -> ApprovalRule {
    ApprovalRule {
        rule_id: format!("{effect:?}-{pattern}"),
        effect,
        kind: RuleKind::Command,
        pattern: pattern.into(),
        teammate_id: None,
        folder: None,
        created_at: "2026-12-29T00:00:00.000Z".into(),
        uses: None,
        last_used_at: None,
    }
}

fn said(rules: &[ApprovalRule], command: &str) -> &'static str {
    let context = RuleContext { teammate_id: None, folder: Some("/work/shop".into()) };
    decide_by_rules(&RuledAction::Command { command: command.into() }, rules, &context).decision()
}

/// Those of `commands` a never rule for `pattern` does not stop.
fn missed<'a>(pattern: &str, commands: &[&'a str]) -> Vec<&'a str> {
    let rules = [rule(RuleEffect::Deny, pattern)];
    commands.iter().copied().filter(|command| said(&rules, command) != "deny").collect()
}

/// Those of `commands` a never rule for `pattern` stops.
fn stopped<'a>(pattern: &str, commands: &[&'a str]) -> Vec<&'a str> {
    let rules = [rule(RuleEffect::Deny, pattern)];
    commands.iter().copied().filter(|command| said(&rules, command) == "deny").collect()
}

const NONE: Vec<&str> = Vec::new();

#[test]
fn a_program_is_known_by_its_path_and_through_quotes_and_backslashes() {
    let ways = [
        "/bin/rm -rf build", "./tools/rm x", "\"/bin/rm\" -rf build", "r\\m -rf build", "\\rm -rf build", "r''m -rf build",
        "$'rm' -rf build", "$'\\x72m' -rf build", "$'\\162m' -rf build", "$\"rm\" -rf build", "rm\\\n -rf build", "RM -rf build",
    ];
    assert_eq!(missed("rm:*", &ways), NONE);
}

#[test]
fn a_program_handed_to_another_one_is_seen() {
    let ways = [
        "builtin command rm x", "exec -a other rm x", "sudo -g wheel rm x", "sudo -u me -- rm x", "env -u HOME rm x", "env -S 'rm x'", "env -S'rm x'",
        "setsid rm x", "busybox rm x", "caffeinate -i -t 5 rm x", "arch -arm64 rm x", "chroot /mnt rm x", "stdbuf -o L rm x", "timeout -k 5 10 rm x",
        "ionice -c 3 rm x", "flock /tmp/lock rm x", "flock -w 5 /tmp/lock rm x", "flock /tmp/lock -c 'rm x'", "script -q /dev/null rm x",
        "script -c 'rm x' out", "su -c 'rm x'", "coproc rm x", "sudo nice -n 5 setsid /bin/rm x",
        "xargs rm < list", "ls | xargs -n1 rm -rf", "ls | xargs -I {} rm -rf {}", "ls | xargs -0 -P 4 sudo rm", "ls | xargs sh -c 'rm \"$@\"' _",
        "find . -name x -exec rm {} \\;", "find . -name x -exec rm -rf {} +", "find . -execdir /bin/rm {} +", "find . -ok rm {} \\;",
        "find . -exec echo {} + -exec rm {} +", "find . -exec sh -c 'rm \"$1\"' _ {} \\;", "fd old -x rm",
        "eval rm x", "eval \"rm x\"", "eval \"cd y && rm x\"", "watch -n 5 rm x", "watch 'ls; rm x'", "ssh host rm x", "ssh -p 22 me@host 'cd y && rm x'",
        "parallel rm -rf ::: a b", "parallel -j 4 rm ::: a", "trap 'rm x' EXIT", "trap -- 'rm x' EXIT",
        "repeat 3 rm x", "script -qc 'rm x' /dev/null", "su me -c 'rm x'", "sg staff -c 'rm x'",
    ];
    assert_eq!(missed("rm:*", &ways), NONE);
    // The first of a hundred is looked at as the last is.
    let many = format!("find . -exec rm {{}} +{}", " -exec true {} +".repeat(99));
    assert_eq!(missed("rm:*", &[&many]), NONE);
}

#[test]
fn what_a_shell_is_given_to_read_is_opened() {
    let ways = [
        "bash <<< 'rm x'", "bash <<<'rm x'", "bash -s <<< \"cd y; rm x\"", "echo 'rm x' | sh", "echo rm x | bash", "printf 'ls\\nrm x\\n' | sudo bash -s",
        "cd y && echo 'rm x' | sh", "printf '%s' 'rm x' | sh", "printf '%s %s\\n' ls y rm x | sh", "printf -- '\\162m x' | sh",
        "bash -s -- --check <<< 'rm x'", "bash -o pipefail -s one <<< 'rm x'",
        "bash <<'DOC'\n/bin/rm x\nDOC", "cat <<DOC | sh\nls\nxargs rm\nDOC", "ssh host <<-DOC\n/bin/rm x\n\tDOC", "cat <<A\nx\nA\n/bin/rm x",
    ];
    assert_eq!(missed("rm:*", &ways), NONE);
}

#[test]
fn a_programs_own_options_do_not_hide_what_it_is_told_to_do() {
    let push = [
        "git -C . push origin main", "git -C \"a b\" push", "git -c user.name=x push", "git --no-pager push", "git --git-dir=.git push",
        "git --git-dir .git push", "git --work-tree . push", "git -P push", "/usr/bin/git push", "/usr/bin/git -C .. push", "sudo git -C . push",
        "find . -name .git -execdir git -C .. push \\;",
    ];
    assert_eq!(missed("git push:*", &push), NONE);
    assert_eq!(missed("npm publish:*", &["npm --prefix pkg publish", "npm --silent publish --tag next", "npm --cache /tmp/c publish"]), NONE);
    assert_eq!(missed("cargo publish:*", &["cargo +nightly publish", "cargo --config a=b publish", "cargo +nightly -Z x publish"]), NONE);
    assert_eq!(missed("kubectl delete:*", &["kubectl -n prod delete pod x", "kubectl --context=prod delete pod x"]), NONE);
    assert_eq!(missed("docker rm:*", &["docker --context far rm x"]), NONE);
    assert_eq!(missed("terraform destroy:*", &["terraform -chdir=infra destroy"]), NONE);
    assert_eq!(missed("make deploy:*", &["make -C site deploy"]), NONE);
}

#[test]
fn a_line_that_only_mentions_the_program_is_not_stopped() {
    let fine = [
        "echo rm -rf build", "git commit -m 'rm -rf build'", "grep -r 'rm -rf' .", "npm run rm", "cat rm.txt", "ls # rm x", "rmdir x", "man rm",
        "find . -name rm", "find . -exec grep rm {} +", "xargs echo rm < list", "ls | xargs grep rm", "ssh rm ls", "ssh -l rm host ls", "sudo -u rm ls",
        "flock rm ls", "watch ls rm", "echo rm | cat", "echo 'rm x' | tee run.sh", "echo 'rm x' | sh other.sh", "trap ls EXIT", "bash rm.sh",
        "git -C rm status", "parallel echo ::: rm", "git commit -m \"a | xargs rm\"", "env RM=rm ls", "timeout 5 ls rm",
        "command -v /bin/rm", "command -V /bin/rm", "env echo '--split-string=rm x'", "env echo -S 'rm x'", "flock /tmp/lock echo -c 'rm x'",
        "printf 'echo %s\\n' 'rm x' | sh", "bash run.sh -s <<< 'rm x'", "cat > run.sh <<'DOC'\n/bin/rm x\nDOC", "tee run.sh <<\"DOC\"\nxargs rm\nDOC",
    ];
    assert_eq!(stopped("rm:*", &fine), NONE);
    let fine = ["git log --grep push", "git stash push", "git -C push status", "git -c push.default=simple status", "git --no-pager log push", "echo git push"];
    assert_eq!(stopped("git push:*", &fine), NONE);
}

#[test]
fn an_allow_rule_reads_none_of_it() {
    let rules = [rule(RuleEffect::Allow, "git push:*")];
    assert_eq!(said(&rules, "git push origin"), "allow");
    for command in ["git -C . push origin", "/usr/bin/git push", "sudo git push", "xargs git push", "eval git push", "$'git' push"] {
        assert_eq!(said(&rules, command), "ask", "{command}");
    }
    // A never rule answers before an allow that covers the whole line.
    let rules = [rule(RuleEffect::Allow, "find:*"), rule(RuleEffect::Deny, "rm:*")];
    assert_eq!(said(&rules, "find . -name x"), "allow");
    assert_eq!(said(&rules, "find . -exec rm {} +"), "deny");
}

#[test]
fn a_line_made_to_go_on_and_on_ends() {
    let began = std::time::Instant::now();
    for command in ["sudo ".repeat(20_000) + "ls", "eval ".repeat(5_000) + "ls", "find . -exec ".repeat(2_000) + "ls", "\\\n".repeat(20_000) + "ls", "$'\\x".repeat(5_000),
        "cat <<A\n".repeat(3_000) + "ls", format!("printf '{}%s' {} | sh", "a".repeat(9_000), "b ".repeat(5_000))] {
        assert_eq!(said(&[rule(RuleEffect::Deny, "rm:*")], &command), "ask");
    }
    assert!(began.elapsed() < std::time::Duration::from_secs(20), "{:?}", began.elapsed());
}
