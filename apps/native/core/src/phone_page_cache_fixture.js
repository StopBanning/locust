// Local-only transport fixture. No real crypto key, account, socket, or browser storage.
const assert = require('node:assert/strict');
const flush = () => new Promise(resolve=>setImmediate(resolve));
const emptyView = { at: 1, conversations: [], turns: {} };
const oldLink = { room:'old-room-fixture', device:'old-device-fixture', token:'fixture', seal:{}, open:{}, seq:0 }; // public-guard: allow — made-up
const newRoom = 'R'.repeat(22), newDevice = 'new-device-fixture';
const owner = value => JSON.stringify([value.room,value.device]);
const key = (value,kind) => 'seen-v2:' + kind + ':' + owner(value);
const title = word => ({missionId:word,title:word,agent:'Fixture'});
let fixtureKeyId=0;
function memoryDatabase(values = new Map()) {
  const stored = values, queue = [];
  let active = false, failLink = false, failNotes = 0;
  function advance() {
    if (active || !queue.length) return;
    active = true;
    const item = queue.shift();
    item.start();
  }
  const indexedDB = {
    open() {
      const open = {result:{
        close() {},
        transaction(_name, mode) {
          const tx = {};
          const requests = [];
          let snapshot, running=false, aborted=false;
          function finish(failed) {
            if (aborted) return;
            aborted=true;
            if (!failed && mode==='readwrite') {
              stored.clear(); for (const [k,v] of snapshot) stored.set(k,v);
            }
            if (failed) { tx.error = Error('Local disk refused pairing'); tx.onabort?.(); }
            else tx.oncomplete?.();
            active=false; queueMicrotask(advance);
          }
          function pump() {
            if (!running || aborted) return;
            if (!requests.length) { finish(false); return; }
            const [request,action] = requests.shift();
            try { request.result=action(); request.onsuccess?.(); }
            catch (error) { request.error=error; request.onerror?.(); finish(true); return; }
            queueMicrotask(pump);
          }
          function request(action) {
            const result={}; requests.push([result,action]); return result;
          }
          tx.objectStore=()=>({
            get:k=>request(()=>snapshot.get(k)),
            put:(v,k)=>request(()=>{
              if (failLink && k==='link' && v.device===newDevice) { failLink=false; throw Error('local refusal'); }
              if (failNotes && k.startsWith('seen-v2:notes:')) {failNotes-=1;throw Error('local note save refusal');}
              snapshot.set(k,v); return k;
            }),
            delete:k=>request(()=>{snapshot.delete(k); return undefined;})
          });
          queue.push({start(){snapshot=new Map(stored);running=true;queueMicrotask(pump);}});
          queueMicrotask(advance);
          return tx;
        }
      }};
      queueMicrotask(()=>open.onsuccess?.());
      return open;
    }
  };
  return {stored,indexedDB,failInstall(){failLink=true;},failNotes(times){failNotes=times;}};
}
function relayFixture(source, db) {
  const windows={}, documents={}, sockets=[], encrypted=[], opened=[], sealedRequests=[], sent=[];
  let heldSeal = null, heldEncrypt = null, heldDecrypt = null, heldKey = null;
  const text = bytes => new TextDecoder().decode(bytes);
  function encoded(value, aad, key) {
    return { fixtureAad:text(aad), fixtureKey:key.fixture, bytes:new Uint8Array(value) };
  }
  const crypto = {
    getRandomValues:bytes=>bytes,
    subtle:{
      generateKey(spec) {
        if (spec.name !== 'AES-GCM') return Promise.resolve({publicKey:{},privateKey:{}});
        const key={fixture:'local-key-'+ ++fixtureKeyId};
        if (heldKey) {const hold=heldKey;heldKey=null;return new Promise(resolve=>{hold.release=()=>resolve(key);});}
        return Promise.resolve(key);
      },
      exportKey:async()=>new Uint8Array(32),
      encrypt(options,key,bytes) {
        const result=encoded(bytes,options.additionalData,key);
        encrypted.push(result);
        if (heldEncrypt && heldEncrypt.match(result)) {const hold=heldEncrypt;heldEncrypt=null;return new Promise(resolve=>{hold.release=()=>resolve(result);});}
        return Promise.resolve(result);
      },
      decrypt(options,key,box) {
        const result=()=> {
          if (box.fixtureAad !== text(options.additionalData) || box.fixtureKey !== key.fixture) throw Error('local cache binding mismatch');
          return box.bytes;
        };
        opened.push(box);
        if (heldDecrypt && heldDecrypt.match(box)) {const hold=heldDecrypt;heldDecrypt=null;return new Promise((resolve,reject)=>{hold.release=()=>{ try {resolve(result());}catch(e){reject(e);} };});}
        return Promise.resolve().then(result);
      }
    }
  };
  const window={crypto,indexedDB:db.indexedDB,WebSocket:function(){},addEventListener:(event,fn)=>{windows[event]=fn;}};
  const document={visibilityState:'visible',addEventListener:(event,fn)=>{documents[event]=fn;}};
  class WebSocket {
    constructor(url){this.url=url; this.frames=[]; sockets.push(this);}
    send(raw){const frame=raw==='ping'?raw:JSON.parse(raw);this.frames.push(frame);sent.push({socket:this,frame});}
    close(){}
    receive(frame){this.onmessage?.({data:JSON.stringify(frame)});}
  }
  const location={protocol:'https:',host:'fixture.invalid',hash:'',pathname:'/',replace(){}};
  const history={replaceState(){location.hash='';}};
  let nextResponse;
  const lock={
    b64:()=> 'fixture',aad:()=> 'fixture',deviceIdOf:async()=>newDevice,
    linkKeys:async()=>({seal:{},open:{}}),
    pairingToken:async()=> 'made-up-token', pairingProof:async()=> 'made-up-proof',
    seal(_key,packet) {
      sealedRequests.push(packet);
      const result={n:'fixture',c:'fixture'};
      if (heldSeal && heldSeal.match(packet)) {const hold=heldSeal;heldSeal=null;return new Promise(resolve=>{hold.release=()=>resolve(result);});}
      return Promise.resolve(result);
    },
    open:async()=>nextResponse
  };
  const transport=new Function('location','history','window','document','navigator','indexedDB','WebSocket','lock','crypto','setTimeout','clearTimeout','setInterval','clearInterval','ALERTS_KEY',
    source+'\nreturn transport;')(location,history,window,document,{userAgent:'Fixture'},db.indexedDB,WebSocket,lock,crypto,()=>0,()=>{},()=>0,()=>{},'');
  const changes=[];
  transport.onSent=count=>changes.push({sent:count});
  return {
    transport, sockets, sent, sealedRequests, encrypted, opened, changes,
    start(){transport.start(reset=>changes.push({reset}));},
    pair(room=newRoom){location.hash='#p='+room+'.'+'P'.repeat(43)+'.'+'S'.repeat(22); windows.hashchange();}, // public-guard: allow — made-up
    finishPair(socket){nextResponse={v:1,kind:'paired',device:newDevice,token:'T'.repeat(43)};socket.receive({t:'msg',from:'pc',n:'fixture',c:'fixture'});}, // public-guard: allow — made-up
    holdEncrypt(match){heldEncrypt={match};return heldEncrypt;},
    holdDecrypt(match){heldDecrypt={match};return heldDecrypt;},
    holdSeal(match){heldSeal={match};return heldSeal;},
    holdKey(){heldKey={};return heldKey;},
    openSocket(pc=false){const socket=sockets.at(-1);socket.receive({t:'ok',pc});return socket;},
    answerNotes(socket,items){const req=socket.frames.filter(f=>f.t==='notes').at(-1);assert(req);socket.receive({t:'my-notes',id:req.id,items});},
    answerLeave(socket,note){const req=socket.frames.filter(f=>f.t==='note').at(-1);assert(req);socket.receive({t:'noted',id:req.id,note});},
    answerTake(socket){const req=socket.frames.filter(f=>f.t==='unnote').at(-1);assert(req);socket.receive({t:'unnoted',id:req.id});}
  };
}
async function oldPage(source,db) {
  const f=relayFixture(source,db);f.start();await flush();
  assert(f.transport.paired());
  const socket=f.openSocket();f.answerNotes(socket,[]);await flush();
  f.transport.keepState({conversations:[title('Local old conversation')]});await flush();
  const leaving=f.transport.leave('old-mission','Old local title','Old unsent local words');
  await flush();f.answerLeave(socket,'shared-note');await leaving;await flush();
  assert.equal(f.transport.kept().conversations[0].title,'Local old conversation');
  assert.equal(f.transport.notes()[0].text,'Old unsent local words');
  return {f,socket};
}
async function success(f) {
  f.pair();await flush();f.finishPair(f.sockets.at(-1));await flush();
  assert.equal(f.transport.paired(),true);
}
function assertCurrentOnly(f) {
  assert.deepEqual([f.transport.kept(),f.transport.notes()],[null,[]],
    'a successful replacement may not expose old conversations or notes');
}
async function replacementKeepsOldUnsentNoteOnlyInOldCache(source) {
  const db=memoryDatabase(new Map([['link',oldLink]]));
  const {f}=await oldPage(source,db);
  await success(f);
  assertCurrentOnly(f);
  assert.equal(db.stored.get('link').device,newDevice);
  assert(!db.stored.has(key(oldLink,'view')), 'the old view retires only with successful installation');
  assert(db.stored.has(key(oldLink,'notes')), 'the old waiting note stays sealed in its own cache');
  assert.equal(db.stored.get(key(oldLink,'notes')).box.fixtureAad,'locust-phone-seen-v2|notes|'+owner(oldLink));
  const fresh=relayFixture(source,db);fresh.start();await flush();
  assertCurrentOnly(fresh);
  const socket=fresh.openSocket();fresh.answerNotes(socket,[]);await flush();
  fresh.transport.keepState({conversations:[title('Local new conversation')]});await flush();
  const leaving=fresh.transport.leave('new-mission','New local title','New local words');await flush();
  fresh.answerLeave(socket,'shared-note');await leaving;await flush();
  const reopened=relayFixture(source,db);reopened.start();await flush();
  assert.equal(reopened.transport.kept().conversations[0].title,'Local new conversation');
  assert.deepEqual(reopened.transport.notes().map(n=>n.text),['New local words']);
  assert(db.stored.has(key(oldLink,'notes')));
  // Read the old note through its own exact persisted pairing in an isolated
  // fixture DB, not by copying its words to the new live link.
  const oldDb=memoryDatabase(new Map(db.stored));oldDb.stored.set('link',oldLink);
  const oldAgain=relayFixture(source,oldDb);oldAgain.start();await flush();
  assert.equal(oldAgain.transport.kept(),null);
  assert.deepEqual(oldAgain.transport.notes().map(n=>n.text),['Old unsent local words']);
  assert.equal(reopened.sent.filter(x=>x.frame.t==='note').length,0,'reload is not a resend');
}
async function failedReplacementRetainsOldCacheAndLink(source) {
  for (const kind of ['remote','storage']) {
    const db=memoryDatabase(new Map([['link',oldLink]]));
    const {f}=await oldPage(source,db);
    const before=new Map(db.stored);
    f.pair();await flush();
    if (kind==='remote') f.sockets.at(-1).receive({t:'err',code:'pairing-closed'});
    else {db.failInstall();f.finishPair(f.sockets.at(-1));}
    await flush();
    assert.equal(f.transport.paired(),false);
    assert.deepEqual(db.stored,before,'no cached data retires when the new pairing cannot be saved');
    const reload=relayFixture(source,db);reload.start();await flush();
    assert.equal(reload.transport.kept().conversations[0].title,'Local old conversation');
    assert.deepEqual(reload.transport.notes().map(n=>n.text),['Old unsent local words']);
  }
}
async function lateCacheReadAndViewWriteCannotCrossPairings(source) {
  const db=memoryDatabase(new Map([['link',oldLink]]));
  const {f}=await oldPage(source,db);
  const held=f.holdEncrypt(()=>true);
  f.transport.keepState({conversations:[title('Later old view')]});await flush();
  assert(held.release);
  await success(f);
  held.release();await flush();
  assertCurrentOnly(f);
  assert(!db.stored.has(key(oldLink,'view')),'a retired cache is not resurrected by a slow old write');
  // The old view read is held through a second local pairing.
  const other=memoryDatabase(new Map([['link',oldLink]]));
  await oldPage(source,other);
  const late=relayFixture(source,other);
  const reading=late.holdDecrypt(box=>box.fixtureAad.includes('|view|') || box.fixtureAad==='locust-phone-seen-v1');
  late.start();await flush();assert(reading.release);
  await success(late);
  reading.release();await flush();
  assertCurrentOnly(late);
}
async function staleNoteOperationsStayInTheirOwnCache(source) {
  const db=memoryDatabase(new Map([['link',oldLink]]));
  const {f,socket}=await oldPage(source,db);
  // Hold an old sealed-but-not-dispatched note; its continuation cannot
  // address the newly paired socket. It is not a confirmed waiting note.
  const held=f.holdSeal(packet=>packet.kind==='note');
  const leaving=f.transport.leave('old-mission','Old title','Local interrupted draft').then(()=>true,()=>false);
  await flush();assert(held.release);
  // Old cleanup receipt remains unanswered, then the exact new pairing
  // legitimately receives its own local held note with the same fixture id.
  let takenReceipt='pending';
  const taking=f.transport.takeBack(f.transport.notes()[0]).then(()=>{takenReceipt='taken';return true;},()=>{takenReceipt='refused';return false;});
  await flush();
  await success(f);
  const newSocket=f.openSocket();f.answerNotes(newSocket,[]);await flush();
  assert.equal(takenReceipt,'refused','a replaced pairing retires its old note wait');
  socket.receive({t:'presence',pc:true});await flush();
  assert.equal(f.transport.offline(),true,'a late prior socket presence cannot change this pairing');
  held.release();await flush();
  assert.equal(newSocket.frames.filter(x=>x.t==='note').length,0,'an old pending leave may not use the new socket');
  assert.equal(await leaving,false);
  const freshLeaving=f.transport.leave('new-mission','New title','Local new waiting note');
  await flush();f.answerLeave(newSocket,'shared-note');await freshLeaving;await flush();
  f.answerTake(socket);await flush();
  assert.equal(await taking,false);
  assert.deepEqual(f.transport.notes().map(n=>n.text),['Local new waiting note'],
    'a late old cleanup cannot remove the new note');
  assert.equal(f.transport.kept(),null);
  // No old note was removed on an unknown receipt.
  assert(db.stored.has(key(oldLink,'notes')));
}
async function legacyCacheIsPreservedButNeverAssumedOwned(source) {
  const bytes=new TextEncoder().encode(JSON.stringify({view:{...emptyView,conversations:[title('Anonymous cached heading')]},
    notes:[{note:'anonymous-note',missionId:'anonymous',text:'Anonymous unsent fixture'}]}));
  const sealed={iv:new Uint8Array(12),box:{fixtureAad:'locust-phone-seen-v1',fixtureKey:'anonymous-key',bytes}};
  const legacyKey={fixture:'anonymous-key'};
  const db=memoryDatabase(new Map([['link',oldLink],['seen',sealed],['seen-key',legacyKey]]));
  const f=relayFixture(source,db);f.start();await flush();
  assertCurrentOnly(f);
  await success(f);
  assertCurrentOnly(f);
  assert.equal(db.stored.get('seen'),sealed);
  assert.equal(db.stored.get('seen-key'),legacyKey);
}

async function oldSequenceSaveCannotReplaceNewPairing(source) {
  const db=memoryDatabase(new Map([['link',oldLink]]));
  const {f,socket}=await oldPage(source,db);
  // Another local page takes the successful pairing; the older window's
  // sequence-save attempt cannot put its own link back into the shared store.
  const other=relayFixture(source,db);other.start();await flush();await success(other);
  socket.receive({t:'presence',pc:true});
  f.answerNotes(socket,[{id:'shared-note',held:'old'}]);await flush();
  const attempted=f.transport.api('/api/state').then(()=>true,()=>false);
  await flush();
  assert.equal(db.stored.get('link').device,newDevice,'an old sequence save may not replace the new link');
  assert.equal(await attempted,false);
  assert.equal(socket.frames.filter(x=>x.t==='send').length,0);
}

async function unreadableNoteCacheIsNotOverwritten(source) {
  const db=memoryDatabase(new Map([['link',oldLink]]));
  await oldPage(source,db);
  const before=db.stored.get(key(oldLink,'notes'));
  assert(before,'this exact pairing kept its waiting note');
  db.stored.set(key(oldLink,'notes'),{...before,box:{...before.box,fixtureKey:'unreadable'}});
  const damaged=db.stored.get(key(oldLink,'notes'));
  const f=relayFixture(source,db);f.start();await flush();
  const socket=f.openSocket();await flush();
  const refused=f.transport.leave('old-mission','Old title','Do not replace held words').then(()=>false,()=>true);
  await flush();
  assert.equal(socket.frames.filter(x=>x.t==='note').length,0,'unreadable waiting notes must not be overwritten by a new leave');
  assert.equal(await refused,true);
  assert.equal(db.stored.get(key(oldLink,'notes')),damaged);
}

async function oldSyncReceiptDoesNotChangeHeldOldNotes(source) {
  const db=memoryDatabase(new Map([['link',oldLink]]));
  const {f,socket}=await oldPage(source,db);
  socket.receive({t:'notes-changed'});
  // The old receipt is resolved, but its continuation has not run yet.
  f.answerNotes(socket,[]);
  f.pair();await flush();f.finishPair(f.sockets.at(-1));await flush();
  assertCurrentOnly(f);
  const oldDb=memoryDatabase(new Map(db.stored));oldDb.stored.set('link',oldLink);
  const reopened=relayFixture(source,oldDb);reopened.start();await flush();
  assert.deepEqual(reopened.transport.notes().map(n=>n.text),['Old unsent local words'],
    'a previous sync receipt that had not been consumed before replacement cannot erase the held old note');
}
async function concurrentFirstKeyCreationKeepsBothCacheParts(source) {
  const db=memoryDatabase(new Map([['link',oldLink]]));
  const first=relayFixture(source,db), second=relayFixture(source,db);
  first.start();second.start();await flush();
  const socket=first.openSocket();first.answerNotes(socket,[]);await flush();
  const held=first.holdKey();
  const leave=first.transport.leave('old-mission','Old title','First local note');
  await flush();first.answerLeave(socket,'shared-note');await leave;await flush();
  assert(held.release,'first cache part waits at its key generation');
  second.transport.keepState({conversations:[title('Second local view')]});await flush();
  held.release();await flush();
  const reloaded=relayFixture(source,db);reloaded.start();await flush();
  assert.equal(reloaded.transport.kept().conversations[0].title,'Second local view');
  assert.deepEqual(reloaded.transport.notes().map(n=>n.text),['First local note']);
}

async function newPairingCannotLoseAnAcknowledgedNoteWhoseLocalWriteFailed(source) {
  const db=memoryDatabase(new Map([['link',oldLink]]));
  const f=relayFixture(source,db);f.start();await flush();
  const socket=f.openSocket();f.answerNotes(socket,[]);await flush();
  db.failNotes(2);
  const leaving=f.transport.leave('old-mission','Old local title','Acknowledged old note');
  await flush();f.answerLeave(socket,'shared-note');await leaving;await flush();
  assert.deepEqual(f.transport.notes().map(n=>n.text),['Acknowledged old note']);
  f.pair();await flush();f.finishPair(f.sockets.at(-1));await flush();
  assert.equal(f.transport.paired(),false,'the replacement is held until earlier acknowledged notes can be saved');
  assert.equal(db.stored.get('link').device,oldLink.device);
  assert(f.transport.pairNote().includes('earlier waiting notes'));
  await success(f);
  assertCurrentOnly(f);
  const oldDb=memoryDatabase(new Map(db.stored));oldDb.stored.set('link',oldLink);
  const reopened=relayFixture(source,oldDb);reopened.start();await flush();
  assert.deepEqual(reopened.transport.notes().map(n=>n.text),['Acknowledged old note']);
  assert.equal(f.sent.filter(x=>x.frame.t==='note').length,1,'local write recovery is not a second relay note');
}

async function unpairedCacheRetiresOnlyAfterLaterSuccess(source) {
  const db=memoryDatabase(new Map([['link',oldLink]]));
  const {f,socket}=await oldPage(source,db);
  socket.receive({t:'removed'});await flush();
  assert.equal(f.transport.paired(),false);
  assert(!db.stored.has('link'));
  assert(db.stored.has(key(oldLink,'view')),'unpairing alone does not retire a previous conversation cache');
  assert(db.stored.has(key(oldLink,'notes')));
  await success(f);
  assertCurrentOnly(f);
  assert(!db.stored.has(key(oldLink,'view')),'a later successful pairing retires the last known old view');
  assert(db.stored.has(key(oldLink,'notes')));
}
async function malformedNoteSyncDoesNotEraseWaitingNotes(source) {
  const db=memoryDatabase(new Map([['link',oldLink]]));
  const {f,socket}=await oldPage(source,db);
  for (const items of [null, [null], [{held:'old'}], [{id:'other'},{id:'other'}]]) {
    socket.receive({t:'notes-changed'});
    f.answerNotes(socket,items);await flush();
    assert.deepEqual(f.transport.notes().map(n=>n.text),['Old unsent local words'],
      'an unreadable note list is not a complete empty receipt');
  }
}
async function supersededPairingAnswersCannotReplaceLatestPairing(source) {
  for (const failed of [false,true]) {
    const db=memoryDatabase(new Map([['link',oldLink]]));
    const {f}=await oldPage(source,db);
    f.pair('A'.repeat(22));await flush();const older=f.sockets.at(-1);
    f.pair();await flush();const latest=f.sockets.at(-1);
    f.finishPair(latest);await flush();assertCurrentOnly(f);
    if(failed) older.receive({t:'err',code:'pairing-closed'});else f.finishPair(older);
    await flush();
    assert.equal(f.transport.paired(),true);
    assert.equal(db.stored.get('link').room,newRoom,'an older pairing answer cannot replace the newer successful pairing');
  }
}

async function oldNoteListCannotEraseANewerAcknowledgedNote(source) {
  const db=memoryDatabase(new Map([['link',oldLink]]));
  const {f,socket}=await oldPage(source,db);
  socket.receive({t:'notes-changed'});
  const older=socket.frames.filter(x=>x.t==='notes').at(-1);
  const leaving=f.transport.leave('old-mission','Old local title','A newer acknowledged note');
  await flush();f.answerLeave(socket,'newer-note');await leaving;await flush();
  socket.receive({t:'my-notes',id:older.id,items:[{id:'shared-note',held:'old'}]});await flush();
  assert.deepEqual(f.transport.notes().map(n=>n.text),['Old unsent local words','A newer acknowledged note'],
    'the earlier list did not ask about the newly acknowledged note');
  socket.receive({t:'notes-changed'});
  const first=socket.frames.filter(x=>x.t==='notes').at(-1);
  socket.receive({t:'notes-changed'});
  const second=socket.frames.filter(x=>x.t==='notes').at(-1);
  socket.receive({t:'my-notes',id:second.id,items:[{id:'shared-note',held:'old'},{id:'newer-note',held:'old'}]});await flush();
  socket.receive({t:'my-notes',id:first.id,items:[]});await flush();
  assert.deepEqual(f.transport.notes().map(n=>n.text),['Old unsent local words','A newer acknowledged note'],
    'a superseded list receipt does not erase the newer known notes');
  const reloaded=relayFixture(source,db);reloaded.start();await flush();
  assert.deepEqual(reloaded.transport.notes().map(n=>n.text),['Old unsent local words','A newer acknowledged note']);
}
