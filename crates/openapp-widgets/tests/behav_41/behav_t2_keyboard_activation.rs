//! **Card T2 · Auditor 1 (keyboard leg) — Space/Enter on a Tab-focused
//! activatable fires activation.** Pins A3-02 (a clickable `Avatar` joins the
//! Tab ring and publishes `AxRole::Button`, but has NO Space/Enter arm — a
//! keyboard-only user cannot activate it, WCAG 2.1.1).
//!
//! Real stack: the control is the arena root; `Tab` focuses it through the
//! runtime focus machinery; `Space`/`Enter` are dispatched KeyDown/KeyUp
//! pairs. The observable is a bound `Signal` / an `on_click` counter read
//! after the tick.
//!
//! ## Expected at bd20dafc7
//! * `avatar_space_activates` / `avatar_enter_activates` are **RED** — the
//!   avatar focuses (the pre-assert passes) but Space/Enter never fire
//!   `on_click` (counter stays 0). The real A3-02 defect.
//! * `button_space` / `button_enter` / `checkbox_space` / `switch_space` are
//!   GREEN — those widgets have the KeyDown arm. They also prove the harness's
//!   keyboard path is live (so the avatar RED is a real gap, not a dead
//!   dispatch) and are the auditor's teeth (removing a widget's Space/Enter
//!   arm turns its GREEN arm RED — see the report's sabotage evidence).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::WidgetId;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers};
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use openapp_widgets::{avatar, button, checkbox, switch};

use crate::behav_t2_common::*;

type Counter = Rc<Cell<u32>>;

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

/// Tab once and assert the sole focusable root is focused; return its id.
fn tab_focus_root(h: &mut HeadlessHarness<WidgetApp>, needle: &str) -> WidgetId {
    let id = find_first_by_type(h, needle);
    tab(h);
    assert_eq!(
        h.focused_widget(),
        Some(id),
        "{needle} must be Tab-focusable (A3-02: a clickable avatar DOES join the \
         Tab ring — the defect is that it is keyboard-DEAD once focused)"
    );
    id
}

// ── Avatar — the A3-02 defect ─────────────────────────────────────────────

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

#[test]
fn avatar_space_activates() {
    on_main(|| {
        let (mut h, c) = rooted_avatar();
        tab_focus_root(&mut h, "Avatar");
        {
            let __w606_h = &mut h;
            let __w606_key = Key::Space;
            let __w606_mods = Modifiers::NONE;
            let _ = {
                let _ = __w606_h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: __w606_key.clone(),
                        modifiers: __w606_mods,
                        repeat: false,
                    }
                    .build(),
                );
                __w606_h.tick()
            };
            let _ = {
                let _ = __w606_h.dispatch_event(
                    &openapp_platform::input_recipe::KeyUp {
                        key: __w606_key,
                        modifiers: __w606_mods,
                    }
                    .build(),
                );
                __w606_h.tick()
            };
        };
        assert_eq!(
            c.get(),
            1,
            "A focused clickable Avatar MUST fire on_click on Space (A3-02, WCAG 2.1.1) \
             — it currently has no Space/Enter arm"
        );
    });
}

#[test]
fn avatar_enter_activates() {
    on_main(|| {
        let (mut h, c) = rooted_avatar();
        tab_focus_root(&mut h, "Avatar");
        {
            let __w606_h = &mut h;
            let __w606_key = Key::Enter;
            let __w606_mods = Modifiers::NONE;
            let _ = {
                let _ = __w606_h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: __w606_key.clone(),
                        modifiers: __w606_mods,
                        repeat: false,
                    }
                    .build(),
                );
                __w606_h.tick()
            };
            let _ = {
                let _ = __w606_h.dispatch_event(
                    &openapp_platform::input_recipe::KeyUp {
                        key: __w606_key,
                        modifiers: __w606_mods,
                    }
                    .build(),
                );
                __w606_h.tick()
            };
        };
        assert_eq!(
            c.get(),
            1,
            "A focused clickable Avatar MUST fire on_click on Enter (A3-02, WCAG 2.1.1)"
        );
    });
}

// ── GREEN siblings: harness liveness + auditor teeth ──────────────────────

#[test]
fn button_space_activates() {
    on_main(|| {
        let c: Counter = Rc::new(Cell::new(0));
        let cc = Rc::clone(&c);
        let mut h = rooted(move || {
            let cc = Rc::clone(&cc);
            {
                let __w = button("Go");
                __w.clicked().listen(move |_| cc.set(cc.get() + 1));
                __w
            }
        });
        tab_focus_root(&mut h, "Button");
        {
            let __w606_h = &mut h;
            let __w606_key = Key::Space;
            let __w606_mods = Modifiers::NONE;
            let _ = {
                let _ = __w606_h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: __w606_key.clone(),
                        modifiers: __w606_mods,
                        repeat: false,
                    }
                    .build(),
                );
                __w606_h.tick()
            };
            let _ = {
                let _ = __w606_h.dispatch_event(
                    &openapp_platform::input_recipe::KeyUp {
                        key: __w606_key,
                        modifiers: __w606_mods,
                    }
                    .build(),
                );
                __w606_h.tick()
            };
        };
        assert_eq!(
            c.get(),
            1,
            "Button fires on_click on Space (proves the harness keyboard path is live; \
             sabotage: remove button.rs's Space/Enter arm -> RED)"
        );
    });
}

#[test]
fn button_enter_activates() {
    on_main(|| {
        let c: Counter = Rc::new(Cell::new(0));
        let cc = Rc::clone(&c);
        let mut h = rooted(move || {
            let cc = Rc::clone(&cc);
            {
                let __w = button("Go");
                __w.clicked().listen(move |_| cc.set(cc.get() + 1));
                __w
            }
        });
        tab_focus_root(&mut h, "Button");
        {
            let __w606_h = &mut h;
            let __w606_key = Key::Enter;
            let __w606_mods = Modifiers::NONE;
            let _ = {
                let _ = __w606_h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: __w606_key.clone(),
                        modifiers: __w606_mods,
                        repeat: false,
                    }
                    .build(),
                );
                __w606_h.tick()
            };
            let _ = {
                let _ = __w606_h.dispatch_event(
                    &openapp_platform::input_recipe::KeyUp {
                        key: __w606_key,
                        modifiers: __w606_mods,
                    }
                    .build(),
                );
                __w606_h.tick()
            };
        };
        assert_eq!(c.get(), 1, "Button fires on_click on Enter");
    });
}

#[test]
fn checkbox_space_toggles() {
    on_main(|| {
        let checked: Signal<bool> = Signal::new(false);
        let s = checked.clone();
        let mut h = rooted(move || checkbox("Agree", s.clone()));
        tab_focus_root(&mut h, "Checkbox");
        {
            let __w606_h = &mut h;
            let __w606_key = Key::Space;
            let __w606_mods = Modifiers::NONE;
            let _ = {
                let _ = __w606_h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: __w606_key.clone(),
                        modifiers: __w606_mods,
                        repeat: false,
                    }
                    .build(),
                );
                __w606_h.tick()
            };
            let _ = {
                let _ = __w606_h.dispatch_event(
                    &openapp_platform::input_recipe::KeyUp {
                        key: __w606_key,
                        modifiers: __w606_mods,
                    }
                    .build(),
                );
                __w606_h.tick()
            };
        };
        assert!(
            checked.peek(),
            "Checkbox toggles its bound Signal on Space (harness liveness + teeth)"
        );
    });
}

#[test]
fn switch_space_toggles() {
    on_main(|| {
        let on: Signal<bool> = Signal::new(false);
        let s = on.clone();
        let mut h = rooted(move || switch(s.clone()));
        tab_focus_root(&mut h, "Switch");
        {
            let __w606_h = &mut h;
            let __w606_key = Key::Space;
            let __w606_mods = Modifiers::NONE;
            let _ = {
                let _ = __w606_h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: __w606_key.clone(),
                        modifiers: __w606_mods,
                        repeat: false,
                    }
                    .build(),
                );
                __w606_h.tick()
            };
            let _ = {
                let _ = __w606_h.dispatch_event(
                    &openapp_platform::input_recipe::KeyUp {
                        key: __w606_key,
                        modifiers: __w606_mods,
                    }
                    .build(),
                );
                __w606_h.tick()
            };
        };
        assert!(
            on.peek(),
            "Switch toggles its bound Signal on Space (harness liveness + teeth)"
        );
    });
}
