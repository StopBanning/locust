(arg => {
  // The labels, roles and credential words are browser-host.ts:193-290's. `submit` is stricter than Electron's on
  // purpose: it is what the approval reads, and Enter in any field of a form submits it.
  const credential = /\b(password|passcode|passphrase|secret|api[-_\s]?key|token|otp|2fa|two[-_\s]?factor|verification\s+code|auth\s+code|pin\b|cvv|cvc|csc|card\s*number|cc[-_\s]?number|cc[-_\s]?exp|cc[-_\s]?csc|credit\s*card|debit\s*card|routing\s*number|bank\s*account|iban|ssn|social\s*security|tax\s*id)\b/i;
  const field = e => ['INPUT','TEXTAREA','SELECT'].includes(e.tagName);
  const label = e => {
    const words = [e.getAttribute('aria-label'),(e.getAttribute('aria-labelledby') || '').split(/\s+/).filter(Boolean).map(id => document.getElementById(id)?.innerText || '').join(' '),...Array.from(e.labels || []).map(l => l.innerText),e.closest('label')?.innerText];
    if (field(e) && !['submit','button','reset'].includes(e.type)) words.push(e.getAttribute('placeholder'),e.getAttribute('name'),e.id);
    else words.push(field(e) ? e.value : (e.innerText || e.textContent),e.getAttribute('title'),e.getAttribute('alt'),e.getAttribute('name'));
    return (words.map(w => (w || '').replace(/\s+/g,' ').trim()).find(Boolean) || '').slice(0,200);
  };
  const role = e => {
    const own = e.getAttribute('role'), tag = e.tagName.toLowerCase(), type = (e.getAttribute('type') || 'text').toLowerCase();
    if (own) return own.toLowerCase();
    if (tag === 'input') return ['submit','button','reset'].includes(type) ? 'button' : ['checkbox','radio'].includes(type) ? type : type === 'search' ? 'searchbox' : 'textbox';
    return {a:'link',button:'button',summary:'button',select:'combobox',textarea:'textbox'}[tag] || (e.isContentEditable ? 'textbox' : tag);
  };
  const describe = e => ({tag:e.tagName.toLowerCase(),role:role(e),name:label(e),type:e.type || '',placeholder:e.getAttribute('placeholder') || '',href:e.getAttribute('href') || '',formAction:e.form?.action || '',submit:e.type==='submit' || !!e.form,download:e.hasAttribute('download'),sensitive:e.type==='password' || /password|passcode|cc-number|cc-csc|one-time-code/i.test(e.autocomplete || '') || (field(e) && credential.test([label(e),e.getAttribute('placeholder'),e.getAttribute('autocomplete'),e.getAttribute('name'),e.id].join(' '))),disabled:!!e.disabled});
  // What is only told, never compared: a value or a tick may change by itself while an approval waits.
  const told = e => {
    const all = describe(e), type = (e.type || '').toLowerCase();
    return {...all,type:(e.getAttribute('type') || (e.tagName==='INPUT' ? 'text' : '')).toLowerCase(),submit:type==='submit' || (e.tagName==='INPUT' && !!e.form && !['button','reset','checkbox','radio'].includes(type)),href:e.tagName==='A' ? e.href : '',value:!all.sensitive && field(e) && !['submit','button','reset','checkbox','radio','file'].includes(type) ? String(e.value).slice(0,200) : '',...(['checkbox','radio'].includes(type) ? {checked:e.checked} : {})};
  };
  if (arg.action === 'read') {
    globalThis.__locustRefs = Array.from(document.querySelectorAll('a,button,input:not([type="hidden"]),textarea,select,summary,[role],[contenteditable="true"]')).filter(e => e.getClientRects().length).slice(0,120);
    return JSON.stringify({title:document.title,url:location.href,text:(document.body?.innerText || '').replace(/\n{3,}/g,'\n\n').trim().slice(0,12000),elements:globalThis.__locustRefs.map((e,i)=>({ref:'@e'+(i+1),...told(e)}))});
  }
  const e = globalThis.__locustRefs?.[Number(String(arg.ref || '').replace('@e',''))-1];
  if (!e?.isConnected) throw Error('Element was not found on the current page. Call browser_read to refresh element refs.');
  // A picture inside a button is pressed as that button, and asks as it does.
  const owner = e.closest('a,button,summary') || e, meta = describe(owner);
  if (!meta.name) meta.name = label(e);
  if (arg.action === 'probe') return JSON.stringify(meta);
  if (JSON.stringify(meta) !== JSON.stringify(arg.expected)) throw Error('The element changed while waiting for approval. Nothing was changed.');
  if (meta.disabled) throw Error('The element is disabled. Nothing was changed.');
  if (arg.action === 'click') e.click();
  else if (arg.action === 'type') {
    if (!['INPUT','TEXTAREA'].includes(e.tagName) || e.type==='file') throw Error('This field cannot be typed into.');
    e.focus();const proto=e.tagName==='TEXTAREA'?HTMLTextAreaElement.prototype:HTMLInputElement.prototype;
    Object.getOwnPropertyDescriptor(proto,'value').set.call(e,arg.value);e.dispatchEvent(new Event('input',{bubbles:true}));e.dispatchEvent(new Event('change',{bubbles:true}));
  } else if (arg.action === 'select') {
    if (e.tagName!=='SELECT') throw Error('This is not a select control.');
    const wanted=Array.from(e.options).find(o=>o.value===arg.value) || Array.from(e.options).find(o=>o.text.trim()===String(arg.value).trim());
    if (!wanted) throw Error('That option is not in this list. Nothing was changed.');
    e.value=wanted.value;e.dispatchEvent(new Event('input',{bubbles:true}));e.dispatchEvent(new Event('change',{bubbles:true}));
  } else if (arg.action === 'press') {
    const key=/^\s*(enter|return)\s*$/i.test(arg.key) ? 'Enter' : arg.key;
    e.focus();
    // A page that handles the key itself says so (preventDefault), and a browser then does nothing more: a message sent
    // from there and by the form too would go twice.
    const more=e.dispatchEvent(new KeyboardEvent('keydown',{key,bubbles:true,cancelable:true}));
    if (more && key==='Enter') {
      if (['BUTTON','A','SUMMARY'].includes(owner.tagName) || (e.tagName==='INPUT' && ['submit','button','reset','image'].includes(e.type))) owner.click();
      else if (e.form) e.form.requestSubmit();
    }
    e.dispatchEvent(new KeyboardEvent('keyup',{key,bubbles:true}));
  } else throw Error('Unknown browser action. Nothing was changed.');
  return JSON.stringify({ok:true});
})(ARGUMENT)
