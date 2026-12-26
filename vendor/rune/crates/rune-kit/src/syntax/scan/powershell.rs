//! PowerShell, not POSIX shell: backtick escapes, doubled quotes, variables and cmdlets.
use super::*;
use Syntax::*;
const WORDS: &[&str] = &["begin","break","catch","class","continue","data","define","do","dynamicparam","else","elseif","end","enum","exit","filter","finally","for","foreach","from","function","if","in","param","process","return","switch","throw","trap","try","until","using","while","workflow"];

fn word_is(s: &[u8], words: &[&str]) -> bool {
    words.iter().any(|w| s.eq_ignore_ascii_case(w.as_bytes()))
}

fn variable(s: &[u8], i: usize, end: usize) -> usize {
    if starts(s,i,end,b"${") {
        let mut k=i+2;
        while k<end.min(i+512) && !matches!(s[k],b'}'|b'\n') { k+=1; }
        if at(s,k,end)==b'}' { k+1 } else { i+1 }
    } else if matches!(at(s,i+1,end),b'?'|b'^'|b'$') { i+2 }
    else { ident_end(s,i+1,end,b":") }
}

fn quoted(s: &[u8], i: usize, end: usize, out: &mut Out) -> usize {
    let q=s[i];
    let mut k=i+1;
    let mut part=i;
    while k<end && !out.full {
        if q==b'"' && s[k]==b'`' { k=(k+2).min(end); }
        else if s[k]==q {
            k+=1;
            if at(s,k,end)==q { k+=1; } else { break; }
        } else if q==b'"' && s[k]==b'$' {
            let e=variable(s,k,end);
            if e>k+1 {
                out.push(part,k,String);
                out.push(k,e,Property);
                part=e;
                k=e;
            } else { k+=1; }
        } else { k+=1; }
    }
    out.push(part,k,String);
    k
}

pub(super) fn powershell(s: &[u8], mut i: usize, end: usize, out: &mut Out) {
    while i<end && !out.full {
        let start=i;
        let b=s[i];
        if b==b'#' {
            i=line_end(s,i,end);
            out.push(start,i,Comment);
        } else if starts(s,i,end,b"<#") {
            i=find(s,i+2,end,b"#>").map_or(end,|p|p+2);
            out.push(start,i,Comment);
        } else if b==b'@' && matches!(at(s,i+1,end),b'"'|b'\'')
            && matches!(at(s,i+2,end),b'\r'|b'\n') {
            let q=s[i+1];
            i=(line_end(s,i+2,end)+1).min(end);
            while i<end {
                if at(s,i,end)==q && at(s,i+1,end)==b'@' { i+=2; break; }
                i=(line_end(s,i,end)+1).min(end);
            }
            out.push(start,i,String);
        } else if matches!(b,b'"'|b'\'') {
            i=quoted(s,i,end,out);
        } else if b==b'`' {
            i=(i+1+utf8_len(at(s,i+1,end))).min(end);
        } else if b==b'$' {
            i=variable(s,i,end);
            let kind=if word_is(&s[start..i],&["$true","$false","$null"]) { Number } else { Property };
            out.push(start,i,kind);
        } else if b.is_ascii_digit() {
            i=ident_end(s,i+1,end,b".");
            out.push(start,i,Number);
        } else if b==b'-' && is_ident_start(at(s,i+1,end)) {
            i=ident_end(s,i+1,end,b"-");
            let kind=if word_is(&s[start..i],&["-eq","-ne","-lt","-le","-gt","-ge","-like","-notlike","-match","-notmatch","-contains","-notcontains","-in","-notin","-and","-or","-xor","-not","-is","-isnot","-as","-replace","-split","-join","-ceq","-ieq"]) { Keyword } else { Parameter };
            out.push(start,i,kind);
        } else if is_ident_start(b) {
            i=ident_end(s,i+1,end,b"-");
            let w=&s[start..i];
            if word_is(w,WORDS) { out.push(start,i,Keyword); }
            else if w.iter().position(|&c| c==b'-').is_some_and(|p| p>0 && p+1<w.len() && w[p+1].is_ascii_alphabetic()) {
                out.push(start,i,Function);
            }
        } else {
            i+=1;
            if b"[]{}(),;=|!+*/<>.:@&".contains(&b) { out.push(start,i,Punctuation); }
        }
    }
}
