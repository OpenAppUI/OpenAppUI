// SEAM-GATE #1: Cursor pipeline (§5.4) — WIRED (P1.12): MouseMove walks the hit-test path → Widget::cursor_icon → Window::set_cursor_icon. ARCH §5.4 L1905. This gate is now GREEN (it was RED until the §5.4 cursor pipeline landed; see architectural_debt.md).
//
//! BEHAVIORAL RED ship-gate for the §5.4 cursor pipeline migration.
//!
//! **Canonical path (ARCHITECTURE.md §5.4 L1905):**
//!   `MouseMove` → walk the hit-test path top-down, calling each
//!   widget's `Widget::cursor_icon(local_pos)`; the innermost
//!   `Some(icon)` wins → push it to the platform via
//!   `Window::set_cursor_icon`.
//!
//! **What ships today (HEAD):** `Runtime::dispatch_event_inner`'s
//! `MouseMove` arm (`src/runtime.rs:3568-3609`) ONLY flips the `HOVER`
//! pseudo-state bit. It NEVER resolves the cursor — it never calls
//! `widget.cursor_icon(...)` and never reaches a platform sink. The
//! `Widget::cursor_icon` trait method (`src/widget.rs:58`) and
//! `Window::set_cursor_icon` (`openapp-platform/src/window.rs:399`)
//! both exist, but the WIRING between them is absent: `cursor_icon`'s
//! only callers are the dead `#[cfg(test)]` widget impl at
//! `src/runtime.rs:7705` and the production widget overrides in
//! `openapp-widgets` (sidebar `EwResize`, text fields `IBeam`, …) whose
//! return values nothing consumes.
//!
//! **Why behavioral-SPY rather than a platform-sink assertion:** the
//! final sink `Window::set_cursor_icon` lives on the platform `Window`,
//! which the `Runtime` does NOT hold (the runtime owns a `WindowId` +
//! a `repaint_request` closure — there is no `self.window` field and no
//! cursor callback to inject a recording `Window` into). So a unit
//! test cannot observe the platform push without first inventing the
//! very wiring this gate guards. We instead pin the FIRST, behaviorally
//! reachable half of the canonical path: the runtime must, on
//! `MouseMove`, CALL the hovered widget's `cursor_icon` along the
//! hit-test path. We observe that with a spy widget that records every
//! `cursor_icon(&self, …)` invocation (the trait takes `&self`, so an
//! `Rc`-shared `Cell` recorder survives `arena.insert(Box::new(..))`,
//! mirroring the `ImeTestState` inspection-handle pattern in
//! `runtime.rs`'s inline tests).
//!
//! **GREEN since P1.12:** the §5.4 walk landed — the `MouseMove` arm now
//! resolves `widget.cursor_icon(local)` top-down and pushes the innermost
//! `Some` to the platform via the `set_cursor_icon_request` callback seam →
//! `WindowHandle::set_cursor_icon`. The runtime calls the spy during dispatch
//! and the recorder captures `Some(IBeam)` — the gate is GREEN. (The
//! "What ships today (HEAD)" notes above describe the pre-P1.12 unwired state.)
//!
//! Harness reuse: the `on_main` worker-thread + `SignalScope` +
//! `Runtime::new` / `arena_mut().insert` / `set_root` / `layout` /
//! `dispatch_event` construction is copied verbatim from
//! `tests/seam_pseudo_state_hover_enter_sets_hover_bit_on_mouse_move.rs`
//! (the existing P3.3 T1 boundary test), which drives the identical
//! `MouseMove` scenario.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_platform::{CursorIcon, EventResult, Modifiers, UiEvent, WindowId};
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, PaintCtx, Renderable, Runtime, Widget};

use openapp_test_worker::on_main;

/// Shared inspection handle for the spy widget. Held behind an `Rc` so
/// the test body retains it after `arena.insert(Box::new(widget))`
/// consumes the boxed widget (mirrors `runtime.rs`'s `ImeTestState`).
struct CursorSpyState {
    /// Count of `Widget::cursor_icon` invocations the runtime made
    /// during dispatch. Stays 0 until the §5.4 walk wires up.
    calls: Cell<u32>,
    /// The `local_pos` of the most recent `cursor_icon` call (so the
    /// gate can assert the runtime passed the in-bounds pointer
    /// position, not just that it called the method).
    last_local_pos: Cell<Option<openapp_geo::space::Point<openapp_geo::space::Local>>>,
    /// The icon this widget returns — the canonical resolver must
    /// surface it as the innermost `Some(icon)`.
    icon: CursorIcon,
}

/// Spy widget that returns a fixed `CursorIcon` and records every
/// `cursor_icon` invocation. 100×100 leaf; ignores all events.
struct CursorSpyWidget {
    state: Rc<CursorSpyState>,
}

impl CursorSpyWidget {
    fn new(icon: CursorIcon) -> (Self, Rc<CursorSpyState>) {
        let state = Rc::new(CursorSpyState {
            calls: Cell::new(0),
            last_local_pos: Cell::new(None),
            icon,
        });
        (
            Self {
                state: Rc::clone(&state),
            },
            state,
        )
    }
}

impl Renderable for CursorSpyWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for CursorSpyWidget {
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

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }

    /// The unwired sink. The canonical §5.4 resolver calls this while
    /// walking the hit-test path; today nothing in `dispatch_event`
    /// does, so the recorder below never fires.
    fn cursor_icon(
        &self,
        local_pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<CursorIcon> {
        self.state.calls.set(self.state.calls.get() + 1);
        self.state.last_local_pos.set(Some(local_pos));
        Some(self.state.icon)
    }
}

/// SEAM-GATE #1 — §5.4 cursor pipeline.
///
/// Drive a `MouseMove` over an `IBeam`-cursor widget and assert the
/// runtime resolved the cursor by CALLING `widget.cursor_icon(local)`
/// along the hit-test path (the first, behaviorally reachable half of
/// `MouseMove → Widget::cursor_icon → Window::set_cursor_icon`).
///
/// RED until the migration wires the resolution walk into
/// `Runtime::dispatch_event`.
#[test]
fn seam_gate_1_mouse_move_resolves_cursor_icon_via_hit_test_path() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(41).unwrap()));

            let (widget, spy) = CursorSpyWidget::new(CursorIcon::IBeam);
            let (id, _h) = runtime.arena_mut().insert(Box::new(widget));
            runtime.set_root(id);
            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });

            // Pre-condition: the runtime has not resolved any cursor yet.
            assert_eq!(
                spy.calls.get(),
                0,
                "pre-condition: cursor_icon must not have been called before any MouseMove"
            );

            // Canonical scenario: pointer moves to (50, 50), inside the
            // widget's [0,0]-[100,100] hit-test rect.
            let move_in = openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::space::Point::new(50.0, 50.0),
                modifiers: Modifiers::NONE,
            }
            .build();
            let _ = runtime.dispatch_event(&move_in);

            // CANONICAL ASSERTION (§5.4): on MouseMove the runtime MUST
            // walk the hit-test path and call the hovered widget's
            // `cursor_icon` to resolve the innermost `Some(icon)`.
            //
            // RED today: the MouseMove arm only flips the HOVER bit
            // (src/runtime.rs:3568-3609); it never calls cursor_icon, so
            // `calls` is still 0. GREEN once the §5.4 resolution walk
            // (P1.12) wires `widget.cursor_icon(local)` into dispatch and
            // pushes the result via `Window::set_cursor_icon`.
            assert!(
                spy.calls.get() >= 1,
                "ARCH §5.4 L1905: MouseMove must resolve the cursor by calling \
                 `Widget::cursor_icon(local_pos)` along the hit-test path \
                 (innermost `Some(icon)` wins, pushed via `Window::set_cursor_icon`). \
                 The hovered widget's `cursor_icon` was never called during dispatch \
                 — the cursor-resolution walk (P1.12) is unwired (calls = {}).",
                spy.calls.get()
            );

            // Stronger canonical pin: the runtime must pass the in-bounds
            // pointer position (widget-local), not a stale/zero coord.
            assert_eq!(
                spy.last_local_pos.get(),
                Some(openapp_geo::space::Point::new(50.0, 50.0)),
                "ARCH §5.4 L1905: the resolver must call `cursor_icon` with the \
                 pointer's widget-local position (50,50). Once §5.4 wires up, this \
                 pins that the runtime hands the hit-test local_pos through, not a \
                 default/zero point."
            );
        });
    });
}
