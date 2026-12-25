/* Original normalized events from pinned adapter fixtures, then the original
 * missionView functions on those events. Extra targeted normalized shapes
 * cover edge combinations the recordings don't happen to include. */
import { readFileSync } from 'node:fs'
const root=process.env.LOCUST_REFEREE_ROOT
const adapters=root+'/packages/runtime-adapters/src'
const fixtures=root+'/packages/runtime-adapters/test/fixtures'
const view=await import(root+'/apps/desktop/src/renderer/src/missionView.ts')
const cases=[]
const context=(runtime)=>({runId:'run_fixture',missionId:'mission_fixture',runtime,now:()=>new Date('2026-01-01T00:00:00.000Z')})
const completion={exitCode:0,signal:null,stderr:'',stderrTruncated:false,recordCount:0,cancelled:false,forcedTerminationAttempted:false}
function rawRows(file){return readFileSync(fixtures+'/'+file,'utf8').trim().split('\n').filter(s=>s.trim())}
function rows(file){return rawRows(file).map(JSON.parse)}
// Keep only the normalized projection evidence relevant to displaying steps.
// Raw provider records (often duplicated in evidence) are not fixture output.
function clean(events){
 return events.map((e,i)=>({...e,id:'evt_'+(i+1),sequence:i+1,runId:'run_fixture',missionId:'mission_fixture',occurredAt:e.occurredAt??'2026-01-01T00:00:00.000Z',runtimeThreadId:e.runtimeThreadId===undefined?undefined:'session_fixture',
  payload:{...e.payload,evidence:{redacted:true}}}))
}
async function recording(runtime,file,module,factory,extra={}){
 const make=(await import(adapters+'/'+module+'.ts'))[factory]
 const n=make({...context(runtime),...extra})
 const out=rawRows(file).flatMap((raw,i)=>n.accept({sequence:i+1,raw}))
 out.push(...n.finish(completion))
 cases.push({name:file,runtime,events:clean(out),source:'packages/runtime-adapters/test/fixtures/'+file})
}
for(const f of ['edit-and-write','helper-calls','background-stopped-with-run'])await recording('claude','claude/'+f+'.jsonl','claude-events','createClaudeEventNormalizer')
for(const f of ['write-mode-shell-rejected','edit-result-too-large','read-only-partial'])await recording('cursor','cursor/'+f+'.jsonl','cursor-events','createCursorEventNormalizer')
for(const f of ['write-mode-read-and-write','write-mode-edit-with-diff','todo-plan'])await recording('opencode','opencode/'+f+'.jsonl','opencode-events','createOpenCodeEventNormalizer')
for(const f of ['write-mode-view-then-edit','read-only-tools-denied','write-apply-patch'])await recording('copilot','copilot/'+f+'.jsonl','copilot-events','createCopilotEventNormalizer')
await recording('antigravity','antigravity/transcript-write-then-followup.jsonl','antigravity-events','createAntigravityEventNormalizer',{conversationId:'fixture'})
for(const f of ['command-allowed','reads-a-file','edit-then-command-denied'])await recording('antigravity','agy-2026-10-02/'+f+'.jsonl','agy-events','createAgyEventNormalizer',{sandbox:'workspace-write'})
await recording('muse','muse/wonder-tool-run-1.4.6.jsonl','muse-events','createMuseEventNormalizer')
const app=await import(adapters+'/app-server-events.ts')
for(const f of ['file-change','approval-declined','steer']){
 const n=app.createAppServerEventNormalizer(context('codex'))
 const events=rows('codex/'+f+'.jsonl').filter(r=>r.dir==='in'&&r.message?.method&&r.message.id===undefined).flatMap(r=>n.accept(r.message))
 cases.push({name:'codex/'+f,runtime:'codex',events:clean(events),source:'packages/runtime-adapters/test/fixtures/codex/'+f+'.jsonl'})
}
const acp=await import(adapters+'/acp-events.ts')
function acpRecords(file){
 const rs=[];const push=(method,params)=>rs.push({sequence:rs.length+1,raw:JSON.stringify({method,params})})
 const sessions=new Map(),asked=new Map();let prompted=false
 for(const line of rows(file)){
  const m=line.message;if(!m)continue
  if(line.dir==='out'){
   if(['session/new','session/load','session/resume'].includes(m.method))sessions.set(m.id,m.params?.sessionId)
   if(m.method==='session/prompt')prompted=true
   const req=m.method===undefined?asked.get(m.id):undefined
   const kind=req?.options.find(o=>o.optionId===m.result?.outcome?.optionId)?.kind
   if(kind?.startsWith('reject'))push(acp.ACP_DECLINED,{toolCallId:req.toolCallId})
  }else if(line.dir==='in'){
   if(m.id!==undefined&&m.result!==undefined&&sessions.has(m.id))push(acp.ACP_SESSION,{sessionId:m.result.sessionId??sessions.get(m.id)})
   if(m.method==='session/update'&&prompted)push(m.method,m.params)
   if(m.method==='session/request_permission')asked.set(m.id,{toolCallId:m.params.toolCall.toolCallId,options:m.params.options})
   if(m.result?.stopReason!==undefined)push(acp.ACP_PROMPT_RESULT,m.result)
  }
 }
 return rs
}
for(const [runtime,file] of [['copilot','copilot-1.0.88-bash-rejected'],['opencode','opencode-1.18.27-bash-rejected'],['acp','opencode-1.18.27-bash-rejected'],['kilo','opencode-1.18.27-bash-rejected']]){
 const n=acp.createAcpEventNormalizer(context(runtime)), path='acp/'+file+'.jsonl'
 const events=acpRecords(path).flatMap(r=>n.accept(r));events.push(...n.finish(completion))
 cases.push({name:runtime+'/'+file,runtime,events:clean(events),source:'packages/runtime-adapters/test/fixtures/'+path})
}
function ev(sourceAdapter,type,payload){return {id:'evt',runId:'run_fixture',missionId:'mission_fixture',sourceAdapter,type,payload:{...payload,evidence:{redacted:true}}}}
function call(runtime,name,toolKind,command,over={}){
 const {end='tool.completed',title,status,patch,exitCode,parentItemId,background,output,startedOnly=false,completionName,displayTarget}=over
 const itemId='tool_'+(++serial)
 const common={itemId,name,toolKind,...(command===undefined?{}:{command}),...(parentItemId?{parentItemId}:{})}
 return [ev(runtime,'tool.started',{...common,phase:'started',...(title===undefined?{}:{title}),...(background?{background}:{}),...(displayTarget?{displayTarget}:{})}),
  ...(!startedOnly?[ev(runtime,end,{...common,phase:end==='tool.failed'?'failed':'completed',...(completionName?{name:completionName}:{}),...(status?{status}:{}),...(patch?{patch}:{}),...(exitCode!==undefined?{exitCode}:{}),...(output?{output}:{})})]:[])]
}
let serial=0
const patch={text:'diff --git a/src/a.ts b/src/a.ts\n--- a/src/a.ts\n+++ b/src/a.ts\n@@ -1 +1 @@\n-old\n+new\n',added:1,removed:1,truncated:false}
const synthetic=(runtime,name,events)=>cases.push({name,runtime,events:clean(events),source:'targeted normalized adapter shape'})
synthetic('codex','typed-command-not-name',[...call('codex','tool','command_execution','git status'),...call('codex','odd','command_execution','rg --files')])
synthetic('codex','typed-edit-and-patch',[...call('codex','odd','command_execution','sed -i s/a/b/ src/a.ts'),...call('codex','odd','tool','src/a.ts',{patch})])
synthetic('claude','claude-actual-tools',[...call('claude','Read','tool_use','src/a.ts'),...call('claude','Bash','tool_use','pnpm test',{title:'Run tests',end:'tool.failed',exitCode:1,output:'bad'})])
synthetic('claude','skill-and-mcp',[...call('claude','Skill','tool_use','project:review'),...call('claude','mcp__docs__search','tool_use','word'),...call('claude','mcp__docs__read','tool_use','path')])
synthetic('opencode','same-call-renamed-at-completion',call('opencode','read','read','src/a.ts',{completionName:'other'}))
synthetic('antigravity','wait-skill-unknown',[...call('antigravity','manage_task','manage_task','status'),...call('antigravity','schedule','schedule','1000'),...call('antigravity','mystery','other','its own words')])
synthetic('cursor','unfinished-and-failed',[...call('cursor','await_shell','await_shell','job', {startedOnly:true}),...call('cursor','readToolCall','read','src/a.ts',{end:'tool.failed'}),...call('cursor','shell','shell','pnpm test',{status:'declined'}),...call('cursor','shell','shell','rm file',{status:'refused'})])
synthetic('copilot','background-and-observed',[...call('copilot','powershell','powershell','Get-Content src/a.ts',{background:true}),...call('copilot','observed_edit','observed_edit','src/a.ts',{patch})])
synthetic('kilo','acp-list-pattern',[...call('kilo','read','read','src/a.ts'),...call('kilo','file_search','search','src/**/*.rs'),...call('kilo','other','other',undefined,{displayTarget:'a safe display hint'})])
synthetic('acp','helper-with-child',[...call('acp','Task','tool_use','Inspect files'),...call('acp','Read','tool_use','child.txt',{parentItemId:'missing-parent'})])
synthetic('codex','spoken-boundaries',[...call('codex','shell','command_execution','ls'),ev('codex','message.delta',{itemId:'m1',operation:'append',text:'Now read it.',final:true}),...call('codex','shell','command_execution','cat src/a.ts'),...call('codex','shell','command_execution','pnpm test',{startedOnly:true})])
synthetic('codex','thoughts-silent-and-spoken',[ev('codex','step.started',{itemId:'think1',stepKind:'reasoning'}),ev('codex','step.completed',{itemId:'think1',stepKind:'reasoning',durationMs:4000}),...call('codex','shell','command_execution','ls'),ev('codex','step.started',{itemId:'think2',stepKind:'reasoning'}),ev('codex','step.completed',{itemId:'think2',stepKind:'reasoning',message:'**Checking tests**',durationMs:4000}),...call('codex','shell','command_execution','pnpm test')])
// Apple Intelligence has no tools. Gemini's current integration does not
// have its own tool adapter; a message-only record must invent no groups.
for(const runtime of ['apple','gemini'])synthetic(runtime,'message-only', [ev(runtime,'message.delta',{itemId:'m1',text:'Reply.',operation:'append',final:true})])
// Late naming during completion may fill in blanks, never replace the
// target or title that the start already named. Both cases exercise the
// original event projection instead of inventing a Rust expected string.
const late=(runtime,id,command,title,endCommand,endTitle)=>{
 const common={itemId:id,name:'odd',toolKind:'command_execution'}
 return [ev(runtime,'tool.started',{...common, ...(command===undefined?{}:{command}), ...(title===undefined?{}:{title}),phase:'started'}),
 ev(runtime,'tool.completed',{...common,command:endCommand,title:endTitle,phase:'completed',exitCode:0})]
}
synthetic('codex','fill-late-command-title',late('codex','late1',undefined,undefined,'git status','Check the repository'))
synthetic('codex','keep-start-command-title',late('codex','late2','git status','Check the repository','rg --files','Wrong later title'))
synthetic('codex','keep-start-command',late('codex','late3','git status',undefined,'rg --files',undefined))
// Isolated edge witnesses: no second entry or title can mask a lost
// completion, command kind, helper, failure tone or unknown tool.
synthetic('codex','fill-late-command-alone',late('codex','late4',undefined,undefined,'git status',undefined))
synthetic('codex','typed-command-edit-alone',call('codex','odd','command_execution','sed -i s/a/b/ src/a.ts'))
synthetic('codex','typed-patch-alone',call('codex','odd','tool','src/a.ts',{patch}))
synthetic('cursor','failed-tool-alone',call('cursor','readToolCall','read','src/a.ts',{end:'tool.failed',output:'The file could not be read.'}))
synthetic('claude','helper-alone',call('claude','Agent','tool_use','Inspect files'))
synthetic('acp','unknown-tool-alone',call('acp','mystery','other',undefined))
for(const c of cases){
 for(const running of [false,true]){
  let events=c.events.filter(e=>!running||!['run.completed','run.failed','run.cancelled'].includes(e.type))
  if(!running&&!events.some(e=>['run.completed','run.failed','run.cancelled'].includes(e.type)))events=clean([...events,ev(c.runtime,'run.completed',{process:completion})])
  const thread=view.buildThread(events,{running,workspacePath:'C:\\work\\scratch',mayEdit:true})
  const groups=thread.filter(i=>i.type==='steps').map(g=>{
    const entries=view.activityEntries(g.details,'C:\\work\\scratch')
    return {finished:g.finished,live:!!g.live,superseded:!!g.superseded,
      details:g.details.map(d=>({kind:d.kind,name:d.name,tool:d.tool??null,settled:d.settled,failed:!!d.failed})),
      closed:view.stepsLine(g.details,g.finished,'C:\\work\\scratch'),
      open:view.stepsLine(g.details,g.finished,'C:\\work\\scratch',{open:true}),
      entries:entries.map(e=>({kind:e.kind,settled:e.settled??null,failed:e.failed??null}))}
  })
  console.log(JSON.stringify({...c,events,running,workspace:'C:\\work\\scratch',groups}))
 }
}
