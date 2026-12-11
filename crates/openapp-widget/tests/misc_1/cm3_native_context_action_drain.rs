//! CM-3 — deferred native-context-menu action drain (openapp-widget).
//!
//! A macOS native `NSMenu` context menu (CM campaign) runs its selection
//! through AppKit's `popUpMenuPositioningItem:` NESTED MODAL TRACKING LOOP.
//! The fired `NSMenuItem`'s `Rc<dyn Fn()>` executes INSIDE that loop — a
//! point where NO `EventCtx` exists and the runtime's `RefCell`s may already
//! be borrowed by the winit event still on the stack. So the item closure
//! must ONLY enqueue (a bare thread_local push — no runtime borrow) and the
//! real work runs later, with a live `&mut EventCtx`, when the runtime drains
//! the queue at the start of the next dispatch tick.
//!
//! These are runtime-level behavioral witnesses for that queue + drain:
//!
//! (a) `enqueued_action_runs_on_next_dispatch_with_usable_event_ctx` —
//!     an action pushed via [`queue_native_context_menu_action`] runs on the
//!     next `dispatch_event`, and it runs with a USABLE production `EventCtx`
//!     (it calls `EventCtx::mount_popup`, whose effect — a popup on the
//!     runtime's popup stack — is observable AND is a silent no-op on the
//!     non-production `EventCtx::new` stub path, so a green here proves the
//!     drain built the production `new_with_popup_queue` ctx and reconciled
//!     its output through the runtime's drain pass).
//! (b) `enqueued_action_runs_exactly_once` — a single enqueue runs on the
//!     first dispatch tick and NOT on the second (taken + dropped).
//! (c) `queued_actions_run_in_fifo_order` — three enqueued actions run in
//!     push order on one dispatch tick.
//!
//! # Singleton-worker thread routing
//!
//! `openapp-signals` enforces a single-threaded contract via a process-global
//! `OnceLock<ThreadId>`; `cargo test` spawns a fresh OS thread per `#[test]`,
//! so every test that touches the runtime routes its body through one
//! singleton worker thread (the established P1.1 pattern).

use std::cell::{Cell, RefCell};
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_platform::{Modifiers, WindowId};
use openapp_signals::SignalScope;
use openapp_widget::{queue_native_context_menu_action, PaintCtx, Renderable, Runtime, Widget};

// ─── singleton worker thread ────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ─── minimal leaf root ──────────────────────────────────────────────────────

struct LeafRoot;

impl Renderable for LeafRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for LeafRoot {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.0,
            height: 100.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

fn none_mods() -> Modifiers {
    Modifiers::default()
}

fn build_runtime(raw_window_id: u64) -> Runtime {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw_window_id).unwrap()));
    let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(LeafRoot));
    runtime.set_root(root_id);
    runtime
}

// ─── (a) runs on next dispatch with a usable production EventCtx ─────────────

#[test]
fn enqueued_action_runs_on_next_dispatch_with_usable_event_ctx() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = build_runtime(30001);

            // Control: no popup is mounted before the action runs — isolating
            // the action below as the sole cause of the mount.
            assert_eq!(
                runtime.mounted_popup_ids().len(),
                0,
                "precondition: no popup mounted before the drain runs"
            );

            let run_count = Rc::new(Cell::new(0_u32));
            let rc = run_count.clone();

            // Enqueue OUTSIDE any dispatch — this mirrors the fired
            // `NSMenuItem` closure pushing from inside AppKit's nested
            // tracking loop (a bare thread_local push, no runtime borrow).
            queue_native_context_menu_action(move |ctx| {
                rc.set(rc.get() + 1);
                // Genuinely USE the &mut EventCtx: `mount_popup` routes through
                // the production ctx's WIRED popup-mount queue. It is a SILENT
                // NO-OP on the legacy `EventCtx::new` (queue-less) path, so an
                // observable mount here proves the drain handed us the
                // PRODUCTION `new_with_popup_queue` ctx AND reconciled its
                // popup-mount output through the runtime's drain pass.
                ctx.present_context_popup(openapp_widget::ContextPopup::new(
                    Point::new(10.0, 10.0),
                    |_| LeafRoot,
                ));
            });

            // The next dispatch tick drains + runs it.
            runtime.dispatch_event(&{
                openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(5.0, 5.0),
                    modifiers: none_mods(),
                }
                .build()
            });

            assert_eq!(
                run_count.get(),
                1,
                "the enqueued native-context action must run once on the next \
                 dispatch tick"
            );
            assert_eq!(
                runtime.mounted_popup_ids().len(),
                1,
                "the action's `EventCtx::mount_popup` must take effect — proving \
                 the drain ran it with a usable production EventCtx and reconciled \
                 the popup-mount output"
            );
        });
    });
}

// ─── (b) runs exactly once ───────────────────────────────────────────────────

#[test]
fn enqueued_action_runs_exactly_once() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = build_runtime(30002);

            let run_count = Rc::new(Cell::new(0_u32));
            let rc = run_count.clone();
            queue_native_context_menu_action(move |_ctx| {
                rc.set(rc.get() + 1);
            });

            // First tick drains + runs it.
            runtime.dispatch_event(&{
                openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(5.0, 5.0),
                    modifiers: none_mods(),
                }
                .build()
            });
            assert_eq!(
                run_count.get(),
                1,
                "first dispatch tick runs the action once"
            );

            // Second tick — the queue is empty (the action was taken + dropped),
            // so the count must NOT advance.
            runtime.dispatch_event(&{
                openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(5.0, 5.0),
                    modifiers: none_mods(),
                }
                .build()
            });
            assert_eq!(
                run_count.get(),
                1,
                "the action runs AT MOST once: a second dispatch tick must not \
                 re-run a drained action"
            );
        });
    });
}

// ─── (c) FIFO order ──────────────────────────────────────────────────────────

#[test]
fn queued_actions_run_in_fifo_order() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = build_runtime(30003);

            let order: Rc<RefCell<Vec<u32>>> = Rc::new(RefCell::new(Vec::new()));
            for tag in [1_u32, 2, 3] {
                let o = order.clone();
                queue_native_context_menu_action(move |_ctx| {
                    o.borrow_mut().push(tag);
                });
            }

            runtime.dispatch_event(&{
                openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(5.0, 5.0),
                    modifiers: none_mods(),
                }
                .build()
            });

            assert_eq!(
                &*order.borrow(),
                &[1, 2, 3],
                "queued native-context actions must run in FIFO (push) order"
            );
        });
    });
}
