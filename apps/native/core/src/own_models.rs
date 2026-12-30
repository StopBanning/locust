//! Your own models (Electron `main/own-models.ts`, 0.357): any endpoint that speaks the OpenAI chat API (a company
//! gateway, vLLM, Ollama's /v1, LM Studio, Anthropic's compatible endpoint) runs through the OpenCode path as a provider
//! of its own. This keeps the list, and the keys.
//!
//! A key is kept by the operating system, never in the clear: sealed before anything touches the disk, opened only to
//! start a run, and never handed to the window, which is told only that one is kept. A machine that cannot protect a
//! key keeps none, and says so.

use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const FILE: &str = "own-models.json";
/// What Add and Test both say of an address or a model that cannot be one.
pub const BAD_ADDRESS: &str = "The address must be an http:// or https:// address, like https://llm.example.com/v1.";
pub const BAD_MODEL: &str = "The model is the id the endpoint knows it by, like acme-70b or llama3:8b.";

pub const MAX_OWN_MODELS: usize = 20;
const OWN_PREFIX: &str = "own-";

/// What the operating system's own protection is asked to do with a key: the file keeps only what `seal` returns.
pub trait SecretBox: Send + Sync {
    fn available(&self) -> bool;
    fn seal(&self, text: &str) -> Result<String, String>;
    fn open(&self, sealed: &str) -> Result<String, String>;
    /// Let a kept key go when its model is removed.
    fn forget(&self, _sealed: &str) {}
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnModel {
    pub own_id: String,
    pub name: String,
    pub base_url: String,
    pub model: String,
    pub created_at: String,
    /// What the box sealed, never the key.
    pub sealed_key: Option<String>,
    /// A model that only chats: its runs get no tools (0.358).
    pub chat_only: bool,
}

/// What the window is told: everything but the key, and whether one is kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicOwnModel {
    pub own_id: String,
    pub name: String,
    pub base_url: String,
    pub model: String,
    pub has_key: bool,
    pub chat_only: bool,
    pub created_at: String,
}

/// An OpenCode provider for one run (OpenCodeProvider).
#[derive(Clone, Debug, PartialEq)]
pub struct Provider {
    pub name: String,
    pub base_url: String,
    pub models: Vec<String>,
    pub api_key: Option<String>,
    /// false: a model that only chats, so the run gets no tools.
    pub tool_calls: bool,
    /// Each model's listed price, in the shape OpenCode's config takes (0.810); None when none is listed.
    pub prices: Option<Map<String, Value>>,
}

/// The address as it is kept: http(s), no trailing slash, no spaces.
pub fn own_model_address(value: &str) -> Option<String> {
    let trimmed = value.trim().trim_end_matches('/');
    if trimmed.is_empty() || trimmed.len() > 500 || trimmed.contains(char::is_whitespace) {
        return None;
    }
    let url = url::Url::parse(trimmed).ok()?;
    matches!(url.scheme(), "http" | "https").then(|| trimmed.to_owned())
}

/// A model id as endpoints name them: `acme-70b`, `llama3:8b`, `meta-llama/Llama-3.1-8B`.
pub fn own_model_id(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty() && trimmed.len() <= 200 && trimmed.chars().all(|c| c.is_alphanumeric() || c == '_' || ".:/@+-".contains(c))).then(|| trimmed.to_owned())
}

fn own_name(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty() && trimmed.chars().count() <= 60 && !trimmed.chars().any(|c| (c as u32) < 0x20 || c as u32 == 0x7f)).then(|| trimmed.to_owned())
}

pub fn own_route_model(own_id: &str, model: &str) -> String {
    format!("{OWN_PREFIX}{own_id}/{model}")
}

pub fn is_own_route_model(model: &str) -> bool {
    model.starts_with(OWN_PREFIX)
}

/// The address's host, with its port: what a screen shows, and never a sign-in written into the address.
pub fn host_of(base_url: &str) -> String {
    url::Url::parse(base_url).ok().and_then(|u| u.host_str().map(|h| match u.port() { Some(p) => format!("{h}:{p}"), None => h.to_owned() })).unwrap_or_else(|| base_url.to_owned())
}

fn parsed(v: &Value) -> Option<OwnModel> {
    let own_id = v["ownId"].as_str().filter(|id| id.len() == 8 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))?;
    let created_at = v["createdAt"].as_str().filter(|t| chrono::DateTime::parse_from_rfc3339(t).is_ok())?;
    Some(OwnModel {
        own_id: own_id.into(),
        name: own_name(v["name"].as_str()?)?,
        base_url: own_model_address(v["baseUrl"].as_str()?)?,
        model: own_model_id(v["model"].as_str()?)?,
        created_at: created_at.into(),
        sealed_key: v["key"].as_str().filter(|k| !k.is_empty()).map(str::to_owned),
        chat_only: v["chatOnly"] == true,
    })
}

/// Browser read: project only the public DTO and refuse an unreadable
/// row, rather than hiding it. The URL may itself hold login material;
/// such a row stays on the computer. Never open a sealed key.
pub(crate) fn desk_public_list(raw:&Value)->Result<Vec<Value>,String>{
    const BAD:&str="Your own models could not be read.";
    let rows=raw["models"].as_array().filter(|_|raw["schemaVersion"]==1).ok_or(BAD)?;
    rows.iter().map(|row|{
        let model=parsed(row).ok_or(BAD)?.public();
        let url=url::Url::parse(&model.base_url).map_err(|_|BAD)?;
        if !url.username().is_empty()||url.password().is_some()||url.query().is_some()||url.fragment().is_some(){
            return Err(BAD.into());
        }
        if [&model.name,&model.base_url,&model.model].iter().any(|text|crate::secrets::redact_secrets(text.as_str())!=text.as_str()){
            return Err(BAD.into());
        }
        Ok(json!({"ownId":model.own_id,"name":model.name,"baseUrl":model.base_url,"model":model.model,
            "hasKey":model.has_key,"chatOnly":model.chat_only,"createdAt":model.created_at}))
    }).collect()
}

/// The fields a model is kept with; any other a kept model holds is kept as it was.
const MODEL_FIELDS: [&str; 7] = ["ownId", "name", "baseUrl", "model", "createdAt", "key", "chatOnly"];

fn stored(m: &OwnModel) -> Value {
    let mut v = json!({"ownId": m.own_id, "name": m.name, "baseUrl": m.base_url, "model": m.model, "createdAt": m.created_at});
    if let Some(key) = &m.sealed_key {
        v["key"] = json!(key);
    }
    if m.chat_only {
        v["chatOnly"] = json!(true);
    }
    v
}

impl OwnModel {
    pub fn public(&self) -> PublicOwnModel {
        PublicOwnModel {
            own_id: self.own_id.clone(),
            name: self.name.clone(),
            base_url: self.base_url.clone(),
            model: self.model.clone(),
            has_key: self.sealed_key.is_some(),
            chat_only: self.chat_only,
            created_at: self.created_at.clone(),
        }
    }
}

pub struct OwnModels {
    path: PathBuf,
    secrets: Arc<dyn SecretBox>,
    now: Box<dyn Fn() -> String + Send + Sync>,
    create_id: Box<dyn Fn() -> String + Send + Sync>,
    prices: Option<Arc<PriceList>>,
}

impl OwnModels {
    pub fn new(root: &Path, secrets: Arc<dyn SecretBox>) -> Self {
        Self::with(
            root,
            secrets,
            Box::new(|| chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)),
            Box::new(|| crate::native::uuid_v4().map(|u| u.replace('-', "")[..8].to_owned()).unwrap_or_else(|_| format!("{:08x}", crate::invariants::unique_nanos() as u32))),
        )
    }

    pub fn with(root: &Path, secrets: Arc<dyn SecretBox>, now: Box<dyn Fn() -> String + Send + Sync>, create_id: Box<dyn Fn() -> String + Send + Sync>) -> Self {
        Self { path: root.join(FILE), secrets, now, create_id, prices: None }
    }

    /// The list a model's listed price is read from when a run of it starts.
    pub fn with_prices(mut self, prices: Arc<PriceList>) -> Self {
        self.prices = Some(prices);
        self
    }

    fn read(&self) -> Result<Vec<OwnModel>, String> {
        let text = match std::fs::read_to_string(&self.path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
            Err(_) => return Err("Your own models could not be read.".into()),
        };
        let v: Value = serde_json::from_str(&text).map_err(|_| "Your own models could not be read.".to_owned())?;
        let models = v["models"].as_array().filter(|_| v["schemaVersion"] == 1).ok_or("Your own models could not be read.")?;
        Ok(models.iter().filter_map(parsed).collect())
    }

    fn write(&self, models: &[OwnModel]) -> Result<(), String> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let mut rows = models.iter().map(stored).collect::<Vec<_>>();
        // Every write follows a read that took the file as version 1 with a list of models. What that read left out is
        // kept: a field this version does not know, and a model whose fields do not read (it may hold a sealed key).
        let before = std::fs::read_to_string(&self.path).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok());
        let old_rows = before.as_ref().and_then(|v| v["models"].as_array()).cloned().unwrap_or_default();
        for row in rows.iter_mut() {
            let old = old_rows.iter().find(|r| r.get("ownId").is_some() && r.get("ownId") == row.get("ownId"));
            for (key, value) in old.and_then(Value::as_object).into_iter().flatten() {
                if !MODEL_FIELDS.contains(&key.as_str()) {
                    row[key] = value.clone();
                }
            }
        }
        for old in &old_rows {
            if parsed(old).is_none() && !rows.iter().any(|r| r.get("ownId") == old.get("ownId") && old.get("ownId").is_some()) {
                rows.push(old.clone());
            }
        }
        let body = json!({"schemaVersion": 1, "models": rows}).to_string();
        let temp = self.path.with_extension(format!("json.{}.tmp", std::process::id()));
        std::fs::write(&temp, body).map_err(|e| e.to_string())?;
        std::fs::rename(&temp, &self.path).map_err(|e| e.to_string())
    }

    /// One change at a time, from any part of Locust and any Locust on this data: each reads the list and writes it whole.
    fn changing(&self) -> Result<crate::shared_write::Locked, String> {
        let dir = self.path.parent().ok_or("Your own models could not be read.")?;
        crate::shared_write::hold(dir, FILE)
    }

    pub fn list(&self) -> Result<Vec<PublicOwnModel>, String> {
        Ok(self.read()?.iter().map(OwnModel::public).collect())
    }

    pub fn add(&self, name: &str, base_url: &str, model: &str, key: Option<&str>, chat_only: bool) -> Result<PublicOwnModel, String> {
        let name = own_name(name).ok_or("Give it a name of up to 60 characters.")?;
        let base_url = own_model_address(base_url).ok_or(BAD_ADDRESS)?;
        let model = own_model_id(model).ok_or(BAD_MODEL)?;
        let key = key.map(str::trim).filter(|k| !k.is_empty());
        if key.is_some_and(|k| k.len() > 4000) {
            return Err("That key is longer than any key an endpoint issues.".into());
        }
        if key.is_some() && !self.secrets.available() {
            return Err("This machine cannot protect a key, so it was not kept. Add the model without one, or on a machine that can.".into());
        }
        let room_for_it = |models: &[OwnModel]| {
            if models.len() >= MAX_OWN_MODELS {
                return Err(format!("Up to {MAX_OWN_MODELS} models of your own can be kept."));
            }
            if models.iter().any(|m| m.name.to_lowercase() == name.to_lowercase()) {
                return Err(format!("You already have a model called {name}."));
            }
            Ok(())
        };
        room_for_it(&self.read()?)?;
        // The keychain can take as long as it likes to answer: no other change waits behind it. A key whose model is then
        // not kept is taken back out.
        let sealed_key = match key {
            Some(k) => Some(self.secrets.seal(k).map_err(|_| "This machine could not protect the key, so it was not kept. Nothing was added.".to_owned())?),
            None => None,
        };
        let kept = (|| {
            let _one = self.changing()?;
            let mut models = self.read()?;
            room_for_it(&models)?;
            let added = OwnModel { own_id: (self.create_id)(), name: name.clone(), base_url, model, created_at: (self.now)(), sealed_key: sealed_key.clone(), chat_only };
            models.push(added.clone());
            self.write(&models)?;
            Ok(added.public())
        })();
        if let (Err(_), Some(sealed)) = (&kept, &sealed_key) {
            self.secrets.forget(sealed);
        }
        kept
    }

    pub fn set_chat_only(&self, own_id: &str, chat_only: bool) -> Result<PublicOwnModel, String> {
        let _one = self.changing()?;
        let mut models = self.read()?;
        let kept = models.iter_mut().find(|m| m.own_id == own_id).ok_or("That model is no longer kept.")?;
        kept.chat_only = chat_only;
        let public = kept.public();
        self.write(&models)?;
        Ok(public)
    }

    pub fn remove(&self, own_id: &str) -> Result<(), String> {
        let one = self.changing()?;
        let models = self.read()?;
        let (gone, kept): (Vec<OwnModel>, Vec<OwnModel>) = models.into_iter().partition(|m| m.own_id == own_id);
        self.write(&kept)?;
        drop(one);
        for model in gone {
            if let Some(sealed) = &model.sealed_key {
                self.secrets.forget(sealed);
            }
        }
        Ok(())
    }

    /// The provider a run on this route needs, its key opened; None for one no longer kept.
    pub fn provider_for(&self, route_model: &str) -> Result<Option<(String, Provider)>, String> {
        if !is_own_route_model(route_model) {
            return Ok(None);
        }
        let rest = &route_model[OWN_PREFIX.len()..];
        let own_id = rest.split('/').next().unwrap_or("");
        let Some(kept) = self.read()?.into_iter().find(|m| m.own_id == own_id) else { return Ok(None) };
        let api_key = match &kept.sealed_key {
            Some(sealed) => Some(self.secrets.open(sealed).map_err(|_| format!("The key kept for {} could not be opened, so nothing was started.", kept.name))?),
            None => None,
        };
        let prices = self.prices.as_ref().and_then(|list| list.price_at(&kept.base_url, &kept.model)).map(|price| Map::from_iter([(kept.model.clone(), price)]));
        Ok(Some((format!("{OWN_PREFIX}{}", kept.own_id), Provider { name: kept.name, base_url: kept.base_url, models: vec![kept.model], api_key, tool_calls: !kept.chat_only, prices })))
    }

    /// The models the picker offers under OpenCode, each by its own name, marked as yours.
    pub fn catalog(&self) -> Result<Vec<Value>, String> {
        Ok(self
            .read()?
            .iter()
            .map(|m| {
                let mut v = json!({"id": own_route_model(&m.own_id, &m.model), "runtime": "opencode", "displayName": m.name,
                    "description": format!("Your model \u{b7} {}{}", host_of(&m.base_url), if m.chat_only { " \u{b7} chat only" } else { "" }),
                    "supportedEfforts": [], "own": true});
                if m.chat_only {
                    v["chatOnly"] = json!(true);
                }
                v
            })
            .collect())
    }
}

/// An OpenCode provider id it can take.
fn provider_id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// OpenCode's config with each provider declared as `@ai-sdk/openai-compatible` (withOpenCodeProviders). The key goes
/// into the config, which goes into the run's environment, never its arguments; an endpoint that asks for no key is
/// sent a placeholder, which the SDK needs and the server ignores. A model that only chats turns every tool off.
pub fn with_opencode_providers(mut config: Value, providers: &[(String, Provider)]) -> Result<Value, String> {
    if providers.is_empty() {
        return Ok(config);
    }
    let mut declared = Map::new();
    for (id, p) in providers {
        if !provider_id_ok(id) {
            return Err(format!("\"{id}\" is not a provider id OpenCode can take"));
        }
        let lower = p.base_url.to_ascii_lowercase();
        if !(lower.starts_with("http://") || lower.starts_with("https://")) || p.base_url.contains(char::is_whitespace) {
            return Err(format!("{}'s address is not an http(s) address", p.name));
        }
        let models: Map<String, Value> = p
            .models
            .iter()
            .map(|m| {
                let mut declared = json!({"name": m});
                if let Some(price) = p.prices.as_ref().and_then(|prices| prices.get(m)) {
                    declared["cost"] = price.clone();
                }
                (m.clone(), declared)
            })
            .collect();
        declared.insert(id.clone(), json!({"npm": "@ai-sdk/openai-compatible", "name": p.name, "options": {"baseURL": p.base_url, "apiKey": p.api_key.clone().unwrap_or_else(|| "not-needed".into())}, "models": models}));
    }
    if !config.is_object() {
        config = json!({});
    }
    let provider = config["provider"].as_object().cloned().unwrap_or_default();
    let mut merged = provider;
    merged.extend(declared);
    config["provider"] = Value::Object(merged);
    // A chat-only model gets no tool at all; whatever else `tools` said stays (OpenCode's own question tool stays off).
    if providers.iter().any(|(_, p)| !p.tool_calls) {
        if !config["tools"].is_object() {
            config["tools"] = json!({});
        }
        config["tools"]["*"] = json!(false);
    }
    Ok(config)
}

/// This Mac's keychain, through Apple's own `security` tool: an item it makes trusts it, so reading one back asks for
/// nothing, and the key travels on its standard input, never in its arguments.
pub struct MacKeychain;

const KEYCHAIN_SERVICE: &str = "Locust Native: your own models";

static KEYCHAIN_OFF: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A headless window (a snapshot, a video, a script) reads no key from this Mac's keychain.
pub fn keep_away_from_the_keychain() {
    KEYCHAIN_OFF.store(true, std::sync::atomic::Ordering::Relaxed);
}

impl SecretBox for MacKeychain {
    fn available(&self) -> bool {
        // Never the person's own keychain from a test run or a headless one. The engine's own tests are cfg(test), but
        // the window's tests link this crate without it, and on 28 Nov a gate's window tests asked the real keychain,
        // prompt after prompt on the person's screen. The isolated test runner sets LOCUST_TEST_ROOT for every test
        // binary; a headless window calls keep_away_from_the_keychain.
        cfg!(target_os = "macos")
            && !cfg!(test)
            && std::env::var_os("LOCUST_TEST_ROOT").is_none()
            && !KEYCHAIN_OFF.load(std::sync::atomic::Ordering::Relaxed)
    }
    fn seal(&self, text: &str) -> Result<String, String> {
        use std::io::Write;
        if !self.available() {
            return Err("No keychain here.".into());
        }
        let account = format!("key-{:x}", crate::invariants::unique_nanos());
        let quoted = format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""));
        let mut child = std::process::Command::new("/usr/bin/security")
            .arg("-i")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        let line = format!("add-generic-password -U -s \"{KEYCHAIN_SERVICE}\" -a \"{account}\" -w {quoted}\n");
        child.stdin.take().ok_or("no input")?.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
        let status = child.wait().map_err(|e| e.to_string())?;
        if !status.success() {
            return Err("The keychain did not keep it.".into());
        }
        Ok(format!("keychain:{account}"))
    }
    fn open(&self, sealed: &str) -> Result<String, String> {
        if !self.available() {
            return Err("No keychain here.".into());
        }
        let account = sealed.strip_prefix("keychain:").ok_or("Not a keychain item.")?;
        let out = std::process::Command::new("/usr/bin/security")
            .args(["find-generic-password", "-s", KEYCHAIN_SERVICE, "-a", account, "-w"])
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err("The keychain does not have it.".into());
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim_end_matches('\n').to_owned())
    }
    fn forget(&self, sealed: &str) {
        if let (true, Some(account)) = (self.available(), sealed.strip_prefix("keychain:")) {
            let _ = std::process::Command::new("/usr/bin/security").args(["delete-generic-password", "-s", KEYCHAIN_SERVICE, "-a", account]).output();
        }
    }
}

static SECRETS: Mutex<Option<Arc<dyn SecretBox>>> = Mutex::new(None);

thread_local! {
    /// The stand-in the test running on this thread put in. `cargo test` runs every test in one process, each on its
    /// own thread: a test reads its own stand-in here, whichever stand-in another test put in the process-wide slot since.
    static THIS_THREADS: std::cell::RefCell<Option<Arc<dyn SecretBox>>> = const { std::cell::RefCell::new(None) };
}

fn this_threads() -> Option<Arc<dyn SecretBox>> {
    THIS_THREADS.with(|own| own.borrow().clone())
}

/// The box this process keeps keys with: this Mac's keychain, unless a test put its own in. A thread that put one in
/// reads its own; any other thread (a run's or a window's worker) reads the one put in last.
pub fn secrets() -> Arc<dyn SecretBox> {
    this_threads()
        .or_else(|| SECRETS.lock().unwrap_or_else(|e| e.into_inner()).clone())
        .unwrap_or_else(|| Arc::new(MacKeychain))
}

/// Whether a stand-in has been put in place of the keychain (the window's tests refuse the real one without it).
pub fn has_stand_in() -> bool {
    this_threads().is_some() || SECRETS.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

/// A box that protects nothing, so keeps no key: what a test gets without a stand-in of its own.
pub struct NoBox;
impl SecretBox for NoBox {
    fn available(&self) -> bool {
        false
    }
    fn seal(&self, _: &str) -> Result<String, String> {
        Err("No box.".into())
    }
    fn open(&self, _: &str) -> Result<String, String> {
        Err("No box.".into())
    }
}

/// Tests keep keys in a stand-in, never the real keychain: for the calling thread, and for the threads it starts.
pub fn use_secrets(secrets: Arc<dyn SecretBox>) {
    THIS_THREADS.with(|own| *own.borrow_mut() = Some(secrets.clone()));
    *SECRETS.lock().unwrap_or_else(|e| e.into_inner()) = Some(secrets);
}

/// The models of your own kept in a native data folder, priced from OpenCode's list on this computer.
pub fn for_store(store: &crate::store::Store) -> OwnModels {
    OwnModels::new(store.root(), secrets()).with_prices(opencode_prices())
}

// A MODEL OF YOUR OWN, PRICED AS ITS PROVIDER LISTS IT (Electron `main/listed-prices.ts`, 0.810).
//
// OpenCode prices the models it knows from models.dev's list, which it keeps on this computer and refreshes as it runs;
// a model of your own at that provider's own address, under the id that provider lists, is the same model at the same
// price. So OpenCode is told that price, and reports dollars for it as it does for its own.
//
// Only an exact match is priced: the provider whose own address the model is served from, and the id it lists there. A
// gateway, a reseller's copy or a server of your own is not, and two providers at one address that price a model
// differently (a plan beside a pay-as-you-go account) price it not at all.

/// Providers OpenCode reaches through an SDK of their own, so the list gives no address for them: each one's
/// OpenAI-compatible address, by host.
const OWN_ADDRESS: &[(&str, &str)] = &[
    ("api.anthropic.com", "anthropic"),
    ("api.openai.com", "openai"),
    ("generativelanguage.googleapis.com", "google"),
    ("api.x.ai", "xai"),
    ("api.mistral.ai", "mistral"),
    ("api.groq.com", "groq"),
    ("api.together.xyz", "togetherai"),
    ("api.cerebras.ai", "cerebras"),
];

/// Where OpenCode keeps the list: its cache folder, which it finds as XDG says.
pub fn opencode_price_list_path(xdg_cache_home: Option<&str>, home: &Path) -> PathBuf {
    match xdg_cache_home.filter(|c| !c.is_empty()) {
        Some(cache) => Path::new(cache).join("opencode").join("models.json"),
        None => home.join(".cache").join("opencode").join("models.json"),
    }
}

/// A price figure: a number (JSON's are finite) of no less than nothing, kept as the list wrote it.
fn price_figure(value: &Value) -> Option<Value> {
    value.as_f64().filter(|n| *n >= 0.0).map(|_| value.clone())
}

/// The cache prices beside a whole price's input and output.
fn price_parts(from: &Value, into: &mut Map<String, Value>) {
    for part in ["cache_read", "cache_write"] {
        if let Some(n) = price_figure(&from[part]) {
            into.insert(part.into(), n);
        }
    }
}

/// The input and output a price must have, or None.
fn price_base(value: &Value) -> Option<Map<String, Value>> {
    let (input, output) = (price_figure(&value["input"])?, price_figure(&value["output"])?);
    let mut price = Map::from_iter([("input".to_owned(), input), ("output".to_owned(), output)]);
    price_parts(value, &mut price);
    Some(price)
}

/// A price in the shape OpenCode's config takes, or None for one that is not a whole price.
fn price_of(value: &Value) -> Option<Value> {
    let mut price = price_base(value)?;
    let tiers: Vec<Value> = value["tiers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tier| {
            let size = price_figure(&tier["tier"]["size"]).filter(|_| tier["tier"]["type"] == "context")?;
            let mut kept = price_base(tier)?;
            kept.insert("tier".into(), json!({"type": "context", "size": size}));
            Some(Value::Object(kept))
        })
        .collect();
    if !tiers.is_empty() {
        price.insert("tiers".into(), Value::Array(tiers));
    }
    if let Some(over) = price_base(&value["context_over_200k"]) {
        price.insert("context_over_200k".into(), Value::Object(over));
    }
    Some(Value::Object(price))
}

/// An address as it is compared: host in lower case (its port with it), path without its last slash.
fn address_of(value: &str) -> Option<(String, String)> {
    let url = url::Url::parse(value).ok()?;
    // The url crate keeps a host in lower case already, and a port only when it is not the scheme's own.
    let host = match url.port() {
        Some(port) => format!("{}:{port}", url.host_str()?),
        None => url.host_str()?.to_owned(),
    };
    let whole = format!("{host}{}", url.path().trim_end_matches('/'));
    Some((host, whole))
}

/// The listed price of `model` at `base_url`, from OpenCode's copy of the list; None unless exactly one price is listed
/// for it there. A provider whose own address is `base_url` itself is asked first, so a plan and an account that share
/// a host are told apart by their paths.
pub fn listed_price(list: &Value, base_url: &str, model: &str) -> Option<Value> {
    let (asked_host, asked_whole) = address_of(base_url)?;
    let providers = list.as_object()?;
    let mut exact = vec![];
    let mut same_host = vec![];
    for (id, provider) in providers {
        let listed = provider["api"].as_str().and_then(address_of);
        if listed.as_ref().is_some_and(|(_, whole)| *whole == asked_whole) {
            exact.push(provider);
        } else if listed.as_ref().is_some_and(|(host, _)| *host == asked_host) || OWN_ADDRESS.iter().any(|(host, own)| *host == asked_host && own == id) {
            same_host.push(provider);
        }
    }
    let prices_at = |at: &[&Value]| -> Vec<Value> { at.iter().filter_map(|provider| price_of(&provider["models"][model]["cost"])).collect() };
    let exact_prices = prices_at(&exact);
    let found = if exact_prices.is_empty() { prices_at(&same_host) } else { exact_prices };
    let first = found.first()?;
    found.iter().all(|price| price == first).then(|| first.clone())
}

/// OpenCode's list, read when a run of your own model starts and kept while the file is unchanged: it is some
/// megabytes, and OpenCode rewrites it when it refreshes. No list (OpenCode never run, or run offline) is no price, and
/// the run reports tokens as it did before.
pub struct PriceList {
    path: PathBuf,
    read_text: Box<dyn Fn(&Path) -> Result<String, String> + Send + Sync>,
    modified_at: Box<dyn Fn(&Path) -> Result<u128, String> + Send + Sync>,
    held: Mutex<Option<(u128, Value)>>,
}

impl PriceList {
    pub fn new(path: PathBuf) -> Self {
        Self::with(
            path,
            Box::new(|path| std::fs::read_to_string(path).map_err(|e| e.to_string())),
            Box::new(|path| {
                let at = std::fs::metadata(path).and_then(|m| m.modified()).map_err(|e| e.to_string())?;
                Ok(at.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0))
            }),
        )
    }

    pub fn with(path: PathBuf, read_text: Box<dyn Fn(&Path) -> Result<String, String> + Send + Sync>, modified_at: Box<dyn Fn(&Path) -> Result<u128, String> + Send + Sync>) -> Self {
        Self { path, read_text, modified_at, held: Mutex::new(None) }
    }

    /// The listed price of a model at an address; None when it is not listed, or the list cannot be read.
    pub fn price_at(&self, base_url: &str, model: &str) -> Option<Value> {
        let at = (self.modified_at)(&self.path).ok()?;
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        if held.as_ref().map(|(seen, _)| *seen) != Some(at) {
            let list = serde_json::from_str::<Value>(&(self.read_text)(&self.path).ok()?).ok()?;
            *held = Some((at, list));
        }
        listed_price(&held.as_ref()?.1, base_url, model)
    }
}

static PRICES: std::sync::OnceLock<Arc<PriceList>> = std::sync::OnceLock::new();

/// The one copy of OpenCode's list this process keeps.
pub fn opencode_prices() -> Arc<PriceList> {
    PRICES
        .get_or_init(|| {
            let home = crate::home_folder::path().unwrap_or_default();
            Arc::new(PriceList::new(opencode_price_list_path(std::env::var("XDG_CACHE_HOME").ok().as_deref(), &home)))
        })
        .clone()
}

/// A run's OpenCode config with the provider its own model needs, in the command's environment (never its arguments).
pub fn add_provider_env(command: &mut std::process::Command, store: &crate::store::Store, model: &str) -> Result<(), String> {
    let Some(provider) = for_store(store).provider_for(model)? else {
        return Err("That model is no longer in Your own models. Choose another model for this teammate. Nothing was started.".into());
    };
    let current = command
        .get_envs()
        .find(|(k, _)| *k == "OPENCODE_CONFIG_CONTENT")
        .and_then(|(_, v)| v)
        .and_then(|v| serde_json::from_str::<Value>(&v.to_string_lossy()).ok())
        .unwrap_or_else(|| json!({}));
    let merged = with_opencode_providers(current, &[provider])?;
    command.env("OPENCODE_CONFIG_CONTENT", merged.to_string());
    Ok(())
}

#[cfg(test)]
#[path = "own_models_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "a_model_of_your_own_is_priced_as_listed_tests.rs"]
mod a_model_of_your_own_is_priced_as_listed_tests;

#[cfg(test)]
#[path = "own_model_provider_case_tests.rs"]
mod own_model_provider_case_tests;
