//! Electron's missionView.test.ts: 'the command a shell row shows', 'rail labels', 'which tool names mean a file was
//! touched (0.35.2 QA)', and the shellCommandText cases of 'a Codex run, said as words' (0.610).
use super::*;
use crate::mission_export::edit_tool_name;

const PS: &str = r#""C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe""#;

// case: shows what ran, not the host that ran it
#[test]
fn a_shell_row_shows_what_ran_not_the_host_that_ran_it() {
    assert_eq!(shell_command_text(&format!(r#"{PS} -Command "npm test""#)), "npm test");
    assert_eq!(shell_command_text(&format!("{PS} -NoProfile -NonInteractive -Command 'node --test'")), "node --test");
}

// case: keeps a command that was never wrapped
#[test]
fn a_shell_row_keeps_a_command_that_was_never_wrapped() {
    assert_eq!(shell_command_text("pnpm build"), "pnpm build");
    assert_eq!(shell_command_text("git diff -- src/streak.js"), "git diff -- src/streak.js");
}

// case: unwraps a cmd.exe host too
#[test]
fn a_shell_row_unwraps_a_cmd_exe_host_too() {
    assert_eq!(shell_command_text(r#"C:\Windows\System32\cmd.exe /d /s /c "npm run build""#), "npm run build");
}

// case: undoes the quote doubling the host introduced
#[test]
fn a_shell_row_undoes_the_quote_doubling_the_host_introduced() {
    assert_eq!(shell_command_text(&format!(r#"{PS} -Command "rg -n ""streak"" src""#)), r#"rg -n "streak" src"#);
}

// case: shows the command as the shell got it, when Codex escaped every backslash
#[test]
fn a_codex_command_shows_as_the_shell_got_it_when_every_backslash_was_escaped() {
    let escaped = r#""C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe" -Command "Get-Content 'C:\\Users\\me\\.codex\\skills\\imagegen\\SKILL.md'; Get-Content notes.md""#;
    assert_eq!(shell_command_text(escaped), r"Get-Content 'C:\Users\me\.codex\skills\imagegen\SKILL.md'; Get-Content notes.md");
}

// case: leaves a command alone when one backslash is not half of a pair
#[test]
fn a_codex_command_is_left_alone_when_one_backslash_is_not_half_of_a_pair() {
    let plain = r#""C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe" -Command "Get-Content C:\Users\me\notes.md""#;
    assert_eq!(shell_command_text(plain), r"Get-Content C:\Users\me\notes.md");
}

// case: still undoes an escaped quote inside an escaped payload
#[test]
fn a_codex_command_still_undoes_an_escaped_quote_inside_an_escaped_payload() {
    let quoted = r#""C:\\Windows\\powershell.exe" -Command "rg \"streak\" C:\\work""#;
    assert_eq!(shell_command_text(quoted), r#"rg "streak" C:\work"#);
}

#[test]
fn a_shell_row_undoes_an_escaped_quote_even_where_the_payload_was_not_escaped_whole() {
    assert_eq!(shell_command_text(r#"powershell.exe -Command "echo \"hi\" C:\x""#), r#"echo "hi" C:\x"#);
}

#[test]
fn a_shell_row_undoes_powershells_doubled_single_quote_inside_either_quoting() {
    assert_eq!(shell_command_text(r#"powershell.exe -Command "Write-Output 'it''s' C:\\x""#), r"Write-Output 'it's' C:\x");
    assert_eq!(shell_command_text("powershell.exe -Command 'Write-Output ''hi'''"), "Write-Output 'hi'");
}

#[test]
fn a_shell_row_whose_host_wrapped_only_a_lone_quote_shows_nothing_and_never_panics() {
    assert_eq!(shell_command_text("powershell.exe -Command \""), "");
    assert_eq!(shell_command_text("cmd.exe /c '"), "");
}

// case: collapses whitespace and bounds a long command
#[test]
fn a_rail_label_collapses_whitespace_and_bounds_a_long_command() {
    let long = r#"tool.shell · "C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -Command "Get-Content -Raw -LiteralPath .\package.json""#;
    let label = rail_label(long);
    assert_eq!(label.chars().count(), RAIL_LABEL_LIMIT);
    assert!(label.ends_with('\u{2026}'));
    assert!(label.starts_with("tool.shell · \"C:\\Windows"));
}

// case: leaves a short label exactly as it is
#[test]
fn a_rail_label_leaves_a_short_label_exactly_as_it_is() {
    assert_eq!(rail_label("tool.shell · pnpm test"), "tool.shell · pnpm test");
    let exactly = "x".repeat(RAIL_LABEL_LIMIT);
    assert_eq!(rail_label(&exactly), exactly, "at the limit is not past it");
}

// case: does not let a multi-line command become multiple rail lines
#[test]
fn a_rail_label_never_lets_a_multi_line_command_become_multiple_lines() {
    assert_eq!(rail_label("a\nb\n  c"), "a b c");
}

// case: does not count a to-do list or a sub-agent writer as a file
#[test]
fn a_to_do_list_or_a_sub_agent_writer_is_not_a_file_touched() {
    assert!(!edit_tool_name("todowrite"));
    assert!(!edit_tool_name("write_agent"));
    assert!(!edit_tool_name("todoread"));
}

// case: counts a removal, which Cursor calls delete
#[test]
fn a_removal_which_cursor_calls_delete_is_a_file_touched() {
    assert!(edit_tool_name("delete"));
    assert!(edit_tool_name("deleteFile"));
}

// case: still counts the ordinary ones
#[test]
fn the_ordinary_edit_tools_still_count_and_the_readers_do_not() {
    for name in ["write", "Write", "edit", "apply_patch", "file_change", "create_file", "rename"] {
        assert!(edit_tool_name(name), "{name}");
    }
    for name in ["read", "grep", "glob", "shell", "web_search"] {
        assert!(!edit_tool_name(name), "{name}");
    }
}

// Not Electron's: its lines start at the command's first character.
#[test]
fn the_set_up_in_front_of_a_command_is_left_out() {
    for (command, left) in [
        ("export CARGO_TARGET_DIR=/x\ncargo check --tests", "cargo check --tests"),
        ("export A=1 B='two words'; npm test", "npm test"),
        ("set -euo pipefail\ncd /x\nnpm test", "npm test"),
        ("set +e\r\ncd /x;\n\n npm test\nls", "npm test\nls"),
        ("cd /x && rg -n foo src", "rg -n foo src"),
        ("cd \"/my folder\" && cd b\\ c && make", "make"),
        (r"cd C:\work\app && npm test", "npm test"),
        ("A=\"a && b\" npm test", "npm test"),
        ("A=1 B=2 \\\n  npm test", "npm test"),
        ("PATH+=:/x; A='$(not run)' make", "make"),
        ("cd /x &&\n  X=${Y:-3} make", "make"),
    ] {
        assert_eq!(without_setup(command), left, "{command}");
    }
}

#[test]
fn a_command_that_is_not_plain_set_up_is_named_from_where_it_starts() {
    for whole in [
        "npm test", "X=$(make key) npm test", "X=`make key` npm test", "X=\"$(make key)\" npm test", "export X=$(make key)\nnpm test",
        // All of it is set-up, so there is nothing else to name.
        "cd /x", "cd /x && export A=1", "A=1", "",
        // `set` and `export` alone print; these do more than set up.
        "set; ls", "export; ls", "cd /x || exit 1; npm test", "cd /x | tee log", "cd /x > log; npm test", "cd /x & npm test",
        "cdk deploy; ls", "exported; ls", "1X=2 npm test", "=x; ls",
        // Cut before its quote closes: where the value ends isn't known.
        "export A=\"one && two",
    ] {
        assert_eq!(without_setup(whole), whole, "{whole}");
    }
    assert_eq!(without_setup("cd /x && X=$(make key) npm test"), "X=$(make key) npm test");
    assert_eq!(without_setup("cd /x && export A=\"one && two"), "export A=\"one && two");
}

#[test]
fn a_line_that_writes_a_file_is_told_from_one_that_only_reads() {
    for writes in [
        "cat > notes.md <<'EOF'", "cat a>>b", "cat a 1> b", "cat a >| b", "cat a &> b", "cat a >& log", "sed -i '' 's/a/b/' a.rs",
        "cat a | tee b", "cat fix.diff | patch -p1", "cat a; echo x > b", "cat a 2>/dev/null > b", "cat a 2> errors",
        "cat a; rm b", "ls && rm -rf build", "ls | xargs -0 rm", "ls | xargs -n 1 mv -t /x", "cat a\nrm b", "ls; sudo /bin/rm b", "(cat a; mkdir b)",
        r"Get-Content .\in.txt | Set-Content .\out.txt", "dir | Out-File list.txt", "ls | Remove-Item", "type a & del b",
        "sed -n 'w output.txt' a", "sed -n '1,9w out' a", "sed '/x/ w out' a", "sed 's/a/b/gw out' a", "sed 's/a/b/e' a", "sed '1e date' a",
        "cat a | sed -n '1W /tmp/out'", r"C:\tools\sed.exe -n 'w out' a", "gsed -i s/a/b/ a", "sed -f change.sed a", "sudo sed 'w out' a",
    ] {
        assert!(writes_a_file(writes), "{writes}");
    }
    for reads in [
        "cat a", "cat a 2>/dev/null", "cat a > /dev/null", "cat a 2>&1", "cat a >&2", "cat a >&-", "sed -n '1,9p' a",
        "sed 's/a/>b/' a", "sed -n '/one w two/p' a", "sed 's/new/old/' we.txt", "sed -n '/w two/p' a", "sed.exe -n 1,9p a", "sed -n 'w /dev/stdout' a", "sed -n '1,5p;/end/q' e.rs", "cat \"a > b\"", r"cat a\>b", "cat a > $null", "cat a | grep x", "cat <<EOF",
        "cat rm", "ls | xargs", "ls | xargs -0 cat", "cat a; ls", "grep mv a", "Get-Content a | Select-String rm",
    ] {
        assert!(!writes_a_file(reads), "{reads}");
    }
}
