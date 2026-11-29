use super::*;

// case: keeps a line readable on a big window with the column's ceiling
#[test]
fn the_thread_and_message_box_follow_electrons_width_curve() {
    check_widths("wide", "thread-max-width", &[1080.0, 1160.0, 1200.0, 1280.0]);
    check_widths("compact", "thread-max-width-compact", &[840.0, 962.0, 1160.0]);
}

fn check_widths(pref: &str, token: &str, widths: &[f32]) {
    let css = value(TOKENS_CSS, &format!("--lc-{token}"));
    let args: Vec<&str> = css.trim_start_matches("clamp(").trim_end_matches(')').split(',').map(str::trim).collect();
    let floor = number(args[0]);
    let ratio = number(args[1].trim_end_matches("vw")) / 100.0;
    let ceiling = number(args[2]);
    for &w in widths {
        let rt = window_with_pref(ANSWER, w, "standard", pref);
        let available = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("messages")).unwrap().rect[2];
        let want = (w * ratio).clamp(floor, ceiling).min(available - 48.0);
        near(item(&rt, 0).rect[2], want, "transcript content width");
        let box_column = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("composer-column")).unwrap().rect;
        near(box_column[2] - 48.0, want, "composer content width");
    }
}
