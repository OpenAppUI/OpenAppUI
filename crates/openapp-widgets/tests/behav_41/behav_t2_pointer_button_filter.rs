//! **Card T2 · Auditor 1 (pointer leg) — activation fires IFF a LEFT release
//! lands inside bounds; NEVER on a Right/Middle release.** Pins A3-01
//! (Button / Container / Chip / Avatar / SegmentedControl activate on ANY
//! `MouseUp`). Radio is the CORRECT sibling (it filters `MouseButton::Left`)
//! and hosts the card's sabotage witness.
//!
//! Real stack: each control is the arena root of a live `HeadlessHarness`;
//! the gesture is TWO dispatched events (`MouseDown` then `MouseUp`) of the
//! chosen button at the control's committed center, exactly as the platform
//! delivers a physical click — never `widget.handle()`. The observable is a
//! bound `Signal` / an `on_click` fire counter read AFTER the runtime tick.
//!
//! ## Expected at bd20dafc7
//! * `*_right_release_does_not_activate` / `*_middle_release_does_not_activate`
//!   for Button/Container/Chip/Avatar/SegmentedControl are **RED** — the real
//!   A3-01 defect: the unfiltered `MouseUp` arm fires on the right/middle
//!   release. The failing assertion names the control.
//! * `radio_right_release_does_not_activate` is **GREEN** — radio.rs already
//!   filters `MouseButton::Left`; this is the sabotage witness.
//! * every `*_left_release_activates` arm is GREEN (proves the harness truly
//!   drives activation, so the right/middle RED is a real filter gap, not a
//!   dead gesture).
//!
//! ## Sabotage (card): remove `button: MouseButton::Left` from radio.rs's
//! `MouseUp` arm → `radio_right_release_does_not_activate` turns RED
//! (`selected` changes on the right release). See the report for the captured
//! RED assertion.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::cell::Cell;
use std::rc::Rc;

use openapp_platform::headless::HeadlessHarness;
use openapp_platform::MouseButton;
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use openapp_widgets::{avatar, button, chip, container, radio_group, segmented_control, text};

use crate::behav_t2_common::*;

type Counter = Rc<Cell<u32>>;

/// Build a harness whose root is `widget`, ticked once so bounds exist.
fn rooted<W: openapp_widget::Widget + 'static>(
    build: impl Fn() -> W + 'static,
) -> HeadlessHarness<WidgetApp> {
    openapp_widget::build_arena::paint_build(|| {
        let root = move || WidgetApp::root(build());
        let mut h = {
            let __w606_mount_app = WidgetApp::new(root);
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let _ = h.advance(std::time::Duration::from_millis(16));
        h
    })
}

// ── counter-observable controls: Button / Container / Chip / Avatar ───────

fn rooted_button() -> (HeadlessHarness<WidgetApp>, Counter) {
    let c: Counter = Rc::new(Cell::new(0));
    let cc = Rc::clone(&c);
    let h = rooted(move || {
        let cc = Rc::clone(&cc);
        {
            let __w = button("Go");
            __w.clicked().listen(move |_| cc.set(cc.get() + 1));
            __w
        }
    });
    (h, c)
}

fn rooted_container() -> (HeadlessHarness<WidgetApp>, Counter) {
    let c: Counter = Rc::new(Cell::new(0));
    let cc = Rc::clone(&c);
    let h = rooted(move || {
        let cc = Rc::clone(&cc);
        {
            let __w = container().body(text("Region"));
            __w.clicked().listen(move |_| cc.set(cc.get() + 1));
            __w
        }
    });
    (h, c)
}

fn rooted_chip() -> (HeadlessHarness<WidgetApp>, Counter) {
    let c: Counter = Rc::new(Cell::new(0));
    let cc = Rc::clone(&c);
    let h = rooted(move || {
        let cc = Rc::clone(&cc);
        {
            let __w = chip("Tag");
            __w.clicked().listen(move |_| cc.set(cc.get() + 1));
            __w
        }
    });
    (h, c)
}

fn rooted_avatar() -> (HeadlessHarness<WidgetApp>, Counter) {
    let c: Counter = Rc::new(Cell::new(0));
    let cc = Rc::clone(&c);
    let h = rooted(move || {
        let cc = Rc::clone(&cc);
        {
            let __w = avatar("AB");
            __w.clicked().listen(move |_| cc.set(cc.get() + 1));
            __w
        }
    });
    (h, c)
}

/// Center of the (single) root control of kind `needle`.
fn ctrl_id(h: &HeadlessHarness<WidgetApp>, needle: &str) -> openapp_geo::WidgetId {
    find_first_by_type(h, needle)
}

// A counter control: right + middle release must NOT fire; left must fire once.
macro_rules! counter_control_arms {
    ($mod:ident, $build:ident, $ty:literal) => {
        mod $mod {
            use super::*;

            #[test]
            fn right_release_does_not_activate() {
                on_main(|| {
                    let (mut h, c) = $build();
                    let id = ctrl_id(&h, $ty);
                    press_release_center(&mut h, MouseButton::Right, id);
                    assert_eq!(
                        c.get(),
                        0,
                        "{}: a RIGHT-button release inside bounds must NOT fire on_click \
                         (A3-01) — only a LEFT release activates",
                        $ty
                    );
                });
            }

            #[test]
            fn middle_release_does_not_activate() {
                on_main(|| {
                    let (mut h, c) = $build();
                    let id = ctrl_id(&h, $ty);
                    press_release_center(&mut h, MouseButton::Middle, id);
                    assert_eq!(
                        c.get(),
                        0,
                        "{}: a MIDDLE-button release inside bounds must NOT fire on_click \
                         (A3-01)",
                        $ty
                    );
                });
            }

            #[test]
            fn left_release_activates() {
                on_main(|| {
                    let (mut h, c) = $build();
                    let id = ctrl_id(&h, $ty);
                    press_release_center(&mut h, MouseButton::Left, id);
                    assert_eq!(
                        c.get(),
                        1,
                        "{}: a LEFT release inside bounds MUST fire on_click exactly once \
                         (proves the gesture is live)",
                        $ty
                    );
                });
            }
        }
    };
}

counter_control_arms!(button_arms, rooted_button, "Button");
counter_control_arms!(container_arms, rooted_container, "Container");
counter_control_arms!(chip_arms, rooted_chip, "Chip");
counter_control_arms!(avatar_arms, rooted_avatar, "Avatar");

// ── SegmentedControl — selection is the observable ───────────────────────

fn rooted_segmented(initial: i32) -> (HeadlessHarness<WidgetApp>, Signal<i32>) {
    let sel: Signal<i32> = Signal::new(initial);
    let s = sel.clone();
    let h = rooted(move || {
        segmented_control(s.clone())
            .segment(0, "A")
            .segment(1, "B")
            .segment(2, "C")
    });
    (h, sel)
}

#[test]
fn segmented_left_release_selects_segment_under_cursor() {
    on_main(|| {
        let (mut h, sel) = rooted_segmented(-1);
        let id = find_first_by_type(&h, "SegmentedControl");
        // The center of a 3-segment control lands on segment 1.
        press_release_center(&mut h, MouseButton::Left, id);
        assert_eq!(
            sel.peek(),
            1,
            "LEFT release at the control center selects the segment under the cursor \
             (proves the gesture is live)"
        );
    });
}

#[test]
fn segmented_right_release_does_not_activate() {
    on_main(|| {
        let (mut h, sel) = rooted_segmented(-1);
        let id = find_first_by_type(&h, "SegmentedControl");
        press_release_center(&mut h, MouseButton::Right, id);
        assert_eq!(
            sel.peek(),
            -1,
            "A RIGHT release must NOT change the SegmentedControl selection (A3-01) — \
             it stays at the sentinel -1"
        );
    });
}

// ── Radio — the CORRECT sibling + the card's sabotage witness ─────────────

fn rooted_radio(initial: i32) -> (HeadlessHarness<WidgetApp>, Signal<i32>) {
    let sel: Signal<i32> = Signal::new(initial);
    let s = sel.clone();
    let h = rooted(move || {
        radio_group(s.clone())
            .option(0, "A")
            .option(1, "B")
            .option(2, "C")
    });
    (h, sel)
}

#[test]
fn radio_left_release_selects_option_under_cursor() {
    on_main(|| {
        // Sentinel 100 selects nothing initially; a left click on the FIRST
        // published radio-option node selects it.
        let (mut h, sel) = rooted_radio(100);
        let p = first_role_center(&h, openapp_a11y::AxRole::RadioButton);
        press_release_at(&mut h, MouseButton::Left, p);
        assert_ne!(
            sel.peek(),
            100,
            "LEFT release on a radio option selects it (proves the gesture is live \
             at this exact point — the point the RIGHT witness reuses)"
        );
    });
}

/// GREEN at HEAD (radio.rs filters `MouseButton::Left`). The card's sabotage
/// (remove that filter) turns THIS test RED — it reuses the exact option
/// point the left witness proves selectable.
#[test]
fn radio_right_release_does_not_activate() {
    on_main(|| {
        let (mut h, sel) = rooted_radio(100);
        let p = first_role_center(&h, openapp_a11y::AxRole::RadioButton);
        press_release_at(&mut h, MouseButton::Right, p);
        assert_eq!(
            sel.peek(),
            100,
            "A RIGHT release must NOT change the RadioGroup selection — radio.rs \
             filters MouseButton::Left. (Sabotage: drop that filter -> RED.)"
        );
    });
}
