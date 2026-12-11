//! **w5-140 guard — a signal write parked for window B still wakes B, and
//! only B.**
//!
//! Since w5-140 a signal write's pending widget-dirty entry lands in the bucket
//! of the window whose widget subscribed, and `SignalRuntime::has_pending`
//! counts only id-keyed enqueues (W6-OQ-2) — so after another window's frame
//! flushes the write, the host-wide pending flag no longer carries B's entry.
//! B's wake is `window_needs_redraw(B)` (its bucket,
//! `owner_has_pending_widget_dirty`). This leg pins it: A's frame flushes and
//! drains A's bucket; B's parked entry keeps B owing a frame (A does not), and
//! B's frame paints the written value and settles.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_platform::window::{
    drain_deferred_queue_for_test_support, empty_window_handle_for_test_support,
    install_production_dispatcher_for_test_support,
};
use openapp_platform::{App, WindowConfig, WindowHandle, WindowId};
use openapp_signals::Signal;
use openapp_widget::{
    ChildSlot, PaintCtx, Renderable, StructuralChildPlacement, StructuralPlacement, StyleProps,
    TaffyStyleContribution, Widget, WidgetApp, WidgetArena,
};

use openapp_test_worker::on_main;

/// A 40×40 leaf that reads its window's signal in paint and logs each value.
struct Leaf {
    sig: Signal<i32>,
    painted: Rc<RefCell<Vec<i32>>>,
}

impl Renderable for Leaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.painted.borrow_mut().push(self.sig.get());
    }
}

impl Widget for Leaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 40.0,
            height: 40.0,
        }))
    }
    fn style_properties(&self) -> Option<&StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "Leaf"
    }
}

/// A window-filling holder placing its one child at the top-left, at 40×40.
struct Holder {
    child: ChildSlot,
}

impl Renderable for Holder {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for Holder {
    fn style_properties(&self) -> Option<&StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "Holder"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.child.id() {
            out.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        self.child.id()?;
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        let id = self.child.id()?;
        Some(
            StructuralPlacement::new(vec![StructuralChildPlacement::new(
                id,
                openapp_geo::space::Rect::<openapp_geo::space::Local>::new(0.0, 0.0, 40.0, 40.0),
            )])
            .with_own_size(own_solved_size),
        )
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.child.realize(arena);
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.child.forget(id);
    }
}

fn body(sig: Signal<i32>, painted: Rc<RefCell<Vec<i32>>>) -> Holder {
    Holder {
        child: ChildSlot::deferred(Box::new(Leaf { sig, painted }) as Box<dyn Widget>),
    }
}

const VIEWPORT: Size = Size {
    width: 320.0,
    height: 320.0,
};

// SEAM-TEST-TAXONOMY: cell=SIGNALS × L8; kind=mechanism-witness; mechanism=a two-window app through WidgetApp::draw, each leaf reading its window's own signal; both signals are written, A draws (its frame flushes the writes and drains A's bucket only): window_needs_redraw(B) is true and window_needs_redraw(A) false before B's frame; B's frame paints the written value and B settles — the per-window wake that carries a parked signal-write entry now that has_pending counts id-keyed enqueues only (w5-140)
#[test]
fn a_signal_write_parked_for_one_window_wakes_that_window_only() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_platform::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_platform::window::deferred_creation"])
                .expect("reset after fixture teardown")
        };
        let _registry = install_production_dispatcher_for_test_support();
        let (s_a, s_b) = (Signal::new(0), Signal::new(0));
        let painted_b = Rc::new(RefCell::new(Vec::new()));
        let (s_a_for_body, s_b_for_body, painted_b_for_body) =
            (s_a.clone(), s_b.clone(), painted_b.clone());
        let mut app = WidgetApp::new_once(move || {
            WidgetApp::root(body(s_a_for_body, Rc::new(RefCell::new(Vec::new()))))
        })
        .with_per_window_body(move |_id: WindowId| -> Box<dyn Widget> {
            Box::new(body(s_b_for_body.clone(), painted_b_for_body.clone()))
        });
        let main_handle = empty_window_handle_for_test_support(WindowId::MAIN);
        app.window_created(
            WindowId::MAIN,
            &WindowConfig::default().title("w5140-guard-a"),
            &main_handle,
        );
        let handle_b =
            WindowHandle::open(WindowConfig::default().title("w5140-guard-b")).expect("open B");
        let window_b = handle_b.id();
        for (id, config) in drain_deferred_queue_for_test_support() {
            let h = empty_window_handle_for_test_support(id);
            app.window_created(id, &config, &h);
        }
        let mut painter = openapp_paint::test_support::MockPainter::default();
        for _ in 0..3 {
            app.draw(WindowId::MAIN, &mut painter, VIEWPORT);
            app.draw(window_b, &mut painter, VIEWPORT);
        }
        assert!(
            !app.window_needs_redraw(WindowId::MAIN) && !app.window_needs_redraw(window_b),
            "precondition: both windows settled after their frames"
        );
        assert_eq!(
            painted_b.borrow().last().copied(),
            Some(0),
            "precondition: B painted its first value"
        );
        s_a.set(1);
        s_b.set(1);
        // A's frame: flushes both writes and drains A's bucket only.
        app.draw(WindowId::MAIN, &mut painter, VIEWPORT);
        let (a_owes, b_owes) = (
            app.window_needs_redraw(WindowId::MAIN),
            app.window_needs_redraw(window_b),
        );
        assert!(
            b_owes,
            "[w5-140] after window A's frame flushed a write to window B's signal, B does not owe a frame: \
             B's parked entry no longer wakes it (has_pending counts id-keyed enqueues only)"
        );
        assert!(
            !a_owes,
            "[w5-140] window A owes a frame after its own frame drained its bucket"
        );
        app.draw(window_b, &mut painter, VIEWPORT);
        assert_eq!(
            painted_b.borrow().last().copied(),
            Some(1),
            "[w5-140] B's frame did not paint the value written to its signal"
        );
        assert!(
            !app.window_needs_redraw(window_b),
            "[w5-140] B still owes a frame after its own frame"
        );
    });
}
