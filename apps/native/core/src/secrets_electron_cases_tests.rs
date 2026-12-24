//! Every case of Electron's `a-scrub-replaces-what-is-shaped-like-a-key.test.ts` and the notes of
//! `a-secret-is-never-remembered.test.ts`. Each key is made up, and holds a `~` so that no line here is shaped like one.
use super::*;

const REMOVED: &str = SECRET_SHAPED_TEXT_REMOVED;
fn key(broken: &str) -> String {
    assert!(broken.contains('~'), "a whole key is written out: {broken}");
    broken.replace('~', "")
}

// case: replaces an Anthropic key
// case: replaces an OpenAI key
// case: replaces an AWS access key
// case: replaces a Google API key
// case: replaces a GitHub token
// case: replaces a fine-grained GitHub token
// case: replaces a GitLab token
// case: replaces a Slack token
// case: replaces an npm token
// case: replaces a Hugging Face token
// case: replaces a JWT
// case: replaces a bearer token
// case: replaces a login inside an address
// case: replaces a value after a name
// case: replaces a value after a JSON name
// case: replaces a passphrase
// case: replaces ${name}
#[test]
fn a_scrub_replaces_each_shape_once() {
    for (name, broken) in [
        ("an Anthropic key", "s~k-ant-abcdefghijklmnopqrst".to_owned()),
        ("an OpenAI key", "s~k-proj-abcdefghijklmnopqrstuvwx".to_owned()),
        ("an AWS access key", "AK~IAABCDEFGHIJKLMNOP".to_owned()),
        ("a Google API key", format!("AI~za{}abcdefgh", "Sy0123456".repeat(3))),
        ("a GitHub token", "gh~p_abcdefghijklmnopqrst".to_owned()),
        ("a fine-grained GitHub token", "github~_pat_abcdefghijklmnopqrstuv".to_owned()),
        ("a GitLab token", "gl~pat-abcdefghijklmnopqrst".to_owned()),
        ("a Slack token", "xo~xb-1234567890-abcdefghij".to_owned()),
        ("an npm token", format!("np~m_{}a1B2c3", "a1B2c3D4e5".repeat(3))),
        ("a Hugging Face token", format!("h~f_{}", "abcdefghij".repeat(3))),
        ("a JWT", "ey~JhbGciOiJIUzI1.ey~JzdWIiOiIxMjM0.SflKxwRJSMeKKF2QT4".to_owned()),
        ("a bearer token", "Bea~rer abcdefghijklmnopqrstu".to_owned()),
        ("a login inside an address", "postgres://admin:hunter2~@".to_owned()),
        ("a value after a name", "pass~word=hunter2hunter2".to_owned()),
        ("a value after a JSON name", "\"access~Token\": \"abcdefgh12345678\"".to_owned()),
        ("a passphrase", "ssh key pass~phrase is correct-horse".to_owned()),
    ] {
        let key = key(&broken);
        let (text, replaced) = scrub_secrets(&format!("before {key} after"));
        assert!(text.contains(REMOVED) && !text.contains(&key), "{name}: {text}");
        assert_eq!(replaced, 1, "{name}: {text}");
    }
}

// case: replaces a whole private key, header to footer
// case: replaces a private key whose footer was cut off with the diff
#[test]
fn a_private_key_goes_whole_or_by_its_header_when_the_footer_was_cut() {
    let whole = key("-----BE~GIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEA\n-----E~ND RSA PRIVATE KEY-----");
    assert_eq!(scrub_secrets(&format!("key:\n{whole}\ndone")), (format!("key:\n{REMOVED}\ndone"), 1));
    let cut = key("+-----BE~GIN PRIVATE KEY-----\n+MIIEvQIBADAN");
    assert_eq!(scrub_secrets(&cut), (format!("+{REMOVED}\n+MIIEvQIBADAN"), 1));
}

// case: replaces the value of a spoken password and a card number
#[test]
fn a_spoken_password_and_a_card_number_lose_only_their_value() {
    assert_eq!(scrub_secrets("the password is hunter2hunter2."), (format!("the password is {REMOVED}."), 1));
    assert_eq!(scrub_secrets("charged 4242 4242 4242 4242 today"), (format!("charged {REMOVED} today"), 1));
}

// case: counts every piece, across lines and kinds
// case: is stable: scrubbed text scrubs to itself with nothing replaced
#[test]
fn a_scrub_counts_every_piece_and_scrubs_to_itself() {
    let text = key("a s~k-ant-abcdefghijklmnopqrst\nb gh~p_abcdefghijklmnopqrst\nc gh~p_abcdefghijklmnopqrst\nd AK~IAABCDEFGHIJKLMNOP");
    let (clean, replaced) = scrub_secrets(&text);
    assert_eq!((replaced, clean.matches(REMOVED).count()), (4, 4), "{clean}");
    let (once, replaced) = scrub_secrets(&key("password is password=abcdefgh12 and s~k-ant-abcdefghijklmnopqrst"));
    assert_eq!(replaced, 2, "{once}");
    assert_eq!(scrub_secrets(&once), (once.clone(), 0));
}

// case: leaves ordinary text alone: a UUID, a git sha, a long path, a version, a line that names a setting
#[test]
fn a_scrub_leaves_ordinary_text_alone() {
    let ordinary = [
        "run 3f2b8c1e-9d4a-4e7b-a1c5-0b6d2f8e7a91 finished",
        "commit 9fceb02d0ae598e95dc970b74767f19372d61af7",
        "C:\\Users\\<home>\\Documents\\Codex\\locust-scrub-record\\apps\\desktop\\src\\renderer\\src\\components\\SaveRecordDialog.tsx",
        "/home/runner/work/locust/locust/packages/runtime-adapters/src/codex-events.ts:432",
        "Locust 0.590.0 · Tests 1204 passed",
        "set the password in .env, then restart",
        "the password is stored in the vault",
        "order 20261002093015123 shipped",
    ]
    .join("\n");
    assert_eq!(scrub_secrets(&ordinary), (ordinary.clone(), 0));
}

// case: %s is recognised
#[test]
fn each_key_shape_is_known_by_name_in_a_sentence() {
    for broken in [
        format!("s~k-ant-api03-{}", "a1B2c3D4".repeat(4)),
        format!("s~k-proj-{}", "Zx9Yw8Vu".repeat(4)),
        "AK~IAIOSFODNN7EXAMPLE".to_owned(),
        format!("AI~za{}", &"SyA1b2C3d4E5f6G7h8I9j0K1l2M3n4O5p6q"[..35]),
        format!("gh~p_{}", "R2d2C3po".repeat(5)),
        "ey~JhbGciOiJIUzI1NiJ9.ey~JzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U".to_owned(),
        format!("Bea~rer {}", "q7W8e9R0t1Y2u3I4o5P6".repeat(2)),
        "pass~word=hunter2hunter2".to_owned(),
    ] {
        let note = format!("The deploy uses {} for the staging account.", key(&broken));
        assert!(secret_in(&note).is_some(), "{note}");
    }
}

// case: %s is recognised when said in words: %s
#[test]
fn a_secret_said_in_words_is_known_by_its_kind() {
    for (kind, note) in [
        ("a login inside an address", "postgres://admin:hunter2~@db.internal:5432/app is the dev database"),
        ("an AWS secret key", "AWS key [redacted] and secret wJalrXUtnFEMI~/K7MDENG/bPxRfiCYEXAMPLEKEY"),
        ("a password", "The admin login is admin / P~@ssw0rd-2026!"),
        ("a password", "The database password is hunter2~hunter2 and the admin login is admin@example.com"),
        ("a passphrase", "ssh key passphrase is correct horse battery ~staple"),
        ("a card number", "The person's card number is 4111 1111 ~1111 1111 exp 12/29"),
        ("a card number", "Billing uses 4242-4242-~4242-4242."),
    ] {
        assert_eq!(secret_in(&key(note)), Some(kind), "{note}");
    }
}

// case: an ordinary note is not taken for one: %s
// case: an ordinary note is still kept: %s
#[test]
fn an_ordinary_note_is_no_secret() {
    for note in [
        "Keep the API key in .env, never in the repo.",
        "The password is set in the admin panel, not here.",
        "Tokens expire after an hour; refresh with pnpm auth.",
        "api_key: <your key here>",
        "Commit 8ca60791 fixed the Bearer header parsing.",
        "mission_bc5e76ad-fe34-4489-a4e8-c26eb1eba22f was the interrupted run.",
        "Use sk-ant keys only through the Claude sign-in.",
        "Tests run with pnpm test; the suite is 5,828 tests.",
        "The password is stored in the vault.",
        "The password is required on every deploy.",
        "Login is at /login; the form posts to /api/session.",
        "The login page is admin / settings in the menu.",
        "Credentials live in the runtime sign-in, never here.",
        "The passphrase prompt appears on first run.",
        "Postgres runs at postgres://db.internal:5432/app for the tests.",
        "The AWS region is us-east-1 and the bucket is shop-assets.",
        "Order 1234 5678 9012 3456 shipped on Tuesday.",
        "Call the shop at 352-555-0142 or +1 703 555 0174.",
        "The build number was 20260929104512.",
        // Passes Luhn, opens like no card network: a millisecond timestamp.
        "The run started at 1727600000001.",
        "Its secret sauce is caching: see src/cache/index.ts.",
    ] {
        assert_eq!(secret_in(note), None, "{note}");
    }
}
