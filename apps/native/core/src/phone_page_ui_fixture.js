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
    addEventListener(name, body) { this.handlers[name] = body; }
    fire(name) { this.handlers[name]?.({ preventDefault() {} }); }
    appendChild(node) { assert(!node.parent); node.parent = this; this.children.push(node); }
    append(...nodes) { nodes.forEach(node => this.appendChild(node)); }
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
  let answerSend = null;
  const transport = {
    paired: () => true, problem: () => '',
    off: false, offline() { return this.off; },
    start() {},
    api(path, body) {
      reads.push({ path, body });
      if (path === '/api/state') return Promise.resolve({ conversations: conversations.slice(), waiting: [], scout: [] });
      if (path.startsWith('/api/turns?id=')) return Promise.resolve({ turns: turns[decodeURIComponent(path.split('=')[1])].slice() });
      if (path === '/api/send') return new Promise(resolve => { assert.equal(answerSend, null); answerSend = resolve; });
      throw Error('Unexpected local fixture request');
    }
  };
  const page = new Function('document', 'window', 'navigator', 'transport', 'setTimeout', 'clearTimeout',
    source + '\nreturn { refresh, render };')(document, window, {}, transport, () => 0, () => {});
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
    resolveSend: answer => { assert(answerSend); const resolve = answerSend; answerSend = null; resolve(answer); } };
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
