//! Phase 6.4 AIRTIGHT (BUTTON-TOOLTIP #5, P1) — the `.shortcut()` accelerator
//! must fire on the REAL lowercase logical key winit delivers.
//!
//! # The bug this pins (band-aid-immune, BEHAVIORAL)
//!
//! By convention `Button::new("Save").shortcut(CMD+"S")` stores the shortcut
//! key UPPERCASE — `Key::Character("S")` — because the menu-glyph `Display`
//! uppercases (`shortcut.rs:99-107`). But winit (and the platform translate
//! layer) delivers the LOWERCASE logical key for an un-shifted alpha press:
//! `Key::Character("s")`. The pre-fix `shortcut_matches` compares the stored
//! key with the event key by EXACT `PartialEq` (`button.rs:1047`
//! `if &sc.key != key { return false; }`), so `"S" != "s"` → the headline
//! accelerator NEVER fires on a real keypress.
//!
//! The existing dispatch witness
//! (`behav_p64_button_shortcut_dispatch_and_hint.rs`) FALSE-GREENED this: it
//! synthesizes the matching `KeyDown` with `Key::Character("S".into())`
//! (UPPERCASE), so its exact-eq comparison passes even on the broken tree.
//! This witness dispatches the LOWERCASE `"s"` that real input carries.
//!
//! ## ARM 1 — the lowercase real keypress fires `on_click`
//!
//! `Button("Save").shortcut(CMD+"S")` + a `KeyDown{ Key::Character("s"),
//! CMD, repeat:false }` (the real un-shifted input) flips the user's spy
//! `Cell<bool>` true via the production `Widget::handle` dispatch arm.
//!
//! ## ARM 2 — the negative arm forecloses the band-aid
//!
//! The SAME lowercase `"s"` WITHOUT the `⌘` modifier must NOT fire — so a
//! "case-fold everything / match any character" band-aid that dropped the
//! modifier check is still re-RED.
//!
//! ## ARM 3 — non-Character keys keep EXACT matching
//!
//! The fix is scoped: ONLY `Character`-vs-`Character` folds case. A stored
//! `ArrowLeft` shortcut must NOT fire on an `ArrowRight` event (a band-aid
//! that made ALL key comparisons loose would re-RED here).
//!
//! # AP#18 revert-replay
//!
//! Revert `shortcut_matches` to the exact `&sc.key != key` compare → ARM 1's
//! lowercase `⌘s` no longer flips the spy → re-RED.
//!
//! Run (single named target only):
//! ```text
//! export CARGO_TARGET_DIR=/tmp/p64-airtight-target
//! cargo test -p openapp-widgets --features __test-support \
//!   --test harden_p64_button_shortcut_case_insensitive
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::cell::Cell;
use std::rc::Rc;

use openapp_platform::{Key, Modifiers, Shortcut};
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, InterceptionStack, UiEvent, Widget};
use openapp_widgets::Button;

use common::on_main;

const LABEL: &str = "Save";

/// The `⌘S` shortcut STORED UPPERCASE — the convention the menu-glyph
/// `Display` enforces (`shortcut.rs`). Real keypresses arrive lowercase.
fn cmd_s_uppercase() -> Shortcut {
    Shortcut::new(Modifiers::CMD, Key::Character("S".into()))
}

/// Dispatch ONE `UiEvent` through the real production `Widget::handle`.
fn dispatch(scope: &SignalScope, button: &Button, e: &UiEvent<openapp_geo::space::Committed>) {
    let mut interception = InterceptionStack::default();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
    let _ = button.handle(&mut ctx, e);
}

#[test]
fn lowercase_real_keypress_fires_uppercase_stored_shortcut() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let fired = Rc::new(Cell::new(false));
            let fired_c = Rc::clone(&fired);
            let button = Button::new(LABEL).shortcut(cmd_s_uppercase());
            let _sub_button_clicked = button.clicked().subscribe(move |_| fired_c.set(true));

            // ARM 2 (negative, dispatched FIRST): lowercase `s`, no ⌘.
            let bare_s = openapp_platform::input_recipe::KeyDown {
                key: Key::Character("s".into()),
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build();
            dispatch(&scope, &button, &bare_s);
            assert!(
                !fired.get(),
                "a bare lowercase `s` (no ⌘) must NOT fire on_click — the \
                 modifier check still gates dispatch after the case-fold fix.",
            );

            // ARM 1: the REAL lowercase `⌘s` winit delivers.
            let cmd_lower_s = openapp_platform::input_recipe::KeyDown {
                key: Key::Character("s".into()),
                modifiers: Modifiers::CMD,
                repeat: false,
            }
            .build();
            dispatch(&scope, &button, &cmd_lower_s);
            openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
            assert!(
                fired.get(),
                "a real `⌘s` (LOWERCASE logical key — what winit actually \
                 delivers for an un-shifted alpha) must fire the UPPERCASE-\
                 stored `⌘S` shortcut. The pre-fix exact `\"S\" != \"s\"` \
                 compare (button.rs:1047) drops the headline accelerator.",
            );
        });
    });
}

#[test]
fn non_character_keys_keep_exact_matching() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let fired = Rc::new(Cell::new(false));
            let fired_c = Rc::clone(&fired);
            // Stored shortcut on a NON-Character key.
            let button = Button::new(LABEL).shortcut(Shortcut::new(Modifiers::CMD, Key::ArrowLeft));
            let _sub_button_clicked = button.clicked().subscribe(move |_| fired_c.set(true));

            // A DIFFERENT non-character key must NOT fire — the fix folds
            // case ONLY for Character-vs-Character; everything else stays
            // exact. A loose-everything band-aid would fire here.
            let other = openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowRight,
                modifiers: Modifiers::CMD,
                repeat: false,
            }
            .build();
            dispatch(&scope, &button, &other);
            assert!(
                !fired.get(),
                "ArrowRight must NOT fire an ArrowLeft shortcut — the \
                 case-fold is scoped to Character keys only.",
            );

            // The exact key DOES fire (sanity: non-character path still works).
            let exact = openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowLeft,
                modifiers: Modifiers::CMD,
                repeat: false,
            }
            .build();
            dispatch(&scope, &button, &exact);
            openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
            assert!(
                fired.get(),
                "an exact ArrowLeft ⌘ keypress must fire its ArrowLeft shortcut.",
            );
        });
    });
}

#[test]
fn uppercase_event_still_matches_uppercase_stored() {
    // Symmetry: the case-fold must not REGRESS the synthetic-uppercase path
    // the original witness drove (an AT-synthesized or already-uppercase
    // logical key must still match).
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let fired = Rc::new(Cell::new(false));
            let fired_c = Rc::clone(&fired);
            let button = Button::new(LABEL).shortcut(cmd_s_uppercase());
            let _sub_button_clicked = button.clicked().subscribe(move |_| fired_c.set(true));
            let cmd_upper_s = openapp_platform::input_recipe::KeyDown {
                key: Key::Character("S".into()),
                modifiers: Modifiers::CMD,
                repeat: false,
            }
            .build();
            dispatch(&scope, &button, &cmd_upper_s);
            openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
            assert!(
                fired.get(),
                "uppercase `⌘S` must still match (no regression)."
            );
        });
    });
}

// ── PROPTEST — shortcut_matches case-invariance for Character on both sides,
//    exactness for the modifier bits, scoped to the Character variant. ──
//
// We exercise the PUBLIC dispatch path (no private fn access) over a matrix
// of (stored-case, event-case, modifier) and assert the case of the
// Character payload never changes the match outcome when the modifiers agree.
mod proptests {
    use super::*;
    use proptest::prelude::*;

    fn dispatch_fires(stored: Shortcut, ev_key: Key, ev_mods: Modifiers) -> bool {
        on_main(move || {
            let scope = SignalScope::new();
            scope.run(|| {
                let fired = Rc::new(Cell::new(false));
                let fired_c = Rc::clone(&fired);
                let button = Button::new(LABEL).shortcut(stored);
                let _sub_button_clicked = button.clicked().subscribe(move |_| fired_c.set(true));
                let e = openapp_platform::input_recipe::KeyDown {
                    key: ev_key,
                    modifiers: ev_mods,
                    repeat: false,
                }
                .build();
                dispatch(&scope, &button, &e);
                openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
                fired.get()
            })
        })
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        /// For an ASCII alpha character with the SAME modifiers on both
        /// sides, the match outcome is INVARIANT to the case of either the
        /// stored or the event key payload.
        #[test]
        fn character_match_is_case_invariant(
            ch in prop::sample::select(vec!['a', 'b', 'q', 'x', 'z']),
            stored_upper in any::<bool>(),
            event_upper in any::<bool>(),
        ) {
            let stored_s = if stored_upper { ch.to_ascii_uppercase() } else { ch }.to_string();
            let event_s = if event_upper { ch.to_ascii_uppercase() } else { ch }.to_string();
            let stored = Shortcut::new(Modifiers::CMD, Key::Character(stored_s));
            let fired = dispatch_fires(
                stored,
                Key::Character(event_s),
                Modifiers::CMD,
            );
            prop_assert!(
                fired,
                "same char (case-insensitive) + same modifiers must always match",
            );
        }

        /// A DIFFERENT character never matches regardless of case.
        #[test]
        fn different_character_never_matches(
            stored_ch in prop::sample::select(vec!['a', 'b', 'c']),
            event_ch in prop::sample::select(vec!['x', 'y', 'z']),
        ) {
            let stored = Shortcut::new(
                Modifiers::CMD,
                Key::Character(stored_ch.to_ascii_uppercase().to_string()),
            );
            let fired = dispatch_fires(
                stored,
                Key::Character(event_ch.to_string()),
                Modifiers::CMD,
            );
            prop_assert!(!fired, "distinct chars must never match");
        }
    }
}
