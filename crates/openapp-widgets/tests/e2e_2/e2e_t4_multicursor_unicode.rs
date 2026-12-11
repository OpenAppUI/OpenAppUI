//! Card T4 · findings **A4-06** (multi-cursor typing treats USV
//! `CursorPos.position` as BYTE offsets) and **A4-07** (Backspace/Delete act on
//! the primary cursor only; secondaries never shift).
//!
//! # What this pins (auditor #1 of Card T4)
//!
//! > a shadow model (a plain `Vec<char>` per-cursor simulation) equals the
//! > widget text after every step, in USVs.
//!
//! The production multi-cursor insert branch
//! (`TextArea::handle_text_input`, `cursors.len() > 1`) does
//! `let pos = BytePos(cursor.position);` — it feeds a **USV-counted** cursor
//! position to a **byte**-typed `replace`, and advances every cursor by
//! `text.len()` bytes in USV space. On non-ASCII content the inserts land at
//! mid-scalar bytes (`InvalidByteRange`, swallowed by `let _`) and the cursors
//! advance anyway, so the buffer and the shadow diverge.
//!
//! # Driving path — the REAL stack
//!
//! `HeadlessHarness<WidgetApp>` → click-to-focus → secondary cursors added on
//! the live bound `Caret` (public `Caret::add_cursor`) → `UiEvent::TextInput`
//! and `Key::Backspace` dispatched through the runtime into
//! `TextArea::handle`. The shadow is a `Vec<char>` mutated by the SAME
//! §9.3 canonical rule (reverse-sorted inserts, cumulative-shift advance).

#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton};
use openapp_signals::Signal;
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::{CaretPos, EditHistory};
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{column, container, text_area_bound, TextAreaHandle};

const WINDOW: Size = Size {
    width: 400.0,
    height: 240.0,
};
const INSIDE: Point = Point::new(20.0, 24.0);

type Handle = TextAreaHandle<EditHistory<openapp_text::GapBuffer>>;

fn build(value: Signal<String>) -> (WidgetApp, Handle) {
    install_default_text_model_registry_factory();
    let builder = text_area_bound(value).multi_cursor(true);
    let handle = builder.handle();
    let area = builder.build();
    let well = openapp_widget::build_arena::paint_build(|| {
        container().width(360.0).height(80.0).body(area)
    });
    let root = move || WidgetApp::root(column().child(well));
    (WidgetApp::new_once(root), handle)
}

/// The canonical §9.3 multi-cursor insert on a `Vec<char>` shadow: insert `ins`
/// at EVERY cursor (USV index), reverse-sorted so earlier inserts do not shift
/// later ones. Returns the resulting string.
fn shadow_multicursor_insert(base: &str, cursors_usv: &[usize], ins: &str) -> String {
    let mut chars: Vec<char> = base.chars().collect();
    let ins_chars: Vec<char> = ins.chars().collect();
    let mut sorted = cursors_usv.to_vec();
    sorted.sort_unstable();
    for &pos in sorted.iter().rev() {
        let at = pos.min(chars.len());
        for (k, &c) in ins_chars.iter().enumerate() {
            chars.insert(at + k, c);
        }
    }
    chars.into_iter().collect()
}

/// **A4-06 auditor #1 — two cursors before non-ASCII content, type once:
/// the widget text must equal the shadow's `Vec<char>` simulation.**
#[test]
fn multicursor_type_over_non_ascii_matches_shadow() {
    common::on_main(|| {
        // "éé": each é is 2 bytes; USV positions 0,1,2.
        let base = "éé";
        let value = Signal::new(base.to_string());
        let (app, handle) = build(value);
        let mut h = HeadlessHarness::new(app, WINDOW);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        let caret = handle.caret().expect("caret installed after focus");
        // Cursors at USV 1 (between the two é) and USV 2 (end).
        caret.set_position(CaretPos(1));
        caret.add_cursor(2, false);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let placed: Vec<usize> = caret.cursors_value().iter().map(|c| c.position).collect();
        assert_eq!(
            placed,
            vec![1, 2],
            "precondition: two cursors at USV 1 and 2"
        );

        // Type "x" ONCE through the production typing surface.
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: "x".to_string(),
                }
                .build(),
            );
            h.tick()
        };

        let shadow = shadow_multicursor_insert(base, &[1, 2], "x");
        assert_eq!(
            shadow, "éxéx",
            "shadow sanity: canonical multi-cursor insert"
        );
        assert_eq!(
            handle.text(),
            shadow,
            "[A4-06 auditor #1] typing at two cursors over non-ASCII content \
             must insert at EVERY cursor in USV space. bd20dafc7 wraps the \
             USV `cursor.position` as `BytePos`, so the insert at USV 1 lands \
             mid-scalar (byte 1 of 'é') → InvalidByteRange (swallowed), and the \
             cursors still advance. Widget diverges from the Vec<char> shadow \
             {shadow:?}."
        );
    });
}

/// **A4-07 auditor #1 — Backspace at the primary cursor must shift the
/// secondary cursor that sits AFTER the deletion point.**
#[test]
fn backspace_shifts_secondary_cursor() {
    common::on_main(|| {
        let base = "abcdef"; // ASCII: USV == bytes, isolates the fan-out defect.
        let value = Signal::new(base.to_string());
        let (app, handle) = build(value);
        let mut h = HeadlessHarness::new(app, WINDOW);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        let caret = handle.caret().expect("caret installed after focus");
        // Primary at USV 3 (after 'c'); secondary at USV 5 (after 'e').
        caret.set_position(CaretPos(3));
        caret.add_cursor(5, false);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let placed: Vec<usize> = caret.cursors_value().iter().map(|c| c.position).collect();
        assert_eq!(placed, vec![3, 5], "precondition: cursors at USV 3 and 5");

        // Backspace once: deletes the char before the PRIMARY caret (USV 2 = 'c').
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Backspace,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            h.tick()
        };

        assert_eq!(
            handle.text(),
            "abdef",
            "precondition/behaviour: Backspace removes the 'c' before the primary caret"
        );
        let after: Vec<usize> = caret.cursors_value().iter().map(|c| c.position).collect();
        assert_eq!(
            after.len(),
            2,
            "[A4-07] the secondary cursor must survive a Backspace; got {after:?}"
        );
        assert!(
            after.contains(&4),
            "[A4-07 auditor #1] a deletion of 1 USV before a secondary cursor \
             must shift that cursor back by 1 (USV 5 → 4). bd20dafc7 acts on the \
             primary cursor only and never shifts the secondaries \
             (`Caret::notify_edit_at` has zero callers), so the secondary \
             stays at USV 5. Observed cursors {after:?}."
        );
    });
}

/// **Teeth control (GREEN) — the same auditor #1 shadow-equality assertion over
/// ASCII multi-cursor typing passes.** On ASCII, USV == bytes, so the
/// `BytePos(cursor.position)` mis-cast is the identity and the widget matches
/// the shadow. This proves the auditor discriminates (it is not vacuously RED):
/// it goes GREEN exactly when the byte/USV defect cannot bite.
#[test]
fn multicursor_type_over_ascii_matches_shadow_control() {
    common::on_main(|| {
        let base = "abcdef";
        let value = Signal::new(base.to_string());
        let (app, handle) = build(value);
        let mut h = HeadlessHarness::new(app, WINDOW);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        let caret = handle.caret().expect("caret installed after focus");
        caret.set_position(CaretPos(1));
        caret.add_cursor(3, false);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            caret
                .cursors_value()
                .iter()
                .map(|c| c.position)
                .collect::<Vec<_>>(),
            vec![1, 3],
            "precondition: cursors at USV 1 and 3"
        );

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: "X".to_string(),
                }
                .build(),
            );
            h.tick()
        };

        let shadow = shadow_multicursor_insert(base, &[1, 3], "X");
        assert_eq!(shadow, "aXbcXdef", "shadow sanity");
        assert_eq!(
            handle.text(),
            shadow,
            "teeth control: on ASCII the multi-cursor insert must equal the \
             shadow — proving the auditor GREENs when the USV/byte defect is a \
             no-op, so its RED on non-ASCII is a real discrimination"
        );
    });
}

/// **A4-07 edge — forward-Delete sibling of the Backspace leg.** Delete acts on
/// the PRIMARY only (removing the grapheme AFTER it); the secondary that sits
/// past the deletion point must slide back by the deleted USV count.
#[test]
fn forward_delete_shifts_secondary_cursor() {
    common::on_main(|| {
        let base = "abcdef"; // ASCII isolates the fan-out from the USV/byte axis.
        let value = Signal::new(base.to_string());
        let (app, handle) = build(value);
        let mut h = HeadlessHarness::new(app, WINDOW);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        let caret = handle.caret().expect("caret installed after focus");
        // Primary at USV 2 (before 'c'); secondary at USV 5 (after 'e').
        caret.set_position(CaretPos(2));
        caret.add_cursor(5, false);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            caret
                .cursors_value()
                .iter()
                .map(|c| c.position)
                .collect::<Vec<_>>(),
            vec![2, 5],
            "precondition: cursors at USV 2 and 5"
        );

        // Forward-Delete once: removes the char AFTER the primary caret ('c').
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Delete,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            h.tick()
        };

        assert_eq!(
            handle.text(),
            "abdef",
            "behaviour: forward-Delete removes the 'c' after the primary caret"
        );
        let after: Vec<usize> = caret.cursors_value().iter().map(|c| c.position).collect();
        assert_eq!(
            after,
            vec![2, 4],
            "[A4-07 delete] the primary stays at USV 2 and the secondary slides \
             USV 5 → 4 (one USV removed before it); observed {after:?}"
        );
    });
}

/// **A4-07 edge — the secondary shift is USV-counted, not byte-counted.**
/// Backspacing a 2-byte `é` before a secondary cursor must slide it by ONE USV,
/// not two bytes — proving the shift delta is computed in USV space.
#[test]
fn backspace_shifts_secondary_by_usv_not_bytes() {
    common::on_main(|| {
        // "aébéc": USVs a(0) é(1) b(2) é(3) c(4); each é is 2 bytes.
        let base = "aébéc";
        let value = Signal::new(base.to_string());
        let (app, handle) = build(value);
        let mut h = HeadlessHarness::new(app, WINDOW);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        let caret = handle.caret().expect("caret installed after focus");
        // Primary at USV 2 (after the first é, before 'b'); secondary at USV 4.
        caret.set_position(CaretPos(2));
        caret.add_cursor(4, false);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            caret
                .cursors_value()
                .iter()
                .map(|c| c.position)
                .collect::<Vec<_>>(),
            vec![2, 4],
            "precondition: cursors at USV 2 and 4"
        );

        // Backspace once: removes the é (USV 1, 2 bytes) before the primary.
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Backspace,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            h.tick()
        };

        assert_eq!(
            handle.text(),
            "abéc",
            "behaviour: Backspace removes the first é before the primary caret"
        );
        let after: Vec<usize> = caret.cursors_value().iter().map(|c| c.position).collect();
        assert_eq!(
            after,
            vec![1, 3],
            "[A4-07 USV] deleting a 2-byte é shifts the secondary by ONE USV \
             (4 → 3), not two bytes (which would give 2); observed {after:?}"
        );
    });
}
