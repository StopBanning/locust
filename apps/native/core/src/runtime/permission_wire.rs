//! Per-connection mutual proof for a registered Windows permission pipe.
//! A local pipe name can be visible, and can be reused after a process dies.
//! Neither a name nor a stranger's answer authorizes sending input or allowing
//! a tool. The per-run capability is never sent over the pipe.
use hmac::{Hmac, Mac};
use serde_json::Value;
use sha2::Sha256;
use subtle::ConstantTimeEq;

pub(super) fn nonce(word: &str) -> bool {
    word.len() == 64 && word.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub(super) fn proof(token: &str, direction: &str, client: &str, server: &str, payload: &Value) -> Option<String> {
    if !nonce(token) || !nonce(client) || !nonce(server) { return None; }
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(token.as_bytes()).ok()?;
    mac.update(b"locust-permission-pipe-v1\0");
    mac.update(direction.as_bytes());
    mac.update(b"\0");
    mac.update(client.as_bytes());
    mac.update(server.as_bytes());
    mac.update(&serde_json::to_vec(payload).ok()?);
    Some(mac.finalize().into_bytes().iter().map(|b| format!("{b:02x}")).collect())
}

pub(super) fn verified(token: &str, direction: &str, client: &str, server: &str, payload: &Value, received: &str) -> bool {
    proof(token,direction,client,server,payload).is_some_and(|want|
        received.len() == want.len() && bool::from(want.as_bytes().ct_eq(received.as_bytes())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn word(n: char) -> String { std::iter::repeat_n(n,64).collect() }

    #[test]
    fn job250_permission_pipe_proof_binds_both_peers_direction_and_contents() {
        let key = word('a'); // public-guard: allow (made-up fixture)
        let client = word('b');
        let server = word('c');
        let request = json!({"tool_name":"mcp__fixture__read","input":{"text":"café"}});
        let receipt = proof(&key,"request",&client,&server,&request).unwrap();
        assert!(verified(&key,"request",&client,&server,&request,&receipt));
        for (candidate, direction, asked, replied, payload) in [
            (word('d'),"request",client.clone(),server.clone(),request.clone()),
            (key.clone(),"answer",client.clone(),server.clone(),request.clone()),
            (key.clone(),"request",word('d'),server.clone(),request.clone()),
            (key.clone(),"request",client.clone(),word('d'),request.clone()),
            (key.clone(),"request",client.clone(),server.clone(),json!({"tool_name":"mcp__fixture__write"})),
        ] {
            assert!(!verified(&candidate,direction,&asked,&replied,&payload,&receipt));
        }
        assert!(!verified(&key,"request",&client,&server,&request,""));
        assert!(!verified("", "request", &client, &server, &request, &receipt));
    }

    #[test]
    fn job250_permission_pipe_proof_refuses_malformed_credentials_and_challenges() {
        let token=word('a'); // public-guard: allow (made-up fixture)
        let client=word('b');
        let server=word('c');
        let body=json!({"tool_name":"mcp__fixture__read","input":{}});
        let good=proof(&token,"request",&client,&server,&body).unwrap();
        for bad in ["".to_owned(), "a".repeat(63), "a".repeat(65), word('A'), word('g'), word('é')] {
            assert!(!nonce(&bad), "not an exact lowercase 32-byte hexadecimal word");
            assert!(proof(&bad,"request",&client,&server,&body).is_none());
            assert!(proof(&token,"request",&bad,&server,&body).is_none());
            assert!(proof(&token,"request",&client,&bad,&body).is_none());
            assert!(!verified(&bad,"request",&client,&server,&body,&good));
            assert!(!verified(&token,"request",&bad,&server,&body,&good));
            assert!(!verified(&token,"request",&client,&bad,&body,&good));
        }
        for malformed in ["".to_owned(),good[..63].to_owned(),format!("{good}0"),good.to_ascii_uppercase(),word('g')] {
            assert!(!verified(&token,"request",&client,&server,&body,&malformed));
        }
    }

}
