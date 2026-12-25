//! The PTY answers only terminal questions, never arbitrary output. vt100's
//! own streaming parser dispatches complete CSI/OSC sequences at the exact
//! cursor position; no second scanner can mistake a title for a request.
use std::{io::Write, sync::{Arc,Mutex,mpsc::{self,SyncSender,TrySendError},atomic::{AtomicBool,Ordering}}};

pub(super) const MAX_PENDING_INPUT: usize = 128;
const MAX_USER_INPUT: usize = 1024 * 1024;

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct TerminalColors {
    pub foreground: [u8;3],
    pub background: [u8;3],
    pub cursor: [u8;3],
}
impl Default for TerminalColors {
    fn default()->Self{Self{foreground:[255;3],background:[0;3],cursor:[255;3]}}
}

#[derive(Clone)]
pub(super) struct InputPipe {
    tx: SyncSender<Vec<u8>>,
    closed: Arc<AtomicBool>,
}
impl InputPipe {
    fn channel()->(Self,mpsc::Receiver<Vec<u8>>){
        let(tx,rx)=mpsc::sync_channel(MAX_PENDING_INPUT);
        (Self{tx,closed:Arc::new(AtomicBool::new(false))},rx)
    }
    pub(super) fn start(mut writer:Box<dyn Write+Send>)->Self {
        let(pipe,rx)=Self::channel();
        let closed=pipe.closed.clone();
        std::thread::spawn(move||{
            while !closed.load(Ordering::Acquire) {
                let Ok(bytes)=rx.recv() else{break};
                if closed.load(Ordering::Acquire){break}
                if writer.write_all(&bytes).and_then(|_|writer.flush()).is_err(){break}
            }
            closed.store(true,Ordering::Release);
        });
        pipe
    }
    pub(super) fn close(&self) {
        self.closed.store(true,Ordering::Release);
        let _=self.tx.try_send(Vec::new()); // wake an idle writer; it never writes the sentinel
    }
    pub(super) fn input(&self,bytes:&[u8])->Result<(),String>{
        if bytes.len()>MAX_USER_INPUT {return Err("That terminal input is too large. It was not sent.".into())}
        if self.closed.load(Ordering::Acquire){return Err("The terminal is closed. Those keys were not sent.".into())}
        match self.tx.try_send(bytes.to_vec()){
            Ok(())=>Ok(()),
            Err(TrySendError::Full(_))=>Err("The terminal is busy. Those keys were not sent.".into()),
            Err(TrySendError::Disconnected(_))=>Err("The terminal is closed. Those keys were not sent.".into())
        }
    }
    fn answer(&self,bytes:Vec<u8>){
        if !self.closed.load(Ordering::Acquire) {
            // A hostile program can ask forever. It must not stop the PTY
            // reader or allocate unbounded answers. A full lane drops only
            // automatic answers; a person's input gets an explicit refusal.
            let _=self.tx.try_send(bytes);
        }
    }
}

/// Only a live terminal parser has a response sink. The ordinary preview
/// parser remains inert, and nothing invokes this through the window draw.
pub struct Responses {
    pipe: InputPipe,
    colors: Arc<Mutex<TerminalColors>>,
}
impl Responses {
    pub(super) fn new(pipe:InputPipe,colors:TerminalColors)->Self{Self{pipe,colors:Arc::new(Mutex::new(colors))}}
    pub(super) fn colors(&self)->Arc<Mutex<TerminalColors>>{self.colors.clone()}
    fn send(&self,bytes:impl Into<Vec<u8>>){self.pipe.answer(bytes.into());}
}
pub type LiveParser=vt100::Parser<Responses>;

fn mode_status(screen:&vt100::Screen,private:bool,n:u16)->u8{
    use vt100::{MouseProtocolMode as M,MouseProtocolEncoding as E};
    let flag=|b|if b{1}else{2};
    if !private{return match n{2=>4,12=>3,_=>0}}
    match n{
        1=>flag(screen.application_cursor()),
        8=>3,
        9=>flag(screen.mouse_protocol_mode()==M::Press),
        25=>flag(!screen.hide_cursor()),
        66=>flag(screen.application_keypad()),
        67|1005|1015=>4,
        1000=>flag(screen.mouse_protocol_mode()==M::PressRelease),
        1002=>flag(screen.mouse_protocol_mode()==M::ButtonMotion),
        1003=>flag(screen.mouse_protocol_mode()==M::AnyMotion),
        1006=>flag(screen.mouse_protocol_encoding()==E::Sgr),
        47|1047|1049=>flag(screen.alternate_screen()),
        2004=>flag(screen.bracketed_paste()),
        // No fabricated state for modes that this parser does not expose.
        _=>0,
    }
}

impl vt100::Callbacks for Responses {
    fn unhandled_csi(&mut self,screen:&mut vt100::Screen,i1:Option<u8>,i2:Option<u8>,params:&[&[u16]],c:char){
        let first=match params {[]=>0,[p] if p.len()==1=>p[0],_=>return};
        // xterm.js 6.0.0 InputHandler.ts:1565–1574,1600–1609,2527–2551.
        match (i1,i2,c,first){
            (None,None,'n',5)=>self.send(b"\x1b[0n".to_vec()),
            (None|Some(b'?'),None,'n',6)=>{
                let(row,col)=screen.cursor_position();
                let private=if i1.is_some(){"?"}else{""};
                self.send(format!("\x1b[{private}{};{}R",row+1,col+1).into_bytes());
            }
            (None,None,'c',0)=>self.send(b"\x1b[?1;2c".to_vec()),
            (Some(b'>'),None,'c',0)=>self.send(b"\x1b[>0;276;0c".to_vec()),
            // InputHandler.ts:2136–2189. Only numeric mode status, never bytes copied back.
            (Some(b'$'),None,'p',_)|(Some(b'?'),Some(b'$'),'p',_)=>{
                let private=i1==Some(b'?');
                let prefix=if private{"?"}else{""};
                self.send(format!("\x1b[{prefix}{first};{}$y",mode_status(screen,private,first)).into_bytes());
            }
            _=>{}
        }
    }
    fn unhandled_osc(&mut self,_:&mut vt100::Screen,params:&[&[u8]]){
        let Some((first,rest))=params.split_first()else{return};
        let offset=match *first{b"10"=>0,b"11"=>1,b"12"=>2,_=>return};
        let colors=*crate::invariants::lock(&self.colors);
        let actual=[colors.foreground,colors.background,colors.cursor];
        // xterm.js InputHandler.ts:2916–2928, CoreBrowserTerminal.ts:197–201:
        // query slots run in order; only '?' asks, set commands never echo.
        for (index,parameter) in rest.iter().take(3-offset).enumerate(){
            if *parameter!=b"?"{continue}
            let slot=offset+index;
            let [r,g,b]=actual[slot].map(|c|u16::from(c)*257);
            self.send(format!("\x1b]{};rgb:{r:04x}/{g:04x}/{b:04x}\x1b\\",10+slot).into_bytes());
        }
    }
}

#[cfg(test)]
pub(super) fn test_protocol(colors:TerminalColors)->(LiveParser,mpsc::Receiver<Vec<u8>>,InputPipe){
    let(pipe,rx)=InputPipe::channel();
    let p=vt100::Parser::new_with_callbacks(super::nz(24),super::nz(80),10_000,Responses::new(pipe.clone(),colors));
    (p,rx,pipe)
}
