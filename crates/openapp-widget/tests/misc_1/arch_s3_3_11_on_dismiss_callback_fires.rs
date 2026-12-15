//! ARCH §3.11 — Popup<W> `on_dismiss` callback-firing path coverage.
//!
//! GAP THIS CLOSES (not RED — this is a GREEN coverage test):
//! As of HEAD, NO test in the suite exercises the user-supplied
//! `Popup::on_dismiss` callback actually FIRING. The existing
//! `popup_anchor_and_dismiss.rs` PLAN §8.5 #37 suite drives
//! `dispatch_event` outside-click / Esc dismissal and inspects
//! `popup_stack_depth()` transitions, but it installs NO `on_dismiss`
//! handler and never observes the callback. The production wiring runs:
//!   `__p4_3_mount` → `runtime.push_popup(.., Box::new(move || on_dismiss()))`
//!   → `dismiss_topmost_popup` → `(entry.on_dismiss)()`
//!   (runtime.rs ~:1948) → the user closure at popup.rs:520-522.
//! That last hop — the user closure body actually executing — has zero
//! coverage. This test installs a side-effecting `on_dismiss` and proves
//! each dismissal path (outside-click, Esc, programmatic
//! `dismiss_topmost_popup`) drives the user callback exactly once.
//!
//! NOTE ON THE DEBT: the callback is fired ZERO-ARG today
//! (`impl Fn()`), diverging from the documented `Fn(PopupDismissReason)`.
//! This file covers the path as-built (zero-arg); the documented
//! reason-carrying contract is pinned RED in
//! `arch_s3_3_11_popup_surface_divergence.rs`.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Point, Rect, Size};
use openapp_platform::{EventResult, Key, Modifiers, MouseButton, WindowId};
use openapp_widget::{PaintCtx, Popup, PopupDismissReason, Renderable, Runtime, Widget};

// ─── Singleton main-thread worker (mirror of popup_anchor_and_dismiss.rs) ──

use openapp_test_worker::on_main;

// ─── Minimal placeholder widget ────────────────────────────────────────

struct EmptyLeaf;
impl Renderable for EmptyLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for EmptyLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "EmptyLeaf"
    }
}

fn fresh_runtime() -> Runtime {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(9001));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

const POPUP_CONTENT_RECT: Rect = Rect {
    origin: Point::new(100.0, 130.0),
    size: Size {
        width: 200.0,
        height: 100.0,
    },
};

/// (1) Outside-click dismissal fires the user `on_dismiss` callback.
fn outside_click_fires_callback() {
    let mut runtime = fresh_runtime();
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(EmptyLeaf) as Box<dyn Widget>);
    runtime.set_root(root_id);

    let fired = Rc::new(Cell::new(0u32));
    let fired_for_closure = Rc::clone(&fired);

    let popup: Popup = Popup::new(EmptyLeaf).dismiss_on_outside_click(true);
    popup.dismissed().listen(move |_reason| {
        fired_for_closure.set(fired_for_closure.get() + 1);
    });

    // PU-6: mount via the production wrapper (PU-1); seed hit-test bounds via
    // the already-public setter.
    let id = runtime.push_popup(popup, openapp_widget::OverlayOrigin::Window);
    runtime.set_popup_bounds(id, POPUP_CONTENT_RECT);

    // W4: `dismissed()` is an Event — delivered at the flush, not inside the dismissal.
    openapp_signals::SignalRuntime::flush();
    assert_eq!(
        fired.get(),
        0,
        "callback must not fire before any dismissal"
    );

    let outside_event = openapp_platform::input_recipe::MouseDown {
        pos: Point::new(50.0, 50.0),
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
        click_count: 1,
    }
    .build();
    let result = runtime.dispatch_event(&outside_event);
    // W4: `dismissed()` is an Event — delivered at the flush, not inside the dismissal.
    openapp_signals::SignalRuntime::flush();
    assert_eq!(result, EventResult::Handled, "outside-click consumed");
    // W4: `dismissed()` is an Event — delivered at the flush, not inside the dismissal.
    openapp_signals::SignalRuntime::flush();
    assert_eq!(
        fired.get(),
        1,
        "outside-click dismissal MUST fire the user on_dismiss callback exactly once"
    );
}

/// (2) Esc dismissal fires the user `on_dismiss` callback.
fn esc_fires_callback() {
    let mut runtime = fresh_runtime();
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(EmptyLeaf) as Box<dyn Widget>);
    runtime.set_root(root_id);

    let fired = Rc::new(Cell::new(0u32));
    let fired_for_closure = Rc::clone(&fired);

    let popup: Popup = Popup::new(EmptyLeaf).dismiss_on_escape(true);
    popup.dismissed().listen(move |_reason| {
        fired_for_closure.set(fired_for_closure.get() + 1);
    });

    // PU-6: mount via the production wrapper (PU-1); seed hit-test bounds.
    let id = runtime.push_popup(popup, openapp_widget::OverlayOrigin::Window);
    runtime.set_popup_bounds(id, POPUP_CONTENT_RECT);

    let esc_event = openapp_platform::input_recipe::KeyDown {
        key: Key::Escape,
        modifiers: Modifiers::default(),
        repeat: false,
    }
    .build();
    let result = runtime.dispatch_event(&esc_event);
    // W4: `dismissed()` is an Event — delivered at the flush, not inside the dismissal.
    openapp_signals::SignalRuntime::flush();
    assert_eq!(result, EventResult::Handled, "Esc consumed");
    // W4: `dismissed()` is an Event — delivered at the flush, not inside the dismissal.
    openapp_signals::SignalRuntime::flush();
    assert_eq!(
        fired.get(),
        1,
        "Esc dismissal MUST fire the user on_dismiss callback exactly once"
    );
}

/// (3) Programmatic `dismiss_topmost_popup(reason)` fires the callback.
/// This is the path the documented `PopupDismissReason::Programmatic`
/// describes; today the reason is passed to the runtime arm but NOT to
/// the user closure (that divergence is pinned RED in the sibling file).
fn programmatic_dismiss_fires_callback() {
    let mut runtime = fresh_runtime();
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(EmptyLeaf) as Box<dyn Widget>);
    runtime.set_root(root_id);

    let fired = Rc::new(Cell::new(0u32));
    let fired_for_closure = Rc::clone(&fired);

    let popup: Popup = Popup::new(EmptyLeaf);
    popup.dismissed().listen(move |_reason| {
        fired_for_closure.set(fired_for_closure.get() + 1);
    });

    // PU-6: mount via the production wrapper (PU-1).
    let _id = runtime.push_popup(popup, openapp_widget::OverlayOrigin::Window);

    // popup-unification PU-3: the caller-driven reason is `Programmatic`
    // (renamed from `Action`).
    let dismissed = runtime.dismiss_topmost_popup(PopupDismissReason::Programmatic);
    // W4: `dismissed()` is an Event — delivered at the flush, not inside the dismissal.
    openapp_signals::SignalRuntime::flush();
    assert!(dismissed, "dismiss_topmost_popup pops the topmost popup");
    // W4: `dismissed()` is an Event — delivered at the flush, not inside the dismissal.
    openapp_signals::SignalRuntime::flush();
    assert_eq!(
        fired.get(),
        1,
        "programmatic dismiss_topmost_popup MUST fire the user on_dismiss callback"
    );
}

// SEAM-TEST-TAXONOMY: cell=D4 × L6; kind=path-coverage; mechanism=Popup::on_dismiss user closure reached via push_popup boxed handler → dismiss_topmost_popup (entry.on_dismiss)() across outside-click + Esc + programmatic paths
#[test]
fn arch_s3_3_11_on_dismiss_user_callback_fires_on_every_dismiss_path() {
    on_main(|| {
        outside_click_fires_callback();
        esc_fires_callback();
        programmatic_dismiss_fires_callback();
    });
}
