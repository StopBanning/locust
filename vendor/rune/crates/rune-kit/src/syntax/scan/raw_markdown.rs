//! Colour raw Markdown source (not rendered prose). Unclosed inline delimiters stay plain.
use super::*;
use Syntax::*;

fn run(s: &[u8], i: usize, end: usize, b: u8) -> usize {
    let mut j = i;
    while j < end && s[j] == b { j += 1; }
    j
}

// A short inline lookahead, independent of line length. Escape pairs stay whole.
fn close(s: &[u8], i: usize, end: usize, mark: &[u8]) -> Option<usize> {
    let stop = end.min(i + 512);
    let mut j = i;
    while j < stop {
        if s[j] == b'\\' { j += 2; }
        else if starts(s, j, stop, mark) { return Some(j + mark.len()); }
        else { j += 1; }
    }
    None
}

pub(super) fn raw_markdown(s: &[u8], mut i: usize, end: usize, out: &mut Out) {
    let mut fence: Option<(u8, usize)> = None;
    while i < end && !out.full {
        let le = line_end(s, i, end);
        let mut j = i;
        while at(s, j, le) == b' ' && j - i < 4 { j += 1; }
        let b = at(s, j, le);
        let n = if matches!(b, b'`' | b'~') { run(s, j, le, b) - j } else { 0 };
        if let Some((mark, width)) = fence {
            if j-i <= 3 && b == mark && n >= width && s[j+n..le].iter().all(u8::is_ascii_whitespace) {
                out.push(j, le, Punctuation);
                fence = None;
            } else { out.push(i, le, String); }
        } else if j-i <= 3 && n >= 3 {
            out.push(j, j+n, Punctuation);
            out.push(j+n, le, Type);
            fence = Some((b,n));
        } else {
            let hashes = run(s,j,le,b'#');
            if (1..=6).contains(&(hashes-j)) && at(s,hashes,le).is_ascii_whitespace() {
                out.push(j, le, Keyword);
            } else {
                // Lists and block quotes have a marker distinct from their text.
                if b == b'>' || (matches!(b,b'-'|b'+'|b'*') && at(s,j+1,le).is_ascii_whitespace()) {
                    out.push(j,j+1,Punctuation);
                    j += 1;
                } else if b.is_ascii_digit() {
                    let mut k=j;
                    while at(s,k,le).is_ascii_digit() && k-j<9 { k+=1; }
                    if matches!(at(s,k,le),b'.'|b')') && at(s,k+1,le).is_ascii_whitespace() {
                        out.push(j,k+1,Punctuation);
                        j=k+1;
                    }
                }
                while j < le && !out.full {
                    let b=s[j];
                    if b == b'\\' { j=(j+2).min(le); }
                    else if b == b'`' {
                        let k=run(s,j,le,b);
                        // Bounded scanning for equal-length code span delimiters.
                        let mut at=k;
                        let stop=le.min(k+512);
                        let mut matched=None;
                        while at<stop {
                            if s[at]==b {
                                let e=run(s,at,le,b);
                                if e-at==k-j { matched=Some(e); break; }
                                at=e;
                            } else { at+=1; }
                        }
                        if let Some(e)=matched { out.push(j,e,String); j=e; } else { j=k; }
                    } else if matches!(b,b'*'|b'_') {
                        let k=run(s,j,le,b);
                        if k-j<=3 && !at(s,k,le).is_ascii_whitespace() && k<le
                            && (b != b'_' || j==i || !s[j-1].is_ascii_alphanumeric())
                            && let Some(e)=close(s,k,le,&s[j..k]) {
                            out.push(j,e,Keyword);
                            j=e;
                        } else { j=k; }
                    } else if b==b'['
                        && let Some(k)=close(s,j+1,le,b"](")
                        && let Some(e)=close(s,k,le,b")") {
                        out.push(j,k,Property);
                        out.push(k,e,String);
                        j=e;
                    } else { j+=1; }
                }
            }
        }
        i=(le+1).min(end);
    }
}
