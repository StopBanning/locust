//! command-length.ts:36–78. Windows limits apply to the actual launch,
//! not the runtime's name; never truncate a person's prompt.
use std::{ffi::OsStr, process::Command};

const CMD_LIMIT:usize=8191;
const PROCESS_LIMIT:usize=32767;
const QUOTING_RESERVE:usize=1000;

fn utf16_units(value:&OsStr)->usize {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        value.encode_wide().count()
    }
    #[cfg(not(windows))]
    {
        value.to_string_lossy().encode_utf16().count()
    }
}

fn through_cmd(program:&OsStr)->bool {
    let text=program.to_string_lossy();
    let name=text.rsplit(['\\','/']).next().unwrap_or("");
    // Windows Command also invokes .cmd/.bat through cmd.exe itself,
    // whereas Electron's command spec makes that wrapper explicit.
    name.eq_ignore_ascii_case("cmd.exe") || name.rsplit_once('.').is_some_and(|(_,ext)|ext.eq_ignore_ascii_case("cmd")||ext.eq_ignore_ascii_case("bat"))
}

fn command_line_length(command:&Command)->usize{
    command.get_args().fold(utf16_units(command.get_program()),|total,arg|
        total.saturating_add(1).saturating_add(utf16_units(arg)))
}

/// Whether the final command fits as Electron estimates it, including the
/// executable, all arguments and the quoting reserve. For prompt on stdin
/// (or ACP/HTTP/file), there is no command-line prompt limit.
pub(crate) fn command_too_long(command:&Command,reads_prompt_from_input:bool)->Option<String>{
    if reads_prompt_from_input{return None;}
    let length=command_line_length(command);
    let limit=if through_cmd(command.get_program()){CMD_LIMIT}else{PROCESS_LIMIT};
    if length.saturating_add(QUOTING_RESERVE)<=limit{return None;}
    Some(format!("This runtime takes the whole request on the command line, and Windows stops at {limit} characters. This one came to about {length}. Shorten the request, or use a runtime that reads it from input — Codex CLI and Claude Code both do."))
}

#[cfg(test)]
thread_local! {
    // The actual admitted Send witness can exercise the same Windows
    // preflight on this Linux test thread. No global environment change.
    pub(crate) static WINDOWS_FOR_TEST:std::cell::Cell<bool>=const {std::cell::Cell::new(false)};
}

pub(crate) fn windows_for_check()->bool{
    #[cfg(test)]
    if WINDOWS_FOR_TEST.with(std::cell::Cell::get){return true;}
    cfg!(windows)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn shim(prompt:&str)->Command{
        let mut c=Command::new(r"C:\Windows\System32\cmd.exe");
        c.args(["/d","/s","/c",r"C:\npm\copilot.cmd","-p",prompt,"--output-format","json"]);c
    }
    fn node(prompt:&str)->Command{
        let mut c=Command::new(r"C:\Program Files\nodejs\node.exe");
        c.args([r"C:\npm\node_modules\@github\copilot\npm-loader.js","-p",prompt,"--output-format","json"]);c
    }
    // command-length.test.ts:17–19
    #[test] fn ordinary_prompt_fits(){assert_eq!(command_too_long(&shim("Fix the failing test in billing."),false),None);}
    // :21–24
    #[test] fn long_workable_prompt_fits(){assert_eq!(command_too_long(&shim(&"x".repeat(6500)),false),None);}
    // :26–31
    #[test] fn cmd_refuses_over_ceiling(){
        let why=command_too_long(&shim(&"x".repeat(9000)),false).unwrap();
        assert!(why.contains("8191")&&why.contains("Codex CLI and Claude Code"));
    }
    // :33–48
    #[test] fn smaller_ceiling_is_only_for_cmd(){
        for n in [9000,20000]{assert_eq!(command_too_long(&node(&"x".repeat(n)),false),None);}
        assert!(command_too_long(&node(&"x".repeat(33000)),false).unwrap().contains("32767"));
        assert!(command_too_long(&shim(&"x".repeat(9000)),false).unwrap().contains("8191"));
        // Rust's actual .cmd shim launch is also cmd, not a direct node launch.
        let mut indirect=Command::new(r"C:\npm\CoPilot.CmD");indirect.args(["-p",&"x".repeat(9000)]);
        assert!(command_too_long(&indirect,false).unwrap().contains("8191"));
        let mut direct=Command::new(r"C:\npm\cmd.exe.other");direct.args(["-p",&"x".repeat(9000)]);
        assert_eq!(command_too_long(&direct,false),None);
    }
    // :50–54
    #[test] fn prompt_from_input_is_exempt_even_when_the_spec_has_long_arguments(){
        assert_eq!(command_too_long(&shim(&"x".repeat(50000)),true),None);
    }
    // :56–59 and exact arithmetic at the boundary (count UTF-16, not bytes).
    #[test] fn says_exact_estimated_length_and_preserves_the_request(){
        let c=shim(&"x".repeat(12000));
        let expected=command_line_length(&c);
        assert!(command_too_long(&c,false).unwrap().contains(&format!("about {expected}.")));
        assert_eq!(c.get_args().nth(5).unwrap(),"x".repeat(12000).as_str());
        let mut c=Command::new("cmd.exe");
        // 7 executable units, one separator, 7183 units gives a line
        // of exactly 7191 (8191 less the 1000 reserve).
        c.arg(format!("{}x","😀".repeat(3591)));
        assert_eq!(command_line_length(&c),7191);
        assert_eq!(command_too_long(&c,false),None);
        c.arg("x");
        assert!(command_too_long(&c,false).unwrap().contains("about 7193."));
    }
}
