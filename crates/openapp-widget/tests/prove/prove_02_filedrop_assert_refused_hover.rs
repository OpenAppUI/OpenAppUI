//! **PROVE BUG #02 [P1] — RED WITNESS (Style A).**
//!
//! ## Bug
//! `Runtime::dispatch_file_drop` (crates/openapp-widget/src/runtime.rs:7376)
//! opens with
//! ```ignore
//! debug_assert!(self.file_drop_hover_target.get().is_some(), ...);
//! ```
//! But `Runtime::dispatch_file_hover` (runtime.rs:7244) returns
//! `EventResult::Ignored` *without* setting `file_drop_hover_target`
//! whenever the hit widget does not opt into `FileDropTarget`
//! (the default `Widget::as_file_drop_target()` returns `None`) — or
//! when no widget on the hit path accepts the paths. So the perfectly
//! ordinary winit sequence `HoveredFile → DroppedFile` over a region
//! whose hit widget is a plain container / label / button leaves the
//! carrier `None`, and the *following* `FileDrop` trips the
//! `debug_assert!`.
//!
//! Tests are debug builds, so `debug_assertions` is on: on buggy
//! origin/main this **PANICS** at runtime.rs:7376.
//!
//! ## What this asserts (CORRECT post-fix behavior)
//! Inject `UiEvent::FileHovered` then `UiEvent::FileDrop` over a root
//! that is a PLAIN widget (no `FileDropTarget`). Assert:
//!   * neither dispatch panics, and
//!   * each returns `EventResult::Ignored` (nothing accepted the drop).
//!
//! ## Predicted origin/main outcome (RED)
//! The `runtime.dispatch_event(&UiEvent::FileDrop { .. })` call PANICS
//! with "P4.6 state-machine violation: FileDrop arrived with no prior
//! FileHovered" — the panic + its location at runtime.rs:7376 IS the
//! evidence. We deliberately do NOT use `#[should_panic]`; we let the
//! panic propagate so the cargo failure pins the defect. After the fix
//! (assert relaxed to tolerate a `None` carrier, or carrier set on the
//! refused-hover path) the dispatch returns `Ignored` and this is GREEN.
//!
//! ## Why this is not a tautology
//! We drive the GENUINE public dispatch entry point
//! (`Runtime::dispatch_event`) with the exact two-event winit sequence
//! a real app receives when a user drags a file over a non-drop-zone
//! region and releases. We never call the private `dispatch_file_drop`
//! or touch `file_drop_hover_target` directly. The assertions describe
//! observable behavior (return value + the absence of a panic), not the
//! internal carrier. A passing run can only mean the dispatcher
//! actually tolerates the refused-hover → drop sequence.
//!
//! Mirrors the harness idioms in
//! `crates/openapp-widget/tests/misc_6/file_drop_dispatch.rs` (singleton
//! main-thread worker, `MockPainter`, `Runtime::dispatch_event`,
//! `file_drop_hover_target_for_test`).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::path::PathBuf;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{EventResult, UiEvent, WindowId};
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};

// ─── Singleton worker thread routing (canonical pattern, copied from
//      file_drop_dispatch.rs — the openapp-signals runtime is
//      main-thread-pinned, so every test body runs on ONE worker
//      thread). ────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ─── PlainBox — a widget with NO FileDropTarget opt-in. ─────────────────────
//
// It fills the whole viewport so any hit-test resolves to it, but it
// uses the DEFAULT `Widget::as_file_drop_target()` (returns `None`),
// exactly like a real container / label / button. This is the realistic
// "drag a file over a non-drop region" target.
struct PlainBox;

impl Renderable for PlainBox {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for PlainBox {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "PlainBox"
    }
    // NOTE: intentionally does NOT override `as_file_drop_target`, so
    // the default `None` applies — the crux of the bug.
}

// ─── MockPainter (copied from file_drop_dispatch.rs). ───────────────────────

use openapp_paint::test_support::mock::MockPainter;
/// Build a runtime whose root is a `PlainBox` (no `FileDropTarget`)
/// filling the 200x200 viewport. Returns `(runtime, root_id)`.
fn build_runtime_with_plain_root() -> (Runtime, WidgetId) {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
    let (id, _h) = runtime.arena_mut().insert(Box::new(PlainBox));
    runtime.set_root(id);
    // Initial tick so widget bounds populate (the file-drop dispatch
    // arms hit-test like MouseDown against `WidgetBounds`).
    let viewport = Size {
        width: 200.0,
        height: 200.0,
    };
    let mut painter = MockPainter::default();
    runtime.tick(&[], viewport, &mut painter);
    (runtime, id)
}

const HOVER_POS: Point = Point::new(50.0, 50.0);
const DROP_POS: Point = Point::new(80.0, 80.0);

/// **RED WITNESS**: `FileHovered → FileDrop` over a plain (non-drop)
/// root must NOT panic; both dispatches resolve no accepting target and
/// return `Ignored`.
///
/// Origin/main: the `FileDrop` dispatch PANICS at runtime.rs:7376
/// (`debug_assert!(file_drop_hover_target.is_some())`) because the
/// preceding refused `FileHovered` never set the carrier.
#[test]
fn filedrop_after_refused_hover_over_plain_root_does_not_panic() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut runtime, _root_id) = build_runtime_with_plain_root();
            let path = PathBuf::from("/tmp/prove-02-dragged-file.txt");

            // 1. FileHovered over the plain root — no FileDropTarget on
            //    the hit path, so the runtime resolves no target and
            //    (the bug) leaves `file_drop_hover_target == None`.
            let r_hover = runtime.dispatch_event(&UiEvent::FileHovered {
                paths: vec![path.clone()],
                pos: HOVER_POS,
            });
            assert_eq!(
                r_hover,
                EventResult::Ignored,
                "FileHovered over a non-FileDropTarget root must resolve no target → Ignored"
            );

            // 2. FileDrop — the realistic winit `DroppedFile` that
            //    follows `HoveredFile`. On buggy origin/main this line
            //    PANICS at the debug_assert! (carrier is None). The
            //    correct behavior is to return Ignored (nothing
            //    accepted the drop).
            let r_drop = runtime.dispatch_event(&UiEvent::FileDrop {
                paths: vec![path],
                pos: DROP_POS,
            });
            assert_eq!(
                r_drop,
                EventResult::Ignored,
                "FileDrop over a non-FileDropTarget root must resolve no accepting \
                 widget and return Ignored — NOT trip the debug_assert"
            );

            // The carrier is clean after the drop: a cancel finds no hover to end.
            assert_eq!(
                runtime.dispatch_event(&UiEvent::FileHoveredCancelled),
                EventResult::Ignored,
                "after a no-target FileDrop, no file hover is in flight"
            );
        });
    });
}
