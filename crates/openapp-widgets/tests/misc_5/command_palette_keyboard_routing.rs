//! **Regression pin — signal-driven popup-stack mount routes the
//! keyboard to `CommandPalette` (2026-07-07).**
//!
//! The §30 palette wrapper is a zero-size, unfocused tree widget opened
//! by a visibility signal (a global shortcut / a button / a
//! programmatic `set(true)`) — none of which runs inside the wrapper's
//! own `Widget::handle`. Before the mount refactor the wrapper
//! inline-painted its body and never joined the popup stack, so the
//! runtime's non-spatial key router (pal-4, which visits ONLY
//! popup-stack bodies) never reached it: typing, arrows, and Enter were
//! dead in a live tree (every consumer — todo, statusbar, the action
//! palette — tested around it by writing `query.set(...)` directly).
//!
//! This test drives the PRODUCTION path with a real `Runtime`:
//!   1. `visible.set(true)` + `layout()` → the wrapper's
//!      `reconcile_mount` enqueues a deferred mount, drained at the end
//!      of the layout pass → the body joins the popup stack.
//!   2. Real `dispatch_event(KeyDown …)` → the pal-4 router delivers
//!      typing / ArrowDown / Enter to the mounted body.
//!   3. Enter fires `on_select` + closes; the next `layout()` reconcile
//!      dismisses the popup (stack depth 1 → 0).
//!
//! Reverting the mount (making the wrapper inline-paint again) turns
//! obs 2-4 RED: `query` never updates, `selected_index` never moves,
//! `on_select` never fires — the keyboard is stranded exactly as it was.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Once;

use openapp_geo::Size;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_signals::Signal;
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{column, CommandPalette};

/// Install the text-model + findable registry factories once per test binary.
/// Since Card CP-command-palette-embed-textfield the mounted palette embeds a
/// real `TextField`, which allocates its live `Caret` from the text-model
/// registry at `insert_dyn` — so the factory MUST be installed before mount.
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

#[derive(Clone, Debug)]
struct Cmd {
    name: String,
}
impl Cmd {
    fn vec(names: &[&str]) -> Vec<Cmd> {
        names
            .iter()
            .map(|n| Cmd {
                name: n.to_string(),
            })
            .collect()
    }
}
impl std::fmt::Display for Cmd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name)
    }
}

// SEAM-TEST-TAXONOMY: cell=D4 × L8; kind=mechanism-witness; mechanism=CommandPalette signal-driven popup-stack mount — visible.set(true)+layout mounts the body (pal-4 routes non-spatial keys), real KeyDown typing/ArrowDown/Enter reach it, Enter closes + next layout dismisses (stack 1→0). Revert (inline-paint, no mount) → query/selection/on_select all dead RED.
#[test]
fn visible_palette_mounts_and_receives_real_keyboard_dispatch() {
    common::on_main(|| {
        install_defaults();
        let items: Signal<Vec<Cmd>> = Signal::new(Cmd::vec(&["Alpha", "Beta", "Banana", "Cherry"]));
        let visible = Signal::new(false);
        let chosen: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
        let chosen_cb = chosen.clone();

        let palette = CommandPalette::new(visible.clone()).items(items);
        let _sub_palette_activated = palette
            .activated()
            .subscribe(move |c: &Cmd| *chosen_cb.borrow_mut() = Some(c.name.clone()));
        let query = palette.query_signal();
        let selected = palette.cursor_signal();

        // Mount the palette wrapper as the window root.
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
        let root = runtime.scope_run(|| column().child(palette));
        let (root_id, _) = runtime.insert_dyn_scoped(Box::new(root) as Box<dyn Widget>);
        runtime.set_root(root_id);

        // Closed: laying out must NOT mount anything.
        runtime.layout(VIEWPORT);
        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "a hidden palette must not mount a popup"
        );

        // ── Obs 1: open → the layout reconcile mounts the body. ──
        visible.set(true);
        openapp_signals::SignalRuntime::flush();
        runtime.layout(VIEWPORT);
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "[obs 1] visible.set(true) + layout must mount the palette body \
             on the popup stack (the signal-driven mount). Without it the \
             non-spatial key router never reaches the body."
        );

        // ── Obs 2: real typing routes to the focused embedded field. ──
        // Card CP-command-palette-embed-textfield: the palette body yields
        // editing keys, so the TextInput falls through the popup-body route to
        // the auto-focused embedded field, which writes the bound query.
        assert_eq!(
            runtime.dispatch_event(&{
                let __w606_input_0 = "b";
                let s: &str = __w606_input_0;
                openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build()
            }),
            openapp_widget::EventResult::Handled
        );
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            query.peek(),
            "b",
            "[obs 2] a real TextInput must fall through to the focused embedded \
             field and update the bound query"
        );
        // "b" narrows to Beta + Banana (fuzzy); ArrowDown moves selection.
        runtime.layout(VIEWPORT); // recompute the filtered set
        assert_eq!(selected.peek(), Some(0), "selection starts at row 0");
        runtime.dispatch_event(&{
            let __w606_input_0 = Key::ArrowDown;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            selected.peek(),
            Some(1),
            "[obs 2] ArrowDown through real dispatch advances the selection"
        );

        // ── Obs 3: Enter fires on_select (by value) + closes. ──
        runtime.dispatch_event(&{
            let __w606_input_0 = Key::Enter;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert!(
            chosen.borrow().is_some(),
            "[obs 3] Enter through real dispatch must fire on_select"
        );
        assert!(!visible.peek(), "[obs 3] Enter closes the palette");

        // ── Obs 4: the next layout reconcile dismisses the popup. ──
        runtime.layout(VIEWPORT);
        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "[obs 4] closing (visible=false) + layout must dismiss the \
             mounted popup (stack 1 -> 0) — no leaked focus scope"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D4 × L8; kind=mechanism-witness; mechanism=Escape through the runtime popup-stack arm dismisses the mounted palette AND the on_dismiss resets visible=false + clears mount tracking (no double-dismiss on the next layout reconcile)
#[test]
fn escape_dismisses_mounted_palette_and_reconcile_stays_consistent() {
    common::on_main(|| {
        install_defaults();
        let items: Signal<Vec<Cmd>> = Signal::new(Cmd::vec(&["One", "Two"]));
        let visible = Signal::new(true);
        let palette = CommandPalette::new(visible.clone()).items(items);

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(2).unwrap()));
        let root = runtime.scope_run(|| column().child(palette));
        let (root_id, _) = runtime.insert_dyn_scoped(Box::new(root) as Box<dyn Widget>);
        runtime.set_root(root_id);

        // Open-mount.
        openapp_signals::SignalRuntime::flush();
        runtime.layout(VIEWPORT);
        assert_eq!(runtime.popup_stack_depth(), 1, "palette mounted");

        // Escape through the real runtime popup-stack dismiss arm.
        runtime.dispatch_event(&{
            let __w606_input_0 = Key::Escape;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "Escape dismissed the mounted palette through the Popup primitive"
        );
        assert!(
            !visible.peek(),
            "the popup on_dismiss drove visible=false (the D4 single source of truth)"
        );

        // The next reconcile must NOT try to dismiss again (mount tracking
        // was cleared by on_dismiss) and must NOT re-mount (visible=false).
        runtime.layout(VIEWPORT);
        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "reconcile stays consistent after a runtime-side dismiss — no \
             re-mount, no double-dismiss"
        );
    });
}
