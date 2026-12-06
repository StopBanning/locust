//! The dialog's affirmative verb survives the real window-to-host request and does not change its reply.
use rune::{Env, FileDialogKind, FileDialogOptions, Runtime, el};
use std::path::PathBuf;

#[derive(Default)]
struct Choices {
    standard: bool,
    replies: Vec<Option<PathBuf>>,
}

#[test]
fn a_folder_chooser_can_name_the_affirmative_button_without_changing_what_it_returns() {
    let mut rt = Runtime::new(Choices::default(), |s, _| {
        let standard = s.standard;
        el().key("choose-folder").size(80.0, 26.0).on_press_tx(move |_: &mut Choices, tx| {
            let options = FileDialogOptions { title: "Choose a folder".into(), ..Default::default() };
            let options = if standard { options } else { options.accept_label("Work here") };
            tx.open_folder(options, |s: &mut Choices, reply, _| s.replies.push(reply.unwrap()));
        })
    }, (260.0, 90.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let press = |rt: &mut Runtime<Choices>| {
        let (x, y) = rt.find("choose-folder").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
    };
    press(&mut rt);
    assert_eq!(rt.file_dialog().map(|(kind, options)| (kind, options.accept_label.as_deref())),
        Some((FileDialogKind::Folder, Some("Work here"))));
    let path = PathBuf::from("/fixtures/Project");
    rt.resolve_file_dialog(Some(path.clone())).unwrap();
    rt.frame(0.016);
    assert_eq!(rt.state.replies, [Some(path.clone())]);
    rt.update(|s, _| s.standard = true);
    rt.frame(0.016);
    press(&mut rt);
    assert_eq!(rt.file_dialog().map(|(kind, options)| (kind, options.accept_label.as_deref())),
        Some((FileDialogKind::Folder, None)));
    rt.resolve_file_dialog(None).unwrap();
    rt.frame(0.016);
    assert_eq!(rt.state.replies, [Some(path), None]);
}
