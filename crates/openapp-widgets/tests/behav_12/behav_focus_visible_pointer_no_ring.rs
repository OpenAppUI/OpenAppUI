//! **Focus-visible discipline** — a button-like control acquires focus by a
//! MOUSE CLICK without painting its focus ring; TAB (keyboard) focus paints
//! it. Native macOS behavior (the Support-Desk "blue line on the priority
//! control" finding).
//!
//! Mechanism under test, end to end: `Runtime::dispatch_event` records the
//! last input modality (MouseDown ⇒ pointer, KeyDown ⇒ keyboard);
//! `apply_focus_transition_pseudo_state` stamps `pseudo::FOCUS_POINTER`
//! alongside `FOCUS` from it; `PseudoStateRead::focus_ring()` gates the ring
//! on `focused && !pointer_focus`.
//!
//! # The band-aid-immune observables
//!
//! Two segmented controls in a column. (1) CLICK control A: A holds FOCUS +
//! FOCUS_POINTER and its border band shows NO system-blue ring ink. (2) Press
//! bare TAB: focus moves on by keyboard — the newly-focused control holds
//! FOCUS without FOCUS_POINTER and its border band DOES show blue ring ink.
//!
//! AP#18 revert-replay: drop the modality stamp in `dispatch_event` (or the
//! `FOCUS_POINTER` stamp in the transition helper) and arm (1) flips RED (the
//! clicked control rings again); swap a ring site back from `focus_ring()` to
//! `focused` and (1) flips RED for that widget.
#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton};
use openapp_signals::Signal;
use openapp_widget::{pseudo, WidgetApp};
use openapp_widgets::{column, segmented_control, Segment};

const WINDOW: Size = Size {
    width: 480.0,
    height: 240.0,
};

fn build() -> WidgetApp {
    WidgetApp::new(|| {
        let a = Signal::new(0usize);
        let b = Signal::new(0usize);
        WidgetApp::root(
            column()
                .gap(40.0)
                .child(
                    segmented_control(a)
                        .segment_full(Segment::new(0usize, "Alpha"))
                        .segment_full(Segment::new(1usize, "Beta")),
                )
                .child(
                    segmented_control(b)
                        .segment_full(Segment::new(0usize, "Gamma"))
                        .segment_full(Segment::new(1usize, "Delta")),
                ),
        )
    })
}

/// Count system-blue-ish pixels (the focus ring ink) in a horizontal band.
fn blue_ink(h: &mut HeadlessHarness<WidgetApp>, x0: u32, x1: u32, y0: u32, y1: u32) -> usize {
    let mut n = 0;
    for y in y0..y1 {
        for x in x0..x1 {
            let p = h.pixel_at(x, y);
            // System blue: strong B, moderate G, low R.
            if p[2] > 150 && p[0] < 120 && p[2] > p[0] + 60 {
                n += 1;
            }
        }
    }
    n
}

#[test]
fn click_focus_paints_no_ring_tab_focus_does() {
    common::on_main(|| {
        let app = build();
        let mut h = HeadlessHarness::new(app, WINDOW);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // (1) CLICK the first control ("Alpha" segment sits near the top-left).
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: Point::new(60.0, 14.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: Point::new(60.0, 14.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        h.settle(std::time::Duration::from_millis(16), 20);

        let clicked = h.focused_widget().expect("click must land focus");
        let bits = h
            .app_mut()
            .runtime(openapp_platform::WindowId::MAIN)
            .expect("main runtime")
            .arena()
            .pseudo_state_bits(clicked);
        assert!(
            bits & pseudo::FOCUS != 0 && bits & pseudo::FOCUS_POINTER != 0,
            "click focus must stamp FOCUS|FOCUS_POINTER; got bits {bits:#b}"
        );
        // Scan the whole upper control's area for ring ink — none allowed.
        let scale = h.physical_size().0 / WINDOW.width as u32;
        let ring_after_click = blue_ink(&mut h, 0, 480 * scale, 0, 40 * scale);
        assert_eq!(
            ring_after_click, 0,
            "a CLICK-focused segmented control must paint NO focus ring \
             ({ring_after_click} blue px in its band)"
        );

        // (2) Bare TAB — keyboard modality; focus moves to the next control.
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Tab,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        h.settle(std::time::Duration::from_millis(16), 20);

        let tabbed = h.focused_widget().expect("tab must land focus");
        assert_ne!(tabbed, clicked, "Tab must move focus to the next control");
        let bits2 = h
            .app_mut()
            .runtime(openapp_platform::WindowId::MAIN)
            .expect("main runtime")
            .arena()
            .pseudo_state_bits(tabbed);
        assert!(
            bits2 & pseudo::FOCUS != 0 && bits2 & pseudo::FOCUS_POINTER == 0,
            "keyboard focus must stamp FOCUS without FOCUS_POINTER; got bits {bits2:#b}"
        );
        // The keyboard-focused (lower) control MUST show ring ink.
        let ring_after_tab = blue_ink(&mut h, 0, 480 * scale, 40 * scale, 120 * scale);
        assert!(
            ring_after_tab > 20,
            "a TAB-focused segmented control must paint its focus ring \
             ({ring_after_tab} blue px in its band)"
        );
    });
}
