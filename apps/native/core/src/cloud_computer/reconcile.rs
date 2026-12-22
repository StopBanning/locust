//! Accept only a complete, account-bound REST result. GitHub may answer 404
//! for a private resource instead of revealing that the caller cannot see it.
//! https://docs.github.com/en/rest/using-the-rest-api/troubleshooting-the-rest-api#404-not-found-for-an-existing-resource
use super::{CloudComputerHost, CommandAnswer, valid_name, valid_repo, words};
use serde_json::Value;
use std::collections::BTreeMap;

pub(super) const UNCLEAR: &str = "Locust has a receipt for this repository’s cloud computer, but GitHub did not list it. No new computer was started.";
pub(super) const UNBOUND: &str = "Locust has a cloud computer receipt, but GitHub did not list it. With no confirmed account on this receipt, Locust cannot tell whether it is gone. No new computer was started.";
pub(super) const CLEARED: &str = "GitHub confirms your previous cloud computer is gone. Locust cleared its receipt. Choose Set up again if you want a new computer.";

pub(super) const REMOVE_UNCLEAR: &str = "Locust could not confirm this cloud computer under its recorded GitHub account. Its receipt was kept.";

pub(super) enum Named {
    Present(u64),
    Gone,
    Unclear,
}

struct Http {
    status: u16,
    headers: BTreeMap<String, String>,
    body: Value,
}

fn parse(answer: &CommandAnswer) -> Option<Http> {
    // gh pkg/cmd/api/api.go processResponse: --include prints status/headers
    // then the unfiltered body. The shell runner bounds both output streams.
    let stdout = std::str::from_utf8(&answer.stdout)
        .ok()?
        .replace("\r\n", "\n");
    let (head, body) = stdout.split_once("\n\n")?;
    let mut lines = head.lines();
    let mut first = lines.next()?.split_ascii_whitespace();
    if !matches!(first.next()?, "HTTP/1.1" | "HTTP/2" | "HTTP/2.0") {
        return None;
    }
    let status = first.next()?.parse().ok()?;
    let mut headers = BTreeMap::new();
    for line in lines {
        let (name, value) = line.split_once(':')?;
        let name = name.to_ascii_lowercase();
        if matches!(
            name.as_str(),
            "x-oauth-scopes" | "x-github-sso" | "retry-after" | "x-ratelimit-remaining" | "link"
        ) && headers.insert(name, value.trim().to_owned()).is_some()
        {
            return None;
        }
    }
    Some(Http {
        status,
        headers,
        body: serde_json::from_str(body).ok()?,
    })
}

impl Http {
    fn scope(&self) -> bool {
        self.headers
            .get("x-oauth-scopes")
            .is_some_and(|scopes| scopes.split(',').any(|s| s.trim() == "codespace"))
            && !self.headers.contains_key("x-github-sso")
            && !self.headers.contains_key("retry-after")
            && self
                .headers
                .get("x-ratelimit-remaining")
                .is_none_or(|n| n.parse::<u64>().is_ok_and(|remaining| remaining > 0))
    }

    fn okay(&self, answer: &CommandAnswer) -> bool {
        self.status == 200 && answer.code == 0 && answer.stderr.is_empty()
    }
}

impl CloudComputerHost<'_> {
    fn get(&self, path: &str) -> CommandAnswer {
        self.gh(
            words(&["api", "--hostname", "github.com", "--include", path]),
            None,
            30,
        )
    }

    pub(super) fn signed_cloud_account(&self) -> Option<u64> {
        let answer = self.get("user");
        let http = parse(&answer)?;
        (http.okay(&answer) && http.scope()).then_some(())?;
        http.body["id"].as_u64().filter(|id| *id > 0)
    }

    pub(super) fn named_status(&self, name: &str, repo: &str, recorded: Option<u64>) -> Named {
        if !valid_name(name) || !valid_repo(repo) {
            return Named::Unclear;
        }
        let Some(account) = self.signed_cloud_account() else {
            return Named::Unclear;
        };
        if recorded.is_some_and(|owner| owner != account) {
            return Named::Unclear;
        }
        // https://docs.github.com/en/rest/codespaces/codespaces#get-a-codespace-for-the-authenticated-user
        let answer = self.get(&format!("user/codespaces/{name}"));
        let Some(http) = parse(&answer).filter(Http::scope) else {
            return Named::Unclear;
        };
        if http.okay(&answer) {
            if http.body["name"].as_str() == Some(name)
                && http.body["owner"]["id"].as_u64() == Some(account)
                && http.body["repository"]["full_name"]
                    .as_str()
                    .is_some_and(|held| held.eq_ignore_ascii_case(repo))
                && self.signed_cloud_account() == Some(account)
            {
                return Named::Present(account);
            }
            return Named::Unclear;
        }

        // cli/cli pkg/cmd/api/api.go:520–532,645–646 writes the message/status
        // to stderr; extra scope/SSO suggestions make the result ambiguous.
        if recorded != Some(account)
            || http.status != 404
            || answer.code != 1
            || http.body["message"].as_str() != Some("Not Found")
            || std::str::from_utf8(&answer.stderr).ok().map(str::trim)
                != Some("gh: Not Found (HTTP 404)")
        {
            return Named::Unclear;
        }
        // A 404 can mask lost access. Require an authenticated, scoped
        // Codespaces read for the exact repository; mere existence of a public
        // repository is not evidence of Codespaces permission.
        // https://docs.github.com/en/rest/codespaces/codespaces#list-codespaces-in-a-repository-for-the-authenticated-user
        let repository = self.get(&format!("repos/{repo}/codespaces"));
        let visible = parse(&repository).is_some_and(|check| {
            check.okay(&repository)
                && check.scope()
                && !check.headers.contains_key("link")
                && check.body["codespaces"].as_array().is_some_and(|spaces| {
                    check.body["total_count"].as_u64() == Some(spaces.len() as u64)
                        && spaces
                            .iter()
                            .all(|space| space["name"].as_str().is_some_and(|held| held != name))
                })
        });
        if visible && self.signed_cloud_account() == Some(account) {
            Named::Gone
        } else {
            Named::Unclear
        }
    }
}
