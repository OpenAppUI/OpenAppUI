//! **A key turns the focus ring on where a click focused** (card `w5-133`).
//!
//! The ring of a button-like control follows the user's input modality (rule
//! M, w5-130). A user who CLICKED a control and then works it with the
//! keyboard is on the keyboard: the control shows its ring from that key on
//! (the web's focus-visible). Before the card the modality was snapshotted
//! only when the focus MOVED, so a key that did not move it (Space, an arrow)
//! left the ring off.
//!
//! The keys (ruling (i), ONE predicate for the modality): every key counts
//! except a lone modifier key (Shift, Ctrl, Alt, Cmd, Caps Lock) and a Cmd /
//! Ctrl chord (a shortcut does not operate the control). A pointer press on
//! the already-focused control does not turn the ring off again: it stays
//! until the focus moves.
//!
//! Read as the focused node's `(FOCUS, FOCUS_POINTER)` bits (a ring shows iff
//! focused and not pointer), and the woken frame's damage:
//! 1. a click-focused Button, then Space / ArrowDown — the ring; a
//!    click-focused Checkbox, then ArrowDown — the ring;
//! 2. a Tab-focused control, then a key — unchanged (the ring stays);
//! 3. after a click, a lone Shift, a lone Cmd and a Cmd+S — still no ring;
//! 4. after a key turned the ring on, a click on the same control — the ring
//!    stays;
//! 5. the key alone wakes the window (`window_needs_redraw` read BEFORE the
//!    tick), and the woken frame repaints the focused control only.
//!
//! RED before the card: legs 1, 4 and 5 (the ring never turns on without a
//! focus move).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_platform::{headless::HeadlessHarness, App as _, Key, Modifiers, WindowId};
use openapp_widget::{pseudo, WidgetApp};
use openapp_widgets::Accessible as _;
use openapp_widgets::{button, checkbox, column};

use crate::common::on_main;

fn mount() -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(|| {
        WidgetApp::root(
            column()
                .child(button("first").accessibility_label("first"))
                .child(button("second").accessibility_label("second"))
                .child(
                    checkbox("third", openapp_signals::Signal::new(false))
                        .accessibility_label("third"),
                ),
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

fn node(h: &HeadlessHarness<WidgetApp>, label: &str) -> (WidgetId, Rect) {
    let hit = h
        .find(openapp_platform::query::Query::label(label))
        .unique_ax()
        .unwrap_or_else(|| panic!("{label} publishes"));
    (
        hit.widget_id().expect("a widget node"),
        hit.bounds.expect("bounds"),
    )
}

fn center(r: Rect) -> Point {
    Point::new(
        r.origin.x + r.size.width * 0.5,
        r.origin.y + r.size.height * 0.5,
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

const RING: (bool, bool) = (true, false);
const NO_RING: (bool, bool) = (true, true);

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a control focused by a click shows no ring; a key that does not move the focus (Space, ArrowDown) turns the user to the keyboard and the focused control shows its ring from that key on (Button, Checkbox)
#[test]
fn a_key_on_a_click_focused_control_turns_its_ring_on() {
    on_main(|| {
        let mut failures = Vec::new();
        for (label, k) in [
            ("first", Key::Space),
            ("first", Key::ArrowDown),
            ("third", Key::ArrowDown),
        ] {
            let mut h = mount();
            let id = {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = label;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let label: &str = __w606_input_1;

                let (id, r) = node(h, label);
                let _ = h.click_at(center(r));
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                id
            };
            if ring(&h, id) != NO_RING {
                failures.push(format!(
                    "{label} focused by a click: {:?}, want {NO_RING:?} (no ring)",
                    ring(&h, id)
                ));
            }
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = Modifiers::NONE;
                let __w606_input_2 = k.clone();
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                let key: Key = __w606_input_2;
                let _ = h.chord(modifiers, key);
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            if h.focused_widget() != Some(id) {
                failures.push(format!(
                    "{label}: {k:?} moved the focus — the leg needs a key that does not"
                ));
            } else if ring(&h, id) != RING {
                failures.push(format!(
                    "{label} focused by a click, then {k:?}: {:?}, want {RING:?} (the ring)",
                    ring(&h, id)
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-133 a key turns the ring on]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a control focused by Tab shows its ring, and a further key leaves it unchanged
#[test]
fn a_key_on_a_tab_focused_control_leaves_its_ring() {
    on_main(|| {
        let mut h = mount();
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Modifiers::NONE;
            let __w606_input_2 = Key::Tab;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            let key: Key = __w606_input_2;
            let _ = h.chord(modifiers, key);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        let id = h.focused_widget().expect("Tab focuses something");
        let after_tab = ring(&h, id);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Modifiers::NONE;
            let __w606_input_2 = Key::ArrowDown;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            let key: Key = __w606_input_2;
            let _ = h.chord(modifiers, key);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        let after_key = ring(&h, id);
        assert!(
            after_tab == RING && after_key == RING && h.focused_widget() == Some(id),
            "[w5-133 Tab] after Tab {after_tab:?}, after a further key {after_key:?}; want {RING:?} both"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=the modality's one predicate (ruling (i)): after a click, a lone Shift, a lone Cmd and a Cmd+S chord do not turn the user to the keyboard — the click-focused control keeps no ring
#[test]
fn a_lone_modifier_or_a_shortcut_leaves_the_pointer_modality() {
    on_main(|| {
        let mut failures = Vec::new();
        for (what, modifiers, k) in [
            ("a lone Shift", Modifiers::SHIFT, Key::Shift),
            ("a lone Cmd", Modifiers::CMD, Key::Meta),
            (
                "Cmd+S",
                Modifiers::NONE.with_cmd(true).with_accelerator(true),
                Key::Character("s".to_owned()),
            ),
        ] {
            let mut h = mount();
            let id = {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = "first";
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let label: &str = __w606_input_1;

                let (id, r) = node(h, label);
                let _ = h.click_at(center(r));
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                id
            };
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = modifiers;
                let __w606_input_2 = k;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                let key: Key = __w606_input_2;
                let _ = h.chord(modifiers, key);
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            if ring(&h, id) != NO_RING {
                failures.push(format!(
                    "a click-focused button, then {what}: {:?}, want {NO_RING:?} (no ring)",
                    ring(&h, id)
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-133 modifiers]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=once a key turned the ring on, a pointer press on the same focused control leaves it on — the ring turns off only with the next focus move
#[test]
fn a_click_on_the_focused_control_leaves_the_ring_on() {
    on_main(|| {
        let mut h = mount();
        let id = {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "first";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let label: &str = __w606_input_1;

            let (id, r) = node(h, label);
            let _ = h.click_at(center(r));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            id
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Modifiers::NONE;
            let __w606_input_2 = Key::ArrowDown;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            let key: Key = __w606_input_2;
            let _ = h.chord(modifiers, key);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        let after_key = ring(&h, id);
        let _ = {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "first";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let label: &str = __w606_input_1;

            let (id, r) = node(h, label);
            let _ = h.click_at(center(r));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            id
        };
        let after_click = ring(&h, id);
        assert!(
            after_key == RING && after_click == RING,
            "[w5-133 click after the key] after the key {after_key:?}, after a click on the same control {after_click:?}; \
             want {RING:?} both"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L8; kind=mechanism-witness; mechanism=the key that turns the modality wakes the window by itself (window_needs_redraw read BEFORE the tick — headless paints every tick) and the woken frame's damage lies on the focused control and its ring only
#[test]
fn the_key_wakes_the_window_and_repaints_the_focused_control_only() {
    on_main(|| {
        let mut h = mount();
        let id = {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "first";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let label: &str = __w606_input_1;

            let (id, r) = node(h, label);
            let _ = h.click_at(center(r));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            id
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let (_, bounds) = node(&h, "first");
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowDown,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyUp {
                key: Key::ArrowDown,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        let woke = h.app().window_needs_redraw(WindowId::MAIN);
        h.tick();
        let damage = h.last_damage_rects();
        // The ring stands a few pixels outside the control.
        let reach = Rect::new(
            bounds.origin.x - 8.0,
            bounds.origin.y - 8.0,
            bounds.size.width + 16.0,
            bounds.size.height + 16.0,
        );
        let inside = |r: &Rect| {
            r.origin.x >= reach.origin.x
                && r.origin.y >= reach.origin.y
                && r.origin.x + r.size.width <= reach.origin.x + reach.size.width
                && r.origin.y + r.size.height <= reach.origin.y + reach.size.height
        };
        assert!(
            woke && ring(&h, id) == RING && !damage.is_empty() && damage.iter().all(inside),
            "[w5-133 damage] the key woke the window: {woke}; the ring {:?}; the woken frame's damage {damage:?} — want \
             it non-empty and inside the focused control's reach {reach:?}",
            ring(&h, id)
        );
    });
}
