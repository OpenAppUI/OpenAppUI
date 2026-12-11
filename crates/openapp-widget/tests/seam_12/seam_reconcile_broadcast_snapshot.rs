//! Snapshot consumption must not swallow another window or a callback's later write.
use openapp_geo::Size;
use openapp_paint::test_support::MockPainter;
use openapp_platform::window::{
    drain_deferred_queue_for_test_support, empty_window_handle_for_test_support,
    install_production_dispatcher_for_test_support,
};
use openapp_platform::{App, WindowConfig, WindowHandle, WindowId};
use openapp_signals::{FieldTag, SignalRuntime};
use openapp_test_worker::on_main;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget, WidgetApp};
use std::{cell::Cell, rc::Rc};
const VIEW: Size = Size {
    width: 100.0,
    height: 80.0,
};
#[derive(Default)]
struct State {
    id: openapp_widget::IdPublication,
    paints: Cell<usize>,
    armed: Cell<bool>,
    callbacks: Cell<usize>,
    late_owner: Cell<Option<u64>>,
}
struct Leaf(Rc<State>);
impl Renderable for Leaf {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.0.paints.set(self.0.paints.get() + 1);
    }
}
impl Widget for Leaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(VIEW))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.publish_id(&self.0.id);
    }

    fn accessibility(&self) -> Option<openapp_a11y::AccessibilityNode> {
        if self.0.armed.replace(false) {
            self.0.callbacks.set(self.0.callbacks.get() + 1);
            let id = self
                .0
                .id
                .read_only()
                .peek()
                .expect("actual mounted callback owner");
            SignalRuntime::enqueue_pending_widget_dirty_for(None, id, FieldTag::AccessibilityOnly);
            if let Some(owner) = self.0.late_owner.get() {
                SignalRuntime::enqueue_pending_widget_dirty_for(
                    Some(owner),
                    id,
                    FieldTag::LayoutAffecting,
                );
            }
        }
        None
    }
}
fn pair(a: Rc<State>, b: Rc<State>) -> (WidgetApp, WindowId) {
    let mut app = WidgetApp::new_once(move || WidgetApp::root(Leaf(a)))
        .with_per_window_body(move |_| Box::new(Leaf(b.clone())) as Box<dyn Widget>);
    let handle = empty_window_handle_for_test_support(WindowId::MAIN);
    app.window_created(WindowId::MAIN, &WindowConfig::default(), &handle);
    let second = WindowHandle::open(WindowConfig::default())
        .expect("open second window")
        .id();
    for (id, cfg) in drain_deferred_queue_for_test_support() {
        app.window_created(id, &cfg, &empty_window_handle_for_test_support(id));
    }
    let mut painter = MockPainter::default();
    for _ in 0..3 {
        app.draw(WindowId::MAIN, &mut painter, VIEW);
        app.draw(second, &mut painter, VIEW);
    }
    assert!(
        !app.window_needs_redraw(WindowId::MAIN) && !app.window_needs_redraw(second),
        "both actual windows settled"
    );
    (app, second)
}
#[test]
fn an_unowned_snapshot_reaches_both_windows_then_stops_waking() {
    on_main(|| {
        SignalRuntime::clear_pending_widget_dirty();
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
        let _dispatcher = install_production_dispatcher_for_test_support();
        let (a, b) = (Rc::new(State::default()), Rc::new(State::default()));
        let (mut app, second) = pair(a.clone(), b.clone());
        let id = a.id.read_only().peek().unwrap();
        let id_b = b.id.read_only().peek().unwrap();
        assert_ne!(id, id_b, "live arenas mint process-unique ids");
        let before = (a.paints.get(), b.paints.get());
        // One unowned snapshot names a node of each window.
        SignalRuntime::enqueue_pending_widget_dirty_for(None, id, FieldTag::PaintOnly);
        SignalRuntime::enqueue_pending_widget_dirty_for(None, id_b, FieldTag::PaintOnly);
        let mut painter = MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, VIEW);
        assert!(
            app.window_needs_redraw(second),
            "the other receiver still owes its served snapshot"
        );
        app.draw(second, &mut painter, VIEW);
        assert!(
            a.paints.get() > before.0 && b.paints.get() > before.1,
            "both actual nodes painted"
        );
        assert!(
            SignalRuntime::peek_unattributed_pending_widget_dirty().is_empty(),
            "served broadcast must retire"
        );
        assert!(
            !app.window_needs_redraw(WindowId::MAIN) && !app.window_needs_redraw(second),
            "no broadcast wake spin"
        );
    });
}
#[test]
fn a_broadcast_enqueued_during_fanout_survives_for_the_next_fanout() {
    on_main(|| {
        SignalRuntime::clear_pending_widget_dirty();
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
        let _dispatcher = install_production_dispatcher_for_test_support();
        let (a, b) = (Rc::new(State::default()), Rc::new(State::default()));
        let (mut app, second) = pair(a.clone(), b.clone());
        let id = a.id.read_only().peek().unwrap();
        assert_ne!(
            Some(id),
            b.id.read_only().peek(),
            "live arenas mint process-unique ids"
        );
        a.armed.set(true);
        SignalRuntime::enqueue_pending_widget_dirty_for(None, id, FieldTag::PaintOnly);
        let mut painter = MockPainter::default();
        app.draw(second, &mut painter, VIEW);
        assert_eq!(
            a.callbacks.get(),
            1,
            "actual receiver callback produced the later invalidation"
        );
        assert_eq!(
            SignalRuntime::peek_unattributed_pending_widget_dirty(),
            vec![(id, FieldTag::AccessibilityOnly)],
            "only the old snapshot was consumed"
        );
        app.draw(WindowId::MAIN, &mut painter, VIEW);
        assert!(
            SignalRuntime::peek_unattributed_pending_widget_dirty().is_empty(),
            "next broadcast consumes the later snapshot"
        );
        app.draw(second, &mut painter, VIEW);
        assert!(!app.window_needs_redraw(WindowId::MAIN) && !app.window_needs_redraw(second));
    });
}
#[test]
fn explicit_standalone_drain_preserves_callback_writes_and_foreign_owner() {
    on_main(|| {
        SignalRuntime::clear_pending_widget_dirty();
        let state = Rc::new(State::default());
        let owner = WindowId::from_raw(std::num::NonZeroU64::new(88001).unwrap());
        let mut runtime = Runtime::new(owner);
        let id = runtime
            .arena_mut()
            .insert_dyn(Box::new(Leaf(state.clone())) as Box<dyn Widget>)
            .0;
        runtime.set_root(id);
        runtime.layout(VIEW);
        runtime.paint(&mut MockPainter::default());
        SignalRuntime::clear_pending_widget_dirty();
        state.late_owner.set(Some(owner.raw().get()));
        state.armed.set(true);
        SignalRuntime::enqueue_pending_widget_dirty_for(
            Some(owner.raw().get()),
            id,
            FieldTag::PaintOnly,
        );
        SignalRuntime::enqueue_pending_widget_dirty_for(None, id, FieldTag::PaintOnly);
        SignalRuntime::enqueue_pending_widget_dirty_for(Some(88002), id, FieldTag::PaintOnly);
        runtime.drain_pending_signal_dirty();
        assert_eq!(
            state.callbacks.get(),
            1,
            "consumer callback actually ran inside the drain"
        );
        assert_eq!(
            SignalRuntime::peek_unattributed_pending_widget_dirty(),
            vec![(id, FieldTag::AccessibilityOnly)]
        );
        assert_eq!(
            SignalRuntime::peek_pending_widget_dirty_for(owner.raw().get()),
            vec![
                (id, FieldTag::AccessibilityOnly),
                (id, FieldTag::LayoutAffecting)
            ]
        );
        assert_eq!(
            SignalRuntime::peek_pending_widget_dirty_for(88002),
            vec![(id, FieldTag::AccessibilityOnly), (id, FieldTag::PaintOnly)]
        );
        SignalRuntime::clear_pending_widget_dirty();
    });
}
