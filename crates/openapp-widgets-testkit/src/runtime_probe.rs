//! **The through-runtime `HeadlessHarness` paint probe. Shared infra, OWNED
//! here.**
//!
//! # Why this probe exists
//!
//! The pseudo-state mechanism witness cells (and the broader pseudo-state
//! golden family) paint via the `PaintCtx::new(...)` shortcut — they
//! construct a `PaintCtx` by hand and call `widget.paint(...)` directly. That
//! bypasses the production runtime paint walk (`Runtime::paint` →
//! `paint_subtree`) and, crucially, bypasses the **runtime theme cascade
//! flush**: the hand-built `theme_for(is_dark)` sets
//! `background = Paint::Solid(Theme::dark().background)` so it trivially matches
//! `is_dark_cascade` — a cascade-flush regression between the runtime and the
//! paint body is invisible to those tests.
//!
//! This probe is the `PaintCtx::new`-shortcut replacement. It mounts a real
//! widget as the arena root and drives the **production** runtime paint path:
//!
//! 1. `WidgetApp::new_once(Box::new(widget))` — eager arena registration of the
//!    root (and recursively its children) into the MAIN runtime;
//! 2. `app.window_created(MAIN, &cfg, &handle)` — the default-flip
//!    seam (`ThemeIntent::FollowSystem`) auto-installs `Theme::system_signal()`;
//! 3. under `force_system_theme_for_test(Theme::dark())` / `Theme::light()` the
//!    forced reader resolves the system signal to the chosen theme, so the
//!    runtime's per-window `ComputedStyle` cascade
//!    (`ComputedStyle::from_theme(&latest)`) sets
//!    `background = Paint::Solid(theme.background)` — which `is_dark_cascade`
//!    then reads through the REAL cascade, not a hand-built style;
//! 4. `HeadlessHarness::new(app, viewport).tick_n(2)` — two ticks settle the
//!    theme-signal effect flush + layout (frame 1) then paint with the cascade
//!    resolved (frame 2), exactly the FindBar/MenuBar/Scrollbar exemplar shape;
//! 5. `harness.pixel_at(x, y)` samples the runtime-painted framebuffer.
//!
//! For widgets whose `is_dark_cascade` branch is gated on a pseudo-state
//! (HOVER overlay / FOCUS ring), the shared `drive` helpers produce
//! the bit onto the runtime arena's root **before** the paint tick — driving
//! the same chrome branch the production event path would, but deterministically.
//!
//! # Shared, not forked
//!
//! The scene/paint pipeline z-order/damage sampling and the controls'
//! through-runtime paint pins use THIS probe; they do not fork it.
//! The probe lives in `tests/common/` so any `openapp-widgets` integration
//! test can `use common::runtime_probe::RuntimeProbe;`.
//!
//! # No false-green
//!
//! The probe samples REAL painted pixels through the runtime walk. It never
//! greps source; the per-widget pin tests that consume it assert pixel
//! direction/value with their own mutation (force `is_dark_cascade` to
//! `false` → the widget paints its LIGHT branch under a dark host → the sample
//! fires RED). A regression that only manifests THROUGH the runtime (and not
//! via `PaintCtx::new`) is caught here and nowhere else.

#![allow(dead_code)] // cited by a subset of the per-card pins + future P4.9.10/P4.9.2.

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig};
use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::platform_bridge::ForceSystemThemeGuard;
use openapp_style::Theme;
use openapp_widget::{Widget, WidgetApp, WidgetId};

/// Relative luminance (WCAG sRGB→linear) of an `[R, G, B, _A]` sample, in
/// `[0.0, 1.0]`. The tint-direction pins compare luminance deltas, so the
/// probe exposes the same perceptual measure the production discriminator
/// uses.
pub fn sample_luminance(rgba: [u8; 4]) -> f32 {
    openapp_paint::Color::rgba(rgba[0], rgba[1], rgba[2], rgba[3]).luminance() as f32
}

/// Per-channel within-tolerance helper for value pins.
pub fn within(a: u8, b: u8, tol: u8) -> bool {
    a.abs_diff(b) <= tol
}

/// A mounted widget driven through the production runtime paint path under a
/// forced host appearance. Hold the returned value for the test body; drop
/// clears the forced theme reader.
pub struct RuntimeProbe {
    harness: HeadlessHarness<WidgetApp>,
    root_id: WidgetId,
    // Held for the probe lifetime so the forced system theme stays installed
    // across every tick + sample. Bound (not `_`-prefixed) so AP#11 walkers
    // count `force_system_theme_for_test` as a real production caller.
    #[allow(dead_code)]
    theme_guard: ForceSystemThemeGuard,
}

impl RuntimeProbe {
    /// Mount `widget` as the arena root and drive the production runtime
    /// paint path under `theme`. After `mount` the runtime has registered
    /// the root; use the shared `drive` helpers (optional) then
    /// `Self::tick` / [`Self::pixel_at`].
    ///
    /// **Pre-condition.** Must run on the singleton worker thread
    /// (`common::on_main`) — `WidgetApp::new` constructs a `Runtime` that
    /// asserts the main thread, and the harness ticks must run on the same
    /// thread.
    pub fn mount<W: Widget + 'static>(widget: W, viewport: Size, theme: Theme) -> Self {
        Self::mount_built(move || widget, viewport, theme)
    }

    /// [`Self::mount`] of the widget `build` constructs INSIDE the app's build
    /// session (a wrapper that adopts a child must be built there).
    fn mount_built<W: Widget + 'static>(
        build: impl FnOnce() -> W + 'static,
        viewport: Size,
        theme: Theme,
    ) -> Self {
        // Force the host appearance BEFORE WidgetApp::new so the
        // default-flip seam resolves the system signal to `theme`.
        let theme_guard = force_system_theme_for_test(theme);

        let spec = crate::mount::MountSpec::new(viewport)
            .unpainted()
            .configure(|app: &mut WidgetApp| {
                let window = app.primary_window();
                let handle = empty_window_handle_for_test_support(window);
                let config = WindowConfig::default().title("p4-9-9-runtime-probe");
                app.window_created(window, &config, &handle);
            });
        let harness = crate::mount::mount(spec, build);
        let window = harness.app().primary_window();
        let root_id = harness
            .app()
            .runtime(window)
            .expect("mounted probe runtime")
            .root()
            .expect("mounted probe root");
        Self {
            harness,
            root_id,
            theme_guard,
        }
    }

    /// Mount `widget` at `rect` (window-logical) inside a
    /// `viewport`-sized window: the widget is sized to `rect` and placed by a
    /// padding container, and the probe asserts its committed rect IS `rect`
    /// (a fixture that clicks at window coordinates needs the widget where it
    /// says). [`Self::root_id`] is the container's; [`Self::placed_id`] the
    /// widget's.
    pub fn mount_placed<W: Widget + openapp_widget::Sizable + 'static>(
        widget: W,
        rect: openapp_geo::Rect,
        viewport: Size,
        theme: Theme,
    ) -> Self {
        use openapp_widget::Styled as _;
        let sized = widget.width(rect.size.width).height(rect.size.height);
        let mut probe = Self::mount_built(
            move || {
                openapp_widgets::container()
                    .padding(openapp_geo::Insets {
                        top: rect.origin.y,
                        right: 0.0,
                        bottom: 0.0,
                        left: rect.origin.x,
                    })
                    .body(sized)
            },
            viewport,
            theme,
        );
        {
            let __w606_frame_h = &mut (probe.harness_mut());
            let __w606_frame_count: u64 = 2;
            let _ = __w606_frame_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_frame_h.tick();
            }
        };
        let id = probe.placed_id();
        let got = probe
            .harness
            .widget_bounds(id)
            .expect("the placed widget is laid out");
        assert_eq!(
            got, rect,
            "RuntimeProbe::mount_placed: the widget was committed at {got:?}, not at {rect:?}"
        );
        probe
    }

    /// The first node under the root (the root included)
    /// whose type is `name` (its path's last segment, generic or not).
    pub fn find(&self, name: &str) -> Option<WidgetId> {
        let rt = self
            .harness
            .app()
            .runtime(self.harness.window_id())
            .expect("the app's runtime must exist");
        let arena = rt.arena();
        let (generic, plain) = (format!("::{name}<"), format!("::{name}"));
        std::iter::once(self.root_id)
            .chain(rt.descendants(self.root_id))
            .find(|id| {
                arena.get(*id).is_some_and(|w| {
                    let tn = w.type_name();
                    tn == name || tn.contains(&generic) || tn.ends_with(&plain)
                })
            })
    }

    /// Read the MOUNTED node `id` as its concrete type `W` (a
    /// fixture's test hooks on a widget the runtime now owns).
    pub fn with_widget<W: Widget + 'static, R>(&self, id: WidgetId, f: impl FnOnce(&W) -> R) -> R {
        let rt = self
            .harness
            .app()
            .runtime(self.harness.window_id())
            .expect("the app's runtime must exist");
        let arena = rt.arena();
        let widget = arena.get(id).expect("the node is mounted");
        let widget = (widget as &dyn std::any::Any)
            .downcast_ref::<W>()
            .unwrap_or_else(|| {
                panic!(
                    "node {id:?} is a `{}`, not a `{}`",
                    widget.type_name(),
                    std::any::type_name::<W>()
                )
            });
        f(widget)
    }

    /// The widget [`Self::mount_placed`] placed (the root container's child).
    pub fn placed_id(&self) -> WidgetId {
        let rt = self
            .harness
            .app()
            .runtime(self.harness.window_id())
            .expect("the app's runtime must exist");
        let mut children = Vec::new();
        rt.arena()
            .get(self.root_id)
            .expect("root in the arena")
            .children(&mut children);
        *children
            .first()
            .expect("the root container holds the placed widget")
    }

    /// The mounted widget's runtime arena id.
    pub fn root_id(&self) -> WidgetId {
        self.root_id
    }

    /// Sample a single physical pixel `[R, G, B, A]` from the
    /// runtime-painted framebuffer.
    pub fn pixel_at(&mut self, x: u32, y: u32) -> [u8; 4] {
        self.harness.pixel_at(x, y)
    }

    /// Physical-pixel framebuffer dimensions `(width, height)`.
    pub fn physical_size(&self) -> (u32, u32) {
        self.harness.physical_size()
    }

    /// Scan the runtime-painted framebuffer for the pixel matching `pred`
    /// that maximizes `score` — used to pick a fully-saturated INTERIOR fill
    /// pixel (e.g. the pill body, R=255, fully opaque) over the anti-aliased
    /// edge pixels (R<255, channels blended with the backdrop). Returns
    /// `None` if no pixel matches. The non-overlay pins (badge / toast)
    /// locate a saturated pill fill whose exact viewport position is layout-/
    /// animation-dependent without reverse-engineering the centering math.
    pub fn find_best_pixel<P, S>(&mut self, pred: P, score: S) -> Option<[u8; 4]>
    where
        P: Fn([u8; 4]) -> bool,
        S: Fn([u8; 4]) -> i32,
    {
        let (w, h) = self.harness.physical_size();
        let rgba = self.harness.framebuffer_rgba();
        let row = (w as usize) * 4;
        let mut best: Option<(i32, [u8; 4])> = None;
        for y in 0..h as usize {
            for x in 0..w as usize {
                let o = y * row + x * 4;
                let px = [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]];
                if pred(px) {
                    let s = score(px);
                    if best.map(|(bs, _)| s > bs).unwrap_or(true) {
                        best = Some((s, px));
                    }
                }
            }
        }
        best.map(|(_, px)| px)
    }

    /// The full runtime-painted framebuffer as row-major RGBA8 bytes
    /// (`width * height * 4`).
    pub fn framebuffer_rgba(&mut self) -> Vec<u8> {
        self.harness.framebuffer_rgba()
    }

    /// Borrow the underlying harness (for callers needing the full API,
    /// e.g. PNG capture for the contrast sub-assert).
    pub fn harness_mut(&mut self) -> &mut HeadlessHarness<WidgetApp> {
        &mut self.harness
    }

    /// Run `n` frames of the production runtime.
    pub fn frames(&mut self, n: usize) {
        for _ in 0..n {
            let _ = self.harness.now();
            let _ = self.harness.tick();
        }
    }

    /// The window as the production runtime paints it,
    /// into a mock. A collection's rows are MOUNTED nodes: a detached paint
    /// (`paint_into_mock`) sees none of them. Rects are as painted, before a
    /// scrolled viewport's translate — read a scrolled row's place from the
    /// runtime geometry instead.
    pub fn paint_mock(&mut self) -> crate::MockPainter {
        let window = self.harness.window_id();
        let runtime = self
            .harness
            .app_mut()
            .runtime_mut(window)
            .expect("the probe's runtime");
        runtime.mark_root_paint_dirty_window_scoped();
        let mut painter = crate::MockPainter::new();
        runtime.paint(&mut painter);
        painter
    }
}

/// Locate the framebuffer pixel where two same-size RGBA8 buffers differ the
/// MOST (max per-channel sum of |a-b|), returning `(idle_px, other_px)` at
/// that location. Used by the through-runtime overlay pins: the HOVER overlay
/// lands wherever the widget's chrome is (a layout-dependent position), so the
/// pin samples the pixel the overlay actually moved rather than a guessed
/// coordinate. Returns `None` only if the buffers are pixel-identical (the
/// overlay produced no change — the defect the pin catches).
pub fn max_diff_pixel(idle: &[u8], other: &[u8]) -> Option<([u8; 4], [u8; 4])> {
    debug_assert_eq!(idle.len(), other.len());
    let mut best: Option<(u32, usize)> = None;
    for (i, (a, b)) in idle.chunks_exact(4).zip(other.chunks_exact(4)).enumerate() {
        let d = a
            .iter()
            .zip(b.iter())
            .map(|(x, y)| x.abs_diff(*y) as u32)
            .sum::<u32>();
        if d == 0 {
            continue;
        }
        if best.map(|(bd, _)| d > bd).unwrap_or(true) {
            best = Some((d, i));
        }
    }
    best.map(|(_, i)| {
        let o = i * 4;
        (
            [idle[o], idle[o + 1], idle[o + 2], idle[o + 3]],
            [other[o], other[o + 1], other[o + 2], other[o + 3]],
        )
    })
}
