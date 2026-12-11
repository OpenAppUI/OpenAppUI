//! **P1.10.14 / SA67 — M2 (cross-window FocusManager isolation).**
//!
//! **Producer:** synthetic [`UiEvent::MouseDown`] dispatched via
//! [`openapp_platform::App::on_event`] for both window A and window B.
//! The auto-focus fallback in [`Runtime::dispatch_event`] (see
//! `crates/openapp-widget/src/runtime.rs` left-click MouseDown arm)
//! routes left-click into the leaf-most focusable widget under the
//! click point.
//!
//! **Consumer:** each window's [`Runtime`]-owned [`FocusManager`] —
//! observable via [`openapp_widget::WidgetApp::runtime(window)`] →
//! `Runtime::focus()` → `FocusManager::focused()`.
//!
//! **Production code cited (BINDING per AP#11):**
//!
//! - `crates/openapp-widget/src/runtime.rs:133-135` — `focus:
//!   FocusManager` field: "Per-window focus manager (ARCH §5.3). Owns
//!   the currently focused widget + the tab ring." Each per-window
//!   [`Runtime`] owns its OWN `FocusManager` instance.
//! - `crates/openapp-widget/src/focus.rs:105-108` — `FocusManager`
//!   rustdoc: "`FocusManager` is per-window. Multi-window focus
//!   arbitration is owned by P1.13 (multi-window runtime) — that card
//!   holds one `FocusManager` per window."
//! - `crates/openapp-widget/src/app.rs:443-446` — `App::on_event`
//!   keyed-routing: `self.runtimes.get_mut(&window).map(|r|
//!   r.dispatch_event(event))` — each event reaches ONLY its target
//!   window's Runtime and that Runtime's FocusManager.
//!
//! **v0.1 contract pin.** Focus state never crosses the window
//! boundary. Clicking window B's focusable widget does NOT clear or
//! disturb window A's currently-focused widget. macOS's per-window
//! keyboard focus is the OS-level mirror of this invariant.
//!
//! **Mutation-resistance witness.** Replacing the per-Runtime
//! `FocusManager` with a single shared `Rc<RefCell<FocusManager>>`
//! (collapsing per-window scope into a process-global singleton) would
//! make B's click clear A's focus. This test FAILS RED under that
//! mutation because A's `focused()` returns `None` post-B-click rather
//! than A's focusable widget handle.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::window::{
    drain_deferred_queue_for_test_support, empty_window_handle_for_test_support,
    install_production_dispatcher_for_test_support,
};
use openapp_platform::{
    App, EventResult, Modifiers, MouseButton, UiEvent, WindowConfig, WindowHandle, WindowId,
};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetApp};

use openapp_test_worker::on_main;

/// Focusable leaf widget. The runtime's auto-focus fallback in
/// `Runtime::dispatch_event` focuses the leaf-most focusable widget
/// under a left-click MouseDown — exercising the seam without
/// requiring widgets to construct WidgetHandles themselves (which is
/// the v0.1 TextField pattern but adds setup overhead).
struct FocusableLeaf;

impl Renderable for FocusableLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for FocusableLeaf {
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

    fn is_focusable(&self) -> bool {
        true
    }
    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // Pure focus-target — auto-focus fallback handles focus on
        // MouseDown without needing an explicit request_focus call.
        EventResult::Ignored
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "FocusableLeaf"
    }
}

use openapp_paint::test_support::mock::MockPainter;
/// **M2 — Per-window FocusManager isolation.** Click window A;
/// assert A's FocusManager holds A's leaf AND B's FocusManager is
/// `None`. Then click window B; assert B's FocusManager holds B's
/// leaf AND A's FocusManager STILL holds A's leaf (no cross-window
/// focus migration).
#[test]
fn seam_xwindow_focus_isolated_per_window() {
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

        // Capture each window's root WidgetId so the test can compare
        // FocusManager::focused() against the EXPECTED per-window
        // leaf. Per the factory invocation contract (app.rs:593-610),
        // factory(id) is called once per fresh window; the produced
        // widget is the per-window root, inserted via insert_dyn.
        let roots: Rc<RefCell<std::collections::HashMap<WindowId, ()>>> =
            Rc::new(RefCell::new(std::collections::HashMap::new()));
        let roots_for_factory = roots.clone();

        let mut app = WidgetApp::new(|| WidgetApp::root(FocusableLeaf)).with_per_window_body(
            move |id: WindowId| -> Box<dyn Widget> {
                roots_for_factory.borrow_mut().insert(id, ());
                Box::new(FocusableLeaf)
            },
        );

        let handle_a =
            WindowHandle::open(WindowConfig::default().title("window-a")).expect("open A");
        let handle_b =
            WindowHandle::open(WindowConfig::default().title("window-b")).expect("open B");
        let pending = drain_deferred_queue_for_test_support();
        assert_eq!(pending.len(), 2);
        for (id, config) in &pending {
            let h = empty_window_handle_for_test_support(*id);
            app.window_created(*id, config, &h);
        }
        let window_a = handle_a.id();
        let window_b = handle_b.id();

        let viewport = Size {
            width: 320.0,
            height: 320.0,
        };
        let mut painter = MockPainter::default();
        // Two warmup paints per window to populate layout bounds so
        // the hit-test in dispatch_event can resolve the click target.
        app.draw(window_a, &mut painter, viewport);
        app.draw(window_b, &mut painter, viewport);

        // Look up each window's root WidgetId via Runtime::root().
        let root_a = app
            .runtime(window_a)
            .expect("A runtime")
            .root()
            .expect("A has root");
        let root_b = app
            .runtime(window_b)
            .expect("B runtime")
            .root()
            .expect("B has root");

        // PRE: no window has focus yet.
        assert!(
            app.runtime(window_a).unwrap().focus().focused().is_none(),
            "PRE: window A has no focus"
        );
        assert!(
            app.runtime(window_b).unwrap().focus().focused().is_none(),
            "PRE: window B has no focus"
        );

        // ── Stage 1 — click window A. ─────────────────────────────
        let click_pos = Point::new(100.0, 100.0);
        let _ = app.on_event(
            window_a,
            &openapp_platform::input_recipe::MouseDown {
                pos: click_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        // Drive a draw so the focus-event tail in the next dispatch
        // sees the layout-stable state.

        // ASSERT 1a: A's FocusManager holds A's leaf.
        let focused_a = app
            .runtime(window_a)
            .unwrap()
            .focus()
            .focused()
            .expect("A focuses its leaf on left-click");
        assert_eq!(
            focused_a.id(),
            root_a,
            "M2 stage 1a — A's FocusManager holds A's leaf widget ({:?})",
            root_a
        );

        // ASSERT 1b: B's FocusManager STILL has no focus (A's click
        // did NOT cross the window boundary).
        assert!(
            app.runtime(window_b).unwrap().focus().focused().is_none(),
            "M2 stage 1b BINDING — clicking window A MUST NOT focus \
             window B's widget. Mutation target: collapse per-window \
             FocusManager into shared Rc<RefCell<FocusManager>>; under \
             that mutation B's focused() would now contain A's leaf \
             handle, test FAILS RED. Production-reach: runtime.rs:135 \
             per-Runtime focus field + app.rs:443 keyed routing."
        );

        // ── Stage 2 — click window B. ─────────────────────────────
        let _ = app.on_event(
            window_b,
            &openapp_platform::input_recipe::MouseDown {
                pos: click_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );

        // ASSERT 2a: B's FocusManager now holds B's leaf.
        let focused_b = app
            .runtime(window_b)
            .unwrap()
            .focus()
            .focused()
            .expect("B focuses its leaf on left-click");
        assert_eq!(
            focused_b.id(),
            root_b,
            "M2 stage 2a — B's FocusManager holds B's leaf widget ({:?})",
            root_b
        );

        // ASSERT 2b — THE LOAD-BEARING ISOLATION ASSERTION: A's
        // FocusManager STILL holds A's leaf. B's click did NOT clear
        // or migrate A's focus.
        let focused_a_after_b = app
            .runtime(window_a)
            .unwrap()
            .focus()
            .focused()
            .expect("A's focus survives B's click");
        assert_eq!(
            focused_a_after_b.id(),
            root_a,
            "M2 stage 2b BINDING — clicking window B MUST NOT disturb \
             window A's focused widget. Pre-B-click A had focus = {:?}; \
             post-B-click A's focus = {:?}. Mutation target: shared \
             FocusManager; under that mutation the SECOND click would \
             move the shared focused widget id to B's leaf, erasing A's \
             focus (focused_a_after_b.id() != root_a, test FAILS RED). \
             Production-reach: runtime.rs:135 per-Runtime FocusManager \
             ensures each window's focus state is structurally isolated.",
            root_a,
            focused_a_after_b.id()
        );

        // ── Stage 3 — both windows retain their focus through extra
        //    dispatches that do NOT click focusable widgets. (Demonstrates
        //    no incidental cross-window leak via secondary events.) ──
        // A pure mouse-move in window B does not steal A's focus.
        let _ = app.on_event(
            window_b,
            &openapp_platform::input_recipe::MouseMove {
                pos: click_pos,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        let _ = app.on_event(
            window_a,
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(50.0, 50.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            app.runtime(window_a)
                .unwrap()
                .focus()
                .focused()
                .unwrap()
                .id(),
            root_a,
            "M2 stage 3 — A's focus unchanged across cross-window mouse moves"
        );
        assert_eq!(
            app.runtime(window_b)
                .unwrap()
                .focus()
                .focused()
                .unwrap()
                .id(),
            root_b,
            "M2 stage 3 — B's focus unchanged across cross-window mouse moves"
        );

        drop(app);
        drop(_registry);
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
    });
}
