//! Ordered window settings receipts. Workers own every file read and write;
//! a pending optimistic press is not permission to overwrite another field.
use super::*;
use std::{collections::VecDeque, path::PathBuf, time::{Duration, Instant}};
use serde_json::{Value, json};
use locust_core::{carry_on::PlanRunsOut, login_item::LoginItemState, store::Store};

#[derive(Clone)]
pub(super) enum AppearanceChange {
    Theme(ThemeChoice), Look(LookChoice), Ground(GlassGround),
}
impl AppearanceChange {
    fn apply(&self, p: &mut AppearancePrefs) {
        match self { Self::Theme(v)=>p.theme=*v, Self::Look(v)=>p.look=*v, Self::Ground(v)=>p.glass_ground=*v }
    }
    fn same_field(&self, other: &Self) -> bool { std::mem::discriminant(self)==std::mem::discriminant(other) }
    fn from_prefs(&self, p: AppearancePrefs) -> Self {
        match self { Self::Theme(_)=>Self::Theme(p.theme), Self::Look(_)=>Self::Look(p.look), Self::Ground(_)=>Self::Ground(p.glass_ground) }
    }
}

/// Who asked for a save and hears how it went, with the window as the answer left it.
pub(super) type Told = std::sync::Arc<dyn Fn(&State, Result<(),String>) + Send + Sync>;

#[derive(Clone)]
enum Work {
    Focus { known: Option<FocusStamp>, seen:Value, people:Value, revision:u64, local:std::collections::BTreeMap<&'static str,u64> },
    Read { folder: Option<String>, check_at_press: String, revision: u64, seen: Value, keep: bool, stay: bool },
    Workspace { wanted: Value, before: Value, relay_guard: bool },
    Appearance { wanted: AppearanceChange, before: AppearanceChange, told: Option<Told> },
    ViewZoom { level: f64 },
    Plan { wanted: Option<PlanRunsOut>, before: Option<PlanRunsOut> },
    Login { before: LoginItemState },
}
impl Work {
    fn writes(&self) -> bool { !matches!(self, Self::Focus{..} | Self::Read{..} | Self::Login{..}) }
}
#[derive(Clone)]
struct Job { store: Option<Store>, work: Work }
impl Job { fn root(&self)->Option<&std::path::Path>{self.store.as_ref().map(|s|s.root())} }

struct Reading {
    settings: Result<workspace_settings::WorkspaceSettings, String>,
    focus: Option<FocusSnapshot>,
    plan: Result<Option<PlanRunsOut>, String>,
    choices: Vec<String>,
    appearance: Result<AppearancePrefs, String>,
    keep_running: Result<bool, String>,
    stay_awake: Result<bool, String>,
}

enum Answer {
    Focus(Result<Option<FocusSnapshot>,String>), Read(Reading), Workspace(Result<workspace_settings::WorkspaceSettings,String>,Option<FocusSnapshot>),
    Appearance(Result<AppearancePrefs,String>), ViewZoom(Result<(),String>), Plan(Result<(),String>), Login(LoginItemState), Lost,
}

#[derive(Default)]
pub(super) struct SettingsIo {
    active: Option<Job>,
    queued: VecDeque<Job>,
    answer: Latest<Answer>,
    revision: u64,
    focus_stamp: Option<(PathBuf,FocusStamp)>,
    focus_local: std::collections::BTreeMap<&'static str,u64>,
    #[cfg(test)]
    pub(super) before_focus_stamp: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    #[cfg(test)]
    pub(super) after_focus: Option<std::sync::Arc<dyn Fn(bool) + Send + Sync>>,
    closing: bool,
    failed_write: Option<String>,
    #[cfg(test)]
    pub(super) before_io: Option<std::sync::Arc<dyn Fn(bool) + Send + Sync>>,
}

const NO_STORE: &str = "Native data folder could not be determined.";
const LOST: &str = "The settings request could not finish.";

fn checked_flag(path: PathBuf, key: &str) -> Result<bool, String> {
    let bytes = match std::fs::read(path) {
        Ok(bytes)=>bytes,
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(false),
        Err(e)=>return Err(e.to_string()),
    };
    let value: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if !value.is_object() || value.get(key).is_some_and(|v|!v.is_boolean()){
        return Err("The saved Startup preference could not be read.".into());
    }
    Ok(value[key].as_bool()==Some(true))
}

// App.tsx:1841–1861 only reads these fields on focus, not the
// rest of Settings. The code face uses the existing native override.
const FOCUS_FIELDS:&[&str]=&["keepATodoList","replySize","codeFont","layout","tube","memoryMode",
    "aboutYou","aboutYouSuggestions","terminalFaces","plush","accountOnChip","metal","metalStrength","metalMotion","metalBend"];

#[derive(Clone,Debug,PartialEq,Eq)]
struct FileStamp {
    bytes:u64, modified:std::time::SystemTime,
    #[cfg(unix)] identity:(u64,u64,i64,i64),
    #[cfg(windows)] created:std::time::SystemTime,
}
fn stamp_file(path:&std::path::Path)->Result<Option<FileStamp>,String>{
    let meta=match std::fs::symlink_metadata(path){
        Ok(meta)=>meta,
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(None),
        Err(e)=>return Err(e.to_string())
    };
    if !meta.is_file(){return Err("The saved settings could not be read.".into());}
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    Ok(Some(FileStamp{bytes:meta.len(),modified:meta.modified().map_err(|e|e.to_string())?,
        #[cfg(unix)] identity:(meta.dev(),meta.ino(),meta.ctime(),meta.ctime_nsec()),
        #[cfg(windows)] created:meta.created().map_err(|e|e.to_string())?}))
}
#[derive(Clone,Debug,PartialEq,Eq)]
struct FocusStamp{team:FileStamp,fonts:Option<FileStamp>}
fn focus_stamp(store:&Store)->Result<FocusStamp,String>{
    Ok(FocusStamp{team:stamp_file(&store.root().join("teammates.json"))?.ok_or("The saved settings could not be read.")?,
        fonts:stamp_file(&store.root().join(workspace_settings::READING_FONTS_FILE))?})
}
struct FocusSnapshot{stamp:FocusStamp, values:Value}
fn focus_values(settings:&workspace_settings::WorkspaceSettings,raw:&Value)->Value{
    // Do not serialize check-command maps or the rest of the team from
    // the window on focus. Only these small, bounded fields cross.
    let all=json!({"keepATodoList":settings.keep_a_todo_list,"replySize":settings.reply_size,
        "codeFont":settings.code_font,"layout":settings.layout,"tube":settings.tube,
        "memoryMode":settings.memory_mode,"aboutYou":settings.about_you.as_deref().unwrap_or(""),
        "aboutYouSuggestions":locust_core::about_you::suggestions(&raw["aboutYouSuggestions"]),
        "terminalFaces":settings.terminal_faces,"plush":settings.plush,"accountOnChip":settings.account_on_chip,
        "metal":settings.metal,"metalStrength":settings.metal_strength,"metalMotion":settings.metal_motion,"metalBend":settings.metal_bend});
    Value::Object(FOCUS_FIELDS.iter().map(|key|((*key).to_owned(),all[*key].clone())).collect())
}
fn focus_people(s:&State)->Value{
    let raw=&s.people_panel.team["settings"];
    json!({"memoryMode":raw["memoryMode"].as_str().unwrap_or(""),"aboutYou":locust_core::about_you::note(&raw["aboutYou"]).unwrap_or_default(),
        "aboutYouSuggestions":locust_core::about_you::suggestions(&raw["aboutYouSuggestions"])})
}
fn focus_read(store:&Store,known:Option<&FocusStamp>,after_read:impl FnOnce())->Result<Option<FocusSnapshot>,String>{
    let stamp=focus_stamp(store)?;
    if known==Some(&stamp){return Ok(None);}
    let (settings,raw)=workspace_settings::read_saved_focus(store)?;
    after_read();
    if focus_stamp(store)?!=stamp{return Err("The saved settings changed while they were being read.".into());}
    Ok(Some(FocusSnapshot{stamp,values:focus_values(&settings,&raw)}))
}
fn read(store: &Store) -> Reading {
    let before=focus_stamp(store).ok();
    let full=workspace_settings::load_with_raw(store);
    let focus=full.as_ref().ok().and_then(|(settings,raw)|{
        let stamp=before.filter(|stamp|focus_stamp(store).as_ref()==Ok(stamp))?;
        Some(FocusSnapshot{stamp,values:focus_values(settings,raw)})
    });
    let plan=full.as_ref().map(|(_,raw)|locust_core::carry_on::parse_plan_runs_out(&raw["planRunsOut"])).map_err(Clone::clone);
    Reading {
        settings: full.map(|(settings,_)|settings), focus, plan,
        choices: locust_core::carry_on::installed_runtimes(),
        appearance: workspace_settings::load_appearance_checked(store),
        keep_running: checked_flag(store.root().join(locust_core::keep_awake::BACKGROUND_FILE),"keepRunning"),
        stay_awake: checked_flag(store.root().join(locust_core::keep_awake::AWAKE_FILE),"stayAwake"),
    }
}

fn run(job: Job,after_focus_read:impl FnOnce()) -> Answer {
    let store = job.store.as_ref().ok_or_else(||NO_STORE.to_owned());
    match job.work {
        Work::Read{..}=>match store { Ok(store)=>Answer::Read(read(store)),Err(_)=>Answer::Lost },
        Work::Focus{known,..}=>Answer::Focus(store.and_then(|store|focus_read(store,known.as_ref(),after_focus_read))),
        Work::Workspace { wanted, relay_guard,.. }=>{
            let saved=store.as_ref().map_err(Clone::clone).and_then(|store|{
            if relay_guard {
                let stored=workspace_settings::load(store)?;
                if !stored.relay {return Ok(stored);}
            }
            if let Some(fields)=wanted.as_object().filter(|fields|fields.len()==1) {
                if let Some((key,value))=fields.iter().next().filter(|(key,_)|matches!(key.as_str(),"replyFont"|"codeFont")) {
                    return workspace_settings::write_native_font(store,key,value.as_str().unwrap_or(""));
                }
            }
            workspace_settings::write_settings(store,&wanted)
            });
            // A separate writer may have merged an unrelated preference
            // during this save. Remember a stamp only with an actual stable
            // complete projection, checked again against what lands below.
            let focus=saved.as_ref().ok().and_then(|_|store.ok()).and_then(|store|focus_read(store,None,||{}).ok().flatten());
            Answer::Workspace(saved,focus)
        },
        Work::Appearance { wanted,.. }=>Answer::Appearance(store.and_then(|store|
            workspace_settings::change_appearance(store,|reading|wanted.apply(reading)))),
        Work::ViewZoom { level }=>Answer::ViewZoom(store.and_then(|store|workspace_settings::save_view_zoom(store,level))),
        Work::Plan { wanted,.. }=>Answer::Plan(store.and_then(|store|locust_core::people::set_plan_runs_out(store,wanted.as_ref()))),
        Work::Login{..}=>Answer::Login(read_login_item_on_worker()),
    }
}

fn start_next(io: &mut SettingsIo) {
    if io.active.is_some(){ return; }
    let Some(mut job)=io.queued.pop_front() else{return};
    let known=io.focus_stamp.as_ref().filter(|(root,_)|Some(root.as_path())==job.root()).map(|(_,stamp)|stamp.clone());
    if let Work::Focus{known:asked,..}=&mut job.work{*asked=known;}
    io.active=Some(job.clone());
    #[cfg(test)]
    let hook=io.before_io.clone();
    #[cfg(test)]
    let after_focus=io.after_focus.clone();
    #[cfg(test)]
    let before_focus_stamp=io.before_focus_stamp.clone();
    io.answer.request(job,move|job|{
        #[cfg(test)]
        if let Some(hook)=hook{hook(job.work.writes());}
        let answer=run(job,move||{
            #[cfg(test)]
            if let Some(hook)=before_focus_stamp{hook();}
        });
        #[cfg(test)]
        if let (Some(hook),Answer::Focus(result))=(after_focus,&answer){hook(matches!(result,Ok(Some(_))));}
        answer
    });
}
fn queue(s:&mut State, work:Work){
    let io=&mut s.settings_panel.io;
    if io.closing {return;}
    let job=Job{store:s.data.clone(),work};
    io.queued.push_back(job);
    start_next(io);
}

pub(super) fn reload(s:&mut State){
    let work=Work::Read{folder:active_project_folder(s),check_at_press:s.settings_panel.check_command.text.clone(),
        revision:s.settings_panel.io.revision,seen:workspace_value(&s.settings_panel.settings),
        keep:s.settings_panel.keep_running,stay:s.settings_panel.stay_awake};
    queue(s,work);
}
pub(super) fn focus(s:&mut State){
    let Some(root)=s.data.as_ref().map(|store|store.root().to_owned()) else{return};
    if s.settings_panel.io.closing{return;}
    // One active request and at most the last focus behind it. Do not
    // make a secondary reader race this window's write lane.
    s.settings_panel.io.queued.retain(|job|job.root()!=Some(root.as_path())||!matches!(&job.work,Work::Focus{..}));
    let work=Work::Focus{known:None,seen:focus_values(&s.settings_panel.settings,&s.people_panel.team["settings"]),
        people:focus_people(s),revision:s.settings_panel.io.revision,
        local:s.settings_panel.io.focus_local.clone()};
    queue(s,work);
}
/// A direct writer outside the ordered settings lane owns this field
/// before any later-arriving focus receipt is allowed to draw it.
pub(super) fn local_choice(s:&mut State,key:&'static str){
    let generation=s.settings_panel.io.focus_local.entry(key).or_default();
    *generation=generation.wrapping_add(1);
    s.settings_panel.io.focus_stamp=None;
}
pub(super) fn login(s:&mut State) {let before=s.settings_panel.login_item.clone();queue(s,Work::Login{before});}

fn workspace_value(settings:&workspace_settings::WorkspaceSettings)->Value{
    let mut value=workspace_settings::settings_to_json(settings);
    // The effective face, not a browser's compatibility setting, is
    // needed for rollback and rebasing pending native preferences.
    value["codeFont"]=settings.code_font.clone().into();
    value["replyFont"]=settings.reply_font.clone().into();
    value
}
fn select_keys(values:&Value, keys:&Value)->Value{
    Value::Object(keys.as_object().into_iter().flatten().map(|(k,_)|(k.clone(),values[k].clone())).collect())
}
fn merged(settings:&workspace_settings::WorkspaceSettings, patch:&Value)->workspace_settings::WorkspaceSettings{
    let mut value=workspace_value(settings);
    if let (Some(full),Some(patch))=(value.as_object_mut(),patch.as_object()){
        full.extend(patch.clone());
    }
    let mut parsed=workspace_settings::parse_settings(&value);
    parsed.code_font=value["codeFont"].as_str().filter(|v|workspace_settings::CODE_FONTS.contains(v)).unwrap_or("geist").to_owned();
    parsed.reply_font=value["replyFont"].as_str().filter(|v|workspace_settings::REPLY_FONTS.contains(v)).unwrap_or("figtree").to_owned();
    parsed
}
fn apply_patch(s:&mut State, patch:&Value){
    let settings=merged(&s.settings_panel.settings,patch);
    s.settings_panel.code_font_refresh|=settings.code_font!=s.settings_panel.settings.code_font || settings.reply_font!=s.settings_panel.settings.reply_font;
    // App.tsx:1845–1848 updates the actual sidebar as well as its row
    // when workspace settings are read back. Keep the live layout and
    // the saved settings together, but never change it on unrelated patches.
    if patch.get("layout").is_some() { s.layout_pref=settings.layout.clone(); }
    s.settings_panel.settings=settings;
}

/// Normal or Verbose is how this window draws, saved or not: one that cannot save it still switches for this moment
/// (transcriptView.ts `writeTranscriptView`). Every other setting goes back to what is really saved.
fn holds_unsaved(wanted:&Value)->bool{
    wanted.as_object().is_some_and(|fields|fields.len()==1 && fields.contains_key("transcriptView"))
}

pub(super) fn write(s:&mut State, wanted:Value,relay_guard:bool){
    if s.settings_panel.io.closing {return;}
    let before=select_keys(&workspace_value(&s.settings_panel.settings),&wanted);
    apply_patch(s,&wanted);
    if s.data.is_none(){
        if !s.demo{
            if !holds_unsaved(&wanted){apply_patch(s,&before);}
            s.settings_panel.error=NO_STORE.into();
        }
        return;
    }
    queue(s,Work::Workspace{wanted,before,relay_guard});
}

fn prefs(s:&State)->AppearancePrefs { AppearancePrefs{theme:s.settings_panel.theme,look:s.settings_panel.look,glass_ground:s.settings_panel.glass_ground} }
fn apply_appearance(s:&mut State,p:AppearancePrefs){
    let look_changed=s.settings_panel.look!=p.look;
    s.settings_panel.look=p.look;
    s.settings_panel.glass_ground=p.glass_ground;
    if p.theme!=s.settings_panel.theme || s.appearance!=p.theme.to_appearance() {apply_theme(s,p.theme);}
    if look_changed{crate::window_glass::attach_glass(s);}
}
pub(super) fn appearance(s:&mut State,wanted:AppearanceChange){appearance_then(s,wanted,None);}
pub(super) fn appearance_then(s:&mut State,wanted:AppearanceChange,told:Option<Told>){
    if s.settings_panel.io.closing {return;}
    let mut p=prefs(s);
    let before=wanted.from_prefs(p);
    wanted.apply(&mut p);
    apply_appearance(s,p);
    if s.data.is_none(){return;} // existing scene preference is session-only
    queue(s,Work::Appearance{wanted,before,told});
}

pub(super) fn view_zoom(s: &mut State, level: f64) {
    if s.settings_panel.io.closing || s.settings_panel.view_zoom.level() == level { return; }
    s.settings_panel.view_zoom.set(level);
    // Page zoom is applied immediately, even if a preference cannot be kept.
    // Like Electron's host zoom, a save failure must not undo the layout mid-read.
    if s.data.is_some() {
        queue(s, Work::ViewZoom { level });
    }
}

pub(super) fn plan(s:&mut State,wanted:Option<PlanRunsOut>){
    if s.settings_panel.io.closing || s.data.is_none(){return;}
    let before=std::mem::replace(&mut s.settings_panel.plan_runs_out,wanted.clone());
    crate::refresh_carry_offer(s);
    queue(s,Work::Plan{wanted,before});
}

fn same_root(s:&State,job:&Job)->bool{s.data.as_ref().map(|s|s.root())==job.root()}

/// Rebase the earliest queued write for a field to this confirmed answer.
/// Do not retract a later optimistic press when its earlier write answers.
fn workspace_receipt(s:&mut State, confirmed:&Value){
    let root=s.data.as_ref().map(|s|s.root().to_path_buf());
    let mut shown=confirmed.clone();
    if let Some(fields)=confirmed.as_object(){
        for (key, value) in fields{
            let mut rebased=false;
            for job in &mut s.settings_panel.io.queued{
                if job.root()!=root.as_deref(){continue;}
                if let Work::Workspace{wanted,before,..}=&mut job.work{
                    if let Some(next)=wanted.get(key){
                        if !rebased{before[key]=value.clone();rebased=true;}
                        shown[key]=next.clone();
                    }
                }
            }
        }
    }
    apply_patch(s,&shown);
}
fn appearance_receipt(s:&mut State, confirmed:AppearancePrefs, fields:Option<&AppearanceChange>){
    let root=s.data.as_ref().map(|s|s.root().to_path_buf());
    let mut shown=prefs(s);
    for field in [AppearanceChange::Theme(confirmed.theme),AppearanceChange::Look(confirmed.look),AppearanceChange::Ground(confirmed.glass_ground)]{
        if fields.is_some_and(|f|!field.same_field(f)){continue;}
        let mut rebased=false;
        field.apply(&mut shown);
        for job in &mut s.settings_panel.io.queued{
            if job.root()!=root.as_deref(){continue;}
            if let Work::Appearance{wanted,before,..}=&mut job.work{
                if wanted.same_field(&field){
                    if !rebased{*before=field.clone();rebased=true;}
                    wanted.apply(&mut shown);
                }
            }
        }
    }
    apply_appearance(s,shown);
}
fn plan_receipt(s:&mut State, confirmed:Option<PlanRunsOut>){
    let root=s.data.as_ref().map(|s|s.root().to_path_buf());
    let mut shown=confirmed.clone();
    let mut rebased=false;
    for job in &mut s.settings_panel.io.queued{
        if job.root()!=root.as_deref(){continue;}
        if let Work::Plan{wanted,before}=&mut job.work{
            if !rebased{*before=confirmed.clone();rebased=true;}
            shown=wanted.clone();
        }
    }
    if shown!=s.settings_panel.plan_runs_out {s.settings_panel.plan_runs_out=shown;crate::refresh_carry_offer(s);}
}

fn keep_focus_stamp(s:&mut State, snapshot:FocusSnapshot){
    let raw=&s.people_panel.team["settings"];
    let shown=s.people_panel.team.is_object();
    // A not-yet-opened Team/Memory panel takes its own read on opening;
    // it does not require a new foreground parse on every idle focus.
    let current=focus_values(&s.settings_panel.settings,if shown{raw}else{&snapshot.values});
    let memory=s.people_panel.memory_mode.as_str();
    let note=raw["aboutYou"].as_str().unwrap_or("");
    if current==snapshot.values && (!shown || (snapshot.values["memoryMode"]==memory
        && snapshot.values["aboutYou"]==note))
    {
        if let Some(store)=&s.data{s.settings_panel.io.focus_stamp=Some((store.root().to_owned(),snapshot.stamp));}
    }else{s.settings_panel.io.focus_stamp=None;}
}
// A receipt of our own preceding focus is not a newer local choice.
// Advance only the waiting read fields which still observed the values
// this receipt replaced. Do not touch its local generations/revision,
// nor a value that was already different when the next focus was asked.
fn rebase_following_focus(s:&mut State,before:&Value,people_before:&Value){
    let root=s.data.as_ref().map(|store|store.root().to_path_buf());
    let after=focus_values(&s.settings_panel.settings,&s.people_panel.team["settings"]);
    let people_after=focus_people(s);
    for job in &mut s.settings_panel.io.queued{
        if job.root()!=root.as_deref(){continue;}
        if let Work::Focus{seen,people,..}=&mut job.work{
            for (held,old,new) in [(seen,before,&after),(people,people_before,&people_after)]{
                if let Some(fields)=held.as_object_mut(){
                    for (key,value) in fields{
                        if *value==old[key] {*value=new[key].clone();}
                    }
                }
            }
        }
    }
}
fn apply_focus(s:&mut State,work:&Work,snapshot:FocusSnapshot){
    let Work::Focus{seen,people,revision,local,..}=work else{return};
    // A newer browser receipt is already authoritative for the whole
    // workspace read, even if some of its choices happen to be equal.
    if *revision!=s.settings_panel.io.revision{return;}
    let current=focus_values(&s.settings_panel.settings,&s.people_panel.team["settings"]);
    let root=s.data.as_ref().map(|store|store.root());
    let mut accepted=snapshot.values.clone();
    let current_people=focus_people(s);
    if let Some(fields)=accepted.as_object_mut(){
        fields.retain(|key,_|{
            if local.get(key.as_str())!=s.settings_panel.io.focus_local.get(key.as_str()) {return false;}
            if key=="accountOnChip"&&crate::agent_accounts_card::chip_write_pending(s){return false;}
            // Memory/About you have a separate presentation owner. Its
            // saved note is checked as well as the Settings copy.
            if matches!(key.as_str(),"memoryMode"|"aboutYou"|"aboutYouSuggestions") && current_people[key]!=people[key]{return false;}
            // Writes queued behind the reader keep their optimistic value.
            current[key]==seen[key] || s.settings_panel.io.queued.iter().any(|job|
                job.root()==root && matches!(&job.work,Work::Workspace{wanted,..} if wanted.get(key).is_some()))
        });
    }
    workspace_receipt(s,&accepted);
    let mut people_patch=json!({});
    for key in ["memoryMode","aboutYou","aboutYouSuggestions"]{
        if let Some(value)=accepted.get(key){
            // Use the rebased shown memory choice, not a queued write's
            // earlier confirmed value. Leave a typed note to its editor.
            people_patch[key]=if key=="memoryMode"{s.settings_panel.settings.memory_mode.clone().into()}else{value.clone()};
        }
    }
    crate::people_panel::focus_settings_changed(s,&people_patch);
    rebase_following_focus(s,&current,&current_people);
    keep_focus_stamp(s,snapshot);
}

fn apply_read(s:&mut State,work:&Work, reading:Reading){
    let Work::Read{folder,check_at_press,revision,seen,keep,stay}=work else{return};
    match reading.settings {
        Ok(settings) if *revision==s.settings_panel.io.revision=>{
            // A read started before typing or a folder switch may not
            // put an older check command into the active input.
            if *folder==active_project_folder(s) && *check_at_press==s.settings_panel.check_command.text {
                let key=folder.as_ref().map(|path|workspace_settings::workspace_id_for(std::path::Path::new(path)));
                let saved=key.as_deref().and_then(|id|settings.check_commands.get(id)).cloned().unwrap_or_default();
                s.settings_panel.check_command.replace_text(saved);
            }
            let current=workspace_value(&s.settings_panel.settings);
            let root=s.data.as_ref().map(|store|store.root());
            let mut values=workspace_value(&settings);
            // Other checked settings owners (account chip, rail etc.) may
            // already have landed while this read was on its worker.
            if let Some(fields)=values.as_object_mut(){
                fields.retain(|key,_| current[key]==seen[key] || s.settings_panel.io.queued.iter().any(|job|
                    job.root()==root && matches!(&job.work,Work::Workspace{wanted,..} if wanted.get(key).is_some())));
            }
            workspace_receipt(s,&values);
        }
        Ok(_)=>{}, Err(e)=>s.settings_panel.error=e,
    }
    match reading.plan{Ok(plan)=>plan_receipt(s,plan),Err(e)=>s.settings_panel.error=e}
    s.settings_panel.carry_choices=reading.choices;
    match reading.appearance{Ok(p)=>appearance_receipt(s,p,None),Err(e)=>s.settings_panel.error=e}
    match reading.keep_running{Ok(on) if s.settings_panel.keep_running==*keep=>s.settings_panel.keep_running=on,Ok(_)=>{},Err(e)=>s.settings_panel.error=e}
    match reading.stay_awake{Ok(on) if s.settings_panel.stay_awake==*stay=>s.settings_panel.stay_awake=on,Ok(_)=>{},Err(e)=>s.settings_panel.error=e}
    if let Some(focus)=reading.focus{keep_focus_stamp(s,focus);}
}

pub(super) fn poll(s:&mut State)->bool{
    if s.settings_panel.io.answer.is_pending(){return false;}
    let Some(job)=s.settings_panel.io.active.take() else{return false};
    let answer=s.settings_panel.io.answer.take().unwrap_or(Answer::Lost);
    let here=same_root(s,&job);
    let mut failure=None;
    let mut changed=true;
    if here {
        // An in-flight write for a different profile still saves to that
        // profile. Its receipt may never mutate the new window.
        match (&job.work,answer){
            (work@Work::Focus{..},Answer::Focus(Ok(Some(snapshot))))=>apply_focus(s,work,snapshot),
            (Work::Focus{..},Answer::Focus(Ok(None)))=>{changed=false;},
            (Work::Focus{..},_)=>{
                // App.tsx:1859 ignores a failed focus reread. Keep what
                // is known, never clear a field or install an empty answer.
                s.settings_panel.io.focus_stamp=None;changed=false;
            }
            (work@Work::Read{..},Answer::Read(reading))=>{s.settings_panel.error.clear();apply_read(s,work,reading);},
            (Work::Login{before},Answer::Login(reading))=>{if s.settings_panel.login_item==*before{s.settings_panel.login_item=reading;}},
            (Work::Workspace{wanted,before,relay_guard},answer)=>{
                let (value,focus)=match answer {
                    Answer::Workspace(Ok(reading),focus)=>{
                        let keys=if *relay_guard{json!({"relay":true,"interrupt":true,"relayHopCap":true})}else{wanted.clone()};
                        (select_keys(&workspace_value(&reading),&keys),focus)
                    },
                    answer=>{
                        failure=Some(match answer{Answer::Workspace(Err(e),_)=>e,_=>LOST.into()});
                        (if holds_unsaved(wanted){wanted.clone()}else{before.clone()},None)
                    }
                };
                workspace_receipt(s,&value);
                if let Some(focus)=focus{keep_focus_stamp(s,focus);}else{s.settings_panel.io.focus_stamp=None;}
            }
            (Work::Appearance{wanted,told,..},Answer::Appearance(Ok(p)))=>{
                appearance_receipt(s,p,Some(wanted));
                if let Some(told)=told{told(s,Ok(()));}
            }
            (Work::Appearance{before,told,..},answer)=>{
                let mut p=prefs(s);before.apply(&mut p);
                failure=Some(match answer{Answer::Appearance(Err(e))=>e,_=>LOST.into()});
                appearance_receipt(s,p,Some(before));
                if let Some(told)=told{told(s,Err(failure.clone().unwrap_or_default()));}
            }
            (Work::ViewZoom{..},Answer::ViewZoom(Ok(())))=>{},
            (Work::ViewZoom{..},answer)=>{
                failure=Some(match answer{Answer::ViewZoom(Err(e))=>e,_=>LOST.into()});
            }
            (Work::Plan{wanted,..},Answer::Plan(Ok(())))=>plan_receipt(s,wanted.clone()),
            (Work::Plan{before,..},answer)=>{
                failure=Some(match answer{Answer::Plan(Err(e))=>e,_=>LOST.into()});
                plan_receipt(s,before.clone());
            }
            _=>s.settings_panel.error=LOST.into(),
        }
        if job.work.writes(){s.settings_panel.error=failure.clone().unwrap_or_default();}
    } else if job.work.writes() {
        // Never hide a failed write merely because the user navigated.
        failure=match answer {
            Answer::Workspace(Err(e),_)|Answer::Appearance(Err(e))|Answer::ViewZoom(Err(e))|Answer::Plan(Err(e))=>Some(e),
            Answer::Lost=>Some(LOST.into()),_=>None
        };
    }
    if s.settings_panel.io.closing {if let Some(why)=failure{s.settings_panel.io.failed_write=Some(why);}}
    start_next(&mut s.settings_panel.io);
    changed
}

pub(super) fn external_settings(s:&mut State, settings:workspace_settings::WorkspaceSettings){
    s.settings_panel.io.revision=s.settings_panel.io.revision.wrapping_add(1);
    s.settings_panel.io.focus_stamp=None;
    // Preserve the in-flight optimistic patch until its real answer.
    let mut held=workspace_value(&settings);
    let root=s.data.as_ref().map(|s|s.root());
    if let Some(job)=s.settings_panel.io.active.as_ref().filter(|job|job.root()==root){
        if let Work::Workspace{wanted,..}=&job.work{
            if let(Some(full),Some(patch))=(held.as_object_mut(),wanted.as_object()){full.extend(patch.clone());}
        }
    }
    workspace_receipt(s,&held);
}

pub(super) fn set_waker(s:&State,waker:rune::Waker){s.settings_panel.io.answer.set_waker(waker);}

/// Reuse the app's existing local-shutdown deadline. No idle read is held
/// at exit merely to update a view which is closing.
pub(super) fn flush(s:&mut State,deadline:Instant)->Result<(),String>{
    s.settings_panel.io.closing=true;
    s.settings_panel.io.queued.retain(|job|job.work.writes());
    while s.settings_panel.io.active.as_ref().is_some_and(|job|job.work.writes()) || s.settings_panel.io.queued.iter().any(|job|job.work.writes()){
        poll(s);
        if Instant::now()>=deadline && (s.settings_panel.io.active.as_ref().is_some_and(|job|job.work.writes()) || s.settings_panel.io.queued.iter().any(|job|job.work.writes())){s.settings_panel.io.closing=false;return Err("Shutdown did not finish saving Settings.".into());}
        if s.settings_panel.io.answer.is_pending(){std::thread::sleep(Duration::from_millis(5));}
    }
    s.settings_panel.io.closing=false;
    s.settings_panel.io.failed_write.take().map_or(Ok(()),Err)
}

#[cfg(test)]
pub(crate) fn finish_test(s:&mut State){
    let deadline=Instant::now()+Duration::from_secs(30);
    while s.settings_panel.io.active.is_some(){
        poll(s);
        assert!(Instant::now()<deadline,"Settings worker did not finish");
        if s.settings_panel.io.answer.is_pending(){std::thread::yield_now();}
    }
}

#[cfg(test)]
mod job225_tests {
    use super::*;
    use std::sync::{Arc,Mutex,mpsc};

    struct Temp(PathBuf);
    impl Temp {
        fn new()->Self{Self(std::env::temp_dir().join(format!("locust-settings-{}",locust_core::invariants::unique_nanos())))}
        fn store(&self,name:&str)->Store{Store::new(self.0.join(name),self.0.join("electron")).unwrap()}
    }
    impl Drop for Temp {fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}

    fn window(store:Store,page:SettingsPageId)->Box<rune::Runtime<State>>{
        let mut s=State{data:Some(store),..Default::default()};
        crate::pages::show(&mut s,crate::pages::Page::Settings);
        s.settings_panel.page=Some(page);
        let mut rt=Box::new(rune::Runtime::new(s,|s,_|super::super::view(s,&Palette::new(true)),(1200.0,4000.0),rune::Env::new(true,1.0)));
        rt.frame(0.0);rt
    }
    fn press(rt:&mut rune::Runtime<State>,key:&str){
        let (x,y)=rt.find(key).expect(key);rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.016);
    }
    fn text(rt:&rune::Runtime<State>,words:&str)->bool{
        rt.elements().iter().any(|el|!el.exiting && el.text.as_deref()==Some(words))
    }
    fn redraw(rt:&mut rune::Runtime<State>){rt.invalidate();rt.frame(0.0);}
    fn answered(s:&State){
        let until=Instant::now()+Duration::from_secs(30);
        while s.settings_panel.io.answer.is_pending(){
            assert!(Instant::now()<until,"settings worker has not answered");std::thread::yield_now();
        }
    }
    fn poll_until(rt:&mut rune::Runtime<State>,mut ready:impl FnMut()->bool){
        let limit=Instant::now()+Duration::from_secs(30);
        while !ready(){rt.update(|s,_|{poll(s);});rt.frame(0.0);assert!(Instant::now()<limit);std::thread::yield_now();}
    }

    /// Gate each actual Settings request before the shared store call. A
    /// closed or refused request never needs a particular sleep/frame count.
    fn gate(s:&mut State)->(mpsc::Receiver<bool>,mpsc::Sender<()>){
        let (entered,seen)=mpsc::channel();let (release,held)=mpsc::channel();
        let held=Mutex::new(held);
        s.settings_panel.io.before_io=Some(Arc::new(move|write|{
            entered.send(write).unwrap();
            held.lock().unwrap().recv_timeout(Duration::from_secs(30)).unwrap();
        }));
        (seen,release)
    }

    #[test]
    fn job225_settings_writes_are_ordered_and_refusals_rebase_the_next_optimistic_press(){
        let tmp=Temp::new();let store=tmp.store("native");
        workspace_settings::write_settings(&store,&json!({"keepATodoList":true})).unwrap();
        let mut rt=window(store.clone(),SettingsPageId::Teammates);
        let (seen,release)=gate(&mut rt.state);
        // Two real presses while the first disk write is held. The window
        // still takes the second click and shows its new choice immediately.
        press(&mut rt,"settings-plans");
        assert!(text(&rt,PLANS_OFF));
        assert!(seen.recv_timeout(Duration::from_secs(30)).unwrap());
        press(&mut rt,"settings-plans");
        assert!(text(&rt,PLANS_ON));
        assert!(seen.try_recv().is_err(),"only one write can enter at a time");
        assert!(workspace_settings::load(&store).unwrap().keep_a_todo_list);
        // Both writes are now refused by the real store. The second
        // press's rollback is the last confirmed value, not the first
        // press's unsaved optimistic value.
        let file=store.root().join("teammates.json");
        std::fs::remove_file(&file).unwrap();std::fs::create_dir(&file).unwrap();
        release.send(()).unwrap();
        poll_until(&mut rt,||seen.try_recv()==Ok(true));
        assert!(text(&rt,PLANS_ON),"the first refusal does not erase the second press");
        release.send(()).unwrap();finish_test(&mut rt.state);redraw(&mut rt);
        assert!(text(&rt,PLANS_ON),"the last actual choice survives both refusals");
        assert!(!rt.state.settings_panel.error.is_empty());
        assert!(text(&rt,&rt.state.settings_panel.error),"the refusal is drawn, not silently discarded");
    }

    /// Electron keeps the choice when its storage refuses (transcriptView.ts), and so does a window here.
    #[test]
    fn verbose_stays_for_this_moment_when_the_save_is_refused_and_another_setting_does_not(){
        let tmp=Temp::new();let store=tmp.store("native");
        let mut rt=window(store.clone(),SettingsPageId::Teammates);finish_test(&mut rt.state);
        let file=store.root().join("teammates.json");
        let _=std::fs::remove_file(&file);std::fs::create_dir_all(&file).unwrap();
        let plans=rt.state.settings_panel.settings.keep_a_todo_list;
        super::super::toggle_transcript_view(&mut rt.state);
        assert!(rt.state.settings_panel.settings.verbose());
        finish_test(&mut rt.state);
        assert!(rt.state.settings_panel.settings.verbose(),"a refused save does not switch it back");
        assert!(!rt.state.settings_panel.error.is_empty(),"and the refusal is said");
        press(&mut rt,"settings-plans");finish_test(&mut rt.state);
        assert_eq!(rt.state.settings_panel.settings.keep_a_todo_list,plans,"a setting that must be saved goes back");
        assert!(rt.state.settings_panel.settings.verbose());
    }

    #[test]
    fn job225_settings_a_failed_read_never_replaces_the_held_choice_with_defaults(){
        let tmp=Temp::new();let store=tmp.store("native");
        workspace_settings::write_settings(&store,&json!({"keepATodoList":false})).unwrap();
        let mut rt=window(store.clone(),SettingsPageId::Teammates);
        rt.state.settings_panel.settings=workspace_settings::load(&store).unwrap();redraw(&mut rt);
        assert!(text(&rt,PLANS_OFF));
        let file=store.root().join("teammates.json");
        std::fs::remove_file(&file).unwrap();std::fs::create_dir(&file).unwrap();
        let (seen,release)=gate(&mut rt.state);
        // The same reload road that Settings uses; frame and real buttons
        // operate on the last receipt while the read is held.
        rt.update(|s,_|reload(s));
        assert!(!seen.recv_timeout(Duration::from_secs(30)).unwrap());
        redraw(&mut rt);assert!(text(&rt,PLANS_OFF));
        press(&mut rt,"how-it-works-plans");
        assert!(rt.find("how-it-works-plans-text").is_some(),"the real fold opens while the disk is held");
        release.send(()).unwrap();finish_test(&mut rt.state);redraw(&mut rt);
        assert!(text(&rt,PLANS_OFF),"unreadable is not the default On");
        assert!(!rt.state.settings_panel.error.is_empty());
    }

    #[test]
    fn job225_settings_a_late_read_and_write_cannot_land_on_a_replacement_profile(){
        let tmp=Temp::new();let one=tmp.store("one");let two=tmp.store("two");
        workspace_settings::write_settings(&one,&json!({"keepATodoList":false})).unwrap();
        workspace_settings::write_settings(&two,&json!({"keepATodoList":true})).unwrap();
        let mut rt=window(one.clone(),SettingsPageId::Teammates);
        let (seen,release)=gate(&mut rt.state);
        rt.update(|s,_|reload(s));assert!(!seen.recv_timeout(Duration::from_secs(30)).unwrap());
        rt.state.data=Some(two.clone());release.send(()).unwrap();
        finish_test(&mut rt.state);redraw(&mut rt);
        assert!(text(&rt,PLANS_ON),"the old profile's Off never lands here");
        // The accepted press writes to its original profile, even if it
        // answers after the profile was replaced. It cannot land there.
        rt.state.data=Some(one.clone());
        rt.state.settings_panel.settings=workspace_settings::load(&one).unwrap();redraw(&mut rt);
        press(&mut rt,"settings-plans");assert!(seen.recv_timeout(Duration::from_secs(30)).unwrap());
        rt.state.data=Some(two.clone());
        rt.state.settings_panel.settings.keep_a_todo_list=false;redraw(&mut rt);
        release.send(()).unwrap();finish_test(&mut rt.state);redraw(&mut rt);
        assert!(text(&rt,PLANS_OFF),"the accepted On receipt belongs to the first profile only");
        assert!(workspace_settings::load(&one).unwrap().keep_a_todo_list);
    }

    #[test]
    fn job225_settings_flush_has_one_deadline_and_keeps_the_accepted_write(){
        let tmp=Temp::new();let store=tmp.store("native");
        workspace_settings::write_settings(&store,&json!({"keepATodoList":true})).unwrap();
        let mut rt=window(store.clone(),SettingsPageId::Teammates);
        let (seen,release)=gate(&mut rt.state);
        press(&mut rt,"settings-plans");assert!(seen.recv_timeout(Duration::from_secs(30)).unwrap());
        assert_eq!(flush(&mut rt.state,Instant::now()),Err("Shutdown did not finish saving Settings.".into()));
        assert!(workspace_settings::load(&store).unwrap().keep_a_todo_list);
        release.send(()).unwrap();
        assert_eq!(flush(&mut rt.state,Instant::now()+Duration::from_secs(30)),Ok(()));
        assert!(!workspace_settings::load(&store).unwrap().keep_a_todo_list);
        assert!(seen.try_recv().is_err(),"the accepted request was not repeated on quit");
    }

    #[test]
    fn job225_settings_a_panicking_worker_retracts_the_press_and_allows_the_next(){
        let tmp=Temp::new();let store=tmp.store("native");
        workspace_settings::write_settings(&store,&json!({"keepATodoList":true})).unwrap();
        let mut rt=window(store.clone(),SettingsPageId::Teammates);
        rt.state.settings_panel.io.before_io=Some(Arc::new(|_|panic!("fixture settings worker panicked")));
        press(&mut rt,"settings-plans");assert!(text(&rt,PLANS_OFF));
        finish_test(&mut rt.state);redraw(&mut rt);
        assert!(text(&rt,PLANS_ON));
        assert!(text(&rt,LOST));
        rt.state.settings_panel.io.before_io=None;
        press(&mut rt,"settings-plans");finish_test(&mut rt.state);redraw(&mut rt);
        assert!(text(&rt,PLANS_OFF));
        assert!(!workspace_settings::load(&store).unwrap().keep_a_todo_list);
    }

    #[test]
    fn job225_settings_appearance_refuses_the_theme_without_repeating_it_in_a_later_look(){
        let tmp=Temp::new();let store=tmp.store("native");
        workspace_settings::save_appearance(&store,AppearancePrefs::default()).unwrap();
        let mut rt=window(store.clone(),SettingsPageId::Appearance);
        rt.state.appearance=Some(true);rt.state.settings_panel.liquid_offered=true;redraw(&mut rt);
        for _ in 0..24{rt.frame(0.016);} // The newly offered Look row has finished entering.
        let (seen,release)=gate(&mut rt.state);
        press(&mut rt,"settings-theme-light");assert!(seen.recv_timeout(Duration::from_secs(30)).unwrap());
        assert_eq!(rt.state.appearance,Some(false),"the pressed theme is immediate");
        for _ in 0..24{rt.frame(0.016);} // Finish the first theme's visual transition while its write is held.
        // A first write refuses; later Look is a separate field. It may
        // not persist the first unconfirmed Theme.
        press(&mut rt,"settings-look-liquid");
        assert_eq!(rt.state.settings_panel.look,LookChoice::Liquid,"the real Look press queued the second choice");
        let file=store.root().join("appearance.json");
        std::fs::remove_file(&file).unwrap();std::fs::create_dir(&file).unwrap();
        release.send(()).unwrap();
        poll_until(&mut rt,||seen.try_recv()==Ok(true));
        assert_eq!(rt.state.appearance,Some(true));
        std::fs::remove_dir(&file).unwrap();
        workspace_settings::save_appearance(&store,AppearancePrefs::default()).unwrap();
        release.send(()).unwrap();finish_test(&mut rt.state);redraw(&mut rt);
        assert!(rt.state.settings_panel.error.is_empty(),"the later Look write answered: {}",rt.state.settings_panel.error);
        assert_eq!(rt.state.settings_panel.look,LookChoice::Liquid);
        let saved=workspace_settings::load_appearance(&store);
        assert_eq!(saved.theme,ThemeChoice::Dark);assert_eq!(saved.look,LookChoice::Liquid);
    }
    #[test]
    fn job225_an_earlier_saved_choice_does_not_undo_the_later_pending_choice(){
        let tmp=Temp::new();let store=tmp.store("native");
        workspace_settings::write_settings(&store,&json!({"keepATodoList":true})).unwrap();
        let mut rt=window(store.clone(),SettingsPageId::Teammates);
        let (seen,release)=gate(&mut rt.state);
        press(&mut rt,"settings-plans");assert!(text(&rt,PLANS_OFF));
        assert!(seen.recv_timeout(Duration::from_secs(30)).unwrap());
        press(&mut rt,"settings-plans");assert!(text(&rt,PLANS_ON));
        release.send(()).unwrap();
        poll_until(&mut rt,||seen.try_recv()==Ok(true));
        assert!(!workspace_settings::load(&store).unwrap().keep_a_todo_list);
        assert!(text(&rt,PLANS_ON),"the newer unsaved choice stays on while the older confirmed value is off");
        release.send(()).unwrap();finish_test(&mut rt.state);redraw(&mut rt);
        assert!(workspace_settings::load(&store).unwrap().keep_a_todo_list);
    }

    #[test]
    fn job225_a_browser_receipt_overtakes_a_settings_read_that_had_already_answered(){
        let tmp=Temp::new();let store=tmp.store("native");
        workspace_settings::write_settings(&store,&json!({"keepATodoList":false})).unwrap();
        let mut rt=window(store.clone(),SettingsPageId::Teammates);
        // Initial displayed On, older disk read Off. A new browser's actual
        // checked write is On again, the same as the initial display.
        rt.update(|s,_|reload(s));answered(&rt.state);
        let fresh=workspace_settings::write_settings(&store,&json!({"keepATodoList":true})).unwrap();
        rt.update(|s,_|external_settings(s,fresh));
        finish_test(&mut rt.state);redraw(&mut rt);
        assert!(text(&rt,PLANS_ON),"the older Off receipt cannot replace the newer browser answer");
    }

    #[test]
    fn job225_a_settings_read_does_not_erase_the_check_field_or_a_newer_startup_receipt(){
        let tmp=Temp::new();let store=tmp.store("native");
        let folder=tmp.0.join("project");
        std::fs::create_dir_all(&folder).unwrap();
        let path=folder.display().to_string();
        let ws=workspace_settings::workspace_id_for(&folder);
        workspace_settings::write_settings(&store,&json!({"checkCommands":{ws:"cargo test"},"replySize":"standard"})).unwrap();
        let mut rt=window(store,SettingsPageId::Workspace);
        rt.state.home.folder_path=Some(path);
        redraw(&mut rt);
        for _ in 0..24{rt.frame(0.016);} // The newly mounted editor must be hittable.
        rt.update(|s,_|reload(s));answered(&rt.state);
        rt.frame(0.016);
        let (x,y)=rt.find("settings-check-command").unwrap();rt.pointer_down(x,y);rt.pointer_up(x,y);
        rt.frame(0.016);rt.paste("npm test");rt.frame(0.016);
        assert_eq!(rt.state.settings_panel.check_command.text,"npm test","the real editor accepts typing BEFORE the old receipt");
        // Two other settings owners already landed a newer choice.
        rt.state.settings_panel.stay_awake=true;
        rt.state.settings_panel.settings.reply_size="large".into();
        finish_test(&mut rt.state);redraw(&mut rt);
        assert_eq!(rt.state.settings_panel.check_command.text,"npm test","a real typed edit stays in its field");
        assert!(rt.state.settings_panel.stay_awake);
        assert_eq!(rt.state.settings_panel.settings.reply_size,"large");
    }

    #[test]
    fn job225_settings_a_missing_profile_puts_back_the_choice_unless_this_is_a_demo(){
        let tmp=Temp::new();let store=tmp.store("native");
        let mut rt=window(store,SettingsPageId::Teammates);
        rt.state.data=None;
        press(&mut rt,"settings-plans");
        assert!(text(&rt,PLANS_ON));
        assert!(text(&rt,NO_STORE));
        rt.state.demo=true;
        press(&mut rt,"settings-plans");
        assert!(text(&rt,PLANS_OFF),"picture/demo choices stay session-only");
    }

}
