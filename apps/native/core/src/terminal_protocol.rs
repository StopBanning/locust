//! The PTY answers only terminal questions, never arbitrary output. vt100's
//! own streaming parser dispatches complete CSI/OSC sequences at the exact
//! cursor position; no second scanner can mistake a title for a request.
//! The separate bounded VTE observer listens to handled printable events only
//! for accessibility, and cannot send a device response.
use super::terminal_mouse::{ModeScan,MouseMode,MouseProtocol,MouseEncoding};
use std::{io::Write, sync::{Arc,Mutex,mpsc::{self,SyncSender,TrySendError},atomic::{AtomicBool,Ordering}}};

pub(super) const MAX_PENDING_INPUT: usize = 128;
pub(super) const MAX_USER_INPUT: usize = 1024 * 1024;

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
    pub(super) fn channel()->(Self,mpsc::Receiver<Vec<u8>>){
        let(tx,rx)=mpsc::sync_channel(MAX_PENDING_INPUT);
        (Self{tx,closed:Arc::new(AtomicBool::new(false))},rx)
    }
    pub(super) fn start(mut writer:Box<dyn Write+Send>)->Self {
        let(pipe,rx)=Self::channel();
        let closed=pipe.closed.clone();
        std::thread::spawn(move||{
            while let Ok(bytes)=rx.recv() {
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
    mouse:MouseMode,
    origin:bool,
    osc_cancelled:bool,
}
impl Responses {
    pub(super) fn new(pipe:InputPipe,colors:TerminalColors)->Self{Self{pipe,colors:Arc::new(Mutex::new(colors)),mouse:MouseMode::default(),origin:false,osc_cancelled:false}}
    pub(super) fn colors(&self)->Arc<Mutex<TerminalColors>>{self.colors.clone()}
    fn send(&self,bytes:impl Into<Vec<u8>>){self.pipe.answer(bytes.into());}
}
// xterm 6.0.0 AccessibilityManager.ts:15,133–171,199–208. The
// observer is driven by the same version of VTE as vt100, not raw bytes or
// screen differences. Its bounded no-std OSC parser never announces string
// contents, query replies, mouse packets or the typed input itself.
pub const A11Y_TOO_MUCH: &str = "Too much output to announce, navigate to rows manually to read";
const A11Y_MAX_LINES: usize = 20;
// Also bound a hostile single line and the transient expected echo queue.
const A11Y_MAX_BYTES: usize = 16 * 1024;
const A11Y_MAX_ECHO: usize = 4096;
#[derive(Default)]
pub(super) struct Spoken {
    text: String,
    published: String,
    published_to: usize,
    revision: u64,
    lines: usize,
    full: bool,
    echo: std::collections::VecDeque<char>,
    // A paste larger than the queue retains only a count for the excess.
    // Consume that many output characters conservatively, rather than read
    // back arbitrary input. No byte of the excess is retained.
    echo_excess: usize,
    tab_spaces: usize,
}
impl Spoken {
    fn clear(&mut self) {
        self.text.clear();
        self.published.clear();
        self.published_to = 0;
        self.revision = self.revision.wrapping_add(1);
        self.lines = 0;
        self.full = false;
    }
    fn key(&mut self, echo: impl Iterator<Item=char>, excess: usize) {
        self.clear();
        for c in echo {
            if self.echo.len() >= A11Y_MAX_ECHO || self.echo_excess != 0 {
                self.echo_excess = self.echo_excess.saturating_add(1);
            } else {
                self.echo.push_back(c);
            }
        }
        self.echo_excess = self.echo_excess.saturating_add(excess);
    }
    fn publish(&mut self) {
        if self.published_to == self.text.len() { return; }
        self.published = self.text[self.published_to..].to_owned();
        self.published_to = self.text.len();
        self.revision = self.revision.wrapping_add(1);
    }
    fn snapshot(&self) -> (u64, String) { (self.revision, self.published.clone()) }
    pub(super) fn send_key(&mut self, pipe: &InputPipe, bytes: &[u8], echo: Vec<char>, excess: usize) -> Result<(), String> {
        let old_len = self.echo.len();
        let old_excess = self.echo_excess;
        self.key(echo.into_iter(), excess);
        let result = pipe.input(bytes);
        if result.is_err() {
            self.echo.truncate(old_len);
            self.echo_excess = old_excess;
        }
        result
    }
    fn overflow(&mut self) {
        if !self.full {
            self.text.push_str(A11Y_TOO_MUCH);
            self.full = true;
        }
    }
    fn output(&mut self, c: char) {
        if self.full { return; }
        let echo = if let Some(expected) = self.echo.pop_front() {
            expected == c
        } else if self.echo_excess != 0 {
            self.echo_excess -= 1;
            true
        } else { false };
        if !echo {
            if self.text.len() + c.len_utf8() > A11Y_MAX_BYTES {
                self.overflow();
                return;
            }
            self.text.push(c);
        }
        if c == '\n' {
            self.lines += 1;
            if self.lines > A11Y_MAX_LINES { self.overflow(); }
        }
    }
}
impl vte::Perform for Spoken {
    fn print(&mut self, c: char) {
        // Same handled print set as vt100 perform.rs:7–12.
        if c != '\u{fffd}' && !c.is_control() { self.output(c); }
    }
    fn execute(&mut self, byte: u8) {
        match byte {
            9 => for _ in 0..self.tab_spaces { self.output(' '); },
            10..=12 => self.output('\n'),
            _ => (),
        }
    }
}
pub(super) fn send_key(spoken: &Mutex<Spoken>, pipe: &InputPipe, bytes: &[u8], echo: &str) -> Result<(), String> {
    if bytes.len() > MAX_USER_INPUT { return pipe.input(bytes); }
    let mut chars = echo.chars().filter(|c| !c.is_control());
    let first: Vec<_> = chars.by_ref().take(A11Y_MAX_ECHO).collect();
    let excess = chars.count();
    // This separate short lock does not wait for the screen parser, which
    // can hold its own lock while applying a 256KiB frame. Register expected
    // echo before the pipe sees the key; the observer cannot consume it first.
    crate::invariants::lock(spoken).send_key(pipe, bytes, first, excess)
}
pub struct LiveParser {
    inner:vt100::Parser<Responses>, scan:ModeScan,
    observer: vte::Parser, spoken: Arc<Mutex<Spoken>>,
    changes: u64,
}
impl LiveParser {
    pub(super) fn new(responses:Responses)->Self{
        Self{inner:vt100::Parser::new_with_callbacks(super::nz(24),super::nz(80),10_000,responses),scan:ModeScan::default(),observer:vte::Parser::new(),spoken:Arc::new(Mutex::new(Spoken::default())),changes:0}
    }
    pub fn screen(&self)->&vt100::Screen{self.inner.screen()}
    pub fn screen_mut(&mut self)->&mut vt100::Screen{self.inner.screen_mut()}
    pub fn set_size(&mut self,rows:std::num::NonZeroU16,cols:std::num::NonZeroU16){self.changes=self.changes.wrapping_add(1);self.inner.set_size(rows,cols);}
    /// A pair that differs once there is something new to draw or to say aloud.
    pub fn changes(&self)->(u64,u64){(self.changes,crate::invariants::lock(&self.spoken).revision)}
    pub fn mouse_mode(&self)->MouseMode{self.inner.callbacks().mouse}
    pub fn announcement(&self) -> String { crate::invariants::lock(&self.spoken).text.clone() }
    pub fn clear_announcement(&self) {
        // AccessibilityManager.ts:160–163 clears text/count, not expected
        // echo. A delayed echo still belongs to the input before blur.
        crate::invariants::lock(&self.spoken).clear();
    }
    pub fn publish_announcement(&self) { crate::invariants::lock(&self.spoken).publish(); }
    pub fn pending_announcement(&self) -> (u64, String) { crate::invariants::lock(&self.spoken).snapshot() }
    pub(super) fn spoken(&self) -> Arc<Mutex<Spoken>> { self.spoken.clone() }
    #[cfg(test)]
    pub(super) fn input_with_echo(&self, pipe: &InputPipe, bytes: &[u8], echo: &str) -> Result<(), String> {
        send_key(&self.spoken, pipe, bytes, echo)
    }
    #[cfg(test)]
    pub(super) fn expected_echo_size(&self) -> (usize, usize) {
        let speech = crate::invariants::lock(&self.spoken);
        (speech.echo.len(), speech.echo_excess)
    }
    pub fn process(&mut self,bytes:&[u8]){
        self.changes=self.changes.wrapping_add(1);
        // Tab events need the actual cursor delta. Split only at TAB bytes;
        // VTE decides if the byte is a handled tab or part of a string.
        for chunk in bytes.split_inclusive(|&b| b == 9) {
            let (prefix, tab) = if chunk.last() == Some(&9) {
                chunk.split_at(chunk.len()-1)
            } else { (chunk, &[][..]) };
            self.process_screen(prefix);
            for bytes in prefix.chunks(256) {
                self.observer.advance(&mut *crate::invariants::lock(&self.spoken), bytes);
            }
            if !tab.is_empty() {
                let before = self.inner.screen().cursor_position().1;
                self.process_screen(tab);
                let after = self.inner.screen().cursor_position().1;
                let mut spoken = crate::invariants::lock(&self.spoken);
                spoken.tab_spaces = usize::from(after.saturating_sub(before));
                self.observer.advance(&mut *spoken, tab);
            }
        }
    }
    fn process_screen(&mut self,bytes:&[u8]){
        // If a prior parser panic interrupted a cancellation, it cannot
        // suppress a later frame's independent query.
        self.inner.callbacks_mut().osc_cancelled=false;
        let mut start=0;
        for (i,b) in bytes.iter().copied().enumerate(){
            let changed=self.scan.advance(b,self.mouse_mode());
            if matches!(b,0x18|0x1a){
                // xterm EscapeSequenceParser.ts:119,743–744 aborts OSC
                // on CAN/SUB. vte dispatches its OSC callback on these
                // controls as well as BEL/ESC, without exposing which
                // terminator was used. Isolate just that control byte
                // and suppress only its OSC response.
                if start<i{self.inner.process(&bytes[start..i]);}
                self.inner.callbacks_mut().osc_cancelled=true;
                self.inner.process(&bytes[i..=i]);
                self.inner.callbacks_mut().osc_cancelled=false;
                start=i+1;
            } else if let Some(mode)=changed{
                self.inner.process(&bytes[start..=i]);
                let responses=self.inner.callbacks_mut();
                responses.mouse=mode;
                responses.origin=self.scan.origin();
                start=i+1;
            }
        }
        if start<bytes.len(){self.inner.process(&bytes[start..]);}
    }
}

fn mode_status(screen:&vt100::Screen,mouse:MouseMode,origin:bool,private:bool,n:u16)->u8{
    use MouseProtocol as M;
    use MouseEncoding as E;
    let flag=|b|if b{1}else{2};
    if !private{return match n{2=>4,12=>3,_=>0}}
    match n{
        1=>flag(screen.application_cursor()),
        6=>flag(origin),
        8=>3,
        9=>flag(mouse.protocol==M::Press),
        25=>flag(!screen.hide_cursor()),
        66=>flag(screen.application_keypad()),
        67|1005|1015=>4,
        1000=>flag(mouse.protocol==M::PressRelease),
        1002=>flag(mouse.protocol==M::Drag),
        1003=>flag(mouse.protocol==M::Any),
        1006=>flag(mouse.encoding==E::Sgr),
        1016=>flag(mouse.encoding==E::Pixels),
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
                self.send(format!("\x1b[{prefix}{first};{}$y",mode_status(screen,self.mouse,self.origin,private,first)).into_bytes());
            }
            _=>{}
        }
    }
    fn unhandled_osc(&mut self,_:&mut vt100::Screen,params:&[&[u8]]){
        if self.osc_cancelled{return}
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
    let p=LiveParser::new(Responses::new(pipe.clone(),colors));
    (p,rx,pipe)
}
