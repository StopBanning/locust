//! The composer's footer menus as Electron opens them (Composer.tsx, RoutePicker.tsx; shell.css `.lc-menu*`,
//! `.lc-picker*`): each over its own chip, out of the flow, so the message box and the thread never move. Electron has no
//! test of where they open, so each test measures what the drawn menu does against the rule it reads from shell.css,
//! tokens.css or the component.
use super::*;
use rune::{Env, Runtime};

const SHELL_CSS: &str = include_str!("../../../desktop/src/renderer/src/shell.css");
const TOKENS_CSS: &str = include_str!("../../../desktop/src/renderer/src/tokens.css");
const COMPOSER_TSX: &str = include_str!("../../../desktop/src/renderer/src/components/Composer.tsx");

/// The LAST rule of `selector` in shell.css, the one the cascade keeps.
fn rule(selector: &str) -> &'static str {
    let at = SHELL_CSS.rfind(&format!("\n{selector} {{")).unwrap_or_else(|| panic!("shell.css has no {selector}"));
    let rest = &SHELL_CSS[at..];
    &rest[..rest.find('}').expect("a closed rule")]
}

fn value(selector: &str, property: &str) -> &'static str {
    let body = rule(selector);
    let line = body
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with(&format!("{property}:")))
        .unwrap_or_else(|| panic!("{selector} sets no {property}: {body}"));
    line[property.len() + 1..].trim().trim_end_matches(';')
}

/// A tokens.css length (`--lc-space-4: 8px`), dark theme's first.
fn token(name: &str) -> f32 {
    let key = format!("--lc-{name}:");
    let at = TOKENS_CSS.find(&key).unwrap_or_else(|| panic!("tokens.css has no {key}"));
    let rest = &TOKENS_CSS[at + key.len()..];
    rest[..rest.find("px").expect("px")].trim().parse().expect("a number")
}

/// One length as shell.css writes it: `306px`, `var(--lc-space-4)`, or the gap in `calc(100% + <length>)`.
fn length(written: &str) -> f32 {
    let written = written.trim();
    if let Some(inner) = written.strip_prefix("calc(100% + ").and_then(|w| w.strip_suffix(')')) {
        return length(inner);
    }
    if let Some(name) = written.strip_prefix("var(--lc-").and_then(|w| w.strip_suffix(')')) {
        return token(name);
    }
    written.strip_suffix("px").unwrap_or_else(|| panic!("a length: {written}")).parse().expect("a number")
}

/// Each length of a shorthand (`padding: 10px 12px` is [10, 12]).
fn lengths(selector: &str, property: &str) -> Vec<f32> {
    let written = value(selector, property);
    let mut out = Vec::new();
    let mut depth = 0;
    let mut word = String::new();
    for c in written.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ' ' if depth == 0 => {
                if !word.is_empty() {
                    out.push(length(&word));
                }
                word.clear();
                continue;
            }
            _ => {}
        }
        word.push(c);
    }
    if !word.is_empty() {
        out.push(length(&word));
    }
    out
}

fn near(got: f32, want: f32, what: &str) {
    assert!((got - want).abs() <= 0.5, "{what}: {got} where Electron's rule gives {want}");
}

/// The thread-next conversation with `open` setting one menu, drawn dark and 1200 wide.
fn drawn(open: fn(&mut State)) -> Vec<rune::ElementInfo> {
    drawn_at(open, 1200.0)
}

fn drawn_at(open: fn(&mut State), width: f32) -> Vec<rune::ElementInfo> {
    let mut s = State::default();
    open(&mut s);
    let mut rt = Runtime::new(s, crate::view, (width, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.05);
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

fn find<'a>(all: &'a [rune::ElementInfo], key: &str) -> &'a rune::ElementInfo {
    all.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("nothing keyed {key}"))
}

fn words<'a>(all: &'a [rune::ElementInfo], said: &str) -> &'a rune::ElementInfo {
    all.iter().find(|e| e.text.as_deref() == Some(said)).unwrap_or_else(|| panic!("no words {said:?}"))
}

/// The thread's and the message box's place, which no menu may move.
fn still(all: &[rune::ElementInfo]) -> [f32; 4] {
    find(all, "composer-box").rect
}

#[test]
fn the_mode_menu_opens_over_its_chip_from_its_left_edge_306_wide_and_moves_nothing() {
    let all = drawn(crate::scenes::menu_mode_scene);
    let (menu, chip) = (find(&all, "mode-menu").rect, find(&all, "mode-chip").rect);
    near(menu[2], length(value(".lc-menu", "width")), "the menu's width");
    near(menu[0], chip[0], "the menu's left edge, at its chip's (left: 0)");
    near(menu[1] + menu[3], chip[1] - length(value(".lc-menu", "bottom")), "the menu's foot, over its chip");
    assert_eq!(still(&all), still(&drawn(crate::scenes::thread_next_scene)), "the message box stays where it was");
}

#[test]
fn a_menu_item_sets_its_words_in_by_its_padding_and_ticks_the_chosen_mode() {
    let all = drawn(crate::scenes::menu_mode_scene);
    let item = find(&all, "mode-ask").rect;
    let pad = lengths(".lc-menu__item", "padding");
    // The item's own "Ask", not the footer chip's.
    let name = all
        .iter()
        .find(|e| e.text.as_deref() == Some("Ask") && e.rect[1] >= item[1] && e.rect[1] < item[1] + item[3])
        .expect("the item's name")
        .rect;
    near(name[0], item[0] + pad[1], "the name's left edge");
    near(name[1], item[1] + pad[0], "the name's top");
    let menu = find(&all, "mode-menu").rect;
    near(item[2], menu[2] - 2.0, "an item spans the menu inside its edge");
    near(item[0], menu[0] + 1.0, "an item starts inside the menu's edge, no inset of its own");
    let ask_prefix = format!("{}/", find(&all, "mode-ask").path);
    let ask_ticks: Vec<_> = all.iter().filter(|e| e.path.starts_with(&ask_prefix) && e.role == "icon").collect();
    assert_eq!(ask_ticks.len(), 1, "the chosen mode carries its check");
    near(ask_ticks[0].rect[2], 13.0, "the check size");
    let other_prefix = format!("{}/", find(&all, "mode-accept-edits").path);
    assert!(
        !all.iter().any(|e| e.path.starts_with(&other_prefix) && e.role == "icon"),
        "an unchosen mode carries no check"
    );
}

#[test]
fn the_folder_menu_is_360_wide_over_the_folder_chip_with_electrons_two_rows() {
    let all = drawn(crate::scenes::menu_folder_scene);
    let (menu, chip) = (find(&all, "folder-menu").rect, find(&all, "folder-chip").rect);
    near(menu[2], length(value(".lc-menu--folders", "width")), "the folder menu's width");
    near(menu[0], chip[0], "its left edge, at the folder chip's");
    near(menu[1] + menu[3], chip[1] - length(value(".lc-menu", "bottom")), "its foot, over the chip");
    for said in ["Add a reference...", "Read another folder or GitHub repository", "Choose a folder..."] {
        assert!(COMPOSER_TSX.contains(said), "Composer.tsx says {said:?}");
        words(&all, said);
    }
    let (add, choose) = (find(&all, "folder-menu-reference").rect, find(&all, "folder-menu-choose").rect);
    assert!(add[1] < choose[1], "Add a reference comes first, Choose a folder last");
    assert_eq!(still(&all), still(&drawn(crate::scenes::thread_next_scene)), "the message box stays where it was");
}

#[test]
fn the_model_picker_opens_420_wide_10_over_the_model_chip_from_its_right_edge() {
    // Wide enough that the thread's column stops short of the window's edge: at 1200 the chip ends 8 from it, where a
    // card from the chip's left edge is pushed back too, and both rules draw the same picture.
    let all = drawn_at(crate::scenes::menu_model_scene, 1800.0);
    let window_edge = 1800.0 - 8.0;
    let chip_right = find(&all, "model-chip").rect;
    assert!(chip_right[0] + chip_right[2] < window_edge - 40.0, "the chip sits clear of the window's edge: {chip_right:?}");
    let (card, chip) = (find(&all, "model-picker").rect, find(&all, "model-chip").rect);
    near(card[2], length(value(".lc-picker", "width")), "the picker's width");
    near(card[0] + card[2], chip[0] + chip[2], "its right edge, at the chip's (right: 0)");
    near(card[1] + card[3], chip[1] - length(value(".lc-picker", "bottom")), "its foot, 10 over the chip");
    assert_eq!(still(&all), still(&drawn_at(crate::scenes::thread_next_scene, 1800.0)), "the message box stays where it was");
}

#[test]
fn the_pickers_groups_and_rows_take_their_sizes_from_lc_picker() {
    let all = drawn(crate::scenes::menu_model_scene);
    let group = find(&all, "picker-group-codex");
    let head = all.iter().find(|e| e.text.as_deref() == Some("Codex CLI · your account")).expect("codex's group says whose account");
    assert_eq!(group.text, head.text);
    let caption = length(value(".lc-picker__group", "font-size"));
    let style = rune::TextStyle { size: caption, weight: value(".lc-picker__group", "font-weight").parse().unwrap(), line_height: 0.0, ..type_::BODY };
    // Drawn text widths land on whole points.
    let want = rune::text::advance("Codex CLI · your account", style);
    assert!((head.rect[2] - want).abs() <= 1.0, "the heading at the mono caption, 600: {} where {want}", head.rect[2]);
    // The heading's top: the list's padding (`.lc-picker__list`), the group's own top padding, after the head.
    let list = find(&all, "model-menu").rect;
    let first = all
        .iter()
        .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("picker-group-") && !k.starts_with("picker-group-mark")))
        .map(|e| e.rect[1])
        .fold(f32::MAX, f32::min);
    let top = length(value(".lc-picker__list", "padding")) + lengths(".lc-picker__group", "padding")[0];
    assert!(first >= list[1] + top - 0.5, "the first heading sits {top} into the list: {first} vs {}", list[1]);
}

// case: RoutePicker.tsx `group`: `${displayName} · your account`, but the free starter, Kilo and Apple bare
#[test]
fn a_group_on_the_persons_own_sign_in_says_your_account_but_the_free_ones() {
    assert_eq!(own_group_name("codex", "Codex CLI"), "Codex CLI · your account");
    assert_eq!(own_group_name("antigravity", "Antigravity"), "Antigravity · your account");
    for bare in [locust_core::connectors_off::FREE_START_RUNTIME, "kilo", "apple"] {
        assert_eq!(own_group_name(bare, "Name"), "Name", "{bare}");
    }
}

#[test]
fn the_picker_lists_routes_and_nothing_before_them() {
    let all = drawn(crate::scenes::menu_model_scene);
    let list_prefix = format!("{}/", find(&all, "model-menu").path);
    assert!(find(&all, "model-codex-account-default").path.starts_with(&list_prefix), "the picker lists routes");
    let first_text = all
        .iter()
        .filter(|e| e.path.starts_with(&list_prefix) && e.text.is_some())
        .min_by(|a, b| a.rect[1].total_cmp(&b.rect[1]))
        .expect("the picker draws route groups");
    assert!(
        first_text.key.as_deref().is_some_and(|k| k.starts_with("picker-group-") && !k.starts_with("picker-group-mark")),
        "RoutePicker.tsx has no row before the routes, found {:?} ({:?})",
        first_text.key,
        first_text.text
    );
    assert!(!all.iter().any(|e| e.text.as_deref() == Some("Teammate’s own")), "RoutePicker.tsx has no row before the routes");
}

// Composer.tsx:765–775,1486–1499: the selected slash row scrolls into
// view and its arrows wrap in both directions, while the box owns keys.
#[test]
fn the_slash_rows_the_arrows_reach_are_fully_visible_in_both_wrap_directions() {
    let mut s = State::default();
    crate::composer_slash_scene(&mut s);
    // Composer.tsx:2094–2125: the long list also contains the person's own
    // commands. The newly taller 384px menu must still overflow this fixture.
    s.own_commands.listed = (0..18).map(|i| locust_core::own_commands::StoredCommand {
        name: format!("fixture-{i}"), description: Some("A local fixture command".into()),
        teammate: None, mode: None, body: "Fixture".into(), source: locust_core::own_commands::Source::Global,
    }).collect();
    let names: Vec<_> = crate::composer_wiring::slash_choices_now(&s).iter().map(|command| {
        match &command.hint {
            Some(hint) => format!("/{} {hint}", command.name),
            None => format!("/{}", command.name),
        }
    }).collect();
    assert!(names.len() > 5, "the witness needs a long real menu");
    let mut rt = Runtime::new(s, crate::view, (1500.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let (x,y) = rt.find("composer").expect("the actual textarea");
    rt.pointer_down(x,y);
    rt.pointer_up(x,y);
    rt.frame(0.016);
    fn row(rt: &Runtime<State>, name: &str) -> rune::ElementInfo {
        let prefix = format!("{name} — ");
        rt.elements().into_iter().find(|e| !e.exiting && e.role == "option"
            && e.help.as_deref().is_some_and(|help| help.starts_with(&prefix)))
            .unwrap_or_else(|| panic!("missing actual option and full title for {name}"))
    }
    fn visible(rt: &Runtime<State>, name: &str) {
        let row = row(rt, name);
        assert!(row.visible[3] + 0.75 >= row.rect[3], "{name} row is clipped: {:?} vs {:?}", row.visible, row.rect);
    }
    fn arrow(rt: &mut Runtime<State>, key: Key) {
        rt.key(KeyEvent { key, mods: rune::Mods::default() });
        for _ in 0..8 { rt.frame(0.05); }
    }
    visible(&rt, &names[0]);
    let last = row(&rt, names.last().unwrap());
    assert!(last.visible[3] + 0.75 < last.rect[3], "the final row must need a reveal in this fixture");
    // Up from the first wraps to the last; Down returns to the first.
    arrow(&mut rt, Key::Up);
    assert_eq!(rt.state.slash_at, names.len() - 1);
    visible(&rt, names.last().unwrap());
    arrow(&mut rt, Key::Down);
    assert_eq!(rt.state.slash_at, 0);
    visible(&rt, &names[0]);
    // Walk down through the overflowing rows, then wrap from bottom to top.
    for (i,name) in names.iter().enumerate().skip(1) {
        arrow(&mut rt, Key::Down);
        assert_eq!(rt.state.slash_at, i);
        visible(&rt, name);
    }
    arrow(&mut rt, Key::Down);
    assert_eq!(rt.state.slash_at, 0);
    visible(&rt, &names[0]);
    assert!(rt.elements().iter().any(|e| !e.exiting && e.key.as_deref()==Some("composer") && e.focused),
        "the slash menu's scrolling never takes focus from the textarea");
}

// Composer.tsx:949–954,963–980,1006–1011: clicking a completion returns
// the real keyboard to the message field. The next typed words belong there.
fn completion_window() -> Runtime<State> {
    let mut s = State::default();
    crate::scenes::composer_base_scene(&mut s, false);
    s.browser.initialized = true;
    let mut rt = Runtime::new(s, crate::view, (1200., 1200.), Env::new(true, 1.));
    rt.on_key = Some(crate::on_key);
    rt.frame(0.);
    rt
}

fn completion_press(rt: &mut Runtime<State>, rect: [f32; 4]) {
    let [x, y, w, h] = rect;
    rt.pointer_down(x + w/2., y + h/2.);
    rt.pointer_up(x + w/2., y + h/2.);
    rt.frame(0.016);
}

fn completion_type(rt: &mut Runtime<State>, query: &str) {
    let field = find(&rt.elements(), "composer").rect;
    completion_press(rt, field);
    rt.paste(query);
    for _ in 0..20 { rt.frame(0.05); }
    assert_eq!(rt.state.draft.text, query);
    assert!(find(&rt.elements(), "composer").focused);
}

fn still_typing_after_completion(rt: &mut Runtime<State>, before: &str) {
    assert_eq!(rt.state.draft.text, before, "the selected row ran its actual action");
    assert!(find(&rt.elements(), "composer").focused, "the actual composer must keep the keys");
    rt.key(rune::KeyEvent::from(rune::Key::Text("next".into())));
    rt.frame(0.016);
    assert_eq!(rt.state.draft.text, format!("{before}next"));
}

#[test]
fn a_pointer_picked_teammate_completion_returns_the_message_keyboard() {
    let mut rt = completion_window();
    completion_type(&mut rt, "Ask @Arg");
    let row = find(&rt.elements(), "tag-choice-argon").rect;
    completion_press(&mut rt, row);
    assert_eq!(rt.state.tagged, ["argon"]);
    still_typing_after_completion(&mut rt, "Ask ");
}

#[test]
fn a_pointer_picked_file_completion_returns_the_message_keyboard() {
    let mut rt = completion_window();
    completion_type(&mut rt, "Read @README");
    // The file completion has no key on base: use the actual drawn name
    // and its centre, just as a pointer in the window can.
    let all = rt.elements();
    let label = words(&all, "README.md");
    // Composer.tsx:2074: the completion's full path remains available on hover.
    assert!(all.iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("file-completion-")) && e.help.as_deref() == Some("README.md")));
    let row = label.rect;
    completion_press(&mut rt, row);
    assert_eq!(rt.state.attached, ["README.md"]);
    still_typing_after_completion(&mut rt, "Read ");
}

#[test]
fn a_pointer_picked_runtime_command_returns_the_keyboard_for_arguments() {
    let mut rt = completion_window();
    rt.update(|s, _| {
        s.runtime_commands.by_runtime.insert("codex".into(), vec![
            locust_core::runtime_commands::CommandInfo {
                name: "review".into(), description: "Review a change".into(), argument_hint: "what to review".into(),
            },
        ]);
    });
    completion_type(&mut rt, "/rev");
    let index = crate::composer_wiring::slash_choices_now(&rt.state).iter()
        .position(|c| c.name == "review" && matches!(c.action, composer::SlashAction::Runtime)).unwrap();
    // Composer.tsx:2114: the command, argument hint and detail are the title.
    let elements = rt.elements();
    let completion = find(&elements, &crate::composer_wiring::slash_row_key(index));
    assert_eq!(completion.help.as_deref(), Some("/review what to review — Review a change"));
    let row = completion.rect;
    completion_press(&mut rt, row);
    assert!(crate::composer_wiring::slash_choices_now(&rt.state).is_empty(), "the command takes arguments now");
    still_typing_after_completion(&mut rt, "/review ");
}

// Composer.tsx:1387–1396: only a press on a non-control part of the
// message box focuses the textarea at the end, not a press on its controls.
#[test]
fn clicking_the_composer_padding_focuses_at_the_end_but_not_the_plus_button() {
    let mut rt = completion_window();
    rt.update(|s, tx| {
        s.draft.replace_text("Keep these words");
        s.draft.set_selection(1, 3);
        tx.blur();
    });
    rt.frame(0.016);
    assert!(!find(&rt.elements(), "composer").focused);
    let [x, y, _, h] = find(&rt.elements(), "composer-box").rect;
    // 8px inset on the box: a point within its own padding, not its field
    // or +. Read the hit target to ensure this actually witnesses that path.
    let at = (x + 4., y + h/2.);
    let hit = rt.element_at(at.0, at.1).expect("the box's padding is drawn");
    assert_eq!(hit.key(), Some("composer-box"));
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    rt.frame(0.016);
    assert!(find(&rt.elements(), "composer").focused);
    assert_eq!((rt.state.draft.anchor, rt.state.draft.focus), (16, 16));
    rt.key(rune::KeyEvent::from(rune::Key::Text("!".into())));
    rt.frame(0.016);
    assert_eq!(rt.state.draft.text, "Keep these words!");

    // Ordinary text input presses must keep their own caret placement.
    let [x, y, _, h] = find(&rt.elements(), "composer").rect;
    rt.pointer_down(x + 1., y + h/2.);
    rt.pointer_up(x + 1., y + h/2.);
    rt.frame(0.016);
    assert!(rt.state.draft.focus < rt.state.draft.text.len(), "a press inside the field is not a jump to the end");
    let caret = rt.state.draft.focus;

    // The + is an interactive child; it opens its own menu and must not
    // execute the box's move-to-end action.
    let plus = find(&rt.elements(), "plus").rect;
    completion_press(&mut rt, plus);
    assert!(rt.state.plus_menu, "the child got its real press");
    assert_eq!(rt.state.draft.focus, caret);
}

/// Composer.tsx:1403: a press on any of the box's buttons, disabled ones too, is not a press on the box. The box shows
/// the I-beam (shell.css:8707) and a disabled button the arrow.
#[test]
fn a_press_on_the_disabled_send_does_not_start_typing() {
    let mut rt = completion_window();
    rt.update(|s, tx| {
        s.draft.replace_text("");
        tx.blur();
    });
    rt.frame(0.016);
    rt.settle_all();
    let send = find(&rt.elements(), "send").rect;
    completion_press(&mut rt, send);
    assert!(!find(&rt.elements(), "composer").focused, "the disabled Send keeps its press");
    assert_eq!(rt.cursor(), rune::Cursor::Default);
    let [x, y, _, h] = find(&rt.elements(), "composer-box").rect;
    rt.pointer_move(x + 4., y + h / 2.);
    rt.frame(0.016);
    assert_eq!(rt.cursor(), rune::Cursor::Text);
}

#[test]
fn job231_d_mode_menu_connector_note_is_visible_under_the_modes() {
    let mut s=State::default();
    crate::mode_menu_scene(&mut s);
    // Claude's connector note exists even with no configured local server.
    if let Some(ledger)=s.ledger.as_mut(){ledger.header.runtime=Some("claude".into());}
    for mate in &mut s.teammates {mate.runtime=Some("claude".into());}
    s.picks.clear();
    let mut rt=Runtime::new(s,crate::view,(1219.0,900.0),Env::new(true,1.0));
    rt.frame(0.0);rt.settle_all();rt.frame(1.0);
    let all=rt.elements();
    let foot=find(&all,"mode-connectors-note");
    let menu=find(&all,"mode-menu");
    let l=crate::look::controls::Look::new(true);
    assert!(foot.path.starts_with(&menu.path));
    assert_eq!(foot.border_width,1.0);
    let note=all.iter().find(|e|e.path.starts_with(&foot.path)&&e.text.as_deref().is_some_and(|t|t.contains("Your connectors work"))).unwrap();
    assert_eq!(note.text_color,Some(l.c("text-muted")));
    assert_eq!(note.text_style.unwrap().size,type_::BODY.size);
    assert!((note.target[0]-foot.target[0]-12.0).abs()<0.5);
}

// Composer.tsx:2093–2123, shell.css:13937–14041. Actual slash and @
// listbox rows share one baseline and the same bounded surface.
#[test]
fn job232_completions_use_the_shared_bounded_baseline_menu(){
    let mut s=State::default();
    crate::composer_slash_scene(&mut s);
    s.own_commands.listed = (0..18).map(|i| locust_core::own_commands::StoredCommand {
        name: format!("fixture-{i}"), description: Some("A local fixture command".into()),
        teammate: None, mode: None, body: "Fixture".into(), source: locust_core::own_commands::Source::Global,
    }).collect();
    let mut rt=Box::new(Runtime::new(s,crate::view,(1500.,1100.),Env::new(true,1.)));
    rt.frame(0.);
    rt.frame(0.05);
    let l=crate::look::controls::Look::new(true);
    let all=rt.elements();
    let menu=find(&all,"slash-menu");
    near(menu.rect[3],384.0,"maximum height");
    assert_eq!(menu.fill,l.c("bg-raised-2"));
    assert_eq!(menu.border,l.c("border-strong"));
    let [x,y,w,h]=menu.rect;
    let snap=[x.round(),y.round(),(x+w).round()-x.round(),(y+h).round()-y.round()];
    assert!(rt.instances.iter().any(|i|i.radii==[11.,11.,0.,0.] &&
        i.fill==menu.fill.premul(1.) && i.rect.iter().zip(snap).all(|(a,b)|(*a-b).abs()<0.6)),
        "only the top corners of the real menu are rounded");
    let item=find(&all,&crate::composer_wiring::slash_row_key(0));
    let name=words(&all,"/ask");
    let detail=words(&all,"Reads and explains. Every write is refused.");
    near(name.text_style.unwrap().size,14.,"name size");
    near(detail.text_style.unwrap().size,13.,"detail size");
    near(name.rect[0]-item.rect[0],12.,"row left inset");
    let name_group=&all[name.parent.unwrap()];
    assert!(name_group.rect[2]>=73.5,"name has the minimum: {:?}",name_group.rect);
    near(detail.rect[0]-name_group.rect[0]-name_group.rect[2],8.,"name and detail gap");
    assert!((name.rect[1]-detail.rect[1]).abs()<3.0,"one baseline, not stacked text");
    assert_eq!(item.fill,l.c("hover-surface-strong"));
    let second=find(&all,&crate::composer_wiring::slash_row_key(1)).rect;
    rt.pointer_move(second[0]+second[2]/2.,second[1]+second[3]/2.);
    for _ in 0..12 {rt.frame(0.05);}
    assert_eq!(rt.state.slash_at,1,"pointer chooses the same highlight as the keys");
    let all=rt.elements();
    assert_eq!(find(&all,&crate::composer_wiring::slash_row_key(1)).fill,l.c("hover-surface-strong"));
    // The actual mention road has the same layout and truncation.
    rt.update(|s,_| {s.scene_popup=ComposerScenePopup::None;s.draft.replace_text("@README");});
    for _ in 0..12 {rt.frame(0.05);}
    let all=rt.elements();
    assert_eq!(find(&all,"at-menu").fill,l.c("bg-raised-2"));
    let item=find(&all,"file-completion-0");
    let name=words(&all,"README.md");
    let detail=words(&all,"the folder itself");
    near(name.rect[0]-item.rect[0],12.,"file inset");
    assert!((name.rect[1]-detail.rect[1]).abs()<3.0);
    completion_press(&mut rt,item.rect);
    assert!(rt.find("at-menu").is_none(),"the real completion still closes the list");
}

// Composer.tsx:1483–1530 and 2039–2126: real Tab picks the
// teammate, Escape dismisses a match, Return picks the runtime's
// slash command and hands the keyboard to its argument field.
#[test]
fn job250_the_at_and_slash_lists_take_the_real_field_keys_without_sending() {
    #[inline(never)]
    fn ready_window()->Box<Runtime<State>> {
        let mut s=State::default();
        crate::scenes::composer_base_scene(&mut s,false);
        s.browser.initialized=true;
        s.runtime_commands.by_runtime.insert("codex".into(),vec![
            locust_core::runtime_commands::CommandInfo{name:"review".into(),description:"Review a change".into(),argument_hint:"what to review".into()}]);
        let mut rt=Box::new(Runtime::new(s,crate::view,(1200.,1200.),Env::new(true,1.)));
        rt.on_key=Some(crate::on_key);rt.frame(0.);rt
    }
    let mut rt=ready_window();
    completion_type(&mut rt,"Ask @Arg");
    assert!(rt.elements().iter().any(|e|!e.exiting&&e.key.as_deref()==Some("tag-choice-argon")));
    rt.key(rune::Key::Tab.into());rt.frame(0.016);
    assert_eq!(rt.state.tagged,["argon"]);
    still_typing_after_completion(&mut rt,"Ask ");
    let untag=find(&rt.elements(),"untag-argon").clone();
    assert_eq!(untag.label.as_deref(),Some("Untag Argon"));
    completion_press(&mut rt,untag.rect);
    assert!(rt.state.tagged.is_empty());
    assert!(rt.find("untag-argon").is_none());
    let field=find(&rt.elements(),"composer").rect;
    completion_press(&mut rt,field);
    rt.key(rune::KeyEvent{key:rune::Key::Command('a'),mods:rune::Mods{cmd:true,ctrl:!cfg!(target_os="macos"),..Default::default()}});
    rt.frame(0.016);rt.key(rune::Key::Backspace.into());rt.frame(0.016);
    completion_type(&mut rt,"@README");
    assert!(rt.find("at-menu").is_some());
    rt.key(rune::Key::Escape.into());rt.frame(0.016);
    assert_eq!(rt.state.draft.text,"@README");assert!(rt.find("at-menu").is_none());
    rt.key(rune::KeyEvent{key:rune::Key::Command('a'),mods:rune::Mods{cmd:true,ctrl:!cfg!(target_os="macos"),..Default::default()}});
    rt.frame(0.016);rt.key(rune::Key::Backspace.into());rt.frame(0.016);
    completion_type(&mut rt,"/rev");
    let chosen=crate::composer_wiring::slash_choices_now(&rt.state);
    assert_eq!(chosen.len(),1,"the typed prefix matches this stand-in's command only");
    assert_eq!(chosen[0].name,"review");
    rt.key(rune::Key::Enter.into());rt.frame(0.016);
    still_typing_after_completion(&mut rt,"/review ");
    assert!(!rt.state.sending.is_pending());
}

/// RoutePicker.tsx:236, 661–664: a model the person added runs on OpenCode and is listed as theirs, first, with no
/// agent's mark. Without OpenCode on the computer it is listed and cannot be picked.
#[test]
fn a_model_the_person_added_is_in_the_picker_under_your_models() {
    fn own(s: &mut State) {
        crate::scenes::menu_model_scene(s);
        let id = s.model_menu.clone().unwrap();
        let mut listed = s.models.get(&id).unwrap().clone();
        listed.iter_mut().find(|agent| agent.runtime == "opencode").unwrap().models.push(engine::Model {
            id: "own-a1b2c3d0/acme-70b".into(), name: "Acme Chat".into(), efforts: vec![],
        });
        s.models.insert(id, listed);
    }
    const ROW: &str = "model-opencode-own-a1b2c3d0/acme-70b";
    let pressed = |rt: &mut Runtime<State>| {
        let (x, y) = rt.find(ROW).expect("their model is listed");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.05);
        rt.state.picks.values().any(|pick| pick.model == "own-a1b2c3d0/acme-70b" && pick.runtime.as_deref() == Some("opencode"))
    };
    let all = drawn(own);
    let head = find(&all, "picker-group-own");
    assert_eq!(head.text.as_deref(), Some("Your models"));
    let marked = all.iter().filter(|e| e.key.as_deref() == Some("picker-group-mark-opencode")).count();
    assert_eq!(marked, 1, "OpenCode's mark is on its own group only");
    assert!(all.iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("picker-group-") && !k.starts_with("picker-group-mark")))
        .all(|e| e.key.as_deref() == Some("picker-group-own") || e.rect[1] > head.rect[1]), "theirs come first");
    let mut s = State::default();
    own(&mut s);
    let mut rt = Runtime::new(s, crate::view, (1200.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.05);
    assert!(pressed(&mut rt), "it can be picked: {:?}", rt.state.picks);

    let mut s = State::default();
    own(&mut s);
    let mut gone = locust_core::agents::pending_found("opencode", "OpenCode");
    gone.checking = false;
    gone.installed = false;
    s.settings_panel.agents = Some(vec![gone]);
    let mut rt = Runtime::new(s, crate::view, (1200.0, 900.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.frame(0.05);
    assert_eq!(find(&rt.elements(), ROW).label.as_deref(), Some("Acme Chat, not installed"));
    assert!(!pressed(&mut rt), "nothing here can run it");
    // Its shortcut says the same.
    rt.update(|s, _| {
        let id = s.model_menu.clone().unwrap();
        let mut listed = s.models.get(&id).unwrap().clone();
        let there = listed.iter_mut().find(|agent| agent.runtime == "opencode").unwrap();
        there.models.extend((0..9).map(|n| engine::Model { id: format!("m{n}"), name: format!("Model {n}"), efforts: vec![] }));
        s.models.insert(id, listed);
        s.recent_route_keys = vec!["opencode:own-a1b2c3d0/acme-70b".into(), "opencode:m1".into()];
    });
    rt.frame(0.0);
    let label = find(&rt.elements(), "recent-model-opencode-own-a1b2c3d0/acme-70b").label.clone();
    assert!(label.as_deref().is_some_and(|said| said.contains("not installed")), "{label:?}");
}
