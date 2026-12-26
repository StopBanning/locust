//! Windows batch source, with DOS command names, labels, percent expansions and caret escapes.
use super::*;
use Syntax::*;
const COMMANDS: &[&str]=&["assoc","break","call","cd","chcp","chdir","cls","color","copy","date","del","dir","echo","endlocal","erase","exit","for","ftype","goto","if","md","mkdir","move","path","pause","popd","prompt","pushd","rd","ren","rename","rmdir","set","setlocal","shift","start","time","title","type","ver","verify","vol"];

fn expansion(s:&[u8],i:usize,end:usize)->Option<usize> {
    let b=s[i];
    let k=i+1;
    if b==b'%' && at(s,k,end).is_ascii_digit() { return Some(k+1); }
    if b==b'%' && at(s,k,end)==b'*' { return Some(k+1); }
    if b==b'%' && at(s,k,end)==b'%' && at(s,k+1,end).is_ascii_alphabetic() { return Some(k+2); }
    if b==b'%' && at(s,k,end)==b'~' {
        let mut j=k+1;
        while j<end && s[j].is_ascii_alphabetic() && j-k<16 { j+=1; }
        if at(s,j,end).is_ascii_digit() { return Some(j+1); }
    }
    (k..end.min(k+512)).take_while(|&j|s[j]!=b'\n').find(|&j|s[j]==b).map(|j|j+1)
}

pub(super) fn batch(s:&[u8],mut i:usize,end:usize,out:&mut Out) {
    let mut command=true;
    let mut quote=false;
    while i<end && !out.full {
        let a=i;
        let b=s[i];
        if b==b'\n' { command=true;quote=false;i+=1; }
        else if b==b'^' { i=(i+1+utf8_len(at(s,i+1,end))).min(end); }
        else if matches!(b,b'%'|b'!') && let Some(e)=expansion(s,i,end) { i=e;out.push(a,i,Property); }
        else if b==b'"' { quote=!quote;i+=1;out.push(a,i,String); }
        else if quote {
            i+=1;
            while i<end && !matches!(s[i],b'\n'|b'"'|b'%'|b'!'|b'^') { i+=1; }
            out.push(a,i,String);
        } else if command && starts(s,i,end,b"::") {
            i=line_end(s,i,end);out.push(a,i,Comment);
        } else if command && b==b':' {
            i=line_end(s,i,end);out.push(a,i,Type);
        } else if is_ident_start(b) {
            i=ident_end(s,i+1,end,b"-.\\");
            let w=&s[a..i];
            if command && w.eq_ignore_ascii_case(b"rem") { i=line_end(s,i,end);out.push(a,i,Comment); }
            else if command && COMMANDS.iter().any(|c|w.eq_ignore_ascii_case(c.as_bytes())) { out.push(a,i,Function); }
            else if ["do","in","else","not","exist","defined","errorlevel","equ","neq","lss","leq","gtr","geq"].iter().any(|c|w.eq_ignore_ascii_case(c.as_bytes())) { out.push(a,i,Keyword); }
            command=false;
        } else {
            i+=1;
            if b"()|&<>".contains(&b) { out.push(a,i,Punctuation);command=true; }
            else if b==b'@' && command { out.push(a,i,Punctuation); }
            else if !b.is_ascii_whitespace() { command=false; }
        }
    }
}
