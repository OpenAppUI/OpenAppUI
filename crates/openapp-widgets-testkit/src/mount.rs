//! Canonical widget fixture construction and harness installation.
//! Prebuilt/customised apps use the same installer. Raw platform adapters
//! retain their own harness because that harness is their test subject.
use openapp_geo::Size;
use openapp_platform::{headless::HeadlessHarness, App, WindowConfig, WindowId};
use openapp_widget::{Widget, WidgetApp};

/// Whether installation consumes warmup frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capture {
    /// Leave the exact first frame to the caller; construction performs no tick.
    Unpainted,
    /// Run the existing idle-settling protocol before returning the fixture.
    Settled,
}

type Configure<A> = Box<dyn FnOnce(&mut A)>;

/// Explicit fixture geometry, receiving-window identity and capture semantics.
pub struct MountSpec<A: App = WidgetApp> {
    size: Size,
    scale_factor: f32,
    window: Option<WindowId>,
    capture: Capture,
    configure: Option<Configure<A>>,
    window_config: Option<WindowConfig>,
}
impl<A: App> From<Size> for MountSpec<A> {
    fn from(size: Size) -> Self {
        Self::new(size)
    }
}
impl<A: App> MountSpec<A> {
    /// Existing mount defaults: unit scale, app-declared window, settled capture.
    pub fn new(size: Size) -> Self {
        Self {
            size,
            scale_factor: 1.0,
            window: None,
            capture: Capture::Settled,
            configure: None,
            window_config: None,
        }
    }
    /// Preserve the requested physical scale exactly as the underlying harness does.
    pub fn scale_factor(mut self, scale: f32) -> Self {
        self.scale_factor = scale;
        self
    }
    /// Declare the receiving window. A fresh app is built using `WidgetApp::new_as`.
    /// For a prepared app this must equal its declared primary window.
    pub fn window(mut self, window: WindowId) -> Self {
        self.window = Some(window);
        self
    }
    /// Choose exact-first-frame versus settled capture.
    pub fn capture(mut self, capture: Capture) -> Self {
        self.capture = capture;
        self
    }
    /// Leave the first frame unconsumed.
    pub fn unpainted(self) -> Self {
        self.capture(Capture::Unpainted)
    }
    /// Configure the real app before harness construction, without another installer.
    pub fn configure(mut self, configure: impl FnOnce(&mut A) + 'static) -> Self {
        self.configure = Some(Box::new(configure));
        self
    }
    /// Open the receiving window with `config`, the way `run_app` opens the
    /// initial window: the app's pre-creation hook (`App::configure_window`)
    /// then its creation hook (`App::window_created`) run with it, so the
    /// window's config-carried intents (direction, theme, frame restore) apply
    /// exactly as in production. Without it, the harness opens no config.
    pub fn window_config(mut self, config: WindowConfig) -> Self {
        self.window_config = Some(config);
        self
    }
    /// Install an already-built or customised app through the one installer.
    /// Its existing per-window state is preserved; capture mode is explicit.
    pub fn install(self, app: A) -> HeadlessHarness<A> {
        install(self, app)
    }
}

/// Build inside the real app build session, then use the canonical installer.
/// Passing `Size` preserves the existing convenience spelling and settled default.
pub fn mount<W: Widget + 'static>(
    spec: impl Into<MountSpec>,
    root: impl FnOnce() -> W,
) -> HeadlessHarness<WidgetApp> {
    let spec = spec.into();
    openapp_text::install_default_text_model_registry_factory();
    let app = match spec.window {
        Some(window) => WidgetApp::new_as_once(window, || WidgetApp::root(root())),
        None => WidgetApp::new_once(|| WidgetApp::root(root())),
    };
    install(spec, app)
}

fn install<A: App>(mut spec: MountSpec<A>, mut app: A) -> HeadlessHarness<A> {
    let window = app.primary_window();
    if let Some(requested) = spec.window {
        assert_eq!(
            requested, window,
            "mount refused receiving window {requested:?}: prepared app declares {window:?}"
        );
    }
    assert!(
        app.layout_node_count(window).is_some(),
        "mount refused missing receiving window {window:?}"
    );
    if let Some(configure) = spec.configure.take() {
        configure(&mut app);
    }
    assert!(
        app.layout_node_count(window).is_some(),
        "mount configuration removed receiving window {window:?}"
    );
    let mut harness = HeadlessHarness::with_scale_factor(app, spec.size, spec.scale_factor);
    if let Some(mut config) = spec.window_config.take() {
        config.size = spec.size;
        harness.app().configure_window(window, &mut config);
        let handle = openapp_platform::window::empty_window_handle_for_test_support(window);
        harness.app_mut().window_created(window, &config, &handle);
    }
    if spec.capture == Capture::Settled {
        harness.tick_until_idle();
    }
    harness
}
