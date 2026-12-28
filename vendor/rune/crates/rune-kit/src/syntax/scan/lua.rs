//! Lua's long brackets (with matching equals) serve strings and block comments.
use super::*;
use Syntax::*;

fn long_bracket(s: &[u8], i: usize, end: usize) -> Option<usize> {
    if at(s,i,end)!=b'[' { return None; }
    let mut j=i+1;
    while at(s,j,end)==b'=' && j-i<=64 { j+=1; }
    if at(s,j,end)!=b'[' { return None; }
    let width=j-i-1;
    j+=1;
    while j<end {
        if s[j]==b']' {
            let mut k=j+1;
            while at(s,k,end)==b'=' { k+=1; }
            if k-j-1==width && at(s,k,end)==b']' { return Some(k+1); }
            j=k;
        } else { j+=1; }
    }
    Some(end)
}

pub(super) fn lua(s: &[u8], mut i: usize, end: usize, out: &mut Out) {
    while i<end && !out.full {
        let a=i;
        let b=s[i];
        if starts(s,i,end,b"--") {
            i=long_bracket(s,i+2,end).unwrap_or_else(||line_end(s,i,end));
            out.push(a,i,Comment);
        } else if b==b'[' && let Some(e)=long_bracket(s,i,end) {
            i=e;
            out.push(a,i,String);
        } else if matches!(b,b'"'|b'\'') {
            i=string_end(s,i,end,b,false);
            out.push(a,i,String);
        } else if b.is_ascii_digit() {
            i=ident_end(s,i+1,end,b".");
            out.push(a,i,Number);
        } else if is_ident_start(b) {
            i=ident_end(s,i+1,end,b"");
            let w=&s[a..i];
            if [b"nil".as_slice(),b"true",b"false"].contains(&w) { out.push(a,i,Number); }
            else if ["and","break","do","else","elseif","end","for","function","goto","if","in","local","not","or","repeat","return","then","until","while"].iter().any(|w2|w==w2.as_bytes()) {
                out.push(a,i,Keyword);
            } else {
                let mut j=i;
                while at(s,j,end).is_ascii_whitespace() { j+=1; }
                if matches!(at(s,j,end),b'('|b'{'|b'"'|b'\'') { out.push(a,i,Function); }
            }
        } else {
            i+=1;
            if b"[]{}(),;=.+-*/%^#<>:~".contains(&b) { out.push(a,i,Punctuation); }
        }
    }
}
