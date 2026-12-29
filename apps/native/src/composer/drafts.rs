//! Window-local conversation drafts; the queue alone survives a restart.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock, Weak};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct BoxDraft {
    pub words: String,
    pub files: Vec<String>,
    pub why: Option<String>,
}

#[derive(Debug, Default)]
struct Saved {
    words: String,
    files: Vec<String>,
    returned_files: Vec<String>,
    copied: Vec<(std::path::PathBuf,String)>,
    why: Option<String>,
}

/// Address captured before an asynchronous fill. A fresh draft can gain its
/// conversation id while the work is outstanding, without reusing its identity.
#[derive(Clone, Debug)]
pub(crate) struct DraftTarget {
    key: String,
    starting: Option<Arc<OnceLock<String>>>,
}

impl PartialEq for DraftTarget {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key && match (&self.starting, &other.starting) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}
impl Eq for DraftTarget {}

#[derive(Default, Debug)]
pub struct Drafts {
    map: HashMap<String, Saved>,
    tags: HashMap<String, Vec<String>>,
    current: Option<String>,
    starting: HashMap<String, Weak<OnceLock<String>>>,
    /// Refused first sends whose box a later first send is using. Both use the same `pending:` key, so
    /// they stay out of `map`: `promote` clears that key when the later send is accepted.
    held: HashMap<String, BoxDraft>,
}

/// Electron boxDrafts.ts:135–139 and Composer.tsx arrival: stable set union.
pub(crate) fn add_unique_files(files: &mut Vec<String>, incoming: impl IntoIterator<Item = String>) {
    for file in incoming {
        if !files.contains(&file) {
            files.push(file);
        }
    }
}

impl Drafts {
    pub(crate) fn destination(&mut self, key: String) -> DraftTarget {
        let starting = if key.starts_with("pending:") {
            // The in-flight users own the alias; the window only needs a weak
            // reference while this pending slot can still take its real id.
            self.starting.retain(|_, identity| identity.strong_count() != 0);
            let identity = self.starting.get(&key).and_then(Weak::upgrade).unwrap_or_else(|| {
                let identity = Arc::new(OnceLock::new());
                self.starting.insert(key.clone(), Arc::downgrade(&identity));
                identity
            });
            Some(identity)
        } else {
            None
        };
        DraftTarget { key, starting }
    }

    pub(crate) fn resolved(&self, target: &DraftTarget) -> String {
        target.starting.as_deref().and_then(OnceLock::get).unwrap_or(&target.key).clone()
    }

    /// A known first-send acknowledgement is a rename, not navigation.
    /// Never infer it merely from the spelling of the previous key.
    pub(crate) fn promote(&mut self, from: &str, to: &str) {
        if from == to { return; }
        if let Some(identity) = self.starting.remove(from).and_then(|w| w.upgrade()) {
            let _ = identity.set(to.to_owned());
        }
        // The current box already has its words/files. Remove any stale saved copy
        // so coming back to Home can't revive the just-promoted draft.
        if let Some(old)=self.map.remove(from) {
            let saved=self.map.entry(to.to_owned()).or_default();
            for receipt in old.copied {
                if !saved.copied.contains(&receipt) { saved.copied.push(receipt); }
            }
        }
        if let Some(tags) = self.tags.remove(from) { self.return_tags(to, tags); }
        self.current = Some(to.to_owned());
    }

    /// Tags belong to the draft, including tags handed back by Compare.
    pub(crate) fn switch_tags(&mut self, previous: Option<&str>, next: Option<&str>, tags: &mut Vec<String>) {
        if previous == next { return; }
        let departing = std::mem::take(tags);
        if let Some(key) = previous {
            if !departing.is_empty() { self.tags.insert(key.to_owned(), departing); }
        }
        *tags = next.and_then(|key| self.tags.remove(key)).unwrap_or_default();
    }

    pub(crate) fn return_tags(&mut self, key: &str, tags: Vec<String>) {
        if !tags.is_empty() {
            add_unique_files(self.tags.entry(key.to_owned()).or_default(), tags);
        }
    }

    pub(crate) fn current(&self) -> Option<String> { self.current.clone() }

    /// boxDrafts.ts:109–140. Save the departing text AND its attached files;
    /// reopening takes any pending handback once and never inherits a neighbor.
    pub(crate) fn switch_box(&mut self, previous: Option<String>, next: Option<String>,
        words: &str, files: &[String]) -> Option<BoxDraft>
    {
        self.current = next.clone();
        if previous == next { return None; }
        if let Some(key) = previous {
            let saved = self.map.entry(key.clone()).or_default();
            saved.words = if words.trim().is_empty() { String::new() } else { words.to_owned() };
            saved.files = files.to_vec();
            saved.copied.retain(|(_,path)|files.contains(path)||saved.returned_files.contains(path));
            if saved.words.is_empty() && saved.files.is_empty() && saved.returned_files.is_empty() && saved.why.is_none() {
                self.map.remove(&key);
            }
        }
        Some(next.map_or_else(BoxDraft::default, |key| {
            let saved = self.map.entry(key).or_default();
            let mut files = saved.files.clone();
            add_unique_files(&mut files, std::mem::take(&mut saved.returned_files));
            BoxDraft { words: saved.words.clone(), files, why: saved.why.take() }
        }))
    }

    /// Finished issue/command fill replaces the old draft packet, not the live
    /// box of whichever conversation happens to be on screen.
    pub(crate) fn fill_at(&mut self, key: &str, words: String, files: Vec<String>) {
        let saved = self.map.entry(key.to_owned()).or_default();
        saved.words = if words.trim().is_empty() { String::new() } else { words };
        saved.files = files;
        saved.returned_files.clear();
        saved.copied.retain(|(_,path)|saved.files.contains(path));
    }

    /// A task accepted while its box is elsewhere consumes only the
    /// submitted packet, never a newer edit or a pending handback.
    pub(crate) fn consume_exact(&mut self, key: &str, words: &str, files: &[String]) -> bool {
        let Some(saved) = self.map.get_mut(key) else { return false };
        if saved.words != words || saved.files.as_slice() != files || !saved.returned_files.is_empty() {
            return false;
        }
        saved.words.clear();
        saved.files.clear();
        saved.copied.clear();
        true
    }

    /// A copy fact is scoped to the same draft and project as the pick.
    pub(crate) fn copied_in(&self,key:&str,folder:&std::path::Path,path:&str)->bool {
        self.map.get(key).is_some_and(|saved|saved.copied.iter().any(|(root,file)|root==folder&&file==path))
    }

    pub(crate) fn mark_copy(&mut self,key:&str,folder:std::path::PathBuf,path:String) {
        let saved=self.map.entry(key.to_owned()).or_default();
        let fact=(folder,path);
        if !saved.copied.contains(&fact) { saved.copied.push(fact); }
    }

    pub(crate) fn forget_copy(&mut self,key:&str,path:&str) {
        if let Some(saved)=self.map.get_mut(key) { saved.copied.retain(|(_,file)|file!=path); }
    }

    /// Refused sends preserve newer unsent files and words. A reason and the
    /// returned files are consumed together on the conversation's next arrival.
    pub(crate) fn return_to(&mut self, key: &str, words: &str, files: &[String], why: Option<&str>) {
        let saved = self.map.entry(key.to_owned()).or_default();
        if !words.is_empty() { saved.words = Self::restored_text(words, &saved.words); }
        add_unique_files(&mut saved.returned_files, files.iter().cloned());
        if let Some(why) = why { saved.why = Some(why.to_owned()); }
    }

    /// Electron boxDrafts.ts:142–155 (`handBack` answering 'kept') while a later start from the same place
    /// is on screen. Kept until `take_held`, whatever becomes of that later start.
    pub(crate) fn hold(&mut self, key: &str, words: &str, files: &[String], why: &str) {
        let held = self.held.entry(key.to_owned()).or_default();
        held.words = Self::restored_text(words, &held.words);
        add_unique_files(&mut held.files, files.iter().cloned());
        held.why = Some(why.to_owned());
    }

    pub(crate) fn holds_any(&self) -> bool { !self.held.is_empty() }

    pub(crate) fn take_held(&mut self, key: &str) -> Option<BoxDraft> { self.held.remove(key) }

    // Text-only probes predating attachment ownership. Product navigation uses
    // switch_box with explicit origin; only a confirmed launch calls promote.
    #[cfg(test)]
    pub fn switch(&mut self, next: Option<String>, value_now: &str) -> String {
        if let Some(from) = self.current().filter(|key| key.starts_with("pending:"))
            && let Some(to) = next.as_deref() && from != to
        {
            self.promote(&from, to);
            return value_now.to_owned();
        }
        self.switch_box(self.current(), next, value_now, &[]).map_or_else(|| value_now.to_owned(), |d| d.words)
    }

    #[cfg(test)]
    pub fn get(&self, key: &str) -> Option<&str> {
        self.map.get(key).map(|draft| draft.words.as_str()).filter(|words| !words.is_empty())
    }

    pub(crate) fn restored_text(message: &str, current: &str) -> String {
        // Electron boxDrafts.ts:65–69: trim only to test for an empty newer draft,
        // and never insert a separator without words on both sides. JS considers a
        // BOM whitespace, but not the NEL character (which Rust's trim drops).
        if current.trim_matches(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}').is_empty() {
            message.to_owned()
        } else if message.is_empty() {
            current.to_owned()
        } else {
            format!("{message}\n\n{current}")
        }
    }

}

/// Draft key for the open conversation (Electron: root/mission id, else `"new"`).
pub fn draft_key(conversation_id: Option<&str>, teammate_id: &str) -> String {
    match conversation_id {
        Some(id) if !id.is_empty() => id.to_owned(),
        _ => format!("pending:{teammate_id}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job234_copy_receipt_follows_only_its_own_draft_and_project() {
        let mut d=Drafts::default();
        let folder=std::path::PathBuf::from("one-project");
        let other=std::path::PathBuf::from("other-project");
        let name=".locust/attachments/fixture.txt";
        d.switch_box(None,Some("pending:one".into()),"", &[]);
        d.mark_copy("pending:one",folder.clone(),name.into());
        assert!(!d.copied_in("pending:two",&folder,name));
        assert!(!d.copied_in("pending:one",&other,name));
        d.promote("pending:one","m_one");
        assert!(d.copied_in("m_one",&folder,name));
        assert!(!d.copied_in("pending:one",&folder,name));
        d.switch_box(Some("m_one".into()),Some("m_two".into()),"", &[name.into()]);
        assert!(!d.copied_in("m_two",&folder,name));
        d.switch_box(Some("m_two".into()),Some("m_one".into()),"", &[]);
        assert!(d.copied_in("m_one",&folder,name));
        d.forget_copy("m_one",name);
        assert!(!d.copied_in("m_one",&folder,name));
    }

    #[test]
    fn switching_keeps_per_key_text() {
        let mut d = Drafts::default();
        assert_eq!(d.switch(Some("a".into()), ""), "");
        assert_eq!(d.switch(Some("b".into()), "hello a"), "");
        assert_eq!(d.switch(Some("a".into()), "hello b"), "hello a");
        assert_eq!(d.switch(Some("b".into()), "changed a"), "hello b");
    }

    #[test]
    fn pending_keeps_box_when_id_arrives() {
        let mut d = Drafts::default();
        assert_eq!(d.switch(Some("pending:codec".into()), ""), "");
        let kept = d.switch(Some("real-id".into()), "still typing");
        assert_eq!(kept, "still typing");
    }

    #[test]
    fn empty_clears_stored() {
        let mut d = Drafts::default();
        d.switch(Some("a".into()), "");
        d.switch(Some("b".into()), "kept for a");
        assert_eq!(d.switch(Some("a".into()), "x"), "kept for a");
        // Clearing the box for `a`, then leaving, removes that draft.
        d.switch(Some("b".into()), "");
        assert_eq!(d.get("a"), None);
        assert_eq!(d.switch(Some("a".into()), "still on b"), "");
    }

    #[test]
    fn draft_key_pending_without_conversation() {
        assert_eq!(draft_key(None, "codec"), "pending:codec");
        assert_eq!(draft_key(Some("m1"), "codec"), "m1");
    }
}
