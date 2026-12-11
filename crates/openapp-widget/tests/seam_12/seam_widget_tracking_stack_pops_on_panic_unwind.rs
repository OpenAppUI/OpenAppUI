//! BT-5 — `seam_widget_tracking_stack_pops_on_panic_unwind`
//! (P3.6 / SA78).
//!
//! **Producer:** A fixture widget whose `paint()` body calls
//! `signal.get()` (so the push fires + the read tracks) and then
//! `panic!("intentional")`.
//!
//! **Consumer:** [`openapp_signals::SignalRuntime::current_widget_tracking`]
//! after the unwind has propagated past the `paint_subtree` frame.
//!
//! **Assertion:** wrap `runtime.paint(...)` in
//! [`std::panic::catch_unwind`]; the panic IS caught; post-unwind the
//! widget-tracking stack is empty (the RAII guard's `Drop` fired during
//! stack-unwind even though the body panicked).
//!
//! **Mutation-resistance pin.** Replace
//! [`openapp_signals::WidgetTrackingGuard::drop`] with `{}`; this test
//! FAILS post-unwind because the entry stays on the stack.
//!
//! # Workspace-policy caveat
//!
//! Under `panic = "abort"` the unwind machinery is compiled out and
//! `catch_unwind` becomes a no-op (the panic terminates the process
//! before the assertion can fire). The test is gated on
//! `#[cfg(panic = "unwind")]` for that reason — on an `abort` profile
//! the test does not run, and the maker MUST file a registry-tracked
//! deferral if the workspace ever flips to `abort`.
//!
//! Per workspace `Cargo.toml`'s default profiles, `panic = "unwind"` is
//! the v0.1 baseline for both `dev` and `release` (no explicit
//! `panic = "abort"` is set anywhere in the workspace). The cfg gate
//! here is belt-and-braces against a future profile flip.

#![forbid(unsafe_code)]

#[cfg(panic = "unwind")]
use std::num::NonZeroU64;
#[cfg(panic = "unwind")]
use std::panic::AssertUnwindSafe;

#[cfg(panic = "unwind")]
use openapp_geo::Size;
#[cfg(panic = "unwind")]
use openapp_paint::test_support::MockPainter;
#[cfg(panic = "unwind")]
use openapp_platform::WindowId;
#[cfg(panic = "unwind")]
use openapp_signals::{Signal, SignalRuntime, SignalScope};
#[cfg(panic = "unwind")]
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};

#[cfg(panic = "unwind")]
use openapp_test_worker::on_main;

#[cfg(panic = "unwind")]
struct PanickingPaintReader {
    s: Signal<i32>,
}

#[cfg(panic = "unwind")]
impl Renderable for PanickingPaintReader {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Read the signal first so the stack-push fires before the
        // panic; if `paint_subtree` failed to push, the read here
        // would no-op and only the RAII drop would be exercised.
        // Reading + panicking exercises BOTH halves of the contract.
        let _ = self.s.get();
        panic!("BT-5 intentional panic inside PanickingPaintReader::paint");
    }
}

#[cfg(panic = "unwind")]
impl Widget for PanickingPaintReader {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 50.0,
            height: 50.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

#[cfg(panic = "unwind")]
#[test]
fn seam_widget_tracking_stack_pops_on_panic_unwind() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Pre-condition: stack starts empty.
            assert!(
                SignalRuntime::current_widget_tracking().is_none(),
                "BT-5 precondition: stack must be empty before the \
                 panicking paint runs."
            );

            let s = Signal::new(0_i32);

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let widget = PanickingPaintReader { s };
            let (_id, _h) = runtime.arena_mut().insert(Box::new(widget));
            runtime.set_root(_id);

            // Drive layout first (no panic in layout body for this
            // fixture).
            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });

            // Drive paint inside catch_unwind. The widget body panics;
            // we expect the unwind to propagate but the RAII guard
            // pops the stack on the way through `paint_subtree`'s
            // frame.
            let result = std::panic::catch_unwind(AssertUnwindSafe(|| {
                let mut spy = MockPainter::default();
                runtime.paint(&mut spy);
            }));
            assert!(
                result.is_err(),
                "BT-5: paint MUST panic (the fixture body panics \
                 intentionally to exercise the unwind path). Expected \
                 Err, got Ok."
            );

            // LOAD-BEARING — post-unwind the stack must be empty.
            // Mutation-resistance: replacing `WidgetTrackingGuard::drop`
            // with `{}` makes this assertion FAIL — the (id, PaintOnly)
            // entry stays on the stack forever, corrupting every
            // subsequent `Signal::get` attribution.
            assert!(
                SignalRuntime::current_widget_tracking().is_none(),
                "BT-5 (LOAD-BEARING): after unwind the widget-tracking \
                 stack MUST be empty. Without the RAII guard's Drop \
                 firing during stack-unwind, the entry stays — every \
                 subsequent Signal::get would attribute to a stale \
                 widget. Mutation-resistance: replacing \
                 `WidgetTrackingGuard::drop` with `{{}}` makes this \
                 FAIL with Some(..)."
            );
        });
    });
}

// On a `panic = "abort"` profile the real test cannot run (catch_unwind is a
// no-op). This arm is `cfg(not(panic = "unwind"))`, so on the workspace's
// actual `unwind` baseline it is NOT compiled at all — the real test above is
// the one that runs. It exists only so that IF the workspace ever flips to
// `abort`, cargo's test listing still shows a 1-test count for this file
// (avoids the "0 tests" silent-pass that would mask such a flip).
#[cfg(not(panic = "unwind"))]
#[test]
#[ignore = "BT-5 requires panic = \"unwind\"; this placeholder arm is compiled only if the workspace profile is ever flipped to a non-unwind (e.g. \"abort\") profile — none is set today (the v0.1 baseline is \"unwind\", so the real test above runs). Registry-tracked deferral per the P3.6 card's estimate variance allowance."]
fn seam_widget_tracking_stack_pops_on_panic_unwind() {
    // Intentionally empty — compiled only under a non-unwind (e.g. "abort")
    // profile, where catch_unwind is a no-op and the real test cannot run.
}
