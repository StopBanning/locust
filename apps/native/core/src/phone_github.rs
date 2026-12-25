//! GitHub's own answer for a browser's sealed, one-use sign-in token.
//! Electron main/phone-anywhere.ts:105–114; main/index.ts:10685–10689.
use std::{io::Read,time::Duration};

const GITHUB_API:&str="https://api.github.com";
const WITHIN:Duration=Duration::from_secs(10);
const MOST:usize=1024*1024;
const SAFE_INTEGER:f64=9_007_199_254_740_991.0;

fn endpoint(named:Option<&str>)->Option<String>{
    let named=named.map(str::trim).unwrap_or("");
    let authority=named.strip_prefix("https://").or_else(||named.strip_prefix("http://"));
    // Electron's stand-in accepts only an origin (no path). A literal
    // non-GitHub authority is additionally accepted only on this computer:
    // a mistyped stand-in must not receive the bearer token.
    let base=if authority.is_some_and(|a|!a.is_empty()&&!a.chars().any(|c|c.is_whitespace()||c=='/')){
        named
    }else{GITHUB_API};
    let url=url::Url::parse(base).ok()?;
    if !url.username().is_empty()||url.password().is_some()||url.query().is_some()||url.fragment().is_some()||url.path()!="/"{return None;}
    let own=url.scheme()=="https"&&url.host_str()==Some("api.github.com")&&url.port().is_none();
    let local=match url.host()?{
        url::Host::Ipv4(ip)=>ip.is_loopback(),
        url::Host::Ipv6(ip)=>ip.is_loopback(),
        url::Host::Domain(_)=>false, // literal loopback only, no DNS substitution
    };
    if !own&&!local{return None;}
    Some(format!("{}/user",url.as_str().trim_end_matches('/')))
}

pub fn github_user(token:&str)->Option<u64>{
    if !super::is_github_token(token){return None;}
    let endpoint=endpoint(std::env::var("LOCUST_GITHUB_API").ok().as_deref())?;
    user_at(token,&endpoint,WITHIN)
}

fn user_at(token:&str,endpoint:&str,within:Duration)->Option<u64>{
    // No redirects, even another HTTPS location. Never retain or surface
    // an HTTP error, headers or body; the caller has the fixed refusal.
    let agent=ureq::AgentBuilder::new().redirects(0).try_proxy_from_env(false).timeout(within).max_idle_connections(0).build();
    let answer=agent.get(endpoint)
        .set("authorization",&format!("Bearer {token}"))
        .set("accept","application/vnd.github+json")
        .set("user-agent","Locust").call().ok()?;
    if !(200..300).contains(&answer.status()){return None;}
    let mut bytes=Vec::new();
    answer.into_reader().take((MOST+1) as u64).read_to_end(&mut bytes).ok()?;
    if bytes.len()>MOST{return None;}
    let answer:serde_json::Value=serde_json::from_slice(&bytes).ok()?;
    let id=answer.get("id")?.as_f64()?;
    (id>0.0&&id<=SAFE_INTEGER&&id.fract()==0.0).then_some(id as u64)
}

#[cfg(test)]
#[path="phone_github_tests.rs"]
mod tests;
