//! The conversation's words are searched for links when they change, not at every look the window takes.
use super::*;

const PULL: &str = "https://github.com/acme/app/pull/12";

/// No program is run and nothing is asked of GitHub.
struct Nobody;
impl locust_core::folder_commit::Network for Nobody {
    fn run(&self, _: &str, _: &[String], _: &std::path::Path) -> Result<String, String> { Err("nobody".into()) }
}

fn searches() -> usize { LINK_SEARCHES.with(std::cell::Cell::get) }

#[test]
fn the_same_words_are_searched_once_and_new_words_again() {
    let mut s = State::default();
    crate::scenes::carry_on_scene(&mut s);
    s.pr.commits = Arc::new(locust_core::folder_commit::FolderCommits::new(Box::new(Nobody)));
    s.pr.link_reader = Arc::new(PullLinkReader::new(Arc::new(Nobody)));
    let look = |s: &mut State| { poll(s, &mut Tx::default()); };
    look(&mut s);
    let before = searches();
    look(&mut s);
    look(&mut s);
    assert_eq!(searches(), before, "nothing was said in between");
    assert!(s.pr.links_found.as_ref().is_some_and(|(_, pulls, _)| pulls.is_empty()));

    s.ledger.as_mut().unwrap().items.push(ledger::Item::User(format!("See {PULL} please")));
    look(&mut s);
    assert_eq!(searches(), before + 1);
    let found = |s: &State| s.pr.links_found.as_ref().unwrap().1.iter().map(|a| a.number).collect::<Vec<_>>();
    assert_eq!(found(&s), [12]);
    look(&mut s);
    assert_eq!((searches(), found(&s)), (before + 1, vec![12]), "kept, and still watched");

    s.ledger = None;
    look(&mut s);
    assert!(found(&s).is_empty(), "another page has none of them");
}

#[test]
fn a_same_length_reply_replacement_refreshes_the_link() {
    let mut s = State::default();
    crate::scenes::carry_on_scene(&mut s);
    s.pr.commits = Arc::new(FolderCommits::new(Box::new(Nobody)));
    s.pr.link_reader = Arc::new(PullLinkReader::new(Arc::new(Nobody)));
    s.ledger.as_mut().unwrap().items.push(ledger::Item::Assistant {
        item_id: "live-link".into(),
        text: PULL.into(),
        r#final: false,
    });
    poll(&mut s, &mut Tx::default());

    let Some(ledger::Item::Assistant { text, .. }) =
        s.ledger.as_mut().unwrap().items.last_mut() else { panic!("missing reply") };
    let address = text.as_ptr();
    text.clone_from(&PULL.replace("/12", "/13"));
    assert_eq!(text.as_ptr(), address);

    poll(&mut s, &mut Tx::default());
    let pulls = &s.pr.links_found.as_ref().unwrap().1;
    assert_eq!(pulls.iter().map(|pull| pull.number).collect::<Vec<_>>(), [13]);
}
