// Local DOM/transport stand-ins: the actual page script creates the controls.
// No browser storage, credentials, sockets, or network are involved.
const assert = require('node:assert/strict');
function phoneFixture(source) {
  let document;
  class Node {
    constructor(tag) {
      this.tagName = tag.toUpperCase();
      this.children = [];
      this.attrs = {};
      this.handlers = {};
      this.parent = null;
      this.value = '';
      this.style = {};
      this.disabled = false;
      this.selectionStart = this.selectionEnd = 0;
      this.selectionDirection = 'none';
    }
    setAttribute(name, value) { this.attrs[name] = String(value); }
    removeAttribute(name) { delete this.attrs[name]; }
    addEventListener(name, body) { this.handlers[name] = body; }
    fire(name) { this.handlers[name]?.({ preventDefault() {} }); }
    appendChild(node) { assert(!node.parent); node.parent = this; this.children.push(node); }
    append(...nodes) { nodes.forEach(node => this.appendChild(typeof node === "string" ? document.createTextNode(node) : node)); }
    contains(node) { return this === node || this.children.some(child => child.contains(node)); }
    removeChild(node) {
      const index = this.children.indexOf(node);
      assert(index >= 0);
      if (node.contains(document.activeElement)) document.activeElement = document.body;
      this.children.splice(index, 1);
      node.parent = null;
      return node;
    }
    replaceChild(next, old) {
      const index = this.children.indexOf(old);
      this.removeChild(old);
      assert(!next.parent);
      next.parent = this;
      this.children.splice(index, 0, next);
      return old;
    }
    replaceChildren(...nodes) {
      this.children.slice().forEach(node => this.removeChild(node));
      this.append(...nodes);
    }
    remove() { if (this.parent) this.parent.removeChild(this); }
    querySelectorAll(selector) {
      const matches = node => selector.startsWith('.') ? node.attrs.class?.split(' ').includes(selector.slice(1))
        : node.tagName.toLowerCase() === selector;
      return this.children.flatMap(child => (matches(child) ? [child] : []).concat(child.querySelectorAll(selector)));
    }
    querySelector(selector) { return this.querySelectorAll(selector)[0] || null; }
    focus() { document.activeElement = this; }
    setSelectionRange(start, end, direction) { this.selectionStart = start; this.selectionEnd = end; this.selectionDirection = direction || 'none'; }
    get scrollHeight() { return 20 * this.value.split('\n').length; }
  }
  const root = new Node('div');
  document = {
    body: new Node('body'), activeElement: null, visibilityState: 'visible',
    getElementById: () => root,
    createElement: tag => new Node(tag),
    createTextNode: words => Object.assign(new Node('#text'), { textContent: words }),
    querySelector: selector => document.body.querySelector(selector),
    addEventListener() {}
  };
  document.body.append(root);
  document.activeElement = document.body;
  const window = { innerHeight: 800, scrollY: 0, scrollTo() {} };
  const conversations = ['a', 'b'].map(id => ({ missionId: id, title: id, agent: 'Made-up teammate', phase: 'completed' }));
  const turns = Object.fromEntries(conversations.map(c => [c.missionId, [{ ...c, asked: 'Local question', answer: 'Local answer' }]]));
  const reads = [];
  const heldTurns = [], heldStates = [];
  let timerId = 0;
  const timers = new Map();
  let answerSend = null, refuseSend = null, changed;
  const transport = {
    paired: () => true, problem: () => '',
    off: false, offline() { return this.off; },
    turnFailure: null, stateFailure: null,
    holdTurns: false, holdStates: false,
    heldNotes: [], removed: [], removalFails: false, waitingCards: [], decideReply: { ok: true },
    notes() { return this.heldNotes.slice(); },
    takeBack(entry) {
      this.removed.push(entry.note);
      if (this.removalFails) return Promise.reject(new Error('Local removal receipt unavailable'));
      this.heldNotes = this.heldNotes.filter(one => one.note !== entry.note);
      return Promise.resolve('taken');
    },
    start(onChange) { changed = onChange; },
    api(path, body) {
      reads.push({ path, body });
      if (path === '/api/state') {
        if (this.stateFailure) return Promise.reject(new Error(this.stateFailure));
        const result = { conversations: conversations.slice(), waiting: this.waitingCards.slice(), scout: [] };
        if (this.holdStates) return new Promise((resolve,reject) => heldStates.push({ok:()=>resolve(result),fail:()=>reject(new Error('Local older read unavailable'))}));
        return Promise.resolve(result);
      }
      if (path.startsWith('/api/turns?id=')) {
        if (this.turnFailure) return Promise.reject(new Error(this.turnFailure));
        if (this.off) return Promise.reject(new Error('Local read unavailable'));
        const result = { turns: turns[decodeURIComponent(path.split('=')[1])].slice() };
        if (this.holdTurns) return new Promise(resolve => heldTurns.push(() => resolve(result)));
        return Promise.resolve(result);
      }
      if (path === '/api/decide') return Promise.resolve(this.decideReply);
      if (path === '/api/send') return new Promise((resolve,reject) => { assert.equal(answerSend, null); answerSend = resolve; refuseSend = reject; });
      throw Error('Unexpected local fixture request');
    }
  };
  const page = new Function('document', 'window', 'navigator', 'transport', 'setTimeout', 'clearTimeout',
    source + '\nreturn { refresh, render, answerOf };')(document, window, {}, transport,
      (fn, delay) => { const id = ++timerId; timers.set(id, delay); return id; }, id => timers.delete(id));
  const flush = () => new Promise(resolve => setImmediate(resolve));
  const box = () => root.querySelector('textarea');
  const send = () => root.querySelector('form').querySelector('button');
  const submit = () => root.querySelector('form').fire('submit');
  const input = words => { const field = box(); field.value = words; field.fire('input'); return field; };
  const open = async id => {
    const button = root.querySelectorAll('.convo').find(node => node.children[0].textContent === id);
    assert(button, 'the conversation list offers that real button');
    button.fire('click');
    await flush();
  };
  const back = async () => { root.querySelector('.back').fire('click'); await flush(); };
  return { document, root, transport, page, turns, conversations, reads, box, send, submit, input, open, back, flush,
    reset: () => changed(true), heldTurns, heldStates,
    refreshTimers: () => [...timers.values()].filter(delay => delay === 3000).length,
    resolveSend: answer => { assert(answerSend); const resolve = answerSend; answerSend = refuseSend = null; resolve(answer); },
    rejectSend: error => { assert(refuseSend); const reject = refuseSend; answerSend = refuseSend = null; reject(error); } };
}

async function typingSurvivesRefresh(source) {
  const f = phoneFixture(source);
  f.page.refresh(); await f.flush();
  await f.open('a');
  const original = f.input('Line one\nLine two\nLine three');
  original.focus();
  original.setSelectionRange(3, 7, 'backward');
  const height = original.style.height;
  f.turns.a[0] = { ...f.turns.a[0], answer: 'A later local answer' };
  f.page.refresh(); await f.flush();
  assert.equal(f.box() === original, true, 'periodic update left the same textarea mounted');
  assert.equal(f.document.activeElement === original, true, 'no focus/composition interruption');
  assert.deepEqual([original.selectionStart, original.selectionEnd, original.selectionDirection], [3, 7, 'backward']);
  assert.equal(original.style.height, height);
  assert.equal(original.value, 'Line one\nLine two\nLine three');
  // The live button must still reflect a new read, rather than becoming stale.
  f.turns.a[0] = { ...f.turns.a[0], phase: 'running' };
  f.page.refresh(); await f.flush();
  assert.equal(f.send().disabled, true);
  f.turns.a[0] = { ...f.turns.a[0], phase: 'completed' };
  f.page.refresh(); await f.flush();
  assert.equal(f.send().disabled, false);
}

async function draftsFollowTheirConversations(source) {
  const f = phoneFixture(source);
  f.page.refresh(); await f.flush();
  await f.open('a');
  f.input('First conversation draft\nsecond line');
  await f.back();
  await f.open('b');
  assert.equal(f.box().value, '', 'a different conversation starts with its own words');
  f.input('Second conversation draft');
  await f.back();
  await f.open('a');
  assert.equal(f.box().value, 'First conversation draft\nsecond line', 'Back did not discard the first draft');
  // A real turns receipt moves this conversation on to its next turn.
  f.turns.a.push({ ...f.turns.a[0], missionId: 'a-next' });
  f.turns['a-next'] = f.turns.a;
  f.conversations[0].missionId = 'a-next';
  f.page.refresh(); await f.flush();
  assert.equal(f.box().value, 'First conversation draft\nsecond line');
  await f.back();
  f.transport.off = true;
  await f.open('a');
  assert.equal(f.box().value, 'First conversation draft\nsecond line', 'the observed new tip keeps its draft without a fresh turns answer');
  f.transport.off = false;
  await f.back(); await f.open('b');
  assert.equal(f.box().value, 'Second conversation draft');
  // The newest id may also have changed while the phone was elsewhere.
  // Its actual returned chain, not the title, joins the existing draft.
  f.turns.a.push({ ...f.turns.a[0], missionId: 'a-third' });
  f.turns['a-third'] = f.turns.a;
  f.conversations[0].missionId = 'a-third';
  await f.back(); await f.open('a');
  assert.equal(f.box().value, 'First conversation draft\nsecond line', 'a newly opened tip finds a known draft through its exact returned chain');
}

async function sendReceiptOwnsItsDraft(source) {
  const f = phoneFixture(source);
  f.page.refresh(); await f.flush();
  await f.open('a'); f.input('One local message');
  f.submit();
  assert.equal(f.reads.filter(read => read.path === '/api/send').length, 1);
  await f.back(); await f.open('b');
  f.input('A new local draft');
  await f.back(); await f.open('a');
  assert.equal(f.box().value, 'One local message', 'until the receipt, the original words are held');
  assert.equal(f.send().disabled, true, 'reopening does not make a second pending submission possible');
  f.submit();
  assert.equal(f.reads.filter(read => read.path === '/api/send').length, 1, 'the form itself refuses while that receipt is pending');
  f.input('A newer edit of the first draft');
  await f.back(); await f.open('b');
  f.resolveSend({ ok: true }); await f.flush();
  assert.equal(f.box().value, 'A new local draft', 'a receipt cannot clear the other draft');
  await f.back(); await f.open('a');
  assert.equal(f.box().value, 'A newer edit of the first draft', 'a receipt cannot clear newer edits');
  assert.equal(f.send().disabled, false);
  assert.equal(f.reads.filter(read => read.path === '/api/send').length, 1);
  // A genuine success with no edits must clear the original box only,
  // even while another conversation is the one on screen.
  f.input('A separate local message'); f.submit();
  await f.back(); await f.open('b');
  f.input('Keep these other words');
  f.resolveSend({ ok: true }); await f.flush();
  assert.equal(f.box().value, 'Keep these other words');
  await f.back(); await f.open('a');
  assert.equal(f.box().value, '', 'the actual receipt clears its unchanged original draft');
  assert.equal(f.reads.filter(read => read.path === '/api/send').length, 2);
}

async function newPairingCannotInheritDrafts(source) {
  const f = phoneFixture(source);
  f.page.refresh(); await f.flush();
  await f.open('a'); f.input('Old pairing draft');
  f.submit();
  f.reset(); await f.flush();
  await f.open('a');
  assert.equal(f.box().value, '', 'even the same id belongs to a different pairing');
  f.input('New pairing draft');
  f.resolveSend({ ok: true }); await f.flush();
  assert.equal(f.box().value, 'New pairing draft');
}

async function confirmedHeldNoteDoesNotOfferAnotherSend(source) {
  const f = phoneFixture(source);
  f.transport.heldNotes.push({ note: 'note-fixture', missionId: 'a', title: 'a', text: 'One local note', t: Date.now(), held: 'old' });
  f.transport.removalFails = true;
  f.page.refresh(); await f.flush();
  const sendNow = () => f.root.querySelectorAll('button').find(button => button.textContent === 'Send now');
  const original = sendNow();
  assert(original && !original.disabled, 'the ordinary held note can be sent');
  original.fire('click');
  f.resolveSend({ ok: true }); await f.flush();
  // The acknowledged send is complete; only removal may still need attention.
  // Do not press a second send, even against the local fake.
  f.page.refresh(); await f.flush();
  const offered = sendNow();
  assert(!offered || offered.disabled, 'an acknowledged send is never available again after its cleanup receipt is lost');
  assert.deepEqual(f.transport.removed, ['note-fixture']);
  const remove = f.root.querySelectorAll('button').find(button => button.textContent === 'Remove sent note');
  assert(remove && !remove.disabled, 'the exact removal may be retried without sending');
  f.transport.removalFails = false;
  remove.fire('click'); await f.flush();
  assert.deepEqual(f.transport.removed, ['note-fixture', 'note-fixture']);
  assert.equal(f.reads.filter(read => read.path === '/api/send').length, 1);
}

async function uncertainHeldNoteStaysHeldHere(source) {
  const f = phoneFixture(source);
  f.transport.heldNotes.push({ note: 'note-fixture', missionId: 'a', title: 'a', text: 'One local note', t: Date.now(), held: 'old' });
  f.page.refresh(); await f.flush();
  const now = () => f.root.querySelectorAll('button').find(button => button.textContent === 'Send now');
  now().fire('click');
  f.page.refresh(); await f.flush();
  assert(!now() || now().disabled, 'a pending receipt is not a second Send now');
  f.rejectSend(new Error('Local answer unavailable')); await f.flush();
  f.page.refresh(); await f.flush();
  assert(!now() || now().disabled, 'uncertain receipt is still held on this page');
  assert.deepEqual(f.transport.removed, []);
  assert.equal(f.reads.filter(read => read.path === '/api/send').length, 1);
}

async function oldHeldNoteReceiptCannotRemoveNewPairing(source) {
  const f = phoneFixture(source);
  const one = { note: 'note-fixture', missionId: 'a', title: 'a', text: 'Old local note', t: Date.now(), held: 'old' };
  f.transport.heldNotes.push(one);
  f.page.refresh(); await f.flush();
  const now = () => f.root.querySelectorAll('button').find(button => button.textContent === 'Send now');
  now().fire('click');
  // A different pairing can use the same opaque local fixture note id.
  f.transport.heldNotes = [{ ...one, text: 'New local note' }];
  f.reset(); await f.flush();
  assert(now() && !now().disabled, 'the new pairing has no prior note receipt');
  f.resolveSend({ ok: true }); await f.flush();
  assert.deepEqual(f.transport.removed, [], 'the old acknowledgement cannot remove the new pairing note');
  assert(now() && !now().disabled);
}

async function definiteHeldNoteRefusalCanBeOfferedAgain(source) {
  const f = phoneFixture(source);
  f.transport.heldNotes.push({ note: 'note-fixture', missionId: 'a', title: 'a', text: 'One local note', t: Date.now(), held: 'old' });
  f.page.refresh(); await f.flush();
  const now = () => f.root.querySelectorAll('button').find(button => button.textContent === 'Send now');
  now().fire('click');
  f.resolveSend({ ok: false, message: 'Local definite refusal' }); await f.flush();
  f.page.refresh(); await f.flush();
  assert(now() && !now().disabled, 'a definite refusal was not an admitted send');
  assert.deepEqual(f.transport.removed, []);
  assert.equal(f.reads.filter(read => read.path === '/api/send').length, 1);
}

async function staleComposerDoesNotSubmitOrEditAnotherVisit(source) {
  const f = phoneFixture(source);
  f.page.refresh(); await f.flush();
  await f.open('a');
  const oldField = f.input('Original draft');
  const oldForm = f.root.querySelector('form');
  await f.back(); await f.open('b');
  f.input('Other current draft');
  // Local detached callbacks stand in for a late UI event. Admit nothing.
  oldForm.fire('submit');
  assert.equal(f.reads.filter(read => read.path === '/api/send').length, 0, 'a left form owns no current send');
  await f.back(); await f.open('a');
  oldField.value = 'Late old field input'; oldField.fire('input');
  assert.equal(f.box().value, 'Original draft');
  f.page.render();
  await f.back(); await f.open('a');
  assert.equal(f.box().value, 'Original draft', 'a replaced field cannot mutate the re-opened draft object');
  const priorPairingForm = f.root.querySelector('form');
  f.reset(); await f.flush(); await f.open('a');
  f.input('New pairing current draft');
  priorPairingForm.fire('submit');
  assert.equal(f.reads.filter(read => read.path === '/api/send').length, 0, 'a prior pairing form owns no current send');
  f.submit();
  assert.deepEqual(f.reads.filter(read => read.path === '/api/send').map(read=>read.body),
    [{ missionId: 'a', text: 'New pairing current draft' }]);
  f.resolveSend({ ok: true }); await f.flush();
  assert.equal(f.box().value, '');
}

async function staleHeldNoteCardCannotActAfterItsVisitOrPairing(source) {
  const f = phoneFixture(source);
  const entry = {note:'note-fixture',missionId:'a',title:'a',text:'Local first note',t:Date.now(),held:'old'};
  f.transport.heldNotes.push(entry);
  f.page.refresh(); await f.flush();
  const button = words => f.root.querySelectorAll('button').find(b => b.textContent === words);
  const oldSend = button('Send now'), oldDiscard = button('Discard');
  await f.open('a');
  oldSend.fire('click');
  oldDiscard.fire('click');
  assert.equal(f.reads.filter(read => read.path === '/api/send').length, 0, 'the departed card may not submit');
  assert.deepEqual(f.transport.removed, [], 'the departed card may not discard');
  const priorSend = button('Send now'), priorDiscard = button('Discard');
  f.transport.heldNotes = [{...entry,text:'Local second note'}];
  f.reset(); await f.flush();
  priorSend.fire('click'); priorDiscard.fire('click');
  assert.equal(f.reads.filter(read => read.path === '/api/send').length, 0, 'the prior pairing card may not submit');
  assert.deepEqual(f.transport.removed, []);
  f.transport.removalFails = true;
  button('Send now').fire('click');
  assert.deepEqual(f.reads.filter(read => read.path === '/api/send').map(read => read.body),
    [{missionId:'a',text:'Local second note'}]);
  f.resolveSend({ok:true}); await f.flush();
  assert.deepEqual(f.transport.removed,['note-fixture']);
  const staleRemove = button('Remove sent note');
  f.page.refresh(); await f.flush();
  staleRemove.fire('click');
  assert.deepEqual(f.transport.removed,['note-fixture'], 'a detached cleanup press owns no removal');
  f.transport.removalFails = false;
  button('Remove sent note').fire('click'); await f.flush();
  assert.deepEqual(f.transport.removed,['note-fixture','note-fixture']);
}

async function discardReceiptCannotSpeakForNewPairing(source) {
  for (const failure of [false, true]) {
    const f = phoneFixture(source);
    const entry = {note:'note-fixture',missionId:'a',title:'a',text:'Local first note',t:Date.now(),held:'old'};
    f.transport.heldNotes.push(entry);
    f.transport.removalFails = failure;
    f.page.refresh(); await f.flush();
    const discard = f.root.querySelectorAll('button').find(b => b.textContent === 'Discard');
    discard.fire('click');
    f.transport.heldNotes = [{ ...entry, text: 'New pairing local note' }];
    f.reset(); await f.flush();
    assert.equal(f.document.querySelector('.toast'), null, 'an old discard receipt may not speak for a new pairing');
    assert.deepEqual(f.transport.removed,['note-fixture']);
  }
}


async function overlappingReadsCannotRevertTheCurrentComposer(source) {
  const f = phoneFixture(source);
  f.page.refresh(); await f.flush(); await f.open('a');
  const oldBox = f.input('Local draft');
  f.transport.holdTurns = true;
  f.page.refresh();
  f.turns.a[0] = { ...f.turns.a[0], phase: 'running' };
  f.page.refresh();
  assert.equal(f.heldTurns.length, 2);
  f.heldTurns[1](); await f.flush();
  assert.equal(f.send().disabled, true);
  f.heldTurns[0](); await f.flush();
  assert.equal(f.send().disabled, true, 'an older read cannot make the current running turn sendable');
  assert.equal(f.box(), oldBox);
  assert.equal(f.box().value, 'Local draft');
  assert.equal(f.refreshTimers(), 1, 'overlapping reads leave one poll timer only');
  f.transport.holdTurns = false;
  f.turns.a[0] = { ...f.turns.a[0], phase: 'completed' };
  f.page.refresh(); await f.flush();
  assert.equal(f.send().disabled, false);
  assert.equal(f.refreshTimers(), 1);
}

async function overlappingListReadsLeaveOnlyTheLatestReceipt(source) {
  for (const refusal of [false, true]) {
    const f = phoneFixture(source);
    f.page.refresh(); await f.flush();
    f.transport.holdStates = true;
    f.page.refresh();
    f.conversations[0] = {...f.conversations[0], title:'New local heading'};
    f.page.refresh();
    assert.equal(f.heldStates.length, 2);
    f.heldStates[1].ok(); await f.flush();
    const names = () => f.root.querySelectorAll('.convo').map(b=>b.children[0].textContent);
    assert.deepEqual(names(), ['New local heading','b']);
    if (refusal) f.heldStates[0].fail(); else f.heldStates[0].ok();
    await f.flush();
    assert.deepEqual(names(), ['New local heading','b'], 'an older list receipt must not replace the latest list');
    assert.equal(f.refreshTimers(), 1, 'only the newest read owns a timer');
  }
}

// Actual rendered waiting cards, not a source assertion. The transport is local.
async function questionWaitsForTheComputer(source) {
  const f = phoneFixture(source);
  const question = { approvalId: 'question-fixture', name: 'Made-up teammate', summary: 'Which option?', answerOnComputer: true };
  const approval = { approvalId: 'approval-fixture', name: 'Made-up teammate', summary: 'Read a file' };
  f.transport.waitingCards = [question, approval];
  f.page.refresh(); await f.flush();
  const cards = f.root.querySelectorAll('.card');
  const card = cards.find(c => c.querySelector('.what')?.textContent === question.summary);
  assert(card, 'the question remains on the phone');
  assert.equal(card.querySelectorAll('button').length, 0, 'there are no approval buttons on a question');
  assert.equal(card.querySelector('.note')?.textContent, 'Answer this one in Locust on your computer.');
  const ordinary = cards.find(c => c.querySelector('.what')?.textContent === approval.summary);
  assert.deepEqual(ordinary.querySelectorAll('button').map(b => b.textContent), ['Allow once', 'Deny']);
  ordinary.querySelectorAll('button')[0].fire('click'); await f.flush();
  assert.deepEqual(f.reads.filter(r => r.path === '/api/decide').map(r => r.body), [{ approvalId: approval.approvalId, approve: true }]);
  assert.equal(f.document.querySelector('.toast').textContent, 'Allowed once.');
  assert(f.root.querySelectorAll('.card').some(c => c.querySelector('.what')?.textContent === question.summary));
}
async function olderPhoneDecisionReceiptNamesTheStillWaitingQuestion(source) {
  const f = phoneFixture(source);
  const question = { approvalId: 'question-fixture', name: 'Made-up teammate', summary: 'Which option?' };
  // An older display has not yet received the new projection. The checked
  // owner refuses the action and the next read has the correct marker.
  f.transport.waitingCards = [question];
  f.page.refresh(); await f.flush();
  const stale = f.root.querySelector('.card').querySelectorAll('button')[1];
  f.transport.waitingCards = [{ ...question, answerOnComputer: true }];
  f.transport.decideReply = { ok: false, message: 'Answer this one in Locust on your computer.' };
  stale.fire('click'); await f.flush();
  assert.equal(f.document.querySelector('.toast').textContent, 'Answer this one in Locust on your computer.');
  const card = f.root.querySelector('.card');
  assert.equal(card.querySelector('.what').textContent, question.summary);
  assert.equal(card.querySelectorAll('button').length, 0);
}

async function job257PhoneReadErrors(source) {
  const f = phoneFixture(source);
  const words = () => f.root.querySelectorAll('.note').map(n => n.textContent || '').join(' ');
  f.transport.stateFailure = 'Failed to fetch';
  f.page.refresh(); await f.flush();
  assert.match(words(), /Your computer could not be reached/);
  f.transport.stateFailure = null;
  f.page.refresh(); await f.flush();
  assert(!words().includes('could not be reached'));
  await f.open('a');
  f.input('My words stay here');
  f.transport.turnFailure = 'That conversation is not in Locust any more.';
  f.page.refresh(); await f.flush();
  assert.match(words(), /That conversation is not in Locust any more/);
  assert.equal(f.box().value, 'My words stay here');
  assert(f.send().disabled);
  const before = f.reads.length;
  f.submit(); await f.flush();
  assert.equal(f.reads.length, before, 'a known-gone conversation cannot send');
  f.transport.turnFailure = null;
  f.page.refresh(); await f.flush();
  assert(!words().includes('not in Locust any more'));
  assert.equal(f.box().value, 'My words stay here');
  assert(!f.send().disabled);
}

async function job257PhoneOrderedSteps(source) {
  const f = phoneFixture(source);
  const reply = f.page.answerOf('1. First\n\n2. Second\n\n3. Third\n\n7. Seventh\n8. Eighth');
  const lists = reply.querySelectorAll('ol');
  assert.equal(lists.length, 4);
  assert.deepEqual(lists.map(list => Number(list.attrs.start || 1)), [1, 2, 3, 7]);
  assert.equal(lists[3].querySelectorAll('li').length, 2);
}

async function expandedApprovalKeepsItsExactWordsAcrossReads(source) {
  const f = phoneFixture(source);
  const approval = { approvalId: 'approval-local', name: 'Made-up teammate',
    summary: 'Read the report', exact: Array.from({length: 8}, (_, i) => 'Line ' + i).join('\n') };
  f.transport.waitingCards = [approval];
  f.page.refresh(); await f.flush();
  const block = () => f.root.querySelector('.exact');
  const more = () => f.root.querySelector('.show-all');
  assert(more(), 'the card starts folded');
  more().fire('click');
  assert.equal(block().attrs['data-folded'], undefined);
  assert.equal(more(), null);
  f.page.refresh(); await f.flush();
  assert.equal(block().attrs['data-folded'], undefined, 'a refresh must not fold the words the person is reading');
  assert.equal(more(), null);
  f.transport.waitingCards = [{ ...approval, exact: approval.exact + '\nAnother line' }];
  f.page.refresh(); await f.flush();
  assert(more(), 'changed words are a new disclosure');
  more().fire('click');
  f.transport.waitingCards = [];
  f.page.refresh(); await f.flush();
  f.transport.waitingCards = [approval];
  f.page.refresh(); await f.flush();
  assert(more(), 'a departed approval does not preserve disclosure indefinitely');
  more().fire('click');
  f.reset(); await f.flush();
  assert(more(), 'a new pairing cannot inherit the previous disclosure');
}

async function noteThatMayHaveBeenSentSaysSo(source) {
  const f = phoneFixture(source);
  const all = node => [node.textContent || '', ...node.children.map(all)].join(' ');
  for (const held of ['failed', 'old']) {
    f.transport.heldNotes.length = 0;
    f.transport.heldNotes.push({ note: 'note-' + held, missionId: 'a', title: 'a', text: 'One local note', t: Date.now(), held });
    f.page.refresh(); await f.flush();
    const named = words => f.root.querySelectorAll('button').some(button => button.textContent === words);
    assert.equal(named('Send now'), held === 'old', held);
    assert.equal(named('Send again'), held === 'failed', held);
    assert.equal(all(f.root).includes('Look in the conversation before you send it again'), held === 'failed', held);
  }
}
