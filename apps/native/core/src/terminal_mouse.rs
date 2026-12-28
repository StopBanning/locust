//! Mouse modes are xterm 6's exclusive protocol and encoding. vt100 tracks
//! most of these, but its old UTF8 encoding and conditional resets differ.
//! This tiny state reader recognizes only complete mode changes (never
//! anything inside a terminal control string) before vt100 handles the next
//! query. Drawing still belongs to the one vt100 parser.
#[derive(Clone,Copy,Debug,Eq,PartialEq,Default)]
pub enum MouseProtocol { #[default] Off, Press, PressRelease, Drag, Any }
#[derive(Clone,Copy,Debug,Eq,PartialEq,Default)]
pub enum MouseEncoding { #[default] Default, Sgr, Pixels }
#[derive(Clone,Copy,Debug,Eq,PartialEq,Default)]
pub struct MouseMode { pub protocol:MouseProtocol, pub encoding:MouseEncoding }
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum MouseAction { Press, Release, Drag, Move, WheelUp, WheelDown }
#[derive(Clone,Copy,Debug,Default,Eq,PartialEq)]
pub struct MouseModifiers {pub shift:bool,pub alt:bool,pub ctrl:bool}
#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub struct MouseEvent {pub action:MouseAction,pub button:u8,pub cell:[u16;2],pub pixel:[u16;2],pub mods:MouseModifiers}

impl MouseMode {
    pub fn report(self,event:MouseEvent)->Option<Vec<u8>>{
        use MouseAction::*;
        use MouseProtocol as P;
        use MouseEncoding as E;
        match (self.protocol,event.action){
            (P::Off,_)|(P::Press,Release|Drag|Move|WheelUp|WheelDown)|(P::PressRelease,Drag|Move)|(P::Drag,Move)=>return None,
            _=>{}
        }
        let mut code=match event.action{
            WheelUp=>64,WheelDown=>65,Move=>35,
            Drag=>32+event.button.min(2),
            Release if self.encoding==E::Default=>3,
            Press|Release=>event.button.min(2),
        };
        if self.protocol!=P::Press {
            code|=u8::from(event.mods.shift)*4|u8::from(event.mods.alt)*8|u8::from(event.mods.ctrl)*16;
        }
        let [x,y]=if self.encoding==E::Pixels{event.pixel}else{event.cell};
        if self.encoding!=E::Pixels&&(x==0||y==0){return None}
        if self.encoding==E::Default{
            // xterm suppresses values outside its single-byte coordinates.
            if x>223||y>223{return None}
            Some(vec![27,b'[',b'M',code+32,x as u8+32,y as u8+32])
        }else{
            let final_byte=if event.action==Release{'m'}else{'M'};
            Some(format!("\x1b[<{code};{x};{y}{final_byte}").into_bytes())
        }
    }
}

#[derive(Clone,Copy,Default)]
enum State { #[default] Ground, Escape, Csi, IgnoreCsi, String{osc:bool} }
pub(super) struct ModeScan { state:State, bytes:[u8;64], len:usize, alt:bool, origin:[bool;2], saved:[bool;2] }
impl Default for ModeScan {fn default()->Self{Self{state:State::Ground,bytes:[0;64],len:0,alt:false,origin:[false;2],saved:[false;2]}}}
impl ModeScan {
    pub(super) fn origin(&self)->bool{self.origin[usize::from(self.alt)]}
    /// Returns a change only at the final byte. Long or malformed sequences
    /// are ignored, and a string's data cannot become a mouse mode.
    pub(super) fn advance(&mut self,b:u8,mut mode:MouseMode)->Option<MouseMode>{
        use State::*;
        if matches!(b,0x18|0x1a){self.state=Ground;return None}
        match self.state {
            Ground=>{if b==27{self.state=Escape;}}
            Escape=>match b{
                b'['=>{self.len=0;self.state=Csi;}
                b']'=>self.state=String{osc:true},
                b'P'|b'X'|b'^'|b'_'=>self.state=String{osc:false},
                b'7'=>{self.saved[usize::from(self.alt)]=self.origin();self.state=Ground;}
                b'8'=>{self.origin[usize::from(self.alt)]=self.saved[usize::from(self.alt)];self.state=Ground;return Some(mode)}
                b'c'=>{*self=Self::default();return Some(MouseMode::default())}
                27=>{}
                _=>self.state=Ground,
            },
            Csi|IgnoreCsi=>match b{
                27=>self.state=Escape,
                0x40..=0x7e=>{
                    let valid=matches!(self.state,Csi);
                    self.state=Ground;
                    if !valid || !matches!(b,b'h'|b'l') || self.bytes.first()!=Some(&b'?') || self.len<2{return None}
                    let tail=std::str::from_utf8(&self.bytes[1..self.len]).ok()?;
                    let mut changed=false;
                    // Validate the entire sequence first; no partial side
                    // effects from a malformed parameter.
                    if !tail.split(';').all(|n|n.parse::<u16>().is_ok()){return None}
                    for n in tail.split(';').filter_map(|n|n.parse::<u16>().ok()){
                        let enabled=b==b'h';
                        use MouseProtocol as P;
                        use MouseEncoding as E;
                        match n{
                            // vt100's origin is private grid state. Follow
                            // its actual DECSET and buffer save/restore
                            // operations, not a made-up mode flag.
                            6=>{self.origin[usize::from(self.alt)]=enabled;changed=true;}
                            47=>{self.alt=enabled;changed=true;}
                            1049=>{
                                if enabled{
                                    self.saved[usize::from(self.alt)]=self.origin();
                                    self.origin[1]=false;self.saved[1]=false;self.alt=true;
                                }else{
                                    self.alt=false;self.origin[0]=self.saved[0];
                                }
                                changed=true;
                            }
                            9|1000|1002|1003=>{
                                mode.protocol=if !enabled{P::Off}else{match n{9=>P::Press,1000=>P::PressRelease,1002=>P::Drag,_=>P::Any}};
                                changed=true;
                            }
                            1006|1016=>{mode.encoding=if !enabled{E::Default}else if n==1006{E::Sgr}else{E::Pixels};changed=true;}
                            // 1005 and 1015 removed in pinned xterm.
                            _=>{}
                        }
                    }
                    if changed{return Some(mode)}
                }
                0x20..=0x3f if matches!(self.state,Csi)=>{
                    if self.len==self.bytes.len(){self.state=IgnoreCsi}else{self.bytes[self.len]=b;self.len+=1;}
                }
                0..=0x1f=>{}
                _=>self.state=IgnoreCsi,
            },
            // vte's OSC and DCS parser terminates/cancels on ESC and
            // treats the next byte as an Escape dispatch. Literal string
            // bytes never become mode changes; a new escape after the
            // cancellation is a new command, not part of the old title.
            String{osc}=>{if b==27{self.state=Escape}else if (osc&&b==7)||(!osc&&b==0x9c){self.state=Ground}},
        }
        None
    }
}
