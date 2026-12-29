//! Settings › Your own models (Electron `OwnModels.tsx`, 0.357): each model kept, with what it is and where, whether a
//! key is kept, and Uses tools or Chat only; and the form that adds one. The key field is masked, goes straight to the
//! operating system's protection, and is cleared once added; the window never sees it again. Test reads what the
//! endpoint serves and whether the model takes tools, before or after it is kept.

use super::*;
use locust_core::endpoint_test::{self, Fetch, Tested};
use locust_core::own_models::PublicOwnModel;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

// OwnModels.tsx:25,99,219. A rejected host call is not an endpoint answer.
const TESTING: &str = "Testing… A model that is starting up can take a minute to answer.";
const KEPT_TEST_REJECTED: &str = "That model could not be tested. It is kept as it was.";
const DRAFT_TEST_REJECTED: &str = "That model could not be tested. Nothing was added.";
const TEST_REFUSED: &str = "That model could not be tested.";

type Probe = Latest<Result<Tested, String>>;

pub(super) struct Card {
    pub models: Vec<PublicOwnModel>,
    list: Latest<ModelList>,
    list_root: Option<std::path::PathBuf>,
    list_asked: bool,
    #[cfg(test)]
    list_gate: Option<Arc<dyn Fn()+Send+Sync>>,
    pub name: TextEdit,
    pub model: TextEdit,
    pub address: TextEdit,
    pub key: TextEdit,
    pub chat_only: bool,
    visit: u64,
    /// What the last change said, and whether it went well.
    pub said: Option<(String, bool)>,
    /// What Test said for each kept model, and whether it went well.
    pub tested: HashMap<String, (String, bool)>,
    pending_kept: HashMap<String, Probe>,
    pending_draft: Option<Probe>,
    /// The address, model and key in the form when its Test was pressed: the answer is about these.
    draft_asked: (String, String, String),
    pending_add: Option<Latest<AddReceipt>>,
    pending_remove: HashMap<String, Latest<Result<(), String>>>,
    #[cfg(test)]
    add_gate: Option<Box<dyn FnOnce() + Send>>,
    waker: Option<Waker>,
    armed: HashMap<String, (String, PressTime)>,
    #[cfg(test)]
    pub(super) remove_milliseconds: u64,
    #[cfg(test)]
    fetch: Option<Arc<dyn Fetch>>,
}

impl Default for Card {
    fn default() -> Self {
        Self {
            models: Vec::new(),
            list: Default::default(),
            list_root: None,
            list_asked: false,
            #[cfg(test)]
            list_gate:None,
            name: model_edit(60),
            model: model_edit(200),
            address: model_edit(500),
            key: model_edit(4000),
            chat_only: false,
            visit: 0,
            said: None,
            tested: HashMap::new(),
            pending_kept: HashMap::new(),
            pending_draft: None,
            draft_asked: Default::default(),
            pending_add: None,
            pending_remove: HashMap::new(),
            #[cfg(test)]
            add_gate: None,
            waker: None,
            armed: HashMap::new(),
            #[cfg(test)]
            remove_milliseconds: 0,
            #[cfg(test)]
            fetch: None,
        }
    }
}

fn model_edit(max: usize) -> TextEdit {
    TextEdit::default().html_input_max_length(max)
}

impl Card {
    pub(super) fn set_waker(&mut self, waker: Waker) {
        self.list.set_waker(waker.clone());
        self.waker = Some(waker);
    }

    fn job(&self) -> Probe {
        self.waker.clone().map_or_else(Probe::default, Probe::new)
    }

    fn fetch(&self) -> Arc<dyn Fetch> {
        #[cfg(test)]
        if let Some(fetch) = &self.fetch {
            return fetch.clone();
        }
        Arc::new(endpoint_test::Curl)
    }
}

#[cfg(any(test, feature = "tooling"))]
pub(super) fn seed_testing_reference(s: &mut State, id: &str) {
    s.own_models.pending_kept.insert(id.into(), Probe::default());
    s.own_models.tested.insert(id.into(), (TESTING.into(), true));
}

#[cfg(test)]
pub(super) fn use_fetch(s: &mut State, fetch: Arc<dyn Fetch>) {
    s.own_models.fetch = Some(fetch);
}

/// Why a kept model could not be asked: a key this computer no longer opens is put right by typing it again.
fn key_refused(name: &str, why: &str) -> String {
    if !why.starts_with("The key kept for ") { return TEST_REFUSED.into(); }
    format!("The key kept for {name} could not be opened on this computer. Remove it and add it again with its key.")
}

fn test_kept(s: &mut State, own_id: String) {
    let card = &mut s.own_models;
    if card.pending_kept.contains_key(&own_id) {
        return;
    }
    let Some(kept) = card.models.iter().find(|m| m.own_id == own_id).cloned() else { return };
    let Some(models) = store(s) else { return };
    let card = &mut s.own_models;
    let job = card.job();
    let fetch = card.fetch();
    card.tested.insert(own_id.clone(), (TESTING.into(), true));
    job.request((models, kept, fetch), |(models, kept, fetch)| {
        catch_unwind(AssertUnwindSafe(|| {
            let route = locust_core::own_models::own_route_model(&kept.own_id, &kept.model);
            let Some((_, provider)) = models.provider_for(&route).map_err(|why| key_refused(&kept.name, &why))? else {
                return Err("That model is no longer kept.".into());
            };
            let result = endpoint_test::test_own_endpoint(
                &kept.base_url, &kept.model, provider.api_key.as_deref(), fetch.as_ref(),
            );
            if let Some(tools) = result.tools
                && kept.chat_only == tools
            {
                models.set_chat_only(&kept.own_id, !tools).map_err(|_| TEST_REFUSED.to_owned())?;
            }
            Ok(result)
        })).unwrap_or_else(|_| Err(KEPT_TEST_REJECTED.into()))
    });
    card.pending_kept.insert(own_id, job);
}

/// OwnModels.tsx's local form is unmounted with its Settings page. Clear
/// its unsubmitted secret and invalidate a draft-only probe; an already
/// admitted Add retains its separate worker and authoritative receipt.
pub(super) fn leave(s: &mut State) {
    let card=&mut s.own_models;
    card.visit=card.visit.wrapping_add(1);
    card.key.replace_text("");
    card.key=model_edit(4000);
    card.name=model_edit(60);
    card.model=model_edit(200);
    card.address=model_edit(500);
    card.chat_only=false;
    card.said=None;
    card.armed.clear();
    if let Some(job)=card.pending_draft.take(){job.cancel();}
}

fn test_draft(s: &mut State) {
    let card = &mut s.own_models;
    let (address, model) = (card.address.text.trim(), card.model.text.trim());
    // OwnModels.tsx:213 excludes Test while the Add request owns busy.
    if address.is_empty() || model.is_empty() || card.pending_draft.is_some() || card.pending_add.is_some() {
        return;
    }
    let address = locust_core::own_models::own_model_address(address);
    let model = locust_core::own_models::own_model_id(model);
    let key = card.key.text.trim();
    let key = (!key.is_empty()).then(|| key.to_owned());
    let fetch = card.fetch();
    let job = card.job();
    card.said = Some((TESTING.into(), true));
    card.draft_asked = (card.address.text.clone(), card.model.text.clone(), card.key.text.clone());
    job.request((address, model, key, fetch), |(address, model, key, fetch)| {
        let address = address.ok_or(locust_core::own_models::BAD_ADDRESS)?;
        let model = model.ok_or(locust_core::own_models::BAD_MODEL)?;
        catch_unwind(AssertUnwindSafe(|| endpoint_test::test_own_endpoint(&address, &model, key.as_deref(), fetch.as_ref())))
            .map_err(|_| DRAFT_TEST_REJECTED.into())
    });
    card.pending_draft = Some(job);
}

fn words(answer: Result<Tested, String>) -> (String, bool) {
    match answer {
        Ok(result) => (result.said, result.ok),
        Err(said) => (said, false),
    }
}

/// Take read-only Test replies. No typed model is added by Test.
pub(super) fn poll(s: &mut State) -> bool {
    let mut changed = poll_add(s) | poll_list(s) | poll_remove(s);
    let card = &mut s.own_models;
    if let Some(answer) = card.pending_draft.as_ref().and_then(Probe::take) {
        card.pending_draft = None;
        // A form changed since says nothing about the model now in it, and its tools switch stays as it is.
        if card.draft_asked == (card.address.text.clone(), card.model.text.clone(), card.key.text.clone()) {
            if let Ok(result) = &answer
                && let Some(tools) = result.tools
            {
                card.chat_only = !tools;
            }
            card.said = Some(words(answer));
        } else if card.said.as_ref().is_some_and(|(said, _)| said == TESTING) {
            card.said = None;
        }
        changed = true;
    }
    let mut reload_kept = false;
    card.pending_kept.retain(|id, job| {
        let Some(answer) = job.take() else { return true };
        if let Ok(result)=&answer && let Some(tools)=result.tools{
            // The endpoint worker already performed this checked write.
            if let Some(model)=card.models.iter_mut().find(|model|&model.own_id==id){model.chat_only=!tools;}
            reload_kept=true;
        }
        card.tested.insert(id.clone(), words(answer));
        changed = true;
        false
    });
    if reload_kept { reload(s); }
    changed
}

fn store(s: &State) -> Option<locust_core::own_models::OwnModels> {
    let data = s.data.as_ref()?;
    // The window's tests never reach the real keychain: without a stand-in of their own, nothing keeps a key.
    if cfg!(test) && !locust_core::own_models::has_stand_in() {
        return Some(locust_core::own_models::OwnModels::new(data.root(), std::sync::Arc::new(locust_core::own_models::NoBox)));
    }
    Some(locust_core::own_models::for_store(data))
}

struct ModelList {root:std::path::PathBuf, result:Result<Vec<PublicOwnModel>,String>}

pub(super) fn reload(s:&mut State){
    let Some(models)=store(s) else{return};
    let Some(root)=s.data.as_ref().map(|store|store.root().to_path_buf()) else{return};
    let card=&mut s.own_models;
    if card.list_root.as_ref().is_some_and(|old|old!=&root){
        card.models.clear();card.armed.clear();card.pending_remove.clear();
    }
    card.list_root=Some(root.clone());
    card.list_asked=true;
    #[cfg(test)]
    let gate=card.list_gate.clone();
    card.list.request((root,models),move|(root,models)|{
        let result=models.list();
        #[cfg(test)]
        if let Some(gate)=gate{gate();}
        ModelList{root,result}
    });
}

fn poll_list(s:&mut State)->bool{
    let card=&mut s.own_models;
    if !card.list_asked || card.list.is_pending(){return false;}
    card.list_asked=false;
    let answer=card.list.take();
    if card.list_root.as_deref()!=s.data.as_ref().map(|store|store.root()){return false;}
    match answer {
        Some(ModelList{root,result}) if Some(root.as_path())==card.list_root.as_deref()=>match result{
            Ok(list)=>{
                card.armed.retain(|id,(name,_)|list.iter().any(|model|&model.own_id==id && &model.name==name));
                card.models=list;
            }
            Err(why)=>card.said=Some((why,false)),
        },
        Some(_)=>return false,
        None=>card.said=Some(("The saved models could not be read.".into(),false)),
    }
    true
}

#[cfg(test)]
fn finish_list_test(s:&mut State){
    let end=std::time::Instant::now()+Duration::from_secs(30);
    while s.own_models.list_asked{
        poll_list(s);assert!(std::time::Instant::now()<end,"saved models read did not answer");std::thread::yield_now();
    }
}

/// Removing also asks the system's key store to forget the key, which has no time limit, so it is waited for off the
/// window's thread. The row stays until it is done.
fn poll_remove(s: &mut State) -> bool {
    let card = &mut s.own_models;
    let landed: Vec<String> = card.pending_remove.iter().filter(|(_, job)| !job.is_pending()).map(|(id, _)| id.clone()).collect();
    if landed.is_empty() { return false; }
    let mut removed = false;
    for id in landed {
        let done = card.pending_remove.remove(&id).and_then(|job| job.take())
            .unwrap_or_else(|| Err("That model could not be removed.".into()));
        match done {
            Ok(()) => { card.models.retain(|model| model.own_id != id); removed = true; }
            Err(why) => card.said = Some((why, false)),
        }
    }
    // The pickers read their list again the next time one opens.
    if removed { crate::settings_panel::own_agents_section::models_changed(s); }
    reload(s);
    true
}

#[cfg(test)]
fn finish_remove_test(s: &mut State) {
    let end = std::time::Instant::now() + Duration::from_secs(30);
    while !s.own_models.pending_remove.is_empty() {
        poll_remove(s);
        assert!(std::time::Instant::now() < end, "the model was never removed");
        std::thread::yield_now();
    }
}

struct AddReceipt {
    /// The name, model, address and key that were in the form.
    sent: [String; 4],
    profile: std::path::PathBuf,
    visit: u64,
    answer: Result<PublicOwnModel, String>,
}

fn add(s: &mut State) {
    let card = &s.own_models;
    if !filled(card) || card.pending_add.is_some() {
        return;
    }
    let Some(models) = store(s) else { return };
    let Some(profile) = s.data.as_ref().map(|store| store.root().to_owned()) else { return };
    let card = &mut s.own_models;
    let (name, address, model, key, chat_only) = (card.name.text.clone(), card.address.text.clone(),
        card.model.text.clone(), card.key.text.clone(), card.chat_only);
    let job = card.waker.clone().map_or_else(Latest::default, Latest::new).own_workers();
    #[cfg(test)]
    let gate = card.add_gate.take();
    card.said = None;
    let sent = [name.clone(), model.clone(), address.clone(), key.clone()];
    let visit=card.visit;
    job.request((), move |()| AddReceipt {
        sent,
        profile,
        visit,
        answer: catch_unwind(AssertUnwindSafe(|| {
            #[cfg(test)]
            if let Some(gate) = gate { gate(); }
            models.add(&name, &address, &model, Some(key.as_str()).filter(|k| !k.trim().is_empty()), chat_only)
        })).unwrap_or_else(|_| Err("That model could not be added. Nothing was changed.".into())),
    });
    card.pending_add = Some(job);
}

// OwnModels.tsx:124–145 keeps the real form's submit held through the
// host's add request, including the key store. A failure keeps the form.
fn poll_add(s: &mut State) -> bool {
    if s.own_models.pending_add.as_ref().is_none_or(Latest::is_pending) { return false; }
    let job = s.own_models.pending_add.take().unwrap();
    let Some(receipt) = job.take() else {
        s.own_models.said = Some(("That model could not be added. Nothing was changed.".into(), false));
        return true;
    };
    if !s.data.as_ref().is_some_and(|store| store.root() == receipt.profile) { return true; }
    match receipt.answer {
        Ok(added) => {
            if receipt.visit == s.own_models.visit {
                // Only what was added goes: the next model's words, typed while this one was saved, stay.
                let card = &mut s.own_models;
                let [name, model, address, key] = &receipt.sent;
                if card.model.text == *model && card.address.text == *address { card.chat_only = false; }
                if card.name.text == *name { card.name = model_edit(60); }
                if card.model.text == *model { card.model = model_edit(200); }
                if card.address.text == *address { card.address = model_edit(500); }
                if card.key.text == *key { card.key = model_edit(4000); }
                card.said = Some((format!("{} is in every teammate's model list, under Your models.", added.name), true));
            }
            s.own_models.models.retain(|model|model.own_id!=added.own_id);
            s.own_models.models.push(added);
            crate::settings_panel::own_agents_section::models_changed(s);
        }
        Err(why) if receipt.visit == s.own_models.visit => s.own_models.said = Some((why, false)),
        Err(_) => {},
    }
    reload(s);
    true
}

fn filled(card: &Card) -> bool {
    !card.name.text.trim().is_empty() && !card.model.text.trim().is_empty() && !card.address.text.trim().is_empty()
}

#[derive(Clone, Copy)]
enum PressTime {
    #[cfg(not(test))]
    Input(rune::time::Instant),
    #[cfg(test)]
    Manual(u64),
}

impl PressTime {
    fn distinct_from(self, before: Self) -> bool {
        match (self, before) {
            #[cfg(not(test))]
            (Self::Input(now), Self::Input(before)) => now.saturating_duration_since(before) >= Duration::from_millis(400),
            #[cfg(test)]
            (Self::Manual(now), Self::Manual(before)) => now.saturating_sub(before) >= 400,
        }
    }
}

// OwnModels.tsx:104–116; ArmedButton.tsx:40–69. The second press is a different decision, at least 400ms later.
fn press_remove(s: &mut State, id: &str, name: &str, now: PressTime) {
    if !s.own_models.models.iter().any(|model| model.own_id == id && model.name == name) {
        s.own_models.armed.remove(id);
        return;
    }
    if let Some((armed_name, before)) = s.own_models.armed.get(id)
        && armed_name == name
    {
        if !now.distinct_from(*before) {
            return;
        }
        s.own_models.armed.remove(id);
        let Some(models) = store(s) else { return };
        let card = &mut s.own_models;
        if card.pending_remove.contains_key(id) { return; }
        let job = card.waker.clone().map_or_else(Latest::default, Latest::new).own_workers();
        job.request((models, id.to_owned()), |(models, id)| models.remove(&id));
        card.pending_remove.insert(id.to_owned(), job);
    } else if !s.own_models.pending_remove.contains_key(id) {
        s.own_models.armed.insert(id.to_owned(), (name.to_owned(), now));
    }
}

fn field(
    l: &crate::look::controls::Look, edit: &TextEdit, key: &str, label: &str, placeholder: &str,
    pick: fn(&mut State) -> &mut TextEdit,
) -> El {
    // OwnModels.tsx:148–188 and shell.css .lc-fieldlabel, .lc-input. Only Name uses the reading face.
    let caption = rune::TextStyle { weight: 600.0, ..type_::BODY };
    let face = if label == "Name" { l.ty.control } else { l.ty.control.mono() };
    let face = face.lh(face.size * type_::LEADING);
    let line_inset = (34.0 - face.line_px()) * 0.5;
    let input = text_input(edit, face)
        .key(key.to_owned())
        .single_line()
        .label(label.to_owned())
        .placeholder(placeholder, rune::color::hex("#757575").unwrap())
        .spellcheck(label == "Name")
        .w_full()
        .h(34.0)
        .px(12.0).py(line_inset)
        .radius(l.t.px("radius-button"))
        .fill(l.c("bg-raised"))
        .border(1.0, l.c(if edit.focused { "focus-edge" } else { "border-card" }))
        .focus_within_glow(3.0, l.c("focus-glow"))
        .color(l.c("text-primary"))
        .on_submit(|s: &mut State, _| add(s))
        .on_edit(pick);
    col().w_full().gap(l.t.px("space-2")).min_w(0.0)
        .child(text(label.to_owned()).font(caption).color(l.c("text-secondary")))
        .child(if label == "Key" { input.secure() } else { input })
}

pub(super) fn section(s: &State, p: &Palette) -> El {
    let l = crate::look::controls::Look::of(p);
    let card = &s.own_models;
    let mut out = col().w_full().gap(l.t.px("space-4")).key("own-models");
    let mut kept_rows = col().w_full().mt(4.0);
    let name_style = rune::TextStyle { weight: 600.0, ..l.ty.control };
    for (index, kept) in card.models.iter().enumerate() {
        if index > 0 {
            kept_rows = kept_rows.child(el().w_full().h(1.0).fill(l.c("text-primary").alpha(0.08)));
        }
        let (id, name) = (kept.own_id.clone(), kept.name.clone());
        let meta = format!("{} \u{b7} {} \u{b7} {}{}", kept.model, locust_core::own_models::host_of(&kept.base_url), if kept.has_key { "key kept" } else { "no key" }, if kept.chat_only { " \u{b7} chat only" } else { "" });
        let tested = card.tested.get(&kept.own_id).cloned();
        let chat_only = kept.chat_only;
        kept_rows = kept_rows.child(
            row()
                .w_full()
                .min_h(44.0)
                .py(11.0)
                .gap(l.t.px("space-3"))
                .center_y()
                .key(format!("own-model-{}", kept.own_id))
                .child({
                    let mut words = col().grow(1.0).min_w(0.0).gap(2.0)
                        .child(text(kept.name.clone()).font(name_style).color(l.c("text-primary")))
                        .child(text(meta).font(l.ty.mono).color(l.c("text-muted")).truncate());
                    if let Some((said, good)) = tested {
                        words = words.child(text(said).font(type_::BODY).color(if good { l.c("text-secondary") } else { l.c("amber-text") }).wrap().key(format!("own-model-said-{}", kept.own_id)));
                    }
                    words
                })
                .child(crate::look::controls::switch(&l, !kept.chat_only, &format!("{name} uses tools"), false)
                    .help(if kept.chat_only { "Chat only: its runs get no tools" } else { "Uses tools: it may read and change files" })
                    .key(format!("own-model-tools-{}", kept.own_id)).on_press(move |s: &mut State| {
                    if let Some(models)=store(s){
                        match models.set_chat_only(&id,!chat_only){
                            Ok(saved)=>{if let Some(model)=s.own_models.models.iter_mut().find(|model|model.own_id==id){*model=saved;}},
                            Err(why)=>s.own_models.said=Some((why,false)),
                        }
                    }
                    reload(s);
                }))
                .child({
                    let id = kept.own_id.clone();
                    crate::look::controls::button(&l, "Test", crate::look::controls::Tone::Neutral, card.pending_kept.contains_key(&id))
                        .border_layout().key(format!("own-model-test-{}", kept.own_id)).on_press(move |s: &mut State| test_kept(s, id.clone()))
                })
                .child({
                    let id = kept.own_id.clone();
                    let blur = id.clone();
                    let escape = id.clone();
                    let label = format!("Remove {name}");
                    let confirm = format!("{label}?");
                    let armed = card.armed.get(&id).is_some_and(|(armed_name, _)| armed_name == &name);
                    let button = crate::look::controls::button(
                        &l, if armed { &confirm } else { "Remove" }, crate::look::controls::Tone::Neutral, card.pending_remove.contains_key(&id),
                    )
                        .border_layout().key(format!("own-model-remove-{id}"))
                        .label(if armed { confirm.clone() } else { label });
                    let button = if armed { button.help(confirm) } else { button };
                    button
                        .on_focus_change_before_next_input(move |s: &mut State, focused, _| {
                            if !focused { s.own_models.armed.remove(&blur); }
                        })
                        .on_key(move |s: &mut State, event, _| {
                            event.key == Key::Escape && s.own_models.armed.remove(&escape).is_some()
                        })
                        .on_press_tx(move |s: &mut State, tx| {
                            #[cfg(not(test))]
                            let now = PressTime::Input(tx.input_time().unwrap_or_else(rune::time::Instant::now));
                            #[cfg(test)]
                            let now = { let _ = tx; PressTime::Manual(s.own_models.remove_milliseconds) };
                            press_remove(s, &id, &name, now);
                        })
                }),
        );
    }
    if !card.models.is_empty() {
        out = out.child(kept_rows);
    }
    // Test and Add both work without it, and the first message then failed.
    if let Some(offer) = crate::agents_section::install_offer(s, &l, "opencode", "Your own models run through OpenCode, which isn\u{2019}t on this computer yet.") {
        out = out.child(offer);
    }
    let filled = filled(card);
    let mut form = col().key("own-model-form").w_full().gap(l.t.px("space-3"))
        .px(l.t.px("space-5") + 1.0).py(l.t.px("space-4") + 1.0).radius(l.t.px("radius-card"))
        .fill(l.c("bg-raised")).border(1.0, l.c("border-card"))
        .child(row().w_full().gap(l.t.px("space-4"))
            .child(field(&l, &card.name, "own-model-name", "Name", "Acme Chat", |s| &mut s.own_models.name).grow(1.0))
            .child(field(&l, &card.model, "own-model-model", "Model", "acme-70b", |s| &mut s.own_models.model).grow(1.0)))
        .child(field(&l, &card.address, "own-model-address", "Address", "https://llm.example.com/v1", |s| &mut s.own_models.address))
        .child(field(&l, &card.key, "own-model-key", "Key", "Leave empty if it asks for none",
            |s| &mut s.own_models.key))
        .child(
            row()
                .w_full()
                .gap(l.t.px("space-3"))
                .items_start()
                .child(crate::look::controls::switch(&l, !card.chat_only, "Uses tools", false).key("own-model-new-tools").on_press(|s: &mut State| s.own_models.chat_only = !s.own_models.chat_only))
                .child(
                    col()
                        .grow(1.0)
                        .gap(2.0)
                        .child(text(if card.chat_only { "Chat only" } else { "Uses tools" }).font(name_style).color(l.c("text-primary")))
                        .child(
                            text(if card.chat_only {
                                "Its teammates talk with it, and it reads and changes no files. For a model that cannot take tools."
                            } else {
                                "It may read and change files in the project, as other models do. Test turns this off if it cannot."
                            })
                            .font(type_::BODY)
                            .color(l.c("text-muted"))
                            .wrap(),
                        ),
                )
        )
        .child(
            row().key("own-model-actions").w_full().justify_end().gap(l.t.px("space-3"))
                .child(crate::look::controls::button(
                    &l, "Test", crate::look::controls::Tone::Neutral,
                    card.model.text.trim().is_empty() || card.address.text.trim().is_empty() || card.pending_draft.is_some() || card.pending_add.is_some(),
                ).border_layout().key("own-model-test-draft").on_press(test_draft))
                .child(crate::look::controls::primary_button(&l, "Add model", !filled || card.pending_add.is_some())
                    .opacity(if filled && card.pending_add.is_none() { 1.0 } else { 0.38 })
                    .border(1.0, rune::Color::TRANSPARENT).border_layout().key("own-model-add").on_press(add)),
        );
    if let Some((words, good)) = &card.said {
        form = form.child(text(words.clone()).font(type_::BODY).color(if *good { l.c("text-secondary") } else { l.c("amber-text") })
            .wrap().key("own-model-said").role("status"));
    }
    out.child(form)
}

#[cfg(test)]
#[path = "own_model_port_tests.rs"]
mod own_model_port_tests;
