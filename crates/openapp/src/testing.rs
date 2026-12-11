//! Application-facing UI tests. Enable the `ui-testing` dev-dependency feature and
//! construct the application inside [`run`]. This uses the existing thread-affine
//! worker, headless Skia runtime, accessibility queries, and input dispatcher.
//! No native window or additional test runtime is created. Interaction tests
//! use the OS reduced-motion preference; animation-specific tests use the
//! lower-level harness.
//!
//! Actions and expectations settle immediate frame work without advancing time.
//! Use [`Ui::advance`] for timers/animations. Settling is bounded by the existing
//! harness budget; it does not wait for network requests or background threads.
//! Tests must supply deterministic application services for those dependencies.
use crate::{App, AxGesture, AxHit, AxRole, AxToggle, Key, Modifiers, Size, WidgetApp};
use openapp_platform::{headless::HeadlessHarness, query::Query};
use std::time::Duration;

thread_local! { static RUNNING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

/// Whether a [`run`] body is executing on this thread.
#[cfg_attr(debug_assertions, inline(never))]
fn running() -> bool {
    RUNNING.get()
}

/// Mark this thread as inside (or outside) a [`run`] body.
#[cfg_attr(debug_assertions, inline(never))]
fn set_running(value: bool) {
    RUNNING.set(value);
}

/// Run an application test on the shared framework worker. Build all signals,
/// models, and widgets inside this closure. Panics propagate to the test runner;
/// the worker remains available for subsequent tests. Nested calls are refused.
/// This is a headless worker, not the native OS main thread.
///
/// # Panics
///
/// Panics when called from inside another `run` body, and when `test` panics.
pub fn run<R: Send + 'static>(test: impl FnOnce() -> R + Send + 'static) -> R {
    assert!(!running(), "testing::run cannot be nested");
    let name = std::thread::current().name().map(str::to_owned);
    openapp_test_worker::on_main(move || {
        struct Guard(Option<String>);
        impl Drop for Guard {
            fn drop(&mut self) {
                set_running(false);
                openapp_platform::headless::set_test_name(self.0.take());
            }
        }
        let _guard = Guard(openapp_platform::headless::test_name());
        set_running(true);
        openapp_platform::headless::set_test_name(name);
        openapp_text::install_default_text_model_registry_factory();
        test()
    })
}

/// An exact accessibility role and optional announced name. Resolves afresh for
/// every operation, so no widget ID or stale synthetic item target is retained.
#[derive(Clone, Debug)]
pub struct Selector {
    role: AxRole,
    name: Option<String>,
}
/// Query the actual published accessibility role, including synthetic items.
pub fn role(role: AxRole) -> Selector {
    Selector { role, name: None }
}
impl Selector {
    /// Require this exact accessible name, including `labelled_by` resolution.
    pub fn named(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }
}

/// Explicit environment for sequential test/preview cases. Device scale changes
/// pixel density; accessibility text_scale changes typography. These injections
/// use the existing headless OS seams, not independent per-component overrides.
///
/// Build one from [`Environment::default`] (light theme, `en-US`, reduced
/// motion, device scale 1) and assign the fields the case changes; the struct
/// can gain fields, so it has no literal form outside this crate. Hand it to
/// [`Ui::configure`].
///
/// ```
/// use openapp::testing::Environment;
///
/// let mut dark_german = Environment::default();
/// dark_german.theme = openapp::Theme::dark();
/// dark_german.locales = vec![openapp::Locale::DE];
/// dark_german.accessibility.text_scale = 1.5;
/// dark_german.device_scale = 2.0;
/// ```
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Environment {
    /// Full appearance tokens for the receiving app.
    pub theme: crate::Theme,
    /// Preferred languages, negotiated by the app locale service.
    pub locales: Vec<crate::Locale>,
    /// Complete accessibility baseline, including text scale and reduced motion.
    pub accessibility: crate::AccessibilityPreferences,
    /// Physical pixels per logical pixel; must be positive and finite.
    pub device_scale: f32,
}
impl Default for Environment {
    fn default() -> Self {
        let mut accessibility = crate::AccessibilityPreferences::default();
        accessibility.reduce_motion = true;
        Self {
            theme: crate::Theme::light(),
            locales: vec![crate::Locale::EN_US],
            accessibility,
            device_scale: 1.0,
        }
    }
}

/// One application's receiving-window test session. Uses the real widget runtime
/// and Skia headless painter. Queries include shown main-tree and popup targets;
/// hidden/retiring nodes are excluded by the existing query engine.
pub struct Ui {
    harness: HeadlessHarness<WidgetApp>,
}
impl Ui {
    /// Mount a prepared app at logical `size`, then settle immediate frame work.
    /// Call inside [`run`]. The app's declared primary window is the receiver.
    /// Reduced motion is enabled for deterministic interaction tests.
    ///
    /// # Panics
    ///
    /// Panics when called outside a [`run`] body.
    pub fn new(app: WidgetApp, size: Size) -> Self {
        assert!(running(), "construct Ui inside testing::run");
        let mut ui = Self {
            harness: HeadlessHarness::new(app, size)
                .with_ax_demand(openapp_platform::HeadlessAxDemand::Incremental),
        };
        ui.harness.env().set_reduce_motion(true);
        ui.settle();
        ui
    }
    /// Resize the receiving window in logical pixels and settle layout.
    ///
    /// # Panics
    ///
    /// Panics unless both dimensions of `size` are positive and finite.
    pub fn resize(&mut self, size: Size) {
        assert!(
            size.width.is_finite()
                && size.height.is_finite()
                && size.width > 0.0
                && size.height > 0.0,
            "UI size must be positive and finite"
        );
        self.harness.resize(size);
        self.settle();
    }
    /// Apply a complete environment through the production headless seams.
    /// Use sequential cases: accessibility and published locale services share
    /// process/thread state. Supply a fresh baseline for each case.
    ///
    /// # Panics
    ///
    /// Panics unless the device scale and the accessibility text scale are
    /// positive and finite.
    pub fn configure(&mut self, environment: Environment) {
        assert!(
            environment.device_scale.is_finite() && environment.device_scale > 0.0,
            "device scale must be positive and finite"
        );
        assert!(
            environment.accessibility.text_scale.is_finite()
                && environment.accessibility.text_scale > 0.0,
            "text scale must be positive and finite"
        );
        self.harness
            .env()
            .set_system_theme(environment.theme)
            .set_system_locales(environment.locales)
            .set_accessibility_prefs(environment.accessibility)
            .set_scale_factor(environment.device_scale);
        self.settle();
    }
    /// Render and write a PNG through the existing Skia frame capture path.
    /// Parent directories are created; a write error is ignored, as it is by
    /// the underlying frame capture.
    pub fn save_png(&mut self, path: impl AsRef<std::path::Path>) {
        self.settle();
        self.harness.snapshot().write_png(path.as_ref());
    }
    /// Current snapshot dimensions in device pixels.
    pub fn physical_size(&self) -> (u32, u32) {
        self.harness.physical_size()
    }

    /// Flush pending reactive, layout, and paint work at the current test time.
    /// Does not fast-forward timers or sleep. Panics if the frame budget is exhausted.
    pub fn settle(&mut self) {
        self.harness.tick_until_presented();
    }
    /// Advance the existing virtual clock, dispatch due timers, and settle frames.
    pub fn advance(&mut self, duration: Duration) {
        self.harness.advance(duration);
        self.settle();
    }
    /// Send a real pointer click at the unique target's published bounds. No
    /// coordinate knowledge is needed. Disabled or unlaid-out targets are refused.
    /// Use [`Self::activate`] to test the accessibility action route instead.
    #[track_caller]
    pub fn click(&mut self, selector: Selector) {
        self.settle();
        let hit = self.resolve(&selector);
        self.require_enabled(&selector, &hit);
        if !hit.bounds.is_some_and(|b| {
            b.origin.x.is_finite()
                && b.origin.y.is_finite()
                && b.size.width.is_finite()
                && b.size.height.is_finite()
                && b.size.width > 0.0
                && b.size.height > 0.0
        }) {
            self.fail(&selector, "target has no usable on-screen bounds");
        }
        self.harness.click_hit(&hit);
        self.settle();
    }
    /// Activate through the real inbound accessibility action router. This keeps
    /// synthetic item identity intact and requires a published Click action.
    #[track_caller]
    pub fn activate(&mut self, selector: Selector) {
        self.perform(selector, AxGesture::Press);
    }
    /// Request focus through the accessibility router. Assert [`Expectation::focused`]
    /// when the test needs to verify that focus was accepted.
    #[track_caller]
    pub fn focus(&mut self, selector: Selector) {
        self.perform(selector, AxGesture::Focus);
    }
    #[track_caller]
    fn perform(&mut self, selector: Selector, gesture: AxGesture) {
        self.settle();
        let hit = self.resolve(&selector);
        self.require_enabled(&selector, &hit);
        let supported = match gesture {
            AxGesture::Press => hit.actions.press,
            AxGesture::Focus => hit.actions.focus,
            _ => false,
        };
        if !supported {
            self.fail(&selector, &format!("target does not publish {gesture:?}"));
        }
        let window = self.harness.window_id();
        if !self
            .harness
            .app_mut()
            .ax_perform(window, hit.target, gesture)
        {
            self.fail(&selector, "application refused the accessibility action");
        }
        self.settle();
    }
    /// Send one key through the normal keyboard dispatcher, then settle.
    pub fn press(&mut self, key: Key) {
        self.harness.press_key(key);
        self.settle();
    }
    /// Send a modified key chord, then settle.
    pub fn chord(&mut self, modifiers: Modifiers, key: Key) {
        self.harness.chord(modifiers, key);
        self.settle();
    }
    /// Replace an editor's contents using focus, Select All, and normal keyboard
    /// input. Empty text clears the editor. Read-only targets are refused.
    ///
    /// # Panics
    ///
    /// Panics, with the published tree, when `selector` does not resolve to
    /// exactly one text editor, when that editor is read-only, or when it does
    /// not take focus.
    #[track_caller]
    pub fn fill(&mut self, selector: Selector, text: &str) {
        self.settle();
        let hit = self.resolve(&selector);
        if !matches!(
            hit.node.role,
            AxRole::TextField | AxRole::MultilineTextField
        ) {
            self.fail(&selector, "fill requires a text editor");
        }
        if hit.node.state.read_only {
            self.fail(&selector, "target is read-only");
        }
        self.focus(selector.clone());
        self.expect(selector).focused();
        self.chord(Modifiers::ACCELERATOR, Key::Character("a".into()));
        self.press(Key::Backspace);
        self.type_text(text);
    }
    /// Type into the currently focused editor through normal text input.
    pub fn type_text(&mut self, text: &str) {
        self.harness.type_str(text);
        self.settle();
    }
    /// Deliver IME preedit; cursor offsets follow the existing platform contract
    /// (UTF-8 byte offsets). Preedit is not committed application state.
    pub fn compose(&mut self, text: &str, cursor: Option<(usize, usize)>) {
        self.harness.compose(text, cursor);
        self.settle();
    }
    /// Commit IME text through the normal input path.
    pub fn commit(&mut self, text: &str) {
        self.harness.commit(text);
        self.settle();
    }
    /// Begin assertions over a fresh role/name query. Single-target assertions
    /// reject ambiguity; use `count` or `absent` for collection assertions.
    pub fn expect(&mut self, selector: Selector) -> Expectation<'_> {
        self.settle();
        Expectation { ui: self, selector }
    }
    /// A bounded diagnostic of the actual published accessibility tree. Names
    /// and values are included; avoid using sensitive real data in test fixtures.
    pub fn tree(&self) -> String {
        use std::fmt::Write;
        let hits = self.harness.ax_walk();
        let mut output = String::from("Accessibility tree (shown targets):\n");
        let mut depths = Vec::new();
        for (index, hit) in hits.iter().take(120).enumerate() {
            let depth = hit
                .parent
                .and_then(|p| hits[..index].iter().position(|h| h.target == p))
                .map_or(0, |p| depths[p] + 1);
            depths.push(depth);
            let _ = writeln!(
                output,
                "{}{:?} name={:?} value={:?} disabled={} focused={} checked={:?}",
                "  ".repeat(depth.min(12)),
                hit.node.role,
                hit.announced_label,
                hit.node.value,
                hit.node.state.disabled,
                hit.node.state.focused,
                hit.node.state.checked
            );
        }
        if hits.len() > 120 {
            let _ = writeln!(output, "… {} more targets", hits.len() - 120);
        }
        output
    }
    fn matches(&self, selector: &Selector) -> Vec<AxHit> {
        self.harness
            .find(Query::role(selector.role, selector.name.as_deref()))
            .into_ax()
    }
    #[track_caller]
    fn resolve(&self, selector: &Selector) -> AxHit {
        let mut hits = self.matches(selector);
        if hits.len() != 1 {
            self.fail(
                selector,
                &format!("expected exactly one target, found {}", hits.len()),
            );
        }
        hits.remove(0)
    }
    #[track_caller]
    fn require_enabled(&self, selector: &Selector, hit: &AxHit) {
        if hit.node.state.disabled {
            self.fail(selector, "target is disabled");
        }
    }
    #[track_caller]
    fn fail(&self, selector: &Selector, reason: &str) -> ! {
        panic!("UI query {selector:?}: {reason}\n{}", self.tree())
    }
}

/// Assertions over the actual published name/value/state. Each assertion resolves
/// its selector again; these are immediate assertions, not wall-clock polling.
#[must_use = "call an assertion such as exists(), text(), or count()"]
pub struct Expectation<'a> {
    ui: &'a mut Ui,
    selector: Selector,
}
impl Expectation<'_> {
    /// Require exactly one shown target.
    #[track_caller]
    pub fn exists(self) {
        self.ui.resolve(&self.selector);
    }
    /// Require no shown targets (including synthetic targets).
    #[track_caller]
    pub fn absent(self) {
        self.count(0);
    }
    /// Require exactly `expected` matches; this does not pick the first match.
    #[track_caller]
    pub fn count(self, expected: usize) {
        let actual = self.ui.matches(&self.selector).len();
        if actual != expected {
            self.ui.fail(
                &self.selector,
                &format!("expected {expected} targets, found {actual}"),
            );
        }
    }
    /// Compare the published value, or announced name when there is no value.
    /// This asserts accessibility text, not OCR or arbitrary descendant text.
    #[track_caller]
    pub fn text(self, expected: &str) {
        let hit = self.ui.resolve(&self.selector);
        let actual = hit.node.value.as_deref().or(hit.announced_label.as_deref());
        if actual != Some(expected) {
            self.ui.fail(
                &self.selector,
                &format!("expected text {expected:?}, found {actual:?}"),
            );
        }
    }
    /// Require the unique target to be enabled.
    #[track_caller]
    pub fn enabled(self) {
        let hit = self.ui.resolve(&self.selector);
        self.ui.require_enabled(&self.selector, &hit);
    }
    /// Require the unique target to be disabled.
    #[track_caller]
    pub fn disabled(self) {
        if !self.ui.resolve(&self.selector).node.state.disabled {
            self.ui.fail(&self.selector, "expected disabled target");
        }
    }
    /// Compare the target's semantic validation state.
    #[track_caller]
    pub fn invalid(self, expected: bool) {
        if self.ui.resolve(&self.selector).node.state.invalid != expected {
            self.ui
                .fail(&self.selector, &format!("expected invalid={expected}"));
        }
    }
    /// Require the unique target to publish focused state.
    #[track_caller]
    pub fn focused(self) {
        if !self.ui.resolve(&self.selector).node.state.focused {
            self.ui.fail(&self.selector, "expected focused target");
        }
    }
    /// Require the target's announced orientation.
    #[track_caller]
    pub fn orientation(self, expected: crate::AxOrientation) {
        let actual = self.ui.resolve(&self.selector).node.state.orientation;
        if actual != Some(expected) {
            self.ui.fail(
                &self.selector,
                &format!("expected orientation {expected:?}, found {actual:?}"),
            );
        }
    }
    /// Require the target's published checked state, including `Mixed`.
    #[track_caller]
    pub fn checked(self, expected: AxToggle) {
        let actual = self.ui.resolve(&self.selector).node.state.checked;
        if actual != Some(expected) {
            self.ui.fail(
                &self.selector,
                &format!("expected checked={expected:?}, found {actual:?}"),
            );
        }
    }
}
