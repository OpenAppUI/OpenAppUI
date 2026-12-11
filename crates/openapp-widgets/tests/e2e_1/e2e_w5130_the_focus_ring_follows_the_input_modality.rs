//! **The focus ring follows the user's input modality** (card `w5-130`, rule
//! M) — the pin that the one focus record changed nothing a user sees.
//!
//! A button-like control shows its focus ring only while the user is on the
//! keyboard (`FOCUS_POINTER` clear), the web's focus-visible rule and macOS's:
//! - a click focuses a button — no ring;
//! - a programmatic focus AFTER a click (a dialog's default button, a restore)
//!   — no ring: the user is still on the pointer;
//! - a programmatic focus after a KEY press — ring;
//! - Tab — ring.
//!
//! The modality is snapshotted into the focus record at the move; the ring
//! reads the record. Green before and after the card.
//!
//! The measurement (reported, not pinned): a click-focused button, then a key
//! that does not move focus (Space, an arrow) — does the ring appear?
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{headless::HeadlessHarness, Key, WindowId};
use openapp_widget::{pseudo, WidgetApp};
use openapp_widgets::Accessible as _;
use openapp_widgets::{button, column};

use crate::common::on_main;

fn mount() -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(|| {
        WidgetApp::root(
            column()
                .child(button("first").accessibility_label("first"))
                .child(button("second").accessibility_label("second")),
        )
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 320.0,
            height: 200.0,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

fn id_of(h: &HeadlessHarness<WidgetApp>, label: &str) -> (WidgetId, Point) {
    let hit = h
        .find(openapp_platform::query::Query::label(label))
        .unique_ax()
        .unwrap_or_else(|| panic!("{label} publishes"));
    let b = hit.bounds.expect("bounds");
    (
        hit.widget_id().expect("a widget node"),
        Point::new(
            b.origin.x + b.size.width * 0.5,
            b.origin.y + b.size.height * 0.5,
        ),
    )
}

/// `(focused, pointer)` bits of `id`: a ring shows iff focused && !pointer.
fn ring(h: &HeadlessHarness<WidgetApp>, id: WidgetId) -> (bool, bool) {
    let bits = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN")
        .arena()
        .pseudo_state_bits(id);
    (bits & pseudo::FOCUS != 0, bits & pseudo::FOCUS_POINTER != 0)
}

fn program_focus(h: &mut HeadlessHarness<WidgetApp>, id: WidgetId) {
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN")
        .set_focus(Some(id));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=rule M — a button's focus ring follows the input modality: a click focus and a programmatic focus after a click show none, a programmatic focus after a key press and a Tab show it
#[test]
fn the_ring_follows_the_input_modality() {
    on_main(|| {
        let mut failures = Vec::new();
        let mut h = mount();
        let (first, first_at) = id_of(&h, "first");
        let (second, _) = id_of(&h, "second");
        let _ = h.click_at(first_at);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if ring(&h, first) != (true, true) {
            failures.push(format!(
                "a click-focused button: (focused, pointer) = {:?}, want (true, true) — no ring",
                ring(&h, first)
            ));
        }
        program_focus(&mut h, second);
        if ring(&h, second) != (true, true) {
            failures.push(format!("a programmatic focus after a click: {:?}, want (true, true) — no ring (still on the pointer)", ring(&h, second)));
        }
        let _ = h.press_key(Key::Character("x".to_owned()));
        program_focus(&mut h, first);
        if ring(&h, first) != (true, false) {
            failures.push(format!(
                "a programmatic focus after a key press: {:?}, want (true, false) — a ring",
                ring(&h, first)
            ));
        }
        let _ = h.click_at(id_of(&h, "second").1);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let _ = h.press_key(Key::Tab);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let focused = h.focused_widget().expect("Tab focuses something");
        if ring(&h, focused) != (true, false) {
            failures.push(format!(
                "Tab after a click: {:?}, want (true, false) — a ring",
                ring(&h, focused)
            ));
        }
        assert!(
            failures.is_empty(),
            "[w5-130 rule M]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=report; mechanism=measure rule M's edge — a click-focused button, then a key that does not move focus (Space, an arrow): does its ring appear? Printed, not asserted (the card reports it)
#[test]
fn report_a_key_that_does_not_move_focus() {
    on_main(|| {
        for key in [Key::Character(" ".to_owned()), Key::ArrowDown] {
            let mut h = mount();
            let (first, first_at) = id_of(&h, "first");
            let _ = h.click_at(first_at);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let _ = h.press_key(key.clone());
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            eprintln!(
                "W5130-EDGE {key:?} on a click-focused button: (focused, pointer) = {:?}",
                ring(&h, first)
            );
        }
    });
}
