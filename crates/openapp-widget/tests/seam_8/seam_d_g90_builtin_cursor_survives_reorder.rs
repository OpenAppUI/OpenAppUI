//! **CLASS D / G90(b) — CONTROL witness for the cursor-walk reorder.**
//!
//! The G90(b) fix moves the §5.4 cursor-resolution walk from the pre-dispatch
//! pseudo-state block to AFTER the three-phase dispatch, so a
//! `declared cursor` that classifies against a hover signal written in `handle`
//! reads THIS move's committed value.
//!
//! This control pins that the reorder does NOT regress the common case: a
//! widget with NO `declared cursor` — only the built-in, position-aware
//! `Widget::cursor_icon(local_pos)` — resolves its cursor correctly on a SINGLE
//! move. `cursor_icon` reads only `local_pos` (which the walk already holds,
//! unchanged across a MouseMove dispatch), never a signal a `handle` body
//! writes, so it is order-independent — pre- or post-dispatch resolution give
//! the same answer. If the reorder ever broke built-in cursor resolution (e.g.
//! by dropping the walk, or losing the hit-test path), this goes RED.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_platform::{CursorIcon, EventResult, Modifiers, UiEvent, WindowId};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Runtime, Widget};

use openapp_test_worker::on_main;

const THRESHOLD: f32 = 50.0;

/// A leaf with NO `declared cursor` — it overrides ONLY the built-in
/// position-aware `cursor_icon`, resolving from the local pointer x (a splitter
/// resize-band shape). No signal, no `handle` write: order-independent.
struct BuiltinCursorLeaf;

impl Renderable for BuiltinCursorLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for BuiltinCursorLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 200.0,
            height: 200.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "BuiltinCursorLeaf"
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // Deliberately writes NOTHING — the built-in cursor must not depend on
        // any per-dispatch state a handler produces.
        EventResult::Ignored
    }

    fn cursor_icon(
        &self,
        local_pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<CursorIcon> {
        Some(if local_pos.x >= THRESHOLD {
            CursorIcon::Pointer
        } else {
            CursorIcon::Default
        })
    }
}

/// CLASS D / G90(b) CONTROL — one move into the built-in `Pointer` band
/// resolves `Pointer` on THAT move (no "hovers twice" for a signal-free cursor).
#[test]
fn builtin_cursor_resolves_on_the_first_move_after_reorder() {
    on_main(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(9101).unwrap()));
        let sink: Rc<dyn Fn(CursorIcon)> = Rc::new(|_icon: CursorIcon| {});
        runtime.bind_window_sink(std::rc::Rc::new(
            openapp_widget::test_support::RecordingWindowSink::with_observer({
                let callback: std::rc::Rc<dyn Fn(openapp_geo::CursorIcon)> = sink;
                std::rc::Rc::new(move |event| match event {
                    openapp_widget::test_support::WindowSinkEvent::CursorIcon(value) => {
                        callback(value);
                        true
                    }
                    _ => true,
                })
            }),
        ));

        let (id, _h) = runtime.arena_mut().insert(Box::new(BuiltinCursorLeaf));
        runtime.set_root(id);
        runtime.layout(Size {
            width: 200.0,
            height: 200.0,
        });

        // ONE move to x = 90 (>= THRESHOLD).
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(90.0, 10.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            runtime.last_resolved_cursor(),
            CursorIcon::Pointer,
            "CLASS D / G90(b) CONTROL: a signal-free built-in `cursor_icon` must \
             resolve on the FIRST move regardless of the pre-/post-dispatch \
             reorder — it reads only `local_pos`, which the walk holds unchanged. \
             Resolved: {:?}.",
            runtime.last_resolved_cursor()
        );

        // Move back out of the band → Default on that move.
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(10.0, 10.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            runtime.last_resolved_cursor(),
            CursorIcon::Default,
            "CONTROL: leaving the band resolves `Default` on that move too — the \
             built-in cursor tracks the pointer with no lag."
        );
    });
}
