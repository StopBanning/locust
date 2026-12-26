//! Standalone PHP and Ruby source. PHP may switch into markup between explicit tags.
use super::*;
use Syntax::*;
const PHP_WORDS:&[&str]=&["abstract","and","array","as","break","callable","case","catch","class","clone","const","continue","declare","default","do","echo","else","elseif","empty","enddeclare","endfor","endforeach","endif","endswitch","endwhile","enum","eval","exit","extends","final","finally","fn","for","foreach","function","global","goto","if","implements","include","include_once","instanceof","insteadof","interface","isset","list","match","namespace","new","or","print","private","protected","public","readonly","require","require_once","return","static","switch","throw","trait","try","unset","use","var","while","xor","yield"];
const RUBY_WORDS:&[&str]=&["alias","and","begin","break","case","class","def","defined?","do","else","elsif","end","ensure","for","if","in","module","next","not","or","redo","rescue","retry","return","self","super","then","undef","unless","until","when","while","yield"];

fn next_php_tag(s:&[u8], i:usize, end:usize) -> Option<usize> {
    (i..end).find(|&j| starts(s,j,end,b"<?=") || (j+5<=end && s[j..j+5].eq_ignore_ascii_case(b"<?php")))
}

pub(super) fn php_ruby(s:&[u8],mut i:usize,end:usize,lang:Lang,out:&mut Out,depth:u8) {
    let php=lang==Lang::Php;
    let mut in_code=!php || next_php_tag(s,i,end).is_none();
    while i<end && !out.full {
        let a=i;
        let b=s[i];
        if php && !in_code {
            let next=next_php_tag(s,i,end).unwrap_or(end);
            if depth<MAX_DEPTH { markup(s,i,next,out,depth+1); }
            i=next;
            if i<end {
                let w=if starts(s,i,end,b"<?="){3}else{5};
                out.push(i,i+w,Keyword);
                i+=w;
            }
            in_code=true;
        } else if php && starts(s,i,end,b"?>") {
            i+=2;out.push(a,i,Keyword);in_code=false;
        } else if (b==b'#' && !(php && at(s,i+1,end)==b'[')) || (php && starts(s,i,end,b"//")) {
            i=line_end(s,i,end);out.push(a,i,Comment);
        } else if php && starts(s,i,end,b"/*") {
            i=find(s,i+2,end,b"*/").map_or(end,|j|j+2);out.push(a,i,Comment);
        } else if !php && (i==0 || s[i-1]==b'\n') && starts(s,i,end,b"=begin") && at(s,i+6,end).is_ascii_whitespace() {
            i=(line_end(s,i,end)+1).min(end);
            while i<end {
                if starts(s,i,end,b"=end") && (i+4==end || at(s,i+4,end).is_ascii_whitespace()) { i=line_end(s,i,end);break; }
                i=(line_end(s,i,end)+1).min(end);
            }
            out.push(a,i,Comment);
        } else if matches!(b,b'"'|b'\''|b'`') {
            i=string_end(s,i,end,b,true);out.push(a,i,String);
        } else if b==b'$' || (!php && b==b'@') {
            i=ident_end(s,i+1,end,if php {b""} else {b"@"});
            out.push(a,i,Property);
        } else if !php && b==b':' && is_ident_start(at(s,i+1,end)) {
            i=ident_end(s,i+1,end,b"!?");out.push(a,i,Property);
        } else if b.is_ascii_digit() {
            i=ident_end(s,i+1,end,b".");out.push(a,i,Number);
        } else if is_ident_start(b) {
            i=ident_end(s,i+1,end,if php {b""}else{b"!?"});
            let w=&s[a..i];
            let words=if php{PHP_WORDS}else{RUBY_WORDS};
            if words.iter().any(|k|if php{w.eq_ignore_ascii_case(k.as_bytes())}else{w==k.as_bytes()}) {
                out.push(a,i,Keyword);
            } else if ["true","false",if php{"null"}else{"nil"}].iter().any(|k|if php{w.eq_ignore_ascii_case(k.as_bytes())}else{w==k.as_bytes()}) {
                out.push(a,i,Number);
            } else if b.is_ascii_uppercase() { out.push(a,i,Type); }
            else {
                let mut j=i;
                while at(s,j,end).is_ascii_whitespace(){j+=1;}
                if at(s,j,end)==b'(' {out.push(a,i,Function);}
            }
        } else {
            i+=1;
            if b"[]{}(),;=.+-*/%<>:!&|~?\\^".contains(&b){out.push(a,i,Punctuation);}
        }
    }
}
