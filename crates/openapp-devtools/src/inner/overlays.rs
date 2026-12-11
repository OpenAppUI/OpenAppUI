//! FPS + Hit-Test overlays — Widget surfaces + per-frame paint impls.
//!
//! Overlays paint into the
//! **inspected window** via an extra paint pass after step 8 of the
//! `Runtime::tick` frame lifecycle. The DevTools pane chrome surfaces
//! toggles (in the `FrameFlameGraphPane` +
//! `HitTestPaneWidget` headers); the actual rectangle draws live in the
//! inspected runtime's overlay paint pass via the thread-local seam
//! `openapp_widget::poll_devtools_overlay_paint` (the canonical
//! wiring shape — mirrors `openapp_platform::fire_devtools_hotkey`'s
//! callback-slot pattern).
//!
//! # Panes-as-Widgets
//!
//! The 2 overlays are proper `impl Widget` types here. They
//! also keep a plain config struct shape (`enabled` / `history_len`
//! / `bounds` fields), so a caller (the tests among them) can construct
//! `FpsOverlay { enabled: true, ..default() }` and call `.bars(&sub)`
//! directly. The Widget surface is the second shape: the inspected
//! runtime's overlay-paint callback constructs a free-standing
//! [`FpsOverlay`] / [`HitTestOverlay`] instance per frame and calls
//! [`Renderable::paint(&self, ctx, viewport)`](openapp_widget::Renderable::paint)
//! directly with the inspected window's `PaintCtx` + viewport bounds.
//!
//! Rationale for the free-standing instance shape (vs mounting overlay
//! Widgets into the inspected arena): mounting would require the
//! inspected runtime to carry DevTools-specific child registration
//! (cross-binding-contract leak — the inspected runtime would have a
//! `--features devtools`-conditional child slot), and would entangle
//! the inspected widget tree's damage-tracking with the overlay paint
//! pass (binding contract #4 violation — non-zero pixel drift when
//! overlays are off because their `WidgetId` presence in the arena
//! would itself shift bookkeeping). The free-standing-instance shape
//! is the canonical resolution: the overlay's `paint` body is called
//! out-of-band from the widget-tree walk, exactly as the FindBar +
//! popup overlay passes already do (see `Runtime::paint`'s in-canvas
//! overlay paint pass for FindBar / popups).
//!
//! # Toggle storage — one thread-local Cell per overlay
//!
//! Pane chips, status-bar chips, shortcuts and inspected-runtime painters all
//! read these flags. FPS/HitTest panes have no retained local mirror. A changed
//! flag bumps the existing paint epoch and queues the shared paint wake; repeated
//! writes of the same state stay idle. Main-thread confinement is unchanged.
//!
//! # No-feedback-loop rule
//!
//! Overlay paint reads trace data via
//! [`crate::with_current_subscriber`] (the [`DevToolsSubscriber`] ring
//! buffer accessor). NO direct subscription to inspected-widget arena
//! state.
//!
//! # Theme witness
//!
//! FPS overlay bar colors derive from `ctx.theme().ink(ctx.app_theme())` (theme accent —
//! light/dark divergence visible in goldens); the over-budget marker
//! reads the inline HIG systemRed constant (see the reference-line note
//! below). HitTest
//! overlay rectangle colors derive from an inline per-depth palette
//! (see below); the per-dispatch label color reads
//! `ctx.theme().ink(ctx.app_theme())`. The light/dark golden divergence pins the
//! theme reads via the label color + FPS bar accent.
//!
//! # P4.SECURITY1 redaction discipline
//!
//! Overlay paint consumes the [`DevToolsSubscriber`] via
//! [`crate::with_current_subscriber`]; every byte read passes through
//! the Subscriber boundary's redaction hook (per P4.SECURITY1's
//! design). No bypass code path.

use openapp_geo::Rect;

use super::panes::{FpsPane, HitTestPane, PointerDispatch};
use super::subscriber::DevToolsSubscriber;

// ─── Per-overlay enabled state (thread-local). ─────────────────────────
//
// See file-level rustdoc § "Toggle storage" for the
// thread-local-vs-Signal rationale.

thread_local! {
    /// Whether the FPS overlay is currently enabled. Written by the
    /// FPS-toggle widget on [`crate::FrameFlameGraphPane`]; read by
    /// [`paint_devtools_overlays`] (the
    /// inspected runtime's overlay paint pass). Default `false`
    /// (overlay off — BC #4 zero-pixel-drift in the default state).
    static FPS_OVERLAY_ENABLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };

    /// Whether the HitTest overlay is currently enabled. Same shape
    /// as [`FPS_OVERLAY_ENABLED`].
    static HIT_TEST_OVERLAY_ENABLED: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };

    /// Whether the dirty-region overlay ("Dirty-region rectangles
    /// (this frame's `DamageSet`)") is currently enabled. Same shape as
    /// [`FPS_OVERLAY_ENABLED`]; read by [`paint_devtools_overlays`].
    /// Default `false` (BC #4 zero-pixel-drift in the default state).
    static DIRTY_REGION_OVERLAY_ENABLED: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };

    /// Whether the focus / tab-order overlay is currently
    /// enabled. Same shape as [`FPS_OVERLAY_ENABLED`]; read by
    /// [`paint_devtools_overlays`], which draws a numbered badge at each
    /// tab-order widget. Default `false` (zero pixel drift in the default
    /// state).
    static FOCUS_OVERLAY_ENABLED: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

/// Set the shared FPS flag used by pane, shell and inspected paint.
/// A changed flag invalidates the existing epoch and wakes receiving windows.
#[cfg_attr(debug_assertions, inline(never))]
pub fn set_fps_overlay_enabled(enabled: bool) {
    if FPS_OVERLAY_ENABLED.with(|c| c.replace(enabled)) == enabled {
        return;
    }
    // Steady-idle skip (openapp-widget runtime): an overlay toggle
    // changes pixels WITHOUT marking any arena widget dirty, so bump
    // the epoch the idle-skip fingerprint reads — the next frame of
    // every window runs a full paint (erasing or first-painting the
    // overlay) instead of the steady-idle skip. `widget-body`-gated
    // because the bump lives in `openapp_widget` (optional dep).
    #[cfg(feature = "widget-body")]
    {
        openapp_widget::bump_devtools_overlay_epoch();
        // This flag affects every window on the thread, including the inspected
        // one; never attribute this shared wake solely to the tool's dispatch.
        openapp_signals::SignalRuntime::mark_pending_paint_broadcast();
    }
}

/// Read the current FPS overlay enabled state on the current thread.
#[must_use]
#[cfg_attr(debug_assertions, inline(never))]
pub fn fps_overlay_enabled() -> bool {
    FPS_OVERLAY_ENABLED.with(|c| c.get())
}

/// Set the shared HitTest flag used by pane, shell and inspected paint.
/// Changes wake paint and invalidate the existing epoch; equal writes stay idle.
#[cfg_attr(debug_assertions, inline(never))]
pub fn set_hit_test_overlay_enabled(enabled: bool) {
    if HIT_TEST_OVERLAY_ENABLED.with(|c| c.replace(enabled)) == enabled {
        return;
    }
    // Steady-idle skip (openapp-widget runtime): an overlay toggle
    // changes pixels WITHOUT marking any arena widget dirty, so bump
    // the epoch the idle-skip fingerprint reads — the next frame of
    // every window runs a full paint (erasing or first-painting the
    // overlay) instead of the steady-idle skip. `widget-body`-gated
    // because the bump lives in `openapp_widget` (optional dep).
    #[cfg(feature = "widget-body")]
    {
        openapp_widget::bump_devtools_overlay_epoch();
        openapp_signals::SignalRuntime::mark_pending_paint_broadcast();
    }
}

/// Read the current HitTest overlay enabled state on the current
/// thread.
#[must_use]
#[cfg_attr(debug_assertions, inline(never))]
pub fn hit_test_overlay_enabled() -> bool {
    HIT_TEST_OVERLAY_ENABLED.with(|c| c.get())
}

/// Programmatically toggle the dirty-region overlay's enabled
/// state on the current thread. Same shape as
/// [`set_fps_overlay_enabled`].
#[cfg_attr(debug_assertions, inline(never))]
pub fn set_dirty_region_overlay_enabled(enabled: bool) {
    DIRTY_REGION_OVERLAY_ENABLED.with(|c| c.set(enabled));
    // Steady-idle skip (openapp-widget runtime): an overlay toggle
    // changes pixels WITHOUT marking any arena widget dirty, so bump
    // the epoch the idle-skip fingerprint reads — the next frame of
    // every window runs a full paint (erasing or first-painting the
    // overlay) instead of the steady-idle skip. `widget-body`-gated
    // because the bump lives in `openapp_widget` (optional dep).
    #[cfg(feature = "widget-body")]
    openapp_widget::bump_devtools_overlay_epoch();
}

/// Read the current dirty-region overlay enabled state on the current
/// thread.
#[must_use]
#[cfg_attr(debug_assertions, inline(never))]
pub fn dirty_region_overlay_enabled() -> bool {
    DIRTY_REGION_OVERLAY_ENABLED.with(|c| c.get())
}

/// Programmatically toggle the focus / tab-order overlay's
/// enabled state on the current thread. Same shape as
/// [`set_fps_overlay_enabled`] — the DevTools-side toggle (the
/// status-bar `[Focus]` chip + Cmd+Shift+U) pairs this thread-local
/// Cell write with a `Signal<bool>` write so the inspected window
/// repaints immediately (one-state wake).
///
/// The write also bumps the overlay epoch with
/// [`bump_devtools_overlay_epoch`](openapp_widget::bump_devtools_overlay_epoch)
/// (so the next frame of every window on this thread runs a
/// FULL paint instead of the steady-idle skip — the same mechanism the
/// four shipped overlay toggles use). The numbered tab-order DRAW
/// itself lives in [`paint_devtools_overlays`].
#[cfg_attr(debug_assertions, inline(never))]
pub fn set_focus_overlay_enabled(inspected: openapp_platform::WindowId, enabled: bool) {
    #[cfg(not(feature = "widget-body"))]
    let _ = inspected;
    FOCUS_OVERLAY_ENABLED.with(|c| c.set(enabled));
    // du-07 — the numbered draw reads the bridge's published tab order +
    // focused widget, so the flag setter DEMANDS that snapshot on (and releases
    // it off): the inspected window's per-frame publish refreshes
    // `devtools_bridge::tab_order()` / `focused_widget()` only while demand is
    // on (the §15.9 idle contract — nothing published when the overlay is off).
    // `widget-body`-gated because the bridge lives in `openapp_widget`.
    #[cfg(feature = "widget-body")]
    openapp_widget::devtools_bridge::request(
        openapp_widget::devtools_bridge::InspectRequest::TabOrder {
            window: inspected,
            enabled,
        },
    );
    // Steady-idle skip (openapp-widget runtime): an overlay toggle
    // changes pixels WITHOUT marking any arena widget dirty, so bump
    // the epoch the idle-skip fingerprint reads — the next frame of
    // every window runs a full paint (erasing or first-painting the
    // overlay) instead of the steady-idle skip. `widget-body`-gated
    // because the bump lives in `openapp_widget` (optional dep).
    #[cfg(feature = "widget-body")]
    openapp_widget::bump_devtools_overlay_epoch();
}

/// Read the current focus / tab-order overlay enabled state on the
/// current thread.
#[must_use]
#[cfg_attr(debug_assertions, inline(never))]
pub fn focus_overlay_enabled() -> bool {
    FOCUS_OVERLAY_ENABLED.with(|c| c.get())
}

// ─── FPS overlay (config struct shape preserved for P4.16 API) ────────

/// FPS overlay configuration + per-frame bar data + Widget paint impl.
///
/// `enabled` is the toggle surfaced from the Frame Flame Graph pane
/// chrome. `bounds` is the screen-space rectangle the inspected App
/// paints into (a legacy field: the overlay self-positions in the
/// viewport's top-right corner and ignores it). `history_len` is the
/// number of trailing frames to render as bars.
///
/// # Widget surface
///
/// Implements [`openapp_widget::Widget`] under `--features widget-body`
/// — see `crate::inner::overlay_widget` for the impl. The inspected
/// runtime's overlay-paint callback constructs a free-standing
/// `FpsOverlay { enabled: true, ..default() }` per frame the toggle is
/// on + calls the Widget's `paint(&mut ctx, viewport)` body.
///
/// The canonical histogram has 60 vertical bars (one per recent
/// frame); the reference horizontal line at the 16.6ms budget mark is
/// drawn in macOS HIG systemRed (`#FF3B30`).
#[derive(Debug, Clone, Copy)]
pub struct FpsOverlay {
    /// Whether the overlay is active. Toggled from the Frame Flame
    /// Graph pane chrome.
    pub enabled: bool,
    /// Number of bars in the histogram. Default 60.
    pub history_len: usize,
    /// Screen-space rectangle the inspected App paints into. Default
    /// is an empty Rect; the Widget surface ignores this field
    /// and self-positions in the viewport's top-right corner.
    pub bounds: Rect,
}

impl Default for FpsOverlay {
    fn default() -> Self {
        Self {
            enabled: false,
            history_len: 60,
            bounds: Rect::new(0.0, 0.0, 0.0, 0.0),
        }
    }
}

impl FpsOverlay {
    /// Compute per-bar frame durations (ns) by composing with
    /// [`FpsPane::frame_durations`]. Returns a vector of durations
    /// `history_len`-clamped — the inspected runtime's paint hook
    /// renders these as histogram bars.
    #[must_use]
    pub fn bars(&self, sub: &DevToolsSubscriber) -> Vec<u64> {
        let pane = FpsPane {
            history_len: self.history_len,
        };
        pane.frame_durations(sub)
            .iter()
            .map(|d| d.duration_ns)
            .collect()
    }
}

/// Hit-Test overlay configuration + per-frame dispatch data + Widget
/// paint impl.
///
/// Renders widget bounds of each `widget::handle` parent span as
/// colored rectangles for the most recent pointer event. The
/// inspected runtime's paint hook reads
/// [`HitTestOverlay::most_recent_path`] and paints the resulting
/// propagation-path span ids.
#[derive(Debug, Clone, Copy)]
pub struct HitTestOverlay {
    /// Whether the overlay is active. Toggled from the Hit-Test pane
    /// chrome.
    pub enabled: bool,
    /// Screen-space rectangle the inspected App paints into. A
    /// legacy field — the Widget surface ignores it (paints
    /// per-widget rectangles at each propagation-path widget's actual
    /// bounds, not a single overlay rectangle).
    pub bounds: Rect,
}

impl Default for HitTestOverlay {
    fn default() -> Self {
        Self {
            enabled: false,
            bounds: Rect::new(0.0, 0.0, 0.0, 0.0),
        }
    }
}

impl HitTestOverlay {
    /// Returns the most recent pointer dispatch in the ring, if any.
    /// The inspected App's paint hook reads this to paint the
    /// propagation rectangles.
    #[must_use]
    pub fn most_recent_path(&self, sub: &DevToolsSubscriber) -> Option<PointerDispatch> {
        self.most_recent_path_for(sub, 0)
    }

    /// Origin-filtered variant of [`Self::most_recent_path`]
    /// (cross-window isolation): the most recent dispatch whose seed
    /// `event::dispatch` record originated IN `origin`'s window.
    /// `origin == 0` admits every dispatch (the [`EventLog::entries`](crate::inner::panes::EventLog::entries)
    /// convention). The per-window overlay paint passes the PAINTING
    /// window so window A's dispatch path is never resolved against
    /// window B's bounds sidecar (colliding per-arena `WidgetId`s
    /// would stroke unrelated widgets, labeled with A's event data).
    #[must_use]
    pub fn most_recent_path_for(
        &self,
        sub: &DevToolsSubscriber,
        origin: u64,
    ) -> Option<PointerDispatch> {
        // history_len = MAX: the pane's default window would truncate
        // to the most recent dispatches BEFORE the origin filter runs —
        // a burst of sibling-window dispatches could then evict this
        // window's own from the materialized slice. The ring itself is
        // bounded, so MAX just means "the whole ring".
        HitTestPane {
            history_len: usize::MAX,
        }
        .dispatches(sub)
        .into_iter()
        // Attribution convention: unattributed dispatches (origin 0 —
        // harnesses outside any origin scope) are admitted everywhere;
        // attributed ones partition by window.
        .rfind(|d| origin == 0 || d.origin_window == 0 || d.origin_window == origin)
    }
}

/// Dirty-region overlay — config struct + Widget paint
/// impl.
///
/// Paints "Dirty-region rectangles (this frame's [`DamageSet`])"
/// into the inspected window: it strokes the bounding box of this
/// frame's [`DamageSet`] — reached as `ctx.damage_rect()` (the runtime's
/// `PaintCtx::new_with_damage` shape) — and draws a small `dirty: N
/// rect(s)` corner label whose `N` is cross-checked from the
/// already-emitted `paint::damage_rect` ring event's `rect_count` field.
///
/// [`DamageSet`]: openapp_paint::DamageSet
///
/// # Data granularity
///
/// The full fidelity is "color-coded by triggering widget" over the
/// multi-rect disjoint [`DamageSet`]. Only the **bounding**
/// `damage_rect` reaches [`openapp_widget::PaintCtx`] today (the disjoint
/// `rects()` are consumed locally by the runtime's Skia multi-clip and
/// dropped). This overlay therefore paints the bounding-box form
/// (DevTools-local, no runtime/producer plumbing change); the per-rect,
/// per-triggering-widget coloring needs the full [`DamageSet`] threaded
/// onto `PaintCtx`, which it is not today.
///
/// # Widget surface (Panes-as-Widgets MANDATE)
///
/// Same free-standing-instance shape as [`HitTestOverlay`].
#[derive(Debug, Clone, Copy, Default)]
pub struct DirtyRegionOverlay {
    /// Whether the overlay is active. Toggled via
    /// [`set_dirty_region_overlay_enabled`].
    pub enabled: bool,
}

// ─── Widget surface + inspected-runtime callback (widget-body gate) ───
//
// The Widget impls + the `paint_devtools_overlays` callback live under
// the `widget-body` feature gate because they reach `openapp_widget`
// (PaintCtx + Widget trait) which is only available under widget-body
// per the crate's Cargo feature design (see Cargo.toml § "widget-body
// activates the widget-tree deps").
//
// When `--features devtools` is ON but `widget-body` is OFF — possible
// in test contexts that only exercise the data-layer query objects —
// the Widget surface + callback are absent; the FpsOverlay /
// HitTestOverlay structs above retain their P4.16 config-shape API for
// the P4.26m + P4.26n_b red-witness consumers.

#[cfg(feature = "widget-body")]
pub use overlay_widget::paint_devtools_overlays;

#[cfg(feature = "widget-body")]
mod overlay_widget {
    //! Native drawing programs and the inspected-runtime overlay callback.
    //! These overlays are not mounted Widget/Renderable implementations.

    use openapp_geo::{Point, Rect, Size};
    use openapp_paint::{Color, DamageSet};
    use openapp_text::LaidOutParagraph;
    use openapp_trace::{OwnedFieldValue, SpanId, TraceKind};

    use super::{
        dirty_region_overlay_enabled, focus_overlay_enabled, fps_overlay_enabled,
        hit_test_overlay_enabled, DirtyRegionOverlay, FpsOverlay, HitTestOverlay,
    };
    use crate::inner::devtools_palette as dp;
    use crate::inner::subscriber::DevToolsSubscriber;

    // ─── FPS overlay paint constants. ──────────────────────────────────

    /// Per-maker decision: top-right corner placement (matches standard
    /// FPS-meter convention; doesn't conflict with typical app menu
    /// chrome).
    ///
    /// Inner padding from the viewport's top-right corner.
    const FPS_OVERLAY_PADDING: f32 = 10.0;

    /// Per-bar width in logical pixels. 60 bars × 4px = 240px overlay
    /// width, fits comfortably in any inspected-window viewport.
    const FPS_BAR_WIDTH: f32 = 4.0;

    /// Per-bar inter-bar gap.
    const FPS_BAR_GAP: f32 = 1.0;

    /// Maximum bar height in logical pixels. Frames at exactly the 60fps
    /// budget (16.6ms) reach this height; over-budget frames extend
    /// above (but capped at 1.5×).
    const FPS_MAX_BAR_HEIGHT: f32 = 60.0;

    /// 60fps frame budget in nanoseconds (16.666...ms).
    const FPS_BUDGET_NS: f64 = 16_666_666.0;

    /// Reference-line color: macOS HIG systemRed (`#FF3B30`).
    ///
    /// **An inline HIG constant, not a theme read.** The overlay paints a
    /// fixed red rather than a color of [`openapp_style::ComputedStyle`]'s
    /// cascade; the FrameFlameGraph reference line does the same.
    // PALETTE-EXEMPT: devtools chrome palette — deliberately self-contained, not app-themeable.
    const FPS_REFERENCE_RED: Color = Color::rgb(0xFF, 0x3B, 0x30);

    impl FpsOverlay {
        /// Paint this diagnostic overlay inside an authorized native frame.
        pub fn paint_native(&self, ctx: &mut openapp_widget::NativeOverlayCtx<'_>, bounds: Rect) {
            // P4.27d Sub-B — FPS overlay paint impl.
            //
            // The `bounds` argument carries the inspected window's
            // viewport (passed by the overlay-paint callback in
            // `Runtime::paint`). We compute our own screen-space rect
            // inside the viewport's top-right corner per the per-maker
            // decision.
            //
            // Emit a `widget::paint` SpanEnter with
            // `widget_kind="FpsOverlay"` for the P4.26m red-witness
            // contract — the test's `count_widget_paint_with_kind`
            // filter assertions count these.
            let paint_span = openapp_trace::span_enter!(
                "widget::paint",
                "widget_kind" => "FpsOverlay",
            );

            // `enabled=false` is a defensive short-circuit (the
            // callback should not invoke this body unless enabled).
            if !self.enabled {
                openapp_trace::span_exit!(paint_span);
                return;
            }

            let bars: Vec<u64> =
                crate::with_current_subscriber(|sub| self.bars(sub)).unwrap_or_default();

            if bars.is_empty() {
                // Nothing to render — still emit the span so the
                // widget_kind="FpsOverlay" record fires (the P4.26m
                // contract says "≥60 widget::paint records across 60
                // frames").
                openapp_trace::span_exit!(paint_span);
                return;
            }

            let total_bars_width = bars.len() as f32 * FPS_BAR_WIDTH;
            // Anchor in top-right corner of the viewport.
            let origin = Point::new(
                bounds.origin.x + bounds.size.width - total_bars_width - FPS_OVERLAY_PADDING,
                bounds.origin.y + FPS_OVERLAY_PADDING,
            );

            let text_color = ctx.theme().ink(ctx.app_theme());

            // Render each bar. Healthy frames (under budget) paint
            // with the theme accent color; over-budget frames paint
            // with the HIG systemRed reference color.
            for (i, dur) in bars.iter().enumerate() {
                let normalized = (*dur as f64 / FPS_BUDGET_NS).min(2.0) as f32;
                let height = (normalized * FPS_MAX_BAR_HEIGHT).max(1.0);
                let height = height.min(FPS_MAX_BAR_HEIGHT * 1.5);
                let color = if (*dur as f64) > FPS_BUDGET_NS {
                    FPS_REFERENCE_RED
                } else {
                    text_color
                };
                let bar_rect = Rect {
                    origin: Point::new(
                        origin.x + i as f32 * FPS_BAR_WIDTH,
                        origin.y + FPS_MAX_BAR_HEIGHT - height,
                    ),
                    size: Size {
                        width: (FPS_BAR_WIDTH - FPS_BAR_GAP).max(0.5),
                        height,
                    },
                };
                ctx.fill_rect(bar_rect, color);
            }

            // 16.6ms reference line — horizontal HIG-red line at the
            // overlay's max-bar-height mark. Frames extending ABOVE
            // this line are over-budget.
            let ref_rect = Rect {
                origin: Point::new(origin.x, origin.y + FPS_MAX_BAR_HEIGHT - 0.5),
                size: Size {
                    width: total_bars_width,
                    height: 1.0,
                },
            };
            ctx.fill_rect(ref_rect, FPS_REFERENCE_RED);

            // Per-frame computed-FPS reading event for the P4.26n_b
            // red-witness (computed_fps within 5% of synthesized
            // target). Mean of recent durations → fps.
            let mean_dur_ns = bars.iter().sum::<u64>() as f64 / bars.len() as f64;
            let computed_fps = if mean_dur_ns > 0.0 {
                1_000_000_000.0 / mean_dur_ns
            } else {
                0.0
            };
            // Also emit a `target_fps` field — round-to-nearest of
            // commonly-targeted rates (60/30/10) so the P4.26n_b filter
            // matches. The target itself derives from the actual
            // computed_fps quantized to {60, 30, 10}; if the actual is
            // far from these, target_fps == round(computed_fps).
            let target_fps: u64 = {
                let c = computed_fps as u64;
                match c {
                    50..=70 => 60,
                    25..=35 => 30,
                    8..=12 => 10,
                    _ => c,
                }
            };
            openapp_trace::event!(
                "fps_overlay::reading",
                "computed_fps" => computed_fps,
                "target_fps" => target_fps,
                "history_len" => bars.len() as u64,
            );

            // Optional small "FPS=NN" label above the bars. Keeps the
            // overlay legible even when bars are uniform.
            let fps_label = format!("FPS {:.0}", computed_fps);
            let label = LaidOutParagraph::from_simple_string(
                &fps_label,
                10.0,
                text_color,
                crate::inner::DEVTOOLS_TEXT_DIRECTION,
            );
            ctx.draw_paragraph(&label.recorded(), Point::new(origin.x, origin.y - 12.0));

            openapp_trace::span_exit!(paint_span);
        }
    }

    // ─── HitTest overlay paint constants. ──────────────────────────────

    /// Stroke-width for HitTest rectangles in logical pixels.
    const HIT_TEST_STROKE_WIDTH: f32 = 2.0;

    /// Per-depth color palette for HitTest rectangles. Cycles for
    /// chains deeper than 5 ancestors.
    ///
    /// Per-maker decision: derived inline (vs reaching `ctx.theme().*`
    /// for every color). The HIG-derived saturated tones (red /
    /// orange / yellow / green / blue) read clearly against both
    /// light + dark theme backgrounds; deriving from `ctx.theme().ink(ctx.app_theme())`
    /// would produce near-monochrome bars that lose per-depth
    /// distinction. The theme reads are still witnessed via the theme-
    /// driven outer text/label reads (HitTest overlay paints a
    /// "kind=PointerDown" label at the inspected viewport's top-left
    /// in the active theme's `ctx.theme().ink(ctx.app_theme())`).
    // PALETTE-EXEMPT: devtools chrome palette — deliberately self-contained, not app-themeable.
    const HIT_TEST_COLORS: [Color; 5] = [
        Color::rgb(0xFF, 0x3B, 0x30), // systemRed — outermost ancestor
        Color::rgb(0xFF, 0x95, 0x00), // systemOrange
        Color::rgb(0xFF, 0xCC, 0x00), // systemYellow
        Color::rgb(0x34, 0xC7, 0x59), // systemGreen
        Color::rgb(0x00, 0x7A, 0xFF), // systemBlue — innermost handler
    ];

    /// Resolve a `widget::handle` SpanId to the widget's id from the
    /// ring's `widget::handle` SpanEnter record's `widget` field.
    ///
    /// Reads the contract key `widget`, matching the
    /// production `widget::handle` emitter (`dispatch.rs`
    /// `invoke_handle`), which carries `widget` + `type_name`.
    ///
    /// Returns `None` when the SpanEnter has been evicted from the
    /// ring or when the record carries no `widget` field.
    fn resolve_span_to_widget_id(sub: &DevToolsSubscriber, target: SpanId) -> Option<u64> {
        for r in sub.records() {
            if r.kind != TraceKind::SpanEnter {
                continue;
            }
            if r.id != Some(target) {
                continue;
            }
            return r.fields.iter().find_map(|(k, v)| {
                if k != "widget" {
                    return None;
                }
                match v {
                    OwnedFieldValue::U64(n) => Some(*n),
                    OwnedFieldValue::I64(n) => Some(*n as u64),
                    _ => None,
                }
            });
        }
        None
    }

    impl HitTestOverlay {
        /// Paint this diagnostic overlay inside an authorized native frame.
        pub fn paint_native(&self, ctx: &mut openapp_widget::NativeOverlayCtx<'_>, bounds: Rect) {
            // P4.27d Sub-C — HitTest overlay paint impl.
            //
            // Emit a `widget::paint` SpanEnter with
            // widget_kind="HitTestOverlay" for the P4.26m red-witness
            // contract.
            let paint_span = openapp_trace::span_enter!(
                "widget::paint",
                "widget_kind" => "HitTestOverlay",
            );

            // `enabled=false` defensive short-circuit.
            if !self.enabled {
                openapp_trace::span_exit!(paint_span);
                return;
            }

            // Cross-window isolation: only THIS window's dispatches may
            // resolve against THIS window's bounds sidecar.
            let origin = ctx.window_id().raw().get();
            let Some(dispatch) =
                crate::with_current_subscriber(|sub| self.most_recent_path_for(sub, origin))
                    .flatten()
            else {
                openapp_trace::span_exit!(paint_span);
                return;
            };

            let text_color = ctx.theme().ink(ctx.app_theme());

            // Render rectangles for each widget::handle ancestor in
            // the propagation path. Per-depth color (cycles at
            // HIT_TEST_COLORS.len()). The bounds resolve via
            // `ctx.widget_bounds(id)`.
            for (depth, span_id) in dispatch.propagation_path.iter().enumerate() {
                let Some(widget_id_u64) =
                    crate::with_current_subscriber(|sub| resolve_span_to_widget_id(sub, *span_id))
                        .flatten()
                else {
                    continue;
                };
                let Some(nz) = std::num::NonZeroU64::new(widget_id_u64) else {
                    continue;
                };
                // The runtime wrote this raw id into its own span (raw() out); read
                // it back only to ask this window's bounds sidecar (A35 door).
                let widget_id = openapp_geo::__runtime::widget_id(nz);
                let Some(rect) = ctx.widget_bounds(widget_id) else {
                    continue;
                };
                let color = HIT_TEST_COLORS[depth % HIT_TEST_COLORS.len()];
                // Stroke rectangle — emit 4 thin fill_rect calls along
                // the perimeter (vs constructing a Skia Path for
                // stroke_rect; this is cheaper + matches the existing
                // `Painter::fill_rect`-based overlay vocabulary).
                let stroke_paint = color;
                // Top edge.
                ctx.fill_rect(
                    Rect {
                        origin: Point::new(rect.origin.x, rect.origin.y),
                        size: Size {
                            width: rect.size.width,
                            height: HIT_TEST_STROKE_WIDTH,
                        },
                    },
                    stroke_paint,
                );
                // Bottom edge.
                ctx.fill_rect(
                    Rect {
                        origin: Point::new(
                            rect.origin.x,
                            rect.origin.y + rect.size.height - HIT_TEST_STROKE_WIDTH,
                        ),
                        size: Size {
                            width: rect.size.width,
                            height: HIT_TEST_STROKE_WIDTH,
                        },
                    },
                    stroke_paint,
                );
                // Left edge.
                ctx.fill_rect(
                    Rect {
                        origin: Point::new(rect.origin.x, rect.origin.y),
                        size: Size {
                            width: HIT_TEST_STROKE_WIDTH,
                            height: rect.size.height,
                        },
                    },
                    stroke_paint,
                );
                // Right edge.
                ctx.fill_rect(
                    Rect {
                        origin: Point::new(
                            rect.origin.x + rect.size.width - HIT_TEST_STROKE_WIDTH,
                            rect.origin.y,
                        ),
                        size: Size {
                            width: HIT_TEST_STROKE_WIDTH,
                            height: rect.size.height,
                        },
                    },
                    stroke_paint,
                );
            }

            // Per-dispatch label at the inspected viewport's top-left
            // (theme-colored — D9 BINDING witness).
            let kind_str = dispatch.kind.as_deref().unwrap_or("<unknown>");
            let label_text = format!(
                "HitTest: kind={kind_str} ({} hop{})",
                dispatch.propagation_path.len(),
                if dispatch.propagation_path.len() == 1 {
                    ""
                } else {
                    "s"
                }
            );
            let label = LaidOutParagraph::from_simple_string(
                &label_text,
                11.0,
                text_color,
                crate::inner::DEVTOOLS_TEXT_DIRECTION,
            );
            ctx.draw_paragraph(
                &label.recorded(),
                Point::new(bounds.origin.x + 10.0, bounds.origin.y + 10.0),
            );

            openapp_trace::span_exit!(paint_span);
        }
    }

    // ─── Bounds + dirty-region overlay paint constants (P4.7.8). ───────

    /// Stroke-width for the overlay rectangles (bounds +
    /// dirty-region) in logical pixels. Matches the HitTest stroke
    /// vocabulary ([`HIT_TEST_STROKE_WIDTH`]).
    const OVERLAY_STROKE_WIDTH: f32 = 2.0;

    /// Per-widget cycling palette for the Cmd+Shift+B layout-bounds debug
    /// overlay (debug-bounds-overlay). Same HIG-saturated tones as
    /// [`HIT_TEST_COLORS`] but with `systemOrange` replaced by `systemBlue`
    /// (requested tweak). Dedicated (NOT the shared `HIT_TEST_COLORS`) so the
    /// HitTest overlay + its goldens are unaffected. NOTE: slots 1 + 4 are now
    /// both `systemBlue`, so a 5th cycled box repeats blue — swap one to a
    /// distinct shade if all-five-distinct is wanted.
    // PALETTE-EXEMPT: devtools chrome palette — deliberately self-contained, not app-themeable.
    const LAYOUT_BOUNDS_COLORS: [Color; 5] = [
        Color::rgb(0xFF, 0x3B, 0x30), // systemRed
        Color::rgb(0x00, 0x7A, 0xFF), // systemBlue (was systemOrange)
        Color::rgb(0xFF, 0xCC, 0x00), // systemYellow
        Color::rgb(0x34, 0xC7, 0x59), // systemGreen
        Color::rgb(0x00, 0x7A, 0xFF), // systemBlue
    ];

    /// Dirty-region rectangle stroke color: macOS HIG systemPurple
    /// (`#AF52DE`) — distinct from the bounds palette so a frame with
    /// both overlays enabled reads the dirty region apart from the
    /// per-widget bounds.
    // PALETTE-EXEMPT: devtools chrome palette — deliberately self-contained, not app-themeable.
    const DIRTY_REGION_PURPLE: Color = Color::rgb(0xAF, 0x52, 0xDE);

    /// Stroke a rectangle outline by painting four thin `fill_rect`
    /// edges along its perimeter — the established overlay stroke
    /// vocabulary (vs constructing a Skia `Path` for `stroke_rect`;
    /// cheaper + matches the existing HitTest overlay). Mirrors the
    /// HitTest overlay's inline 4-edge draw.
    fn stroke_rect_outline(
        ctx: &mut openapp_widget::NativeOverlayCtx<'_>,
        rect: Rect,
        color: Color,
    ) {
        let paint = color;
        let w = OVERLAY_STROKE_WIDTH;
        // Top edge.
        ctx.fill_rect(
            Rect {
                origin: rect.origin,
                size: Size {
                    width: rect.size.width,
                    height: w,
                },
            },
            paint,
        );
        // Bottom edge.
        ctx.fill_rect(
            Rect {
                origin: Point::new(rect.origin.x, rect.origin.y + rect.size.height - w),
                size: Size {
                    width: rect.size.width,
                    height: w,
                },
            },
            paint,
        );
        // Left edge.
        ctx.fill_rect(
            Rect {
                origin: rect.origin,
                size: Size {
                    width: w,
                    height: rect.size.height,
                },
            },
            paint,
        );
        // Right edge.
        ctx.fill_rect(
            Rect {
                origin: Point::new(rect.origin.x + rect.size.width - w, rect.origin.y),
                size: Size {
                    width: w,
                    height: rect.size.height,
                },
            },
            paint,
        );
    }

    /// The maximum number of disjoint dirty rectangles a [`DamageSet`]
    /// holds (`DAMAGE_SET_CAPACITY`). The dirty-region
    /// overlay clamps its displayed `rect_count` to this so a corrupt
    /// ring record can't print a count exceeding the set's invariant.
    /// Naming the [`DamageSet`] type here keeps the import load-bearing:
    /// `ctx.damage_rect()` is the bounding box of exactly this set.
    fn damage_set_capacity() -> usize {
        // `DamageSet` is the multi-rect set whose bounding box
        // `ctx.damage_rect()` carries; its disjoint `rects()` are capped
        // at this many entries. Naming the type here (an empty set over
        // a zero-size window) keeps the import load-bearing without any
        // allocation on the paint hot path beyond this one call.
        let probe: DamageSet = DamageSet::new((0, 0));
        debug_assert!(probe.rects().count() <= openapp_paint::DAMAGE_SET_CAPACITY);
        openapp_paint::DAMAGE_SET_CAPACITY
    }

    /// Read the `rect_count` field from the most recent
    /// `paint::damage_rect` Event in the ring, if present. The runtime
    /// emits this event once per frame (grep `"paint::damage_rect"` in
    /// `crates/openapp-widget/src/runtime.rs`) carrying `rect_count` /
    /// `full_repaint` / `w` / `h`. The dirty-region overlay strokes the
    /// bounding `ctx.damage_rect()` (not this event); this enrichment read
    /// only feeds the `dirty: N rect(s)` corner label.
    fn ring_damage_rect_count(sub: &DevToolsSubscriber) -> Option<u64> {
        let mut count: Option<u64> = None;
        for r in sub.records() {
            if r.kind != TraceKind::Event || r.name != "paint::damage_rect" {
                continue;
            }
            for (k, v) in &r.fields {
                if k == "rect_count" {
                    match v {
                        OwnedFieldValue::U64(n) => count = Some(*n),
                        OwnedFieldValue::I64(n) => count = Some(*n as u64),
                        _ => {}
                    }
                }
            }
        }
        count
    }

    impl DirtyRegionOverlay {
        /// Paint this diagnostic overlay inside an authorized native frame.
        pub fn paint_native(&self, ctx: &mut openapp_widget::NativeOverlayCtx<'_>, bounds: Rect) {
            // P4.7.8 — §15.7 dirty-region / DamageSet overlay paint impl.
            //
            // The overlay strokes the bounding box of this frame's
            // `DamageSet` — reached as `ctx.damage_rect()` (the runtime's
            // `PaintCtx::new_with_damage` shape; see
            // `openapp_paint::DamageSet`, the multi-rect set whose
            // bounding box this is). Decision (i) per the P4.7.8 card
            // U-a: paint the bounding rect (the data already on
            // PaintCtx); the per-rect color-coded-by-triggering-widget
            // form (decision (ii)) is a documented follow-on.
            let paint_span = openapp_trace::span_enter!(
                "widget::paint",
                "widget_kind" => "DirtyRegionOverlay",
            );

            // `enabled=false` defensive short-circuit.
            if !self.enabled {
                openapp_trace::span_exit!(paint_span);
                return;
            }

            // No damage this frame (None — e.g. the Phase-1.x whole-tree
            // path) → paint nothing (zero-pixel-drift).
            let Some(dirty) = ctx.damage_rect() else {
                openapp_trace::span_exit!(paint_span);
                return;
            };

            // Stroke the dirty-region bounding rectangle.
            stroke_rect_outline(ctx, dirty, DIRTY_REGION_PURPLE);

            // Enrichment cross-check: read the per-frame
            // `paint::damage_rect` ring event's `rect_count` (the count
            // of disjoint DamageSet rects this frame) and draw a small
            // theme-colored `dirty: N rect(s)` corner label (the D9
            // BINDING shape — label color reads `ctx.theme().ink(ctx.app_theme())`). The
            // disjoint-rect count is bounded by the `DamageSet` capacity
            // (ARCH §12.5: ≤ DAMAGE_SET_CAPACITY rects), the multi-rect
            // set whose bounding box `ctx.damage_rect()` is — clamp the
            // displayed count to that invariant so a corrupt ring record
            // can't print a nonsense count.
            let rect_count = crate::with_current_subscriber(ring_damage_rect_count)
                .flatten()
                .map(|n| n.min(damage_set_capacity() as u64));
            let text_color = ctx.theme().ink(ctx.app_theme());
            let label_text = match rect_count {
                Some(1) => "dirty: 1 rect".to_string(),
                Some(n) => format!("dirty: {n} rects"),
                None => "dirty region".to_string(),
            };
            let label = LaidOutParagraph::from_simple_string(
                &label_text,
                11.0,
                text_color,
                crate::inner::DEVTOOLS_TEXT_DIRECTION,
            );
            ctx.draw_paragraph(
                &label.recorded(),
                Point::new(
                    bounds.origin.x + 10.0,
                    bounds.origin.y + bounds.size.height - 24.0,
                ),
            );

            openapp_trace::span_exit!(paint_span);
        }
    }

    // ─── Inspected-runtime overlay-paint callback. ─────────────────────

    /// The fn-pointer installed into
    /// `openapp_widget::set_devtools_overlay_paint_callback` by
    /// [`crate::install_devtools`].
    ///
    /// Per [`openapp_widget::NativeOverlayCtx`]'s `widget_bounds` field: the
    /// inspected runtime's [`openapp_widget::WidgetBounds`] sidecar is
    /// reachable through `ctx.widget_bounds(id)`. We compute the
    /// inspected viewport via the bounds for the runtime's current
    /// widget_id (which `Runtime::paint` restored to `root` after the
    /// popup pass).
    ///
    /// Reads the thread-local enabled flags; short-circuits when both
    /// are false (binding contract #4 — zero-pixel-drift when overlays
    /// are disabled, even when the callback IS installed).
    pub fn paint_devtools_overlays(ctx: &mut openapp_widget::NativeOverlayCtx<'_>) {
        let fps_on = fps_overlay_enabled();
        let ht_on = hit_test_overlay_enabled();
        let dirty_on = dirty_region_overlay_enabled();
        let focus_on = focus_overlay_enabled();
        // Cmd+Shift+B layout-bounds debug overlay (debug-bounds-overlay). Its
        // enable flag lives in `openapp-widget` (the runtime owns it so it can
        // force a whole-tree repaint while on); we only READ it here to decide
        // whether to draw.
        let layout_on = openapp_widget::layout_bounds_overlay_enabled();
        if !fps_on && !ht_on && !dirty_on && !layout_on && !focus_on {
            // Binding contract #4 — ALL overlays disabled, no
            // painter mutation, no allocation, no trace emission.
            return;
        }
        // §15.7 BINDING gate (P4.27d fix1 per cold verifier
        // a813f181c7dbf4962, 2026-05-20): overlays paint into the
        // INSPECTED window only, NOT into the DevTools window. Both
        // windows' `Runtime::paint` invokes this callback (the runtime
        // crate is shared); the discriminator is `ctx.window_id`. When
        // the current paint frame is for the DevTools window itself,
        // early-return without touching the painter.
        //
        // `ctx.window_id == None` (pre-fix1 PaintCtx callers, e.g.,
        // test sites constructing PaintCtx directly via
        // `PaintCtx::new`) is treated as "not the DevTools window" —
        // safe conservative fallback, matches the canonical
        // pre-DevTools scenario where no window has been registered as
        // the DevTools window.
        //
        // `crate::inner::window::devtools_opened_window_id()` returns
        // `None` if `open_devtools_window` has never been called (no
        // DevTools window exists yet); the gate then permits the paint
        // unconditionally — there's no DevTools window to skip.
        if let Some(devtools_id) = crate::inner::window::devtools_opened_window_id() {
            if ctx.window_id() == devtools_id {
                return;
            }
        }
        // Compute the viewport from the per-window WidgetBounds
        // sidecar for the runtime's root widget (which the runtime
        // restored `ctx.widget_id` to after the popup pass).
        let viewport = ctx.viewport();
        if fps_on {
            let overlay = FpsOverlay {
                enabled: true,
                ..FpsOverlay::default()
            };
            overlay.paint_native(ctx, viewport);
        }
        if ht_on {
            let overlay = HitTestOverlay {
                enabled: true,
                ..HitTestOverlay::default()
            };
            overlay.paint_native(ctx, viewport);
        }
        if dirty_on {
            let overlay = DirtyRegionOverlay { enabled: true };
            overlay.paint_native(ctx, viewport);
        }
        if layout_on {
            // Cmd+Shift+B layout-bounds debug overlay (debug-bounds-overlay):
            // outline EVERY widget's hit-test box and draw its W×H pixel size.
            // Enumerated from the inspected window's OWN bounds sidecar via
            // `ctx.iter_widget_bounds()` (NOT the trace ring) so it shows every
            // box on the page, not just those that painted this frame. Gets a
            // full repaint on toggle via `mark_paint_dirty(root)`; on later
            // partial-repaint frames the redraw is clipped to the damage region
            // and the remaining outlines persist in the framebuffer. Sorted by
            // WidgetId (in `iter_widget_bounds`) for a stable per-box color.
            //
            // OPENAPP_DUMP_BOUNDS_TEXT=1 ALSO prints an exact, type-labelled
            // table of every widget's bounds to stderr (vision-independent
            // diagnosis): each id is resolved to its `type_name` via
            // `ctx.arena.get` (`type_name()` is `&'static str` — no borrow held
            // across the subsequent painter calls).
            let span = openapp_trace::span_enter!(
                "widget::paint",
                "widget_kind" => "LayoutBoundsOverlay",
            );
            let dump_text = openapp_env::dump_bounds_text();
            let pairs = ctx.iter_widget_bounds();
            if dump_text {
                eprintln!("=== layout-bounds dump: {} widgets ===", pairs.len());
            }
            for (i, (id, rect)) in pairs.iter().enumerate() {
                let color = LAYOUT_BOUNDS_COLORS[i % LAYOUT_BOUNDS_COLORS.len()];
                if dump_text {
                    let ty = ctx.widget_type_name(*id).unwrap_or("?");
                    eprintln!(
                        "[bounds] {ty:<28} {:>7.1}x{:<7.1} @ {:.1},{:.1}",
                        rect.size.width, rect.size.height, rect.origin.x, rect.origin.y
                    );
                }
                stroke_rect_outline(ctx, *rect, color);
                let label_text = format!("{:.0}×{:.0}", rect.size.width, rect.size.height);
                let label = LaidOutParagraph::from_simple_string(
                    &label_text,
                    10.0,
                    color,
                    crate::inner::DEVTOOLS_TEXT_DIRECTION,
                );
                ctx.draw_paragraph(
                    &label.recorded(),
                    Point::new(rect.origin.x + 2.0, rect.origin.y + 1.0),
                );
            }
            openapp_trace::span_exit!(span);
        }
        if focus_on {
            // du-07 — §15.7 focus / tab-order overlay: a numbered badge at each
            // tab-order widget's top-left, drawn from the bridge's PUBLISHED
            // snapshot (`tab_order()` + `focused_widget()`), never a live
            // subscription (ARCH §15.5). The focused widget's badge is filled
            // with `FOCUS_RING`; every other with `ACCENT_MUTED` — both tokens
            // the SPEC names for the focus overlay. Only ids the PAINTING window
            // can resolve in its OWN bounds sidecar get a badge, so the DevTools
            // window (whose arena holds none of the inspected ids) paints none.
            let order = openapp_widget::devtools_bridge::tab_order();
            let focused = openapp_widget::devtools_bridge::focused_widget();
            for (i, id) in order.iter().enumerate() {
                let Some(wb) = ctx.widget_bounds(*id) else {
                    continue;
                };
                let is_focused = focused == Some(*id);
                let badge = Rect {
                    origin: wb.origin,
                    size: Size {
                        width: FOCUS_BADGE_W,
                        height: FOCUS_BADGE_H,
                    },
                };
                let fill = if is_focused {
                    dp::FOCUS_RING
                } else {
                    dp::ACCENT_MUTED
                };
                ctx.fill_rrect(badge, FOCUS_BADGE_RADIUS, fill);
                let n = format!("{}", i + 1);
                let num = LaidOutParagraph::from_simple_string(
                    &n,
                    10.0,
                    dp::TEXT_PRIMARY,
                    crate::inner::DEVTOOLS_TEXT_DIRECTION,
                );
                ctx.draw_paragraph(
                    &num.recorded(),
                    Point::new(
                        badge.origin.x + FOCUS_BADGE_W - 8.0,
                        badge.origin.y + (FOCUS_BADGE_H - num.height()).max(0.0) * 0.5,
                    ),
                );
            }
        }
    }

    /// Focus-overlay badge geometry. Wide enough that a witness sampling
    /// the pill interior (left of the digit) lands on the fill token.
    const FOCUS_BADGE_W: f32 = 20.0;
    const FOCUS_BADGE_H: f32 = 14.0;
    const FOCUS_BADGE_RADIUS: f32 = 3.0;
}

#[cfg(test)]
mod tests {
    use super::*;

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=FpsOverlay defaults to disabled + 60-bar history
    #[test]
    fn fps_overlay_defaults() {
        let o = FpsOverlay::default();
        assert!(!o.enabled);
        assert_eq!(o.history_len, 60);
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=HitTestOverlay defaults to disabled
    #[test]
    fn hit_test_overlay_defaults() {
        let o = HitTestOverlay::default();
        assert!(!o.enabled);
    }

    // SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=mechanism-witness; mechanism=set_fps_overlay_enabled flips the thread-local Cell (BC #4 toggle witness)
    #[test]
    fn set_fps_overlay_enabled_flips_thread_local() {
        let prev = fps_overlay_enabled();
        set_fps_overlay_enabled(true);
        assert!(fps_overlay_enabled());
        set_fps_overlay_enabled(false);
        assert!(!fps_overlay_enabled());
        set_fps_overlay_enabled(prev);
    }

    // du-02 — SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=mechanism-witness; mechanism=set_focus_overlay_enabled flips the thread-local Cell (mirrors the four shipped overlay toggles; BC #4 default-off)
    #[test]
    fn set_focus_overlay_enabled_flips_thread_local() {
        // Default off — BC #4 zero-pixel-drift in the default state.
        let prev = focus_overlay_enabled();
        set_focus_overlay_enabled(openapp_platform::WindowId::MAIN, true);
        assert!(focus_overlay_enabled());
        set_focus_overlay_enabled(openapp_platform::WindowId::MAIN, false);
        assert!(!focus_overlay_enabled());
        set_focus_overlay_enabled(openapp_platform::WindowId::MAIN, prev);
    }
}

#[cfg(all(test, feature = "widget-body"))]
mod native_overlay_program_controls {
    use super::*;
    struct Flags([bool; 5]);
    impl Drop for Flags {
        fn drop(&mut self) {
            set_fps_overlay_enabled(self.0[0]);
            set_hit_test_overlay_enabled(self.0[1]);
            set_dirty_region_overlay_enabled(self.0[2]);
            set_focus_overlay_enabled(openapp_platform::WindowId::MAIN, self.0[3]);
            openapp_widget::set_layout_bounds_overlay_enabled(self.0[4]);
        }
    }
    #[test]
    fn all_disabled_native_program_does_no_paint_or_bound_projection() {
        openapp_test_worker::on_main(|| {
            let _restore = Flags([
                fps_overlay_enabled(),
                hit_test_overlay_enabled(),
                dirty_region_overlay_enabled(),
                focus_overlay_enabled(),
                openapp_widget::layout_bounds_overlay_enabled(),
            ]);
            set_fps_overlay_enabled(false);
            set_hit_test_overlay_enabled(false);
            set_dirty_region_overlay_enabled(false);
            set_focus_overlay_enabled(openapp_platform::WindowId::MAIN, false);
            openapp_widget::set_layout_bounds_overlay_enabled(false);
            let window =
                openapp_platform::WindowId::from_raw(std::num::NonZeroU64::new(601_990).unwrap());
            let fixture =
                openapp_widget::NativeOverlayFixture::new(window, Rect::new(0.0, 0.0, 80.0, 80.0));
            let theme = openapp_style::Theme::light();
            let style = openapp_style::ComputedStyle::from_theme(&theme);
            let mut painter = openapp_paint::test_support::MockPainter::new();
            fixture.paint(&mut painter, &style, &theme, |ctx| {
                paint_devtools_overlays(ctx);
                assert_eq!(ctx.mapped_widget_count_for_test(), 0);
            });
            assert_eq!(
                painter.call_count(),
                0,
                "disabled callback has zero painter mutation"
            );
        });
    }
    #[test]
    fn actual_damage_program_keeps_native_damage_coordinates() {
        openapp_test_worker::on_main(|| {
            let window =
                openapp_platform::WindowId::from_raw(std::num::NonZeroU64::new(601_991).unwrap());
            let viewport = Rect::new(0.0, 0.0, 80.0, 80.0);
            let fixture = openapp_widget::NativeOverlayFixture::new(window, viewport)
                .damage_rect(Some(Rect::new(5.0, 6.0, 8.0, 9.0)));
            let theme = openapp_style::Theme::light();
            let style = openapp_style::ComputedStyle::from_theme(&theme);
            let mut painter = openapp_paint::test_support::MockPainter::new();
            fixture.paint(&mut painter, &style, &theme, |ctx| {
                DirtyRegionOverlay { enabled: true }.paint_native(ctx, viewport)
            });
            let rects: Vec<_> = painter
                .calls
                .iter()
                .filter_map(|call| call.rect())
                .collect();
            assert!(
                rects.contains(
                    &openapp_geo::space::Rect::<openapp_geo::space::Committed>::new(
                        5.0, 6.0, 8.0, 2.0
                    )
                ),
                "native top edge reaches actual backend coordinates unchanged"
            );
        });
    }
}
