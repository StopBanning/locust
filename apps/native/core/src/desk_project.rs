//! Paired-browser project/branch requests. The chosen workspace comes from
//! the host, not from the browser. DeskHost admits these channels before
//! this adapter runs on its request worker. All git/gh work goes through
//! the existing guarded managers; no native window is touched here.
use crate::{desk_host::DeskValue, engine_api::EngineApi, folder_commit::{self, CommitResult, FolderChanges, Network, Then}, pull_requests::{self, PullLinkReader, PullRequestReview, IssueLinkState}, store::Store, worktrees::{self, LandBlock, LandResult, Manager}};
use serde_json::{Value, json};
use std::{path::{Path, PathBuf}, sync::Arc};

pub const CHANNELS: &[&str] = &["workspace:files", "folder:repository", "folder:changes", "folder:diff", "folder:commit", "folder:pull-request", "github:pull-link", "github:issue-link", "worktrees:review", "worktrees:turn-diff", "worktrees:land-preview", "worktrees:land", "worktrees:resolve"];

struct SharedNetwork(Arc<dyn Network>);
impl Network for SharedNetwork {
    fn run(&self, program: &str, args: &[String], cwd: &Path) -> Result<String,String> {
        self.0.run(program,args,cwd)
    }
}

/// One per host, not one per call: the existing GitHub readers retain their
/// five-minute sign-in and per-link caches over successive browser requests.
pub struct ProjectHandlers {
    commits: folder_commit::FolderCommits,
    links: PullLinkReader,
    shown: Shown,
}
/// What a paired page was last shown of each landing, by the person's folder and the teammate.
type Shown = std::sync::Mutex<std::collections::BTreeMap<(PathBuf, String), worktrees::LandPreview>>;
impl Default for ProjectHandlers {
    fn default() -> Self { Self::new(Arc::new(folder_commit::RealNetwork)) }
}
impl ProjectHandlers {
    pub fn new(network: Arc<dyn Network>) -> Self {
        Self { commits: folder_commit::FolderCommits::new(Box::new(SharedNetwork(network.clone()))), links: PullLinkReader::new(network), shown: Shown::default() }
    }
    pub fn answer(&self, store: &Store, chosen: Option<&Path>, engine: &dyn EngineApi,
        channel: &str, args: &[DeskValue]) -> Result<DeskValue,String> {
        self.answer_with(store, chosen, &|| engine.running_now(), channel, args)
    }
    fn answer_with(&self, store: &Store, chosen: Option<&Path>, running: &dyn Fn()->Result<Vec<String>,String>,
        channel:&str, args:&[DeskValue]) -> Result<DeskValue,String> {
        if !CHANNELS.contains(&channel) { return Err("Locust on your computer does not know that call.".into()); }
        // Main index.ts:3581–3585: requests carry ONLY an address, not a
        // program or a URL. PullLinkReader already checks the exact keys.
        match channel {
            "github:pull-link" => return Ok(optional(match args {
                [DeskValue::Json(v)] => self.links.read(v).map(|p| json!({"state":p.state.as_str(),"checks":p.checks.as_str(),"passed":p.passed,"failed":p.failed,"running":p.running,"total":p.total})),
                _ => None,
            })),
            "github:issue-link" => return Ok(optional(match args {
                [DeskValue::Json(v)] => self.links.read_issue(v).map(|i| json!({"state":match i.state { IssueLinkState::Open=>"open",IssueLinkState::ClosedCompleted=>"closed-completed",IssueLinkState::ClosedNotPlanned=>"closed-not-planned" },"title":i.title})),
                _=>None,
            })),
            _=>{}
        }
        if matches!(channel,"workspace:files" | "folder:repository" | "folder:changes" | "folder:pull-request") && !args.is_empty() {
            return Err("That request was rejected.".into());
        }
        let folder = chosen.and_then(checked_folder);
        let value = match channel {
            // Electron index.ts:7179–7189. No browser-chosen folder.
            "workspace:files" => {
                let Some(folder) = folder else {return Ok(DeskValue::Json(no("Choose the folder your teammates work in first.")));};
                if std::fs::read_dir(&folder).is_err() { no("The folder's files could not be listed.") }
                else { let (paths,truncated)=crate::workspace_files::list(&folder); json!({"ok":true,"paths":paths,"truncated":truncated}) }
            }
            "folder:repository" => return Ok(optional(folder.as_deref().and_then(crate::changes::repository).map(Value::Bool))),
            "folder:pull-request" => return Ok(optional(folder.as_deref().and_then(|f|self.commits.pull_request(f)).map(public_pull))),
            "folder:diff" => {
                // index.ts:3588–3591: only an optional 40–64 digit
                // lowercase commit SHA, never arbitrary git arguments.
                let sha=match args {
                    []|[DeskValue::Undefined]=>None,
                    [DeskValue::Json(Value::String(s))] if (40..=64).contains(&s.len()) && s.bytes().all(|c|c.is_ascii_digit()||matches!(c,b'a'..=b'f'))=>Some(s.as_str()),
                    _=>return Ok(DeskValue::Json(not_repo())),
                };
                match folder.and_then(|f|crate::changes::read_for_browser(&f,sha).ok()) {
                    Some(d) if d.raw.is_empty()&&d.commits.is_empty()=>json!({"kind":"none","why":"clean"}),
                    Some(d)=>json!({"kind":"diff","base":d.base,"branch":d.branch,"text":d.raw,"truncated":d.truncated,"showing":d.showing,
                        "commits":d.commits.iter().filter_map(|(sha,subject)|d.commit_details.get(sha).map(|c|json!({"sha":sha,"short":c.short,"subject":subject,"author":c.author,"at":c.at}))).collect::<Vec<_>>()}),
                    None=>not_repo(),
                }
            }
            "folder:changes" => folder.map(|f|public_changes(self.commits.changes(&f))).unwrap_or_else(not_repo),
            // index.ts:3618–3625: the shown list is mandatory, and binds
            // the commit to the list the person saw. Then is not a command.
            "folder:commit" => {
                let Some((message,then,shown,fixes))=commit_args(args) else { return Ok(DeskValue::Json(commit_refused("That commit request was not understood."))); };
                let Some(folder)=folder else { return Ok(DeskValue::Json(commit_refused("There is nothing to commit in this folder now."))); };
                public_commit(self.commits.commit(&folder,message,then,Some(&shown),fixes))
            }
            _ => worktree(&self.shown,store,folder.as_deref(),running,channel,args),
        };
        Ok(DeskValue::Json(value))
    }
}
fn optional(v:Option<Value>)->DeskValue { v.map(DeskValue::Json).unwrap_or(DeskValue::Undefined) }
fn no(message:&str)->Value {json!({"ok":false,"message":message})}
fn ok(data:Value)->Value {json!({"ok":true,"data":data})}
fn review_rejected(message:&str)->Value {json!({"ok":false,"error":{"code":"REVIEW_UNAVAILABLE","message":crate::secrets::redact_secrets(message)}})}
fn commit_refused(message:&str)->Value {json!({"kind":"refused","message":crate::secrets::redact_secrets(message)})}
fn not_repo()->Value {json!({"kind":"none","why":"not-a-repository"})}
fn checked_folder(folder:&Path)->Option<PathBuf> {
    if !folder.is_absolute() { return None; }
    let real=folder.canonicalize().ok()?;
    let install=crate::workspace_launch::startup_install_directory(std::env::current_exe().ok().as_deref());
    (real.is_dir() && !crate::workspace_launch::is_inside_directory(&real.to_string_lossy(),install.as_deref(),cfg!(windows))
        && !real.join("resources").join("app.asar").exists()).then_some(real)
}
fn public_changes(c:FolderChanges)->Value {
    match c {
        FolderChanges::None(folder_commit::Nothing::NotARepository)=>not_repo(),
        FolderChanges::None(folder_commit::Nothing::Clean)=>json!({"kind":"none","why":"clean"}),
        FolderChanges::Blocked{why,files}=>json!({"kind":"blocked","why":match why {
            folder_commit::Blocked::Merging=>"merging",folder_commit::Blocked::Rebasing=>"rebasing",
            folder_commit::Blocked::Detached=>"detached",folder_commit::Blocked::Conflicted=>"conflicted",
            folder_commit::Blocked::BranchName=>"branch-name"},"files":files}),
        FolderChanges::Changes{branch,files,remote}=>{
            let mut v=json!({"kind":"changes","branch":branch,"files":files.iter().map(|f|json!({"path":f.path,"status":f.status.word()})).collect::<Vec<_>>()});
            if let Some(r)=remote {v["remote"]=json!({"name":r.name,"upstream":r.upstream,"defaultBranch":r.default_branch,"pullRequests":r.pull_requests});}
            v
        }
    }
}
fn public_pull(p:pull_requests::FolderPullRequest)->Value {
    let mut v=json!({"number":p.number,"title":p.title,"url":p.url,"state":p.state.as_str(),"checks":p.checks.as_str(),"checkCount":p.check_count,"notPassed":p.not_passed});
    if let Some(review)=p.review {v["review"]=json!(match review {PullRequestReview::Approved=>"approved",PullRequestReview::ChangesRequested=>"changes-requested",PullRequestReview::ReviewRequired=>"review-required"});}
    if p.conflicts {v["conflicts"]=json!(true);}
    if let Some(at)=p.updated_at {v["updatedAt"]=json!(at);}
    v
}
fn text(v:&DeskValue)->Option<&str> {match v {DeskValue::Json(Value::String(s))=>Some(s),_=>None}}
fn commit_args(args:&[DeskValue])->Option<(&str,Then,Vec<String>,Option<u32>)> {
    let [message,then,DeskValue::Json(Value::Array(shown)),rest @ ..]=args else{return None;};
    let message=text(message)?;
    if message.encode_utf16().count()>20_000 || message.contains('\0') || shown.len()>100_000{return None;}
    // desk_access permits only the commit itself from a browser. Keep
    // that boundary even if this adapter is used by another host.
    let then=match text(then)? {"commit"=>Then::Commit,_=>return None};
    let shown=shown.iter().map(|v|v.as_str().filter(|s|s.encode_utf16().count()<=4096 && !s.contains('\0')).map(str::to_owned)).collect::<Option<Vec<_>>>()?;
    let fixes=match rest {[] | [DeskValue::Undefined]=>None,[DeskValue::Json(n)]=>Some(n.as_u64().filter(|n|(1..1_000_000_000).contains(n))? as u32),_=>return None};
    Some((message,then,shown,fixes))
}
fn public_commit(c:CommitResult)->Value {
    match c {
        CommitResult::Refused(message)=>commit_refused(&message),
        CommitResult::Done{sha,branch,files,left_out,new_branch,pushed,pull_request_url,after}=>{
            let mut v=json!({"kind":"done","sha":sha,"branch":branch,"files":files,"leftOut":left_out});
            if let Some(s)=new_branch {v["newBranch"]=json!(s);}
            if let Some(b)=pushed {v["pushed"]=json!(b);}
            if let Some(s)=pull_request_url {v["pullRequestUrl"]=json!(s);}
            if let Some(s)=after {v["after"]=json!(crate::secrets::redact_secrets(&s));}
            v
        }
    }
}
fn public_block(b:LandBlock)->Value {
    match b {
        LandBlock::Nothing=>json!({"kind":"nothing"}),LandBlock::Detached=>json!({"kind":"detached"}),
        LandBlock::Merging=>json!({"kind":"merging"}),LandBlock::MarkersUnchecked=>json!({"kind":"markers-unchecked"}),
        LandBlock::OldGit(version)=>{let mut v=json!({"kind":"old-git"});if let Some(vsn)=version{v["version"]=json!(vsn);}v},
        LandBlock::Unsaved(files)=>json!({"kind":"unsaved","files":files}),LandBlock::Markers(files)=>json!({"kind":"markers","files":files}),
        // The page is Electron's own and knows these blocks only: each new one is the known one that asks the same of the person.
        LandBlock::YourChanges(files)|LandBlock::YourStaged(files)=>json!({"kind":"your-changes","files":files}),
        LandBlock::YourMerge=>json!({"kind":"your-changes","files":["your own unfinished merge"]}),LandBlock::Moved=>json!({"kind":"markers-unchecked"}),
        LandBlock::Conflicts(files)=>json!({"kind":"conflicts","files":files}),
    }
}
fn public_review(r:worktrees::BranchReview)->Value {
    let mut v=json!({"branch":r.branch,"base":r.base,"turns":r.turns.iter().map(|t|{
        let mut v=json!({"sha":t.sha,"subject":t.subject,"at":t.at,"files":t.files});if t.merge{v["merge"]=json!(true);}v
    }).collect::<Vec<_>>(),"uncommitted":r.uncommitted});
    if let Some(s)=r.against{v["against"]=json!(s);}
    if let Some(s)=r.diff{v["diff"]=json!(s);}
    v
}
fn public_preview(p:worktrees::LandPreview,busy:bool)->Value {
    let mut v=json!({"branch":p.branch,"files":p.files,"draft":p.draft});
    if let Some(s)=p.onto{v["onto"]=json!(s);}
    if busy && p.block!=Some(LandBlock::Nothing){v["block"]=json!({"kind":"busy"});}
    else if let Some(b)=p.block{v["block"]=public_block(b);}
    v
}

/// Use the roster's saved folder, never an argument's path. A missing
/// owner or an unreadable live receipt cannot authorize destructive git.
fn worktree(shown:&Shown,store:&Store,chosen:Option<&Path>,running:&dyn Fn()->Result<Vec<String>,String>,channel:&str,args:&[DeskValue])->Value {
    let not_known=||review_rejected("That teammate has no own branch here.");
    let (Some(id),rest)= (args.first().and_then(text),args.get(1..).unwrap_or_default()) else{return not_known()};
    if !crate::ledger::safe_id(id) {return not_known();}
    let result=(||->Result<Value,String>{
        let team=crate::people::team_read_only(store)?;
        let teammate=crate::native::parse_roster(&team.to_string())?.into_iter().find(|t|t.id==id).ok_or("That teammate has no own branch here.")?;
        let row=team["teammates"].as_array().and_then(|rows|rows.iter().find(|row|row["teammateId"]==id)).ok_or("That teammate has no own branch here.")?;
        if row.get("folder").is_some_and(|f|!f.is_null()) && teammate.folder.is_none() { return Err("That teammate's folder could not be read.".into()); }
        let folder=match teammate.folder.as_deref(){
            Some(f)=>checked_folder(Path::new(f)),None=>chosen.map(Path::to_owned)
        }.ok_or("That teammate has no own branch here.")?;
        let manager=Manager::new(&folder);
        let busy=||->Result<bool,String>{
            let live=running()?;
            // Match index.ts:9782–9786, but do not turn an unreadable
            // owner register or an unanswered engine into idle.
            let (owners,_)=crate::people::presentation_owners(store)?;
            Ok(live.iter().any(|m|owners.get(m).map(String::as_str)==Some(id)))
        };
        Ok(match (channel,rest) {
            ("worktrees:review",[])=>ok(public_review(manager.review(id)?)),
            ("worktrees:turn-diff",[sha])=>ok(json!({"diff":manager.turn_diff(id,text(sha).ok_or("That teammate has no own branch here.")?)?})),
            ("worktrees:land-preview",[])=>{
                let p=manager.land_preview(id,&teammate.name)?;
                shown.lock().unwrap_or_else(|e|e.into_inner()).insert((folder.clone(),id.to_owned()),p.clone());
                ok(public_preview(p,busy()?))
            },
            ("worktrees:land",[message])=>{
                if busy()?{return Ok(ok(json!({"kind":"blocked","block":{"kind":"busy"}})));}
                let message=crate::groups::utf16_prefix(text(message).unwrap_or_default(),20_000);
                // Only what the page was shown: a commit made since is looked at before it lands.
                let seen=shown.lock().unwrap_or_else(|e|e.into_inner()).get(&(folder.clone(),id.to_owned())).cloned()
                    .ok_or("Look at what would land first, then land it.")?;
                let landed=manager.land_as_read(id,&teammate.name,&message,Some(&seen));
                ok(match landed.map_err(|e|format!("{e} Your checkout is as it was."))?{
                    LandResult::Landed{sha,onto,files,branch_reset}=>json!({"kind":"landed","sha":sha,"onto":onto,"files":files,"branchReset":branch_reset}),
                    LandResult::Blocked(b)=>json!({"kind":"blocked","block":public_block(b)}),
                    LandResult::Refused(message)=>commit_refused(&message),
                })
            }
            ("worktrees:resolve",[])=>{
                if busy()? {return Err(format!("{} is working. Ask again when the turn ends.",teammate.name));}
                let preview=manager.land_preview(id,&teammate.name)?;
                let onto=preview.onto.ok_or("Your checkout is not on a branch, so there is nothing to merge from.")?;
                let files=match preview.block {
                    Some(LandBlock::Merging)=>preview.files,
                    Some(LandBlock::Markers(files))=>files,
                    _=>manager.start_resolving(id).map_err(|e|format!("{e} Your checkout was not touched."))?,
                };
                ok(json!({"onto":onto,"files":files}))
            }
            _=>return Err("That request was rejected.".into()),
        })
    })();
    result.unwrap_or_else(|e|review_rejected(&e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    struct Temp(PathBuf);
    impl Drop for Temp {fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
    fn fixture()->(Temp,Store,PathBuf){
        let t=Temp(std::env::temp_dir().join(format!("locust-desk-project-{}",crate::invariants::unique_nanos())));
        let work=t.0.join("work");std::fs::create_dir_all(&work).unwrap();
        let store=Store::with_codex(t.0.join("native"),t.0.join("electron"),vec![]).unwrap();
        std::fs::create_dir_all(store.root()).unwrap();
        (t,store,work.canonicalize().unwrap())
    }
    fn git(folder:&Path,args:&[&str])->String {
        let out=std::process::Command::new("git").args(args).current_dir(folder).output().unwrap();
        assert!(out.status.success(),"{args:?}: {}",String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }
    fn repo(folder:&Path){
        git(folder,&["init","-q","-b","main"]);
        git(folder,&["config","user.name","Fixture"]);
        git(folder,&["config","user.email","fixture@example.invalid"]); // public-guard: allow
        std::fs::write(folder.join("one.txt"),"before\n").unwrap();
        git(folder,&["add","one.txt"]);git(folder,&["commit","-q","-m","Initial"]);
    }
    #[derive(Default)]
    struct FakeNet(Mutex<Vec<Vec<String>>>);
    impl Network for FakeNet {
        fn run(&self, program:&str,args:&[String],_:&Path)->Result<String,String>{
            assert_eq!(program,"gh","no real network or external commands");
            self.0.lock().unwrap().push(args.to_vec());
            match args.first().map(String::as_str){
                Some("auth")=>Ok("Signed in".into()),
                Some("pr") if args.get(2).is_some_and(|v|v=="7")=>Ok(json!({"state":"OPEN","isDraft":false,"statusCheckRollup":[],"title":"Fixture"}).to_string()),
                Some("issue")=>Ok(json!({"state":"CLOSED","stateReason":"COMPLETED","title":"Fixture issue"}).to_string()),
                Some("pr")=>Ok(json!({"number":7,"url":"https://github.com/fixture/project/pull/7","title":"Fixture","state":"OPEN","isDraft":false,"statusCheckRollup":[],"reviewDecision":"APPROVED"}).to_string()),
                _=>panic!("unexpected fake call"),
            }
        }
    }
    fn args(v:Vec<Value>)->Vec<DeskValue>{v.into_iter().map(DeskValue::Json).collect()}
    fn call(s:&ProjectHandlers,store:&Store,folder:Option<&Path>,ch:&str,values:Vec<Value>)->DeskValue{
        s.answer_with(store,folder,&||Ok(vec![]),ch,&args(values)).unwrap()
    }
    #[test]
    fn job220_d2_workspace_list_only_uses_hosts_chosen_folder(){
        let(t,store,work)=fixture();
        std::fs::write(work.join("one.txt"),"one").unwrap();
        std::fs::create_dir(work.join(".locust")).unwrap();std::fs::write(work.join(".locust/secret"),"not listed").unwrap();
        let outside=t.0.join("outside");std::fs::create_dir(&outside).unwrap();std::fs::write(outside.join("secret.txt"),"outside").unwrap();
        let s=ProjectHandlers::new(Arc::new(FakeNet::default()));
        assert_eq!(call(&s,&store,Some(&work),"workspace:files",vec![]).to_json_lossy(),json!({"ok":true,"paths":["one.txt"],"truncated":false}));
        assert!(s.answer_with(&store,Some(&work),&||Ok(vec![]),"workspace:files",&args(vec![json!(outside)])).is_err());
        assert_eq!(call(&s,&store,None,"workspace:files",vec![]).to_json_lossy(),no("Choose the folder your teammates work in first."));
        assert_eq!(call(&s,&store,Some(Path::new(".")),"workspace:files",vec![]).to_json_lossy()["ok"],false);
    }
    #[test]
    fn job220_d2_commit_binds_to_current_shown_files_and_validates_shape(){
        let(_t,store,work)=fixture();repo(&work);
        let net=Arc::new(FakeNet::default());let s=ProjectHandlers::new(net.clone());
        assert_eq!(call(&s,&store,Some(&work),"folder:repository",vec![]),DeskValue::Json(json!(true)));
        std::fs::write(work.join("one.txt"),"after\n").unwrap();
        assert_eq!(call(&s,&store,Some(&work),"folder:changes",vec![]).to_json_lossy(),json!({"kind":"changes","branch":"main","files":[{"path":"one.txt","status":"modified"}]}));
        let before=git(&work,&["rev-parse","HEAD"]);
        let stale=call(&s,&store,Some(&work),"folder:commit",vec![json!("Save"),json!("commit"),json!([])]).to_json_lossy();
        assert_eq!(stale["kind"],"refused");assert_eq!(git(&work,&["rev-parse","HEAD"]),before);
        for bad in [vec![json!("Save"),json!("--force"),json!(["one.txt"])],vec![json!("Save"),json!("push"),json!(["one.txt"])],vec![json!("Save"),json!("pull-request"),json!(["one.txt"])],vec![json!("Save"),json!("commit"),json!(["one.txt"]),json!(0)],vec![json!("Save"),json!("commit")]] {
            assert_eq!(call(&s,&store,Some(&work),"folder:commit",bad).to_json_lossy(),commit_refused("That commit request was not understood."));
        }
        assert_eq!(git(&work,&["rev-parse","HEAD"]),before);
        let done=call(&s,&store,Some(&work),"folder:commit",vec![json!("Save"),json!("commit"),json!(["one.txt"])]).to_json_lossy();
        assert_eq!(done["kind"],"done");assert_eq!(done["files"],1);assert_ne!(git(&work,&["rev-parse","HEAD"]),before);
        assert_eq!(call(&s,&store,Some(&work),"folder:changes",vec![]).to_json_lossy(),json!({"kind":"none","why":"clean"}));
        assert!(net.0.lock().unwrap().is_empty());
    }
    #[test]
    fn job220_d2_link_requests_allow_only_exact_address_and_reuse_the_existing_reader(){
        let(_t,store,work)=fixture();let net=Arc::new(FakeNet::default());let s=ProjectHandlers::new(net.clone());
        let good=json!({"owner":"fixture","repo":"project","number":7});
        let pull=call(&s,&store,Some(&work),"github:pull-link",vec![good.clone()]).to_json_lossy();
        assert_eq!(pull,json!({"state":"open","checks":"none","passed":0,"failed":0,"running":0,"total":0}));
        assert_eq!(call(&s,&store,Some(&work),"github:pull-link",vec![good.clone()]).to_json_lossy(),pull);
        assert_eq!(call(&s,&store,Some(&work),"github:issue-link",vec![good]).to_json_lossy(),json!({"state":"closed-completed","title":"Fixture issue"}));
        for bad in [json!({"owner":"fixture","repo":"project","number":7,"url":"https://example.invalid"}),json!({"owner":"--help","repo":"project","number":7}),json!({"owner":"fixture","repo":"project","number":0})]{
            assert_eq!(call(&s,&store,Some(&work),"github:pull-link",vec![bad]),DeskValue::Undefined);
        }
        let asked=net.0.lock().unwrap();
        assert_eq!(asked.len(),2);
        assert_eq!(&asked[0][..5],["pr","view","7","--repo","fixture/project"]);
        assert_eq!(&asked[1][..5],["issue","view","7","--repo","fixture/project"]);
    }
    #[test]
    fn job220_d2_folder_pull_reads_its_branch_with_the_shared_network_seam(){
        let(_t,store,work)=fixture();repo(&work);
        git(&work,&["checkout","-q","-b","feature"]);
        git(&work,&["remote","add","origin","https://github.com/fixture/project.git"]);
        let net=Arc::new(FakeNet::default());let s=ProjectHandlers::new(net.clone());
        let pr=call(&s,&store,Some(&work),"folder:pull-request",vec![]).to_json_lossy();
        assert_eq!(pr["number"],7);assert_eq!(pr["review"],"approved");assert!(pr.get("conflicts").is_none());
        assert_eq!(call(&s,&store,Some(&work),"folder:pull-request",vec![]).to_json_lossy(),pr);
        assert_eq!(net.0.lock().unwrap().len(),2);
    }
    #[test]
    fn job220_d2_worktree_uses_saved_folder_exact_turn_and_live_gate(){
        let(t,store,work)=fixture();repo(&work);
        let other=t.0.join("other");std::fs::create_dir(&other).unwrap();repo(&other);
        let other=other.canonicalize().unwrap();
        let manager=Manager::new(&other);
        let copy=manager.ensure("tm_wren","Wren",None).unwrap();
        std::fs::write(copy.join("one.txt"),"the other branch\n").unwrap();
        git(&copy,&["add","one.txt"]);git(&copy,&["commit","-q","-m","Branch turn"]);
        let sha=git(&copy,&["rev-parse","HEAD"]);
        store.save_json("teammates.json",&json!({"schemaVersion":1,"teammates":[{"teammateId":"tm_wren","name":"Wren","role":crate::native::ROLES[0],"hue":crate::native::HUES[0],"createdAt":"2026-01-01T00:00:00Z","folder":other}],"missionOwners":{"m_live":"tm_wren"}})).unwrap();
        let s=ProjectHandlers::new(Arc::new(FakeNet::default()));
        let review=call(&s,&store,Some(&work),"worktrees:review",vec![json!("tm_wren")]).to_json_lossy();
        assert_eq!(review["ok"],true);assert_eq!(review["data"]["turns"][0]["sha"],sha);
        let diff=call(&s,&store,Some(&work),"worktrees:turn-diff",vec![json!("tm_wren"),json!(sha)]).to_json_lossy();
        assert!(diff["data"]["diff"].as_str().unwrap().contains("the other branch"));
        assert_eq!(call(&s,&store,Some(&work),"worktrees:turn-diff",vec![json!("tm_wren"),json!(git(&other,&["rev-parse","HEAD"]))]).to_json_lossy()["ok"],false);
        let live=||Ok(vec!["m_live".into()]);
        let preview=s.answer_with(&store,Some(&work),&live,"worktrees:land-preview",&args(vec![json!("tm_wren")])).unwrap().to_json_lossy();
        assert_eq!(preview["data"]["block"],json!({"kind":"busy"}));
        let before=git(&other,&["rev-parse","HEAD"]);
        let land=args(vec![json!("tm_wren"),json!("Land change")]);
        assert_eq!(s.answer_with(&store,Some(&work),&live,"worktrees:land",&land).unwrap().to_json_lossy(),ok(json!({"kind":"blocked","block":{"kind":"busy"}})));
        assert_eq!(s.answer_with(&store,Some(&work),&live,"worktrees:resolve",&args(vec![json!("tm_wren")])).unwrap().to_json_lossy()["ok"],false);
        assert_eq!(s.answer_with(&store,Some(&work),&||Err("No engine answer".into()),"worktrees:land",&land).unwrap().to_json_lossy()["ok"],false);
        assert_eq!(git(&other,&["rev-parse","HEAD"]),before);
        // Idle now, and the page has seen the preview above. A commit made since then does not land unseen.
        let idle=||Ok(Vec::new());
        std::fs::write(copy.join("two.txt"),"not looked at\n").unwrap();
        git(&copy,&["add","two.txt"]);git(&copy,&["commit","-q","-m","Unseen turn"]);
        let landed=s.answer_with(&store,Some(&work),&idle,"worktrees:land",&land).unwrap().to_json_lossy();
        assert_eq!(landed["data"]["kind"],"blocked");
        assert_eq!(git(&other,&["rev-parse","HEAD"]),before);
        // Never shown at all (another window's page, or Locust started again since): looked at first.
        let fresh=ProjectHandlers::new(Arc::new(FakeNet::default()));
        assert_eq!(fresh.answer_with(&store,Some(&work),&idle,"worktrees:land",&land).unwrap().to_json_lossy()["ok"],false);
        assert_eq!(git(&other,&["rev-parse","HEAD"]),before);
        let mut broken=serde_json::from_str::<Value>(&std::fs::read_to_string(store.root().join("teammates.json")).unwrap()).unwrap();
        broken["teammates"][0]["folder"]=json!({"not":"a folder"});
        store.save_json("teammates.json",&broken).unwrap();
        assert_eq!(call(&s,&store,Some(&other),"worktrees:review",vec![json!("tm_wren")]).to_json_lossy()["ok"],false);
        std::fs::write(store.root().join("teammates.json"),"{broken").unwrap();
        assert_eq!(call(&s,&store,Some(&work),"worktrees:review",vec![json!("tm_wren")]).to_json_lossy()["ok"],false);
        assert_eq!(git(&other,&["rev-parse","HEAD"]),before);
    }
}
