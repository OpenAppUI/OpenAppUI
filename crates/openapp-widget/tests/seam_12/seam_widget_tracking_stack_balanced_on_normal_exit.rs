//! BT-4 — `seam_widget_tracking_stack_balanced_on_normal_exit`
//! (P3.6 / SA78).
//!
//! **Producer:** A fixture widget whose `paint()` body returns
//! normally (no panic). The widget's body records the stack state
//! observed mid-paint into a sidecar [`Rc<Cell<Option<...>>>`] so the
//! test can inspect it post-paint.
//!
//! **Consumer:** [`openapp_signals::SignalRuntime::current_widget_tracking`].
//!
//! **Assertion (3 phases):**
//! 1. **Pre-paint:** `current_widget_tracking() == None` (stack empty
//!    before any widget body runs).
//! 2. **During paint:** the widget body's recorded observation is
//!    `Some((widget_id, FieldTag::PaintOnly))` — confirms the push
//!    fired AND the stack-top is what `Signal::get` would read.
//! 3. **Post-paint:** `current_widget_tracking() == None` (stack
//!    empty again — RAII guard popped on Drop).
//!
//! **Mutation-resistance pin.** Replace the
//! [`openapp_signals::WidgetTrackingGuard::drop`] body with `{}`;
//! Phase 3 of this test FAILS because the stack still has the entry
//! after paint returns.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::{FieldTag, SignalRuntime, SignalScope};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};

use openapp_test_worker::on_main;

/// Widget that records the widget-tracking stack-top mid-paint.
struct StackInspector {
    observed: Rc<Cell<Option<(WidgetId, FieldTag)>>>,
}

impl Renderable for StackInspector {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // While the widget body is executing, the widget-tracking
        // stack should have THIS widget on top (PaintOnly tag).
        let top = SignalRuntime::current_widget_tracking();
        self.observed.set(top);
    }
}

impl Widget for StackInspector {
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

#[test]
fn seam_widget_tracking_stack_balanced_on_normal_exit() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Phase 1: pre-paint — stack must be empty.
            assert!(
                SignalRuntime::current_widget_tracking().is_none(),
                "BT-4 pre-paint: stack must be empty before any widget \
                 body runs."
            );

            let observed = Rc::new(Cell::new(None));

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let widget = StackInspector {
                observed: Rc::clone(&observed),
            };
            let (id, _h) = runtime.arena_mut().insert(Box::new(widget));
            runtime.set_root(id);

            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });
            let mut spy = MockPainter::default();
            runtime.paint(&mut spy);

            // Phase 2: during paint — the widget body observed the
            // stack-top as `(id, PaintOnly)`.
            let mid_paint = observed.get();
            assert_eq!(
                mid_paint,
                Some((id, FieldTag::PaintOnly)),
                "BT-4 during-paint: widget body observed an unexpected \
                 widget-tracking stack-top. Expected (id, PaintOnly); \
                 got {mid_paint:?}. If `paint_subtree`'s push isn't \
                 firing, this assertion FAILS with None."
            );

            // Phase 3: post-paint — stack must be empty again (RAII
            // guard drop popped the entry).
            assert!(
                SignalRuntime::current_widget_tracking().is_none(),
                "BT-4 post-paint (LOAD-BEARING): after paint returns, \
                 the widget-tracking stack MUST be empty (RAII guard \
                 pop discipline). Mutation-resistance: if \
                 `WidgetTrackingGuard::drop` is replaced with `{{}}`, \
                 this assertion FAILS — the (id, PaintOnly) entry \
                 stays on the stack forever."
            );
        });
    });
}
