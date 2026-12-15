//! The single reader for a node's explicit cursor declaration and intrinsic
//! cursor. Scheduling and hit geometry remain owned by Runtime.

use openapp_geo::{
    space::{Local, Point},
    CursorIcon,
};

use crate::Widget;

/// Explicit declarations win on this node. Absence falls through to the
/// intrinsic query; the caller implements ancestor inheritance over the hit path.
/// Reads participate in the caller's reactive tracking context, when present.
pub(crate) fn resolve_node_cursor(
    widget: &dyn Widget,
    local_pos: Point<Local>,
) -> Option<CursorIcon> {
    widget
        .style_properties()
        .and_then(|props| props.cursor.as_ref())
        .map(|cursor| cursor.get())
        .or_else(|| widget.cursor_icon(local_pos))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MaybeSignal, PaintCtx, Renderable, StyleProps};

    use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    struct DeclaredCursor {
        props: StyleProps,
    }

    impl Renderable for DeclaredCursor {
        fn paint(
            &self,
            _: &mut PaintCtx<'_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }

    impl Widget for DeclaredCursor {
        fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
            Some(crate::IntrinsicSize::new(Default::default()))
        }
        fn style_properties(&self) -> Option<&StyleProps> {
            Some(&self.props)
        }
        fn cursor_icon(&self, _: Point<Local>) -> Option<CursorIcon> {
            panic!("an explicit declaration must short-circuit the built-in query")
        }
    }

    #[test]
    fn direct_cursor_signal_is_tracked_and_observer_disposal_detaches() {
        let scope = SignalScope::new();
        scope.run(|| {
            let source = Signal::new(CursorIcon::Wait);
            let widget = DeclaredCursor {
                props: StyleProps::default().with_cursor(source.clone()),
            };
            let seen = Rc::new(RefCell::new(Vec::new()));
            let output = seen.clone();
            let observer = guarded_effect(move || {
                output
                    .borrow_mut()
                    .push(resolve_node_cursor(&widget, Point::default()));
            });
            source.set(CursorIcon::Pointer);
            SignalRuntime::flush();
            assert_eq!(
                &*seen.borrow(),
                &[Some(CursorIcon::Wait), Some(CursorIcon::Pointer)]
            );
            drop(observer);
            source.set(CursorIcon::Default);
            SignalRuntime::flush();
            assert_eq!(seen.borrow().len(), 2, "disposed caller must detach");
        });
    }

    #[test]
    fn computed_cursor_tracks_only_the_current_dependency_branch() {
        let scope = SignalScope::new();
        scope.run(|| {
            let use_first = Signal::new(true);
            let first = Signal::new(CursorIcon::Wait);
            let second = Signal::new(CursorIcon::Pointer);
            let condition = use_first.clone();
            let first_read = first.clone();
            let second_read = second.clone();
            let widget = DeclaredCursor {
                props: StyleProps::default().with_cursor(MaybeSignal::computed(move || {
                    if condition.get() {
                        first_read.get()
                    } else {
                        second_read.get()
                    }
                })),
            };
            let runs = Rc::new(Cell::new(0));
            let count = runs.clone();
            let result = Rc::new(Cell::new(None));
            let output = result.clone();
            let _observer = guarded_effect(move || {
                count.set(count.get() + 1);
                output.set(resolve_node_cursor(&widget, Point::default()));
            });
            assert_eq!(result.get(), Some(CursorIcon::Wait));
            use_first.set(false);
            SignalRuntime::flush();
            assert_eq!(result.get(), Some(CursorIcon::Pointer));
            let after_switch = runs.get();
            first.set(CursorIcon::Default);
            SignalRuntime::flush();
            assert_eq!(
                runs.get(),
                after_switch,
                "old branch must stop invalidating"
            );
            second.set(CursorIcon::Grabbing);
            SignalRuntime::flush();
            assert_eq!(result.get(), Some(CursorIcon::Grabbing));
            assert_eq!(runs.get(), after_switch + 1);
        });
    }
}
