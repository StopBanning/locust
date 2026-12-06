//! CSS flex-basis participates in line breaking before growing into the remainder.
use rune::{Env, Runtime, col, el, row};

#[test]
fn a_flexible_column_wraps_at_its_basis_and_then_grows_on_its_own_line() {
    for width in [411.0, 412.0, 540.0] {
        let mut rt = Runtime::new(width, |w, _| {
            col().child(row().w(*w).flex_wrap().items_start().gap(16.0)
                .child(el().key("qr").size(176.0, 176.0).shrink_weight(0.0))
                .child(el().key("side").h(36.0).grow(1.0).flex_basis(220.0).min_w(0.0)))
        }, (640.0, 320.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let entries = rt.elements();
        let b = |key| entries.iter().find(|e| e.key.as_deref() == Some(key)).unwrap().rect;
        let [qx, qy, _, _] = b("qr");
        let [sx, sy, sw, _] = b("side");
        if width < 412.0 {
            assert_eq!([sx - qx, sy - qy, sw], [0.0, 192.0, width]);
        } else {
            assert_eq!([sx - qx, sy - qy, sw], [192.0, 0.0, width - 192.0]);
        }
    }
}
