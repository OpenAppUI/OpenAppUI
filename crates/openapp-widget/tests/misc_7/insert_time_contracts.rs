//! **What the arena reads when a widget is inserted.**
//!
//! 1. The insert-time capability probes (`as_modal_control`,
//!    `as_grid_edit_control`, `ax_decl`) are read once; a widget whose answer
//!    turns from `None` to `Some` after insert is reported in debug builds,
//!    never silently left unregistered.
//! 2. A box of an already boxed widget (`Box<Box<dyn Widget>>`) is the same
//!    widget: its children are registered and a childless leaf with a size
//!    door lays out without the size-door panic.
//! 3. An unprepared prepared-geometry read panics in debug builds with the one
//!    shared message, on both directions of the conversion pair.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

#[cfg(debug_assertions)]
use std::cell::Cell;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::space::{Committed, Rect as SpaceRect};
#[cfg(debug_assertions)]
use openapp_geo::space::{Local, Point as SpacePoint};
use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::WindowId;
#[cfg(debug_assertions)]
use openapp_signals::Signal;
use openapp_test_worker::on_main;
#[cfg(debug_assertions)]
use openapp_trace::TestSubscriber;
use openapp_widget::{
    AlignItems, FlexDirection, PaintCtx, Renderable, Runtime, TaffyStyleContribution, Widget,
    WidgetArena,
};
#[cfg(debug_assertions)]
use openapp_widget::{GeometryBounds, InitialFocus, ModalControl, UNPREPARED_GEOMETRY_MSG};

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 300.0,
};

struct Leaf;
impl Renderable for Leaf {
    fn paint(&self, _: &mut PaintCtx<'_>, _: SpaceRect<Committed>) {}
}
impl Widget for Leaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 40.0,
            height: 20.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "Leaf"
    }
}

struct Column {
    inline: RefCell<Vec<Box<dyn Widget>>>,
    ids: Rc<RefCell<Vec<WidgetId>>>,
}
impl Renderable for Column {
    fn paint(&self, _: &mut PaintCtx<'_>, _: SpaceRect<Committed>) {}
}
impl Widget for Column {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.borrow().iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut *self.inline.borrow_mut());
        for child in drained {
            let (id, _) = arena.insert_dyn(child);
            self.ids.borrow_mut().push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::flex(FlexDirection::Column).with_align(AlignItems::Start))
    }
    fn type_name(&self) -> &'static str {
        "Column"
    }
}

// ── 1. a probe answer that changes after insert is reported (debug builds) ─
//
// The re-probe (`WidgetArena::report_capability_drift`) is compiled only under
// `debug_assertions`, as the module doc says, so the witness is too.

#[cfg(debug_assertions)]
struct LateModal {
    modal: Rc<Cell<bool>>,
    visible: Signal<bool>,
}
#[cfg(debug_assertions)]
impl Renderable for LateModal {
    fn paint(&self, _: &mut PaintCtx<'_>, _: SpaceRect<Committed>) {}
}
#[cfg(debug_assertions)]
impl Widget for LateModal {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 40.0,
            height: 20.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn as_modal_control(&self) -> Option<ModalControl> {
        self.modal.get().then(|| {
            ModalControl::new(self.visible.clone())
                .initial_focus(Rc::new(|_: &WidgetArena| None) as InitialFocus)
        })
    }
    fn type_name(&self) -> &'static str {
        "LateModal"
    }
}

#[cfg(debug_assertions)]
#[test]
fn a_capability_that_appears_after_insert_is_reported() {
    on_main(|| {
        let trace = TestSubscriber::install();
        let modal = Rc::new(Cell::new(false));
        let mut rt = Runtime::new(WindowId::MAIN);
        let visible = rt.scope_run(|| Signal::new(false));
        let ids = Rc::new(RefCell::new(Vec::new()));
        let (root, _) = rt.insert_dyn_scoped(Box::new(Column {
            inline: RefCell::new(vec![Box::new(LateModal {
                modal: Rc::clone(&modal),
                visible,
            })]),
            ids: Rc::clone(&ids),
        }));
        rt.set_root(root);
        rt.tick(&[], VIEWPORT, &mut MockPainter::new());
        assert_eq!(
            trace
                .subscriber()
                .count_events_named("widget::capability_changed_after_insert"),
            0,
            "fixture: nothing changed yet"
        );

        modal.set(true);
        rt.tick(&[], VIEWPORT, &mut MockPainter::new());
        rt.tick(&[], VIEWPORT, &mut MockPainter::new());
        assert!(
            trace
                .subscriber()
                .count_events_named("widget::capability_changed_after_insert")
                >= 1,
            "a widget whose as_modal_control turned Some after insert was silently left \
             unregistered"
        );
    });
}

// ── 2. a nested box is the widget it boxes ─────────────────────────────────

#[test]
fn a_nested_box_registers_its_childrens_and_lays_out() {
    on_main(|| {
        let ids = Rc::new(RefCell::new(Vec::new()));
        let inner: Box<dyn Widget> = Box::new(Column {
            inline: RefCell::new(vec![Box::new(Leaf)]),
            ids: Rc::clone(&ids),
        });
        let mut rt = Runtime::new(WindowId::MAIN);
        let (root, _) = rt.insert_dyn_scoped(Box::new(inner));
        assert_eq!(
            ids.borrow().len(),
            1,
            "a Box<Box<dyn Widget>> container lost its child: register_children bound the \
             box's no-op default"
        );
        assert_eq!(
            rt.arena().get(root).map(|w| w.type_name()),
            Some("Column"),
            "the arena slot holds the real widget, not the box around it"
        );
        rt.set_root(root);
        rt.tick(&[], VIEWPORT, &mut MockPainter::new());
    });
}

#[test]
fn a_nested_box_leaf_with_a_size_door_does_not_panic() {
    on_main(|| {
        let inner: Box<dyn Widget> = Box::new(Leaf);
        let ids = Rc::new(RefCell::new(Vec::new()));
        let mut rt = Runtime::new(WindowId::MAIN);
        let (root, _) = rt.insert_dyn_scoped(Box::new(Column {
            inline: RefCell::new(vec![Box::new(inner)]),
            ids: Rc::clone(&ids),
        }));
        rt.set_root(root);
        rt.tick(&[], VIEWPORT, &mut MockPainter::new());
        let leaf = ids.borrow()[0];
        assert_eq!(rt.arena().get(leaf).map(|w| w.type_name()), Some("Leaf"));
    });
}

// ── 3. one voice for unprepared geometry (debug builds) ────────────────────

#[cfg(debug_assertions)]
#[test]
fn unprepared_geometry_panics_in_debug_with_the_shared_message_both_ways() {
    let message = |f: &dyn Fn()| {
        let err = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
            .expect_err("an unprepared read panics in debug builds");
        err.downcast_ref::<String>()
            .cloned()
            .or_else(|| err.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_default()
    };
    on_main(move || {
        let bounds = GeometryBounds::default();
        let up = message(&|| {
            let _ = bounds.to_committed(SpacePoint::<Local>::new(1.0, 1.0));
        });
        let down = message(&|| {
            let _ = bounds.to_local(SpacePoint::<Committed>::new(1.0, 1.0));
        });
        assert!(up.contains(UNPREPARED_GEOMETRY_MSG), "to_committed: {up}");
        assert!(down.contains(UNPREPARED_GEOMETRY_MSG), "to_local: {down}");
    });
}
