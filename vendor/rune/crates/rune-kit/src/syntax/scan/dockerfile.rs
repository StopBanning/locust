//! Dockerfile instruction names and arguments. Shell-form RUN/CMD/ENTRYPOINT
//! use the shell scanner; JSON-form COPY/ADD/RUN/CMD/ENTRYPOINT/SHELL use JSON.
use super::*;

const INSTRUCTIONS: &[&str] = &["FROM", "RUN", "CMD", "LABEL", "MAINTAINER", "EXPOSE", "ENV", "ADD", "COPY", "ENTRYPOINT", "VOLUME", "USER", "WORKDIR", "ARG", "ONBUILD", "STOPSIGNAL", "HEALTHCHECK", "SHELL"];

pub(super) fn dockerfile(s: &[u8], mut i: usize, end: usize, out: &mut Out, depth: u8) {
    use Syntax::*;
    while i < end && !out.full {
        let mut le = line_end(s, i, end);
        while matches!(at(s, i, le), b' ' | b'\t') { i += 1; }
        if i >= le { i = (le + 1).min(end); continue; }
        if s[i] == b'#' { out.push(i, le, Comment); i = (le + 1).min(end); continue; }
        let word = i;
        i = ident_end(s, i, le, &[]);
        let instruction = &s[word..i];
        if !is_word_ci(instruction, INSTRUCTIONS) { i = (le + 1).min(end); continue; }
        out.push(word, i, Keyword);
        // Use the logical instruction as one shell/string range, including
        // its continued lines. The forward scan is bounded by MAX_SOURCE.
        while le < end {
            let clean = if le > i && s[le-1] == b'\r' { le-1 } else { le };
            if clean <= i || s[clean-1] != b'\\' { break; }
            le = line_end(s, le + 1, end);
        }
        while matches!(at(s, i, le), b' ' | b'\t') { i += 1; }
        if at(s, i, le) == b'[' && is_word_ci(instruction, &["ADD", "COPY", "RUN", "CMD", "ENTRYPOINT", "SHELL", "VOLUME"]) {
            c_like(s, i, le, Lang::Json, out, depth);
        } else if is_word_ci(instruction, &["RUN", "CMD", "ENTRYPOINT"]) {
            shell(s, i, le, out, depth);
        } else {
            // Image, paths, environment values and options are arguments,
            // not shell commands. Quoted contents stay part of the string.
            out.push(i, le, String);
        }
        i = (le + 1).min(end);
    }
}
