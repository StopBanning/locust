//! The local pictures a finished reply links to (Electron's `shared/local-image-link.ts` and `replyPictures.ts`, 1 Dec
//! 2026).
//!
//! Antigravity reports a render it made as a plain Markdown link to a file URL -- `[lineup-2.png](file:///…/lineup-2.png)`
//! -- which its own window draws as the picture. Locust drew the file name only. Now the link stays where it was written
//! and the picture is drawn in a strip under the reply, captioned with the link's words.
//!
//! This decides only which links name a local picture, and which path. Whether that path may be read is the window's
//! `workspace_image` check (the conversation's folder, or a file the teammate's own record names; 8 MB; never SVG). What
//! is refused here never reaches that check: every web address (local-first: a reply never makes this app fetch
//! anything), every scheme but `file:`, a `file:` URL naming another machine, a `\\server\share` or `//server/share` path,
//! and anything that is not a format the app paints.

use crate::image_files::is_image_path;

/// More than this many and the rest stay links: a reply listing a folder of renders is not a gallery.
pub const MAX_REPLY_PICTURES: usize = 12;

/// One local picture a reply links to: the link's target as written, the path it names, and the link's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplyPictureLink {
    pub href: String,
    pub path: String,
    pub caption: String,
}

/// The path on this computer a link names, when it is a local picture.
pub fn local_image_path(href: &str) -> Option<String> {
    let trimmed = href.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 || trimmed.chars().any(char::is_control) {
        return None;
    }
    let drive = crate::static_regex!(r"(?i)^[a-z]:[\\/]");
    let scheme = crate::static_regex!(r"(?i)^[a-z][a-z\d+.-]*:");
    let path = if scheme.is_match(trimmed) && !drive.is_match(trimmed) {
        if !trimmed.get(..5).is_some_and(|s| s.eq_ignore_ascii_case("file:")) {
            return None;
        }
        // Electron shared/local-image-link.ts:35–43 (3dd0bca, the
        // original linked-picture port): parse the spelling, not the
        // local OS's file URL conversion. No filesystem access here.
        // A Windows drive keeps its slash form even on Windows; a Unix
        // path remains words until the host's checked folder read.
        let rest=crate::static_regex!(r"(?i)^file://(?:localhost)?(/[^?#]*)$").captures(trimmed)?;
        let mut path=decode_file_path(rest.get(1)?.as_str())?;
        // `file:///C:/x.png` names `C:/x.png`, wherever this runs.
        if crate::static_regex!(r"(?i)^/[a-z]:[\\/]").is_match(&path) {
            path.remove(0);
        }
        path
    } else {
        trimmed.to_owned()
    };
    if path.starts_with("//") || path.starts_with("\\\\") || path.starts_with("/\\") || path.starts_with("\\/") || path.chars().any(char::is_control) {
        return None;
    }
    is_image_path(&path).then_some(path)
}

/// decodeURIComponent's strict UTF-8 and escape rules. Keep the original
/// slash spelling; neither this function nor its caller opens a file.
pub fn decode_file_path(raw:&str)->Option<String>{
    let raw=raw.as_bytes();
    let mut out=Vec::with_capacity(raw.len());
    let mut at=0;
    let hex=|byte:u8|match byte{
        b'0'..=b'9'=>Some(byte-b'0'),
        b'a'..=b'f'=>Some(byte-b'a'+10),
        b'A'..=b'F'=>Some(byte-b'A'+10),
        _=>None,
    };
    while at<raw.len(){
        if raw[at]==b'%' {
            let hi=hex(*raw.get(at+1)?)?;
            let lo=hex(*raw.get(at+2)?)?;
            out.push((hi<<4)|lo);
            at+=3;
        }else{
            out.push(raw[at]);
            at+=1;
        }
    }
    String::from_utf8(out).ok()
}

/// The local pictures a reply's links name, in the order written, each path once, at most [`MAX_REPLY_PICTURES`]. A
/// link in code -- a fenced block or a `span` -- is never one, and neither is `![]()` image syntax, which the reply
/// already draws where it stands.
/// Run for every reply on every rebuild of the thread, so its patterns are built once for the process and keep their
/// search caches (`static_regex!`), not handed out as fresh clones with empty ones (optimisation sweep O38); so are
/// [`local_image_path`]'s, which runs once per link.
pub fn reply_picture_links(body: &str) -> Vec<ReplyPictureLink> {
    // A link is `](` in the words, or the two parted by a code span, which is taken out below. Most replies have neither.
    if !body.contains("](") && !body.contains("]`") {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let fence = crate::static_regex!(r"^[ \t]{0,3}(`{3,}|~{3,})");
    let code_span = crate::static_regex!(r"`[^`\n]+`");
    let link = crate::static_regex!(r"(!?)\[([^\]\n]*)\]\(\s*<?([^)\s>]+)>?\s*\)");
    let mut open_fence: Option<String> = None;
    for line in body.lines() {
        if let Some(marker) = fence.captures(line).map(|c| c[1].to_owned()) {
            match &open_fence {
                None => open_fence = Some(marker),
                Some(open) if marker.starts_with(open.as_str()) && marker.chars().next() == open.chars().next() => open_fence = None,
                Some(_) => {}
            }
            continue;
        }
        if open_fence.is_some() {
            continue;
        }
        let prose = code_span.replace_all(line, "");
        for found in link.captures_iter(&prose) {
            if out.len() >= MAX_REPLY_PICTURES {
                return out;
            }
            if !found[1].is_empty() {
                continue;
            }
            let href = found[3].to_owned();
            let Some(path) = local_image_path(&href) else { continue };
            if !seen.insert(path.clone()) {
                continue;
            }
            let words = found[2].trim();
            let caption = if words.is_empty() { path.clone() } else { words.to_owned() };
            out.push(ReplyPictureLink { href, path, caption });
        }
    }
    out
}

#[cfg(test)]
#[path = "reply_pictures_tests.rs"]
mod tests;
