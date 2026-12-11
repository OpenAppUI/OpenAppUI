//! **Owner ruling #1 (A6-15, W3) re-point.** `ModalDialog::on_dismiss` is gone:
//! the close notification IS the `visible` Signal's `true -> false` edge, on
//! every path. Every "on_dismiss fired exactly once" assertion below now pins
//! "exactly one falling edge" through the testkit's `count_falling_edges_with`
//! spy — same counts, same paths, same reentrancy arms. The history below
//! describes the callback-era mechanism the runtime's every-close relay
//! (`ModalControl::on_dismiss`, now FormDialog-only) grew out of.
//!
//! **api-next-wave card nw2-modal-dismiss — the ModalDialog dismiss
//! notification fires on EVERY close, exactly once.**
//!
//! # What this pins (the BEHAVIOR CHANGE)
//!
//! Pre-fix, `on_dismiss` fired ONLY on the runtime's Esc / outside-click
//! dispatch arm. A programmatic `visible.set(false)` (an action-button close,
//! a controller flip, any caller-driven close) unmounted the modal WITHOUT
//! ever notifying `on_dismiss`. The card makes `on_dismiss` fire on EVERY
//! close — including the programmatic flip — while still firing EXACTLY ONCE
//! per close on the user-driven (Esc / scrim) paths (no double-fire), and
//! without any reentrant second firing when the app closes the dialog from
//! inside its own dismiss handler.
//!
//! # Why band-aid-immune
//!
//! Every witness drives an ACTUAL `Runtime` frame loop (build arena → set root
//! → flip `visible` / dispatch events → `tick`) and asserts ONLY the observable
//! `on_dismiss` invocation count captured in a caller-owned `Cell` — never an
//! internal dedup flag or mount-state field. It NEVER calls the `__p3_12_*`
//! __test-support hooks, so it exercises the production reconcile path a real app
//! runs.
//!
//! # RED before the fix
//!
//! - `dismiss_fires_once_on_programmatic_close` — pre-fix the programmatic
//!   `visible.set(false)` unmount fires `on_dismiss` ZERO times → asserts 1 →
//!   RED.
//! - `dismiss_no_reentrant_double_fire_programmatic` — pre-fix ZERO fires (the
//!   reentrant handler never runs) → asserts 1 → RED.
//!
//! The Esc / outside-click "exactly once" arms are GREEN pre-fix (they guard
//! the fix against introducing a double-fire) and stay GREEN after.
//!
//! # AP#18 revert-replay
//!
//! Neuter the `unmount_modal` visible-flip `on_dismiss` firing → the
//! programmatic-close arms RED again (count stays 0).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::{EventResult, Runtime, Widget};
use openapp_widgets::{modal_dialog, text, ModalDialog};
use openapp_widgets_testkit::{count_falling_edges_with, FallingEdges};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────────

fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_widgets_testkit::on_main(move || {
        static INIT: std::sync::Once = std::sync::Once::new();
        INIT.call_once(|| {
            openapp_text::install_default_text_model_registry_factory();
        });
        f()
    })
}

fn fresh_runtime() -> Runtime {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(1));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};
// Full-viewport `dialog_content_rect` = centered 60% → 480×360 at (160,120).
const OUTSIDE_PANEL: openapp_geo::Point = openapp_geo::Point::new(10.0, 10.0);

fn tick(runtime: &mut Runtime) {
    let mut painter = MockPainter::new();
    runtime.tick(&[], VIEWPORT, &mut painter);
}

/// Build a runtime rooted at a `ModalDialog` (`visible` initially false) whose
/// close notification — the `visible` Signal's falling edge (owner ruling #1:
/// there is no `on_dismiss`) — is counted. When `reentrant_close` is set, the
/// observer ALSO calls `visible.set(false)` from inside its own edge handling —
/// the edge-(c) "app closes from inside its own dismiss handling" scenario.
fn modal_root_rig(reentrant_close: bool) -> (Runtime, Signal<bool>, FallingEdges) {
    let mut runtime = fresh_runtime();
    let visible = runtime.scope_run(|| Signal::<bool>::new(false));
    let vis_for_handler = visible.clone();
    let dismiss_count = count_falling_edges_with(&visible, move || {
        if reentrant_close {
            // App re-asserts the close from inside its own dismiss
            // handling. Must NOT provoke a second edge.
            vis_for_handler.set(false);
        }
    });
    let dialog: ModalDialog =
        runtime.scope_run(|| modal_dialog(visible.clone(), text("Body")).title("Confirm"));

    let (root_id, _) = runtime.insert_dyn_scoped(Box::new(dialog) as Box<dyn Widget>);
    runtime.set_root(root_id);
    (runtime, visible, dismiss_count)
}

// ════════════════════════════════════════════════════════════════════════
// Edge arm (a) — programmatic `visible.set(false)` fires ONE falling edge.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn dismiss_fires_once_on_programmatic_close() {
    on_main(|| {
        let (mut runtime, visible, dc) = modal_root_rig(false);

        // Open → tick → mounts. No close yet: `visible` must NOT have fallen
        // (non-vacuous baseline).
        visible.set(true);
        tick(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 1, "[a pre] modal mounted");
        assert_eq!(
            dc.get(),
            0,
            "[a pre] `visible` must NOT fall merely on open"
        );

        // Programmatic close (an action-button / controller flip — NO Esc, NO
        // outside-click). The next tick observes the flip and unmounts.
        visible.set(false);
        tick(&mut runtime);
        assert_eq!(
            runtime.dialog_stack_depth(),
            0,
            "[a] the programmatic close must unmount the modal"
        );
        assert_eq!(
            dc.get(),
            1,
            "[a] a PROGRAMMATIC visible.set(false) close must produce a falling edge \
             exactly once (the every-close semantics) — pre-fix it fired 0"
        );

        // Idempotent: further ticks (dialog already closed) fire nothing more.
        tick(&mut runtime);
        tick(&mut runtime);
        assert_eq!(
            dc.get(),
            1,
            "[a] no further falling edge on subsequent ticks after close"
        );
    });
}

/// A full open→close→reopen→close cycle produces one falling edge PER close.
#[test]
fn dismiss_fires_once_per_close_across_reopen() {
    on_main(|| {
        let (mut runtime, visible, dc) = modal_root_rig(false);

        // Cycle 1.
        visible.set(true);
        tick(&mut runtime);
        visible.set(false);
        tick(&mut runtime);
        assert_eq!(dc.get(), 1, "[a-cycle] first close fired once");

        // Cycle 2 — reopen then close again.
        visible.set(true);
        tick(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 1, "[a-cycle] reopen remounts");
        assert_eq!(
            dc.get(),
            1,
            "[a-cycle] reopen must not produce a falling edge"
        );
        visible.set(false);
        tick(&mut runtime);
        assert_eq!(
            dc.get(),
            2,
            "[a-cycle] the SECOND close produces a falling edge again (once per close)"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// Edge arm (b) — user-driven close (Esc / scrim) fires EXACTLY once.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn dismiss_fires_once_on_escape_through_full_close() {
    on_main(|| {
        let (mut runtime, visible, dc) = modal_root_rig(false);
        visible.set(true);
        tick(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 1, "[b-esc pre] mounted");

        // Esc dismisses: the dispatch arm writes visible=false (ONE edge) + flips
        // visible=false.
        let r = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        assert_eq!(r, EventResult::Handled, "[b-esc] Esc consumed");
        assert!(!visible.peek(), "[b-esc] Esc flips visible=false");
        assert_eq!(
            dc.get(),
            1,
            "[b-esc] Esc produces the falling edge (the dispatch arm wrote visible=false)"
        );

        // The follow-up tick unmounts by observing the flip. It must NOT fire a
        // SECOND edge (the unmount writes nothing): still exactly one.
        tick(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 0, "[b-esc] unmounted");
        assert_eq!(
            dc.get(),
            1,
            "[b-esc] `visible` fell EXACTLY once across the full Esc close — \
             the visible-flip unmount must NOT double-fire what Esc already fired"
        );
    });
}

#[test]
fn dismiss_fires_once_on_outside_click_through_full_close() {
    on_main(|| {
        let (mut runtime, visible, dc) = modal_root_rig(false);
        visible.set(true);
        tick(&mut runtime);

        let r = runtime.dispatch_event(&{
            let __w606_input_0 = OUTSIDE_PANEL;
            let pos: openapp_geo::Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        assert_eq!(r, EventResult::Handled, "[b-scrim] outside-click consumed");
        assert!(
            !visible.peek(),
            "[b-scrim] outside-click flips visible=false"
        );
        assert_eq!(
            dc.get(),
            1,
            "[b-scrim] outside-click produces one falling edge"
        );

        tick(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 0, "[b-scrim] unmounted");
        assert_eq!(
            dc.get(),
            1,
            "[b-scrim] `visible` fell EXACTLY once across the full outside-click \
             close — the visible-flip unmount must NOT double-fire"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// Edge arm (c) — closing from INSIDE the dismiss handler must NOT double-fire.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn dismiss_no_reentrant_double_fire_programmatic() {
    on_main(|| {
        // The falling-edge observer itself re-asserts visible.set(false).
        let (mut runtime, visible, dc) = modal_root_rig(true);
        visible.set(true);
        tick(&mut runtime);
        assert_eq!(runtime.dialog_stack_depth(), 1, "[c-prog pre] mounted");

        // Programmatic close → the flip IS the edge → observer →
        // the handler re-sets visible=false. That reentrant flip must NOT
        // provoke a second firing.
        visible.set(false);
        tick(&mut runtime);
        assert_eq!(
            dc.get(),
            1,
            "[c-prog] closing from inside the dismiss handler must NOT double-fire"
        );

        // Settle: any further reconcile must not re-fire either.
        tick(&mut runtime);
        tick(&mut runtime);
        assert_eq!(
            dc.get(),
            1,
            "[c-prog] no reentrant loop — the edge count stays at exactly one"
        );
        assert_eq!(
            runtime.dialog_stack_depth(),
            0,
            "[c-prog] the modal is fully closed (no zombie mount)"
        );
    });
}

#[test]
fn dismiss_no_reentrant_double_fire_escape() {
    on_main(|| {
        let (mut runtime, visible, dc) = modal_root_rig(true);
        visible.set(true);
        tick(&mut runtime);

        // Esc → dispatch arm writes visible=false → observer re-sets visible=false
        // (already false). Then the tick unmounts. Across the whole thing:
        // exactly one firing.
        let r = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        assert_eq!(r, EventResult::Handled, "[c-esc] Esc consumed");
        tick(&mut runtime);
        tick(&mut runtime);
        assert_eq!(
            dc.get(),
            1,
            "[c-esc] Esc + a reentrant close-from-handler must produce a falling edge \
             exactly once (no double-handling, no reentrant loop)"
        );
        assert_eq!(runtime.dialog_stack_depth(), 0, "[c-esc] fully closed");
    });
}
