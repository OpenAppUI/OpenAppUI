//! **Headless user-binary smoke harness.**
//!
//! In-process test harness that drives a real [`App`] implementation
//! (typically `openapp_widget::WidgetApp` / `openapp::WidgetApp`)
//! through frames without spinning up a winit event loop. Paints into a
//! caller-owned [`skia_safe::Surface`] so callers can read pixels back
//! after each frame and assert semantic colors at known regions.
//!
//! # Why in-process
//!
//! Two shapes could drive a user binary in a test:
//!
//! - **Subprocess + IPC** atop the frame-dump harness
//!   (`OPENAPP_DUMP_FRAME` env-var; the `scripts/example_smoke.py` gate
//!   leg), hardened against focus-steal during smoke runs.
//! - **In-process** — construct the user-shipped binary's `WidgetApp`
//!   programmatically and drive it directly, no winit, no subprocess.
//!
//! This harness is the in-process shape, because:
//!
//! 1. **The infrastructure already exists.** The sibling
//!    [`crate::run_synthetic::run_synthetic`] module is the canonical
//!    in-process App-driver; end-to-end tests already construct a real
//!    `WidgetApp::new(body)` and run it through `run_synthetic`. The
//!    framework already supports in-process App driving.
//! 2. **The painter exists.**
//!    [`openapp_paint::test_support::build_test_painter`] constructs a
//!    real `SkiaPainter` over a caller-supplied Skia raster surface,
//!    bypassing softbuffer entirely. Pixel readback is the canonical
//!    Skia `Surface::read_pixels` path used by the golden harness
//!    (`openapp_paint::test_support::golden`). The ONLY thing missing
//!    is the glue between "real App" and "real Skia raster painter" —
//!    that glue is this module.
//! 3. **`run_synthetic`'s painter is a no-op stub.** `run_synthetic`
//!    proves the framework state machine + events are wired; this
//!    harness proves the framework actually produces user-visible
//!    PIXELS, which the `run_synthetic` synthetic painter cannot prove.
//! 4. **Subprocess overhead is real.** A subprocess smoke run pays
//!    ~1.5s per example; adding several observation-tests per example
//!    would compound. In-process is ~milliseconds per tick.
//! 5. **Multi-step interaction scripts are trivial in-process.**
//!    A subprocess would need per-frame PNG capture, between-frame
//!    TCP/named-pipe IPC for synthetic events, etc. In-process they are
//!    direct method calls.
//!
//! The subprocess shape stays in use for the production-binary smoke
//! pattern — those tests legitimately need to exercise the
//! winit-event-loop end-to-end. This harness adds per-pixel semantics,
//! which the in-process Skia raster path serves cleanly without
//! subprocess overhead.
//!
//! # Architecture
//!
//! ```text
//!  HeadlessHarness<A: App>
//!    ├── app: A                          ← the production WidgetApp (or any App impl)
//!    ├── size: Size                      ← logical pixel size, fed to App::draw
//!    ├── scale_factor: f32               ← typically 1.0; mirrors winit's scale_factor
//!    ├── painter_state: WindowPainterState ← PERSISTENT surface + caches, reused across ticks
//!    └── frame_index: u64                ← monotonically incrementing; per-tick counter
//! ```
//!
//! Per-tick lifecycle (mirrors the production
//! `OpenAppHandler::redraw` + `OpenAppHandler::window_event` flow):
//!
//! 1. [`HeadlessHarness::dispatch_event`] calls
//!    `app.on_event(WindowId::MAIN, &event)`. Caller drives any
//!    number of events between ticks.
//! 2. [`HeadlessHarness::tick`] does:
//!    a. Construct a `SkiaPainter` over the PERSISTENT
//!    `WindowPainterState` via
//!    `openapp_paint::SkiaPainter::begin_test_frame_into` (the
//!    softbuffer-free analogue of production `begin_frame_into`, which
//!    consumes the arm-once `needs_full_clear` lifecycle).
//!    b. Call `app.draw(WindowId::MAIN, &mut painter, size)` — the
//!    production-identical entry point.
//!    c. Call `painter.end_test_frame_into()` — reclaim the persistent
//!    state (surface + caches) back into the harness for the next tick.
//!    d. Call `app.about_to_wait()` — drives animation tickers.
//!    e. Increment frame_index.
//!
//! Pixel readback uses [`skia_safe::Surface::read_pixels`] with an
//! explicit `RGBA8888` destination so the captured bytes are
//! platform-independent (mirrors the existing golden harness pattern
//! at `openapp_paint::test_support::golden::surface_to_rgba`).
//!
//! # Surface + cache lifecycle (production-faithful)
//!
//! The harness owns a PERSISTENT [`openapp_paint::WindowPainterState`]
//! across ticks — the SAME per-window state object production's
//! `OpenAppHandler::redraw` retains. Each [`HeadlessHarness::tick`]:
//!
//! 1. `SkiaPainter::begin_test_frame_into(state, size, scale, clear)` —
//!    the softbuffer-free analogue of production `begin_frame_into`:
//!    `RasterSurface::ensure` (no-op same-size / realloc on resize),
//!    `take_needs_full_clear` (consume-once), the conditional
//!    whole-canvas clear under the `!partial_repaint || force_full_clear`
//!    gate, and the `reset_matrix` + hi-DPI `scale`.
//! 2. `App::draw` into the returned painter.
//! 3. `painter.end_test_frame_into()` — reclaim the state (surface with
//!    its now-consumed `needs_full_clear`, plus the paint/image/gradient
//!    caches) back into the harness for the next tick.
//!
//! This makes the harness a FAITHFUL proxy for production paint
//! behavior. The `RasterSurface`'s one-shot `needs_full_clear` arm is
//! set on the FIRST frame and on a viewport RESIZE ONLY — never re-armed
//! on a steady-state same-size tick. So under engaged partial repaint
//! (the default) a steady keystroke/idle frame does NOT whole-clear: the
//! persistent surface retains its previous-frame pixels and
//! `Runtime::paint` clears only under the damage clip (or idle-skips),
//! exactly as production does. Partial repaint therefore genuinely
//! ENGAGES in headless tests.
//!
//! ## Why not a fresh surface per tick
//!
//! A harness that owned a bare `skia_safe::Surface` and rebuilt
//! `SkiaPainter::for_test(surface)` every tick would not be faithful:
//! `for_test` wraps the surface via `RasterSurface::with_existing`, which
//! arms `needs_full_clear = true` UNCONDITIONALLY — so EVERY headless
//! frame would take the fresh-surface full-clear/backdrop path and behave
//! like a full repaint, and pixel witnesses that rely on partial repaint
//! engaging would be blind to real paint behavior. Owning a persistent
//! `WindowPainterState` and consuming the arm ONCE avoids that.
//!
//! The per-window `PaintCache` / `ImageCache` / `GradientCache` also
//! survive cross-tick (they live on the retained `WindowPainterState`),
//! matching production cache-retention.
//!
//! # Why pub at module path (not under __test-support sub-module)
//!
//! Per Q18 (__test-support exemption), the public API of any item gated
//! `#[cfg(any(test, feature = "__test-support"))]` may name foreign
//! types. This module sits at `crate::headless` (not
//! `crate::test_support::headless`) to mirror the sibling
//! [`mod@crate::run_synthetic`] layout, which is also at the crate root
//! under the __test-support gate. Both modules are conceptually peers:
//! `run_synthetic` is the "no painter; count frames" entry point;
//! `headless` is the "real painter; read pixels" entry point. V-23
//! callers use `headless`; V-22 / soak callers use `run_synthetic`.
//!
//! # Thread affinity
//!
//! Constructing [`HeadlessHarness::new(app, size)`] takes a
//! pre-constructed `App`. The `App`'s construction (e.g.
//! `openapp::WidgetApp::new(body)`) must run on the same thread that
//! later calls [`HeadlessHarness::tick`] — `WidgetApp::new` transitively calls
//! `SignalRuntime::assert_main_thread`, so the standard
//! `tests/common/on_main.rs` worker pattern applies. The harness
//! itself is `!Send` (it owns a `skia_safe::Surface`) and uses no
//! cross-thread synchronization.

#![allow(missing_docs)] // gated module; rustdoc on pub items below.

use std::collections::HashMap;
use std::num::NonZeroU64;

use openapp_geo::{Point, Rect, Size, WidgetId};

use crate::app::App;
use crate::app::FrameReport;
use crate::event::{Modifiers, MouseButton, UiEvent};
use crate::window::WindowId;

// ── hu-02 — failure dumps on panic ─────────────────────────────────────────
//
// When a test panics while a `HeadlessHarness` is alive, the harness's `Drop`
// (which already restores the clock) writes the frame + diagnostics to
// `<dump root>/headless-failures/<test-name>/` (`openapp_env::failure_dump_dir`), and a process-wide panic hook
// appends that directory to the panic message. The house rule is to LOOK at
// the frame; this makes the frame appear on disk with no hand-placed
// `dump_png`. `OPENAPP_HEADLESS_DUMPS=0` disables it.

thread_local! {
    static LIVE_FAILURE_DUMP_WRITERS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// The current test's name, used to name the failure-dump directory. Set
    /// by [`HeadlessHarness::with_scale_factor`] from
    /// `std::thread::current().name()` (when that is a real test thread, not a
    /// shared worker), or forwarded onto a worker thread by
    /// [`set_test_name`] (the `openapp_widgets_testkit::on_main` seam).
    static TEST_NAME: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
    /// The most recent alive-harness panic's message as the process panic hook
    /// captured it — the panic payload's string with the dump directory
    /// appended. Exposed via [`last_panic_message`] so a witness can observe
    /// that the hook surfaced the dump directory (a panic hook cannot mutate
    /// the in-flight `catch_unwind` payload, so the surfaced directory is read
    /// here rather than off the caught payload).
    static LAST_PANIC_MESSAGE: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
}

// An actual harness lifetime, independent of the forwarded worker test name.
// Retire before its app/surface fields drop, so later panics cannot promise
// a native failure frame which no harness is alive to write.
struct FailureDumpWriter {
    active: bool,
}
impl FailureDumpWriter {
    fn new() -> Self {
        LIVE_FAILURE_DUMP_WRITERS.with(|live| live.set(live.get() + 1));
        Self { active: true }
    }
    fn release(&mut self) {
        if self.active {
            self.active = false;
            LIVE_FAILURE_DUMP_WRITERS.with(|live| live.set(live.get() - 1));
        }
    }
}
impl Drop for FailureDumpWriter {
    fn drop(&mut self) {
        self.release();
    }
}

/// Installed exactly once per process (the first harness construction).
static PANIC_HOOK_INSTALLED: std::sync::OnceLock<()> = std::sync::OnceLock::new();

/// The current thread's active test name, if one is recorded — the name the
/// failure bundle is filed under (`openapp_env::failure_dump_dir(&name)`).
pub fn test_name() -> Option<String> {
    TEST_NAME.with(|c| c.borrow().clone())
}

/// **Forward the calling thread's test name onto this thread** so a
/// harness built on a shared worker thread (the
/// `openapp_widgets_testkit::on_main` singleton worker) still names its
/// failure-dump directory after the test, not the worker. `on_main` calls this
/// with `std::thread::current().name()` of the CALLING (test) thread inside the
/// job, before running the test body; pass `None` to clear.
pub fn set_test_name(name: Option<String>) {
    TEST_NAME.with(|c| *c.borrow_mut() = name);
}

/// **The most recent alive-harness panic's message**, as the process
/// panic hook captured it on THIS thread: the panic payload's string with
/// `\n[headless] dumps: <dir>` appended. `None` when no such panic has
/// occurred on this thread (or dumps are disabled). Lets a test observe that
/// the hook surfaced the dump directory on a panic.
pub fn last_panic_message() -> Option<String> {
    LAST_PANIC_MESSAGE.with(|c| c.borrow().clone())
}

/// Whether failure dumps are enabled (default ON; explicit false values disable).
fn dumps_enabled() -> bool {
    openapp_env::env_flag("OPENAPP_HEADLESS_DUMPS", openapp_env::Default::On)
}

/// **The panic-on-`None` belt behind every harness accessor over an
/// `Option`-returning introspection probe.**
///
/// The nine probes (`widget_bounds`, `mounted_popup_ids`, `ax_hits`,
/// `hit_chain`, `tab_order`, `focus_path`, `last_damage_rects`,
/// `bounds_snapshot`, `layout_node_count`) return an OUTER `Option`: `None`
/// means the `App` under test does not IMPLEMENT the probe (the trait default —
/// a bare non-widget `App`), `Some(inner)` means it does. A test that asserts
/// over a harness accessor expects to be reading a real answer; if the `App`
/// implements nothing, an empty/zero default would read VACUOUSLY (an
/// upper-bound damage assertion trivially satisfied, two determinism runs both
/// comparing empty bounds). This turns that silent vacuity into a legible
/// panic, and unwraps the inner value otherwise so every accessor returns
/// the plain inner type.
#[track_caller]
fn expect_probe<T>(probe: Option<T>, name: &str) -> T {
    probe.unwrap_or_else(|| {
        panic!(
            "HeadlessHarness::{name}: the App under test does not implement `{name}`; \
             a bare App cannot be asserted over — mount a WidgetApp (and a WidgetApp has it \
             only with `openapp-widget`'s `__test-support` feature, card w5-180)"
        )
    })
}

/// A name that is one of the framework's shared worker threads, never a test's
/// own thread — so a harness built ON such a thread does not adopt the worker's
/// name (the real test name arrives via [`set_test_name`] instead).
fn is_worker_thread_name(name: &str) -> bool {
    name == "openapp-widgets-test-main"
        || name.contains("worker")
        || name.starts_with("tokio-runtime")
}

/// The current test's failure-dump directory, when a test name is recorded.
fn failure_dir() -> Option<std::path::PathBuf> {
    test_name().map(|name| openapp_env::failure_dump_dir(&name))
}

/// The panic payload rendered as a string (the `&str` / `String` common cases,
/// else a placeholder).
fn panic_payload_str(info: &std::panic::PanicHookInfo<'_>) -> String {
    let payload = info.payload();
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "Box<dyn Any>".to_string()
    }
}

/// Install the process-wide panic hook (once). It CHAINS the previous hook
/// (never replaces it): when a harness is alive on the panicking thread and
/// dumps are enabled, it records the payload + dump directory into
/// [`LAST_PANIC_MESSAGE`] and appends `[headless] dumps: <dir>` to stderr after
/// the previous hook's message. All other panics pass straight through.
fn install_panic_hook_once() {
    PANIC_HOOK_INSTALLED.get_or_init(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if dumps_enabled() && LIVE_FAILURE_DUMP_WRITERS.with(|live| live.get() > 0) {
                if let Some(dir) = failure_dir() {
                    let augmented = format!(
                        "{}\n[headless] dumps: {}",
                        panic_payload_str(info),
                        dir.display()
                    );
                    LAST_PANIC_MESSAGE.with(|c| *c.borrow_mut() = Some(augmented));
                    prev(info);
                    eprintln!("[headless] dumps: {}", dir.display());
                    return;
                }
            }
            prev(info);
        }));
    });
}

/// Per-window provisioning record stored in
/// [`HeadlessHarness::windows`]. The harness does NOT own per-window
/// widget arenas (those live inside the App `A`'s per-window state —
/// e.g. `WidgetApp` keeps a `Runtime` per `WindowId`); this entry
/// records that the harness has provisioned the window so subsequent
/// [`HeadlessHarness::dispatch_event_to`] calls can validate the id
/// before routing into [`App::on_event`].
///
/// No widget-arena cross-contamination:
/// Because the App owns the arenas, isolation is structurally a
/// property of the App impl (e.g. `WidgetApp` keys its
/// `HashMap<WindowId, Runtime>`). The harness's job is to (a) refuse
/// to dispatch to an un-provisioned id and (b) emit a `widget::handle`
/// SpanEnter carrying the correct `window_id` field so DevTools
/// observers can distinguish per-window dispatches.
#[derive(Debug, Default, Clone)]
struct AppEntry {
    /// The window's close veto, from the `WindowConfig` the test applied
    /// ([`HeadlessHarness::apply_window_config`]); asked by
    /// [`HeadlessHarness::request_window_close`].
    close_policy: crate::ClosePolicy,
}

/// Default logical pixel size handed to [`App::draw`] when callers
/// don't override. Matches `examples/todo`'s production
/// `WindowConfig::default().size(Size { width: 800.0, height: 600.0 })`.
pub const DEFAULT_SIZE: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// **The frames [`HeadlessHarness::tick_until_idle`] gives a
/// reactive cascade to settle.** One framework budget, never a per-call
/// argument: a window that needs more is a producer to fix (or a
/// continuous-repaint widget, driven with [`HeadlessHarness::tick`]).
///
/// Measured, not guessed: over every call site in the workspace (1030 calls
/// at 60 sites) the most any cascade took was 3 frames (a command palette's
/// mount, the devtools shell); the budget is the smallest power of two that
/// covers it, with no headroom factor — headroom is widening by another name.
pub const IDLE_FRAME_BUDGET: u32 = 4;

/// In-process headless test harness — drives a real [`App`]
/// (typically `openapp::WidgetApp`) through frames without winit.
///
/// See the module-level rustdoc for why the harness runs in-process.
///
/// # Construction
///
/// ```ignore
/// # use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
/// // Construct the user-shipped WidgetApp on the main thread:
/// let app = openapp::WidgetApp::new(my_body);
/// let mut harness = HeadlessHarness::new(app, DEFAULT_SIZE);
/// harness.tick();
/// let pixel = harness.pixel_at(120, 80);
/// ```
///
/// # Lifecycle per tick
///
/// 1. `Self::dispatch_event` (any number of times) — invokes
///    [`App::on_event`] with `WindowId::MAIN`.
/// 2. `Self::tick` — calls [`App::draw`] with a real Skia painter
///    over the harness's owned [`skia_safe::Surface`], then
///    [`App::about_to_wait`].
/// 3. `Self::pixel_at` / `Self::framebuffer_rgba` / etc. — read
///    back pixel state.
///
/// The outcome of one [`HeadlessHarness::advance_live`] step: the wake the real
/// [`App::about_to_wait`] returned, and whether the SSOT platform gate
/// (`crate::app::should_request_redraw`) would have requested a paint this
/// frame. `painted == false` with an unchanged framebuffer is the frozen-live
/// observable a force-painting `tick`/`advance` can never surface.
// No `PartialEq` — `NextWake` intentionally doesn't derive it (Instant-carrying
// `At(_)` is matched via `matches!`, not `==`); tests assert on `.wake` with
// `matches!(_, NextWake::At(_))` and on the `.painted` bool directly.
#[derive(Clone, Copy, Debug)]
pub struct LiveFrame {
    /// The `NextWake` the real `about_to_wait` returned (e.g. `At(_)` while a
    /// window animates — the reason the frame is not painted today).
    pub wake: crate::app::NextWake,
    /// Whether the live platform gate would fan `request_redraw` to MAIN this
    /// frame (i.e. whether a paint actually happened this step).
    pub painted: bool,
}

/// One read-back framebuffer: RGBA8, `width * height * 4` bytes, physical
/// pixels. Taken with [`HeadlessHarness::snapshot`]; compared with
/// [`Frame::diff`]. A value, so a test keeps as many as it needs and the
/// harness keeps painting.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    width: u32,
    height: u32,
    scale_factor: f32,
    rgba: Vec<u8>,
}

impl Frame {
    /// Physical width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Physical height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// The RGBA8 bytes, row-major, top row first.
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    /// The frame's device scale factor (physical pixels per logical point).
    /// Used to map a physical pixel back to its logical position — e.g. by
    /// `assert_deterministic` when reporting where two runs diverged.
    pub fn scale_factor(&self) -> f32 {
        self.scale_factor
    }

    /// The pixel at physical `(x, y)`. Panics outside the frame.
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        assert!(
            x < self.width && y < self.height,
            "Frame::pixel: ({x}, {y}) outside the {}x{} frame",
            self.width,
            self.height
        );
        let i = ((y * self.width + x) * 4) as usize;
        [
            self.rgba[i],
            self.rgba[i + 1],
            self.rgba[i + 2],
            self.rgba[i + 3],
        ]
    }

    /// The pixel under logical `(x, y)` (scaled by the frame's scale factor).
    pub fn pixel_logical(&self, x: f32, y: f32) -> [u8; 4] {
        self.pixel(
            (x * self.scale_factor) as u32,
            (y * self.scale_factor) as u32,
        )
    }

    /// Every pixel that differs between `self` and `other`, as a count and a
    /// physical bounding box. Panics when the two frames differ in size: that
    /// is a resize, not a repaint, and comparing across it means nothing.
    pub fn diff(&self, other: &Frame) -> FrameDiff {
        assert!(
            (self.width, self.height) == (other.width, other.height),
            "Frame::diff: {}x{} vs {}x{} — frames must be the same size",
            self.width,
            self.height,
            other.width,
            other.height
        );
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0u32, 0u32);
        let mut changed = 0usize;
        let mut max_delta = 0u8;
        for (i, (a, b)) in self
            .rgba
            .chunks_exact(4)
            .zip(other.rgba.chunks_exact(4))
            .enumerate()
        {
            if a != b {
                changed += 1;
                let x = (i as u32) % self.width;
                let y = (i as u32) / self.width;
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
                for c in 0..4 {
                    max_delta = max_delta.max(a[c].abs_diff(b[c]));
                }
            }
        }
        FrameDiff {
            changed,
            bbox: (changed > 0).then(|| Rect {
                origin: Point::new(x0 as f32, y0 as f32),
                size: Size {
                    width: (x1 - x0 + 1) as f32,
                    height: (y1 - y0 + 1) as f32,
                },
            }),
            max_channel_delta: max_delta,
            scale_factor: self.scale_factor,
        }
    }

    /// Write the frame as a PNG (parent directories created; write errors
    /// are ignored, as for `dump_png`).
    pub fn write_png(&self, path: &std::path::Path) {
        write_rgba_png(path, self.width, self.height, &self.rgba);
    }

    /// **A COPY of this frame with `layers` outlined**, so a reader can
    /// see WHICH widget or damage rect a pixel belongs to.
    ///
    /// Draws 1-px outlines into a copy of the RGBA buffer, layered
    /// bounds → damage → focus (so an overlapping outline pixel takes the LAST
    /// layer's color): widget bounds grey `[128, 128, 128, 255]`, damage red
    /// `[255, 0, 0, 255]`, focus blue `[0, 96, 255, 255]`. Rects in
    /// [`Annotations`] are window-LOGICAL and are scaled by the frame's scale
    /// factor here; each outline is clipped to the frame. Pure byte ops — no
    /// Skia — so it is available wherever a [`Frame`] is.
    pub fn annotate(&self, layers: &Annotations) -> Frame {
        let mut out = self.clone();
        let s = self.scale_factor;
        for (_, rect) in &layers.bounds {
            out.stroke_rect(*rect, s, [128, 128, 128, 255]);
        }
        for rect in &layers.damage {
            out.stroke_rect(*rect, s, [255, 0, 0, 255]);
        }
        if let Some(rect) = layers.focus {
            out.stroke_rect(rect, s, [0, 96, 255, 255]);
        }
        out
    }

    /// Draw a 1-px outline of logical `rect` (scaled by `s` to physical
    /// pixels) in `color`, clipped to the frame. The physical pixel rectangle
    /// is `[x0, x1) × [y0, y1)` with each edge `(coord * s).round()`; the
    /// outline is its border ring — the top row `y0`, the bottom row `y1 - 1`,
    /// the left column `x0` and the right column `x1 - 1`. A degenerate
    /// (zero-area) rect draws nothing.
    fn stroke_rect(&mut self, rect: Rect, s: f32, color: [u8; 4]) {
        let x0 = (rect.origin.x * s).round() as i64;
        let y0 = (rect.origin.y * s).round() as i64;
        let x1 = ((rect.origin.x + rect.size.width) * s).round() as i64;
        let y1 = ((rect.origin.y + rect.size.height) * s).round() as i64;
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let w = self.width as i64;
        let h = self.height as i64;
        let put = |buf: &mut [u8], x: i64, y: i64| {
            if x < 0 || y < 0 || x >= w || y >= h {
                return;
            }
            let i = ((y * w + x) * 4) as usize;
            buf[i..i + 4].copy_from_slice(&color);
        };
        for x in x0..x1 {
            put(&mut self.rgba, x, y0);
            put(&mut self.rgba, x, y1 - 1);
        }
        for y in y0..y1 {
            put(&mut self.rgba, x0, y);
            put(&mut self.rgba, x1 - 1, y);
        }
    }
}

/// **The overlay layers for [`Frame::annotate`]** / an annotated frame
/// dump: which widget bounds, damage rects and focus rect to outline.
///
/// All rects are window-LOGICAL (scaled by the frame's scale factor when
/// drawn). Assembled for the MAIN window by
/// [`HeadlessHarness::annotations`](crate::headless::HeadlessHarness::annotations).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Annotations {
    /// Every laid-out widget's `(id, bounds)` — each outlined in grey.
    pub bounds: Vec<(WidgetId, Rect)>,
    /// The last frame's damage rects — each outlined in red.
    pub damage: Vec<Rect>,
    /// The focused widget's bounds, if any — outlined in blue.
    pub focus: Option<Rect>,
}

/// The result of [`Frame::diff`].
#[derive(Clone, Debug, PartialEq)]
pub struct FrameDiff {
    changed: usize,
    bbox: Option<Rect>,
    max_channel_delta: u8,
    scale_factor: f32,
}

impl FrameDiff {
    /// `true` when no pixel differs.
    pub fn is_empty(&self) -> bool {
        self.changed == 0
    }

    /// Number of differing pixels.
    pub fn changed_pixels(&self) -> usize {
        self.changed
    }

    /// Bounding box of the differing pixels in PHYSICAL pixels, `None` when
    /// nothing changed.
    pub fn bbox(&self) -> Option<Rect> {
        self.bbox
    }

    /// [`Self::bbox`] in window-logical units.
    pub fn bbox_logical(&self) -> Option<Rect> {
        let s = self.scale_factor;
        self.bbox.map(|r| Rect {
            origin: Point::new(r.origin.x / s, r.origin.y / s),
            size: Size {
                width: r.size.width / s,
                height: r.size.height / s,
            },
        })
    }

    /// Largest per-channel difference over all pixels (0 when nothing changed).
    pub fn max_channel_delta(&self) -> u8 {
        self.max_channel_delta
    }
}

/// Where a test's diagnostic frame dumps go.
///
/// `OPENAPP_DUMP_DIR/<tag>` when the variable is set, else
/// `<OS temp dir>/openapp-framedumps/<tag>`, so a dump lands in a writable
/// place on every host (a hard-coded absolute macOS scratchpad path would
/// silently write nowhere elsewhere, or, on Windows, into `C:\private\tmp`).
/// The directory is NOT created here; the writer creates it.
pub fn dump_dir(tag: &str) -> std::path::PathBuf {
    openapp_env::dump_dir(tag)
}

fn write_rgba_png(path: &std::path::Path, width: u32, height: u32, rgba: &[u8]) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let Ok(file) = std::fs::File::create(path) else {
        return;
    };
    let writer = std::io::BufWriter::new(file);
    let mut encoder = png::Encoder::new(writer, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let Ok(mut writer) = encoder.write_header() else {
        return;
    };
    let _ = writer.write_image_data(rgba);
}

/// **Fault-injection knobs for a [`HeadlessHarness`].**
///
/// Reached through [`HeadlessHarness::faults`]. Each method ARMS a deviation a
/// live window can suffer but the deterministic harness otherwise never
/// reproduces — so a test can drive the recovery path AND prove the harness's
/// own oracles ([`HeadlessHarness::assert_repaint_confined`],
/// [`HeadlessHarness::last_frame_was_full_clear`]) discriminate a broken frame
/// from a healthy one. The knobs are consumed by the next
/// [`HeadlessHarness::tick`] / [`HeadlessHarness::advance`] that reaches the
/// relevant seam; the `_next` knobs self-clear after one frame.
///
/// Methods return `&mut Self` so several knobs can be armed in one expression:
/// `h.faults().force_full_clear_next().slow_paint(d);`.
#[derive(Debug, Default)]
pub struct Faults {
    /// Number of upcoming ticks whose paint pass is skipped (dropped / coalesced
    /// live redraw). Aliased by [`HeadlessHarness::skip_paint_for`]; consumed
    /// one-per-tick by [`HeadlessHarness::tick`].
    drop_frames: u32,
    /// Force the next painted frame to take the whole-surface full-clear path.
    /// Consumed by [`HeadlessHarness::paint_one_frame`].
    force_full_clear_next: bool,
    /// Empty the next painted frame's damage set (the frame still paints
    /// whole-canvas, but records no damage). Consumed by
    /// [`HeadlessHarness::paint_one_frame`].
    swallow_damage_next: bool,
    /// Pending `delay_async` request: the harness arms the hold (through
    /// `App::set_headless_async_hold`) at its next clock step or tick.
    async_delay_pending: Option<std::time::Duration>,
    /// Synthetic time left on an armed async hold; released when it reaches
    /// zero on a clock step.
    async_hold_remaining: Option<std::time::Duration>,
    /// Synthetic time the harness advances the clock by INSIDE each painted
    /// frame (between draw and report), modelling a slow paint. `ZERO` = off.
    slow_paint: std::time::Duration,
    /// Scale to pin the app's paint/layout contexts to for exactly the next
    /// painted frame (the surface stays at the harness's real scale — a stale
    /// mismatch). Consumed by [`HeadlessHarness::paint_one_frame`].
    stale_scale_next: Option<f32>,
    /// Bookkeeping: the real scale to restore at the START of the frame AFTER a
    /// [`Self::stale_scale`] pin, so the pin lasts exactly one frame.
    stale_scale_restore: Option<f32>,
}

impl Faults {
    /// Skip the next `n` frames' paint passes (alias of
    /// [`HeadlessHarness::skip_paint_for`]) — a dropped / coalesced live
    /// redraw. Animation + interval logic still advances on the skipped tick,
    /// so on resume the widget's persisted `paint_dirty` bit self-heals.
    pub fn drop_frames(&mut self, n: u32) -> &mut Self {
        self.drop_frames = n;
        self
    }

    /// Force the next painted frame to take the whole-surface full-clear path
    /// (as a fresh / resized surface's first frame does), then revert to
    /// steady-state partial repaint. Observable via
    /// [`HeadlessHarness::last_frame_was_full_clear`].
    pub fn force_full_clear_next(&mut self) -> &mut Self {
        self.force_full_clear_next = true;
        self
    }

    /// Empty the next painted frame's damage set: the frame still paints (an
    /// empty set falls through to a whole-canvas paint), but reports NO damage,
    /// so [`HeadlessHarness::assert_repaint_confined`] is shown to bite on a
    /// pixel the frame changed. Models a compositor whose damage was dropped.
    pub fn swallow_damage_next(&mut self) -> &mut Self {
        self.swallow_damage_next = true;
        self
    }

    /// Advance the synthetic clock by `delay` INSIDE every painted frame
    /// (between draw and report), modelling a paint that took real wall time.
    /// The interval driver reads the jumped clock on the next advance and (J3
    /// re-anchor) fires at most once — the blink cadence recovers without a
    /// catch-up burst. Pass [`std::time::Duration::ZERO`] to disarm.
    pub fn slow_paint(&mut self, delay: std::time::Duration) -> &mut Self {
        self.slow_paint = delay;
        self
    }

    /// Pin the app's paint/layout-context scale to `scale` for exactly the next
    /// painted frame while the harness surface stays at its real scale (a stale
    /// scale-factor mismatch), then restore. Models a frame that rendered before
    /// a scale-change propagated to the render surface.
    pub fn stale_scale(&mut self, scale: f32) -> &mut Self {
        self.stale_scale_next = Some(scale);
        self
    }

    /// Hold every main-thread async completion (`main_thread_post`, the
    /// `spawn_local` drive ticks, worker results) for `delay` of SYNTHETIC
    /// time: nothing posted drains until the harness clock has advanced by
    /// `delay` through [`HeadlessHarness::advance`]. Arms at the
    /// next clock step or tick (the hold lives on the async proxy,
    /// reached through `App::set_headless_async_hold`).
    // AP#11-DEFERRED: consumed by the umbrella-tier witness crates/openapp/tests/misc_4/behav_headless_run_until.rs::delay_async_holds_posted_completions_for_synthetic_time_then_releases — the umbrella crate sits outside this audit's `openapp-*` reference scope, so the live caller is invisible to the scan.
    pub fn delay_async(&mut self, delay: std::time::Duration) -> &mut Self {
        self.async_delay_pending = Some(delay);
        self
    }
}

pub struct HeadlessHarness<A: App> {
    /// The user's App (e.g. `openapp::WidgetApp`). Owns the framework
    /// state (every per-window `Runtime`, every Signal scope, every
    /// arena). Constructed by the caller and passed to
    /// [`Self::new`].
    app: A,
    /// The window this harness stands for: [`WindowId::MAIN`] by default,
    /// another id through [`Self::with_window_id`]. Every
    /// single-window call (tick, draw, dispatch, the probes) addresses it.
    primary: WindowId,
    /// Logical pixel size handed to [`App::draw`] every tick.
    size: Size,
    /// Hi-DPI scale factor. Defaults to 1.0 (mirrors `softbuffer`'s
    /// default pixel density on test boxes); set by
    /// [`HeadlessHarness::with_scale_factor`].
    scale_factor: f32,
    /// **Surface-lifecycle fidelity** — persistent per-window
    /// painter state, owned across ticks. Holds the retained
    /// `RasterSurface` (whose one-shot `needs_full_clear` arm is set on
    /// the FIRST frame + on RESIZE only — never re-armed on a
    /// steady-state same-size tick) AND the paint/image/gradient caches.
    /// This mirrors production's `WindowPainterState` lifecycle: each
    /// [`Self::tick`] runs `SkiaPainter::begin_test_frame_into(state,
    /// ...)` → `App::draw` → `SkiaPainter::end_test_frame_into` back into
    /// this field.
    ///
    /// Rebuilding `SkiaPainter::for_test(surface)` each tick would arm
    /// `needs_full_clear` UNCONDITIONALLY (via
    /// `RasterSurface::with_existing`) — so EVERY headless frame would
    /// behave like a fresh-surface full repaint and partial repaint would
    /// never engage. The persistent state keeps the harness a faithful
    /// proxy for production paint behavior.
    ///
    /// Always `Some` between ticks; the `Option` is a transient
    /// take-and-return handle so the frame's painter can own the state
    /// (the field is restored by the end of every `tick`).
    painter_state: Option<openapp_paint::WindowPainterState>,
    failure_dump_writer: FailureDumpWriter,
    /// Width / height in physical pixels (logical × scale_factor).
    /// Used by the [`skia_safe::Surface::read_pixels`] readback path.
    physical_size: (u32, u32),
    /// Monotonically incrementing frame counter, +=1 per
    /// [`Self::tick`] call. Exposed via [`Self::frame_index`] so
    /// per-observation diagnostics can name the failing tick.
    frame_index: u64,
    /// Per-window provisioning map. Seeded with
    /// the primary window ([`WindowId::MAIN`] by default) in [`Self::with_scale_factor`]; extended by
    /// [`Self::open_secondary_window`]; consulted by
    /// [`Self::dispatch_event_to`] to validate the target id before
    /// forwarding to [`App::on_event`].
    ///
    /// A `HashMap<WindowId, AppEntry>` rather than `Vec<(WindowId, AppEntry)>`
    /// despite the small expected size (≤ ~10 secondary windows in
    /// realistic tests) because the lookup-by-id shape matches the
    /// production `RuntimeWindows` map at `crate::window::RuntimeWindows`.
    /// Storing a unit-marker `AppEntry` leaves room for per-window
    /// harness state without changing the public API.
    windows: HashMap<WindowId, AppEntry>,
    /// Next-window-id allocator. Starts at 2 (the value
    /// after [`WindowId::MAIN`] = 1). Each [`Self::open_secondary_window`]
    /// call returns `WindowId(NonZeroU64::new(next_window_id).unwrap())`
    /// then increments. Ids are never reused within a harness lifetime,
    /// mirroring the production `RuntimeWindows::next_id` counter at
    /// `crate::window`.
    next_window_id: u64,
    /// The harness's synthetic frame clock and pinned wall anchor, through the
    /// thread's ONE clock owner ([`crate::clock_scope`]):
    /// anchored at wall time (never behind a clock another harness installed),
    /// moved forward only by [`Self::advance`] / [`Self::advance_live`], and
    /// installed as the thread's clock at the top of EVERY door (sticky — it
    /// stays installed until another harness acts, so code a test runs between
    /// two harness calls sees the clock of the harness that acted last; the
    /// pre-harness value returns when the last harness on the thread drops).
    /// Every time-driven framework path reads it through `clock::now()` —
    /// `about_to_wait`'s animation delta, interval anchoring and firing,
    /// overlay tweens, scrollbar autohide, double-click windows — so a bare
    /// [`Self::tick`] advances no time at all and `advance(delta)` advances
    /// exactly `delta`.
    clock: crate::clock_scope::ClockOwner,
    /// The armed fault-injection knobs, reached through
    /// [`Self::faults`]. The `drop_frames` knob (aliased by the standalone
    /// [`Self::skip_paint_for`]) is the INVARIANT C affordance: when `> 0`,
    /// [`Self::tick`] (and therefore [`Self::advance`], which ticks at its
    /// tail) SKIPS the paint pass — the surface stays byte-identical,
    /// simulating a DROPPED / COALESCED live redraw, while animation + interval
    /// + `about_to_wait` logic STILL advances so on resume the caret SELF-HEALS.
    /// The other knobs (`force_full_clear_next`, `swallow_damage_next`,
    /// `slow_paint`, `stale_scale`) are consumed by [`Self::paint_one_frame`].
    faults: Faults,
    /// Every damage rect (window-logical) of every painted frame since
    /// construction, in paint order; a full-clear frame or a frame that
    /// reported no rects contributes the whole window. `assert_repaint_confined`
    /// unions the tail written during its gesture.
    damage_log: Vec<Rect>,
    /// Read-back of the surface as RGBA8, valid until the next paint or resize.
    /// `pixel_at` used to read the WHOLE surface back from Skia per call; tests
    /// scanning rows/regions pixel by pixel paid that per pixel (2026-09-04).
    fb_cache: Option<Vec<u8>>,
    /// The [`FrameReport`] of the most recently ticked frame, exposed
    /// through [`Self::last_frame`]. Assembled at every [`Self::tick`] tail
    /// from the runtime's frame probe (events + signal/layout/damage/AX facts,
    /// drained via [`App::take_frame_report`]) plus the harness-owned paint-op
    /// count, wake decision, full-clear flag and frame index. `None` before
    /// the first tick (and when the wrapped `App` installs no probe).
    last_frame: Option<FrameReport>,
    /// The drawing-op count of the most recent
    /// [`Self::paint_one_frame`], counted by the
    /// [`openapp_paint::test_support::CountingPainter`] tee wrapped around the
    /// frame painter. Read into the assembled [`FrameReport::paint_ops`].
    last_paint_ops: usize,
    native_fill_probes: Vec<openapp_paint::test_support::NativeFillProbe>,
    scene_probe: Option<openapp_paint::test_support::scene::SceneProbe>,
    /// Set once [`HeadlessEnv::set_accessibility_prefs`] /
    /// [`HeadlessEnv::set_reduce_motion`] has installed a process-global
    /// accessibility backend, so a clean [`Drop`] restores the default
    /// (all-off) snapshot via [`App::reset_headless_env`] and the flip does
    /// not bleed into the next test on the shared worker thread. Left `false`
    /// (no restore) when the env's accessibility knobs were never touched.
    env_accessibility_dirty: bool,
    /// The production translator state (its stateful [`ClickCounter`])
    /// scoped to the primary window ([`WindowId::MAIN`] by default), driven by [`Self::raw_mouse`] /
    /// [`Self::raw_key`] / [`Self::raw_scroll`]. Feeding raw input through it
    /// synthesizes multi-click counts on this harness's clock and runs the real
    /// text-suppression gate, instead of the hand-stamped `UiEvent`s the
    /// higher-level helpers (`double_click_at`, `type_str`) build.
    translator: crate::event_translate::TranslateState,
    /// The primary window's custom chrome ([`Self::with_window_chrome`]),
    /// resolved for this host; `None` routes every press to the app.
    chrome: Option<crate::chrome::ChromeFrame>,
    /// Every chrome action a press triggered, in order ([`Self::chrome_actions`]).
    chrome_log: Vec<&'static str>,
    /// The chrome took the current primary press, so it takes its release.
    chrome_held: bool,
}

impl<A: App> HeadlessHarness<A> {
    /// Construct a harness over `app` painting at `size` logical
    /// pixels. Allocates a fresh Skia raster surface sized to `size`
    /// (scale factor 1.0).
    ///
    /// **Pre-condition.** `app` must have been constructed on the
    /// current thread (the `SignalRuntime::assert_main_thread`
    /// contract — every `WidgetApp::new` invocation that constructs a
    /// `Runtime` calls this transitively). Tests using the harness
    /// route through the singleton-worker pattern at
    /// `tests/common/on_main.rs` so both the `WidgetApp::new` AND the
    /// harness `new` / `tick` calls run on the same worker thread.
    pub fn new(app: A, size: Size) -> Self {
        Self::with_scale_factor(app, size, 1.0)
    }

    /// Construct a harness with an explicit hi-DPI scale factor.
    /// Logical `size` is converted to physical pixels via
    /// `physical = (size.width * scale_factor).round() as u32`.
    // AP#11-DEFERRED: hi-DPI / scale-factor V-23 observations follow-on; harness ships the API as the V-23 surface contract per P3.3.1.
    pub fn with_scale_factor(app: A, size: Size, scale_factor: f32) -> Self {
        Self::construct(app, size, scale_factor)
    }

    fn construct(mut app: A, size: Size, scale_factor: f32) -> Self {
        // w6-06a — this harness's clock, installed before any app code runs
        // (anchored at wall time, never behind a clock another harness left;
        // the pinned wall anchor of w5-68 rides along).
        let clock = crate::clock_scope::ClockOwner::new();
        // w6-06a — ONE identity door: the app declares the window it stands
        // for (`WidgetApp::new_as`); the harness addresses it everywhere.
        let window = app.primary_window();
        // **hu-02 — failure dumps on panic.** Install the process-wide panic
        // hook (once) and record this test's name so a panic while this harness
        // is alive dumps the frame + diagnostics to
        // `<dump root>/headless-failures/<test-name>/` (`openapp_env::failure_dump_dir`). The name comes from the
        // current thread when it is a real test thread; a harness built on a
        // shared worker thread instead relies on `set_test_name` having been
        // forwarded by `openapp_widgets_testkit::on_main` (so we never clobber
        // a forwarded name with a worker thread's name here).
        install_panic_hook_once();
        if test_name().is_none() {
            if let Some(name) = std::thread::current().name() {
                if !is_worker_thread_name(name) {
                    set_test_name(Some(name.to_string()));
                }
            }
        }
        // **Round-to-pixel snapping support.** Inform the app of the
        // headless device scale so its per-window paint/layout contexts
        // carry the SAME scale this harness magnifies the canvas by (the
        // headless analog of the production live-window scale pull
        // installed in `App::window_created`). Without this the canvas is
        // scaled but `PaintCtx.scale_factor` stays `1.0`, and any
        // scale-dependent paint-time transform (snapping) would compute
        // against the wrong grid. Default-noop for non-`WidgetApp` apps.
        app.set_headless_scale_factor(window, scale_factor)
            .machinery();
        // **G75 — production-parity AX demand.** Model the VoiceOver-OFF
        // production steady state by default: install a demand-reporting
        // adapter reporting `Inactive` so a keystroke frame builds no
        // document-scale `TreeUpdate` (the honest perf baseline). Without this
        // the MAIN runtime carries no adapter handle and reads the missing
        // handle as the always-consuming `Incremental` phase — the 2.3×
        // headless perf inflation G75 records. An AX witness that needs the
        // publishing pipeline opts in via [`Self::with_ax_demand`]. Default-
        // noop for non-`WidgetApp` apps.
        app.set_headless_ax_demand(window, crate::app::HeadlessAxDemand::Inactive)
            .machinery();
        // **hu-01 — frame transparency.** Install the per-window frame probe so
        // every tick's [`Self::last_frame`] carries what the frame did (the
        // events it dispatched + this frame's signal-flush / layout / damage /
        // AX-build facts). Default-noop for non-`WidgetApp` apps.
        app.set_headless_frame_probe(window, true).machinery();
        let width_px = (size.width * scale_factor).round().max(1.0) as u32;
        let height_px = (size.height * scale_factor).round().max(1.0) as u32;
        // **Card B** — construct a PERSISTENT painter state (not a bare
        // surface). Its `RasterSurface` is eagerly allocated here with
        // `needs_full_clear` armed for the FIRST frame; subsequent
        // same-size ticks do NOT re-arm (arm-once production lifecycle).
        let painter_state =
            openapp_paint::WindowPainterState::for_test_raster((width_px, height_px));
        // P4.INFRA1 — seed the per-window map with the primary window so
        // the pre-existing `dispatch_event(ev)` path (which now
        // delegates to `dispatch_event_to(primary, ev)`)
        // validates against a populated map. Starting `next_window_id`
        // at 2 matches the production `RuntimeWindows::next_id`
        // convention (ARCH §11.2:2479).
        let mut windows = HashMap::with_capacity(1);
        windows.insert(window, AppEntry::default());
        // Anchor the synthetic clock at wall time, but never behind an override
        // a previous harness on this thread advanced past (monotonic for any
        // `Instant` the framework already stored).
        Self {
            app,
            primary: window,
            size,
            scale_factor,
            painter_state: Some(painter_state),
            physical_size: (width_px, height_px),
            frame_index: 0,
            windows,
            // Secondary ids start after the primary (2 for the MAIN default).
            next_window_id: window.raw().get().max(1) + 1,
            clock,
            damage_log: Vec::new(),
            faults: Faults::default(),
            fb_cache: None,
            last_frame: None,
            last_paint_ops: 0,
            native_fill_probes: Vec::new(),
            scene_probe: None,
            env_accessibility_dirty: false,
            translator: crate::event_translate::TranslateState::new(window),
            chrome: None,
            chrome_log: Vec::new(),
            chrome_held: false,
            failure_dump_writer: FailureDumpWriter::new(),
        }
    }

    /// Audit Rank 11 — resize the harness to a new LOGICAL size,
    /// updating [`Self::physical_size`] so a subsequent
    /// [`UiEvent::Resize`] dispatch reads live (not stale) geometry.
    ///
    /// Without it, a test that dispatched `UiEvent::Resize` would see the
    /// App react to the new logical extent while the harness kept
    /// painting into the original-size surface and reading back the
    /// original `physical_size` — every readback after a resize would
    /// sample stale geometry. Physical px =
    /// `new × scale_factor` (rounded, floored at 1); the surface itself
    /// re-allocates lazily on the NEXT tick (see the body
    /// comment), which also re-arms the one-shot full clear.
    ///
    /// The `scale_factor` is preserved unchanged — only the logical
    /// extent moves. The next [`Self::tick`] re-establishes the
    /// hi-DPI matrix on the new surface via its `reset_matrix` + `scale`
    /// frame-entry block, so the re-allocated surface is matrix-correct
    /// without any compensating step here.
    pub fn resize(&mut self, new: Size) {
        self.enter_clock();
        let width_px = (new.width * self.scale_factor).round().max(1.0) as u32;
        let height_px = (new.height * self.scale_factor).round().max(1.0) as u32;
        // **Card B** — do NOT eagerly re-allocate here. The persistent
        // `WindowPainterState` re-allocates (and re-arms its one-shot
        // `needs_full_clear`) inside the NEXT `tick`'s
        // `begin_test_frame_into` → `RasterSurface::ensure(new_px)` on
        // the physical-size mismatch — exactly the production resize
        // lifecycle (`ensure` re-arms on realloc). Updating
        // `physical_size` + `size` here makes the subsequent
        // `App::draw` + pixel readback see the new geometry; the
        // full-clear the resize needs (a fresh `surfaces::raster` is
        // zero-init transparent-black) is guaranteed by that re-arm.
        self.physical_size = (width_px, height_px);
        self.fb_cache = None;
        self.size = new;
    }

    /// Borrow the wrapped App. Used by V-23 tests to read App-internal
    /// state (e.g. `state.todos.peek()`) between ticks for
    /// cross-validation against pixel assertions.
    pub fn app(&self) -> &A {
        self.enter_clock();
        &self.app
    }

    /// Mutably borrow the wrapped App. Used when V-23 tests need to
    /// write to App-owned signals directly (e.g. flipping a
    /// `Signal<bool>` that the app body subscribes to).
    // AP#11-DEFERRED: V-23 signal-write observation follow-on (P3.3.1 obs 1-6 used App-owned setters via app(), not raw &mut access).
    pub fn app_mut(&mut self) -> &mut A {
        self.enter_clock();
        &mut self.app
    }

    /// INVARIANT C — skip the paint pass for the next `n` `tick`s (and the
    /// `tick` inside `advance`), simulating dropped / coalesced live redraws.
    /// The surface stays byte-identical across those frames while interval +
    /// animation + `about_to_wait` logic keeps advancing; on resume the
    /// persisted per-widget `paint_dirty` bit forces a real repaint and the
    /// caret self-heals. Tests the recovery property, not OS non-determinism.
    pub fn skip_paint_for(&mut self, n: u32) {
        self.enter_clock();
        self.faults.drop_frames = n;
    }

    /// Opt into data-only solid-fill observation at the existing frame painter
    /// tee. Read the probe after a tick; no active drawing backend is exposed.
    pub fn observe_native_fills(&mut self, probe: openapp_paint::test_support::NativeFillProbe) {
        self.enter_clock();
        self.native_fill_probes.push(probe);
    }

    /// Observe facade operations and a text attribution raster at the existing
    /// test-only draw seam. App drawing and its work counter remain unchanged.
    pub fn observe_scene(&mut self, probe: openapp_paint::test_support::scene::SceneProbe) {
        self.enter_clock();
        self.scene_probe = Some(probe);
    }

    /// **Arm fault-injection knobs on this harness.**
    ///
    /// Returns the mutable [`Faults`] so a test can arm one or more deviations
    /// a live window can suffer — a dropped frame, a forced full clear,
    /// swallowed damage, a slow paint, a stale scale — and then drive the
    /// recovery / oracle-discrimination path:
    ///
    /// ```ignore
    /// h.faults().swallow_damage_next();
    /// // assert_repaint_confined now PANICS — the oracle is shown to bite:
    /// h.assert_repaint_confined(|h| h.type_str("x"));
    /// ```
    ///
    /// The knobs are consumed by the next [`Self::tick`] / [`Self::advance`]
    /// that reaches their seam; the `_next` knobs self-clear after one frame.
    pub fn faults(&mut self) -> &mut Faults {
        self.enter_clock();
        &mut self.faults
    }

    /// **The focused caret's current blink `visible` state** in the
    /// MAIN window, or `None` when no caret-bearing widget is focused (or the
    /// wrapped `App` exposes no caret). Reads the genuine per-caret `visible`
    /// Signal through [`App::focused_caret_visible`], so a `slow_paint` witness
    /// can count blink toggles across a run and prove a stalled paint never
    /// makes the blink interval BURST.
    pub fn focused_caret_visible(&self) -> Option<bool> {
        self.enter_clock();
        self.app.focused_caret_visible(self.primary)
    }

    /// Current frame index. Starts at 0; incremented by each
    /// [`Self::tick`] call. Use for diagnostic messages naming the
    /// failing observation.
    // AP#11-DEFERRED: V-23 frame-diagnostic message follow-on (P3.3.1 observations use plain panic messages, not frame-indexed ones).
    pub fn frame_index(&self) -> u64 {
        self.enter_clock();
        self.frame_index
    }

    /// **Partial-repaint engagement discriminator.** Did the
    /// MOST RECENT [`Self::tick`] take the fresh/realloc whole-surface
    /// full-clear path (i.e. consume the persistent surface's one-shot
    /// `needs_full_clear` arm)?
    ///
    /// - `true` on the FIRST tick after construction and on the first
    ///   tick after a [`Self::resize`] — those legitimately full-clear a
    ///   just-(re)allocated zero-init surface.
    /// - `false` on a steady-state same-size tick under engaged partial
    ///   repaint — the persistent surface retains its previous-frame
    ///   pixels and only the damage region is (re)cleared/painted.
    ///
    /// This is the observable that distinguishes a REAL partial-repaint
    /// steady frame from a full repaint (a harness that re-armed
    /// `needs_full_clear` every tick would report `true` uniformly);
    /// the engagement witness asserts it is `false` on steady ticks.
    ///
    /// Returns `false` if a paint pass was skipped
    /// ([`Self::skip_paint_for`]) on the most recent tick (no
    /// `begin_test_frame_into` ran, so the flag is not refreshed — it
    /// keeps its prior value; callers gating on engagement should not
    /// interleave skip frames with the assertion).
    // AP#11-DEFERRED: harness diagnostic consumed by crates/openapp/tests/misc_5/v23_statusbar_demo_user_binary.rs + examples/text-playground/tests (globs outside the audit ref-scan).
    pub fn last_frame_was_full_clear(&self) -> bool {
        self.enter_clock();
        self.painter_state
            .as_ref()
            .map(|s| s.took_full_clear_last_frame_for_test())
            .unwrap_or(false)
    }

    /// Whether the process-global partial-repaint gate is
    /// ENGAGED (`OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` != "0"; default on).
    /// Delegates to [`openapp_paint::partial_repaint_engaged`]. The
    /// arm-once surface lifecycle only differs from a full repaint on the engaged
    /// path, so engagement witnesses guard on this precondition (the
    /// umbrella crate does not re-export the gate, so tests reach it here).
    pub fn partial_repaint_engaged(&self) -> bool {
        self.enter_clock();
        openapp_paint::partial_repaint_engaged()
    }

    /// Logical-pixel size the harness paints at.
    pub fn size(&self) -> Size {
        self.enter_clock();
        self.size
    }

    /// Physical-pixel size of the underlying Skia surface. Equals
    /// `(size.width * scale_factor, size.height * scale_factor)`.
    pub fn physical_size(&self) -> (u32, u32) {
        self.enter_clock();
        self.physical_size
    }

    /// Dispatch a single [`UiEvent`] to the App. Mirrors the
    /// production `OpenAppHandler::window_event` path's per-event
    /// dispatch into [`App::on_event`] with the primary window ([`WindowId::MAIN`] by default).
    ///
    /// Returns the [`crate::event::EventResult`] the App returned so
    /// callers can assert on Handled / Ignored if the test needs it.
    /// Most V-23 tests dispatch a click + ignore the return.
    ///
    /// **P4.INFRA1 backward-compat shim.** Per binding contract #2 the
    /// pre-P4.INFRA1 signature stays available — call sites using
    /// `dispatch_event(ev)` work unchanged. Internally this method now
    /// delegates to [`Self::dispatch_event_to`] with the primary window
    /// (a refactor, not a semantic change — the trace shape +
    /// EventResult value are identical to the pre-refactor body).
    pub fn dispatch_event(&mut self, event: &UiEvent) -> crate::event::EventResult {
        self.enter_clock();
        self.dispatch_event_to(self.primary, event)
    }

    /// Dispatch a [`UiEvent`] to a SPECIFIC window.
    ///
    /// Provisions: `window_id` must already be either the primary window ([`WindowId::MAIN`] by default)
    /// (seeded at construction time) or a value previously returned by
    /// [`Self::open_secondary_window`]. Dispatching to an
    /// un-provisioned window id panics with a descriptive message —
    /// the panic surfaces the test-author error "you forgot to call
    /// open_secondary_window before dispatch_event_to" cleanly at the
    /// failing test boundary.
    ///
    /// **Trace shape (load-bearing).** Emits a
    /// `widget::handle` SpanEnter with the `window_id` field set to
    /// the supplied `window_id.raw().get()` BEFORE invoking
    /// [`App::on_event`], and emits the matching SpanExit AFTER. The
    /// `widget::handle` SpanEnter is the canonical observability seam
    /// for per-window dispatches; DevTools observers consume it via
    /// [`openapp_trace::Subscriber::on_trace`] (see the consumer in
    /// `crates/openapp-devtools/src/inner/subscriber.rs`).
    ///
    /// The `event::dispatch` parent span (in
    /// `crates/openapp-widget/src/dispatch.rs`) wraps the widget
    /// arena dispatch but carries `target_widget` / `event_kind`, not
    /// `window_id`, so the harness emits the `widget::handle` SpanEnter
    /// at its own boundary: the platform layer is where `WindowId` is
    /// already in scope, and the widget layer is presentation-agnostic
    /// by the layered design.
    ///
    /// # Panics
    ///
    /// Panics if `window_id` was not provisioned via
    /// [`Self::open_secondary_window`] or the constructor's seeded
    /// the primary window ([`WindowId::MAIN`] by default).
    pub fn dispatch_event_to(
        &mut self,
        window_id: WindowId,
        event: &UiEvent,
    ) -> crate::event::EventResult {
        self.enter_clock();
        // Validate provisioning. Panic-on-unprovisioned is the
        // cleanest test ergonomic: a silent no-op would let buggy
        // test code "succeed" while never reaching the App's
        // on_event; an Err return would force every test to .unwrap().
        assert!(
            self.windows.contains_key(&window_id),
            "HeadlessHarness::dispatch_event_to: window_id {window_id:?} is not provisioned; \
             call `open_secondary_window` first (self.primary is seeded automatically)"
        );

        // P4.INFRA1 binding contract #4 — emit a `widget::handle`
        // SpanEnter carrying the load-bearing `window_id` field so
        // DevTools observers (the P4.26m Sub-F RED test's
        // DevToolsSubscriber consumer) can distinguish per-window
        // dispatches in the trace ring.
        //
        // Feature-gated `instrumentation`: `span_enter!` /
        // `span_exit!` are no-ops when `openapp-trace`'s
        // `instrumentation` feature is off. The harness only compiles
        // under the `__test-support` feature on `openapp-platform`,
        // which already activates `openapp-trace/instrumentation` (see
        // `Cargo.toml:208`), so the span emission is always live in
        // the harness path.
        // w5-78 — the harness's per-window door, the headless twin of the
        // winit driver's: this dispatch span and everything the app does for
        // the event carry `window_id` as their origin.
        let _origin = crate::app::enter_window_trace_scope(window_id);
        if window_id == self.primary && self.chrome_press(event) {
            return crate::event::EventResult::Handled;
        }
        let span = openapp_trace::span_enter!(
            "widget::handle",
            "window_id" => window_id.raw().get(),
        );
        let result = self.app.on_event(window_id, event);
        openapp_trace::span_exit!(span);
        result
    }

    /// Give the primary window `chrome`, as if it had opened with
    /// `WindowConfig::default().chrome(chrome)` (resizable): a press is then
    /// resolved by the same chrome hit map the live window loop uses. Minimize
    /// and zoom go through the window-op queue the live loop drains (read it
    /// back with `take_pending_window_ops_for_test_support`); every action,
    /// including the native-only move / resize / close, is logged in
    /// [`Self::chrome_actions`]. The framework-drawn controls paint over each
    /// frame on hosts without native ones.
    pub fn with_window_chrome(mut self, chrome: crate::window::WindowChrome) -> Self {
        self.enter_clock();
        self.chrome = crate::chrome::ChromeFrame::new(
            &chrome,
            true,
            crate::chrome::ControlsConvention::host(),
        );
        self
    }

    /// The chrome actions primary presses triggered, oldest first: `"move"`,
    /// `"close"`, `"minimize"`, `"zoom"`, or `"resize-<edge>"` (for example
    /// `"resize-north-west"`). Empty without [`Self::with_window_chrome`].
    pub fn chrome_actions(&self) -> &[&'static str] {
        self.enter_clock();
        &self.chrome_log
    }

    /// The harness twin of the live loop's chrome routing: `true` when the
    /// primary window's chrome took `event` (its press or that press's release).
    fn chrome_press(&mut self, event: &UiEvent) -> bool {
        if let UiEvent::MouseUp {
            button: crate::event::MouseButton::Left,
            ..
        } = event
        {
            return std::mem::take(&mut self.chrome_held);
        }
        if !matches!(event, UiEvent::MouseDown { .. }) {
            return false;
        }
        self.chrome_held = false;
        let Some(action) = self
            .chrome
            .as_ref()
            .and_then(|chrome| chrome.press(self.size, event))
        else {
            return false;
        };
        self.chrome_held = true;
        self.chrome_log.push(action.label());
        let _ = crate::chrome::queue_window_op(self.primary, action);
        true
    }

    /// Provision a fresh secondary window in the harness.
    ///
    /// Allocates the next monotonically-increasing [`WindowId`] (starts
    /// at 2 per the [`WindowId::MAIN`] = 1 convention; never reused
    /// within a harness lifetime), inserts it into the per-window map,
    /// and returns it. Subsequent [`Self::dispatch_event_to`] calls
    /// with the returned id route into [`App::on_event`] with that id.
    ///
    /// **Note on App-side state.** The harness does not allocate
    /// per-window state inside the App `A` — that is the App impl's
    /// responsibility (e.g. `WidgetApp::window_created` allocates a
    /// per-window `Runtime`). Tests that need full multi-window
    /// behavior typically also call `harness.app_mut().window_created(...)`
    /// after `open_secondary_window`; tests that only need to assert
    /// the trace-record shape can skip
    /// that step because the trace emission happens at the harness
    /// boundary and the SpanEnter `window_id` field is fully under
    /// harness control.
    ///
    /// The shape is `() -> WindowId`, not `(WindowConfig) -> WindowId`:
    /// pixel-smoke tests do not paint secondary windows (the
    /// harness's owned `skia_safe::Surface` is bound to a single
    /// window at construction time), so the [`crate::window::WindowConfig`]
    /// affordances (title, chrome, position) are inapplicable.
    pub fn open_secondary_window(&mut self) -> WindowId {
        self.enter_clock();
        let raw = NonZeroU64::new(self.next_window_id).expect(
            "HeadlessHarness::open_secondary_window: next_window_id must be non-zero \
             (seeded at 2 in constructor, monotonically incremented; would only hit \
             this branch on u64 wrap-around after ~2^63 calls)",
        );
        let id = WindowId::from_raw(raw);
        self.next_window_id = self
            .next_window_id
            .checked_add(1)
            .expect("HeadlessHarness::open_secondary_window: next_window_id overflowed u64");
        self.windows.insert(id, AppEntry::default());
        id
    }

    /// Provision an EXISTING app window by its id — the identity twin of
    /// [`Self::open_secondary_window`] for a window the app already knows
    /// under a fixed id (`WidgetApp::new` builds `MAIN`; a production
    /// dispatcher allocates the DevTools window's id). Subsequent
    /// [`Self::dispatch_event_to`] calls with `window` route through the
    /// harness's per-window door exactly like the primary's. Idempotent.
    pub fn provision_window(&mut self, window: WindowId) {
        self.enter_clock();
        self.windows.entry(window).or_default();
    }

    /// Run one frame: construct a [`openapp_paint::SkiaPainter`] over the
    /// harness's PERSISTENT [`openapp_paint::WindowPainterState`] via
    /// [`openapp_paint::SkiaPainter::begin_test_frame_into`], call
    /// [`App::draw`] with the primary window, reclaim the state via
    /// [`openapp_paint::SkiaPainter::end_test_frame_into`], then
    /// [`App::about_to_wait`].
    ///
    /// **Production parity.** Full parity with
    /// `OpenAppHandler::redraw` (`crates/openapp-platform/src/app.rs::redraw`):
    /// the harness retains the per-window `WindowPainterState`
    /// cross-tick, so the `RasterSurface`'s one-shot `needs_full_clear`
    /// arm is set on the first frame + on resize ONLY (never per-tick),
    /// and the paint/image/gradient caches survive across ticks — exactly
    /// production's persistent-surface lifecycle.
    ///
    /// **Pre-clear contract.** `begin_test_frame_into` performs the same
    /// conditional whole-canvas clear as production `begin_frame_into`,
    /// under the SAME `!partial_repaint_engaged() || force_full_clear`
    /// gate (the two-gate discipline), with the
    /// clear color sourced from `App::clear_color(primary)` — the
    /// SAME accessor `redraw` reads (so dark-mode toggles
    /// produce dark window-clear pixels). Under engaged partial repaint a
    /// steady-state tick does NOT whole-clear — the persistent surface
    /// retains its previous-frame pixels — so partial repaint genuinely
    /// engages in headless tests.
    pub fn tick(&mut self) -> crate::app::NextWake {
        self.enter_clock();
        self.service_async_hold(None);
        // INVARIANT C — simulate a DROPPED / COALESCED live redraw: skip the
        // surface paint for this frame while STILL driving `about_to_wait`
        // (wake / interval / animation scheduling) and advancing `frame_index`.
        // The persistent surface keeps the previous frame's pixels; the field's
        // `paint_dirty` bit set by the (still-firing) blink toggle persists, so
        // a later non-skipped frame self-heals the caret. Mirrors the live OS
        // dropping a `RedrawRequested` — the recovery property, not the OS
        // non-determinism itself.
        if self.faults.drop_frames > 0 {
            self.faults.drop_frames -= 1;
            let next_wake = self.app.about_to_wait();
            // hu-01 — a skipped-paint tick still dispatched no new events and
            // painted nothing, but it must drain the probe so a stale frame's
            // events do not leak into the next real frame. Report zero paint
            // ops + no full clear (the surface kept its pixels).
            self.assemble_frame_report(next_wake, 0);
            self.frame_index += 1;
            return next_wake;
        }
        // **Card B (surface-lifecycle fidelity).** Construct the per-tick
        // test painter over the PERSISTENT `WindowPainterState` via
        // `SkiaPainter::begin_test_frame_into` — the softbuffer-free
        // analogue of production `begin_frame_into`. It performs, in the
        // SAME order and under the SAME single-source gate as production:
        //
        //   1. `RasterSurface::ensure(physical_size)` — a no-op same-size
        //      call in steady state (the surface persists across ticks),
        //      or a REALLOC that re-arms the one-shot `needs_full_clear`
        //      after a `resize()`.
        //   2. `take_needs_full_clear()` — consume-once: `true` on the
        //      FIRST frame + on the first post-resize frame ONLY.
        //   3. Conditional whole-canvas clear under
        //      `!partial_repaint_engaged() || force_full_clear` (the
        //      architectural_debt Entry 19 two-gate discipline). So under
        //      engaged partial repaint a steady-state tick does NOT
        //      whole-clear — the persistent surface retains its
        //      previous-frame pixels and `Runtime::paint` clears only
        //      under the damage clip (or idle-skips), exactly like
        //      production. This is the infidelity Card B closes: the
        //      pre-Card-B `for_test` rebuild armed `needs_full_clear`
        //      EVERY tick, so every frame was a fresh-surface full clear.
        //   4. `reset_matrix()` + conditional hi-DPI `scale` (the SA48
        //      per-frame identity re-establishment — the persistent
        //      canvas would otherwise compound `scale` across ticks).
        //
        self.paint_one_frame();

        // Drive animation tick + future-frame scheduling.
        let next_wake = self.app.about_to_wait();
        // hu-01 — assemble THIS frame's report (probe facts + the paint-op
        // count `paint_one_frame` just recorded) BEFORE bumping the frame
        // index, so the report's `frame_index` names the frame just painted.
        let paint_ops = self.last_paint_ops;
        self.assemble_frame_report(next_wake, paint_ops);
        self.frame_index += 1;
        next_wake
    }

    /// Drain the runtime's frame probe (via [`App::take_frame_report`])
    /// and finish the [`FrameReport`] with the four harness-owned fields
    /// (paint-op count, wake decision, full-clear flag, frame index), storing
    /// it in [`Self::last_frame`]. A no-op (leaving `last_frame` unchanged is
    /// wrong — clear it) when the wrapped `App` installs no probe.
    fn assemble_frame_report(&mut self, wake: crate::app::NextWake, paint_ops: usize) {
        let full_clear = self.last_frame_was_full_clear();
        let frame_index = self.frame_index;
        self.last_frame = self.app.take_frame_report(self.primary).map(|mut r| {
            r.paint_ops = paint_ops;
            r.wake = wake;
            r.full_clear = full_clear;
            r.frame_index = frame_index;
            r
        });
    }

    /// **Paint exactly one frame through the production paint path.**
    ///
    /// Factored out of [`Self::tick`] so [`Self::advance_live`] can paint under
    /// the SAME byte-identical body — do NOT reimplement the surface lifecycle
    /// in either caller. Constructs the per-frame test painter over the
    /// PERSISTENT `WindowPainterState` (`begin_test_frame_into`), calls
    /// `App::draw`, and reclaims the state (`end_test_frame_into`). Does NOT
    /// touch `frame_index` or `about_to_wait` — the caller owns frame
    /// accounting and wake scheduling.
    fn paint_one_frame(&mut self) {
        self.paint_one_frame_with_clear_color(None);
    }

    fn paint_one_frame_with_clear_color(&mut self, prepared: Option<openapp_paint::Color>) {
        // w5-78 — the frame (its pre-draw `clear_color` flush included) is the
        // primary window's work, stamped like the winit driver's redraw.
        let _origin = crate::app::enter_window_trace_scope(self.primary);
        self.fb_cache = None;

        // **hu-10 — stale-scale fault (consume-once).** First restore any prior
        // frame's stale pin (so a pin lasts exactly one frame), then pin this
        // frame's stale scale onto the app's paint/layout contexts. The harness
        // surface keeps its REAL `self.scale_factor` — the mismatch is the
        // fault. Default-noop for non-`WidgetApp` apps.
        if let Some(real) = self.faults.stale_scale_restore.take() {
            self.app
                .set_headless_scale_factor(self.primary, real)
                .expect_facility("set_headless_scale_factor");
        }
        if let Some(stale) = self.faults.stale_scale_next.take() {
            self.app
                .set_headless_scale_factor(self.primary, stale)
                .expect_facility("set_headless_scale_factor");
            self.faults.stale_scale_restore = Some(self.scale_factor);
        }

        // **hu-10 — force-full-clear fault (consume-once).** Arm the persistent
        // surface's one-shot `needs_full_clear` so this frame takes the
        // whole-surface clear path (and reports `last_frame_was_full_clear()`
        // true), as a fresh / resized surface's first frame does.
        let force_scene_clear = self.faults.force_full_clear_next;
        if self.faults.force_full_clear_next {
            if let Some(state) = self.painter_state.as_mut() {
                state.arm_full_clear_for_test();
            }
            self.faults.force_full_clear_next = false;
        }

        // **hu-10 — swallow-damage fault (consume-once).** The frame paints
        // NORMALLY (its real damage clip, so the edit's pixels genuinely
        // change), but the harness RECORDS no damage for it below — modelling a
        // frame whose damage was dropped on the way to the compositor. A live
        // window then shows stale pixels; here `assert_repaint_confined` diffs
        // the changed pixels against the (empty) recorded damage and bites.
        // (Emptying the runtime's damage SET instead would clip the paint to
        // nothing, so no pixel would change and the oracle could not bite — the
        // swallow must be on the REPORTING side, which the harness owns.)
        let swallow = self.faults.swallow_damage_next;
        if swallow {
            self.faults.swallow_damage_next = false;
        }

        // `clear_color` is the App-supplied theme background (Class E #25
        // close), matching production `redraw` reading `App::clear_color`.
        let clear_color = prepared.unwrap_or_else(|| self.app.clear_color(self.primary));
        let state = self
            .painter_state
            .take()
            .expect("painter_state present between ticks (restored at each tick tail)");
        let mut painter = openapp_paint::SkiaPainter::begin_test_frame_into(
            state,
            self.physical_size,
            self.scale_factor,
            clear_color,
        );

        // Production-identical: App::draw is called with
        // (window_id, &mut dyn Painter, logical_size). The `&mut dyn
        // Painter` coercion happens at the trait dispatch boundary;
        // SkiaPainter implements `Painter`.
        //
        // **hu-01 — paint-op count.** Wrap the frame painter in the
        // `CountingPainter` tee for the duration of `App::draw` so the
        // assembled `FrameReport` learns how many drawing ops the frame
        // issued (the real pixels still land on `painter`, every call
        // forwards). The tee is scoped to this block and dropped before
        // `end_test_frame_into` reclaims the state by value. Production is
        // never routed through the tee.
        {
            // Observe below the unchanged CountingPainter meter, so no
            // counted work is manufactured.
            let draw = |target: &mut dyn openapp_paint::Painter| {
                {
                    let mut counting = openapp_paint::test_support::CountingPainter::new(target)
                        .with_native_fill_probes(&self.native_fill_probes, self.scale_factor);
                    self.app.draw(self.primary, &mut counting, self.size);
                    self.last_paint_ops = counting.count();
                }
                // The live loop paints the drawn window controls after the app.
                if let Some(chrome) = &self.chrome {
                    chrome.paint_controls(target, self.size, clear_color);
                }
            };
            if let Some(probe) = self.scene_probe.clone() {
                probe.observe_frame(
                    &mut painter,
                    self.physical_size,
                    self.scale_factor,
                    force_scene_clear,
                    draw,
                );
            } else {
                let mut draw = draw;
                draw(&mut painter);
            }
        }

        // Reclaim the persistent `WindowPainterState` (surface + its
        // now-consumed `needs_full_clear` arm + caches + the full-clear
        // observability flag) so it survives to the next tick — mirroring
        // production's `end_frame_back_into`. Restores the `Option` field.
        self.painter_state = Some(painter.end_test_frame_into());

        // **hu-10 — slow-paint fault.** Advance the synthetic clock by
        // `slow_paint` BETWEEN the draw and the report, modelling a frame whose
        // paint took real wall time. The interval driver reads this jumped clock
        // on the NEXT `advance` and (J3 re-anchor in `timer.rs`) fires at most
        // once — so the blink cadence recovers without a catch-up burst.
        if !self.faults.slow_paint.is_zero() {
            let _ = self.step_clock(self.faults.slow_paint);
        }

        // Internal machinery (the damage-log accumulation feeding
        // `assert_repaint_confined`) degrades gracefully for a bare `App` that
        // does not implement the probe (D7 outer `None`): no damage info is
        // recorded as an empty set, exactly as before this became `Option`. The
        // panic-on-`None` belt is on the PUBLIC accessors a test asserts over,
        // not on this per-tick internal path (a bare `App` must still tick).
        let rects = self.app.last_damage_rects(self.primary).unwrap_or_default();
        if swallow {
            // The damage was swallowed: record NOTHING for this frame. A pixel
            // the whole-canvas repaint changed then falls outside the (empty)
            // damage the gesture reported, so `assert_repaint_confined` bites.
        } else if rects.is_empty() || self.last_frame_was_full_clear() {
            self.damage_log.push(Rect {
                origin: Point::new(0.0, 0.0),
                size: self.size,
            });
        } else {
            self.damage_log.extend(rects);
        }
    }

    /// Move the synthetic clock forward by `delta`, advance everything
    /// time-driven by exactly that much, then run one frame.
    ///
    /// The clock is this thread's [`crate::clock`] override, so the step
    /// reaches every consumer at once: the animation tracks (through
    /// [`App::advance_animations`], which
    /// applies the explicit, unclamped `delta` and re-baselines
    /// `about_to_wait` so the frame does not advance them a second time),
    /// the interval timers ([`App::advance_intervals`],
    /// driven BEFORE the tick so a fired toggle's damage is painted by this
    /// frame), and the paths that sample the clock during the frame itself
    /// (overlay tweens, scrollbar autohide, double-click windows). A
    /// `Duration::from_millis(150)` step against a 300 ms track lands the
    /// animation at its deterministic mid-point; a bare [`Self::tick`]
    /// advances no time.
    ///
    /// Returns the `tick`'s `NextWake` (the wake hint after the painted
    /// frame).
    pub fn advance(&mut self, delta: std::time::Duration) -> crate::app::NextWake {
        self.enter_clock();
        let now = self.step_clock(delta);
        self.app.advance_animations(delta);
        self.app.advance_intervals(now);
        self.tick()
    }

    /// Apply the parts of `config` the harness models to the provisioned
    /// `window` — its [`crate::ClosePolicy`] — as a native window takes them
    /// from its configuration at creation. (The app's own half of a window's
    /// creation is `App::window_created`, which a test calls itself.)
    ///
    /// # Panics
    ///
    /// If `window` was never provisioned.
    pub fn apply_window_config(&mut self, window: WindowId, config: &crate::WindowConfig) {
        self.enter_clock();
        let entry = self
            .windows
            .get_mut(&window)
            .unwrap_or_else(|| panic!("apply_window_config: window {window:?} is not provisioned"));
        entry.close_policy = config.close_policy.clone();
    }

    /// **The user closes `window`** (its close button, Cmd+W), routed through
    /// the same decision the native close button takes: the window's
    /// [`crate::ClosePolicy`] is asked first; a `Cancel` keeps it. An allowed
    /// close of the harness's LAST window is a quit attempt — it requests the
    /// policy-gated quit ([`crate::quit_requested`] turns `true`) and the
    /// window stays until that quit is decided. Any other allowed close runs
    /// the app's close hook (`App::on_window_close`). Returns whether the
    /// window closed.
    ///
    /// # Panics
    ///
    /// If `window` was never provisioned.
    pub fn request_window_close(&mut self, window: WindowId) -> bool {
        self.enter_clock();
        let policy = self
            .windows
            .get(&window)
            .unwrap_or_else(|| panic!("request_window_close: window {window:?} is not provisioned"))
            .close_policy
            .clone();
        let app_ending = self.windows.len() == 1;
        match crate::quit::route_user_close(&policy, window, app_ending) {
            crate::quit::UserClose::Keep => false,
            crate::quit::UserClose::Quit => {
                crate::app::request_quit_reason(crate::QuitReason::LastWindow);
                false
            }
            crate::quit::UserClose::Close => {
                if !self.app.on_window_close(window) {
                    return false;
                }
                // The harness keeps standing for its primary window.
                if window != self.primary {
                    self.windows.remove(&window);
                }
                true
            }
        }
    }

    /// **The event loop's close drain**, run against this harness: every
    /// queued window close is taken in request order, as the native loop
    /// takes them at the end of an event burst. A user's close (the Close
    /// Window menu role) is decided exactly as [`Self::request_window_close`]
    /// decides it — the window's [`crate::ClosePolicy`] first, the last
    /// window as a quit attempt. The app's own close
    /// ([`crate::request_window_close`], `WindowHandle::close`) is never
    /// asked: the last window requests the quit, any other runs the app's
    /// close hook and closes. Ids this harness never provisioned are
    /// skipped, like a stale id at the native drain. Returns the windows
    /// that closed.
    pub fn drain_window_closes(&mut self) -> Vec<WindowId> {
        self.enter_clock();
        let mut closed = Vec::new();
        for crate::window::CloseRequest { id, user } in crate::window::take_pending_closes() {
            if !self.windows.contains_key(&id) {
                continue;
            }
            let did_close = if user {
                self.request_window_close(id)
            } else if self.windows.len() == 1 {
                crate::app::request_quit_reason(crate::QuitReason::LastWindow);
                false
            } else {
                let _ = self.app.on_window_close(id);
                if id != self.primary {
                    self.windows.remove(&id);
                }
                true
            };
            if did_close {
                closed.push(id);
            }
        }
        closed
    }

    /// The window this harness stands for — [`WindowId::MAIN`] unless built
    /// with `Self::with_window_id`. A helper shared by several harnesses
    /// (a DevTools window beside an inspected app) addresses THIS id, never a
    /// literal `MAIN`.
    pub fn window_id(&self) -> WindowId {
        self.enter_clock();
        self.primary
    }

    /// The synthetic frame time every time-driven framework path currently
    /// reads (see [`crate::clock`]).
    pub fn now(&self) -> std::time::Instant {
        self.enter_clock();
        self.clock.now()
    }

    /// Install this harness's clock as the thread's (sticky) —
    /// the first statement of every door (pinned by a source arm).
    fn enter_clock(&self) {
        self.clock.install();
    }

    fn step_clock(&mut self, delta: std::time::Duration) -> std::time::Instant {
        let now = self.clock.advance(delta);
        self.service_async_hold(Some(delta));
        now
    }

    /// Arm a pending `delay_async` hold and run it down by `elapsed`
    /// synthetic time; release through the App when it reaches zero. Called
    /// at every clock step (with the delta) and at the top of every tick
    /// (without one, so a bare tick after `delay_async` already holds).
    fn service_async_hold(&mut self, elapsed: Option<std::time::Duration>) {
        if let Some(delay) = self.faults.async_delay_pending.take() {
            self.faults.async_hold_remaining = Some(delay);
            self.app
                .set_headless_async_hold(true)
                .expect_facility("set_headless_async_hold");
        }
        if let (Some(remaining), Some(dt)) = (self.faults.async_hold_remaining, elapsed) {
            let left = remaining.saturating_sub(dt);
            if left.is_zero() {
                self.faults.async_hold_remaining = None;
                self.app
                    .set_headless_async_hold(false)
                    .expect_facility("set_headless_async_hold");
            } else {
                self.faults.async_hold_remaining = Some(left);
            }
        }
    }

    /// **Live-faithful single frame — paints ONLY IF the real platform redraw
    /// gate would request a redraw for the MAIN window.**
    ///
    /// This is the blind-spot closer. Unlike [`Self::advance`] / [`Self::tick`]
    /// — which force-paint EVERY call (call `App::draw` unconditionally) and so
    /// can never observe the live wake→paint gate — `advance_live` advances the
    /// animations/intervals exactly as [`Self::advance`] does, computes the REAL
    /// [`App::about_to_wait`] wake, and then
    /// consults the SSOT `crate::app::should_request_redraw` gate (the SAME
    /// function the production winit handler uses) against
    /// [`App::window_needs_redraw`]. It
    /// paints (`Self::paint_one_frame`) ONLY when that gate says the live loop
    /// would — so a test finally sees what the real loop does.
    ///
    /// Returns [`LiveFrame`] `{ wake, painted }`. When `painted == false` the
    /// framebuffer is byte-identical to the prior frame — that IS the frozen-live
    /// observable: read it back with [`Self::framebuffer_rgba`] and assert it did
    /// not change. Because the gate runs through the real `about_to_wait`, a test
    /// cannot cheat by reading `has_pending()` — the process-global
    /// `any_animating` carve-out is honored.
    ///
    /// **Fidelity note:** the live loop is two-phase — `about_to_wait` computes
    /// the wake on iteration N and the paint (if requested) lands on N+1 via a
    /// `RedrawRequested` re-entry. `advance_live` collapses that into one call and
    /// returns the wake computed BEFORE the paint. This models the live paint
    /// GATE (does this state schedule a frame?), which is exactly the Bug #1
    /// question; it is deliberately NOT a cycle-accurate re-enactment of the
    /// event loop. Do NOT reintroduce the force-paint by routing through `tick()`.
    pub fn advance_live(&mut self, delta: std::time::Duration) -> LiveFrame {
        self.enter_clock();
        // Advance the clock, animations and intervals IDENTICALLY to `advance`
        // — only the PAINT decision differs.
        let now = self.step_clock(delta);
        self.app.advance_animations(delta);
        self.app.advance_intervals(now);

        // The REAL wake decision + the REAL paint-need oracle, fed through the
        // SSOT gate the production handler uses.
        let wake = self.app.about_to_wait();
        let needs = self.app.window_needs_redraw(self.primary);
        let painted = crate::app::should_request_redraw(wake, needs);
        if painted {
            self.paint_one_frame();
        }
        self.frame_index += 1;
        LiveFrame { wake, painted }
    }

    /// The laid-out bounds of `widget_id` in the MAIN window (as of the last
    /// layout pass), or `None` if it is not laid out. Tick at least once before
    /// reading.
    ///
    /// # Panics
    ///
    /// Panics when the `App` under test does not IMPLEMENT the probe — a
    /// bare non-widget `App` cannot be asserted over, so a `None` "not laid out"
    /// answer is never confused with "no widget tree here". Only
    /// `openapp_widget::WidgetApp` and the umbrella newtype implement it (see
    /// [`App::widget_bounds`]); mount one of those.
    pub fn widget_bounds(&self, widget_id: WidgetId) -> Option<Rect> {
        self.enter_clock();
        expect_probe(
            self.app.widget_bounds(self.primary, widget_id),
            "widget_bounds",
        )
    }

    /// The widget currently holding keyboard focus in the MAIN window, or
    /// `None`. The idiomatic focus assertion after a [`Self::click`].
    pub fn focused_widget(&self) -> Option<WidgetId> {
        self.enter_clock();
        self.app.focused_widget(self.primary)
    }

    /// **The cursor icon the MAIN window's cursor-resolution walk last
    /// resolved.**
    ///
    /// The idiomatic cursor assertion after a [`Self::dispatch_event`] of a
    /// [`UiEvent::MouseMove`]: a test (or the
    /// consumer) reads the resolved pointer shape directly, WITHOUT installing a
    /// `Runtime::set_cursor_icon_request` recording closure. Reflects the per-window runtime's deduped
    /// resolved-cursor cell: the CURRENT resolved cursor (a `MouseMove` that
    /// resolves the same icon leaves it holding that icon; a
    /// [`UiEvent::MouseLeave`] resets it to
    /// [`CursorIcon::Default`](crate::CursorIcon::Default)), seeded to
    /// `CursorIcon::Default` before the first `MouseMove`.
    ///
    /// Returns `CursorIcon::Default` for a bare `App` that does not resolve
    /// cursors (only `openapp_widget::WidgetApp` and the umbrella newtype
    /// override [`App::last_resolved_cursor`]).
    pub fn last_resolved_cursor(&self) -> crate::CursorIcon {
        self.enter_clock();
        self.app.last_resolved_cursor(self.primary)
    }

    /// The number of popups currently mounted in the MAIN window — the robust
    /// "a popup/overlay is open" signal that does NOT depend on pixel-probing.
    ///
    /// After the Popup arena-content migration a popup TRIGGER (MenuButton,
    /// Combobox/font-picker, ColorWell) mounts its content in the OVERLAY tree
    /// off the main focus path, so [`Self::click_at`] on such a trigger returns
    /// [`EventResult::Ignored`](crate::event::EventResult) and leaves
    /// [`Self::focused_widget`] `None` EVEN WHEN the click opened the popup —
    /// neither is a reliable "did it open" check. This count is: it reflects the
    /// arena's currently-mounted popup subtrees (MenuButton dropdowns, picker
    /// popovers, the command palette, self-managed picker popups). The idiomatic
    /// assertion is `0 -> 1` across an opening click and `1 -> 0` across an
    /// item-click / Esc / outside-click dismiss.
    ///
    /// Modal dialogs (a separate stack) and the banner/debug overlay layer are
    /// NOT counted here. Returns `0` for a bare `App` that does not track popups
    /// (only `openapp_widget::WidgetApp` and the umbrella newtype override
    /// [`App::open_popup_count`]).
    pub fn open_popup_count(&self) -> usize {
        self.enter_clock();
        self.app.open_popup_count(self.primary)
    }

    /// `true` iff at least one popup is mounted in the MAIN window — the boolean
    /// shorthand over [`Self::open_popup_count`].
    pub fn has_open_popup(&self) -> bool {
        self.enter_clock();
        self.open_popup_count() > 0
    }

    /// The widget-root ids of the popups currently mounted in the MAIN window,
    /// topmost LAST. The enumerating companion to [`Self::open_popup_count`] for
    /// a test that needs to NAME the mounted popup (assert its identity, or feed
    /// it to [`Self::widget_bounds`]).
    ///
    /// # Panics
    ///
    /// Panics when the `App` under test does not implement the probe —
    /// mount a `WidgetApp` (bare `App`s cannot be asserted over).
    pub fn mounted_popup_ids(&self) -> Vec<WidgetId> {
        self.enter_clock();
        expect_probe(
            self.app.mounted_popup_ids(self.primary),
            "mounted_popup_ids",
        )
    }

    // ── Hit-test & focus explainers (hu-03) ───────────────────────────
    //
    // Tests stop clicking blind: ask what is under a point (and in what
    // dispatch order), what the keyboard tab order is, and where a widget
    // sits in the tree — all read directly off the same runtime walks the
    // production `MouseDown` / Tab / hit-test paths use.

    /// The hit-test candidate chain at `pos` in the MAIN window — the
    /// candidates the runtime's `MouseDown` routing would consider, in
    /// dispatch order (popup stack top-down, then z-channel overlays, then the
    /// root hit-test), WITHOUT dispatching. Each entry names the widget, its
    /// type, its bounds and its [`HitLayer`](crate::app::HitLayer); innermost
    /// hit first within each subtree, so `chain[0]` is the topmost thing under
    /// the point and a later [`HitLayer::Root`](crate::app::HitLayer::Root)
    /// entry names a control an open popup is occluding.
    ///
    /// A pure query: it does not mutate hover / pressed / focus state. Tick at
    /// least once first (candidates come from the laid-out bounds).
    ///
    /// # Panics
    ///
    /// Panics when the `App` under test does not implement the probe — only
    /// `openapp_widget::WidgetApp` and the umbrella newtype do (see
    /// [`App::hit_chain`]); mount one of those.
    pub fn hit_chain(&self, pos: Point) -> Vec<crate::app::HitEntry> {
        self.enter_clock();
        expect_probe(self.app.hit_chain(self.primary, pos), "hit_chain")
    }

    /// The keyboard tab order of the MAIN window — the focusable widgets in
    /// Tab-traversal order, the SAME ring the focus manager cycles on a Tab
    /// keypress. The idiomatic assertion is `tab_order() == [a, b, c]` (and it
    /// agrees with [`Self::focused_widget`] after successive
    /// [`Self::press_key`]`(Key::Tab)`s).
    ///
    /// # Panics
    ///
    /// Panics when the `App` under test does not implement the probe — only
    /// `openapp_widget::WidgetApp` and the umbrella newtype do (see
    /// [`App::tab_order`]); mount one of those.
    pub fn tab_order(&self) -> Vec<WidgetId> {
        self.enter_clock();
        expect_probe(self.app.tab_order(self.primary), "tab_order")
    }

    /// The ancestor path root→`id` in the MAIN window (root FIRST, `id` LAST,
    /// inclusive) — where a widget sits in the tree. Empty when `id` is not
    /// mounted.
    ///
    /// # Panics
    ///
    /// Panics when the `App` under test does not implement the probe — only
    /// `openapp_widget::WidgetApp` and the umbrella newtype do (see
    /// [`App::focus_path`]); mount one of those.
    pub fn focus_path(&self, id: WidgetId) -> Vec<WidgetId> {
        self.enter_clock();
        expect_probe(self.app.focus_path(self.primary, id), "focus_path")
    }

    // ── Accessibility-metadata widget lookup ──────────────────────────
    //
    // Resolves controls by the SAME accessibility label/role AT clients
    // consume (`.accessibility_label(..)` / `.accessibility(role, name)`),
    // so interactive tests stop hard-coding dump-derived pixel constants
    // that rot on every intentional layout change. Coverage includes the
    // popup/overlay tree (menus, dialogs' popup bodies) and synthetic
    // collection items (tabs, dropdown options, rows) — see
    // [`crate::app::App::ax_hits`] for the exact contract.

    /// Every accessibility node currently published for the MAIN window.
    /// Tick at least once first (nodes need a build + layout pass). The raw
    /// enumeration behind the `find_*` helpers — reach for it when a test
    /// needs a custom predicate.
    ///
    /// # Panics
    ///
    /// Panics when the `App` under test does not implement the probe —
    /// mount a `WidgetApp` (bare `App`s cannot be asserted over).
    pub fn ax_hits(&self) -> Vec<crate::app::AxHit> {
        self.enter_clock();
        expect_probe(self.app.ax_hits(self.primary), "ax_hits")
    }

    /// **G75 — model the AccessKit adapter phase the MAIN runtime runs under.**
    ///
    /// A `HeadlessHarness` installs no live adapter. By default it models the
    /// VoiceOver-OFF production steady state
    /// ([`HeadlessAxDemand::Inactive`](crate::app::HeadlessAxDemand::Inactive)):
    /// a keystroke frame builds NO document-scale `TreeUpdate`, so a headless
    /// perf measurement matches the shipped frame instead of overstating it
    /// 2.3× (the pre-G75 behavior, where a runtime with no installed handle
    /// read the missing handle as the always-consuming `Incremental` phase).
    ///
    /// Chain this to opt an AX witness INTO the publishing pipeline it depends
    /// on — every AX test authored before G75 implicitly relied on
    /// [`HeadlessAxDemand::Incremental`](crate::app::HeadlessAxDemand::Incremental)
    /// and now STATES it:
    ///
    /// ```ignore
    /// let mut h = HeadlessHarness::new(app, size)
    ///     .with_ax_demand(HeadlessAxDemand::Incremental);
    /// ```
    ///
    /// Observe the effect via [`Self::ax_publish_count`]: it stays flat under
    /// `Inactive` and climbs one per dirty frame under `Incremental`.
    ///
    /// A no-op for non-`WidgetApp` apps (they own no AccessKit runtime).
    pub fn with_ax_demand(mut self, demand: crate::app::HeadlessAxDemand) -> Self {
        self.enter_clock();
        self.app
            .set_headless_ax_demand(self.primary, demand)
            .expect_facility("set_headless_ax_demand");
        self
    }

    /// **How many AccessKit `TreeUpdate`s the MAIN runtime has BUILT**
    /// since construction (the per-keystroke document-scale build whose cost
    /// a perf measurement tracks).
    ///
    /// The honest, band-aid-immune observable for "did this frame do AX publish
    /// work": it counts real builds at the production `Runtime::tick` publish
    /// step, so it stays `0` across keystrokes under the default
    /// [`HeadlessAxDemand::Inactive`](crate::app::HeadlessAxDemand::Inactive)
    /// (nothing is built — the whole point of the VoiceOver-off default) and
    /// increments once per built frame once
    /// [`Self::with_ax_demand`]`(Incremental)` opts in. Because it reads the
    /// runtime's own build counter (not a forwarded-update tally), it also
    /// registers the wasted builds a no-adapter runtime performs on the
    /// implicit-`Incremental` path (a runtime with no installed adapter
    /// handle reads as `Incremental`). Use
    /// it to assert a perf-sensitive path performs no AX build without reaching
    /// for a timing assertion.
    pub fn ax_publish_count(&self) -> usize {
        self.enter_clock();
        self.app.headless_ax_publish_count(self.primary)
    }

    /// **The exact per-frame damage rects the LAST paint pass computed** for
    /// the MAIN window, in logical pixels WITH position.
    ///
    /// Lets a damage-shape test assert the frame's damage directly — a narrow
    /// caret sliver on a keystroke vs the whole-window rect on a full repaint
    /// — instead of spying on the painter's clip ops. Empty before the first
    /// laid-out frame.
    ///
    /// # Panics
    ///
    /// Panics when the `App` under test does not implement the probe —
    /// mount a `WidgetApp` (bare `App`s cannot be asserted over).
    pub fn last_damage_rects(&self) -> Vec<openapp_geo::Rect> {
        self.enter_clock();
        expect_probe(
            self.app.last_damage_rects(self.primary),
            "last_damage_rects",
        )
    }

    /// **Every damage rect the harness has RECORDED since construction**, in
    /// paint order — the exact log [`Self::assert_repaint_confined`] diffs a
    /// gesture's changed pixels against. A full-clear frame (including one the
    /// [`Faults::force_full_clear_next`] knob forced) or a frame that reported
    /// no rects contributes the whole-window rect; a swallowed-damage frame
    /// ([`Faults::swallow_damage_next`]) contributes nothing. Distinct from
    /// [`Self::last_damage_rects`], which is the App's per-frame computed set;
    /// this is the harness's own accumulated record across every painted frame.
    pub fn damage_log(&self) -> &[Rect] {
        self.enter_clock();
        &self.damage_log
    }

    /// **What the most recent tick's frame did.** The
    /// [`FrameReport`] the harness assembled at the last [`Self::tick`]:
    /// which events the runtime dispatched (and which widget claimed each),
    /// how many signals flushed + effects ran, how many layout subtrees
    /// re-solved, the damage rects, the paint-op count, the AX builds, the
    /// wake decision, whether the frame full-cleared, and its frame index.
    ///
    /// Lets a test see a frame's facts as one value instead of reaching for a
    /// scattered `*_for_test` counter at a time. `None` before the first tick
    /// (and for non-`WidgetApp` apps, which install no probe).
    ///
    /// The returned report is a clone — the harness keeps accumulating a
    /// fresh one for the next tick.
    pub fn last_frame(&self) -> Option<FrameReport> {
        self.enter_clock();
        self.last_frame.clone()
    }

    /// **The MAIN window's total layout-tree node count.** The
    /// independent denominator a frame report's
    /// [`FrameReport::layout_solved`] is cross-checked against: a local edit
    /// re-solves only the changed subtree, so `layout_solved` is strictly
    /// less than this.
    ///
    /// # Panics
    ///
    /// Panics when the `App` under test does not implement the probe —
    /// mount a `WidgetApp` (bare `App`s cannot be asserted over).
    pub fn layout_node_count(&self) -> usize {
        self.enter_clock();
        expect_probe(
            self.app.layout_node_count(self.primary),
            "layout_node_count",
        )
    }

    /// Synthesize a left-button click at the CENTER of `hit`'s published
    /// bounds, then run one frame — the AX-lookup analogue of
    /// [`Self::click`], and the arm that also reaches SYNTHETIC items (tabs,
    /// dropdown options, rows) which have no [`WidgetId`] to click by. The
    /// bounds are window-local logical px with scroll/transform folded, so
    /// the click lands on the control's real ink.
    ///
    /// # Panics
    ///
    /// Panics if `hit` carries no bounds (not laid out / off-screen item).
    pub fn click_hit(&mut self, hit: &crate::app::AxHit) -> crate::event::EventResult {
        self.enter_clock();
        let bounds = hit.bounds.unwrap_or_else(|| {
            panic!(
                "HeadlessHarness::click_hit: {:?} (announced {:?}) has no published \
                 bounds — tick at least once and confirm the control is on-screen.",
                hit.target, hit.announced_label
            )
        });
        let center = Point::new(
            bounds.origin.x + bounds.size.width / 2.0,
            bounds.origin.y + bounds.size.height / 2.0,
        );
        self.click_at(center)
    }

    /// Find-and-click in one call: the UNIQUE control announced as `label`
    /// (main tree or popup, widget or synthetic item), clicked at its
    /// center. The one-liner an app's end-to-end ship-gate wants:
    /// `h.click_label("Accept All")`.
    ///
    /// # Panics
    ///
    /// Panics when no node (or more than one) is announced as `label`, with
    /// the same diagnostics as the explicit widget query.
    // AP#11-DEFERRED: consumed by the umbrella-tier AX-lookup witness (crates/openapp/tests/misc_4/behav_headless_ax_lookup.rs::find_by_label_clicks_main_tree_button) — the umbrella crate sits outside this audit's `openapp-*` reference scope, so the live caller is invisible to the scan.
    pub fn click_label(&mut self, label: &str) -> crate::event::EventResult {
        self.enter_clock();
        let hit = Self::unique_hit(
            self.ax_hits()
                .into_iter()
                .filter(|hit| hit.announced_label.as_deref() == Some(label))
                .collect(),
            "AX action target",
            label,
        )
        .unwrap_or_else(|| {
            panic!(
                "HeadlessHarness::click_label: no published AX node is announced as \
                 {label:?}. Tick at least once; check the widget declares an \
                 accessibility label (`.accessibility_label(..)` or a text-bearing \
                 default), and see `ax_hits()` for what IS published."
            )
        });
        self.click_hit(&hit)
    }

    // ── hu-08: screen-reader driver ───────────────────────────────────
    //
    // Drive controls the way an assistive technology does — through the
    // production inbound-AccessKit path (`App::ax_perform` enqueues an
    // `accesskit::ActionRequest` on the window's action router; the tick's
    // step-1a drain routes it), never by calling a widget's action handler
    // directly. Empty / inert for a bare `App` that owns no widget tree
    // (only `openapp_widget::WidgetApp` and the umbrella newtype override
    // [`App::ax_perform`](crate::app::App::ax_perform)).

    /// Every published accessibility node for the MAIN window, in reading
    /// order — the depth-first document order an assistive technology walks
    /// (main tree first, then popup subtrees bottom→top; within a subtree,
    /// pre-order). Identical set + order to [`Self::ax_hits`]; the alias
    /// names the SCREEN-READER intent (the order VoiceOver announces nodes),
    /// so a test can assert the reading order directly. Tick at least once
    /// first (nodes need a build + layout pass).
    pub fn ax_walk(&self) -> Vec<crate::app::AxHit> {
        self.enter_clock();
        self.ax_hits()
    }

    /// Resolve the UNIQUE control announced as `label`, deliver `action` to
    /// it through the production inbound-AccessKit router
    /// ([`App::ax_perform`](crate::app::App::ax_perform)), then run one frame
    /// so the tick's step-1a drain routes it. Returns `true` iff the request
    /// was enqueued (a resolved, routable target). The shared engine behind
    /// [`Self::ax_press`] / [`Self::ax_set_value`] / [`Self::ax_focus`].
    ///
    /// # Panics
    ///
    /// Panics when no node (or more than one) is announced as `label`, with
    /// the same diagnostics as the explicit widget query.
    fn ax_perform_label(&mut self, label: &str, action: crate::app::AxGesture) -> bool {
        let hit = Self::unique_hit(
            self.ax_hits()
                .into_iter()
                .filter(|hit| hit.announced_label.as_deref() == Some(label))
                .collect(),
            "AX action target",
            label,
        )
        .unwrap_or_else(|| {
            panic!(
                "HeadlessHarness::ax_perform: no published AX node is announced as \
                 {label:?}. Tick at least once; check the widget declares an \
                 accessibility label (`.accessibility_label(..)` or a text-bearing \
                 default), and see `ax_hits()` for what IS published."
            )
        });
        let enqueued = self.app.ax_perform(self.primary, hit.target, action);
        let _ = self.tick();
        enqueued
    }

    /// Screen-reader **press** through the per-window production AccessKit
    /// router, then one frame. Success means enqueued; assert model state to
    /// verify activation. A refusal names the failed prerequisite.
    ///
    /// # Panics
    ///
    /// More than one node announced as `label` is ambiguous and fails loudly
    /// (the same unique-match contract as the explicit widget query).
    pub fn ax_press(&mut self, label: &str) -> Result<(), crate::app::AxPressRefused> {
        self.enter_clock();
        use crate::app::AxPressRefused;
        let hits = self
            .app
            .ax_hits(self.primary)
            .ok_or(AxPressRefused::NoWidgetTree)?;
        let hit = Self::unique_hit(
            hits.into_iter()
                .filter(|hit| hit.announced_label.as_deref() == Some(label))
                .collect(),
            "ax_press",
            label,
        )
        .ok_or(AxPressRefused::NoSuchName)?;
        if hit.node.state.disabled {
            return Err(AxPressRefused::Disabled);
        }
        if !hit.actions.press {
            return Err(AxPressRefused::NoPressAction);
        }
        if !hit.bounds.is_some_and(|rect| {
            rect.origin.x.is_finite()
                && rect.origin.y.is_finite()
                && rect.size.width.is_finite()
                && rect.size.height.is_finite()
                && rect.size.width > 0.0
                && rect.size.height > 0.0
        }) {
            return Err(AxPressRefused::NotLaidOut);
        }
        if !self
            .app
            .ax_perform(self.primary, hit.target, crate::app::AxGesture::Press)
        {
            return Err(AxPressRefused::NoWidgetTree);
        }
        let _ = self.tick();
        Ok(())
    }

    /// Screen-reader **set-value** (Voice Control "set value to N" — AccessKit
    /// `Action::SetValue`) on the adjustable numeric control announced as
    /// `label`, then one frame. The owning widget clamps / quantizes `value`
    /// into its range and writes its bound value `Signal`. Returns `true`
    /// iff the request was enqueued, not whether the value changed. Assert the
    /// bound value separately, including for disabled controls.
    ///
    /// # Panics
    ///
    /// Panics when `label` resolves to zero or more than one node (see
    /// the explicit widget query).
    pub fn ax_set_value(&mut self, label: &str, value: f64) -> bool {
        self.enter_clock();
        self.ax_perform_label(label, crate::app::AxGesture::SetValue(value))
    }

    /// Screen-reader **focus** (AccessKit `Action::Focus`) on the control
    /// announced as `label`, then one frame. Focus lands only when the target
    /// widget actually accepts focus (a node publishing a focusable role
    /// whose widget is not `is_focusable` is declined); assert the outcome
    /// with [`Self::focused_widget`]. Returns `true` iff the request was
    /// enqueued (enqueue does not imply focus moved — a non-focusable target
    /// enqueues yet leaves focus unchanged).
    ///
    /// # Panics
    ///
    /// Panics when `label` resolves to zero or more than one node (see
    /// the explicit widget query).
    pub fn ax_focus(&mut self, label: &str) -> bool {
        self.enter_clock();
        self.ax_perform_label(label, crate::app::AxGesture::Focus)
    }

    /// Shared unique-match resolution for the `find_by_*` helpers: `None`
    /// on zero matches, the hit on exactly one, a descriptive panic on more
    /// (silent first-match would tie tests to document order).
    fn unique_hit(
        mut matches: Vec<crate::app::AxHit>,
        method: &str,
        query: &str,
    ) -> Option<crate::app::AxHit> {
        match matches.len() {
            0 => None,
            1 => Some(matches.remove(0)),
            n => {
                let listing = matches
                    .iter()
                    .map(|h| {
                        format!(
                            "  {:?} role={:?} bounds={:?}",
                            h.target, h.node.role, h.bounds
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                panic!(
                    "HeadlessHarness::{method}: ambiguous query {query:?} — {n} published \
                     AX nodes match:\n{listing}\nDisambiguate by role (`find_by_role`) or \
                     enumerate with the `find_all_*` variant."
                )
            }
        }
    }

    /// Synthesize a left-button click (`MouseDown` then `MouseUp`) at `point`
    /// in the MAIN window, then run one frame. Returns the `MouseUp` dispatch
    /// result. Use [`Self::click`] to target a widget by identity instead of a
    /// literal point.
    pub fn click_at(&mut self, point: Point) -> crate::event::EventResult {
        self.enter_clock();
        let _ = self.dispatch_event(&crate::input_recipe::MouseDown::new(point).build());
        let result = self.dispatch_event(&crate::input_recipe::MouseUp::new(point).build());
        let _ = self.tick();
        result
    }

    /// Synthesize a left-button click at the CENTER of `widget_id`'s laid-out
    /// bounds, then run one frame — the robust alternative to guessing pixel
    /// coordinates for a widget buried in a layout. Returns the `MouseUp`
    /// dispatch result.
    ///
    /// Pair with [`Self::focused_widget`] to assert click-to-focus, e.g.
    /// `harness.click(id); assert_eq!(harness.focused_widget(), Some(id));`.
    ///
    /// # Panics
    ///
    /// Panics if `widget_id` has no laid-out bounds — tick at least once before
    /// clicking, confirm the widget is mounted + on-screen, and that the `App`
    /// exposes bounds (`openapp_widget::WidgetApp` does; a bare `App` returns
    /// `None` from [`App::widget_bounds`]).
    pub fn click(&mut self, widget_id: WidgetId) -> crate::event::EventResult {
        self.enter_clock();
        let bounds = self.widget_bounds(widget_id).unwrap_or_else(|| {
            panic!(
                "HeadlessHarness::click: widget {widget_id:?} has no laid-out bounds. \
                 Tick at least once before clicking, confirm the widget is mounted + \
                 on-screen, and that the App exposes bounds (openapp_widget::WidgetApp does)."
            )
        });
        let center = Point::new(
            bounds.origin.x + bounds.size.width / 2.0,
            bounds.origin.y + bounds.size.height / 2.0,
        );
        self.click_at(center)
    }

    // ── Input protocol helpers ────────────────────────────────────────
    //
    // One correct encoding of each input gesture, so a test never re-derives
    // the event protocol by hand (left button, `click_count`, modifiers on
    // the release, key-up after key-down, one `TextInput` per keystroke).
    // Every helper dispatches its events and then runs ONE frame, exactly
    // like [`Self::click_at`], and returns the `EventResult` of the gesture's
    // final event.

    /// Left button down at `pos` (`click_count` 1, no modifiers), then one
    /// frame. Pair with [`Self::mouse_move`] and [`Self::mouse_up`] for a
    /// hand-driven drag; use [`Self::drag`] for the common shape.
    pub fn mouse_down(&mut self, pos: Point) -> crate::event::EventResult {
        self.enter_clock();
        let r = self.dispatch_event(&crate::input_recipe::MouseDown::new(pos).build());
        let _ = self.tick();
        r
    }

    /// Left button up at `pos` (no modifiers), then one frame.
    pub fn mouse_up(&mut self, pos: Point) -> crate::event::EventResult {
        self.enter_clock();
        let r = self.dispatch_event(&crate::input_recipe::MouseUp::new(pos).build());
        let _ = self.tick();
        r
    }

    /// Pointer motion to `pos` (no modifiers), then one frame. This is the
    /// hover primitive: hover styling, tooltips and drag-over all key off it.
    pub fn mouse_move(&mut self, pos: Point) -> crate::event::EventResult {
        self.enter_clock();
        let r = self.dispatch_event(&crate::input_recipe::MouseMove::new(pos).build());
        let _ = self.tick();
        r
    }

    /// A left click at `pos` carrying `modifiers` on both the press and the
    /// release (Shift-extend, Cmd-toggle selection), then one frame.
    pub fn click_with(&mut self, pos: Point, modifiers: Modifiers) -> crate::event::EventResult {
        self.enter_clock();
        let _ = self.dispatch_event(
            &crate::input_recipe::MouseDown {
                modifiers,
                ..crate::input_recipe::MouseDown::new(pos)
            }
            .build(),
        );
        let r = self.dispatch_event(
            &crate::input_recipe::MouseUp {
                modifiers,
                ..crate::input_recipe::MouseUp::new(pos)
            }
            .build(),
        );
        let _ = self.tick();
        r
    }

    /// A right click at `pos` (context-menu gesture), then one frame.
    pub fn right_click_at(&mut self, pos: Point) -> crate::event::EventResult {
        self.enter_clock();
        let _ = self.dispatch_event(
            &crate::input_recipe::MouseDown {
                button: MouseButton::Right,
                ..crate::input_recipe::MouseDown::new(pos)
            }
            .build(),
        );
        let r = self.dispatch_event(
            &crate::input_recipe::MouseUp {
                button: MouseButton::Right,
                ..crate::input_recipe::MouseUp::new(pos)
            }
            .build(),
        );
        let _ = self.tick();
        r
    }

    /// Two left clicks at `pos`, the second carrying `click_count` 2 (the
    /// platform's multi-click counter — the harness's clock does not gate
    /// it), then one frame.
    pub fn double_click_at(&mut self, pos: Point) -> crate::event::EventResult {
        self.enter_clock();
        let _ = self.click_at(pos);
        let _ = self.dispatch_event(
            &crate::input_recipe::MouseDown {
                click_count: 2,
                ..crate::input_recipe::MouseDown::new(pos)
            }
            .build(),
        );
        let r = self.dispatch_event(&crate::input_recipe::MouseUp::new(pos).build());
        let _ = self.tick();
        r
    }

    /// Left-button drag from `from` to `to`: press at `from`, `steps`
    /// evenly spaced moves ending exactly at `to` (each followed by a frame,
    /// so drag thresholds and auto-scroll see intermediate positions), then
    /// release at `to` and one frame. `steps` is clamped to at least 1.
    pub fn drag(&mut self, from: Point, to: Point, steps: u32) -> crate::event::EventResult {
        self.enter_clock();
        let steps = steps.max(1);
        let _ = self.mouse_down(from);
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let pos = Point::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
            let _ = self.mouse_move(pos);
        }
        self.mouse_up(to)
    }

    /// One wheel/trackpad scroll step at `pos` (`ScrollPhase::Moved`, no
    /// modifiers), then one frame. Positive `delta_y` scrolls content up
    /// (same sign convention as the translated platform event).
    pub fn scroll_at(
        &mut self,
        pos: Point,
        delta_x: f32,
        delta_y: f32,
    ) -> crate::event::EventResult {
        self.enter_clock();
        let r = self.dispatch_event(&UiEvent::Scroll {
            pos,
            delta_x,
            delta_y,
            modifiers: Modifiers::NONE,
            phase: crate::event::ScrollPhase::Moved,
        });
        let _ = self.tick();
        r
    }

    // ── Translator-path input (hu-06) ─────────────────────────────────
    //
    // Where the helpers above hand-build `UiEvent`s (`double_click_at` literally
    // hard-codes `click_count: 2`, `type_str` sends a bare `TextInput`), these
    // feed RAW input through the SAME production `TranslateState` a live winit
    // event takes: the multi-click `click_count` is synthesized by the
    // production `ClickCounter` on this harness's clock, and the key path runs
    // the real `TextInput` suppression gate. Each feeds, dispatches every
    // emitted `UiEvent` to MAIN in order, then runs ONE frame.

    /// Feed one decoded [`RawInput`](crate::event_translate::RawInput) through
    /// the translator, dispatch every emitted `UiEvent` to MAIN, then tick.
    /// Returns the FIRST event's dispatch result (the primary edge — a key
    /// press's `KeyDown`, not the trailing `TextInput`), mirroring
    /// [`Self::chord`].
    fn feed_raw(&mut self, input: crate::event_translate::RawInput) -> crate::event::EventResult {
        let events = self.translator.feed(input);
        let mut result = crate::event::EventResult::Ignored;
        for (i, ev) in events.iter().enumerate() {
            let r = self.dispatch_event(ev);
            if i == 0 {
                result = r;
            }
        }
        let _ = self.tick();
        result
    }

    /// Feed a raw mouse-button edge through the REAL translator at `pos`
    /// (logical): the multi-click `click_count` is synthesized by the
    /// production `ClickCounter` — two presses at the
    /// same point within the double-click window on THIS harness's clock mint
    /// count 2 — not hand-stamped. Dispatches the resulting `MouseDown` /
    /// `MouseUp` and runs one frame.
    ///
    /// Unlike [`Self::double_click_at`] (which hard-codes `click_count: 2`),
    /// this proves the counter itself: `raw_mouse(Left, true/false, pt)`,
    /// [`advance`](Self::advance)`(100 ms)`, then the same press/release selects
    /// the word under `pt` in a text field; `advance(900 ms)` between the two
    /// leaves a collapsed caret.
    pub fn raw_mouse(
        &mut self,
        button: MouseButton,
        pressed: bool,
        pos: Point,
        mods: Modifiers,
    ) -> crate::event::EventResult {
        self.enter_clock();
        self.feed_raw(crate::event_translate::RawInput::MouseButton {
            button,
            pressed,
            pos,
            mods,
        })
    }

    /// Feed a raw key edge through the REAL translator. A press emits `KeyDown`
    /// and — for genuine text only — a `TextInput` (the production
    /// text-suppression gate drops command chords like `Cmd+A` and control
    /// chars, exactly as a live keystroke does); a release emits `KeyUp`. Pass
    /// `text` as winit would populate `KeyEvent::text` (the bare letter for a
    /// character key, `None` for a pure command/navigation key or a release).
    /// Dispatches every emitted event and runs one frame.
    pub fn raw_key(
        &mut self,
        key: crate::event::Key,
        pressed: bool,
        mods: Modifiers,
        text: Option<&str>,
    ) -> crate::event::EventResult {
        self.enter_clock();
        self.feed_raw(crate::event_translate::RawInput::Key {
            key,
            pressed,
            repeat: false,
            mods,
            text: text.map(str::to_string),
        })
    }

    /// Feed a raw wheel/trackpad step through the REAL translator at `pos`
    /// (logical) with FINAL logical deltas `dx` / `dy` (positive `dy` scrolls
    /// content down / advances the offset, the same sign convention as
    /// [`Self::scroll_at`]) and gesture `phase`. Dispatches the `Scroll` and
    /// runs one frame. A `Started` / `Moved` / `Ended` burst sums its deltas
    /// into the [`ScrollController`](crate) offset.
    pub fn raw_scroll(
        &mut self,
        phase: crate::event::ScrollPhase,
        dx: f32,
        dy: f32,
        pos: Point,
        mods: Modifiers,
    ) -> crate::event::EventResult {
        self.enter_clock();
        self.feed_raw(crate::event_translate::RawInput::Scroll {
            phase,
            dx,
            dy,
            pos,
            mods,
        })
    }

    /// Key down + key up for `key` with no modifiers, then one frame. The
    /// production translation delivers both edges, so a widget that acts on
    /// release sees the same sequence here. Returns the key-down result
    /// (the edge that carries the action).
    pub fn press_key(&mut self, key: crate::event::Key) -> crate::event::EventResult {
        self.enter_clock();
        self.chord(Modifiers::NONE, key)
    }

    /// Key down + key up for `key` with `modifiers` held (Cmd+C, Shift+Tab),
    /// then one frame. Returns the key-down result.
    pub fn chord(
        &mut self,
        modifiers: Modifiers,
        key: crate::event::Key,
    ) -> crate::event::EventResult {
        self.enter_clock();
        let r = self.dispatch_event(
            &crate::input_recipe::KeyDown {
                modifiers,
                ..crate::input_recipe::KeyDown::new(key.clone())
            }
            .build(),
        );
        let _ = self.dispatch_event(
            &crate::input_recipe::KeyUp {
                modifiers,
                ..crate::input_recipe::KeyUp::new(key)
            }
            .build(),
        );
        let _ = self.tick();
        r
    }

    /// Type `text` as the platform would: one `TextInput` per character (a
    /// keystroke each), then one frame. Use [`Self::commit`] for a single
    /// multi-character insertion from an input method.
    pub fn type_str(&mut self, text: &str) {
        self.enter_clock();
        for ch in text.chars() {
            let _ =
                self.dispatch_event(&crate::input_recipe::TextInput::new(ch.to_string()).build());
        }
        let _ = self.tick();
    }

    /// Input-method composition update: `preedit` with an optional
    /// `(start, end)` cursor range (byte offsets into `preedit`), then one
    /// frame.
    pub fn compose(
        &mut self,
        preedit: &str,
        cursor: Option<(usize, usize)>,
    ) -> crate::event::EventResult {
        self.enter_clock();
        let r = self.dispatch_event(&UiEvent::ImeComposition {
            preedit: preedit.to_string(),
            cursor,
        });
        let _ = self.tick();
        r
    }

    /// Input-method commit of `text` (ends any composition), then one frame.
    pub fn commit(&mut self, text: &str) -> crate::event::EventResult {
        self.enter_clock();
        let r = self.dispatch_event(&UiEvent::ImeCommit {
            text: text.to_string(),
        });
        let _ = self.tick();
        r
    }

    /// Run frames until the MAIN window owes nothing: no pending signal
    /// work (`about_to_wait` is not `Soon`) and no dirty paint state. The
    /// synthetic clock does not move, so an armed timer or a running
    /// animation is NOT waited for (use [`Self::settle`] for those); what
    /// this settles is the reactive cascade a mount, an event or a signal
    /// write leaves behind, which today's tests approximate with a guessed
    /// `tick_n(2)` / `tick_n(3)`.
    ///
    /// Returns the number of frames run (at least 1). Panics, quoting the
    /// last frame's [`FrameDebt`](crate::app::FrameDebt), when the window
    /// is still dirty after [`IDLE_FRAME_BUDGET`] frames: a widget that
    /// requests a repaint every frame (spinner, indeterminate progress)
    /// never settles, and a test of one drives it with [`Self::tick`]
    /// instead.
    ///
    /// The frame budget is the framework's, so a test cannot widen its way
    /// past a window that never idles.
    pub fn tick_until_idle(&mut self) -> u32 {
        self.enter_clock();
        self.drain_frames(true)
    }

    /// Settle work for the current frame without demanding an idle wake hint.
    /// An overdue timer can keep returning `Soon` at a fixed test instant even
    /// though no frame work remains. The frame-debt probe distinguishes that
    /// case from queued reactive work. This advances no time and retains the
    /// same hard frame budget as `tick_until_idle`.
    /// Apps without a frame-debt probe retain the strict idle-wake behavior.
    pub fn tick_until_presented(&mut self) -> u32 {
        self.enter_clock();
        self.drain_frames(false)
    }

    fn drain_frames(&mut self, require_idle_wake: bool) -> u32 {
        self.enter_clock();
        let mut frames = 0;
        loop {
            let wake = self.tick();
            frames += 1;
            let pending = if require_idle_wake {
                matches!(wake, crate::app::NextWake::Soon)
            } else {
                self.last_frame
                    .as_ref()
                    .map_or(matches!(wake, crate::app::NextWake::Soon), |report| {
                        report.owes.pending_work || report.owes.window_owes()
                    })
            };
            if !pending && !self.app.window_needs_redraw(self.primary) {
                return frames;
            }
            if frames >= IDLE_FRAME_BUDGET {
                // Card `w5-187`: name the producer, not just the symptom.
                let owes = match self.last_frame.as_ref() {
                    Some(report) => format!("{:?}", report.owes),
                    None => "unknown (no frame probe installed)".to_string(),
                };
                panic!(
                    "HeadlessHarness frame settling: MAIN still owes a frame after {IDLE_FRAME_BUDGET} \
                     frames (last wake {wake:?}, needs_redraw {}). Owed: {owes}. Something \
                     repaints every frame — a continuous-repaint widget, or a signal written \
                     from paint.",
                    self.app.window_needs_redraw(self.primary)
                );
            }
        }
    }

    /// Advance the clock in fixed `step`s until every in-flight animation
    /// has SETTLED strictly before `max_steps`, leaving the harness on a
    /// freshly-painted, animation-quiescent frame.
    ///
    /// # Why this exists
    ///
    /// [`Self::advance`] drives `App::advance_animations(delta)` + one
    /// frame, but a caller that wants a *settled* frame for a
    /// frame dump / pixel assertion must otherwise hand-loop
    /// `advance(step)` enough times to exceed the widget's animation
    /// duration — and guess how many that is. `settle` removes that
    /// guesswork: it advances until the app stops asking to be woken for
    /// an animation, i.e. until [`Self::advance`] returns
    /// [`NextWake::Idle`](crate::app::NextWake::Idle) (the wake policy the
    /// framework returns only when NO window has an active animation and no
    /// timer is armed — `about_to_wait`'s animation/timer arms return
    /// [`NextWake::At`](crate::app::NextWake::At) /
    /// [`NextWake::Soon`](crate::app::NextWake::Soon) while any animation
    /// is still running).
    ///
    /// # Parameters
    ///
    /// - `step` — the per-iteration clock advance. Use a realistic
    ///   event-loop-sized step (e.g. `Duration::from_millis(16)` ≈ one
    ///   60 Hz frame) so easing curves are sampled the way production
    ///   samples them.
    /// - `max_steps` — a hard upper bound so a never-settling animation
    ///   (e.g. an indeterminate `ProgressBar` sweep, which loops forever)
    ///   cannot hang the test. Reaching the bound panics: exhausting a
    ///   budget is never proof that the animation settled.
    ///
    /// # Returns
    ///
    /// The number of `step`s actually advanced, strictly less than
    /// `max_steps`. A zero budget cannot produce a settled frame and panics.
    ///
    /// # Note on continuously-animating widgets
    ///
    /// A widget with an unbounded animation (indeterminate progress /
    /// spinner) NEVER reports idle, so `settle` fails for it. For those,
    /// prefer [`Self::advance`] with an
    /// explicit step count. `settle` is for FINITE transitions — a
    /// `SegmentedControl` indicator slide, a `DisclosureGroup`
    /// expand/collapse, a `CrossFade` — that reach a resting state.
    pub fn settle(&mut self, step: std::time::Duration, max_steps: u32) -> u32 {
        self.enter_clock();
        assert!(
            max_steps > 0,
            "HeadlessHarness::settle: zero budget cannot produce a settled frame"
        );
        for advanced in 1..=max_steps {
            let wake = self.advance(step);
            let dirty = self.app.window_needs_redraw(self.primary);
            // Both time debt and paint debt must be clear.
            if advanced < max_steps && matches!(wake, crate::app::NextWake::Idle) && !dirty {
                return advanced;
            }
            assert!(advanced < max_steps,
                "HeadlessHarness::settle: exhausted {max_steps} steps of {step:?}; last wake {wake:?}, window {:?}, needs_redraw {dirty}, last frame {:?}",
                self.primary, self.last_frame.as_ref().map(|frame| &frame.owes));
        }
        unreachable!("positive settle budget either settles or refuses at its limit")
    }

    // ── P4.26a window-count + synthetic-keystroke accessors ───────────
    //
    // Per `docs/build/phase4/p4-26a-devtools-must-open-tests.md` §
    // Sub-deliverable A (DevTools "must-open" Test 1), V-23-shape tests
    // need a way to assert "the App requested a second window" + a
    // way to dispatch a Cmd+Shift+I synthetic keystroke. The two
    // helpers below add that surface; they do NOT change the lifecycle
    // semantics of `tick` / `dispatch_event`.

    /// Count of windows the App has requested via `WindowHandle::open`,
    /// plus 1 for the inspected (root) window the harness owns
    /// implicitly. Starts at 1 (the inspected window); each
    /// `WindowHandle::open` call increments by 1.
    ///
    /// The harness does not install a counting __test-support
    /// dispatcher (the dispatcher's install lifetime is per-thread; tests
    /// that need multi-window counting install the dispatcher inline).
    /// This accessor reads the per-thread counter exposed by
    /// [`crate::window::open_window_request_count_for_test_support`];
    /// `+1` baseline is the inspected window the harness owns implicitly.
    ///
    /// A DevTools "must open" test reads it to assert that
    /// `open_devtools_window` requested a second window.
    pub fn open_window_count(&self) -> u64 {
        self.enter_clock();
        1 + crate::window::open_window_request_count_for_test_support()
    }

    /// Dispatch a synthetic Cmd+Shift+I keystroke into the App. Routes
    /// a [`UiEvent::KeyDown`] with `key=Key::Character("I")` +
    /// `modifiers=Modifiers::CMD | Modifiers::SHIFT` through
    /// [`Self::dispatch_event`].
    ///
    /// The widget runtime's `dispatch_event` fires the registered DevTools
    /// hotkey callback on a Cmd+Shift+I `KeyDown`, and the per-frame
    /// `take_hotkey_request` poll then opens DevTools (when DevTools is
    /// installed), so this keystroke drives the DevTools open path.
    pub fn dispatch_synthetic_keystroke_cmd_shift_i(&mut self) {
        self.enter_clock();
        // Derive modifiers through the SAME production path winit→translate
        // uses, so the synthetic event is identical to a real ⌘⇧I — including
        // the virtual ACCELERATOR bit (Cmd on macOS). Hand-building
        // `Modifiers::CMD | SHIFT` left `accelerator` clear, producing a
        // modifier state `translate()` never emits (audit Rank 5).
        use winit::keyboard::ModifiersState;
        let modifiers = crate::event_translate::translate_modifiers(
            ModifiersState::SUPER | ModifiersState::SHIFT,
        );
        let event = crate::event::UiEvent::KeyDown {
            key: crate::event::Key::Character("I".to_string()),
            modifiers,
            repeat: false,
        };
        let _ = self.dispatch_event(&event);
    }

    /// Read the full framebuffer as RGBA8 bytes (row-major,
    /// `width * height * 4` bytes). Layout is platform-independent
    /// per the [`skia_safe::Surface::read_pixels`] explicit-RGBA8888
    /// destination contract (mirrors the golden harness's
    /// `surface_to_rgba` path).
    pub fn framebuffer_rgba(&mut self) -> Vec<u8> {
        self.enter_clock();
        if let Some(c) = &self.fb_cache {
            return c.clone();
        }
        let bytes = self.read_framebuffer_rgba_uncached();
        self.fb_cache = Some(bytes.clone());
        bytes
    }

    /// **Test door onto the painter's persistence STORE**, as RGBA8
    /// bytes in [`Self::framebuffer_rgba`]'s layout: the retained surface the
    /// widget tree paints into. [`Self::framebuffer_rgba`] reads the frame
    /// the window PRESENTED; the two differ exactly where the frame composited
    /// an overlay over the store.
    pub fn store_rgba_for_test(&mut self) -> Vec<u8> {
        self.enter_clock();
        let (width, height) = self.physical_size;
        let row_bytes = (width as usize) * 4;
        let mut rgba = vec![0u8; (height as usize) * row_bytes];
        let info = skia_safe::ImageInfo::new(
            (width as i32, height as i32),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            None,
        );
        let state = self
            .painter_state
            .as_mut()
            .expect("painter_state present between ticks");
        state.ensure_size_for_test(width, height);
        let surface = state
            .store_surface_mut_for_test()
            .expect("persistent raster surface allocated for non-zero size");
        let ok = surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0));
        assert!(ok, "HeadlessHarness::store_rgba_for_test: Surface::read_pixels failed for {width}x{height}");
        rgba
    }

    fn read_framebuffer_rgba_uncached(&mut self) -> Vec<u8> {
        #[cfg(all(feature = "gpu-metal", target_os = "macos"))]
        if openapp_env::env_flag(
            "OPENAPP_TEST_COMPOSITOR_FRAMEBUFFER",
            openapp_env::Default::Off,
        ) {
            return self.compositor_frame_rgba();
        }
        let (width, height) = self.physical_size;
        let row_bytes = (width as usize) * 4;
        let mut rgba = vec![0u8; (height as usize) * row_bytes];
        let info = skia_safe::ImageInfo::new(
            (width as i32, height as i32),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            None,
        );
        // **Card B** — read back from the PERSISTENT state's surface. The
        // surface lives inside `WindowPainterState.raster` (the harness no
        // longer owns a bare `skia_safe::Surface`). A `resize()` defers the
        // realloc to the next `tick`'s `ensure`, so a read AFTER a resize
        // but BEFORE a tick could otherwise sample a stale-size surface —
        // ensure the persistent surface matches `physical_size` here first
        // (a no-op same-size call in steady state) so readback dimensions
        // always agree, preserving the Rank-11 no-stale-geometry contract.
        let state = self
            .painter_state
            .as_mut()
            .expect("painter_state present between ticks");
        state.ensure_size_for_test(width, height);
        let surface = state
            .surface_mut_for_test()
            .expect("persistent raster surface allocated for non-zero size");
        let ok = surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0));
        assert!(
            ok,
            "HeadlessHarness::framebuffer_rgba: Surface::read_pixels failed for {width}x{height}"
        );
        rgba
    }

    /// The current frame as the live window shows it: drawn again into the
    /// compositor's scene recorder and rendered by the GPU compositor, as
    /// `OPENAPP_TEST_COMPOSITOR_FRAMEBUFFER` and the GPU golden twins ask. This is a second draw of an
    /// unchanged frame, so it compares the GPU renderer with the raster one;
    /// tests that count draws see the extra one.
    #[cfg(all(feature = "gpu-metal", target_os = "macos"))]
    fn compositor_frame_rgba(&mut self) -> Vec<u8> {
        use openapp_paint::__private::compositor::{render_scene_for_test, SceneRecorder};
        let _origin = crate::app::enter_window_trace_scope(self.primary);
        let clear_color = self.app.clear_color(self.primary);
        let mut recorder = SceneRecorder::new(self.physical_size, self.scale_factor)
            .expect("HeadlessHarness: compositor scene recorder");
        self.app.draw(self.primary, &mut recorder, self.size);
        if let Some(chrome) = &self.chrome {
            chrome.paint_controls(&mut recorder, self.size, clear_color);
        }
        let scene = recorder
            .finish()
            .expect("HeadlessHarness: compositor scene recording");
        render_scene_for_test(&scene, clear_color)
            .expect("HeadlessHarness: compositor scene rendering")
    }

    /// Sample a single pixel at `(x, y)` in PHYSICAL pixels. Returns
    /// `[R, G, B, A]`. Out-of-bounds coordinates panic.
    pub fn pixel_at(&mut self, x: u32, y: u32) -> [u8; 4] {
        self.enter_clock();
        let (width, height) = self.physical_size;
        assert!(
            x < width && y < height,
            "HeadlessHarness::pixel_at: ({x}, {y}) out of bounds for {width}x{height}"
        );
        if self.fb_cache.is_none() {
            let bytes = self.read_framebuffer_rgba_uncached();
            self.fb_cache = Some(bytes);
        }
        let rgba = self.fb_cache.as_ref().expect("filled above");
        let row_bytes = (width as usize) * 4;
        let offset = (y as usize) * row_bytes + (x as usize) * 4;
        [
            rgba[offset],
            rgba[offset + 1],
            rgba[offset + 2],
            rgba[offset + 3],
        ]
    }

    /// Sample a single pixel in LOGICAL pixels (post-scale-factor
    /// conversion). Equivalent to
    /// `pixel_at((x * scale).round() as u32, (y * scale).round() as u32)`.
    // AP#11-DEFERRED: paired with with_scale_factor — hi-DPI V-23 obs follow-on (P3.3.1 ships scale_factor=1.0 only).
    pub fn pixel_at_logical(&mut self, x: f32, y: f32) -> [u8; 4] {
        self.enter_clock();
        let px = (x * self.scale_factor).round() as u32;
        let py = (y * self.scale_factor).round() as u32;
        self.pixel_at(px, py)
    }

    /// Returns true if any pixel inside the physical rect
    /// `[x_min, x_max) × [y_min, y_max)` differs from `background` by
    /// more than `tolerance` on any single channel.
    ///
    /// This is the canonical V-22 / V-23 assertion shape — "the
    /// widget's expected paint region has non-background pixels in
    /// it" — and the predicate that catches sketch widgets (which
    /// paint a background fill ONLY: every pixel in the region equals
    /// the background, so the test FAILS).
    pub fn region_has_non_background_pixel(
        &mut self,
        x_min: u32,
        y_min: u32,
        x_max: u32,
        y_max: u32,
        background: [u8; 4],
        tolerance: u8,
    ) -> bool {
        self.enter_clock();
        let (width, height) = self.physical_size;
        let x_max = x_max.min(width);
        let y_max = y_max.min(height);
        if x_min >= x_max || y_min >= y_max {
            return false;
        }
        let rgba = self.framebuffer_rgba();
        let row_bytes = (width as usize) * 4;
        for y in y_min..y_max {
            for x in x_min..x_max {
                let offset = (y as usize) * row_bytes + (x as usize) * 4;
                let px = [
                    rgba[offset],
                    rgba[offset + 1],
                    rgba[offset + 2],
                    rgba[offset + 3],
                ];
                if pixel_distinct(px, background, tolerance) {
                    return true;
                }
            }
        }
        false
    }

    /// Count ink in the whole frame against this window's resolved theme ground.
    /// Call after painting; an opaque clear by itself contributes zero pixels.
    /// Example smoke tests share this count instead of comparing to transparent.
    pub fn count_window_ink(&mut self, tolerance: u8) -> u32 {
        self.enter_clock();
        let ground = self.app.clear_color(self.primary);
        let (width, height) = self.physical_size;
        self.count_non_background_pixels(
            0,
            0,
            width,
            height,
            [ground.r(), ground.g(), ground.b(), ground.a()],
            tolerance,
        )
    }

    /// Count pixels in a physical rect whose color differs from
    /// `background` by more than `tolerance` on any channel. Used by
    /// observation assertions that want a coverage threshold (e.g.
    /// "≥ 50 pixels in the form-dialog rect are non-background").
    // AP#11-DEFERRED: coverage-threshold V-23 consumer follow-on (P3.3.1 obs 4-5 use boolean region_has_non_background_pixel; coverage-count assertions land with FormDialog-rect tests in P3.3.4).
    pub fn count_non_background_pixels(
        &mut self,
        x_min: u32,
        y_min: u32,
        x_max: u32,
        y_max: u32,
        background: [u8; 4],
        tolerance: u8,
    ) -> u32 {
        self.enter_clock();
        let (width, height) = self.physical_size;
        let x_max = x_max.min(width);
        let y_max = y_max.min(height);
        if x_min >= x_max || y_min >= y_max {
            return 0;
        }
        let rgba = self.framebuffer_rgba();
        let row_bytes = (width as usize) * 4;
        let mut count: u32 = 0;
        for y in y_min..y_max {
            for x in x_min..x_max {
                let offset = (y as usize) * row_bytes + (x as usize) * 4;
                let px = [
                    rgba[offset],
                    rgba[offset + 1],
                    rgba[offset + 2],
                    rgba[offset + 3],
                ];
                if pixel_distinct(px, background, tolerance) {
                    count += 1;
                }
            }
        }
        count
    }

    /// Returns true if `pixel_at(x, y)` matches `expected` within
    /// `tolerance` on every channel. Use this when the test
    /// knows the exact semantic color it expects (e.g. "the window-
    /// clear region must be `Theme::dark().background = #1E1E1E`
    /// after the dark-mode toggle").
    // AP#11-DEFERRED: exact-color V-23 consumer follow-on (P3.3.1 obs 6 closed via runtime cascade fix in P3.3.1-fix1; broader per-widget × per-theme exact-color matrix is P3.3.2 scope).
    pub fn pixel_matches(&mut self, x: u32, y: u32, expected: [u8; 4], tolerance: u8) -> bool {
        self.enter_clock();
        let actual = self.pixel_at(x, y);
        !pixel_distinct(actual, expected, tolerance)
    }

    /// Write the current framebuffer to a PNG at `path` — the failure
    /// writer's frame. Errors are silenced (a failure dump must never mask
    /// the failure it documents).
    ///
    /// Crate-private: a test dumps through
    /// `openapp_widgets_testkit::dump(h, tag)`, and a failing test needs no
    /// dump at all — the harness's `Drop` writes the bundle.
    pub(crate) fn dump_png(&mut self, path: &std::path::Path) {
        self.enter_clock();
        let (width, height) = self.physical_size;
        let rgba = self.framebuffer_rgba();
        write_rgba_png(path, width, height, &rgba);
    }

    /// **The overlay layers for an annotated dump of the MAIN window.**
    ///
    /// Collects every laid-out widget's bounds (drawn grey by
    /// [`Frame::annotate`]), the last frame's damage rects (red) and the
    /// focused widget's bounds (blue) into an [`Annotations`]. Feed it to
    /// [`Frame::annotate`] to overlay them on a [`Self::snapshot`], or let
    /// `openapp_widgets_testkit::dump` do both. All rects are window-logical; tick
    /// at least once first so a layout pass has recorded bounds.
    ///
    /// # Panics
    ///
    /// Panics when the `App` under test does not implement the bounds /
    /// damage probes — a bare non-widget `App` reports neither, so an
    /// annotation-diffing determinism check (which would otherwise pass
    /// vacuously: two runs both reading an empty `bounds` compare equal) fails LOUDLY here
    /// instead. Mount a `WidgetApp`. The Drop-time failure-dump path uses a
    /// lenient variant that never panics.
    pub fn annotations(&self) -> Annotations {
        self.enter_clock();
        Annotations {
            bounds: expect_probe(self.app.bounds_snapshot(self.primary), "bounds_snapshot"),
            damage: self.last_damage_rects(),
            focus: self.focused_widget().and_then(|id| self.widget_bounds(id)),
        }
    }

    /// The lenient sibling of [`Self::annotations`] for the diagnostic /
    /// failure-dump paths: a probe the `App` does not implement (outer
    /// `None`) contributes an empty layer instead of panicking. A failure dump
    /// runs inside an unwinding [`Drop`] and must never itself panic (a second
    /// panic while unwinding aborts the process), and a `dump_png_annotated`
    /// over a bare `App` should still write whatever pixels it has.
    fn annotations_lenient(&self) -> Annotations {
        Annotations {
            bounds: self.app.bounds_snapshot(self.primary).unwrap_or_default(),
            damage: self.app.last_damage_rects(self.primary).unwrap_or_default(),
            focus: self
                .focused_widget()
                .and_then(|id| self.app.widget_bounds(self.primary, id).flatten()),
        }
    }

    /// **Write the MAIN window's framebuffer as a PNG with the
    /// [`annotations`](Self::annotations) overlaid** (widget bounds grey,
    /// damage red, focus blue).
    ///
    /// The failure writer's annotated frame, so a reader can tell WHICH
    /// widget or damage rect a pixel belongs to. Equivalent to
    /// `snapshot().annotate(&annotations()).write_png(path)`; write errors are
    /// ignored, as for [`Self::dump_png`]. Crate-private like it.
    pub(crate) fn dump_png_annotated(&mut self, path: &std::path::Path) {
        self.enter_clock();
        // Diagnostic: use the lenient annotations (D7) so a dump over a bare
        // `App` still writes its pixels instead of panicking.
        let annotations = self.annotations_lenient();
        self.snapshot().annotate(&annotations).write_png(path);
    }

    /// **Write the failure-dump bundle for the current test.** Called
    /// only from an unwinding [`Drop`] (inside a `catch_unwind`), so write
    /// errors are swallowed exactly as [`Self::dump_png`] swallows its own.
    /// Writes into `openapp_env::failure_dump_dir(test)`:
    ///
    /// - `frame.png` — the current framebuffer ([`Self::snapshot`]).
    /// - `frame.annotated.png` — the same frame with widget bounds / damage /
    ///   focus outlined.
    /// - `layout.txt` — one `id  type  rect` line per laid-out widget (the
    ///   type via [`App::widget_type_name`], omitted as `-` when unknown).
    /// - `ax.txt` — one published accessibility node per line.
    /// - `report.txt` — the last frame's [`FrameReport`], when present.
    fn write_failure_dumps(&mut self) {
        let Some(dir) = failure_dir() else {
            return;
        };
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }

        // frame.png — the harness's actual pixels.
        self.dump_png(&dir.join("frame.png"));

        // frame.annotated.png — hu-04 overlay (bounds grey, damage red, focus
        // blue) so a reader can tell WHICH widget/damage a pixel belongs to.
        self.dump_png_annotated(&dir.join("frame.annotated.png"));

        // layout.txt — `id  type  rect`, one widget per line. Lenient (D7): a
        // bare `App` reports no bounds, so the dump is empty rather than a
        // second panic inside this unwinding Drop.
        let mut layout = String::new();
        for (id, rect) in self.app.bounds_snapshot(self.primary).unwrap_or_default() {
            let ty = self.app.widget_type_name(self.primary, id).unwrap_or("-");
            layout.push_str(&format!(
                "{id:?}\t{ty}\tx={} y={} w={} h={}\n",
                rect.origin.x, rect.origin.y, rect.size.width, rect.size.height
            ));
        }
        let _ = std::fs::write(dir.join("layout.txt"), layout);

        // ax.txt — every published accessibility node, one per line. Lenient
        // (D7): a bare `App` reports none, no panic inside this unwinding Drop.
        let mut ax = String::new();
        for hit in self.app.ax_hits(self.primary).unwrap_or_default() {
            ax.push_str(&format!("{hit:?}\n"));
        }
        let _ = std::fs::write(dir.join("ax.txt"), ax);

        // report.txt — the last frame's FrameReport (hu-01), when a probe ran.
        if let Some(report) = self.last_frame() {
            let _ = std::fs::write(dir.join("report.txt"), format!("{report:#?}"));
        }
    }

    // ── Frames, goldens, repaint confinement, predicate settle ─────────

    /// The current framebuffer as a [`Frame`] value (physical pixels).
    pub fn snapshot(&mut self) -> Frame {
        self.enter_clock();
        let (width, height) = self.physical_size;
        Frame {
            width,
            height,
            scale_factor: self.scale_factor,
            rgba: self.framebuffer_rgba(),
        }
    }

    /// Compare the current framebuffer with the golden `name` under the test
    /// crate's `tests/goldens/` (`<name>.png`, subdirectories allowed), using
    /// the paint crate's golden flow: `UPDATE_GOLDENS=1` writes the golden
    /// instead of comparing; a mismatch writes `<name>.diff.png` next to it
    /// and panics with the pixel statistics. On macOS the same frame rendered
    /// through the GPU compositor is also compared with `<name>.gpu.png`
    /// (see [`Self::check_golden`]).
    pub fn assert_golden(
        &mut self,
        name: &str,
        mode: openapp_paint::test_support::golden::GoldenMode,
    ) {
        self.enter_clock();
        if let Err(e) = self.check_golden(name, mode) {
            panic!("HeadlessHarness::assert_golden({name:?}): {e:?}");
        }
    }

    /// [`Self::assert_golden`] returning the error instead of panicking. The
    /// CPU framebuffer is compared with `<name>.png`; on macOS builds with the
    /// GPU compositor the scene is drawn once more into the compositor and its
    /// render compared with the GPU twin `<name>.gpu.png`, which is what a Mac
    /// user sees. Both comparisons run; the CPU error is reported first.
    pub fn check_golden(
        &mut self,
        name: &str,
        mode: openapp_paint::test_support::golden::GoldenMode,
    ) -> Result<(), openapp_paint::test_support::golden::GoldenError> {
        self.enter_clock();
        use openapp_paint::test_support::golden;
        let (width, height) = self.physical_size;
        let rgba = self.framebuffer_rgba();
        let cpu = golden::assert_golden_rgba(name, width, height, &rgba, mode);
        #[cfg(all(feature = "gpu-metal", target_os = "macos"))]
        let gpu = {
            let rgba = self.compositor_frame_rgba();
            golden::assert_gpu_golden_rgba(name, width, height, &rgba, mode)
        };
        #[cfg(not(all(feature = "gpu-metal", target_os = "macos")))]
        let gpu = Ok(());
        cpu.and(gpu)
    }

    /// Run `gesture` and assert that every pixel it changed lies inside the
    /// damage the frames it painted reported (the union of their rects, with
    /// one physical pixel of slack for edge anti-aliasing). A full-clear frame
    /// counts as whole-window damage. This is the partial-repaint invariant:
    /// a widget that paints outside what it declared leaves stale pixels on a
    /// live window once the compositor only presents the damage.
    ///
    /// Returns the gesture's result. Panics naming the first offending pixel.
    pub fn assert_repaint_confined<R>(&mut self, gesture: impl FnOnce(&mut Self) -> R) -> R {
        self.enter_clock();
        let before = self.snapshot();
        let mark = self.damage_log.len();
        let result = gesture(self);
        let after = self.snapshot();
        let s = self.scale_factor;
        let damage: Vec<Rect> = self.damage_log[mark..]
            .iter()
            .map(|r| {
                Rect {
                    origin: Point::new(r.origin.x * s, r.origin.y * s),
                    size: Size {
                        width: r.size.width * s,
                        height: r.size.height * s,
                    },
                }
                .inset(-1.0)
            })
            .collect();
        for (i, (a, b)) in before
            .rgba
            .chunks_exact(4)
            .zip(after.rgba.chunks_exact(4))
            .enumerate()
        {
            if a == b {
                continue;
            }
            let x = (i as u32) % before.width;
            let y = (i as u32) / before.width;
            let p = Point::new(x as f32 + 0.5, y as f32 + 0.5);
            assert!(
                damage.iter().any(|r| r.contains(p)),
                "HeadlessHarness::assert_repaint_confined: physical pixel ({x}, {y}) changed \
                 {a:?} -> {b:?} outside the damage the gesture's {} frame(s) reported: {:?}",
                self.damage_log.len() - mark,
                &self.damage_log[mark..]
            );
        }
        result
    }

    /// Replay recorded input and callback boundaries without inventing ticks.
    /// Clock movement alone performs no app update or draw. PrepareFrame calls
    /// clear_color once; Frame paints with that value; Update calls about_to_wait.
    /// The caller supplies the same initial model and controlled external IO.
    /// Returns the number of recorded operations applied. Invalid manually-built
    /// traces panic before any application callback is invoked.
    pub fn replay(&mut self, trace: &crate::input_trace::InputTrace) -> usize {
        self.enter_clock();
        use crate::input_trace::TraceEvent;
        trace.validate().expect("invalid input trace");
        self.resize(trace.window);
        self.set_scale_factor_internal(trace.scale);
        let mut prepared = None;
        let mut wake = crate::app::NextWake::Idle;
        for step in &trace.steps {
            self.step_clock(step.delta);
            match step.event {
                TraceEvent::Update => {
                    wake = self.app.about_to_wait();
                }
                TraceEvent::PrepareFrame => {
                    let _origin = crate::app::enter_window_trace_scope(self.primary);
                    prepared = Some(self.app.clear_color(self.primary));
                }
                TraceEvent::Frame => {
                    let color = prepared.take().expect("validated frame preparation");
                    self.paint_one_frame_with_clear_color(Some(color));
                    self.assemble_frame_report(wake, self.last_paint_ops);
                    self.frame_index += 1;
                }
                _ => self.apply_trace_step(&step.event),
            }
        }
        trace.steps.len()
    }

    /// Internal — apply one trace event: dispatch its `UiEvent` (if any)
    /// without settling, handling the `resize` / `scale` lifecycle steps
    /// that also re-shape the surface.
    fn apply_trace_step(&mut self, event: &crate::input_trace::TraceEvent) {
        use crate::input_trace::TraceEvent;
        match event {
            TraceEvent::Resize { size } => {
                self.resize(*size);
                let _ = self.dispatch_event(&UiEvent::Resize { new_size: *size });
            }
            TraceEvent::Scale(scale) => {
                self.set_scale_factor_internal(*scale);
            }
            other => {
                if let Some(ui) = other.to_ui_event() {
                    let _ = self.dispatch_event(&ui);
                }
            }
        }
    }

    /// **The environment-simulation handle.**
    ///
    /// Returns a [`HeadlessEnv`] borrow wrapper whose setters drive the SAME
    /// production seams a live OS notification would — the NSAppearance theme
    /// cascade, the accessibility-preferences backend, the per-window
    /// occlusion / power pause axes, window keyboard focus, and the device
    /// scale factor — each routing through the existing seam and ticking once
    /// so the effect is visible on [`Self::last_frame`] / the framebuffer /
    /// widget state by the time the setter returns.
    ///
    /// The knobs a live app never controls itself (theme, reduce-motion,
    /// accessibility prefs) but the OS delivers are collected here so a test
    /// can put the app under a specific environment deterministically:
    ///
    /// ```ignore
    /// let mut h = HeadlessHarness::new(app, size);
    /// h.env().set_system_theme(Theme::dark());   // window background flips dark
    /// h.env().set_occluded(true);                // animations freeze
    /// h.env().set_window_focused(false);         // caret blink stops
    /// ```
    ///
    /// Setters are chainable (`h.env().set_system_theme(t).set_occluded(true)`)
    /// and always operate on the primary window ([`WindowId::MAIN`] by default). The process-global
    /// accessibility backend the prefs knobs install is restored to its
    /// all-off default when the harness drops.
    pub fn env(&mut self) -> HeadlessEnv<'_, A> {
        self.enter_clock();
        HeadlessEnv { harness: self }
    }

    /// Internal — re-pin the surface scale factor mid-life (behind
    /// [`HeadlessEnv::set_scale_factor`]). Mirrors [`Self::resize`]: it does
    /// NOT eagerly re-allocate — updating `scale_factor` + `physical_size`
    /// makes the NEXT `tick`'s `begin_test_frame_into` re-`ensure` the surface
    /// at the new physical size (re-arming the one-shot full clear), exactly
    /// the production DPI-change lifecycle. The App's per-window paint/layout
    /// contexts are re-pinned through [`App::set_headless_scale_factor`] so
    /// scale-dependent snapping computes against the new grid.
    fn set_scale_factor_internal(&mut self, scale: f32) {
        let scale = scale.max(f32::MIN_POSITIVE);
        self.scale_factor = scale;
        self.physical_size = (
            (self.size.width * scale).round().max(1.0) as u32,
            (self.size.height * scale).round().max(1.0) as u32,
        );
        self.fb_cache = None;
        self.app
            .set_headless_scale_factor(self.primary, scale)
            .machinery();
    }
}

/// **Environment-simulation borrow wrapper** returned by
/// [`HeadlessHarness::env`].
///
/// Each setter routes to the production environment seam (see the individual
/// methods), then runs one [`HeadlessHarness::tick`] (or, for focus, dispatches
/// the real window-focus event and ticks) so the flip is observable by the time
/// it returns. Setters take `&mut self` and return `&mut Self`, so they chain.
/// All operate on the primary window ([`WindowId::MAIN`] by default), the window the harness owns.
pub struct HeadlessEnv<'a, A: App> {
    harness: &'a mut HeadlessHarness<A>,
}

impl<A: App> HeadlessEnv<'_, A> {
    /// Simulate an OS appearance change to `theme` (Light ⇄ Dark). Routes
    /// through [`App::set_headless_system_theme`] — the `WidgetApp` override
    /// drives every window's runtime through the production
    /// `Runtime::subscribe_theme` cascade — then ticks once, so the window
    /// background ([`HeadlessHarness`]'s clear color) carries the new theme
    /// token on return.
    pub fn set_system_theme(&mut self, theme: openapp_style::Theme) -> &mut Self {
        self.harness.enter_clock();
        self.harness.app.set_headless_system_theme(theme);
        let _ = self.harness.tick();
        self
    }

    /// Simulate the OS preferred-languages list (`locales[0]` is
    /// the primary). Routes through [`App::set_headless_system_locales`] — the
    /// umbrella `WidgetApp` re-negotiates it the way its OS bridge does — then
    /// ticks once, so the active locale and every string that follows it have
    /// moved on return.
    // AP#11-DEFERRED: consumed by the umbrella-tier witness crates/openapp/tests/misc_3/behav_w585_the_system_locale_reaches_the_bundled_strings.rs (card w5-85) — the umbrella crate sits outside this audit's `openapp-*` reference scope, so the live caller is invisible to the scan.
    pub fn set_system_locales(&mut self, locales: Vec<openapp_geo::Locale>) -> &mut Self {
        self.harness.enter_clock();
        self.harness.app.set_headless_system_locales(locales);
        let _ = self.harness.tick();
        self
    }

    /// Simulate the OS REGION setting (macOS System Settings →
    /// Region), independent of the language list: a region subtag (`"CH"`), or
    /// `None` for none. Routes through [`App::set_headless_system_region`] — the
    /// umbrella `WidgetApp` feeds it to its `LocaleService` the way its OS bridge
    /// does — then ticks once.
    // AP#11-DEFERRED: consumed by the umbrella-tier witness crates/openapp/tests/misc_5/behav_w587_formats_follow_the_users_region.rs (card w5-87) — the umbrella crate sits outside this audit's `openapp-*` reference scope, so the live caller is invisible to the scan.
    pub fn set_system_region(&mut self, region: Option<&str>) -> &mut Self {
        self.harness.enter_clock();
        self.harness
            .app
            .set_headless_system_region(region.map(str::to_owned));
        let _ = self.harness.tick();
        self
    }

    /// Simulate the OS `reduce_motion` accessibility preference. Installs a
    /// snapshot equal to [`openapp_style::AccessibilityPreferences::default`]
    /// with only `reduce_motion` overridden, via
    /// [`App::set_headless_accessibility_prefs`] — so an `Animated<T>`
    /// `animate_to` snaps instead of interpolating (the same gate
    /// `current_reduce_motion` reads in production) — then ticks once.
    pub fn set_reduce_motion(&mut self, reduce: bool) -> &mut Self {
        self.harness.enter_clock();
        let mut prefs = openapp_style::AccessibilityPreferences::default();
        prefs.reduce_motion = reduce;
        self.set_accessibility_prefs(prefs)
    }

    /// Simulate the full OS accessibility-preferences snapshot. Installs
    /// `prefs` as the process-global backend via
    /// [`App::set_headless_accessibility_prefs`] (the same seam
    /// the `WidgetApp` constructors use), so both the animation
    /// `reduce_motion` gate and the theme cascade's
    /// `adapted_for_accessibility` ingestion edge observe the flip, then ticks
    /// once. The snapshot is restored to the all-off default when the harness
    /// drops.
    pub fn set_accessibility_prefs(
        &mut self,
        prefs: openapp_style::AccessibilityPreferences,
    ) -> &mut Self {
        self.harness.enter_clock();
        self.harness.app.set_headless_accessibility_prefs(prefs);
        self.harness.env_accessibility_dirty = true;
        let _ = self.harness.tick();
        self
    }

    /// Simulate `WindowEvent::Occluded(occluded)` on the main window. Routes
    /// through [`App::set_headless_occluded`] — the `WidgetApp` override
    /// forwards to `Runtime::set_occluded` — then ticks once. While occluded,
    /// `HeadlessHarness::advance` leaves every animation + interval on that
    /// window frozen (they resume from the same `t` on unocclusion).
    pub fn set_occluded(&mut self, occluded: bool) -> &mut Self {
        self.harness.enter_clock();
        self.harness
            .app
            .set_headless_occluded(self.harness.primary, occluded);
        let _ = self.harness.tick();
        self
    }

    /// Simulate a `PowerService` sleep / wake pause on the main window (the
    /// independent second pause axis, beside occlusion). Routes through
    /// [`App::set_headless_power_paused`] — the `WidgetApp` override flips the
    /// runtime's power-pause flag — then ticks once. While paused,
    /// `HeadlessHarness::advance` leaves that window's animations + intervals
    /// frozen regardless of the occluded axis.
    pub fn set_power_paused(&mut self, paused: bool) -> &mut Self {
        self.harness.enter_clock();
        self.harness
            .app
            .set_headless_power_paused(self.harness.primary, paused);
        let _ = self.harness.tick();
        self
    }

    /// Simulate the main window gaining / losing keyboard focus. Dispatches
    /// the REAL [`UiEvent::FocusGained`] / [`UiEvent::FocusLost`] through the
    /// production dispatch path (the same events winit's `Focused(bool)`
    /// translates to), then ticks once. A focused text field's caret-blink
    /// interval disarms on focus loss (the caret parks SOLID) and re-arms on
    /// refocus.
    pub fn set_window_focused(&mut self, focused: bool) -> &mut Self {
        self.harness.enter_clock();
        let ev = if focused {
            UiEvent::FocusGained
        } else {
            UiEvent::FocusLost
        };
        let _ = self.harness.dispatch_event(&ev);
        let _ = self.harness.tick();
        self
    }

    /// Simulate a device-scale (DPI) change to `scale`. Re-pins the surface +
    /// the App's per-window paint/layout scale (via
    /// [`App::set_headless_scale_factor`]) so the next frame renders at the new
    /// density, then ticks once. Mirrors the construction-time
    /// [`HeadlessHarness::with_scale_factor`] pin but mid-life; the logical
    /// [`HeadlessHarness::size`](HeadlessHarness) is unchanged, so
    /// `physical_size` becomes `size × scale`.
    pub fn set_scale_factor(&mut self, scale: f32) -> &mut Self {
        self.harness.enter_clock();
        self.harness.set_scale_factor_internal(scale);
        let _ = self.harness.tick();
        self
    }
}

impl<A: App> Drop for HeadlessHarness<A> {
    fn drop(&mut self) {
        // **hu-02 — failure dumps.** On an UNWINDING drop (a test panicked
        // while this harness was alive), write the frame + diagnostics to
        // `<dump root>/headless-failures/<test-name>/` (`openapp_env::failure_dump_dir`) so the house rule "LOOK at
        // the frame" needs no hand-placed `dump_png`. Guarded three ways: only
        // on `std::thread::panicking()` (never a clean drop), skipped under
        // `OPENAPP_HEADLESS_DUMPS=0`, and skipped when there is no surface to
        // read. The whole read-back runs inside `catch_unwind` so a second
        // panic during unwinding (which would abort the process) can never
        // escape.
        if std::thread::panicking() && dumps_enabled() && self.painter_state.is_some() {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.write_failure_dumps();
            }));
        }
        self.failure_dump_writer.release();
        // **hu-05 — restore the process-global accessibility snapshot.** The
        // env's `set_reduce_motion` / `set_accessibility_prefs` installed a
        // thread-local backend; without a restore a `reduce_motion = true`
        // flip would bleed into the next test on the shared worker thread. The
        // App owns the openapp-style deps, so route the restore through the
        // `reset_headless_env` hook. Only when the env actually touched it.
        if self.env_accessibility_dirty {
            self.app.reset_headless_env();
        }
        // The thread's clock: `self.clock` (a `ClockOwner`) hands it back when
        // the LAST harness on the thread drops (w6-06a) — never here.
        // The async drain hold is process-global; never leave it armed behind
        // a dropped harness.
        if self.faults.async_hold_remaining.is_some() || self.faults.async_delay_pending.is_some() {
            self.app.set_headless_async_hold(false).machinery();
        }
    }
}

/// Returns true if `actual` differs from `expected` by more than
/// `tolerance` on any single channel. Helper for the assertion
/// methods.
#[inline]
fn pixel_distinct(actual: [u8; 4], expected: [u8; 4], tolerance: u8) -> bool {
    actual[0].abs_diff(expected[0]) > tolerance
        || actual[1].abs_diff(expected[1]) > tolerance
        || actual[2].abs_diff(expected[2]) > tolerance
        || actual[3].abs_diff(expected[3]) > tolerance
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::NextWake;
    use crate::event::EventResult;
    use openapp_paint::{Color, Paint, Painter};

    #[test]
    fn presented_frames_distinguish_wake_hints_from_real_pending_work() {
        struct SoonApp {
            pending: u32,
            report: bool,
        }
        impl App for SoonApp {
            fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
                EventResult::Ignored
            }
            fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {}
            fn about_to_wait(&mut self) -> NextWake {
                NextWake::Soon
            }
            fn window_needs_redraw(&self, _: WindowId) -> bool {
                false
            }
            fn take_frame_report(&mut self, _: WindowId) -> Option<crate::FrameReport> {
                if !self.report {
                    return None;
                }
                let mut report = crate::FrameReport::new(0, NextWake::Soon);
                report.owes.pending_work = self.pending > 0;
                self.pending = self.pending.saturating_sub(1);
                Some(report)
            }
        }
        let make = |pending, report| {
            HeadlessHarness::new(
                SoonApp { pending, report },
                Size {
                    width: 20.0,
                    height: 20.0,
                },
            )
        };
        let mut quiescent = make(0, true);
        assert_eq!(quiescent.tick_until_presented(), 1);
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| quiescent.tick_until_idle()))
                .is_err(),
            "strict idle semantics remain intact"
        );
        drop(quiescent);
        let mut cascade = make(2, true);
        assert_eq!(cascade.tick_until_presented(), 3);
        drop(cascade);
        for (pending, report) in [(u32::MAX, true), (0, false)] {
            let mut h = make(pending, report);
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                || h.tick_until_presented()
            ))
            .is_err());
            assert_eq!(
                h.frame_index(),
                IDLE_FRAME_BUDGET as u64,
                "never bypass the frame budget"
            );
        }
    }

    /// Minimal `App` impl that fills the whole frame with a solid
    /// color. Used by the unit tests below to validate the
    /// harness's paint + readback path independent of the heavier
    /// `WidgetApp` machinery.
    struct SolidApp {
        color: Color,
        events_seen: u32,
    }

    impl App for SolidApp {
        fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
            self.events_seen += 1;
            EventResult::Ignored
        }
        fn draw(&mut self, _: WindowId, painter: &mut dyn Painter, size: Size) {
            let rect = openapp_geo::space::Rect::new(0.0, 0.0, size.width, size.height);
            painter.fill_rect(rect, &Paint::Solid(self.color));
        }
        fn about_to_wait(&mut self) -> NextWake {
            NextWake::Idle
        }
    }

    /// Harness: fresh harness, one tick, the painted color is what
    /// the App's draw body wrote. End-to-end Path B feasibility
    /// witness.
    #[test]
    fn headless_tick_paints_then_readback_matches() {
        let app = SolidApp {
            color: Color::rgba(0x80, 0x40, 0x20, 0xFF),
            events_seen: 0,
        };
        let mut harness = HeadlessHarness::new(
            app,
            Size {
                width: 40.0,
                height: 30.0,
            },
        );
        assert_eq!(harness.frame_index(), 0);
        let _ = harness.tick();
        assert_eq!(harness.frame_index(), 1);

        // Center pixel must reflect the solid fill (modulo Skia's
        // sRGB-premul-to-RGBA8 quantization which preserves the
        // top 8 bits for opaque solid fills).
        let px = harness.pixel_at(20, 15);
        assert_eq!(px[3], 0xFF, "alpha must be opaque");
        assert!(
            px[0].abs_diff(0x80) <= 1 && px[1].abs_diff(0x40) <= 1 && px[2].abs_diff(0x20) <= 1,
            "expected near-rgba(80, 40, 20, FF), got {px:?}"
        );
    }

    /// Event dispatch invokes App::on_event with WindowId::MAIN.
    #[test]
    fn headless_dispatch_event_routes_to_app_on_event() {
        let app = SolidApp {
            color: Color::rgba(0, 0, 0, 0xFF),
            events_seen: 0,
        };
        let mut harness = HeadlessHarness::new(app, DEFAULT_SIZE);
        let _ = harness.dispatch_event(&UiEvent::MouseEnter);
        let _ = harness.dispatch_event(&UiEvent::MouseLeave);
        assert_eq!(harness.app().events_seen, 2);
    }

    /// A bare `App` that does not track popups (the trait default) reports
    /// no open popups through the count surface: `open_popup_count() == 0`,
    /// `has_open_popup() == false`. `open_popup_count` is NOT one of the
    /// `Option`-probes — it keeps its plain `usize`/`0` default, so a bare App
    /// may still be read here.
    #[test]
    fn bare_app_reports_no_open_popups() {
        let app = SolidApp {
            color: Color::rgba(0, 0, 0, 0xFF),
            events_seen: 0,
        };
        let harness = HeadlessHarness::new(app, DEFAULT_SIZE);
        assert_eq!(harness.open_popup_count(), 0);
        assert!(!harness.has_open_popup());
    }

    /// `mounted_popup_ids` IS one of the nine `Option`-probes: a bare
    /// `App` does not implement it (outer `None`), so the harness accessor
    /// panics legibly rather than reading a vacuous empty `Vec` a test could be
    /// written around. Pins the "a bare App cannot be asserted over" contract.
    #[test]
    #[should_panic(expected = "does not implement `mounted_popup_ids`")]
    fn bare_app_mounted_popup_ids_panics_legibly() {
        let app = SolidApp {
            color: Color::rgba(0, 0, 0, 0xFF),
            events_seen: 0,
        };
        let harness = HeadlessHarness::new(app, DEFAULT_SIZE);
        let _ = harness.mounted_popup_ids();
    }

    /// The harness delegates the popup-introspection surface to the App's
    /// [`App::open_popup_count`] / [`App::mounted_popup_ids`] for
    /// [`WindowId::MAIN`] — proven with a fake App whose overrides report a
    /// fixed set. This is the wiring witness: revert either harness delegation
    /// (or the MAIN window id) and the assertions go RED.
    #[test]
    fn harness_delegates_popup_introspection_to_app_for_main() {
        struct FakePopupApp {
            ids: Vec<WidgetId>,
        }
        impl App for FakePopupApp {
            fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
                EventResult::Ignored
            }
            fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {}
            // Only MAIN carries the fake popups; any other window is empty —
            // so a delegation that read the wrong window id would see 0.
            fn open_popup_count(&self, window: WindowId) -> usize {
                if window == WindowId::MAIN {
                    self.ids.len()
                } else {
                    0
                }
            }
            fn mounted_popup_ids(&self, window: WindowId) -> Option<Vec<WidgetId>> {
                // D7: this fake IMPLEMENTS the probe — outer `Some` always.
                Some(if window == WindowId::MAIN {
                    self.ids.clone()
                } else {
                    Vec::new()
                })
            }
        }

        let a = WidgetId::from_raw(NonZeroU64::new(0xA1).unwrap());
        let b = WidgetId::from_raw(NonZeroU64::new(0xB2).unwrap());
        let harness = HeadlessHarness::new(FakePopupApp { ids: vec![a, b] }, DEFAULT_SIZE);
        assert_eq!(harness.open_popup_count(), 2);
        assert!(harness.has_open_popup());
        // Topmost LAST — the harness returns the App's order verbatim.
        assert_eq!(harness.mounted_popup_ids(), vec![a, b]);
    }

    /// Fake `App` for the AX-lookup surface: overrides [`App::ax_hits`] with
    /// a fixed set for [`WindowId::MAIN`] ONLY (so a delegation reading the
    /// wrong window sees nothing) and records every `MouseDown` position so
    /// the click-composition tests can assert the exact dispatched point.
    struct FakeAxApp {
        hits: Vec<crate::app::AxHit>,
        mouse_downs: Vec<Point>,
    }

    impl App for FakeAxApp {
        fn on_event(&mut self, _: WindowId, event: &UiEvent) -> EventResult {
            if let UiEvent::MouseDown { pos, .. } = event {
                self.mouse_downs.push(*pos);
            }
            EventResult::Ignored
        }
        fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {}
        fn ax_hits(&self, window: WindowId) -> Option<Vec<crate::app::AxHit>> {
            // D7: this fake IMPLEMENTS the probe — outer `Some` always.
            Some(if window == WindowId::MAIN {
                self.hits.clone()
            } else {
                Vec::new()
            })
        }
    }

    fn ax_hit(
        target: crate::app::AxTarget,
        role: openapp_a11y::AxRole,
        label: Option<&str>,
        bounds: Option<Rect>,
    ) -> crate::app::AxHit {
        crate::app::AxHit {
            target,
            // This fake publishes no gesture; press controls opt in explicitly.
            actions: crate::app::AxPublishedActions::NONE,
            node: openapp_a11y::AccessibilityNode::new(role).with_name(label.map(str::to_owned)),
            announced_label: label.map(str::to_owned),
            bounds,
            parent: None,
        }
    }

    fn wid(raw: u64) -> WidgetId {
        WidgetId::from_raw(NonZeroU64::new(raw).unwrap())
    }

    /// The harness delegates the AX-lookup surface to `App::ax_hits` for
    /// [`WindowId::MAIN`] (the fake reports hits ONLY there), and the
    /// `find_*` helpers filter by announced label / role with `None` on a
    /// miss. Wiring witness: reroute the delegation to another window id (or
    /// drop a filter) and these go RED.
    #[test]
    fn harness_ax_lookup_finds_by_label_and_role_for_main() {
        use openapp_a11y::AxRole;
        let save = ax_hit(
            crate::app::AxTarget::Widget(wid(0xA)),
            AxRole::Button,
            Some("Save"),
            Some(Rect::new(10.0, 20.0, 10.0, 10.0)),
        );
        let chat_tab = ax_hit(
            crate::app::AxTarget::Item {
                owner: wid(0xB),
                key: 7,
            },
            AxRole::Tab,
            Some("Chat"),
            Some(Rect::new(100.0, 0.0, 40.0, 24.0)),
        );
        let harness = HeadlessHarness::new(
            FakeAxApp {
                hits: vec![save, chat_tab],
                mouse_downs: Vec::new(),
            },
            DEFAULT_SIZE,
        );

        assert_eq!(harness.ax_hits().len(), 2);

        // Widget-backed hit — `widget_id()` composes with the pre-existing
        // by-identity surface.
        let found = HeadlessHarness::<FakeAxApp>::unique_hit(
            harness
                .ax_hits()
                .into_iter()
                .filter(|hit| hit.announced_label.as_deref() == Some("Save"))
                .collect::<Vec<_>>(),
            "raw AX publication",
            "Save",
        )
        .expect("Save published");
        assert_eq!(found.widget_id(), Some(wid(0xA)));
        assert_eq!(found.node.role, AxRole::Button);

        // Synthetic item — reachable by label AND by role, no WidgetId.
        let tab = HeadlessHarness::<FakeAxApp>::unique_hit(
            harness
                .ax_hits()
                .into_iter()
                .filter(|hit| {
                    hit.node.role == AxRole::Tab
                        && (Some("Chat"))
                            .is_none_or(|name| hit.announced_label.as_deref() == Some(name))
                })
                .collect::<Vec<_>>(),
            "raw AX publication",
            "role fixture",
        )
        .expect("Chat tab published");
        assert_eq!(tab.widget_id(), None);
        assert_eq!(
            tab.target,
            crate::app::AxTarget::Item {
                owner: wid(0xB),
                key: 7
            }
        );

        // Role filter without label narrows by role alone.
        assert_eq!(
            harness
                .ax_hits()
                .into_iter()
                .filter(|hit| hit.node.role == AxRole::Tab
                    && (None).is_none_or(|name| hit.announced_label.as_deref() == Some(name)))
                .collect::<Vec<_>>()
                .len(),
            1
        );

        // Not-found arm: `None`, no panic.
        assert!(HeadlessHarness::<FakeAxApp>::unique_hit(
            harness
                .ax_hits()
                .into_iter()
                .filter(|hit| hit.announced_label.as_deref() == Some("Discard"))
                .collect::<Vec<_>>(),
            "raw AX publication",
            "Discard"
        )
        .is_none());
        assert!(HeadlessHarness::<FakeAxApp>::unique_hit(
            harness
                .ax_hits()
                .into_iter()
                .filter(|hit| hit.node.role == AxRole::Checkbox
                    && (None).is_none_or(|name| hit.announced_label.as_deref() == Some(name)))
                .collect::<Vec<_>>(),
            "raw AX publication",
            "role fixture"
        )
        .is_none());
    }

    /// Two nodes announced under the SAME label: `find_all_by_label` returns
    /// both in order, `find_by_label` refuses to pick silently.
    #[test]
    fn harness_ax_lookup_duplicate_labels_enumerable_via_find_all() {
        use openapp_a11y::AxRole;
        let a = ax_hit(
            crate::app::AxTarget::Widget(wid(1)),
            AxRole::Button,
            Some("OK"),
            None,
        );
        let b = ax_hit(
            crate::app::AxTarget::Widget(wid(2)),
            AxRole::Button,
            Some("OK"),
            None,
        );
        let harness = HeadlessHarness::new(
            FakeAxApp {
                hits: vec![a, b],
                mouse_downs: Vec::new(),
            },
            DEFAULT_SIZE,
        );
        let all = harness
            .ax_hits()
            .into_iter()
            .filter(|hit| hit.announced_label.as_deref() == Some("OK"))
            .collect::<Vec<_>>();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].widget_id(), Some(wid(1)));
        assert_eq!(all[1].widget_id(), Some(wid(2)));
    }

    /// `find_by_label` on an ambiguous label panics (silent first-match
    /// would tie tests to document order behind their back).
    #[test]
    #[should_panic(expected = "ambiguous")]
    fn harness_ax_lookup_duplicate_labels_panic_on_find_by() {
        use openapp_a11y::AxRole;
        let a = ax_hit(
            crate::app::AxTarget::Widget(wid(1)),
            AxRole::Button,
            Some("OK"),
            None,
        );
        let b = ax_hit(
            crate::app::AxTarget::Widget(wid(2)),
            AxRole::Button,
            Some("OK"),
            None,
        );
        let harness = HeadlessHarness::new(
            FakeAxApp {
                hits: vec![a, b],
                mouse_downs: Vec::new(),
            },
            DEFAULT_SIZE,
        );
        let _ = HeadlessHarness::<FakeAxApp>::unique_hit(
            harness
                .ax_hits()
                .into_iter()
                .filter(|hit| hit.announced_label.as_deref() == Some("OK"))
                .collect::<Vec<_>>(),
            "raw AX publication",
            "OK",
        );
    }

    /// `click_hit` / `click_label` dispatch the MouseDown at the CENTER of
    /// the hit's published bounds (then MouseUp + one tick via `click_at`).
    #[test]
    fn harness_click_hit_dispatches_at_bounds_center() {
        use openapp_a11y::AxRole;
        let save = ax_hit(
            crate::app::AxTarget::Widget(wid(0xA)),
            AxRole::Button,
            Some("Save"),
            Some(Rect::new(10.0, 20.0, 10.0, 10.0)),
        );
        let mut harness = HeadlessHarness::new(
            FakeAxApp {
                hits: vec![save],
                mouse_downs: Vec::new(),
            },
            DEFAULT_SIZE,
        );
        let _ = harness.click_label("Save");
        assert_eq!(
            harness.app().mouse_downs,
            vec![Point::new(15.0, 25.0)],
            "MouseDown must land at the bounds center"
        );
    }

    /// `click_hit` on a boundless hit panics with the no-bounds diagnostic
    /// (an off-screen / not-laid-out control must fail loudly, not click at
    /// a garbage point).
    #[test]
    #[should_panic(expected = "has no published bounds")]
    fn harness_click_hit_boundless_panics() {
        use openapp_a11y::AxRole;
        let ghost = ax_hit(
            crate::app::AxTarget::Widget(wid(0xA)),
            AxRole::Button,
            Some("Ghost"),
            None,
        );
        let mut harness = HeadlessHarness::new(
            FakeAxApp {
                hits: vec![ghost],
                mouse_downs: Vec::new(),
            },
            DEFAULT_SIZE,
        );
        let _ = harness.click_label("Ghost");
    }

    /// `region_has_non_background_pixel` returns true when the
    /// sampled rect contains any non-background pixel. A solid black
    /// fill over a white-background sample returns true; the same
    /// solid black sampled against a black background returns false.
    #[test]
    fn region_has_non_background_pixel_distinguishes_uniform_from_distinct() {
        let app = SolidApp {
            color: Color::rgba(0, 0, 0, 0xFF),
            events_seen: 0,
        };
        let mut harness = HeadlessHarness::new(
            app,
            Size {
                width: 40.0,
                height: 30.0,
            },
        );
        let _ = harness.tick();

        // Black fill over a "white-background" assumption — every
        // pixel is distinct from white, so true.
        assert!(harness.region_has_non_background_pixel(0, 0, 10, 10, [0xFF, 0xFF, 0xFF, 0xFF], 2));
        // Black fill against the actual painted black — every pixel
        // matches background, so false.
        assert!(!harness.region_has_non_background_pixel(0, 0, 10, 10, [0, 0, 0, 0xFF], 2));
    }

    /// pixel_distinct helper — channel-wise tolerance band check.
    #[test]
    fn pixel_distinct_honors_tolerance() {
        assert!(!pixel_distinct(
            [100, 100, 100, 255],
            [100, 100, 100, 255],
            0
        ));
        assert!(!pixel_distinct(
            [100, 100, 100, 255],
            [101, 100, 100, 255],
            1
        ));
        assert!(pixel_distinct(
            [100, 100, 100, 255],
            [102, 100, 100, 255],
            1
        ));
        // Alpha channel difference also counts.
        assert!(pixel_distinct(
            [100, 100, 100, 255],
            [100, 100, 100, 200],
            10
        ));
    }

    /// `App` impl that fills exactly one logical sub-rect with a solid
    /// color (leaving the rest of the frame to the harness's
    /// theme-clear). Used to prove (a) `count_non_background_pixels`
    /// returns the EXACT painted area and (b) the hi-DPI matrix
    /// places a logical fill at the doubled physical coordinate under
    /// `scale_factor = 2.0`.
    struct SubRectApp {
        /// Logical-pixel rect `(x, y, w, h)` to fill.
        rect: (f32, f32, f32, f32),
        color: Color,
    }

    impl App for SubRectApp {
        fn on_event(&mut self, _: WindowId, _: &UiEvent) -> EventResult {
            EventResult::Ignored
        }
        fn draw(&mut self, _: WindowId, painter: &mut dyn Painter, _: Size) {
            let (x, y, w, h) = self.rect;
            // `Rect::new` is (x, y, width, height) — NOT (l, t, r, b).
            let rect = openapp_geo::space::Rect::new(x, y, w, h);
            painter.fill_rect(rect, &Paint::Solid(self.color));
        }
        fn about_to_wait(&mut self) -> NextWake {
            NextWake::Idle
        }
        // Clear the rest of the frame to opaque white so the
        // non-painted region reads as a known background.
        fn clear_color(&self, _: WindowId) -> Color {
            Color::rgba(0xFF, 0xFF, 0xFF, 0xFF)
        }
    }

    /// Audit Rank 11 — `count_non_background_pixels` returns the EXACT
    /// pixel count over a known filled sub-rect. An off-by-one here
    /// ships silently and backs every coverage observation, so the
    /// count must be exact (not "≥ N").
    ///
    /// A `10×8 = 80`-logical-pixel red fill at the origin over a white
    /// clear must yield exactly 80 non-white pixels when the sampled
    /// rect covers the fill, and exactly the fill∩sample area when the
    /// sampled rect only partially overlaps the fill.
    #[test]
    fn count_non_background_pixels_is_exact_over_known_subrect() {
        let app = SubRectApp {
            rect: (0.0, 0.0, 10.0, 8.0),
            color: Color::rgba(0xC0, 0x10, 0x10, 0xFF),
        };
        let mut harness = HeadlessHarness::new(
            app,
            Size {
                width: 40.0,
                height: 30.0,
            },
        );
        let _ = harness.tick();
        let white = [0xFF, 0xFF, 0xFF, 0xFF];

        // Sample a rect strictly larger than the fill: exactly the
        // 10×8 fill is non-white.
        assert_eq!(
            harness.count_non_background_pixels(0, 0, 20, 20, white, 2),
            80,
            "the 10x8 red fill must contribute exactly 80 non-white pixels"
        );
        // Sample a rect that overlaps the fill in only 4×8 = 32 px.
        assert_eq!(
            harness.count_non_background_pixels(6, 0, 40, 30, white, 2),
            32,
            "fill∩sample = [6,10)×[0,8) = 4*8 = 32 px"
        );
    }

    /// Audit Rank 11 — `count_non_background_pixels` returns 0 over a
    /// degenerate / empty rect (`x_min >= x_max` or `y_min >= y_max`)
    /// even when the surface is fully painted. The early-return guard
    /// (lines `x_min >= x_max || y_min >= y_max`) must short-circuit to
    /// 0; a regression that dropped it would over-count or index OOB.
    #[test]
    fn count_non_background_pixels_zero_over_degenerate_rect() {
        let app = SolidApp {
            color: Color::rgba(0, 0, 0, 0xFF),
            events_seen: 0,
        };
        let mut harness = HeadlessHarness::new(
            app,
            Size {
                width: 40.0,
                height: 30.0,
            },
        );
        let _ = harness.tick();
        let white = [0xFF, 0xFF, 0xFF, 0xFF];

        // Zero-width: x_min == x_max.
        assert_eq!(
            harness.count_non_background_pixels(5, 0, 5, 30, white, 2),
            0
        );
        // Zero-height: y_min == y_max.
        assert_eq!(
            harness.count_non_background_pixels(0, 7, 40, 7, white, 2),
            0
        );
        // Inverted: x_min > x_max.
        assert_eq!(
            harness.count_non_background_pixels(10, 0, 3, 30, white, 2),
            0
        );
    }

    /// Audit Rank 11 — `resize` re-allocates the surface so geometry is
    /// live after construction. `physical_size`, `size`, and the
    /// framebuffer length all follow the new logical extent; a
    /// subsequent tick paints the full new surface.
    #[test]
    fn resize_reallocates_surface_and_updates_geometry() {
        let app = SolidApp {
            color: Color::rgba(0x20, 0x40, 0x80, 0xFF),
            events_seen: 0,
        };
        let mut harness = HeadlessHarness::new(
            app,
            Size {
                width: 40.0,
                height: 30.0,
            },
        );
        let _ = harness.tick();
        assert_eq!(harness.physical_size(), (40, 30));
        assert_eq!(harness.framebuffer_rgba().len(), 40 * 30 * 4);

        // Resize the harness, mirroring an App reacting to a window
        // resize. Geometry must update immediately.
        harness.resize(Size {
            width: 64.0,
            height: 48.0,
        });
        assert_eq!(harness.size().width, 64.0);
        assert_eq!(harness.size().height, 48.0);
        assert_eq!(harness.physical_size(), (64, 48));
        assert_eq!(harness.framebuffer_rgba().len(), 64 * 48 * 4);

        // The newly-allocated surface paints end-to-end: the SolidApp
        // fills the full (new) logical extent, so a pixel near the new
        // far corner reflects the fill.
        let _ = harness.tick();
        let px = harness.pixel_at(60, 44);
        assert_eq!(px[3], 0xFF, "alpha must be opaque on the resized surface");
        assert!(
            px[0].abs_diff(0x20) <= 1 && px[1].abs_diff(0x40) <= 1 && px[2].abs_diff(0x80) <= 1,
            "expected near-rgba(20, 40, 80, FF) on resized surface, got {px:?}"
        );
    }

    /// Audit Rank 14d — dispatching to an UNPROVISIONED window id
    /// panics with the harness's "is not provisioned" guard message.
    /// The panic is the clean test-author signal "you forgot to call
    /// open_secondary_window"; a silent no-op would let buggy test
    /// code pass while never reaching `App::on_event`.
    #[test]
    #[should_panic(expected = "is not provisioned")]
    fn dispatch_event_to_unprovisioned_window_panics() {
        let app = SolidApp {
            color: Color::rgba(0, 0, 0, 0xFF),
            events_seen: 0,
        };
        let mut harness = HeadlessHarness::new(app, DEFAULT_SIZE);
        // WindowId 7 was never provisioned (only MAIN is seeded).
        let ghost = WindowId::from_raw(NonZeroU64::new(7).unwrap());
        let _ = harness.dispatch_event_to(ghost, &UiEvent::MouseEnter);
    }

    /// Audit Rank 14d — `open_secondary_window` hands back
    /// monotonically increasing ids starting at 2 (MAIN is 1), never
    /// reusing a value within a harness lifetime. Mirrors the
    /// production `RuntimeWindows::next_id` counter.
    #[test]
    fn open_secondary_window_ids_increase_monotonically() {
        let app = SolidApp {
            color: Color::rgba(0, 0, 0, 0xFF),
            events_seen: 0,
        };
        let mut harness = HeadlessHarness::new(app, DEFAULT_SIZE);
        let a = harness.open_secondary_window();
        let b = harness.open_secondary_window();
        let c = harness.open_secondary_window();
        assert_eq!(a.raw().get(), 2);
        assert_eq!(b.raw().get(), 3);
        assert_eq!(c.raw().get(), 4);
        assert!(a.raw().get() < b.raw().get() && b.raw().get() < c.raw().get());
        // Each newly-provisioned id is now dispatchable without panic.
        let _ = harness.dispatch_event_to(b, &UiEvent::MouseEnter);
        assert_eq!(harness.app().events_seen, 1);
    }

    /// Audit Rank 15a — under `scale_factor = 2.0` a logical fill lands
    /// at the DOUBLED physical coordinate, and a SECOND tick does NOT
    /// shift it (proving `reset_matrix` in `tick` prevents the hi-DPI
    /// `scale` from compounding to `scale^N` on the persistent
    /// surface). Also pins `framebuffer_rgba().len() == w*h*4` at the
    /// doubled physical extent.
    #[test]
    fn scale_factor_two_doubles_coords_and_does_not_compound() {
        // Fill the logical rect [8,16)×[6,12) red. At scale 2.0 the
        // physical fill must be [16,32)×[12,24).
        let app = SubRectApp {
            rect: (8.0, 6.0, 8.0, 6.0),
            color: Color::rgba(0xC0, 0x10, 0x10, 0xFF),
        };
        let mut harness = HeadlessHarness::with_scale_factor(
            app,
            Size {
                width: 40.0,
                height: 30.0,
            },
            2.0,
        );
        // Physical surface is the doubled extent.
        assert_eq!(harness.physical_size(), (80, 60));
        assert_eq!(harness.framebuffer_rgba().len(), 80 * 60 * 4);

        let _ = harness.tick();

        let red = [0xC0, 0x10, 0x10, 0xFF];
        let white = [0xFF, 0xFF, 0xFF, 0xFF];
        // Center of the logical fill is (12, 9); doubled physical is
        // (24, 18) — must be red.
        assert!(
            harness.pixel_matches(24, 18, red, 4),
            "logical fill center must land at doubled physical (24,18): got {:?}",
            harness.pixel_at(24, 18)
        );
        // A physical pixel at (40, 18) is OUTSIDE the doubled fill
        // (logical x = 20, past the [8,16) fill) — must be background.
        assert!(
            harness.pixel_matches(40, 18, white, 4),
            "physical (40,18) is outside the doubled fill: got {:?}",
            harness.pixel_at(40, 18)
        );

        // Second tick: if `reset_matrix` were missing, the SA48 scale
        // would compound to 4.0 and the fill would land at physical
        // (48, 36) instead of (24, 18). Re-assert the doubled (not
        // quadrupled) placement to prove no compounding.
        let _ = harness.tick();
        assert!(
            harness.pixel_matches(24, 18, red, 4),
            "after a second tick the fill must stay at doubled (24,18), not shift: got {:?}",
            harness.pixel_at(24, 18)
        );
        // The quadrupled coordinate (48, 36) must be background — if it
        // were red, the matrix compounded across ticks.
        assert!(
            harness.pixel_matches(48, 36, white, 4),
            "quadrupled physical (48,36) must be background (no scale^N compounding): got {:?}",
            harness.pixel_at(48, 36)
        );
    }

    /// Certification-panel blocker #6 (audit Rank 5 oracle): the synthetic
    /// ⌘⇧I keystroke must carry EXACTLY the modifier state production
    /// `translate_modifiers` derives for a held ⌘+⇧ — including the virtual
    /// ACCELERATOR bit on macOS. The Rank-5 fix routed the helper through
    /// `translate_modifiers`, but nothing asserted the EMITTED modifiers, so
    /// a one-line revert to the old hand-built (accelerator-less) state
    /// passed the whole suite. This is the report's prescribed oracle.
    #[test]
    fn synthetic_cmd_shift_i_modifiers_match_production_translation() {
        use std::cell::RefCell;
        use std::rc::Rc;

        struct KeyRecorder {
            seen: Rc<RefCell<Vec<crate::event::Modifiers>>>,
        }
        impl App for KeyRecorder {
            fn on_event(&mut self, _: WindowId, e: &UiEvent) -> EventResult {
                if let UiEvent::KeyDown { modifiers, .. } = e {
                    self.seen.borrow_mut().push(*modifiers);
                }
                EventResult::Ignored
            }
            fn draw(&mut self, _: WindowId, _: &mut dyn Painter, _: Size) {}
        }

        let seen: Rc<RefCell<Vec<crate::event::Modifiers>>> = Rc::new(RefCell::new(Vec::new()));
        let mut harness = HeadlessHarness::new(
            KeyRecorder { seen: seen.clone() },
            Size {
                width: 8.0,
                height: 8.0,
            },
        );
        harness.dispatch_synthetic_keystroke_cmd_shift_i();

        let got = seen.borrow();
        assert_eq!(got.len(), 1, "exactly one KeyDown dispatched");
        let expected = crate::event_translate::translate_modifiers(
            winit::keyboard::ModifiersState::SUPER | winit::keyboard::ModifiersState::SHIFT,
        );
        assert_eq!(
            got[0], expected,
            "synthetic ⌘⇧I modifiers must equal the production translation \
             for the same physical state"
        );
        assert!(got[0].cmd && got[0].shift, "concrete bits set");
        #[cfg(target_os = "macos")]
        assert!(
            got[0].accelerator,
            "macOS: a held ⌘ sets the virtual ACCELERATOR bit — the exact \
             bit the pre-fix hand-built state dropped"
        );
    }
}

#[cfg(test)]
mod recorded_callback_order_tests {
    use super::*;
    use crate::input_trace::{InputTrace, Recorder};
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    struct BatchApp {
        pending: u8,
        committed: u8,
        start: Instant,
        calls: Rc<RefCell<Vec<(String, Duration)>>>,
    }
    impl BatchApp {
        fn note(&self, label: String) {
            self.calls.borrow_mut().push((
                label,
                crate::clock::now().saturating_duration_since(self.start),
            ));
        }
    }
    impl App for BatchApp {
        fn on_event(&mut self, _: WindowId, event: &UiEvent) -> crate::event::EventResult {
            if let UiEvent::TextInput { text } = event {
                self.pending = text.parse().unwrap();
                self.note(format!("input:{}", self.pending));
            }
            crate::event::EventResult::Handled
        }
        fn about_to_wait(&mut self) -> crate::app::NextWake {
            self.committed = self.pending;
            self.note(format!("update:{}", self.committed));
            crate::app::NextWake::Idle
        }
        fn clear_color(&self, _: WindowId) -> openapp_paint::Color {
            self.note(format!("prepare:{}", self.committed));
            openapp_paint::Color::rgb(self.committed, 0, 0)
        }
        fn draw(&mut self, _: WindowId, painter: &mut dyn openapp_paint::Painter, size: Size) {
            self.note(format!("frame:{}", self.committed));
            painter.fill_rect(
                openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::ZERO,
                    size,
                },
                &openapp_paint::Paint::Solid(openapp_paint::Color::rgb(self.committed, 0, 0)),
            );
        }
    }
    fn mount() -> HeadlessHarness<BatchApp> {
        let mut h = HeadlessHarness::new(
            BatchApp {
                pending: 0,
                committed: 0,
                start: Instant::now(),
                calls: Rc::new(RefCell::new(Vec::new())),
            },
            Size {
                width: 32.0,
                height: 24.0,
            },
        );
        h.app_mut().start = h.now();
        h.app().calls.borrow_mut().clear();
        h
    }

    // SEAM-TEST-TAXONOMY: cell=InputTrace × L8; kind=mechanism-witness; mechanism=input replay must not invent update or draw callbacks between recorded events
    #[test]
    fn replay_input_only_does_not_invent_frames_or_updates() {
        let mut h = mount();
        let start = h.now();
        // The recording's own clock (w6-06a — the one clock owner), starting
        // at the harness's time.
        let recording = crate::clock_scope::ClockOwner::new();
        recording.set(start);
        let mut bytes = Vec::new();
        {
            let mut recorder = Recorder::new(
                &mut bytes,
                Size {
                    width: 32.0,
                    height: 24.0,
                },
                1.0,
            )
            .unwrap();
            recorder
                .record(&UiEvent::TextInput { text: "1".into() })
                .unwrap();
            recording.set(start + Duration::from_millis(16));
            recorder
                .record(&UiEvent::TextInput { text: "2".into() })
                .unwrap();
        }
        drop(recording);
        h.replay(&InputTrace::parse(&String::from_utf8(bytes).unwrap()).unwrap());
        assert_eq!(h.app().pending, 2);
        assert_eq!(h.app().committed, 0, "no update was recorded");
        assert_eq!(
            *h.app().calls.borrow(),
            vec![
                ("input:1".into(), Duration::ZERO),
                ("input:2".into(), Duration::from_millis(16)),
            ]
        );
        assert_eq!(h.frame_index(), 0, "no frame was recorded");
    }

    // SEAM-TEST-TAXONOMY: cell=InputTrace × L8; kind=mechanism-witness; mechanism=recorded boundaries preserve batching, callback order, timestamps and drawn model state
    #[test]
    fn replay_obeys_recorded_update_and_frame_boundaries() {
        let mut h = mount();
        let trace = InputTrace::parse("input-trace 3\nwindow 32 24 scale 1\n+0 text \"1\"\n+2000000 text \"2\"\n+3000000 update\n+1000000 prepare-frame\n+2000000 frame\n+4000000 text \"3\"\n+1000000 prepare-frame\n+1000000 frame\n+2000000 update\n").unwrap();
        h.replay(&trace);
        let expected = [
            ("input:1", 0),
            ("input:2", 2),
            ("update:2", 5),
            ("prepare:2", 6),
            ("frame:2", 8),
            ("input:3", 12),
            ("prepare:2", 13),
            ("frame:2", 14),
            ("update:3", 16),
        ];
        assert_eq!(
            *h.app().calls.borrow(),
            expected
                .map(|(s, ms)| (s.to_string(), Duration::from_millis(ms)))
                .to_vec()
        );
        assert_eq!(h.app().committed, 3);
        assert_eq!(h.frame_index(), 2);
        assert_eq!(
            h.pixel_at(10, 10),
            [2, 0, 0, 255],
            "last frame preceded the final update; replay must not invent a final draw"
        );
    }
    // SEAM-TEST-TAXONOMY: cell=InputTrace × L8; kind=mechanism-witness; mechanism=production recorder roundtrip preserves preparation without a successful draw
    #[test]
    fn recorder_replays_aborted_preparation_and_actual_draw() {
        let mut h = mount();
        let mut bytes = Vec::new();
        {
            let mut recorder = Recorder::new(
                &mut bytes,
                Size {
                    width: 32.0,
                    height: 24.0,
                },
                1.0,
            )
            .unwrap();
            let input = UiEvent::TextInput { text: "7".into() };
            recorder.record(&input).unwrap();
            h.dispatch_event(&input);
            h.step_clock(Duration::from_millis(2));
            recorder.record_prepare_frame().unwrap();
            h.app().clear_color(WindowId::MAIN); // surface acquisition fails, no draw
            h.step_clock(Duration::from_millis(3));
            recorder.record_update().unwrap();
            h.app_mut().about_to_wait();
            h.step_clock(Duration::from_millis(4));
            recorder.record_prepare_frame().unwrap();
            let color = h.app().clear_color(WindowId::MAIN);
            h.step_clock(Duration::from_millis(1));
            recorder.record_frame().unwrap();
            h.paint_one_frame_with_clear_color(Some(color));
        }
        let expected_calls = h.app().calls.borrow().clone();
        let expected_pixel = h.pixel_at(10, 10);
        let trace = InputTrace::parse(&String::from_utf8(bytes).unwrap()).unwrap();
        assert_eq!(InputTrace::parse(&trace.to_string()).unwrap(), trace);
        drop(h);
        let mut replay = mount();
        // Harness mounting chooses its own initial instant; relative timestamps must agree.
        replay.replay(&trace);
        assert_eq!(*replay.app().calls.borrow(), expected_calls);
        assert_eq!(replay.pixel_at(10, 10), expected_pixel);
        assert_eq!(replay.frame_index(), 1);
    }

    // SEAM-TEST-TAXONOMY: cell=InputTrace × L8; kind=mechanism-witness; mechanism=aborted or absent rendering never creates an implicit draw
    #[test]
    fn preparation_only_and_metadata_only_do_not_draw() {
        for operations in ["", "+0 prepare-frame\n+2000000 update\n"] {
            let mut h = mount();
            let trace = InputTrace::parse(&format!(
                "input-trace 3\nwindow 32 24 scale 1\n{operations}"
            ))
            .unwrap();
            h.replay(&trace);
            assert_eq!(h.frame_index(), 0);
            assert!(!h
                .app()
                .calls
                .borrow()
                .iter()
                .any(|(s, _)| s.starts_with("frame:")));
            assert_eq!(
                h.app().calls.borrow().len(),
                if operations.is_empty() { 0 } else { 2 }
            );
        }
    }

    // SEAM-TEST-TAXONOMY: cell=InputTrace × L8; kind=mechanism-witness; mechanism=malformed frame ordering is rejected before application callbacks run
    #[test]
    fn frame_requires_unconsumed_preparation() {
        for operations in ["+0 frame", "+0 prepare-frame\n+0 frame\n+0 frame"] {
            let error = InputTrace::parse(&format!(
                "input-trace 3\nwindow 32 24 scale 1\n{operations}\n"
            ))
            .unwrap_err();
            assert!(error.contains("frame requires prepare-frame"), "{error}");
        }
    }
}

impl<A: crate::query::QueryableApp> HeadlessHarness<A> {
    /// Query exactly this harness's receiving window through its widget runtime.
    pub fn find(&self, query: crate::query::Query<'_>) -> crate::query::QueryMatches {
        self.enter_clock();
        self.app.query(self.primary, query).into()
    }
}
