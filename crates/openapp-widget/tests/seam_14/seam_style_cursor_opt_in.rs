//! Canonical declared cursors reach the native sink and override intrinsic cursors.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_platform::{CursorIcon, EventResult, Modifiers, UiEvent, WindowId};
use openapp_signals::SignalScope;
use openapp_widget::StyleProps;
use openapp_widget::{EventCtx, PaintCtx, Renderable, Runtime, Widget};

use openapp_test_worker::on_main;

/// A 100×100 leaf. `cursor_field` is its declarative `StyleProps.cursor`;
/// `imperative` (if `Some`) is what its `Widget::cursor_icon` override
/// returns (else the trait default `None` — i.e. no override).
struct StyledLeaf {
    style: StyleProps,
    imperative: Option<CursorIcon>,
}

impl StyledLeaf {
    fn new(cursor_field: Option<CursorIcon>, imperative: Option<CursorIcon>) -> Self {
        let mut style = StyleProps::default();
        style.cursor = cursor_field.map(Into::into);
        Self { style, imperative }
    }
}

impl Renderable for StyledLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for StyledLeaf {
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
        Some(&self.style)
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }

    fn cursor_icon(
        &self,
        _local_pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<CursorIcon> {
        // `None` here = "no override" (the trait default). When the test wants
        // the imperative channel exercised it returns a fixed icon.
        self.imperative
    }
}

/// Drive a `MouseMove` over `leaf` and return the `CursorIcon` the runtime
/// pushed to the platform sink (`set_cursor_icon_request`), if any.
fn resolved_cursor_for(
    cursor: Option<CursorIcon>,
    imperative: Option<CursorIcon>,
    raw_window_id: u64,
) -> Option<CursorIcon> {
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let leaf = StyledLeaf::new(cursor, imperative);
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(raw_window_id).unwrap()));

            // Record what the runtime pushes to the platform cursor sink.
            let recorder: Rc<Cell<Option<CursorIcon>>> = Rc::new(Cell::new(None));
            {
                let rec = Rc::clone(&recorder);
                runtime.bind_window_sink(std::rc::Rc::new(
                    openapp_widget::test_support::RecordingWindowSink::with_observer({
                        let callback: std::rc::Rc<dyn Fn(openapp_geo::CursorIcon)> =
                            Rc::new(move |icon: CursorIcon| {
                                rec.set(Some(icon));
                            });
                        std::rc::Rc::new(move |event| match event {
                            openapp_widget::test_support::WindowSinkEvent::CursorIcon(value) => {
                                callback(value);
                                true
                            }
                            _ => true,
                        })
                    }),
                ));
            }

            let (id, _h) = runtime.arena_mut().insert(Box::new(leaf));
            runtime.set_root(id);
            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });

            // Pointer moves to (50,50), inside the leaf's [0,0]-[100,100] rect.
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(50.0, 50.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );

            recorder.get()
        })
    })
}

/// §5.4 opt-in: a widget with NO imperative `cursor_icon` override but
/// `StyleProps { cursor: Some(Pointer.into()), .. }` must surface `Pointer` at the sink.
#[test]
fn style_cursor_opt_in_surfaces_through_platform_sink() {
    let resolved = resolved_cursor_for(Some(CursorIcon::Pointer), None, 71);
    assert_eq!(
        resolved,
        Some(CursorIcon::Pointer),
        "ARCH §5.4: a widget that sets `StyleProps.cursor = Some(Pointer)` and does \
         NOT override `Widget::cursor_icon` must have `Pointer` resolved \
         and pushed to the platform cursor sink on MouseMove. The declarative \
         opt-in is unwired if this is None/Default."
    );
}

/// An explicit declaration overrides intrinsic behavior on the same node.
#[test]
fn declared_cursor_wins_over_builtin() {
    let resolved = resolved_cursor_for(Some(CursorIcon::Pointer), Some(CursorIcon::IBeam), 72);
    assert_eq!(resolved, Some(CursorIcon::Pointer));
}
