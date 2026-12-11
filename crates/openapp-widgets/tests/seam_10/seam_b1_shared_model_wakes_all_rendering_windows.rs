//! **P4.7c B1 — a SHARED model rendered in N windows must wake EVERY window
//! that renders it on a model change, never just the ambient dispatching one.**
//! INTENTIONAL RED at HEAD (runtime-assertion red, NOT a compile error).
//!
//! # The bug this pins (council blocker B1)
//!
//! A display-agnostic model-subscribe closure
//! (`openapp-widgets` `TableView` / `VirtualList` `register_children`) routes a
//! model-change repaint through the framework's one-state pending-paint channel
//! with the BARE [`openapp_signals::SignalRuntime::mark_pending_paint`]. Post
//! the P4.7c Option-A wake-attribution change that bare call AUTO-attributes the
//! owed paint to the AMBIENT [`openapp_signals::WakeWindowScope`] window (the
//! window currently dispatching an event).
//!
//! With a SHARED (`Clone`) `ListModel` / `TableModel` rendered in MULTIPLE
//! windows, EACH window's widget registers its OWN change closure. On one model
//! change ALL of those closures fire — but at HEAD they ALL attribute to the
//! ambient dispatching window, so every OTHER rendering window is BLINDED: its
//! `window_needs_redraw` returns `false` and it never repaints its now-stale
//! copy of the model.
//!
//! # Why this is band-aid-immune
//!
//! The witness reads the PRODUCTION wake decision
//! [`openapp_widget::WidgetApp::window_needs_redraw`] for each window — the
//! exact predicate the platform `NextWake::Soon` redraw fan-out consults. A
//! subscriber-side record filter or a getter the fix could fake cannot satisfy
//! `window_needs_redraw(B) == true`: the only way B reports `true` is for B's
//! own model-change listener to attribute the owed paint to window B at the
//! source.
//!
//! # The arms
//!
//! A SHARED `ListModel` is rendered by a `VirtualList` in TWO windows
//! (A = MAIN, B). From a quiesced topology, a model change is fired WHILE
//! window A is the ambient dispatch scope (a [`WakeWindowScope`] for A is
//! entered — exactly the condition that holds when an event handler in A mutates
//! a model the app also shows in B):
//!
//! - **(1) DISPATCHER WAKES (anti-false-negative, must stay GREEN).** The
//!   ambient window A — which renders the model — must wake:
//!   `window_needs_redraw(A) == true`. A per-window-only gate that wrongly
//!   dropped the owed paint would blind A too.
//! - **(2) THE OTHER RENDERING WINDOW WAKES (RED at HEAD).** Window B — which
//!   ALSO renders the SAME shared model — must wake:
//!   `window_needs_redraw(B) == true`. RED at HEAD because B's change closure
//!   fired the bare `mark_pending_paint`, which attributed the owed paint to the
//!   ambient window A, leaving B blinded. GREEN when each subscriber captures
//!   its OWN window id at `register_children` time and wakes itself via
//!   `mark_pending_paint_for`.
//!
//! DO NOT `#[ignore]` or delete this test. It is an honest RED ship-gate for
//! the B1 cross-window shared-model fix.
//!
//! SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=production-wake-decision-witness;
//! mechanism=App::window_needs_redraw returns true for EVERY window that renders
//! a shared model after a change to that model, not only the ambient dispatching
//! window — drives the real WidgetApp 2-window topology + a shared `ListModel`
//! mounted in both via the production per-window-body factory (NOT a return
//! value / getter / span proxy).

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_model::{ListChange, ListModel, Notifier};
use openapp_platform::window::{
    drain_deferred_queue_for_test_support, empty_window_handle_for_test_support,
    install_production_dispatcher_for_test_support,
};
use openapp_platform::{App, NextWake, Size, WindowConfig, WindowHandle, WindowId};
use openapp_signals::{SignalRuntime, WakeWindowScope};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::virtual_list;

// ── Singleton main-thread worker (the SignalRuntime is thread-affine;
//    every body must run on the SAME thread that first touched it). ─────

use openapp_widgets_testkit::on_main;

const VIEWPORT: Size = Size {
    width: 320.0,
    height: 240.0,
};

// ── A SHARED (`Clone`) `ListModel` over the public `ListSubstrate` change
//    channel — the exact wiring `VecModel` performs. Cloning shares the SAME
//    backing rows + the SAME notifier registry (Rc-backed), so a `push` on any
//    clone fires EVERY clone's registered listener — modelling a single model
//    rendered in multiple windows. ──────────────────────────────────────────
#[derive(Clone)]
struct SharedVecModel {
    items: Rc<RefCell<Vec<u32>>>,
    notifier: Notifier<ListChange>,
}
impl SharedVecModel {
    fn new(initial: Vec<u32>) -> Self {
        Self {
            items: Rc::new(RefCell::new(initial)),
            notifier: Notifier::<ListChange>::new(),
        }
    }
    fn push(&self, value: u32) {
        let start = self.items.borrow().len();
        self.items.borrow_mut().push(value);
        // Fires the `ListChange::Inserted` synchronously into EVERY subscriber
        // (both windows' `VirtualList::register_children` closures).
        self.notifier
            .notify(&ListChange::Inserted { start, len: 1 });
    }
}
impl ListModel for SharedVecModel {
    type Item = u32;
    fn len_untracked(&self) -> usize {
        self.items.borrow().len()
    }
    fn item_untracked(&self, index: usize) -> Option<u32> {
        self.items.borrow().get(index).copied()
    }
}

impl openapp_model::ModelPublisher for SharedVecModel {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.notifier.clone()
    }
}

// Leaf row widget — paint is a no-op; we read the production wake decision, not
// pixels.
struct PlainRow;
impl openapp_widget::Renderable for PlainRow {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for PlainRow {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        _e: &openapp_widget::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        openapp_widget::EventResult::Ignored
    }
}

/// No-op painter over a real raster surface.
fn make_painter() -> openapp_paint::SkiaPainter<'static> {
    let info = skia_safe::ImageInfo::new_n32_premul((320, 240), None);
    let surface = skia_safe::surfaces::raster(&info, None, None)
        .expect("raster surface allocation must not fail");
    openapp_paint::test_support::build_test_painter(surface)
}

/// Build a production TWO-window topology in which BOTH windows render the SAME
/// shared `ListModel` through a `VirtualList`. Window A is `WindowId::MAIN`
/// (the `WidgetApp::new` root body); window B is opened via the production
/// `WindowHandle::open` deferred-creation path and rendered by the per-window
/// body factory. Both bodies clone the SAME `SharedVecModel`.
fn build_two_window_app(model: SharedVecModel) -> (WidgetApp, WindowId, WindowId) {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform::window::deferred_creation"])
            .expect("reset after fixture teardown")
    };
    let _dispatcher = install_production_dispatcher_for_test_support();

    let model_main = model.clone();
    let model_b = model.clone();
    let mut app =
        WidgetApp::new_once(|| WidgetApp::root(virtual_list(model_main, |_v: &u32, _| PlainRow)))
            .with_per_window_body(move |_id: WindowId| -> Box<dyn Widget> {
                Box::new(virtual_list(model_b.clone(), |_v: &u32, _| PlainRow))
            });

    let handle_b =
        WindowHandle::open(WindowConfig::default().title("window-b")).expect("open window B");
    let pending = drain_deferred_queue_for_test_support();
    assert_eq!(
        pending.len(),
        1,
        "[setup] one non-MAIN window must be pending after one WindowHandle::open"
    );
    for (id, config) in &pending {
        let h = empty_window_handle_for_test_support(*id);
        app.window_created(*id, config, &h);
    }

    let window_a = WindowId::MAIN;
    let window_b = handle_b.id();
    assert_ne!(
        window_a, window_b,
        "[setup] A and B must be distinct windows"
    );

    // Warmup paint per window so each `VirtualList` is mounted into its window's
    // arena (so its `register_children` subscribe hook ran under that window's
    // runtime-stamped arena).
    let mut p = make_painter();
    app.draw(window_a, &mut p, VIEWPORT);
    app.draw(window_b, &mut p, VIEWPORT);
    let _ = openapp_paint::test_support::drain_test_painter(p);

    (app, window_a, window_b)
}

/// Quiesce both windows by painting until the wake decision settles to `Idle`
/// and no window owes a redraw.
fn quiesce(app: &mut WidgetApp, a: WindowId, b: WindowId) {
    for _ in 0..4 {
        let mut p = make_painter();
        app.draw(a, &mut p, VIEWPORT);
        app.draw(b, &mut p, VIEWPORT);
        let _ = openapp_paint::test_support::drain_test_painter(p);
    }
}

/// Assert the topology is fully quiescent.
fn assert_quiescent(app: &mut WidgetApp, a: WindowId, b: WindowId, phase: &str) {
    let wake = app.about_to_wait();
    let (ra, rb) = (app.window_needs_redraw(a), app.window_needs_redraw(b));
    eprintln!("WITNESS [{phase}] quiescent: wake={wake:?} needs_redraw A={ra} B={rb}");
    assert!(
        matches!(wake, NextWake::Idle),
        "[setup/{phase}] from a quiesced 2-window topology about_to_wait() must be \
         Idle (got {wake:?}); the arms measure the wake CAUSED by the model change"
    );
    assert!(
        !ra && !rb,
        "[setup/{phase}] no window may owe a redraw when quiescent (A={ra} B={rb})"
    );
}

// ════════════════════════════════════════════════════════════════════════
//  The witness — a shared model rendered in N windows wakes EVERY rendering
//  window on a change, not only the ambient dispatching one.
// ════════════════════════════════════════════════════════════════════════

/// **RED at HEAD.** A change to a model SHARED across windows, fired while
/// window A is the ambient dispatch scope, must wake BOTH windows that render
/// it. RED at HEAD because each window's `VirtualList` change closure fires the
/// bare `mark_pending_paint`, which attributes the owed paint to the ambient
/// window A, blinding B. GREEN when each subscriber captures its OWN window id
/// at `register_children` time (`mark_pending_paint_for(own_window)`).
#[test]
fn shared_model_change_wakes_every_window_that_renders_it() {
    on_main(|| {
        let model = SharedVecModel::new(vec![1, 2, 3]);
        let (mut app, a, b) = build_two_window_app(model.clone());

        quiesce(&mut app, a, b);
        SignalRuntime::flush(); // drain any unrelated residue
        assert_quiescent(&mut app, a, b, "pre");

        // Fire the model change WHILE window A is the ambient dispatch scope —
        // exactly the condition that holds when an event handler in window A
        // mutates a model the app ALSO renders in window B. Both windows'
        // `VirtualList` change closures fire synchronously inside this push.
        {
            let _wake_scope = WakeWindowScope::enter(a.raw().get());
            model.push(4);
        }

        let (ra, rb) = (app.window_needs_redraw(a), app.window_needs_redraw(b));
        eprintln!(
            "WITNESS after shared push under WakeWindowScope(A): \
             needs_redraw A={ra} B={rb} \
             owner_pending A={} B={}",
            SignalRuntime::owner_has_pending_paint(a.raw().get()),
            SignalRuntime::owner_has_pending_paint(b.raw().get()),
        );

        // (1) DISPATCHER WAKES — anti-false-negative.
        assert!(
            ra,
            "anti-false-negative: a change to a model window A renders MUST wake A — \
             window_needs_redraw(A) returned {ra}. The fix must attribute the owed \
             paint to each rendering window, not drop it."
        );

        // (2) THE OTHER RENDERING WINDOW WAKES — RED at HEAD.
        assert!(
            rb,
            "B1 cross-window shared-model BINDING (band-aid-immune): window B renders \
             the SAME shared model as A, so a change to that model MUST wake B — \
             window_needs_redraw(B) returned {rb}. At HEAD B's `VirtualList` change \
             closure fires the bare `mark_pending_paint`, which attributes the owed \
             paint to the ambient dispatching window A (the `WakeWindowScope` above), \
             leaving B BLINDED — it never repaints its now-stale copy of the model. \
             The fix captures B's OWN window id at `register_children` time and wakes \
             B via `mark_pending_paint_for(own_window)`."
        );
    });
}
