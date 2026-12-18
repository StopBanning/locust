//! Picture eligibility in the finished files card, not the open steps list.
use super::tests::{state_in_folder, tool};
use super::*;

fn finished_card(s: State, item: ledger::Item) -> rune::Runtime<(State, ledger::Item)> {
    let fonts = rune::text::TextSystem::new(crate::look::FONTS, crate::look::FAMILIES);
    let mut rt = rune::Runtime::with_text((s, item),
        |(s, item), _| crate::activity_drawers::turn_foot_card(
            std::slice::from_ref(item), &Palette::new(true), s, "finished", None,
        ).expect("the completed turn has a files card"),
        (720.0, 560.0), rune::Env::new(true, 1.0), fonts);
    rt.frame(0.0);
    rt
}

fn has_chart(rt: &rune::Runtime<(State, ledger::Item)>) -> bool {
    rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some("picture-image:chart.png")
        && e.role == "image")
}

// Electron 3f8b2e0b2 ActivityCard.tsx:1017 excludes neverRan from the
// unreported picture row (missionView.ts's unreported activity projection).
#[test]
fn finished_files_card_does_not_picture_a_refused_unreported_edit() {
    let (s, _folder) = state_in_folder();
    let mut item = tool("refused", "edit_file", "chart.png");
    let ledger::Item::Tool { detail, .. } = &mut item else { unreachable!() };
    // Status::Failed would remove the row upstream, not test its picture gate.
    // This refused path-only receipt still names the file, which is on disk.
    detail.runtime_status = "refused".into();
    assert!(matches!(locust_core::turn_foot::turn_foot(std::slice::from_ref(&item), None)
        .unwrap().rows.as_slice(), [locust_core::turn_foot::Row::Unreported { path, .. }] if path == "chart.png"));
    let rt = finished_card(s, item);
    assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("chart.png")), "the unreported row is present");
    assert!(!has_chart(&rt), "a refused unreported row must not picture the existing file");
}

// Electron 3f8b2e0b2 ActivityCard.tsx:906–943,1017 and ThreadImage.tsx:
// an observed local path can use the disk actions and show its picture.
#[test]
fn finished_files_card_pictures_a_local_unreported_disk_change_with_actions() {
    let (s, _folder) = state_in_folder();
    let mut item = tool("observed", "file_change", "chart.png");
    let ledger::Item::Tool { detail, .. } = &mut item else { unreachable!() };
    detail.observed_edit = true;
    detail.runtime_status = "changed on disk".into();
    assert!(matches!(locust_core::turn_foot::turn_foot(std::slice::from_ref(&item), None)
        .unwrap().rows.as_slice(), [locust_core::turn_foot::Row::Unreported { observed: true, .. }]));
    let rt = finished_card(s, item);
    let nodes = rt.elements();
    for label in ["Open chart.png", "Show chart.png in the file manager"] {
        assert!(nodes.iter().any(|e| !e.exiting && e.role == "button" && e.label.as_deref() == Some(label)),
            "{label} is mounted on the disk row");
    }
    assert!(has_chart(&rt), "the authorized disk row must mount its readable picture");
}
