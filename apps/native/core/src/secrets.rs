//! Secret detection and display redaction, matching Electron `shared/secrets.ts`.
//! One module owns the shapes used by memories, About you, rules and display.

use crate::invariants;
use regex::Regex;
use std::borrow::Cow;
use std::sync::OnceLock;

struct Shape {
    kind: &'static str,
    pattern: &'static str,
}

// A complete Basic authorization value is sensitive even when short.
// Bind the scheme to the header name so ordinary prose about Basic
// authentication still reads as written. The prefix is retained only in
// display redaction; outgoing reports replace the entire sensitive piece.
const BASIC_AUTH: &str = r#"(?i)((?-u:\b)authorization["']?\s*[:=]\s*["']?)Basic[ \t]+[A-Za-z0-9+/=]+"#;

// One provider-token shape per kind for the display and public-report
// rules. Detection's stricter legacy GitHub length remains separate.
const AWS_ACCESS: &str = r"(?-u:\b)(?:AKIA|ASIA)[0-9A-Z]{16}(?-u:\b)";
const GOOGLE_KEY: &str = r"(?-u:\b)AIza[0-9A-Za-z_-]{35}(?-u:\b)";
const GITHUB_SCRUB: &str = r"(?-u:\b)(?:gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{22,})";
const GITLAB_TOKEN: &str = r"(?-u:\b)glpat-[A-Za-z0-9_-]{20,}";
const SLACK_TOKEN: &str = r"(?-u:\b)xox[abprs]-[A-Za-z0-9-]{10,}";
const SLACK_APP: &str = r"(?-u:\b)xapp-[0-9]-[A-Za-z0-9-]{10,}";
const DISCORD_TOKEN: &str = r"(?-u:\b)[MNO][A-Za-z0-9_-]{23,27}\.[A-Za-z0-9_-]{6}\.[A-Za-z0-9_-]{27,40}(?-u:\b)";
const TELEGRAM_TOKEN: &str = r"(?-u:\b)[0-9]{5,15}:AA[A-Za-z0-9_-]{30,40}(?-u:\b)";
const NPM_TOKEN: &str = r"(?-u:\b)npm_[A-Za-z0-9]{36}(?-u:\b)";
const HF_TOKEN: &str = r"(?-u:\b)hf_[A-Za-z0-9]{30,}(?-u:\b)";

const SHAPES: &[Shape] = &[
    Shape {
        kind: "an Anthropic API key",
        pattern: r"(?-u:\b)sk-ant-[A-Za-z0-9_-]{20,}",
    },
    Shape {
        kind: "an OpenAI API key",
        pattern: r"(?-u:\b)sk-(?:proj-|svcacct-)?[A-Za-z0-9_-]{20,}",
    },
    Shape {
        kind: "an AWS access key",
        pattern: AWS_ACCESS,
    },
    Shape {
        kind: "a Google API key",
        pattern: GOOGLE_KEY,
    },
    Shape {
        kind: "a GitHub token",
        pattern: r"(?-u:\b)(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{22,})",
    },
    Shape {
        kind: "a GitLab token",
        pattern: GITLAB_TOKEN,
    },
    Shape {
        kind: "a Slack token",
        pattern: SLACK_TOKEN,
    },
    Shape {
        kind: "a Slack app token",
        pattern: SLACK_APP,
    },
    Shape {
        kind: "a Discord bot token",
        pattern: DISCORD_TOKEN,
    },
    Shape {
        kind: "a Telegram bot token",
        pattern: TELEGRAM_TOKEN,
    },
    Shape {
        kind: "an npm token",
        pattern: NPM_TOKEN,
    },
    Shape {
        kind: "a signed token (JWT)",
        pattern: r"(?-u:\b)eyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}",
    },
    Shape {
        kind: "a private key",
        pattern: r"-----BEGIN [A-Z ]*PRIVATE KEY-----",
    },
    Shape {
        kind: "a bearer token",
        pattern: r"(?-u:\b)Bearer\s+[A-Za-z0-9._~+/-]{20,}",
    },
    Shape {
        kind: "a password or key",
        pattern: BASIC_AUTH,
    },
    Shape {
        kind: "a password or key",
        pattern: r#"(?i)(?-u:\b)(?:password|passwd|pwd|secret|api[_-]?key|access[_-]?token|auth[_-]?token)\s*[:=]\s*['"]?[^\s"'<>]{8,}"#,
    },
    Shape {
        kind: "a login inside an address",
        pattern: r"(?i)(?-u:\b)[a-z][a-z0-9+.-]*://[^\s:/@]+:[^\s@/]+@",
    },
    Shape {
        kind: "a passphrase",
        pattern: r"(?i)(?-u:\b)passphrase(?-u:\b)[^.\n]{0,30}?(?-u:\b)(?:is|was)\s*[:=]?\s*\S{3,}|(?-u:\b)passphrase\s*[:=]\s*\S{3,}",
    },
];

fn shape_res() -> &'static [Regex] {
    static RES: OnceLock<Vec<Regex>> = OnceLock::new();
    RES.get_or_init(|| {
        SHAPES
            .iter()
            .map(|s| invariants::regex(s.pattern).clone())
            .collect()
    })
}

/// Where an AWS secret access key stands from `from` on, the word that names it included: exactly 40 characters of base64
/// at most 60 after "secret" or "aws". Electron's pattern (secrets.ts:43,148) ignores case, so its two letter checks ask
/// for a letter of either case and a key in small letters only is one too.
fn aws_secret_key_from(text: &str, from: usize) -> Option<std::ops::Range<usize>> {
    static WORD: OnceLock<Regex> = OnceLock::new();
    let word_re = WORD.get_or_init(|| invariants::regex(r"(?i)(?-u:\b)(?:secret|aws)(?-u:\b)").clone());
    let bytes = text.as_bytes();
    let base64 = |b: u8| b.is_ascii_alphanumeric() || b == b'/' || b == b'+';
    let mut at = from;
    while let Some(word) = word_re.find_at(text, at) {
        at = word.end();
        let mut gap = 0;
        for (i, c) in text[word.end()..].char_indices() {
            if gap > 60 || c == '\n' {
                break;
            }
            let start = word.end() + i;
            if base64(bytes[start]) && !base64(bytes[start - 1]) {
                let run = bytes[start..].iter().take(41).take_while(|b| base64(**b)).count();
                let key = &bytes[start..start + run];
                if run == 40
                    && bytes.get(start + run) != Some(&b'=')
                    && key.iter().any(|b| !b.is_ascii_alphabetic())
                    && key.iter().any(u8::is_ascii_alphabetic)
                {
                    return Some(word.start()..start + run);
                }
            }
            gap += c.len_utf16();
        }
    }
    None
}

fn looks_like_a_password(value: &str) -> bool {
    value.len() >= 6
        && value
            .chars()
            .any(|c| "0123456789!@#$%^&*_+=?~-".contains(c))
        && !Regex::new(r"^\.[A-Za-z]+$")
            .expect("literal")
            .is_match(value)
}

fn password_said(text: &str) -> bool {
    static SPOKEN: OnceLock<Vec<Regex>> = OnceLock::new();
    let spoken = SPOKEN.get_or_init(|| {
        vec![
            invariants::regex(
                r#"(?i)(?-u:\b)(?:password|passwd|pwd|pin)(?-u:\b)[^.\n]{0,30}?(?-u:\b)(?:is|was)\s+['"`]?([^\s'"`]+)"#,
            ).clone(),
            invariants::regex(
                r#"(?i)(?-u:\b)(?:login|logins|credentials?|username)(?-u:\b)[^\n]{0,40}?\S+\s*[/:]\s*([^\s'"`]+)"#,
            ).clone(),
        ]
    });
    for re in spoken {
        for caps in re.captures_iter(text) {
            let bare = caps
                .get(1)
                .map(|m| m.as_str().trim_end_matches(|c| ".,;)".contains(c)))
                .unwrap_or("");
            if looks_like_a_password(bare) {
                return true;
            }
        }
    }
    false
}

fn looks_like_a_card(digits: &str) -> bool {
    let mut sum = 0i32;
    for (at, ch) in digits.chars().rev().enumerate() {
        let Some(mut digit) = ch.to_digit(10).map(|d| d as i32) else {
            return false;
        };
        if at % 2 == 1 {
            digit = if digit * 2 > 9 {
                digit * 2 - 9
            } else {
                digit * 2
            };
        }
        sum += digit;
    }
    let network = Regex::new(r"^(?:4|5[1-5]|2[2-7]|3[47]|6(?:011|5))")
        .expect("literal")
        .is_match(digits);
    let all_same = digits
        .chars()
        .all(|c| c == digits.chars().next().unwrap_or('\0'));
    sum % 10 == 0 && network && !all_same
}

fn card_number_in(text: &str) -> bool {
    static CARD_RUN: OnceLock<Regex> = OnceLock::new();
    let re = CARD_RUN
        .get_or_init(|| invariants::regex(r"(?:^|[^0-9])([0-9](?:[ -]?[0-9]){12,18})(?:[^0-9]|$)").clone());
    for caps in re.captures_iter(text) {
        let Some(m) = caps.get(1) else { continue };
        let digits: String = m.as_str().chars().filter(|c| c.is_ascii_digit()).collect();
        if looks_like_a_card(&digits) {
            return true;
        }
    }
    false
}

/// What kind of secret the text holds, if it holds one. Electron `secretIn`.
pub fn secret_in(text: &str) -> Option<&'static str> {
    for (shape, re) in SHAPES.iter().zip(shape_res().iter()) {
        if re.is_match(text) {
            return Some(shape.kind);
        }
    }
    if aws_secret_key_from(text, 0).is_some() {
        return Some("an AWS secret key");
    }
    if password_said(text) {
        return Some("a password");
    }
    if card_number_in(text) {
        return Some("a card number");
    }
    None
}

pub fn about_you_secret_refusal(kind: &str, from: Option<&str>) -> String {
    match from {
        None => format!(
            "That holds {kind}, and About you is read by every teammate on every provider, so it was not saved. Keep keys in the runtime's own sign-in or an environment variable."
        ),
        Some(who) => format!(
            "A line {who} suggested for About you held {kind}, so it was not put to you: About you is read by every teammate on every provider."
        ),
    }
}

pub fn secret_refusal(kind: &str) -> String {
    format!(
        "It held {kind}, and a memory is given to every teammate on every provider, so it was not kept. Keep keys in the runtime's own sign-in or an environment variable."
    )
}

pub fn instructions_secret_refusal(name: &str, kind: &str) -> String {
    format!(
        "They hold {kind}, and {name}\u{2019}s model is given them on every turn, so they were not saved. Take it out first."
    )
}

pub fn rule_secret_refusal(kind: &str) -> String {
    format!(
        "That command holds {kind}, so it isn't saved as a rule: a rule keeps the command as written. Allow it once instead."
    )
}

/// Sensitive JSON key names (codex-events `SENSITIVE_KEY`), kept beside the shared shapes.
pub fn sensitive_key(key: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        invariants::regex(
            r"(?i)^(?:api[_-]?key|access[_-]?token|refresh[_-]?token|auth(?:orization)?|password|passwd|secret|cookie|set-cookie|credential|session[_-]?token)$",
        ).clone()
    })
    .is_match(key)
}

// Only measure whole-text buffers allocated by the scrub, not regex engine scratch space.
#[cfg(test)]
thread_local! {
    static SCRUB_BUFFERS: std::cell::RefCell<Option<Vec<usize>>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
fn count_scrub_buffer(bytes: usize) {
    SCRUB_BUFFERS.with_borrow_mut(|active| {
        if let Some(sizes) = active {
            sizes.push(bytes);
        }
    });
}

/// Evidence/display scrub used by ledger and runtime events (`[redacted]`),
/// using adapter-style shapes and key=value redaction.
pub fn redact_secrets(text: &str) -> String {
    redacted_text(text).into_owned()
}

// The longest possible start below is 23 bytes.
pub(crate) const DISPLAY_SCRUB_SEAM_BYTES: usize = 22;

/// A conservative gate for appending without rerunning the display scrub.
pub(crate) fn display_scrub_may_match(text: &str) -> bool {
    // Keep these possible starts in step with RULES below.
    crate::static_regex!(r"(?i:bearer|api[_-]?key|access[_-]?token|refresh[_-]?token|id[_-]?token|client[_-]?secret|authorization|password|secret|cookie|credential)|\x00|-----BEGIN |[0-9]{5}:|AKIA|ASIA|AIza|eyJ|sk-|pk-|gh[pousr]_|github_pat_|glpat-|xox[abprs]-|xapp-|npm_|hf_|[MNO][A-Za-z0-9_-]{22}")
        .is_match(text)
}

/// A no-match regex pass can keep the exact input buffer, including a previous pass's result.
pub(crate) fn redacted_text(text: &str) -> Cow<'_, str> {
    static RULES: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    let rules = RULES.get_or_init(|| {
        let mut rules:Vec<_>=[
            (BASIC_AUTH, "${1}[redacted]"),
            (
                r"(?i)(?-u:\b)Bearer\s+[A-Za-z0-9._~+/=-]{8,}",
                "Bearer [redacted]",
            ),
            (r"(?-u:\b)(?:sk|pk)-[A-Za-z0-9_-]{12,}(?-u:\b)", "[redacted]"),
            (
                r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?-----END [A-Z0-9 ]*PRIVATE KEY-----",
                "[redacted]",
            ),
            (
                r"(?-u:\b)eyJ[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}",
                "[redacted]",
            ),
            (GOOGLE_KEY, "[redacted]"),
            (HF_TOKEN, "[redacted]"),
            (
                r#"(?i)((?:api[_-]?key|access[_-]?token|refresh[_-]?token|id[_-]?token|client[_-]?secret|authorization|password|secret|cookie|credential)["']?\s*[=:]\s*["']?)([^\s,"';}]+)"#,
                "${1}[redacted]",
            ),
            (r"(?-u:\b)sk-ant-[A-Za-z0-9_-]{12,}", "[redacted]"),
        ]
        .into_iter()
        .map(|(p, r)| (invariants::regex(p).clone(), r))
        .collect();
        // One search, as the former combined provider-token rule was.
        // Compile once, without adding a scan per token to each streamed
        // fragment. The alternatives are the outgoing scrub's exact shapes.
        let provider=Regex::new(&[GITHUB_SCRUB,GITLAB_TOKEN,SLACK_TOKEN,SLACK_APP,
            AWS_ACCESS,DISCORD_TOKEN,TELEGRAM_TOKEN,NPM_TOKEN].join("|"))
            .expect("literal provider-token patterns");
        rules.insert(3,(provider,"[redacted]"));
        rules
    });
    let mut safe = if text.contains('\0') {
        let without_nul = text.replace('\0', "");
        #[cfg(test)]
        count_scrub_buffer(without_nul.capacity());
        Cow::Owned(without_nul)
    } else {
        Cow::Borrowed(text)
    };
    for (re, replacement) in rules {
        if let Cow::Owned(replaced) = re.replace_all(&safe, *replacement) {
            #[cfg(test)]
            count_scrub_buffer(replaced.capacity());
            safe = Cow::Owned(replaced);
        }
    }
    safe
}

pub const SECRET_SHAPED_TEXT_REMOVED: &str = "[secret-shaped text removed]";

fn scrub_aws_secret_keys(text: &str, replaced: &mut usize) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    while let Some(found) = aws_secret_key_from(text, last) {
        out.push_str(&text[last..found.start]);
        out.push_str(SECRET_SHAPED_TEXT_REMOVED);
        last = found.end;
        *replaced += 1;
    }
    out.push_str(&text[last..]);
    out
}

fn scrub_card_numbers(text: &str, replaced: &mut usize) -> String {
    static CARD_RE: OnceLock<Regex> = OnceLock::new();
    let re = CARD_RE.get_or_init(|| invariants::regex(r"[0-9](?:[ -]?[0-9]){12,18}").clone());
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for m in re.find_iter(text) {
        if m.start() < last {
            continue;
        }
        let prev_digit = m.start() > 0 && bytes[m.start() - 1].is_ascii_digit();
        let next_digit = m.end() < bytes.len() && bytes[m.end()].is_ascii_digit();
        if prev_digit || next_digit {
            continue;
        }
        let digits: String = m.as_str().chars().filter(|c| c.is_ascii_digit()).collect();
        if looks_like_a_card(&digits) {
            out.push_str(&text[last..m.start()]);
            out.push_str(SECRET_SHAPED_TEXT_REMOVED);
            last = m.end();
            *replaced += 1;
        }
    }
    out.push_str(&text[last..]);
    out
}

/// Replace every secret-shaped piece with `[secret-shaped text removed]`, returning the cleaned text and count.
/// Matches Electron `shared/secrets.ts` `scrubSecrets`.
pub fn scrub_secrets(text: &str) -> (String, usize) {
    static SHAPES: OnceLock<Vec<Regex>> = OnceLock::new();
    static SPOKEN: OnceLock<Vec<Regex>> = OnceLock::new();
    let shapes = SHAPES.get_or_init(|| {
        [
            r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----(?:.*?-----END [A-Z0-9 ]*PRIVATE KEY-----)?",
            BASIC_AUTH,
            r"(?-u:\b)eyJ[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}",
            r"(?-u:\b)(?:sk|pk)-[A-Za-z0-9_-]{12,}",
            AWS_ACCESS,
            GOOGLE_KEY,
            GITHUB_SCRUB,
            GITLAB_TOKEN,
            SLACK_TOKEN,
            SLACK_APP,
            DISCORD_TOKEN,
            TELEGRAM_TOKEN,
            NPM_TOKEN,
            HF_TOKEN,
            r"(?i)(?-u:\b)Bearer\s+[A-Za-z0-9._~+/=-]{8,}",
            r"(?i)(?-u:\b)[a-z][a-z0-9+.-]*://[^\s:/@]+:[^\s@/]+@",
            r#"(?i)(?-u:\b)(?:password|passwd|pwd|secret|api[_-]?key|access[_-]?token|auth[_-]?token|refresh[_-]?token|id[_-]?token|client[_-]?secret|authorization|cookie|credential)["']?\s*[:=]\s*["']?[^\s"'<>,;}]{8,}"#,
            r"(?i)(?-u:\b)passphrase(?-u:\b)[^.\n]{0,30}?(?-u:\b)(?:is|was)\s*[:=]?\s*\S{3,}|(?-u:\b)passphrase\s*[:=]\s*\S{3,}",
        ]
        .into_iter()
        .map(|p| invariants::regex(p).clone())
        .collect()
    });
    let spoken = SPOKEN.get_or_init(|| {
        [
            r#"(?i)(?-u:\b)(?:password|passwd|pwd|pin)(?-u:\b)[^.\n]{0,30}?(?-u:\b)(?:is|was)\s+["'`]?([^\s"'`]+)"#,
            r#"(?i)(?-u:\b)(?:login|logins|credentials?|username)(?-u:\b)[^\n]{0,40}?\S+\s*[/:]\s*([^\s"'`]+)"#,
        ]
        .into_iter()
        .map(|p| invariants::regex(p).clone())
        .collect()
    });

    let mut replaced = 0usize;
    let mut clean = text.to_owned();
    // Whole private keys first, then Basic before other individual
    // tokens, then the original remaining pre-AWS shapes, AWS secret
    // keys (shape 16 in TS), and the final 2 named-value shapes.
    // Keep their relative order from SCRUB_SHAPES in shared/secrets.ts.
    const BEFORE_AWS:usize=16;
    for re in &shapes[..BEFORE_AWS] {
        let mut next = String::with_capacity(clean.len());
        let mut last = 0;
        for m in re.find_iter(&clean) {
            next.push_str(&clean[last..m.start()]);
            next.push_str(SECRET_SHAPED_TEXT_REMOVED);
            last = m.end();
            replaced += 1;
        }
        next.push_str(&clean[last..]);
        clean = next;
    }
    clean = scrub_aws_secret_keys(&clean, &mut replaced);
    for re in &shapes[BEFORE_AWS..] {
        let mut next = String::with_capacity(clean.len());
        let mut last = 0;
        for m in re.find_iter(&clean) {
            next.push_str(&clean[last..m.start()]);
            next.push_str(SECRET_SHAPED_TEXT_REMOVED);
            last = m.end();
            replaced += 1;
        }
        next.push_str(&clean[last..]);
        clean = next;
    }
    for re in spoken {
        let mut next = String::with_capacity(clean.len());
        let mut last = 0;
        for caps in re.captures_iter(&clean) {
            let Some(val) = caps.get(1) else { continue };
            let bare = val.as_str().trim_end_matches(|c| ".,;)".contains(c));
            if bare.starts_with("[secret-shaped") || !looks_like_a_password(bare) {
                continue;
            }
            next.push_str(&clean[last..val.start()]);
            next.push_str(SECRET_SHAPED_TEXT_REMOVED);
            last = val.start() + bare.len();
            replaced += 1;
        }
        next.push_str(&clean[last..]);
        clean = next;
    }
    clean = scrub_card_numbers(&clean, &mut replaced);
    (clean, replaced)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_shapes_match_electron_hits_and_misses() {
        let hits = [
            format!("The deploy uses {}-ant-api03-{} for staging.", "sk", "a1B2c3D4".repeat(4)),
            format!("{}-proj-{}", "sk", "Zx9Yw8Vu".repeat(4)),
            format!("{}{}", "AKIA", "IOSFODNN7EXAMPLE"),
            format!("AIza{}", "SyA1b2C3d4E5f6G7h8I9j0K1l2M3n4O5p6q".chars().take(35).collect::<String>()),
            format!("ghp_{}", "R2d2C3po".repeat(5)),
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U".into(),
            format!("Bearer {}", "q7W8e9R0t1Y2u3I4o5P6".repeat(2)),
            "password=hunter2hunter2".into(),
        ];
        for note in hits {
            assert!(secret_in(&note).is_some(), "{note}");
        }
        for note in [
            "Keep the API key in .env, never in the repo.",
            "The password is set in the admin panel, not here.",
            "Tokens expire after an hour; refresh with pnpm auth.",
            "api_key: <your key here>",
            "Commit 8ca60791 fixed the Bearer header parsing.",
        ] {
            assert_eq!(secret_in(note), None, "{note}");
        }
        // A bare key prefix with nothing after it is a word, not a key (built at runtime for the public-repo guard).
        let bare_prefix = format!("Use {}-ant keys only through the Claude sign-in.", "sk");
        assert_eq!(secret_in(&bare_prefix), None, "{bare_prefix}");
        assert_eq!(
            secret_in(&format!(
                "postgres://admin:hunter2{}db.internal:5432/app is the dev database",
                "@"
            )),
            Some("a login inside an address")
        );
        assert_eq!(
            secret_in("The admin login is admin / P@ssw0rd-2026!"),
            Some("a password")
        );
        assert_eq!(
            secret_in("The person's card number is 4111 1111 1111 1111 exp 12/29"),
            Some("a card number")
        );
        assert_eq!(secret_in("The password is stored in the vault."), None);
        assert_eq!(
            secret_in("Order 1234 5678 9012 3456 shipped on Tuesday."),
            None
        );
    }

    #[test]
    fn refusal_words_match_electron() {
        assert_eq!(
            about_you_secret_refusal("an Anthropic API key", None),
            "That holds an Anthropic API key, and About you is read by every teammate on every provider, so it was not saved. Keep keys in the runtime's own sign-in or an environment variable."
        );
        assert_eq!(
            secret_refusal("an OpenAI API key"),
            "It held an OpenAI API key, and a memory is given to every teammate on every provider, so it was not kept. Keep keys in the runtime's own sign-in or an environment variable."
        );
        assert_eq!(
            rule_secret_refusal("a GitHub token"),
            "That command holds a GitHub token, so it isn't saved as a rule: a rule keeps the command as written. Allow it once instead."
        );
    }

    #[test]
    fn scrubs_a_key_in_json_shape_and_claude_token() {
        let token = format!("sk-ant-oat01-{}", "Q".repeat(40)); // public-guard: allow
        assert!(!redact_secrets(r#"{"refreshToken":"abcdef123456"}"#).contains("abcdef123456"));
        assert!(!redact_secrets(&format!("token {token} here")).contains(&token));
    }
}

#[cfg(test)]
mod aws_secret_key_tests {
    use super::*;

    // case: apps/desktop/src/shared/secrets.ts:43,148 — the AWS shape ignores case, wants exactly 40 characters of base64
    // with a letter and a digit or symbol, and looks past a longer run for one. Every answer is what Electron's own
    // pattern gave for the same text.
    #[test]
    fn an_aws_secret_key_is_found_as_electrons_pattern_finds_it() {
        let lower = "0123456789abcdef".repeat(3)[..40].to_owned();
        let mixed = "aB3/".repeat(10);
        let long = "aB3/".repeat(13);
        let gone = SECRET_SHAPED_TEXT_REMOVED;
        for (text, scrubbed) in [
            (format!("the secret {lower} is live"), format!("the {gone} is live")),
            (format!("AWS {}", lower.to_uppercase()), gone.to_owned()),
            (format!("aws {mixed}, then more"), format!("{gone}, then more")),
            (format!("secret {long} {mixed}"), gone.to_owned()),
            (format!("secret {lower}\naws {mixed}"), format!("{gone}\n{gone}")),
            (format!("secret {}{lower}", "\u{e9} ".repeat(29)), gone.to_owned()),
            // Not one: too long, base64 with an ending, letters or digits alone, on another line, too far, no such word.
            (format!("secret {long}"), format!("secret {long}")),
            (format!("secret {mixed}="), format!("secret {mixed}=")),
            (format!("secret {}", "ab".repeat(20)), format!("secret {}", "ab".repeat(20))),
            (format!("secret {}", "12".repeat(20)), format!("secret {}", "12".repeat(20))),
            (format!("secret\n{lower}"), format!("secret\n{lower}")),
            (format!("secret {}{lower}", ". ".repeat(30)), format!("secret {}{lower}", ". ".repeat(30))),
            (format!("secretly {lower}"), format!("secretly {lower}")),
        ] {
            let pieces = scrubbed.matches(gone).count();
            assert_eq!(scrub_secrets(&text), (scrubbed, pieces), "{text}");
            assert_eq!(secret_in(&text), (pieces > 0).then_some("an AWS secret key"), "{text}");
        }
    }
}

#[cfg(test)]
mod streaming_scrub_tests {
    use super::*;
    use crate::ledger::{Item, Transcript};
    use serde_json::json;

    // case: packages/runtime-adapters/src/codex-events.ts:453-479 — display scrub retains clean output.
    #[test]
    fn a_streamed_clean_tool_output_needs_no_full_size_scrub_buffers() {
        let output = "Clean logs: finished each lookup.\n".repeat(3_125);
        assert!((100_000..131_072).contains(&output.len()));
        let mut transcript = Transcript::default();
        let record = |seq, status: &str, payload| {
            json!({ "recordType": "mission.event", "event": {
                "sequence": seq, "type": status, "occurredAt": "2026-01-01T00:00:00Z",
                "payload": payload
            }})
        };
        transcript.apply(vec![record(1, "tool.started", json!({"itemId":"read","name":"Read"}))]);
        SCRUB_BUFFERS.with_borrow_mut(|active| *active = Some(Vec::new()));
        transcript.apply(vec![record(2, "tool.completed", json!({
            "itemId":"read", "name":"Read", "output":output
        }))]);
        let sizes = SCRUB_BUFFERS.with_borrow_mut(|active| active.take().unwrap());
        assert!(transcript.items.iter().any(|item| matches!(
            item, Item::Tool { detail, .. } if detail.output == output
        )), "the real fold keeps the whole clean output");
        let buffers = sizes.iter().filter(|&&bytes| bytes >= output.len()).count();
        assert_eq!(buffers, 0, "no full-size scrub buffers: {sizes:?}");
    }

    #[test]
    fn job254_basic_authorization_and_shared_provider_shapes_are_removed_from_actual_ledger_output() {
        let fixture=crate::runtime::opencode_serve::base64(b"made-up-name:made-up-value");
        let tokens=[
            format!("github{}_{}","_pat","Q".repeat(22)),
            format!("gl{}-{}","pat","Q".repeat(20)),
            format!("x{}-1-{}","app","Q".repeat(16)),
            format!("np{}_{}","m","Q".repeat(36)),
            format!("AS{}{}","IA","Q".repeat(16)),
            // These are fabricated display-shape fixtures, not usable credentials.
            format!("M{}.{}.{}","Q".repeat(23),"Q".repeat(6),"Q".repeat(27)),
            format!("12345:AA{}","Q".repeat(30)),
        ];
        for header in [
            format!("Authorization: Basic {fixture}"),
            format!("aUtHoRiZaTiOn: bAsIc\t{fixture}"),
            format!(r#"{{"authorization":"Basic {fixture}"}}"#),
        ] {
            let original=format!("before safe words\n{header}\n{}\nafter safe words",tokens.join("\n"));
            let mut transcript=Transcript::default();
            transcript.apply(vec![
                json!({"recordType":"mission.event","event":{"sequence":1,"type":"tool.started","occurredAt":"2026-01-01T00:00:00Z","payload":{"itemId":"read","name":"Read"}}}),
                json!({"recordType":"mission.event","event":{"sequence":2,"type":"tool.completed","occurredAt":"2026-01-01T00:00:00Z","payload":{"itemId":"read","name":"Read","output":original}}}),
            ]);
            let output=transcript.items.iter().find_map(|item|match item {
                Item::Tool {detail,..}=>Some(detail.output.as_str()),_=>None,
            }).expect("actual folded tool output");
            assert!(!output.contains(&fixture),"encoded fixture value remains in displayed tool output");
            for (i,token) in tokens.iter().enumerate() {
                assert!(!output.contains(token),"provider shape {i} remains in displayed tool output");
            }
            assert!(output.contains("before safe words")&&output.contains("after safe words"));
            assert!(output.contains("[redacted]"));
            assert_eq!(redact_secrets(output),output,"the display scrub is stable");
        }
    }

    #[test]
    fn job254_basic_header_is_recognized_but_ordinary_basic_words_are_not() {
        let fixture=crate::runtime::opencode_serve::base64(b"sample:sample");
        let text=format!("The output says Authorization: Basic {fixture}");
        assert_eq!(secret_in(&text),Some("a password or key"));
        let ordinary="Basic authentication is described in the documentation. The authorization header's name appears here.";
        assert_eq!(secret_in(ordinary),None);
        assert_eq!(redact_secrets(ordinary),ordinary);
        assert_eq!(scrub_secrets(ordinary),(ordinary.to_owned(),0));
    }

    /// An arriving reply is scrubbed again only when the gate says so: whatever the scrub would change has to open it.
    #[test]
    fn the_quick_check_opens_for_everything_the_scrub_changes() {
        let body = "Ab1".repeat(20);
        let values = [
            format!("Bearer {body}"), format!("sk-{body}"), format!("pk-{body}"), format!("eyJ{body}.eyJ{body}.{body}"),
            format!("AIza{}", &body[..35]), format!("hf_{body}"), format!("password: {body}"), format!("gh{}_{body}", "p"),
            format!("github_pat_{body}"), format!("glpat-{body}"), format!("xoxb-{body}"), format!("xapp-1-{body}"),
            format!("AKIA{}", "A1".repeat(8)), format!("M{}.{}.{}", &body[..24], &body[..6], &body[..30]),
            format!("12345678:AA{}", &body[..33]), format!("npm_{}", &body[..36]), "a\0b".to_owned(),
        ];
        for value in &values {
            assert_ne!(redact_secrets(value), *value, "the scrub changes {value:?}");
            assert!(display_scrub_may_match(value), "{value:?}");
        }
        // Digits of another script are no token, for the scrub or for the check.
        let elsewhere = format!("1\u{662}\u{663}\u{664}\u{665}\u{666}:AA{}", &body[..33]);
        assert!(display_scrub_may_match(&elsewhere) || redact_secrets(&elsewhere) == elsewhere);
    }

    // case: packages/runtime-adapters/src/codex-events.ts:455-475 — strip NUL first, then apply all rules in order.
    #[test]
    fn display_scrub_keeps_later_replacements_and_drops_nul() {
        let text = "A\0 Bearer __FAKE_FIXTURE__ ; \"refreshToken\":\"synthetic-test-only\" ; Z";
        assert_eq!(crate::ledger::scrub(text), "A Bearer [redacted] ; \"refreshToken\":\"[redacted]\" ; Z");
    }
}

#[cfg(test)]
#[path = "secrets_electron_cases_tests.rs"]
mod secrets_electron_cases_tests;
