//! Shared test harness for `openapp-devtools` integration tests that
//! touch the `openapp-signals` runtime.
//!
//! # Thread-affinity routing
//!
//! `openapp-signals` enforces single-threaded access via a process-
//! global `OnceLock<ThreadId>` (P0.3 / P1.1 pattern). `cargo test` runs
//! tests in parallel; without serialization the second test's thread
//! fails the debug-assert. [`on_main`] reroutes a closure onto a
//! singleton worker thread that is the only thread to touch the
//! signals runtime.
//!
//! Mirrors `crates/openapp-widgets/tests/common/mod.rs` § "Thread-
//! affinity routing" verbatim. Every devtools test that constructs a
//! `DevToolsRoot` / `DirtyDiffPaneWidget` / `RepaintChainPaneWidget`
//! (any pane that stores a scope-local `Signal<T>`) MUST route through
//! `on_main`. The pre-P4.27c-2 read-only panes did NOT touch
//! `openapp-signals` so the pre-existing devtools tests skipped this
//! routing; P4.27c-2 lands `DirtyDiffPaneWidget::new` +
//! `RepaintChainPaneWidget::new` each calling `Signal::new`, which
//! means `DevToolsRoot::new` now transitively touches the signals
//! runtime — every test that constructs `DevToolsRoot` after P4.27c-2

//! must route through `on_main`.

// P4.4.0 — production-shape pixel/structure-witness harness (Phase 4.4).
// Re-exported here so devtools tests reach it via `common::flame_witness`.
// Gated on the same `devtools` + `widget-body` features the harness needs
// (it constructs `DevToolsRoot` / `FrameFlameGraphPane` + drives
// `WidgetApp` through the headless harness).
#[cfg(all(feature = "devtools", feature = "widget-body"))]
pub mod flame_witness;

#[cfg(all(feature = "devtools", feature = "widget-body"))]
pub mod flame_native;

// w5-68 — checked-in ring fixtures: the known record list a data-bearing
// golden renders instead of the live ring.
#[cfg(all(feature = "devtools", feature = "widget-body"))]
#[allow(dead_code)]
pub mod ring_fixture;

/// Run `f` on the singleton worker thread and propagate panics back.
///
/// Required for any test body that touches the `openapp-signals`
/// runtime — e.g., constructs `DevToolsRoot` or any P4.27c-2 stateful
/// pane (`DirtyDiffPaneWidget`, `RepaintChainPaneWidget`).
pub fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_test_worker::on_main(move || {
        static INIT: std::sync::Once = std::sync::Once::new();
        INIT.call_once(|| {
            // Inspector controls contain real text fields. Match WidgetApp startup
            // before any arena captures its text-model registry factory.
            #[cfg(all(feature = "devtools", feature = "widget-body"))]
            openapp_text::install_default_text_model_registry_factory();
        });
        f()
    })
}

#[cfg(all(feature = "devtools", feature = "widget-body"))]
pub mod event_log_probe;

#[cfg(all(feature = "devtools", feature = "widget-body"))]
#[allow(dead_code)]
pub mod lifecycle;

/// Geometry preparation for a DETACHED widget fixture (card `w5-68`). Since
/// b46801d00 a widget paints and hit-tests its PREPARED geometry, which the
/// runtime prepares for a mounted widget; a fixture that paints a widget
/// straight from an arena must bind and prepare it first, or it paints what
/// was never prepared (the Signal Backtrace pane's inline row list: no rows).
#[cfg(all(feature = "devtools", feature = "widget-body"))]
#[allow(dead_code)]
pub mod detached_geometry {
    use openapp_geo::space::{Committed, Rect as SpaceRect, Window};
    use openapp_geo::WidgetId;
    type Rect = SpaceRect<Committed>;
    use openapp_widget::WidgetArena;

    /// Bind `id`'s geometry declaration to a fixture-owned source — ONCE per
    /// widget instance (a mounted handle binds once; keep the source and
    /// `set` it for later bounds).
    pub fn bind(
        arena: &WidgetArena,
        id: WidgetId,
        bounds: Rect,
    ) -> openapp_signals::Signal<Option<Rect>> {
        let source = openapp_signals::Signal::new(Some(bounds));
        let widget = arena.get(id).expect("fixture widget in arena");
        if let Some(declaration) = widget.geometry() {
            let _ = declaration.bind(source.read_only());
        }
        openapp_signals::SignalRuntime::settle_derived();
        source
    }

    /// Prepare `id`'s geometry at `bounds` (after `bind`; again after any
    /// state change the prepared geometry reads, e.g. a scroll).
    pub fn prepare(arena: &WidgetArena, id: WidgetId, bounds: Rect) {
        openapp_signals::SignalRuntime::settle_derived();
        let app_theme = openapp_style::Theme::light();
        let theme = openapp_style::ComputedStyle::from_theme(&app_theme);
        let widget = arena.get(id).expect("fixture widget in arena");
        // Explicit detached canvas: this fixture's allocated rectangle is also
        // its native canvas; no mounted mapping is fabricated.
        let viewport = SpaceRect::<Window>::new(
            bounds.origin.x,
            bounds.origin.y,
            bounds.size.width,
            bounds.size.height,
        );
        // The explicit detached constructor names the native canvas
        // separately while preparation consumes Committed bounds.
        let ctx = openapp_widget::GeometryCtx::new_detached(
            &theme,
            &app_theme,
            arena,
            id,
            viewport,
            1.0,
            openapp_geo::LayoutDirection::Ltr,
        );
        ctx.prepare_detached(widget, bounds);
        openapp_signals::SignalRuntime::settle_derived();
    }
}

/// A historical detached/headless fixture inspecting the same explicit window.
/// Production's factory reads an opened session; this test fixture declares both ids.
#[cfg(all(feature = "devtools", feature = "widget-body"))]
#[allow(dead_code)]
pub fn devtools_same_window_fixture() -> Box<dyn openapp_widget::Widget> {
    Box::new(openapp_devtools::with_instrument_palette(
        openapp_devtools::DevToolsRoot::new_for_test(
            openapp_platform::WindowId::MAIN,
            openapp_platform::WindowId::MAIN,
        ),
    ))
}

// The producer stays live and the inspector mounts in another actual
// window of the SAME app.
#[cfg(all(feature = "devtools", feature = "widget-body"))]
#[allow(dead_code)]
pub fn with_owned_signal_graph<R>(
    producer: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    f: impl FnOnce(&openapp_devtools::SignalGraphPaneWidget) -> R,
) -> R {
    use openapp_platform::App;
    let inspected = producer.window_id();
    let tool = producer
        .app_mut()
        .create_window(openapp_platform::WindowConfig::default());
    producer.app_mut().set_body(tool, move || {
        openapp_widget::WidgetApp::root(openapp_devtools::with_instrument_palette(
            openapp_devtools::SignalGraphPaneWidget::new(inspected, true),
        ))
    });
    let size = openapp_platform::headless::DEFAULT_SIZE;
    for turn in 0..3 {
        let state = openapp_paint::WindowPainterState::for_test_raster((
            size.width as u32,
            size.height as u32,
        ));
        let mut painter = openapp_paint::SkiaPainter::begin_test_frame_into(
            state,
            (size.width as u32, size.height as u32),
            1.0,
            openapp_paint::Color::rgb(242, 242, 242),
        );
        producer
            .app_mut()
            .runtime(tool)
            .unwrap()
            .arm_fault_force_full_clear();
        producer.app_mut().draw(tool, &mut painter, size);
        let _state = painter.end_test_frame_into();
        if turn < 2 {
            let _ = producer.tick();
        }
    }
    let runtime = producer.app().runtime(tool).unwrap();
    let arena = runtime.arena();
    let id = runtime
        .descendants(runtime.root().unwrap())
        .into_iter()
        .find(|id| {
            arena
                .get(*id)
                .is_some_and(|widget| widget.type_name() == "SignalGraphPaneWidget")
        })
        .unwrap();
    let pane = (arena.get(id).unwrap() as &dyn std::any::Any)
        .downcast_ref::<openapp_devtools::SignalGraphPaneWidget>()
        .unwrap();
    f(pane)
}

/// A mounted, transparent test reader. Its subscriptions are recorded by the
/// runtime's normal widget-paint scope; no synthetic owner table is installed.
#[cfg(all(feature = "devtools", feature = "widget-body"))]
#[allow(dead_code)]
pub struct SignalReaderFixture<T: Clone + 'static>(pub Vec<openapp_signals::ReadSignal<T>>);
#[cfg(all(feature = "devtools", feature = "widget-body"))]
impl<T: Clone + 'static> openapp_widget::Renderable for SignalReaderFixture<T> {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        for signal in &self.0 {
            let _ = signal.get();
        }
    }
}
#[cfg(all(feature = "devtools", feature = "widget-body"))]
impl<T: Clone + 'static> openapp_widget::Widget for SignalReaderFixture<T> {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn type_name(&self) -> &'static str {
        "SignalReaderFixture"
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

/// Full inspector shell plus a real subject window with transparent readers.
#[cfg(all(feature = "devtools", feature = "widget-body"))]
#[allow(dead_code)]
pub fn devtools_with_signal_readers(
    size: openapp_geo::Size,
    count: usize,
) -> openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp> {
    use openapp_platform::App;
    openapp_devtools::install_devtools_with(openapp_devtools::DevToolsConfig::default());
    let mut app = openapp_widget::WidgetApp::new(|| {
        openapp_widget::WidgetApp::root(openapp_widgets::text(""))
    });
    let tool = app.primary_window();
    let inspected = app.create_window(openapp_platform::WindowConfig::default());
    assert_ne!(
        inspected, tool,
        "subject and tool must be separate actual windows"
    );
    let _ = openapp_widget::set_devtools_window_predicate(|window| {
        window == openapp_platform::WindowId::MAIN
    });
    app.set_body(inspected, move || {
        let signals: Vec<_> = (0..count)
            .map(|value| openapp_signals::Signal::new(value as u32))
            .collect();
        for signal in &signals {
            signal.set(signal.peek() + 1);
        }
        openapp_widget::WidgetApp::root(SignalReaderFixture(
            signals.iter().map(|signal| signal.read_only()).collect(),
        ))
    });
    app.set_body(tool, move || {
        openapp_widget::WidgetApp::root(openapp_devtools::DevToolsRoot::new_for_test(
            inspected, tool,
        ))
    });
    let app = openapp_devtools::in_instrument_palette(app);
    let mut h = openapp_widgets_testkit::MountSpec::new(size)
        .unpainted()
        .install(app);
    for _ in 0..3 {
        let state = openapp_paint::WindowPainterState::for_test_raster((
            size.width as u32,
            size.height as u32,
        ));
        let mut p = openapp_paint::SkiaPainter::begin_test_frame_into(
            state,
            (size.width as u32, size.height as u32),
            1.0,
            openapp_paint::Color::rgb(242, 242, 242),
        );
        h.app_mut().draw(inspected, &mut p, size);
        let _ = p.end_test_frame_into();
        let _ = h.tick();
    }
    // The group is activated later by the caller; publish from the actual
    // subject's already established reader edges through the same request.
    openapp_widget::devtools_bridge::request(
        openapp_widget::devtools_bridge::InspectRequest::SignalOwners {
            window: inspected,
            enabled: true,
        },
    );
    let state =
        openapp_paint::WindowPainterState::for_test_raster((size.width as u32, size.height as u32));
    let mut p = openapp_paint::SkiaPainter::begin_test_frame_into(
        state,
        (size.width as u32, size.height as u32),
        1.0,
        openapp_paint::Color::rgb(242, 242, 242),
    );
    h.app_mut().draw(inspected, &mut p, size);
    let _ = p.end_test_frame_into();
    let _ = h.app_mut().about_to_wait();
    let rt = h.app().runtime(inspected).unwrap();
    assert_eq!(
        rt.arena().get(rt.root().unwrap()).unwrap().type_name(),
        "SignalReaderFixture"
    );
    assert!(
        !openapp_widget::devtools_bridge::window_signal_owners(inspected).is_empty(),
        "actual subject readers publish before sampling"
    );
    h
}
