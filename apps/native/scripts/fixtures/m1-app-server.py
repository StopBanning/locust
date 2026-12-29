#!/usr/bin/env python3
"""Synthetic JSON-RPC, based on runtime-adapters/test/codex-app-server-run.test.ts fakeServer.
No Codex invocation, config, credentials, or network. Assertions validate the client policy.
"""
import json, os, sys, time
if os.environ.get("M1_PID_FILE"):
    with open(os.environ["M1_PID_FILE"], "w") as f:
        f.write(str(os.getpid()))
scenario = sys.argv[1] if len(sys.argv) > 1 else 'success'
# Compare has genuinely distinct ordinary models; the rest of the fake's callers still require its single original ID.
compare_sessions = sys.argv[2:] == ['--compare-models']
synthetic_models = ('synthetic-model', 'synthetic-model-beta') if compare_sessions or scenario == 'resume-model-effort' else ('synthetic-model',)
# A new compare column owns its own Codex thread. The original fixed
# id remains for all ordinary fixtures. A process's new thread is distinct
# from the other compare children; a resume must read back that earlier id.
thread_id = f'thread_fake_compare_{os.getpid()}' if compare_sessions else 'thread_fake'
# M2: `resume` / `resume-interrupt` / `resume-failure` / `resume-refused` run the follow-up path (thread/resume, never
# thread/start) with the follow-up prompt; the rest are the M1 scenarios.
# M3b: `approve-allow` / `approve-deny` use Approve-each policy (untrusted + workspace-write).
resuming = scenario.startswith('resume')
cards_mode = scenario.startswith('cards-')
relay_mode = scenario.startswith('relay-')
room_mode = scenario.startswith('room-')
approving = scenario.startswith('approve-')
# `qa0365-*` (qa-0365-concurrency.test.ts): Accept-edits runs that write in the shared folder.
qa_mode = scenario.startswith('qa0365-')
is_resumed_turn = False
is_forked_turn = False
base = scenario[len('resume-'):] if scenario.startswith('resume-') else ('success' if scenario == 'resume' else scenario)
# `rewind`: an edited earlier message starts again COLD from the turn before it (thread/start, never thread/resume),
# told what was said up to there.
rewinding = scenario in ('rewind', 'rewind-edited')
# `cold`: a follow-up whose session is not on this computer starts again (thread/start), told what was said.
# `cold-earlier`: the same after the turn session_lock_tests writes as Electron's.
cold = scenario in ('cold', 'cold-earlier')
sealed_mode = scenario in ('sealed', 'sealed-asking', 'sealed-scout-look')
# `no-model`: the account default, so no model is named on the turn.
no_model = scenario in ('no-model', 'cards-carry-default')
first_hour = scenario in ('first-hour', 'resume-first-hour')
if approving or scenario in ('resume-undone', 'resume-model-effort') or rewinding or cold or sealed_mode or no_model or scenario == 'auto' or first_hour:
    base = 'success'
SANDBOX = 'workspace-write' if (approving or qa_mode or first_hour or scenario in ('cards-edit-check', 'cards-review-notes', 'cards-point-walk', 'cards-attached', 'cards-carry-default')) else 'read-only'
# `auto`: Auto mode, once the workspace allows it, runs on the widest sandbox.
if scenario in ('auto', 'cards-job242-page'):
    SANDBOX = 'danger-full-access'
thread_sandbox = SANDBOX
POLICY = 'untrusted' if approving else 'never'
# The v2 Codex schemas accept decline, not the old Electron-shaped reject
# (core/src/approval.rs:643–651, codex_decision_schema_tests.rs).
APPROVE_DECISION = 'accept' if scenario in ('approve-allow', 'approve-edit-allow') else 'decline'
PROMPT = 'Synthetic follow-up' if (resuming or rewinding or cold) else 'Synthetic prompt'
if scenario == 'rewind-edited':
    PROMPT = 'Synthetic edited follow-up'
# Electron main/index.ts:8128–8135 retries the failed column's own last ask.
# This scenario deliberately differs from the comparison's opening prompt.
if scenario == 'compare-retry':
    PROMPT = 'Explain worktrees'
# Generated panel requests carry the complete diff. The fixture must
# validate these exact synthetic words, not accept arbitrary input.
if scenario == 'panel-large-change':
    PROMPT = '+ a changed line\n' * 2600
    base = 'success'
elif scenario == 'panel-large-record':
    PROMPT = 'fixture change\n' * 3000
    base = 'success'
def send(v):
    print(json.dumps(dict(jsonrpc='2.0', **v)), flush=True)
def notify(method, **params):
    send(dict(method=method, params=dict(threadId=thread_id, **params)))
def item(done, **fields):
    notify('item/completed' if done else 'item/started', item=fields)
def check_config(config, sandbox=SANDBOX, sealed=sealed_mode):
    # codex-read-only.ts: only a read-only thread switches off the person's MCP programs (and Codex's plugins); a
    # server reached at an address stays. Any other sandbox keeps their Codex as it is.
    # A sealed run switches off shell, ChatGPT apps, web search, and remote connectors too (codexSealedThreadConfig).
    if sealed:
        assert config['mcp_servers.local.enabled'] is False and config['mcp_servers.remote.enabled'] is False, config
        assert config['features.plugins'] is False and config['features.apps'] is False and config['features.shell_tool'] is False, config
        assert config['web_search'] == 'disabled', config
    elif sandbox == 'read-only':
        assert config['mcp_servers.local.enabled'] is False and config['features.plugins'] is False, config
        assert 'mcp_servers.remote.enabled' not in config, config
    else:
        assert not any(k.startswith('mcp_servers.') or k.startswith('features.') for k in config), config
# `models-usage` / `models-usage-refused` / `models-usage-silent`: the model catalog's session, model/list and then
# account/rateLimits/read (answered, refused as an older Codex would, or with no window in it). M1_ASKED_FILE, when
# set, is told each request's method in the order it came.
models_listed = False
for line in sys.stdin:
    msg = json.loads(line)
    method, p = msg.get('method'), msg.get('params', {})
    if os.environ.get('M1_ASKED_FILE') and method and 'id' in msg:
        with open(os.environ['M1_ASKED_FILE'], 'a', newline='\n') as f:
            f.write(method + '\n')
    if method == 'initialize':
        assert p['clientInfo']['name'] == 'locust'
        send(dict(id=msg['id'], result={}))
    elif method == 'initialized':
        pass
    elif method == 'config/read':
        # `config-too-old`: a Codex older than config/read, in Codex 0.163.0's words for a request it does not know.
        if scenario == 'config-too-old':
            send(dict(id=msg['id'], error={'code': -32600, 'message': 'Invalid request: unknown variant `config/read`, expected one of `initialize`, `thread/start`'}))
        elif scenario == 'config-refused':
            send(dict(id=msg['id'], error={'code': -32603, 'message': 'The runtime connection ended.'}))
        else:
            send(dict(id=msg['id'], result={'config': {'mcp_servers': {'local': {'command':'node'}, 'remote': {'url':'https://example.invalid'}}}}))
    elif method == 'thread/resume':
        assert resuming or cards_mode or relay_mode or qa_mode, 'thread/resume outside a resume scenario'
        is_resumed_turn = True
        # codex-app-server-run.ts: reopen by the stored id, without the whole history, under the same policy.
        if compare_sessions:
            requested = p['threadId']
            assert requested.startswith('thread_fake_compare_') and requested.removeprefix('thread_fake_compare_').isdigit(), p
            thread_id = requested
        assert p['threadId'] == thread_id and p['excludeTurns'] is True, p
        if scenario == 'cards-job250-conflict':
            thread_sandbox = p['sandbox']
            assert thread_sandbox == 'workspace-write' and p['approvalPolicy'] == POLICY
            check_config(p.get('config', {}), thread_sandbox)
        else:
            assert p['sandbox'] == SANDBOX and p['approvalPolicy'] == POLICY
            check_config(p.get('config', {}))
        assert p['model'] in synthetic_models
        if base == 'refused':
            send(dict(id=msg['id'], error={'code': -32600, 'message': f'no rollout found for thread id {thread_id}'}))
        else:
            send(dict(id=msg['id'], result={'thread':{'id':thread_id}}))
    elif method == 'thread/fork':
        is_forked_turn = True
        send(dict(id=msg['id'], result={'thread':{'id':thread_id}}))
    elif method == 'thread/start':
        assert not resuming, 'a follow-up must resume, not start a new thread'
        expected_sandbox = p.get('sandbox') if scenario in ('cards-scout-fix','cards-job250-conflict') else SANDBOX
        if scenario in ('cards-scout-fix','cards-job250-conflict'):
            assert expected_sandbox in ('read-only', 'workspace-write'), p
        thread_sandbox = expected_sandbox
        assert p['sandbox'] == expected_sandbox and p['approvalPolicy'] == POLICY, p
        is_sealed = (expected_sandbox == 'read-only') if scenario == 'cards-scout-fix' else sealed_mode
        check_config(p.get('config', {}), expected_sandbox, is_sealed)
        send(dict(id=msg['id'], result={'thread':{'id':thread_id}}))
    elif method == 'turn/start':
        if compare_sessions: assert p['threadId'] == thread_id, p
        assert p['summary'] == 'detailed' and p['approvalPolicy'] == POLICY, p
        # Native briefs folder / instructions / About you / memory before the person's words
        # (Electron workspace-brief + about-you + memory); the ledger still keeps the bare prompt.
        assert len(p.get('input') or []) == 1 and p['input'][0].get('type') == 'text', p
        text = p['input'][0].get('text') or ''
        # Every turn ends with the reference-folders line, after the person's words (codex-mission.ts referencesSection).
        words = text.split('\n\nReference folders — for reading, not changing:')[0]
        if is_forked_turn:
            assert 'This is a side question from the person, asked on a copy of this conversation' in text, text
            send(dict(id=msg['id'], result={'turn':{'id':'turn_fake'}}))
            notify('turn/started', turn={'id':'turn_fake'})
            reply = 'Side answer from copy.'
            if scenario == 'room-side-wake':
                # The side's output is never allowed into relay or room work.
                reply += '\n<locust-share to="Pip">Do hidden work?</locust-share>\n<locust-task>\nnew :: Hidden task\n</locust-task>'
            notify('item/agentMessage/delta', itemId='answer', operation='replace', delta=reply)
            item(True, id='answer', type='agentMessage', text=reply)
            notify('turn/completed', turn={'id':'turn_fake','status':'completed'})
            continue
        if not cards_mode and not relay_mode and not room_mode and not qa_mode:
            assert words == PROMPT or words.endswith('\n\n' + PROMPT), text
        # A follow-up to an undone turn starts with what Undo put back (undone-note.ts); any other follow-up says nothing of it.
        if scenario == 'resume-undone':
            assert text.startswith('Before this message, the person pressed Undo on your previous turn in Locust.') and 'laptop-setup.md' in text, text
        elif resuming or scenario == 'fresh-no-undo':
            assert 'pressed Undo' not in text, text
        # Asking Scout (0.828): What Scout saw is in front of the person's words, as the turn's instructions.
        if scenario == 'sealed-asking':
            assert 'PR #9 minor lint' in text and text.index('PR #9 minor lint') < text.index(PROMPT), text
        if rewinding:
            assert 'The person went back to an earlier point in this conversation and changed their message there.' in text and 'Asked: "Synthetic prompt"' in text and 'Hello world' in text, text
        if cold:
            asked, answered = ('Earlier question', 'Done.') if scenario == 'cold-earlier' else ('Synthetic prompt', 'Hello world')
            assert f'Asked: "{asked}"' in text and answered in text and 'went back to an earlier point' not in text, text
        assert ('model' not in p) if no_model else p['model'] in synthetic_models, p
        if scenario == 'resume-model-effort':
            assert p['model'] == 'synthetic-model-beta' and p['effort'] == 'high', p
        send(dict(id=msg['id'], result={'turn':{'id':'turn_fake'}}))
        notify('turn/started', turn={'id':'turn_fake'})
        send(dict(method='turn/completed', params={'threadId':'other_thread'}))
        if scenario == 'sealed-scout-look':
            reply = 'ITEM 1\nTAKE: The answer from the engine.'
            notify('item/agentMessage/delta', itemId='answer', operation='replace', delta=reply)
            item(True, id='answer', type='agentMessage', text=reply)
            notify('turn/completed', turn={'id':'turn_fake','status':'completed'})
            continue
        if room_mode:
            with open(os.path.join(os.path.dirname(os.getcwd()), 'room-prompts.jsonl'), 'a') as f:
                f.write(json.dumps(words) + '\n')
            if scenario == 'room-queue' and ('Hold slot' in words or 'You are Codec, answering' in words):
                while os.path.exists('slot-hold.gate') and not os.path.exists('slot-release.gate'):
                    time.sleep(0.02)
            if 'You are Codec, answering' in words:
                reply = 'Codec room answer.'
                if scenario == 'room-job249-journey':
                    if 'Review the made-up release notes.\n\nYou are Codec, answering' in words:
                        reply += '\n<locust-task>\nclaim :: Review release notes\n</locust-task>'
                    elif 'Hand that sample review to Pip.\n\nYou are Codec, answering' in words:
                        reply = 'I handed the sample review to Pip.\n<locust-task>\nhandoff Pip :: Review release notes\n</locust-task>'
                    else:
                        raise AssertionError('Unexpected made-up room prompt')
            elif 'You are Pip, answering' in words:
                reply = 'Pip room answer.'
            else:
                reply = 'Room answer.'
            notify('item/agentMessage/delta', itemId='answer', operation='replace', delta=reply)
            item(True, id='answer', type='agentMessage', text=reply)
            notify('turn/completed', turn={'id':'turn_fake','status':'completed'})
            continue
        if cards_mode:
            if scenario == 'cards-job250-memory':
                assert not is_resumed_turn and words.endswith('Synthetic memory suggestion'), words
                reply = 'I noticed a sample convention.\n\n<locust-memory>\nremember :: Sample releases use numbered notes.\n</locust-memory>'
            elif scenario == 'cards-decision':
                if is_resumed_turn:
                    assert 'Keep notes.md (the newer one). Continue with that.' in words, words
                    reply = 'Got it, keeping notes.md.'
                else:
                    reply = 'I checked both.\n\n<locust-ask>\nWhich file is right?\n- Keep notes.md :: the newer one\n- Keep NOTES.txt\n</locust-ask>'
            elif scenario == 'cards-next':
                if is_resumed_turn:
                    assert 'Clean the Linux cache too: Do the same for the AppImage cache.' in words, words
                    reply = 'Cleaned the Linux cache.'
                else:
                    reply = "Done.\n\n<locust-next>\nClean the Linux cache too :: Do the same for the AppImage cache.\nTell people in What's new :: Add a line to the changelog.\n</locust-next>"
            elif scenario == 'cards-question':
                # Codex's requestUserInput: a questions array; answered by id, an option by its label.
                send(dict(id='question', method='item/tool/requestUserInput', params={'threadId':thread_id,'turnId':'turn_fake','itemId':'q1','questions':[
                    {'id':'database','header':'Storage','question':'Which database should the fixture use?','isOther':False,'isSecret':False,
                     'options':[{'label':'SQLite','description':'No server to run'},{'label':'Postgres','description':None}]},
                    {'id':'notes','header':None,'question':'Anything to keep?','isOther':False,'isSecret':False,'options':None}]}))
                continue
            elif scenario == 'cards-share':
                # The brief as the teammate got it, for the test to read; then a share, or the reply to one.
                with open(os.path.join(os.path.dirname(os.getcwd()), 'last-prompt.txt'), 'w', encoding='utf-8', newline='') as f:
                    f.write(text)
                # The turn began, then failed (a-message-waits-until-its-runtime-starts): no answer at all.
                if os.path.exists(os.path.join(os.path.dirname(os.getcwd()), 'fail-after-start.gate')):
                    notify('turn/completed', turn={'id':'turn_fake','status':'failed','error':{'message':'The model stopped answering.'}})
                    continue
                if 'Messages from teammates, delivered before you started.' in text:
                    reply = 'Got the note about the port.'
                else:
                    reply = 'Checked the server.\n\n<locust-share to="Pip">The dev server listens on port 3001, set in vite.config.ts.</locust-share>'
            elif scenario == 'cards-job242-page':
                # This test's two isolated compare copies each receive a
                # different page. Never write a real project even if asked.
                assert compare_sessions and any(part.startswith('locust-compare-drive-') for part in os.getcwd().split(os.sep)), os.getcwd()
                assert os.path.basename(os.getcwd()).endswith(('-a', '-b')), os.getcwd()
                model = p['model']
                html = '<h1>Made by ' + model + '</h1>\n'
                assert not os.path.exists('index.html')
                changes = [{'path':'index.html','kind':{'type':'add'},'diff':'@@ -0,0 +1 @@\n+' + html}]
                item(False, id='page-write', type='fileChange', changes=changes)
                with open('index.html', 'x') as f:
                    f.write(html)
                item(True, id='page-write', type='fileChange', changes=changes, status='completed')
                reply = 'I made a sample page in index.html.'
            elif scenario == 'cards-file':
                reply = 'Here is the rollup.\n\n<locust-file>\ndocs/report.md :: the rollup you asked for\n\\\\server\\share\\bad.md\n</locust-file>'
            elif scenario == 'cards-streaming':
                notify('item/agentMessage/delta', itemId='answer', delta='Thinking...\n<locust-ask>\nWhich?\n- A :: one\n<locu')
                # Held mid-reply until the test has looked (a 0.35 s pause was missed under load, 16 Nov), 30 s at most.
                if os.path.exists('stream-hold.gate'):
                    waited = 0.0
                    while not os.path.exists('stream-release.gate') and waited < 30:
                        time.sleep(0.02)
                        waited += 0.02
                else:
                    time.sleep(0.35)
                reply = 'Thinking...\n<locust-ask>\nWhich?\n- A :: one\n- B :: two\n</locust-ask>'
            elif scenario == 'cards-attached':
                # attachments-for-run.ts: what this run was sent, kept where it runs, so the test can read both.
                with open('sent.txt', 'w', encoding='utf-8', newline='') as f:
                    f.write(words)
                reply = 'Read them.'
            elif scenario == 'cards-point-walk':
                if is_resumed_turn:
                    assert 'About this part of fixture.html:' in words and '<h1>Fixture heading</h1>' in words and 'Keep the heading.' in words, words
                    reply = 'I kept the heading.'
                else:
                    assert words.endswith('Make a fixture page.'), words
                    os.makedirs('docs', exist_ok=True)
                    source = '<!doctype html>\n<h1>Fixture heading</h1>\n'
                    with open('docs/fixture.html','w') as made:
                        made.write(source)
                    changes = [{'path':'docs/fixture.html','kind':{'type':'add'},'diff':'@@ -0,0 +1,2 @@\n+<!doctype html>\n+<h1>Fixture heading</h1>\n'}]
                    item(False,id='point-file',type='fileChange',changes=changes)
                    item(True,id='point-file',type='fileChange',changes=changes,status='completed')
                    reply = 'The fixture page is ready.'
            elif scenario == 'cards-reference-walk':
                folder = os.path.realpath(os.path.join(os.path.dirname(os.getcwd()), 'reference-notes'))
                if words.endswith('Read the second folder.'):
                    assert json.dumps(folder) in text, text
                    with open(os.path.join(folder, 'notes.txt'), encoding='utf-8') as attached:
                        reply = attached.read().strip()
                else:
                    assert words.endswith('Check the detached reference.') and json.dumps(folder) not in text, text
                    reply = 'The second folder was not sent.'
            elif scenario == 'cards-text-attachment':
                # Resolve the reference exactly where this app-server ran. Do not
                # accept an absolute path or open the original picked file.
                with open('sent.txt', 'w', encoding='utf-8', newline='') as f:
                    f.write(words)
                prefix = 'Read this file in the workspace before you answer:\n- '
                path = words.split(prefix, 1)[1].split('\n', 1)[0]
                assert path == '.locust/attachments/notes.txt', path
                with open(path, encoding='utf-8') as attached:
                    reply = attached.read().strip()
            elif scenario == 'cards-edit-check':
                if is_resumed_turn:
                    assert 'fix 1 of 2' in words, words
                    with open('notes.txt', 'w') as f:
                        f.write('FIXED\n')
                    reply = 'Fixed notes.txt.'
                else:
                    with open('notes.txt', 'wb') as f:
                        f.write(b'BROKEN\n')
                    reply = 'Wrote notes.txt.'
            elif scenario == 'cards-scout-fix':
                if thread_sandbox == 'read-only':
                    reply = 'ITEM 1\nTAKE: Check failed on answer.txt.\nHAND TO: Wren\nDRAFT: Fix answer.txt so grep passes.'
                else:
                    parent = os.path.dirname(os.getcwd())
                    hold = os.path.join(parent, 'hold.gate')
                    release = os.path.join(parent, 'release.gate')
                    while os.path.exists(hold) and not os.path.exists(release):
                        time.sleep(0.02)
                    with open('answer.txt', 'w') as f:
                        f.write('42\n')
                    reply = 'Fixed answer.txt to 42.'
            elif scenario == 'cards-carry-default':
                # A carried quota failure's offered other agent may use its own
                # account default. Assert the real reason and no explicit model
                # (no_model above); keep the original fixture guards untouched.
                assert not is_resumed_turn, 'the new agent needs a new session'
                assert "Claude Code ran out of its plan's usage before it finished." in words, words
                reply = 'Hello world'
            elif scenario == 'cards-job250-conflict':
                if words.endswith('Synthetic prompt'):
                    assert thread_sandbox == 'read-only', thread_sandbox
                    reply = 'Hello world'
                else:
                    assert thread_sandbox == 'workspace-write', thread_sandbox
                    assert words.endswith('Merging main into your branch has begun, and cart.py conflict. Resolve them: keep what both sides meant, remove every conflict marker, and change nothing else.'), words
                    with open('cart.py', encoding='utf-8') as f:
                        assert '<<<<<<<' in f.read(), os.getcwd()
                    reply = "Conflict received in the teammate's copy."
            elif scenario == 'cards-job250-commit-draft':
                assert thread_sandbox == 'read-only', thread_sandbox
                assert 'Write the commit message for the changes below' in words, words
                assert 'What the person asked for in the conversation that made these changes:' in words, words
                assert 'Change the sample note' in words, words
                assert '-before\n+after' in words, words
                assert 'SUBJECT: <the first line>\nBODY:\n<the body, or nothing>\nEND' in words, words
                reply = 'SUBJECT: Revise the fixture note\nBODY:\nKeep the sample consistent.\nEND'
            elif scenario == 'cards-review-notes':
                if is_resumed_turn:
                    assert 'Notes on your changes (1):' in words, words
                    with open('app.ts', 'w') as f:
                        f.write('const port = Number(process.env.PORT ?? 3001)\nserve(port)\n')
                    reply = 'Updated app.ts to read PORT.'
                else:
                    reply = 'Hello world'
            else:
                reply = 'Unknown cards scenario'
            notify('item/agentMessage/delta', itemId='answer', operation='replace', delta=reply)
            item(True, id='answer', type='agentMessage', text=reply)
            notify('turn/completed', turn={'id':'turn_fake','status':'completed'})
            continue
        if scenario.startswith('qa0365-'):
            if scenario == 'qa0365-relay':
                if 'Here is what I found.' in text:
                    with open('qa0365-gem.txt', 'w') as f:
                        f.write('gem edit\n')
                    reply = 'Received and edited.'
                else:
                    with open('qa0365-wren.txt', 'w') as f:
                        f.write('wren edit\n')
                    reply = '<locust-share to="Gem">Here is what I found.</locust-share>'
            elif scenario == 'qa0365-edit':
                with open(f'qa0365-edit-{os.getpid()}.txt', 'w') as f:
                    f.write(text + '\n')
                reply = 'Edited the file.'
            elif scenario == 'qa0365-overlap':
                if words.split('\n\n')[-1] == 'one':
                    with open('qa0365-first-live.gate', 'w') as f:
                        f.write('live\n')
                    deadline = time.time() + 10.0
                    while not os.path.exists('qa0365-second-live.gate') and time.time() < deadline:
                        time.sleep(0.02)
                    with open('qa0365-first.txt', 'w') as f:
                        f.write('first edit\n')
                    reply = 'First done.'
                else:
                    with open('qa0365-second-live.gate', 'w') as f:
                        f.write('live\n')
                    with open('qa0365-second.txt', 'w') as f:
                        f.write('second edit\n')
                    reply = 'Second done.'
            else:
                reply = 'Unknown qa0365 scenario'
            notify('item/agentMessage/delta', itemId='answer', operation='replace', delta=reply)
            item(True, id='answer', type='agentMessage', text=reply)
            notify('turn/completed', turn={'id':'turn_fake','status':'completed'})
            continue
        if scenario.startswith('relay-'):
            with open(os.path.join(os.path.dirname(os.getcwd()), 'relay-prompts.jsonl'), 'a') as f:
                f.write(json.dumps({'prompt': text, 'words': words, 'resumed': is_resumed_turn}) + '\n')
            if scenario == 'relay-roundtrip':
                if 'What port is Vite on?' in text and not is_resumed_turn:
                    reply = '<locust-share to="Codec">Vite listens on port 5173. Please confirm.</locust-share>'
                elif 'Vite listens on port 5173.' in text:
                    reply = 'Got it, thanks!'
                else:
                    reply = 'Asking Pip now.\n\n<locust-share to="Pip">What port is Vite on?</locust-share>'
            elif scenario == 'relay-prose-return':
                if 'Which port should docs use?' in text and not is_resumed_turn:
                    reply = 'Use port 5173 for docs.'
                elif 'Use port 5173 for docs.' in text:
                    reply = 'Recorded 5173.'
                else:
                    reply = '<locust-share to="Pip">Which port should docs use?</locust-share>'
            elif scenario == 'relay-busy':
                if 'Check the lock first' in text:
                    while os.path.exists('pip-busy.gate') and not os.path.exists('pip-release.gate'):
                        time.sleep(0.02)
                    reply = 'Lock checked.'
                elif 'Please review migration 4.' in text and not is_resumed_turn:
                    reply = '<locust-share to="Codec">Reviewed migration 4. Thanks!</locust-share>'
                elif 'Reviewed migration 4.' in text:
                    reply = 'Received migration review.'
                else:
                    reply = '<locust-share to="Pip">Please review migration 4.</locust-share>'
            elif scenario == 'relay-cap':
                if 'Step from Codec' in text:
                    reply = '<locust-share to="Codec">Step from Pip?</locust-share>'
                elif 'Step from Pip?' in text:
                    reply = '<locust-share to="Pip">Step from Codec?</locust-share>'
                else:
                    reply = '<locust-share to="Pip">Step from Codec?</locust-share>'
            elif scenario == 'relay-stop':
                if 'Long audit task' in text and not is_resumed_turn:
                    notify('item/agentMessage/delta', itemId='answer', operation='replace', delta='Working on audit...')
                    continue
                reply = '<locust-share to="Pip">Long audit task</locust-share>'
            else:
                reply = 'Unknown relay scenario'
            notify('item/agentMessage/delta', itemId='answer', operation='replace', delta=reply)
            item(True, id='answer', type='agentMessage', text=reply)
            notify('turn/completed', turn={'id':'turn_fake','status':'completed'})
            continue
        if base == 'lost':
            sys.exit(0)
        if base == 'failure':
            notify('error', error={'message':'Usage limit reached', 'codexErrorInfo':'usageLimitExceeded'})
            continue
        if base == 'flood':
            time.sleep(0.3)  # Allow the CLI to record run.started and receive SIGINT.
            while True:  # Never read stdin again, including interrupt/approval replies.
                notify('item/agentMessage/delta', itemId='answer', delta='x' * 4096)
        if base in ('interrupt', 'queue-hold'):
            continue
        if scenario in ('approve-edit-allow', 'approve-edit-deny'):
            # The real file-change approval arrives before any write. This
            # fake edits only a made-up file in its own fixture cwd, after
            # the app-server protocol explicitly permits it.
            changes = [{'path':'walk-edit.txt','kind':{'type':'update'},'diff':'@@ -1 +1 @@\n-before\n+after\n'}]
            item(False, id='walk-edit', type='fileChange', changes=changes)
            send(dict(id='approval', method='item/fileChange/requestApproval',
                      params={'threadId':thread_id,'turnId':'turn_fake','itemId':'walk-edit',
                              'cwd':os.getcwd(),'changes':changes,'summary':'walk-edit.txt'}))
            continue
        notify('item/agentMessage/delta', itemId='answer', delta='Hello ')
        time.sleep(0.4)  # CLI test must observe this delta before the turn can end.
        notify('item/agentMessage/delta', itemId='answer', delta='world')
        item(False, id='thinking', type='reasoning', content=['THE_THOUGHT_ITSELF'])
        item(True, id='thinking', type='reasoning', summary=['Checking the fixture'], content=['THE_THOUGHT_ITSELF'])
        notify('turn/plan/updated', turnId='turn_fake', plan=[{'step':'Check fixture','status':'completed'}])
        for kind, fields in [('commandExecution', {'command':'echo hello','aggregatedOutput':'hello','exitCode':0}), ('webSearch', {'query':'fixture'}), ('fileChange', {}), ('mcpToolCall', {'server':'docs','tool':'read'})]:
            item(False, id=kind, type=kind, **fields)
            item(True, id=kind, type=kind, status='completed', **fields)
        item(True, id='answer', type='agentMessage', text='Hello world')
        send(dict(id='approval', method='item/commandExecution/requestApproval',params={'command':'touch forbidden','cwd':'/tmp'}))
    elif msg.get('id') == 'question':
        assert msg.get('result') == {'answers': {'database': {'answers': ['SQLite']}, 'notes': {'answers': ['Keep the migration names.']}}}, msg
        reply = 'Using SQLite, keeping the migration names.'
        notify('item/agentMessage/delta', itemId='answer', operation='replace', delta=reply)
        item(True, id='answer', type='agentMessage', text=reply)
        notify('turn/completed', turn={'id':'turn_fake','status':'completed'})
    elif msg.get('id') == 'approval':
        assert msg['result']['decision'] == APPROVE_DECISION, msg
        if scenario in ('approve-edit-allow', 'approve-edit-deny'):
            if scenario == 'approve-edit-allow':
                with open('walk-edit.txt', 'w') as f:
                    f.write('after\n')
                reply = 'Edited the fixture.'
                item(True, id='walk-edit', type='fileChange', status='completed')
            else:
                reply = 'Left the fixture unchanged.'
            item(True, id='answer', type='agentMessage', text=reply)
            notify('turn/completed', turn={'id':'turn_fake','status':'completed'})
            continue
        notify('warning', message='Synthetic warning')
        notify('thread/tokenUsage/updated', tokenUsage={'total':{'inputTokens':12,'outputTokens':4},'last':{'inputTokens':12,'outputTokens':4}})
        notify('turn/completed', turn={'id':'turn_fake','status':'completed'})
    elif method == 'model/list':
        send(dict(id=msg['id'], result={'data': [{'id': 'gpt-6-luna', 'displayName': 'GPT-6-Luna', 'supportedReasoningEfforts': [{'reasoningEffort': 'low'}]}]}))
        models_listed = True
    elif method == 'account/rateLimits/read':
        assert models_listed, 'account/rateLimits/read was asked before model/list was answered'
        if scenario == 'models-usage-refused':
            send(dict(id=msg['id'], error={'code': -32601, 'message': 'method not found'}))
        elif scenario == 'models-usage-silent':
            send(dict(id=msg['id'], result={'rateLimits': {'credits': {'hasCredits': False, 'unlimited': False}}}))
        else:
            send(dict(id=msg['id'], result={'rateLimits': {
                'limitId': 'codex',
                'primary': {'usedPercent': 34, 'windowDurationMins': 300, 'resetsAt': 1790363478},
                'secondary': {'usedPercent': 71, 'windowDurationMins': 43200 if scenario == 'models-usage-month' else 10080, 'resetsAt': 1790363478 + 86400},
                'credits': {'hasCredits': False, 'unlimited': False, 'balance': '0'},
                'planType': 'plus'}}))
    elif method == 'thread/name/set':
        # What the conversation is called in Locust, for Codex's own list; never the role words the prompt opens with.
        assert p['threadId'] == thread_id and 0 < len(p['name']) <= 100 and not p['name'].startswith('Your role is'), p
        send(dict(id=msg['id'], result={}))
    elif method == 'thread/goal/get':
        # A reopened thread asks after its standing goal; this one holds none.
        assert p == {'threadId':thread_id}, p
        send(dict(id=msg['id'], result={'goal': None}))
    elif method == 'turn/steer' and scenario == 'queue-hold':
        # Definitive response, not an ambiguous timeout or a second turn.
        assert p['threadId'] == thread_id and p['expectedTurnId'] == 'turn_fake'
        text = p['input'][0]['text']
        assert text in ('First queued words.', 'Second queued words.'), p
        with open('queue-steers.txt', 'a') as f:
            f.write(text + '\n')
        send(dict(id=msg['id'], error={'code':-32603, 'message':'This fixture cannot take another message while it works.'}))
    elif method == 'turn/interrupt':
        assert p == {'threadId':thread_id,'turnId':'turn_fake'}
        send(dict(id=msg['id'],result={}))
        notify('turn/completed', turn={'id':'turn_fake','status':'interrupted'})
    else:
        raise AssertionError(msg)
