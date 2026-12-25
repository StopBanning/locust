use super::*;
use std::{io::{Read,Write},net::{TcpListener,TcpStream},sync::mpsc};

fn token()->String{format!("gho_{}","f".repeat(36))} // made-up token; public-guard: allow
fn accept(listener:&TcpListener)->TcpStream{
    listener.set_nonblocking(true).unwrap();
    let until=std::time::Instant::now()+Duration::from_secs(30);
    loop{match listener.accept(){
        Ok((stream,_))=>{stream.set_nonblocking(false).unwrap();return stream;},
        Err(e) if e.kind()==std::io::ErrorKind::WouldBlock=>{
            assert!(std::time::Instant::now()<until,"the local GitHub stand-in was not reached");
            std::thread::sleep(Duration::from_millis(5));
        },
        Err(e)=>panic!("stand-in accept failed: {e}"),
    }}
}
fn read_request(stream:&mut TcpStream){
    stream.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    let mut bytes=Vec::new();
    while !bytes.ends_with(b"\r\n\r\n"){
        let mut byte=[0];assert_eq!(stream.read(&mut byte).unwrap(),1);bytes.push(byte[0]);
        assert!(bytes.len()<16384);
    }
    let request=String::from_utf8(bytes).unwrap().to_ascii_lowercase();
    assert!(request.starts_with("get /user http/1.1\r\n"));
    assert!(request.contains(&format!("\r\nauthorization: bearer {}\r\n",token())), "authorization header missing or wrong");
    assert!(request.contains("\r\naccept: application/vnd.github+json\r\n"));
    assert!(request.contains("\r\nuser-agent: locust\r\n"));
}

fn response(status:&str,body:&str,extra:&str)->Option<u64>{
    let listener=TcpListener::bind("127.0.0.1:0").unwrap();
    let address=endpoint(Some(&format!("http://{}",listener.local_addr().unwrap()))).unwrap();
    let answer=format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n{extra}\r\n{body}",body.len());
    let server=std::thread::spawn(move||{
        let mut stream=accept(&listener);
        read_request(&mut stream);
        let _=stream.write_all(answer.as_bytes());
    });
    let got=user_at(&token(),&address,WITHIN);
    server.join().unwrap();
    got
}

#[test]
fn job229_a_github_user_requires_a_positive_safe_integer_and_2xx(){
    for (body,expected) in [
        ("{\"id\":42}",Some(42)),("{\"id\":4.2e1}",Some(42)),("{\"id\":0}",None),
        ("{\"id\":-7}",None),("{\"id\":42.5}",None),("{\"id\":9007199254740992}",None),
        ("{\"id\":\"42\"}",None),("{}",None),("not JSON",None),
    ]{
        assert_eq!(response("200 OK",body,""),expected);
    }
    assert_eq!(response("401 Unauthorized","{\"id\":42}",""),None);
    assert_eq!(response("204 No Content","",""),None);
    let large=format!("{{\"id\":42}}{}"," ".repeat(MOST));
    assert_eq!(response("200 OK",&large,""),None,"oversized answer is not an identity");
}

#[test]
fn job229_a_github_uses_only_its_own_origin_or_the_named_local_stand_in(){
    assert_eq!(endpoint(None).as_deref(),Some("https://api.github.com/user"));
    assert_eq!(endpoint(Some(" https://api.github.com ")).as_deref(),Some("https://api.github.com/user"));
    assert_eq!(endpoint(Some(" http://127.0.0.1:4311 ")).as_deref(),Some("http://127.0.0.1:4311/user"));
    assert_eq!(endpoint(Some("http://[::1]:4311")).as_deref(),Some("http://[::1]:4311/user"));
    // The Electron's syntax ignores overrides with a path or whitespace.
    assert_eq!(endpoint(Some("http://127.0.0.1:4311/path")).as_deref(),Some("https://api.github.com/user"));
    for bad in ["https://outside.invalid","http://localhost:4311","http://api.github.com","https://api.github.com:8080",
        "http://name@127.0.0.1:4311","http://127.0.0.1:4311?query","http://127.0.0.1:4311#fragment"]{
        assert_eq!(endpoint(Some(bad)),None);
    }
}

#[test]
fn job229_a_github_never_follows_a_redirect_even_to_another_local_server(){
    let other=TcpListener::bind("127.0.0.1:0").unwrap();
    other.set_nonblocking(true).unwrap();
    let address=format!("Location: http://{}/user\r\n",other.local_addr().unwrap());
    assert_eq!(response("302 Found","{\"id\":42}",&address),None);
    assert!(matches!(other.accept(),Err(e) if e.kind()==std::io::ErrorKind::WouldBlock),"no request at the redirect destination");
}

#[test]
fn job229_a_github_timeout_includes_the_body(){
    assert_eq!(WITHIN,Duration::from_secs(10));
    let listener=TcpListener::bind("127.0.0.1:0").unwrap();
    let url=endpoint(Some(&format!("http://{}",listener.local_addr().unwrap()))).unwrap();
    let (entered,held)=mpsc::channel();let (release,wait)=mpsc::channel();
    let server=std::thread::spawn(move||{
        let mut stream=accept(&listener);
        read_request(&mut stream);
        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\n").unwrap();
        entered.send(()).unwrap();let _=wait.recv();
        let _=stream.write_all(b"{\"id\":42}");
    });
    let (done,answer)=mpsc::channel();
    let client=std::thread::spawn(move||{let _=done.send(user_at(&token(),&url,Duration::from_secs(1)));});
    held.recv_timeout(Duration::from_secs(30)).unwrap();
    let result=answer.recv_timeout(Duration::from_secs(30));
    release.send(()).unwrap();server.join().unwrap();client.join().unwrap();
    assert_eq!(result.expect("the held body must time out before release"),None);
}

#[test]
fn job229_a_github_reads_only_the_bounded_prefix_of_an_oversized_body(){
    let listener=TcpListener::bind("127.0.0.1:0").unwrap();
    let url=endpoint(Some(&format!("http://{}",listener.local_addr().unwrap()))).unwrap();
    let (entered,held)=mpsc::channel();let (release,wait)=mpsc::channel();
    let server=std::thread::spawn(move||{
        let mut stream=accept(&listener);
        read_request(&mut stream);
        // Advertise more than the cap and hold the remainder. The actual
        // reader must refuse after cap+1 bytes, before another byte arrives.
        write!(stream,"HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",MOST*2).unwrap();
        let mut prefix=b"{\"id\":42}".to_vec();prefix.resize(MOST+1,b' ');
        stream.write_all(&prefix).unwrap();entered.send(()).unwrap();
        let _=wait.recv();
    });
    let (done,answer)=mpsc::channel();
    let client=std::thread::spawn(move||{let _=done.send(user_at(&token(),&url,Duration::from_secs(60)));});
    held.recv_timeout(Duration::from_secs(30)).unwrap();
    let result=answer.recv_timeout(Duration::from_secs(30));
    release.send(()).unwrap();server.join().unwrap();client.join().unwrap();
    assert_eq!(result.expect("the oversized prefix must not wait for the remaining body"),None);
}
