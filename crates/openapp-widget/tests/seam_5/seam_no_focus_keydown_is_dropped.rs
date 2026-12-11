// SEAM: No-focus non-spatial events are DROPPED (§5.2 / §5.6 step 3) — ARCH docs/ARCHITECTURE.md §5.2 "If no widget has focus, events are dropped."
//
//! BEHAVIORAL conformance witness for the ARCHITECTURE.md §5.2 / §5.6-step-3
//! "no-focus drop" contract.
//!
//! # The canonical contract (ARCHITECTURE.md §5.2 / §5.6 / INV4)
//!
//! For events without a spatial target (keyboard / IME), the runtime
//! resolves the dispatch path from the *focused* widget:
//!
//! > 1. Focus check: route a key directly to the focused widget's handler.
//! > 2. If the focused widget returns `Ignored`, bubble to ancestors.
//! > 3. **If no widget has focus, events are dropped.**
//!
//! Step 3 — a non-spatial event arriving while focus is `None` — is the
//! behavior this witness pins. The code is already correct: with no focused
//! widget, `Runtime::dispatch_event` resolves the non-spatial target path to
//! the EMPTY slice (`runtime.rs` non-spatial arm, `FocusManager::focused()
//! == None => Vec::new()`), and `dispatch::dispatch` returns
//! `EventResult::Ignored` on the empty-path split-last guard WITHOUT calling
//! any `Widget::handle`. No prior test drove this whole path through the
//! real `Runtime::dispatch_event`, so this closes the §5.2 coverage gap.
//!
//! # Why this is band-aid-immune (the assertion is the REAL effect)
//!
//! The observable is the ordered handler-invocation LOG of a real focusable
//! widget, not a return-value / trace proxy. The widget is present, mounted,
//! and focusable — the ONLY reason it must not run is that it is not focused.
//! A regression that "helpfully" fell back to delivering the key to some
//! widget anyway (e.g. the root, or the last-focused, or a hit-test default)
//! would push an entry into the log and FAIL this test. So:
//!   * `result == Ignored` pins the documented return value, AND
//!   * the EMPTY log pins that no handler body actually ran.
//! Both must hold; greening one by weakening the other is impossible because
//! the log records the genuine `handle()` executions.
//!
//! # Key choice
//!
//! The driving event is a plain `KeyDown { Key::Character("a"),
//! Modifiers::NONE }` — a real printable keystroke that the runtime's
//! framework-chrome ladder (Cmd-F/G/P, Esc, Tab/Shift-Tab, IME, file-drop,
//! FindBar) does NOT intercept, so it reaches the generic non-spatial
//! `target_path` construction — the exact §5.2 seam. No popup / dialog /
//! FindBar is mounted, so no ladder arm claims it first.
//!
//! Run: `cargo test -p openapp-widget --test seam_no_focus_keydown_is_dropped`

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_platform::event::{EventResult, UiEvent};
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, PaintCtx, Renderable, Runtime, Widget};

// ───────────────────────────────────────────────────────────────────
// Singleton worker thread — `openapp-signals` enforces a process-global
// single-threaded contract (P0.3); `cargo test` runs tests in parallel.
// Mirror the established pattern (see
// `tests/seam_gate_8_keyboard_bubbles_to_ancestor.rs`) and route every
// `SignalScope` / `Runtime` touch through one worker.
// ───────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

/// Shared ordered log of every `handle()` invocation. `Rc<RefCell<..>>`
/// because fixtures are `Box<dyn Widget>` + `&self` everywhere (ARCH §3.2).
type Log = Rc<RefCell<Vec<&'static str>>>;

// ───────────────────────────────────────────────────────────────────
// `LoggingLeaf` — a real FOCUSABLE leaf that records every `handle()`
// call into the shared log. It is mounted as the root and is fully
// eligible to receive keyboard events — the ONLY thing keeping it out of
// the dispatch path is that nothing focused it. If the no-focus-drop
// contract regressed and the key were delivered anyway, this widget's
// name would appear in the log.
// ───────────────────────────────────────────────────────────────────

struct LoggingLeaf {
    name: &'static str,
    log: Log,
}

impl Renderable for LoggingLeaf {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for LoggingLeaf {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _: &mut EventCtx<'_>,
        _e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        self.log.borrow_mut().push(self.name);
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        // Eligible to be focused — so the ONLY reason it must not run is
        // that no focus was seeded. This makes the empty-log assertion a
        // genuine no-focus-drop witness, not an artifact of unfocusability.
        true
    }

    fn type_name(&self) -> &'static str {
        "LoggingLeaf"
    }
}

/// SEAM — §5.2 / §5.6 step 3: a non-spatial (keyboard) event dispatched
/// while NO widget has focus MUST be dropped — `dispatch_event` returns
/// `Ignored` and NO widget's `handle()` runs.
///
/// GREEN today (the code is correct): with `focused() == None`, the
/// non-spatial dispatch arm resolves an EMPTY target path and
/// `dispatch::dispatch` returns `Ignored` on its empty-path guard without
/// invoking any handler. This witness closes the §5.2 coverage gap by
/// driving that path end-to-end through the real `Runtime::dispatch_event`.
#[test]
fn no_focus_keydown_is_dropped_returns_ignored_and_runs_no_handler() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let log: Log = Rc::new(RefCell::new(Vec::new()));

            // A real, focusable widget mounted as the root. It is fully
            // eligible to receive keyboard events — we deliberately do NOT
            // focus it.
            let leaf = LoggingLeaf {
                name: "leaf",
                log: Rc::clone(&log),
            };

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(52).unwrap()));
            let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(leaf));
            runtime.set_root(root_id);

            // PRECONDITION: focus is None. No programmatic `focus()`, no
            // interceptor, no click-to-focus has run — so the non-spatial
            // dispatch arm will resolve an EMPTY target path.
            assert_eq!(
                runtime.focus().focused().map(|h| h.id()),
                None,
                "precondition: no widget is focused before dispatch (the \
                 §5.2 no-focus condition under test)"
            );

            // Drive the canonical scenario: a plain printable keystroke the
            // framework-chrome ladder does NOT intercept (not Tab / Esc /
            // Cmd-chord), with no popup / dialog / FindBar mounted — so it
            // reaches the generic non-spatial `target_path` construction.
            let result = runtime.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("a".to_string()),
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );

            // (a) The documented return value: with no focus the event is
            // dropped, so dispatch returns `Ignored`.
            assert_eq!(
                result,
                EventResult::Ignored,
                "ARCH §5.2: a non-spatial event dispatched with no focused \
                 widget must be DROPPED — `dispatch_event` returns `Ignored`."
            );

            // (b) THE SHIP-GATE ASSERTION — no handler ran. The mounted,
            // focusable leaf must NOT have seen the key: with focus `None`,
            // the non-spatial path is empty and `dispatch::dispatch`
            // short-circuits on the empty-path guard before any
            // `Widget::handle`. A regression that fell back to
            // delivering the key to *some* widget (root / last-focused /
            // hit-test default) would push "leaf" into this log and FAIL.
            let observed = log.borrow().clone();
            assert!(
                observed.is_empty(),
                "ARCH §5.2 (§5.6 step 3): with no focused widget the key \
                 must be DROPPED — NO `Widget::handle` may run. But the \
                 handler log is non-empty: {observed:?}. Some widget received \
                 the keystroke despite there being no focus, violating the \
                 no-focus-drop contract."
            );
        });
    });
}
