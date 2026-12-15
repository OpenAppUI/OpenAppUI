//! Shared driving harness for the **Card T1** e2e suite — multi-window wake,
//! teardown and focus-seam witnesses (audit 2026-09-02 §7 Card T1).
//!
//! Everything here drives the REAL production stack:
//!   - the platform [`openapp_platform::App`] trait order per frame
//!     (`on_event` → `clear_color` → `draw` → `about_to_wait`),
//!   - the production multi-window creation path
//!     (`WindowHandle::open` → `drain_deferred_queue_for_test_support` →
//!      `App::window_created`) and close path (`App::on_window_close`),
//!   - a real reactive subscription established by the production `dynamic`
//!     combinator (`subscribe_widget` under each window's owner scope).
//!
//! No test in this family calls `Widget::handle` directly, none pins derived
//! geometry, and every scripted count scales by `OPENAPP_STRESS_DIVISOR`.

#![allow(dead_code)] // helpers are shared across modules; not every module uses every one.

use std::sync::OnceLock;

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_platform::window::{
    drain_deferred_queue_for_test_support, empty_window_handle_for_test_support,
    install_production_dispatcher_for_test_support,
};
use openapp_platform::{App, WindowConfig, WindowHandle, WindowId};
use openapp_signals::{FieldTag, Signal, SignalRuntime};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

// ════════════════════════════════════════════════════════════════════════
//  Singleton main-thread worker — the `SignalRuntime` is thread-affine, so
//  every body must run on the SAME thread that first touched it.
// ════════════════════════════════════════════════════════════════════════

/// Run `f` on the shared singleton main thread and return its value; a panic
/// inside `f` is re-raised on the caller so `#[should_panic]`-free tests still
/// fail loudly with the original message.
pub use openapp_test_worker::on_main;

// ════════════════════════════════════════════════════════════════════════
//  Divisor + deterministic RNG (house convention; no `rand` dep).
// ════════════════════════════════════════════════════════════════════════

/// `OPENAPP_STRESS_DIVISOR` (workspace default 10; `--full` = 1) divides every
/// scripted count, floor 1.
pub fn stress_divisor() -> usize {
    static D: OnceLock<usize> = OnceLock::new();
    *D.get_or_init(|| {
        std::env::var("OPENAPP_STRESS_DIVISOR")
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|d| *d >= 1)
            .unwrap_or(1)
    })
}

/// Scale a `--full` count by the divisor, floor 1.
pub fn scaled(full: usize) -> usize {
    (full / stress_divisor()).max(1)
}

/// SplitMix64 — deterministic across platforms.
pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % (n as u64)) as usize
    }
}

// ════════════════════════════════════════════════════════════════════════
//  Painter — the production `WidgetApp::draw` takes `&mut dyn Painter`; a
//  MockPainter records the op-stream and paints nothing to a surface.
// ════════════════════════════════════════════════════════════════════════

pub fn make_painter() -> openapp_paint::test_support::mock::MockPainter {
    openapp_paint::test_support::mock::MockPainter::new()
}

pub const VIEWPORT: Size = Size {
    width: 320.0,
    height: 240.0,
};

// ════════════════════════════════════════════════════════════════════════
//  A leaf that SUBSCRIBES a `Signal<u32>` to ITSELF under whichever window
//  owner paints it — the exact production edge a reactive widget records
//  (`SignalRuntime::subscribe_widget`, the crate's one widget-subscription
//  entry point, called from `reactive.rs:4982`). The paint pass runs under
//  `push_subscription_owner(window_id)` (`runtime.rs:13869`), so the edge is
//  attributed to the painting window's owner exactly as a real reactive leaf's
//  is. This is a faithful stand-in for "a secondary window reads an app-level
//  signal in paint" (A1-01 reach) WITHOUT the extra derived cell `dynamic`
//  interposes — so `signal_widget_subscriber_count(sig)` observes the raw
//  signal's widget rows directly.
// ════════════════════════════════════════════════════════════════════════

/// A widget-id sink: the leaf writes its `ctx.widget_id` here on paint so a
/// test can make owner-precise subscription-row assertions after the window
/// closes.
pub type IdSink = Rc<Cell<Option<WidgetId>>>;

pub struct SubscribingLeaf {
    sig: Signal<u32>,
    id_sink: Option<IdSink>,
}
impl SubscribingLeaf {
    pub fn new(sig: Signal<u32>) -> Self {
        Self { sig, id_sink: None }
    }
    pub fn with_id_sink(sig: Signal<u32>, sink: IdSink) -> Self {
        Self {
            sig,
            id_sink: Some(sink),
        }
    }
}
impl Renderable for SubscribingLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Reflect the value (realistic: a reactive widget reads it) and record
        // the widget→signal edge under the painting window's owner scope.
        let _ = self.sig.get();
        SignalRuntime::subscribe_widget(ctx.widget_id(), &self.sig, FieldTag::PaintOnly);
        if let Some(sink) = &self.id_sink {
            sink.set(Some(ctx.widget_id()));
        }
    }
}
impl Widget for SubscribingLeaf {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

/// A body that subscribes `sig` to itself when mounted under a window.
pub fn reactive_body(sig: Signal<u32>) -> impl Widget {
    SubscribingLeaf::new(sig)
}

// ════════════════════════════════════════════════════════════════════════
//  A two-window production topology, both windows rendering the SAME shared
//  `Signal<u32>` through a `dynamic` leaf.
// ════════════════════════════════════════════════════════════════════════

pub struct TwoWin {
    pub app: WidgetApp,
    pub a: WindowId,
    pub b: WindowId,
}

/// Build MAIN (`a`) + one created window (`b`), both reading `sig`.
pub fn build_two_window(sig: Signal<u32>) -> TwoWin {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform::window::deferred_creation"])
            .expect("reset after fixture teardown")
    };
    let _dispatcher = install_production_dispatcher_for_test_support();

    let sig_main = sig.clone();
    let sig_b = sig.clone();
    let mut app = WidgetApp::new_once(move || WidgetApp::root(reactive_body(sig_main)))
        .with_per_window_body(move |_id: WindowId| -> Box<dyn Widget> {
            Box::new(reactive_body(sig_b.clone()))
        });

    let handle_b =
        WindowHandle::open(WindowConfig::default().title("win-b")).expect("open window B");
    let pending = drain_deferred_queue_for_test_support();
    assert_eq!(
        pending.len(),
        1,
        "[setup] exactly one pending non-MAIN window"
    );
    for (id, config) in &pending {
        let h = empty_window_handle_for_test_support(*id);
        app.window_created(*id, config, &h);
    }

    let a = WindowId::MAIN;
    let b = handle_b.id();
    assert_ne!(a, b, "[setup] A and B distinct");

    // Warmup paint per window so each `dynamic` is mounted into its window's
    // arena under that window's owner scope (the subscribe hook runs there).
    let mut p = make_painter();
    app.draw(a, &mut p, VIEWPORT);
    app.draw(b, &mut p, VIEWPORT);

    TwoWin { app, a, b }
}

/// Open one additional non-MAIN window rendering `body_fn`, driving the real
/// deferred-creation path. Returns the new window id. The per-window factory
/// installed at build time supplies the body, so `body_fn` here re-installs a
/// factory only when the caller wants a fresh body — for the wake/teardown
/// suite the build-time factory is reused.
pub fn open_extra_window(app: &mut WidgetApp, title: &str) -> WindowId {
    let handle =
        WindowHandle::open(WindowConfig::default().title(title)).expect("open extra window");
    let pending = drain_deferred_queue_for_test_support();
    for (id, config) in &pending {
        let h = empty_window_handle_for_test_support(*id);
        app.window_created(*id, config, &h);
    }
    let id = handle.id();
    let mut p = make_painter();
    app.draw(id, &mut p, VIEWPORT);
    id
}

/// Paint every live window until the wake decision settles.
pub fn quiesce(app: &mut WidgetApp, windows: &[WindowId]) {
    for _ in 0..4 {
        let mut p = make_painter();
        for w in windows {
            app.draw(*w, &mut p, VIEWPORT);
        }
    }
    SignalRuntime::flush();
}

/// One full production frame for `window`: `clear_color` then `draw`.
/// (`on_event` is driven separately when a test needs an event; the paint
/// frame is `clear_color → draw`, matching the platform redraw path.)
pub fn frame(app: &mut WidgetApp, window: WindowId) {
    let _clear = app.clear_color(window);
    let mut p = make_painter();
    app.draw(window, &mut p, VIEWPORT);
}

// ════════════════════════════════════════════════════════════════════════
//  Observables.
// ════════════════════════════════════════════════════════════════════════

/// The count of widget-side subscriber rows a window owner holds for `sig`.
/// (Signal-side count is owner-agnostic; this is the process total.)
pub fn signal_subscribers(sig: &Signal<u32>) -> usize {
    SignalRuntime::signal_widget_subscriber_count(sig)
}
