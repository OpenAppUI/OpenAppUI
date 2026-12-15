//! [`FrameFlameGraphPane`](super::flame_graph::FrameFlameGraphPane) layout +
//! palette helpers — the pure-geometry / pure-color half of the flame-graph
//! pane, kept apart from `flame_graph.rs`.
//!
//! This module carries NO `Widget` / `Renderable` impl and no
//! `ctx.painter` call: it is pure data → geometry → color, so the
//! `flame_graph.rs` pane file (the C13-panes-LOC-measured file) stays a thin
//! Widget + struct + accessors, delegating its geometry to a layout function
//! and its bar fills to [`color_for_phase`].
//!
//! # Two layout functions — classic (default) + timeline
//!
//! The DEFAULT (Recent) view uses
//! [`compute_classic_flame_layout`] — a classic Brendan-Gregg
//! single-frame flame: a near-full-width `frame` root at the base, children
//! stacked ABOVE it with width ∝ duration ≤ parent (icicle), rows scaled to
//! FILL the viz vertically, labeled (the paint pass draws the names), with the
//! 16.6ms budget marker bound to the bar stack. [`compute_bar_layout`] (the
//! horizontal wall-time TIMELINE math, which tiles every window
//! frame side-by-side along one shared X axis) is **RETAINED** for the Timeline
//! mode. Both return the SAME [`FlameLayout`] shape so the paint
//! pass consumes either identically. The per-phase hue mapping is byte-
//! identical to the pre-extraction inline code.
//!
//! # Color mapping — distinct, WCAG-legible HUE per phase
//!
//! This is a **color-coded** flame graph — "outer bar = step, inner bars =
//! widgets/signals/effects" — so the eye reads "where did this frame's time
//! go" by HUE at a glance. [`color_for_phase`] maps each canonical frame
//! span phase to a **distinct, opaque hue** (different chroma DIRECTION, not
//! different alpha of one hue):
//!
//! - `"frame"` → blue (the outer step bar)
//! - `"layout::pass"` / `"layout::solve"` / `"layout::commit"` → amber (the
//!   one-solve-per-root layout-phase span names: the Step-6 layout-pass wrapper,
//!   the per-root solve span + the per-node commit span; successors to the
//!   retired `widget::layout`)
//! - `"paint::pass"` → green (the Step-8 paint-pass STRUCTURAL wrapper, same
//!   phase family as `widget::paint`; ruling-14 (A))
//! - `"widget::paint"` → green
//! - `"signal::flush"` → purple (the Step-4 signal-flush STRUCTURAL wrapper,
//!   same phase family as `signal::set`; ruling-14 (A))
//! - `"signal::set"` → purple
//! - `"effect::run"` → teal
//! - `"derived::recompute"` → pink/rose
//! - `"event::dispatch"` → gold
//! - any other → a distinct neutral DEFAULT hue (fork-agnostic: a new fork
//!   span name renders visibly with no renderer edit).
//!
//! Two theme-discriminated sets ([`phase_hue_dark`] / [`phase_hue_light`])
//! are selected by the resolved pane background's WCAG relative luminance.
//! Each hue clears the WCAG 2.1 AA ≥ 4.5:1 floor
//! against its background. The `_per_phase_hues_clear_wcag_aa_*`
//! unit tests pin every ratio, and a pixel witness pins ≥3 distinct
//! rendered hues.

use std::collections::HashMap;

use openapp_geo::space::{Point, Rect};
use openapp_geo::Size;
use openapp_paint::Color;
use openapp_trace::SpanId;

use super::flame_graph::FlameMode;

/// 60fps reference budget in nanoseconds (16.666...ms).
pub(super) const FRAME_BUDGET_NS: f64 = 16_666_666.0;

/// The time-axis band under the flame, in logical px: a hairline,
/// tick marks and their ms labels, and the budget marker's label. The viz box
/// ends this far above the bottom padding, so no bar ever sits under a label.
pub(super) const AXIS_HEIGHT: f32 = 18.0;

/// The axis labels' and the readout's font size.
pub(super) const AXIS_FONT_SIZE: f32 = 11.0;

/// The least clear space between two axis labels, in logical px.
pub(super) const AXIS_LABEL_GAP: f32 = 12.0;

/// How a layout maps time onto x: `x = origin_x + t · px_per_ns`.
/// `t = 0` is the laid-out root's start in a single-frame flame (its root spans
/// the viz, so the axis reads `0 … root duration`) and the window's first frame
/// in the Timeline overview. The bars are laid out with this SAME mapping, so a
/// tick at `n ms` sits where `n ms` of the root have elapsed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct TimeAxis {
    /// The x (local, scroll offset applied) of `t = 0`.
    pub(super) origin_x: f32,
    /// Logical px per nanosecond.
    pub(super) px_per_ns: f64,
}

impl TimeAxis {
    /// The x at which `t_ns` (since `t = 0`) lies.
    pub(super) fn x_at(self, t_ns: f64) -> f32 {
        self.origin_x + (t_ns * self.px_per_ns) as f32
    }

    /// The time (ns since `t = 0`) at `x`.
    pub(super) fn t_at(self, x: f32) -> f64 {
        f64::from(x - self.origin_x) / self.px_per_ns
    }
}

/// The smallest 1-2-5 step (`{1, 2, 5} · 10^k` ns) that is at least
/// `min_ns`.
pub(super) fn nice_step_ns(min_ns: f64) -> f64 {
    if !min_ns.is_finite() || min_ns <= 1.0 {
        return 1.0;
    }
    let magnitude = 10f64.powf(min_ns.log10().floor());
    [1.0, 2.0, 5.0]
        .into_iter()
        .map(|m| m * magnitude)
        .find(|step| *step >= min_ns)
        .unwrap_or(10.0 * magnitude)
}

/// A tick label: `t_ns` in the unit the `step_ns` reads best in
/// (ms down to 0.1 ms steps, then µs, then ns), with as many decimals as the
/// step needs (`0.5 ms`, `2 ms`, `250 µs`).
pub(super) fn format_tick_ns(t_ns: f64, step_ns: f64) -> String {
    let (scale, unit) = if step_ns >= 100_000.0 {
        (1e6, "ms")
    } else if step_ns >= 100.0 {
        (1e3, "µs")
    } else {
        (1.0, "ns")
    };
    let step = step_ns / scale;
    let decimals = if step >= 1.0 {
        0
    } else {
        (-step.log10()).ceil().max(0.0) as usize
    };
    format!("{:.*} {unit}", decimals, t_ns / scale)
}

/// An absolute duration as people read it: `25.0 ms`, `3.21 ms`,
/// `300 µs`, `850 ns` (three significant digits from 1 ms up).
pub(super) fn format_duration_ns(ns: f64) -> String {
    let ms = ns / 1e6;
    if ms >= 100.0 {
        format!("{ms:.0} ms")
    } else if ms >= 10.0 {
        format!("{ms:.1} ms")
    } else if ms >= 1.0 {
        format!("{ms:.2} ms")
    } else if ns >= 10_000.0 {
        format!("{:.0} µs", ns / 1e3)
    } else if ns >= 1_000.0 {
        format!("{:.1} µs", ns / 1e3)
    } else {
        format!("{ns:.0} ns")
    }
}

/// The ticks of `axis` inside the visible x-range `[left, right]`:
/// `(x, label)` at each multiple of the smallest 1-2-5 step whose spacing
/// clears the widest of its labels (`measure`) plus [`AXIS_LABEL_GAP`]. The
/// step follows the zoom (a drilled span, a narrow pane, a scrolled Timeline):
/// labels never crowd and never overlap.
pub(super) fn axis_ticks(
    axis: TimeAxis,
    left: f32,
    right: f32,
    measure: impl Fn(&str) -> f32,
) -> Vec<(f32, String)> {
    if !(axis.px_per_ns.is_finite() && axis.px_per_ns > 0.0) || right <= left {
        return Vec::new();
    }
    let t0 = axis.t_at(left).max(0.0);
    let t1 = axis.t_at(right);
    if t1 < t0 {
        return Vec::new();
    }
    let mut min_px = 40.0_f32;
    for _ in 0..8 {
        let step = nice_step_ns(f64::from(min_px) / axis.px_per_ns);
        let (first, last) = ((t0 / step).ceil() as i64, (t1 / step).floor() as i64);
        let ticks: Vec<(f32, String)> = (first..=last)
            .map(|i| {
                let t = i as f64 * step;
                (axis.x_at(t), format_tick_ns(t, step))
            })
            .collect();
        let widest = ticks
            .iter()
            .map(|(_, label)| measure(label))
            .fold(0.0_f32, f32::max);
        if (step * axis.px_per_ns) as f32 >= widest + AXIS_LABEL_GAP {
            return ticks;
        }
        min_px = min_px.max(widest + AXIS_LABEL_GAP) * 1.01;
    }
    Vec::new()
}

/// Inner padding (top/left/right/bottom).
pub(super) const PADDING: f32 = 12.0;

/// Per-frame row height in logical pixels. 60 rows × 6.0 = 360px —
/// fits inside a 400px tab body with header chrome.
///
/// Used by the RETAINED [`compute_bar_layout`] (Timeline mode);
/// the classic-flame default ([`compute_classic_flame_layout`])
/// derives its own area-fill row height instead.
#[allow(dead_code)]
pub(super) const ROW_HEIGHT: f32 = 5.0;

/// Inter-row vertical gap. Used by the RETAINED
/// [`compute_bar_layout`] (Timeline mode); the classic flame uses
/// contiguous rows (no gap).
#[allow(dead_code)]
pub(super) const ROW_GAP: f32 = 1.0;

/// Minimum painted width (logical px) for a degenerate-width
/// inner bar — most relevantly a `signal::set` event bar, which the
/// collector synthesizes with `duration_ns = None` (an instantaneous
/// point marker, no SpanExit). Signals/effects must be
/// visible as inner bars; a sub-pixel sliver (the prior `0.5` floor)
/// rasterizes to nothing, so a point-event marker would be invisible.
/// 3.0px is a witnessable tick yet stays FAR below the structure-witness
/// `MIN_BAR_RUN_PX = 24` wide-band threshold, so the in-flight `frame`
/// sliver (`duration_ns = 0`) is still discarded by the depth-witness
/// width filter. Name-agnostic: keys
/// on the degenerate width, never the span name (fork-agnostic seam).
pub(super) const MIN_TICK_PX: f32 = 3.0;

/// **The "[other]" aggregate-remainder collapse
/// threshold (logical px).** A classic-flame child whose HONEST painted width
/// (its `duration_ns`-derived extent BEFORE the [`MIN_TICK_PX`] visibility
/// floor) is `< OTHER_COLLAPSE_PX` is "sub-threshold": at the resolved
/// `scale_x` its real width rasterizes to an indistinguishable sliver that the
/// `MIN_TICK_PX` floor would otherwise inflate to a misleading 3px tick. Per
/// sibling group (the children sharing one parent) ≥2 such sub-threshold spans
/// are COLLAPSED into ONE synthetic `"[other ×N]"` remainder bar whose width is
/// the TRUE SUM of their honest widths (never faked). `layout::commit` — a
/// first-class layout phase whose honest width is a sub-pixel sliver because
/// committing solved rects is cheap — lands here when sub-threshold, with its
/// name preserved in the bar's discoverable breakdown
/// ([`LaidOutBar::other_members`]).
///
/// **Default rationale:** `4.0` sits just ABOVE the
/// `MIN_TICK_PX = 3.0` tick floor, so the spans collapsed are exactly the ones
/// whose real width is at-or-below a single witnessable tick (genuinely
/// invisible as proportional bars) — NOT readable bars. A point-event bar
/// (`duration_ns == 0`, e.g. a collector-synthesized `signal::set` tick) is
/// EXEMPT (it is a deliberate `MIN_TICK_PX` point marker, not a
/// duration-bearing sliver), so signals stay visible as ticks. A single
/// sub-threshold sibling is left as itself (collapsing one bar gains nothing);
/// the remainder bar appears only when it would aggregate ≥2 members.
pub(super) const OTHER_COLLAPSE_PX: f32 = 4.0;

/// **The "[other]" remainder bar's name PREFIX.** The
/// synthetic remainder bar is named `"[other ×N]"` (N = the collapsed member
/// count); `color_for_phase` keys the neutral/mixed remainder hue on this
/// prefix, and the paint pass keys the breakdown label on it.
pub(super) const OTHER_BAR_NAME_PREFIX: &str = "[other ×";

/// Header text font size.
pub(super) const HEADER_FONT_SIZE: f32 = 12.0;

/// Header strip height (room for label + reference-line annotation).
pub(super) const HEADER_HEIGHT: f32 = 24.0;

/// Height of the SECOND header row (the four-mode selector
/// "mode bar": `Recent | Worst | Aggregate | Timeline`), in logical pixels.
/// The mode bar sits directly BELOW the existing 24px header row and ABOVE
/// the viz box, so the viz origin shifts DOWN by this amount. The flame-
/// witness `VIZ_TOP_OFFSET_LOGICAL` const is kept in EXACT lockstep with
/// `PADDING + HEADER_HEIGHT + MODE_BAR_HEIGHT`.
pub(super) const MODE_BAR_HEIGHT: f32 = 22.0;

/// Horizontal gap between one frame's slot and the next
/// frame's, in logical pixels. The horizontal flame chart sequences frames
/// LEFT-TO-RIGHT along the shared wall-time axis; when two successive
/// frames have (near-)coincident wall-times this minimum gap still
/// separates their depth-0 `frame` bars along X so the inter-frame axis is
/// visible (the horizontal-layout structure-witness primitive). Frames are
/// never stacked as vertical rows.
///
/// Used by the RETAINED [`compute_bar_layout`] (Timeline mode); the
/// classic single-frame flame has one root so no inter-slot gap applies.
#[allow(dead_code)]
pub(super) const FRAME_SLOT_GAP_X: f32 = 2.0;

/// Maximum number of `parent` hops the depth walk follows
/// before giving up and treating the bar as a local root. Guards against a
/// malformed / cyclic ring (a parent chain that never reaches `None` or a
/// window root). Mirrors the collector's own bounded `in_frame` walk
/// (`panes.rs:117-126`); 64 is far deeper than any real `frame → … `
/// nesting the collector produces (a handful of levels).
pub(super) const MAX_DEPTH_HOPS: usize = 64;

/// FPS-toggle chip width, in logical pixels. Single
/// source of truth shared by [`compute_fps_toggle_chip_rect`] and
/// the inline paint math.
const FPS_TOGGLE_CHIP_WIDTH: f32 = 130.0;

/// "← Back" drill-out chip width, in logical pixels.
/// Single source of truth shared by [`compute_back_chip_rect`] and the
/// inline paint math. Lives at the LEFT edge of the header strip (the
/// FPS chip is right-aligned) so the two affordances never overlap.
const BACK_CHIP_WIDTH: f32 = 64.0;

/// Compute the "Show FPS overlay" toggle chip's `Rect`
/// for a given pane `bounds`. The chip lives at the right edge of the
/// header strip, [`FPS_TOGGLE_CHIP_WIDTH`] wide and `HEADER_HEIGHT - 4.0`
/// tall. Single source of truth shared by `Renderable::paint` and
/// `Widget::handle` so the click hit-test uses the EXACT geometry
/// the paint pass draws.
#[inline]
pub(super) fn compute_fps_toggle_chip_rect<S>(
    bounds: openapp_geo::space::Rect<S>,
) -> openapp_geo::space::Rect<S> {
    let width = if bounds.size.width < 320.0 {
        48.0
    } else {
        FPS_TOGGLE_CHIP_WIDTH
    }
    .min((bounds.size.width - 2.0 * PADDING).max(0.0));
    openapp_geo::space::Rect::<S> {
        origin: openapp_geo::space::Point::<S>::new(
            bounds.origin.x + bounds.size.width - width - PADDING,
            bounds.origin.y + PADDING,
        ),
        size: Size {
            width,
            height: HEADER_HEIGHT - 4.0,
        },
    }
}

/// Compute the "← Back" drill-out chip's `Rect` for a given
/// pane `bounds`. Mirrors [`compute_fps_toggle_chip_rect`] so the paint
/// pass and `Widget::handle` hit-test share the EXACT same geometry
/// — the single-source-of-truth discipline that prevents click/paint drift
/// under rounding. The chip lives at the LEFT edge of the header strip,
/// [`BACK_CHIP_WIDTH`] wide and `HEADER_HEIGHT - 4.0` tall, so it never
/// overlaps the right-aligned FPS chip. Painted ONLY when a span is focused
/// (drilled-in); hit-tested only in that state.
#[inline]
pub(super) fn compute_back_chip_rect<S>(
    bounds: openapp_geo::space::Rect<S>,
) -> openapp_geo::space::Rect<S> {
    openapp_geo::space::Rect::<S> {
        origin: openapp_geo::space::Point::<S>::new(
            bounds.origin.x + PADDING,
            bounds.origin.y + PADDING,
        ),
        size: Size {
            width: BACK_CHIP_WIDTH,
            height: HEADER_HEIGHT - 4.0,
        },
    }
}

/// Mode-selector chip width, in logical pixels. Each of the
/// four mode chips (`Recent | Worst | Aggregate | Timeline`) is this wide.
const MODE_CHIP_WIDTH: f32 = 88.0;

/// Horizontal gap between adjacent mode chips, in logical px.
const MODE_CHIP_GAP_X: f32 = 4.0;

/// Left padding before the first mode chip in the mode bar.
const MODE_STRIP_LEFT_PAD: f32 = 0.0;

/// Compute a mode-selector chip's `Rect` for a given pane
/// `bounds` and `mode`. SINGLE SOURCE OF TRUTH shared by the paint pass
/// ([`super::flame_graph_paint::paint_flame_graph`]) and the hit-test
/// ([`super::flame_graph::FrameFlameGraphPane`]'s `Widget::handle`), so
/// a click resolves against the EXACT rect the visible chip was painted at
/// (the same single-source-of-truth discipline `compute_fps_toggle_chip_rect`
/// / `compute_back_chip_rect` use).
///
/// The four chips lay out left-to-right in the SECOND header row (the "mode
/// bar"), which sits directly BELOW the 24px header row at
/// `y = bounds.y + PADDING + HEADER_HEIGHT`, each [`MODE_CHIP_WIDTH`] wide and
/// `MODE_BAR_HEIGHT - 4.0` tall. The mode bar's own row means the chips never
/// collide with the right-aligned FPS chip or the left-edge "← Back" chip on
/// the row above.
#[inline]
pub(super) fn compute_mode_chip_rect<S>(
    bounds: openapp_geo::space::Rect<S>,
    mode: FlameMode,
) -> openapp_geo::space::Rect<S> {
    let idx = match mode {
        FlameMode::Recent => 0usize,
        FlameMode::Worst => 0,
        FlameMode::Aggregate => 1,
        FlameMode::Timeline => 2,
    };
    let chip_width = ((bounds.size.width - 2.0 * PADDING - 2.0 * MODE_CHIP_GAP_X) / 3.0)
        .clamp(0.0, MODE_CHIP_WIDTH);
    let strip_x0 = bounds.origin.x + PADDING + MODE_STRIP_LEFT_PAD;
    openapp_geo::space::Rect::<S> {
        origin: openapp_geo::space::Point::<S>::new(
            strip_x0 + idx as f32 * (chip_width + MODE_CHIP_GAP_X),
            bounds.origin.y + PADDING + HEADER_HEIGHT,
        ),
        size: Size {
            width: chip_width,
            height: MODE_BAR_HEIGHT - 4.0,
        },
    }
}

/// Point-in-rect test (half-open: left/top inclusive,
/// right/bottom exclusive). Shared by every hit-test branch in
/// `FrameFlameGraphPane`'s `Widget::handle`.
#[inline]
pub(super) fn rect_contains<S>(rect: openapp_geo::space::Rect<S>, x: f32, y: f32) -> bool {
    x >= rect.origin.x
        && x < rect.origin.x + rect.size.width
        && y >= rect.origin.y
        && y < rect.origin.y + rect.size.height
}

// ─── P4.7.13a — per-phase HUE palette (distinct, WCAG-legible) ───────────
//
// The Frame Flame Graph is a COLOR-CODED flame graph (ARCH §15.5 — "outer
// bar = step, inner bars = widgets/signals/effects"): each PHASE must read
// as its own band by HUE, "where did this frame's time go at a glance".
// The pre-P4.7.13a renderer painted ONE hue (the theme text color) at four
// ALPHA tiers, so every bar landed on a single background→foreground
// brightness ramp — the user-flagged monochrome smear (INDEX finding
// F12(a)). These constants replace that with a distinct, opaque hue per
// canonical Phase-4 span phase.
//
// Two theme-discriminated sets (light vs dark), each validated to clear the
// dt-contrast-1 WCAG 2.1 AA ≥ 4.5:1 floor (P4.29 / AP#15 Part B precedent,
// `chrome_fallback.rs`) against its pane background — the DARK set against
// BOTH the cascaded dark backdrop (`#1E1E1E`) AND the `resolve_chrome_paint`
// dark-grey fallback (`#333336`, the background the production-shape
// pixel-witness drives), the LIGHT set against the light backdrop
// (`#F5F5F7`). The `_per_phase_hues_clear_wcag_aa_*` unit tests below pin
// every ratio. The hues are full-alpha SOLID fills (no alpha blend back
// toward the background), so genuinely different CHROMA — not brightness —
// separates the phases. Sourced as design-system-coherent accent hues
// (system-blue family + status green/amber + purple/teal/pink) per the D9
// "colors track the palette" discipline.

/// Dark-theme per-phase hues (legible on `#1E1E1E` and the `#333336`
/// DevTools fallback). One distinct hue direction per phase.
mod phase_hue_dark {
    use openapp_paint::Color;
    pub const FRAME: Color = Color::rgb(0x5E, 0xA9, 0xFF); // blue (PALETTE-EXEMPT: devtools chrome palette — deliberately self-contained, not app-themeable)
    pub const LAYOUT: Color = Color::rgb(0xFF, 0xB3, 0x40); // amber (PALETTE-EXEMPT: devtools chrome palette — deliberately self-contained, not app-themeable)
    pub const PAINT: Color = Color::rgb(0x5F, 0xD3, 0x7A); // green (PALETTE-EXEMPT: devtools chrome palette — deliberately self-contained, not app-themeable)
    pub const SIGNAL: Color = Color::rgb(0xC5, 0x8A, 0xF9); // purple (PALETTE-EXEMPT: devtools chrome palette — deliberately self-contained, not app-themeable)
    pub const EFFECT: Color = Color::rgb(0x5B, 0xD6, 0xD6); // teal (PALETTE-EXEMPT: devtools chrome palette — deliberately self-contained, not app-themeable)
    pub const DERIVED: Color = Color::rgb(0xFF, 0x8A, 0xB3); // pink (PALETTE-EXEMPT: devtools chrome palette — deliberately self-contained, not app-themeable)
    pub const EVENT: Color = Color::rgb(0xFF, 0xD0, 0x60); // gold (event::dispatch) (PALETTE-EXEMPT: devtools chrome palette — deliberately self-contained, not app-themeable)
    pub const DEFAULT: Color = Color::rgb(0xD0, 0xD0, 0xD6); // neutral fallback (PALETTE-EXEMPT: devtools chrome palette — deliberately self-contained, not app-themeable)
    /// The "[other]" aggregate-remainder bar. A NEUTRAL/mixed
    /// grey (the remainder is a MIX of phases, so it carries no single phase
    /// hue): purely ACHROMATIC (equal channels) so the rendered-hue witness's
    /// chroma-direction count treats it as "no hue" (it never masquerades as a distinct phase) yet
    /// visibly DISTINCT from the pane background + the unknown-phase `DEFAULT`
    /// (which is a lighter, faintly-blue grey).
    pub const OTHER: Color = Color::rgb(0xA4, 0xA4, 0xA4); // neutral mid-grey (PALETTE-EXEMPT: devtools chrome palette — deliberately self-contained, not app-themeable)
}

/// Light-theme per-phase hues (legible on `#F5F5F7`). Same hue ORDER as
/// [`phase_hue_dark`], darkened so each clears WCAG AA on the light
/// backdrop.
mod phase_hue_light {
    use openapp_paint::Color;
    pub const FRAME: Color = Color::rgb(0x00, 0x66, 0xCC); // blue (PALETTE-EXEMPT: devtools chrome palette — deliberately self-contained, not app-themeable)
    pub const LAYOUT: Color = Color::rgb(0xA5, 0x56, 0x00); // amber (PALETTE-EXEMPT: devtools chrome palette — deliberately self-contained, not app-themeable)
    pub const PAINT: Color = Color::rgb(0x1F, 0x7A, 0x33); // green (PALETTE-EXEMPT: devtools chrome palette — deliberately self-contained, not app-themeable)
    pub const SIGNAL: Color = Color::rgb(0x7A, 0x33, 0xB2); // purple (PALETTE-EXEMPT: devtools chrome palette — deliberately self-contained, not app-themeable)
    pub const EFFECT: Color = Color::rgb(0x0F, 0x7A, 0x7A); // teal (PALETTE-EXEMPT: devtools chrome palette — deliberately self-contained, not app-themeable)
    pub const DERIVED: Color = Color::rgb(0xB2, 0x2D, 0x5E); // pink/rose (PALETTE-EXEMPT: devtools chrome palette — deliberately self-contained, not app-themeable)
    pub const EVENT: Color = Color::rgb(0x8A, 0x5A, 0x00); // brown-gold (event::dispatch) (PALETTE-EXEMPT: devtools chrome palette — deliberately self-contained, not app-themeable)
    pub const DEFAULT: Color = Color::rgb(0x55, 0x55, 0x5A); // neutral fallback (PALETTE-EXEMPT: devtools chrome palette — deliberately self-contained, not app-themeable)
    /// **Ruling #18** — the "[other]" aggregate-remainder bar (see
    /// [`phase_hue_dark::OTHER`]). Darkened ACHROMATIC grey, legible on
    /// `#F5F5F7`.
    pub const OTHER: Color = Color::rgb(0x5A, 0x5A, 0x5A); // neutral grey (PALETTE-EXEMPT: devtools chrome palette — deliberately self-contained, not app-themeable)
}

/// Resolve a bar's fill: a distinct, WCAG-legible HUE per
/// span phase, discriminated by theme.
///
/// The fill encodes the bar's PHASE (`name`), not its depth — `frame` vs the
/// layout phase (`layout::pass`/`layout::solve`/`layout::commit`) vs the paint
/// phase (`paint::pass`/`widget::paint`) vs the signal phase
/// (`signal::flush`/`signal::set`) vs effect/derived/event bars read as
/// genuinely different HUES (different chroma direction), not as
/// alpha tiers of one hue. The STRUCTURAL STEP spans (`paint::pass`,
/// `signal::flush`, `layout::pass`) are coloured by their phase family — NOT
/// the grey `_` DEFAULT arm — so a post-skip-gate frame whose layout phase is
/// near-zero (the wide `paint::pass` step row dominating) still reads as a
/// ≥3-hue phase map (ruling-14 (A)). `bg` is the resolved pane background (from
/// [`crate::inner::chrome_fallback::resolve_chrome_paint`]); its relative
/// luminance selects the light vs dark hue set so every hue clears
/// dt-contrast-1's WCAG 2.1 AA ≥ 4.5:1 against the background it paints on.
///
/// Fork-agnostic: the `_` arm hands an unknown span name a distinct,
/// legible DEFAULT hue, so a future fork that emits new span names renders
/// them visibly with NO renderer edit. Geometry is untouched — this is
/// purely the fill resolver.
pub(super) fn color_for_phase(name: &str, bg: Color) -> Color {
    // The most readable pole chooses the family, and the same bounded
    // contrast walk strengthens a hue only when a custom pane background
    // needs it. Stock hues stay exact.
    let is_dark = bg.pole() == openapp_style::palette::theme_token::NEUTRAL_SURFACE_WHITE;
    // P4.15.17 / ruling #18 — the synthetic "[other ×N]" aggregate-remainder
    // bar. A MIX of sub-threshold phases, so it carries no single phase hue:
    // a neutral slate, distinct from the grey unknown-phase `_` DEFAULT.
    let hue = if name.starts_with(OTHER_BAR_NAME_PREFIX) {
        if is_dark {
            phase_hue_dark::OTHER
        } else {
            phase_hue_light::OTHER
        }
    } else if is_dark {
        match name {
            "frame" => phase_hue_dark::FRAME,
            // P4.15.17 — ADR §(g) layout-phase span names. The per-root
            // `layout::solve` span + the per-node `layout::commit` span
            // (successors to the retired `layout::pass`-child `widget::layout`)
            // are BOTH the layout phase → amber. The Step-6 layout-pass wrapper
            // `layout::pass` (which now wraps the solve/commit spans on the
            // frame chain) is ALSO the layout phase → amber, so the layout step
            // row + its descendants read as one coherent amber band across
            // Recent / Worst / Aggregate rather than a grey default-arm bar.
            "layout::pass" | "layout::solve" | "layout::commit" => phase_hue_dark::LAYOUT,
            // P4.15.17 / ruling-14 (A) — the STRUCTURAL STEP spans `paint::pass`
            // (Step 8 wrapper, §15.3:5934) and `signal::flush` (Step 4 wrapper,
            // §15.3:6074). Post-swap + post-skip-gate (P4.15.13/.15) these are
            // prominent on the frame chain (a steady warm frame's layout phase
            // is near-zero, so `paint::pass` carries most of the frame width).
            // Color them by their PHASE — paint step → green (same phase family
            // as `widget::paint`); the signal-flush step → purple (same phase
            // family as `signal::set`) — so the flame reads as a coherent ≥3-hue
            // phase map instead of letting these wide step rows fall to the grey
            // `_` DEFAULT arm. RENDER / color-mapping ONLY — production span
            // emission is untouched (P4.15.13 owns the §(g) ring).
            "paint::pass" => phase_hue_dark::PAINT,
            "signal::flush" => phase_hue_dark::SIGNAL,
            "widget::paint" => phase_hue_dark::PAINT,
            "signal::set" => phase_hue_dark::SIGNAL,
            "effect::run" => phase_hue_dark::EFFECT,
            "derived::recompute" => phase_hue_dark::DERIVED,
            "event::dispatch" => phase_hue_dark::EVENT,
            _ => phase_hue_dark::DEFAULT,
        }
    } else {
        match name {
            "frame" => phase_hue_light::FRAME,
            // P4.15.17 — ADR §(g) layout-phase span names (see the dark arm).
            "layout::pass" | "layout::solve" | "layout::commit" => phase_hue_light::LAYOUT,
            // P4.15.17 / ruling-14 (A) — structural step spans (see the dark arm).
            "paint::pass" => phase_hue_light::PAINT,
            "signal::flush" => phase_hue_light::SIGNAL,
            "widget::paint" => phase_hue_light::PAINT,
            "signal::set" => phase_hue_light::SIGNAL,
            "effect::run" => phase_hue_light::EFFECT,
            "derived::recompute" => phase_hue_light::DERIVED,
            "event::dispatch" => phase_hue_light::EVENT,
            _ => phase_hue_light::DEFAULT,
        }
    };
    openapp_style::contrast::seek_contrast(hue, bg.pole(), &[bg], Color::AA_TEXT_CONTRAST)
}

/// Owned snapshot of one [`crate::panes::FlameBar`]. The query object's
/// `FlameBar` carries an owned `String`, its `SpanId`, and its parent
/// `SpanId`. **`id` + `parent` are retained** so the paint stage can
/// derive each bar's ancestry **depth** (the count of `parent` hops back
/// to the local-root `frame` span — "walking the parent chain
/// is causality") and lay the bars out as a depth-stacked icicle instead
/// of the old flat one-row-per-frame Gantt timeline. The collector
/// already keeps the tree (`panes.rs:65-77`/`:137-143`); the renderer no
/// longer throws the ancestry away at the `.map()` site. Lives outside
/// the `with_current_subscriber` closure so the paint loop owns the data
/// (no mutex held during paint).
pub(super) struct FlameBarSnapshot {
    pub(super) name: String,
    /// This bar's span id (the local-root key + the depth-walk start).
    pub(super) id: SpanId,
    /// This bar's parent span id, if any (the depth-walk hop).
    pub(super) parent: Option<SpanId>,
    pub(super) duration_ns: u64,
    pub(super) start_wall_time_ns: u64,
}

/// One laid-out flame bar: the depth-resolved rect the paint
/// loop draws, carrying the bar's name/id/parent/depth/duration so the
/// caller can record both the `(SpanId, Rect)` hit-test rect and the
/// name+ancestry `PaintedBar` twin without re-deriving any geometry. A pure
/// output of [`compute_bar_layout`].
pub(super) struct LaidOutBar {
    pub(super) name: String,
    pub(super) id: SpanId,
    pub(super) parent: Option<SpanId>,
    pub(super) depth: usize,
    pub(super) duration_ns: u64,
    pub(super) rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    /// **The "[other]" aggregate remainder bar.** When
    /// this bar is the synthetic remainder that collapsed ≥2 sub-threshold
    /// siblings (see [`OTHER_COLLAPSE_PX`]), this carries the DISCOVERABLE
    /// breakdown — the bundled span NAMES (incl. `layout::commit` when it lands
    /// sub-threshold) the paint pass surfaces via label/tooltip/inspect. `None`
    /// for an ordinary (non-collapsed) bar. The bar's `duration_ns` (and hence
    /// its honest summed width) is the TRUE SUM of the collapsed members'
    /// durations — never a faked width.
    pub(super) other_members: Option<Vec<String>>,
}

/// The span a click on the bar `hit` drills into.
///
/// An `[other ×N]` remainder bundles slivers under a collector-minted id that
/// no span carries: a drill into that id would filter the flame down to
/// nothing. The click drills into the span that holds the bundled slivers
/// instead. Any other bar drills into itself.
pub(super) fn drill_target(bars: &[LaidOutBar], hit: SpanId) -> Option<SpanId> {
    match bars.iter().find(|bar| bar.id == hit) {
        Some(bar) if bar.other_members.is_some() => bar.parent,
        _ => Some(hit),
    }
}

/// The layers of a flame's bars, lowest first. A higher layer covers a lower
/// one and answers the pointer first. Two kinds of bar can reach into a sibling
/// on their row that comes after them in paint order; drawn in that order the
/// sibling would cover them and take their hover and click.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum PaintLayer {
    /// An ordinary bar, drawn in the recorded outer-to-inner order.
    Full,
    /// An `[other ×N]` remainder wider than a tick. It sits at its first member
    /// and is as wide as all members together, so it covers whatever lies
    /// between them. Drawn once, after the full bars.
    Remainder,
    /// A [`MIN_TICK_PX`] tick: a point event, a sliver floored to stay visible,
    /// or a remainder no wider than that. The floor can reach into the next
    /// sibling, so its ink is drawn again above everything else.
    Tick,
}

impl LaidOutBar {
    /// The layer the bar's ink lies in.
    pub(super) fn paint_layer(&self) -> PaintLayer {
        if self.rect.size.width <= MIN_TICK_PX {
            PaintLayer::Tick
        } else if self.other_members.is_some() {
            PaintLayer::Remainder
        } else {
            PaintLayer::Full
        }
    }
}

/// The full horizontal flame-chart layout the paint pass
/// consumes: the laid-out bars (in paint order, outer-to-inner within a
/// block), each depth-0 `frame` slot's left x-origin, and the window-wide
/// `scale_x`. Pure geometry — no `ctx.painter` touch.
pub(super) struct FlameLayout {
    /// Bars to paint, in observation/paint order (a parent precedes its
    /// children), each already clamped to the icicle containment + viz box.
    pub(super) bars: Vec<LaidOutBar>,
    /// Per-frame-slot left x-origin, keyed by the slot's depth-0 `frame`
    /// span id. The timeline ([`compute_bar_layout`]) budget marker reads
    /// this; the classic flame computes its budget boundary from
    /// the root's painted geometry instead, so this is `#[allow(dead_code)]`
    /// on the default path (the Timeline mode consumes it).
    #[allow(dead_code)]
    pub(super) frame_origin_x: HashMap<SpanId, f32>,
    /// Window-wide wall-time → X scale (`px per ns`). Set by the timeline
    /// ([`compute_bar_layout`]); the classic flame derives child widths from
    /// each parent's painted extent (not a window-wide scale) and reports
    /// `0.0`. `#[allow(dead_code)]` on the default path (Timeline reuses it).
    #[allow(dead_code)]
    pub(super) scale_x: f32,
    /// The viz box's right edge (logical px) — markers clamp to it.
    pub(super) viz_right: f32,
    /// The time ↔ x mapping the bars were laid out with (the axis
    /// ticks, the budget marker and the readout read it).
    pub(super) time_axis: TimeAxis,
    /// Aggregate only: the window's frames this average frame stands for,
    /// and their total duration (the readout names both).
    pub(super) averaged: Option<AveragedFrames>,
}

/// The frames an Aggregate flame averages (see [`FlameLayout::averaged`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct AveragedFrames {
    pub(super) frames: usize,
    pub(super) total_ns: u64,
}

/// Compute the horizontal flame-chart geometry for a window
/// of [`FlameBarSnapshot`]s (a pure MOVE of the inline `paint()` layout —
/// byte-identical math). Returns the laid-out bars + per-frame origins +
/// `scale_x` so the paint module draws them with no geometry of its own.
///
/// `viz_origin_x` / `viz_origin_y` / `viz_width` / `viz_height` describe the
/// visualization box (below the header strip). The caller guarantees `bars`
/// is non-empty.
///
///   - **X** is driven by **wall-time** along a SINGLE window-wide axis.
///     Every bar's left edge is its `start_wall_time_ns` offset from the
///     window start, scaled by a single window-wide `scale_x`; its width is
///     `duration_ns · scale_x`. Successive frames — each starting LATER in
///     wall-time — paint further RIGHT, at DISTINCT left x-origins.
///   - **Y** is driven by ancestry **depth** (parent hops to the local-root
///     `frame`), the ORTHOGONAL stacking axis. `frame` is depth 0; its
///     descendants nest one depth-row BELOW. The layout reads only
/// `parent`, hardcoding no span-name assumption (the fork-agnostic
/// seam). A child's right edge is clamped to its parent's so a
///     child never paints wider than its parent (icicle containment).
///
/// **Timeline mode:** the
/// Timeline OVERVIEW arm (`flame_graph_paint.rs`, the unselected Timeline view)
/// calls this for the X-tiled wall-time chart. The DEFAULT (Recent) view + the
/// Worst / Timeline-selected drills use [`compute_classic_flame_layout`] (the
/// classic single-frame flame).
pub(super) fn compute_bar_layout(
    bars: &[FlameBarSnapshot],
    viz_origin_x: f32,
    viz_origin_y: f32,
    viz_width: f32,
    viz_height: f32,
) -> FlameLayout {
    // (a) `id -> snapshot index` lookup over this window's bars, so the
    // depth walk can follow `parent` hops. A bar whose `parent` is not
    // in this set (its parent fell outside the 60-frame window) is a
    // local root at depth 0.
    let index_of: HashMap<SpanId, usize> =
        bars.iter().enumerate().map(|(i, b)| (b.id, i)).collect();

    // (b) Per-bar ancestry depth: count `parent` hops until `parent` is
    // `None` OR the parent id is not present in this window. Guarded by
    // a visited-set + hop cap (`MAX_DEPTH_HOPS`) so a malformed/cyclic
    // ring cannot infinite-loop (mirrors `panes.rs:117-126`'s bounded
    // walk).
    let mut depths: Vec<usize> = Vec::with_capacity(bars.len());
    for bar in bars {
        let mut depth = 0usize;
        let mut visited: Vec<SpanId> = Vec::new();
        let mut cur = bar.parent;
        while let Some(pid) = cur {
            // Stop at a parent outside this window (local root) or once
            // we have walked too far / revisited (malformed ring).
            if depth >= MAX_DEPTH_HOPS || visited.contains(&pid) {
                break;
            }
            let Some(&parent_idx) = index_of.get(&pid) else {
                break;
            };
            visited.push(pid);
            depth += 1;
            cur = bars[parent_idx].parent;
        }
        depths.push(depth);
    }

    // (c) Window-wide wall-time X scale + per-frame X origins.
    //
    // The horizontal flame chart maps every bar onto ONE shared wall-time
    // X axis. We first find the window's wall-time bounds (earliest
    // local-root start → latest bar end) so a single `scale_x` maps the
    // whole window across 95% of the viz width (the 0.95 keeps right-margin
    // headroom + a place for the per-frame budget reference markers).
    let window_start_ns = bars
        .iter()
        .enumerate()
        .filter(|(i, _)| depths[*i] == 0)
        .map(|(_, b)| b.start_wall_time_ns)
        .min()
        .unwrap_or(0);
    let window_end_ns = bars
        .iter()
        .map(|b| b.start_wall_time_ns.saturating_add(b.duration_ns))
        .max()
        .unwrap_or(window_start_ns)
        .max(window_start_ns.saturating_add(FRAME_BUDGET_NS as u64));
    let window_span_ns = window_end_ns.saturating_sub(window_start_ns).max(1);
    let scale_x = ((viz_width as f64 * 0.95) / window_span_ns as f64) as f32;
    let viz_right = viz_origin_x + viz_width;

    // Per-frame-slot left x-origin, keyed by the slot's local-root id.
    // Built in observation order (local roots ascend in wall-time), so a
    // simple monotonic advance keeps successive slots separated. The paint
    // loop and the per-frame budget reference markers both read each slot's
    // x-origin from this map (single source of truth).
    let mut frame_origin_x: HashMap<SpanId, f32> = HashMap::new();
    let mut next_min_x = viz_origin_x;
    for (i, bar) in bars.iter().enumerate() {
        if depths[i] != 0 {
            continue;
        }
        let wall_x = viz_origin_x
            + ((bar.start_wall_time_ns - window_start_ns) as f64 * scale_x as f64) as f32;
        let origin_x = wall_x.max(next_min_x).min(viz_right);
        frame_origin_x.insert(bar.id, origin_x);
        next_min_x = origin_x + FRAME_SLOT_GAP_X;
    }

    // `painted_right[id]` records each bar's painted right edge as it is
    // laid out, so its own children clamp to it (icicle containment).
    // Because the collector returns bars in observation order (a parent
    // SpanEnter precedes its children), a child always finds its parent's
    // right edge already recorded by the time it is laid out.
    let mut painted_right: HashMap<SpanId, f32> = HashMap::new();
    // The active frame slot's start wall-time + painted x-origin, set on
    // each local-root bar; bars before the first local root are skipped.
    let mut have_frame = false;
    let mut frame_start_ns: u64 = 0;
    let mut frame_origin: f32 = viz_origin_x;

    let mut out: Vec<LaidOutBar> = Vec::with_capacity(bars.len());
    for (i, bar) in bars.iter().enumerate() {
        let depth = depths[i];
        // A **local-root** bar (depth 0 — its parent is not in the rendered
        // set) opens a new frame slot. In the full-window view every depth-0
        // bar is a `frame` span; when DRILLED IN the focused span is the
        // subtree root at depth 0 even when it is a `widget::*` span, so
        // keying the slot-open on depth (NOT the span name) lets the chart
        // render a drilled-into subtree rooted at any span.
        if depth == 0 {
            have_frame = true;
            frame_start_ns = bar.start_wall_time_ns;
            frame_origin = frame_origin_x.get(&bar.id).copied().unwrap_or(viz_origin_x);
        }
        if !have_frame {
            // No local-root span seen yet for this bar; skip (cannot place a
            // bar without its slot root).
            continue;
        }

        // Row Y is driven by ancestry DEPTH (the orthogonal stacking axis),
        // shared across all frames — there is no per-frame Y advance. Stop
        // once a depth-row would fall outside the viz box.
        let row_y = viz_origin_y + (depth as f32) * (ROW_HEIGHT + ROW_GAP);
        if row_y + ROW_HEIGHT > viz_origin_y + viz_height {
            continue;
        }

        // X is the frame slot's origin plus this bar's wall-time offset from
        // the frame start (so a child's left edge sits where it began,
        // within the frame), scaled by the window-wide `scale_x`. Width is
        // proportional to `duration_ns` (AC-2).
        let offset_ns = bar.start_wall_time_ns.saturating_sub(frame_start_ns);
        let mut bar_x = frame_origin + (offset_ns as f64 * scale_x as f64) as f32;
        let mut bar_right = bar_x + ((bar.duration_ns as f64 * scale_x as f64) as f32);

        // Icicle containment: clamp this bar's x-extent within its parent's
        // painted extent so a child never paints past its parent's right
        // edge. Only clamps against a parent that is in this window AND
        // already laid out (parents precede children in observation order).
        if let Some(parent_id) = bar.parent {
            if let Some(&parent_right) = painted_right.get(&parent_id) {
                if bar_x > parent_right {
                    bar_x = parent_right;
                }
                if bar_right > parent_right {
                    bar_right = parent_right;
                }
            }
        }
        // Also clamp to the viz right edge (both left + right, so a
        // far-right slot never paints its degenerate-width marker off the
        // viz box).
        if bar_x > viz_right {
            bar_x = viz_right;
        }
        if bar_right > viz_right {
            bar_right = viz_right;
        }
        // A child with no positive duration still paints a visible marker.
        // **P4.4.3:** the degenerate floor is `MIN_TICK_PX` (a witnessable
        // tick) so a point-event inner bar — most relevantly a `signal::set`
        // event bar (collector-synthesized with `duration_ns = None`) —
        // renders as a visible minimum-width tick per ARCH §15.5, rather
        // than a sub-pixel sliver that rasterizes to nothing. The floor is
        // name-agnostic (keys on the degenerate WIDTH, not the span name)
        // and stays far below the harness's `MIN_BAR_RUN_PX = 24` wide-band
        // threshold, so the in-flight `frame` sliver is still discarded by
        // the depth-witness width filter.
        let bar_w = (bar_right - bar_x).max(MIN_TICK_PX);

        // Record this bar's painted right edge so its own children clamp to
        // it.
        painted_right.insert(bar.id, bar_x + bar_w);

        let bar_rect = Rect {
            origin: Point::new(bar_x, row_y),
            size: Size {
                width: bar_w,
                height: ROW_HEIGHT,
            },
        };
        out.push(LaidOutBar {
            name: bar.name.clone(),
            id: bar.id,
            parent: bar.parent,
            depth,
            duration_ns: bar.duration_ns,
            rect: bar_rect,
            // The TIMELINE overview (`compute_bar_layout`) tiles whole frames
            // along a wall-time axis; the [other] aggregate-remainder collapse
            // (ruling #18) applies to the CLASSIC single-frame flame
            // (`compute_classic_flame_layout`) — the shape Recent / Worst /
            // Aggregate / Timeline-selected all feed — not to this overview.
            other_members: None,
        });
    }

    FlameLayout {
        bars: out,
        frame_origin_x,
        scale_x,
        viz_right,
        // D-14 — `t = 0` is the window's first frame, one window-wide scale.
        time_axis: TimeAxis {
            origin_x: viz_origin_x,
            px_per_ns: f64::from(scale_x),
        },
        averaged: None,
    }
}

// ─── P4.7.14a — classic single-frame flame layout ───────────────────────

/// **Minimum row height (logical px) for a readable classic-flame
/// row.** The Brendan-Gregg reference uses ~16px rows; below ~14px the span
/// name no longer reads. The [`compute_classic_flame_layout`] row-height
/// formula clamps to `[16, 64]`, so every classic-flame row clears the
/// `MIN_READABLE_ROW_H = 14` floor the classic-flame witness asserts.
pub(super) const CLASSIC_MIN_ROW_H: f32 = 16.0;

/// **Maximum classic-flame row height (logical px).** Caps a
/// shallow trace from painting absurdly tall rows (a 1-deep trace would
/// otherwise give a single half-viz-tall bar). 64px keeps a deep trace
/// area-filling while keeping rows legible. The clamp upper bound.
pub(super) const CLASSIC_MAX_ROW_H: f32 = 64.0;

/// Compute the CLASSIC Brendan-Gregg single-frame flame
/// geometry for ONE frame's span subtree.
///
/// This is the DEFAULT (Recent) view's layout ("horizontal
/// stacked bars; outer bar = step, inner bars = widgets/signals/effects …
/// *where did this frame's time go* at a glance"; `docs/CRATES.md` L323). It
/// lays the selected frame's subtree as a classic flame: a near-full-width
/// `frame` ROOT at the base, children stacked ABOVE it (Brendan-Gregg grows
/// UP), each child's width ∝ its duration and clamped ≤ its parent (icicle
/// containment), rows tall enough to read and scaled to FILL the viz
/// vertically, each bar carrying its span name (drawn by the paint pass).
///
/// It produces the SAME [`FlameLayout`] shape as [`compute_bar_layout`] (the
/// horizontal TIMELINE geometry, RETAINED for the Timeline mode),
/// so [`super::flame_graph_paint::paint_flame_graph`] consumes either layout
/// identically. `bars` is the single selected frame's subtree (the caller's
/// Recent / focused-subtree selection feeds it).
///
/// `viz_origin_x` / `viz_origin_y` / `viz_width` / `viz_height` describe the
/// visualization box (below the header strip). The caller guarantees `bars`
/// is non-empty.
///
///   - **Depth** is the bounded `parent`-hop count (reusing the same walk
///     [`compute_bar_layout`] uses: [`MAX_DEPTH_HOPS`] cap + visited-set
///     guard). A bar whose parent is not in the fed set is a local root at
///     depth 0.
///   - **Row height** — `(viz_height / (max_depth + 1)).clamp(16, 64)`, so a
///     deep trace area-fills while a shallow one stays readable. NO inter-row
///     gap (contiguous rows maximize fill; the timeline's `ROW_GAP` is a
///     timeline artifact).
///   - **Y is top-anchored, depth grows downward** — `viz_origin_y + depth ·
///     row_h`, so depth 0 (`frame`) sits at the viz top and deeper children
///     stack CONTIGUOUSLY below it (a depth-1 child's top == its root's bottom,
///     no gutter — the W1(c) contiguity invariant the witness asserts, and the
///     same depth-grows-downward axis the timeline geometry + the witness
///     harness's top-of-viz scan use).
///   - **The depth-0 root spans the full viz width** (`root_w = viz_width`);
///     a child's width is `(duration / parent_duration) · parent_w` at offset
///     `(offset_ns / parent_duration) · parent_w`, then clamped ≤ the parent's
///     painted right edge (icicle containment, the same `painted_right` clamp
///     [`compute_bar_layout`] uses), with the [`MIN_TICK_PX`] floor for
///     degenerate point bars.
pub(super) fn compute_classic_flame_layout(
    bars: &[FlameBarSnapshot],
    viz_origin_x: f32,
    viz_origin_y: f32,
    viz_width: f32,
    viz_height: f32,
) -> FlameLayout {
    // (a) `id -> index` lookup so the depth walk can follow `parent` hops. A
    // bar whose parent is not in this fed subtree is a local root at depth 0.
    let index_of: HashMap<SpanId, usize> =
        bars.iter().enumerate().map(|(i, b)| (b.id, i)).collect();

    // (b) Per-bar ancestry depth — the SAME bounded walk `compute_bar_layout`
    // uses (`MAX_DEPTH_HOPS` cap + visited-set guard against a malformed /
    // cyclic ring).
    let mut depths: Vec<usize> = Vec::with_capacity(bars.len());
    for bar in bars {
        let mut depth = 0usize;
        let mut visited: Vec<SpanId> = Vec::new();
        let mut cur = bar.parent;
        while let Some(pid) = cur {
            if depth >= MAX_DEPTH_HOPS || visited.contains(&pid) {
                break;
            }
            let Some(&parent_idx) = index_of.get(&pid) else {
                break;
            };
            visited.push(pid);
            depth += 1;
            cur = bars[parent_idx].parent;
        }
        depths.push(depth);
    }
    let max_depth = depths.iter().copied().max().unwrap_or(0);

    // (c) Row height — area-fill: divide the viz height across the (max_depth
    // + 1) rows, clamped to a readable band. NO inter-row gap (contiguous rows
    // maximize fill AND keep W1(c) contiguity trivially satisfied).
    let row_h = (viz_height / (max_depth + 1) as f32).clamp(CLASSIC_MIN_ROW_H, CLASSIC_MAX_ROW_H);

    let viz_right = viz_origin_x + viz_width;

    // `painted_right[id]` / `painted_x[id]` record each laid-out bar's painted
    // x-extent so its own children clamp to it (icicle containment). Built in
    // observation order (a parent precedes its children — the collect order),
    // so a child always finds its parent already recorded.
    let mut painted_right: HashMap<SpanId, f32> = HashMap::new();
    let mut painted_x: HashMap<SpanId, f32> = HashMap::new();
    // The selected root's painted x-origin (for the budget-marker placement).
    let mut frame_origin_x: HashMap<SpanId, f32> = HashMap::new();

    let mut out: Vec<LaidOutBar> = Vec::with_capacity(bars.len());
    // P4.15.17 / ruling #18 — the HONEST (pre-`MIN_TICK_PX`-floor) painted width
    // per emitted bar, parallel to `out`, consumed by the [other] collapse pass.
    let mut honest_widths: Vec<f32> = Vec::with_capacity(bars.len());
    for (i, bar) in bars.iter().enumerate() {
        let depth = depths[i];

        // Bottom-anchored Y (classic Brendan-Gregg, matching the reference
        // flame): depth 0 (`frame`) sits at the viz BASE; deeper children stack
        // CONTIGUOUSLY ABOVE it (a depth-1 child's bottom == its depth-0 root's
        // top — adjacent rows differ by exactly `row_h`, no gutter), so the
        // silhouette grows UPWARD. A row that would climb above the viz top (a
        // trace deeper than the area-fill clamp budgeted for) is skipped.
        let row_y = viz_origin_y + viz_height - ((depth + 1) as f32) * row_h;
        if row_y < viz_origin_y - 0.5 {
            continue;
        }

        let (bar_x, bar_right) = if depth == 0 {
            // The depth-0 root spans the full viz width (the base every child
            // stacks on). No 0.95 right-margin reserve (unlike the timeline) —
            // the classic flame's budget marker is a baseline annotation on the
            // bar stack, not a window-wide gridline.
            (viz_origin_x, viz_right)
        } else {
            // Child width ∝ duration, positioned at its in-parent offset, both
            // relative to the parent's PAINTED extent (icicle). The parent's
            // recorded `painted_x` / `painted_right` give its painted width;
            // the offset + duration fractions of the parent's REAL duration map
            // into that painted span. R4: derive the in-parent offset from
            // `start_wall_time_ns` (no `start_offset_in_parent_ns` field).
            match bar.parent {
                Some(parent_id)
                    if painted_right.contains_key(&parent_id)
                        && painted_x.contains_key(&parent_id) =>
                {
                    let parent_x = painted_x[&parent_id];
                    let parent_right = painted_right[&parent_id];
                    let parent_w = (parent_right - parent_x).max(0.0);
                    // The parent's REAL duration drives the fractions. Fall
                    // back to this bar's own duration if the parent is a
                    // degenerate point (duration 0) so we never divide by 0.
                    let parent_dur = index_of
                        .get(&parent_id)
                        .map(|&pi| bars[pi].duration_ns)
                        .unwrap_or(0);
                    let parent_dur_f = if parent_dur > 0 {
                        parent_dur as f64
                    } else {
                        bar.duration_ns.max(1) as f64
                    };
                    let parent_start = index_of
                        .get(&parent_id)
                        .map(|&pi| bars[pi].start_wall_time_ns)
                        .unwrap_or(0);
                    let offset_ns = bar.start_wall_time_ns.saturating_sub(parent_start);
                    let mut child_x =
                        parent_x + (offset_ns as f64 / parent_dur_f * parent_w as f64) as f32;
                    let mut child_right =
                        child_x + (bar.duration_ns as f64 / parent_dur_f * parent_w as f64) as f32;
                    // Icicle containment: never paint past the parent's right
                    // edge (the same clamp `compute_bar_layout` applies).
                    if child_x > parent_right {
                        child_x = parent_right;
                    }
                    if child_right > parent_right {
                        child_right = parent_right;
                    }
                    (child_x, child_right)
                }
                // A depth-≥1 bar whose parent is not yet laid out (shouldn't
                // happen in observation order) falls back to a degenerate tick
                // at the viz origin so it still records a rect.
                _ => (viz_origin_x, viz_origin_x),
            }
        };

        // Clamp to the viz right edge (so a far-right degenerate marker never
        // paints off the viz box).
        let bar_x = bar_x.min(viz_right);
        let bar_right = bar_right.min(viz_right);
        // P4.15.17 / ruling #18 — the HONEST (pre-floor) painted width, the
        // duration-derived extent BEFORE the `MIN_TICK_PX` visibility floor. The
        // [other] collapse pass below keys sub-threshold-ness on this honest
        // width (a sliver the floor would otherwise inflate to a misleading
        // 3px tick), and the remainder bar's width is the TRUE SUM of these.
        let honest_w = (bar_right - bar_x).max(0.0);
        // Degenerate point bars still paint a visible `MIN_TICK_PX` tick.
        let bar_w = honest_w.max(MIN_TICK_PX);

        painted_x.insert(bar.id, bar_x);
        painted_right.insert(bar.id, bar_x + bar_w);
        if depth == 0 {
            frame_origin_x.insert(bar.id, bar_x);
        }

        let bar_rect = Rect {
            origin: Point::new(bar_x, row_y),
            size: Size {
                width: bar_w,
                height: row_h,
            },
        };
        out.push(LaidOutBar {
            name: bar.name.clone(),
            id: bar.id,
            parent: bar.parent,
            depth,
            duration_ns: bar.duration_ns,
            rect: bar_rect,
            other_members: None,
        });
        honest_widths.push(honest_w);
    }

    // P4.15.17 / ruling #18 — collapse sub-threshold siblings into a synthetic
    // "[other ×N]" remainder bar per sibling group (the classic flame
    // remainder-bar pattern). Honest, never faked: the remainder's width is the
    // TRUE SUM of its members' honest widths.
    let out = collapse_sub_threshold_siblings(out, &honest_widths, row_h);

    // D-14 — the root spans the viz, so `t = 0` is its left edge and its whole
    // duration is the viz width (every child was placed with this scale).
    let root_ns = bars
        .iter()
        .zip(&depths)
        .find(|(_, depth)| **depth == 0)
        .map_or(1, |(bar, _)| bar.duration_ns.max(1));
    let time_axis = TimeAxis {
        origin_x: viz_origin_x,
        px_per_ns: f64::from(viz_width) / root_ns as f64,
    };

    FlameLayout {
        bars: out,
        frame_origin_x,
        // The classic flame derives child widths from each parent's painted
        // extent, not a window-wide `scale_x`; the budget marker (Step D) is
        // bound to the bar stack, so `scale_x` is unused by the classic paint
        // path. Reported for shape-compatibility with `compute_bar_layout`.
        scale_x: 0.0,
        viz_right,
        time_axis,
        averaged: None,
    }
}

/// **Collapse sub-threshold siblings into one honest
/// "[other ×N]" remainder bar per sibling group.**
///
/// The classic flame remainder-bar pattern. Within each sibling group (the
/// depth-≥1 bars sharing one parent id), a member is "sub-threshold" iff its
/// HONEST painted width (`honest_widths[i]`, the duration-derived extent BEFORE
/// the [`MIN_TICK_PX`] floor) is `< OTHER_COLLAPSE_PX` AND it carries a positive
/// duration (a `duration_ns == 0` point-event tick — e.g. a synthesized
/// `signal::set` — is EXEMPT: it is a deliberate `MIN_TICK_PX` point marker,
/// kept visible). When a group has ≥2 sub-threshold members they are
/// REPLACED by ONE synthetic remainder bar:
///   - **width = the TRUE SUM of the members' honest widths** (never faked),
///     floored to a visible [`MIN_TICK_PX`] tick and clamped to the viz, placed
///     at the LEFTMOST collapsed member's x;
///   - `duration_ns` = the TRUE SUM of the members' durations;
///   - `name = "[other ×N]"` (N = member count);
///   - `other_members` = the bundled span NAMES (the DISCOVERABLE breakdown the
///     paint pass surfaces incl. `layout::commit` when it lands here);
///   - depth + parent = the group's (shared) depth + parent;
///   - a deterministic synthetic id (high-bit-set, collision-free with real
///     ids) so hit-test/inspect can key on it.
///
/// A single sub-threshold sibling (or a group with `< 2`) is left UNCHANGED —
/// collapsing one bar gains nothing. NO individual phase's width is faked; only
/// the COLLECTIVE remainder becomes visible at its honest aggregate width. The
/// non-collapsed bars keep their original order/geometry. Depth-0 bars are never
/// collapsed (a root has no siblings in the classic single-frame flame).
fn collapse_sub_threshold_siblings(
    bars: Vec<LaidOutBar>,
    honest_widths: &[f32],
    row_h: f32,
) -> Vec<LaidOutBar> {
    // Group the indices of depth-≥1 bars by parent id, preserving first-seen
    // order so the emit is deterministic. A bar with no parent (depth-0 root)
    // is never grouped.
    let mut groups: Vec<(SpanId, Vec<usize>)> = Vec::new();
    let mut group_of: HashMap<SpanId, usize> = HashMap::new();
    for (i, bar) in bars.iter().enumerate() {
        let Some(parent_id) = bar.parent else {
            continue;
        };
        match group_of.get(&parent_id) {
            Some(&g) => groups[g].1.push(i),
            None => {
                group_of.insert(parent_id, groups.len());
                groups.push((parent_id, vec![i]));
            }
        }
    }

    // Indices to drop (collapsed members) + the synthetic remainder bars to
    // append, keyed by the position of the FIRST collapsed member so the
    // remainder slots into the group's place (stable order).
    let mut drop: Vec<bool> = vec![false; bars.len()];
    let mut remainder_at: HashMap<usize, LaidOutBar> = HashMap::new();
    let mut synthetic_seq: u64 = 0;

    for (parent_id, members) in &groups {
        // Sub-threshold members: honest width below the collapse floor AND a
        // positive duration (point-event ticks are exempt — kept visible).
        let subs: Vec<usize> = members
            .iter()
            .copied()
            .filter(|&i| {
                let b = &bars[i];
                b.duration_ns > 0 && honest_widths[i] < OTHER_COLLAPSE_PX
            })
            .collect();
        if subs.len() < 2 {
            continue; // nothing to aggregate (0 or 1 sliver)
        }

        // Honest aggregate: SUM the members' honest widths + durations. Place
        // the remainder at the leftmost collapsed member's x; the depth/row_y
        // are the group's (every member shares depth + row).
        let summed_w: f32 = subs.iter().map(|&i| honest_widths[i]).sum();
        let summed_dur: u64 = subs
            .iter()
            .map(|&i| bars[i].duration_ns)
            .fold(0u64, u64::saturating_add);
        let left_x = subs
            .iter()
            .map(|&i| bars[i].rect.origin.x)
            .fold(f32::INFINITY, f32::min);
        let row_y = bars[subs[0]].rect.origin.y;
        let depth = bars[subs[0]].depth;
        // The discoverable breakdown — the bundled span names (incl.
        // `layout::commit` when sub-threshold). Sorted for a stable tooltip.
        let mut members_names: Vec<String> = subs.iter().map(|&i| bars[i].name.clone()).collect();
        members_names.sort();
        let count = subs.len();

        synthetic_seq += 1;
        let synthetic_id = SpanId::synthetic(
            // Mix the parent id so two sibling groups never collide.
            parent_id
                .as_u64()
                .wrapping_mul(0x9E37_79B9)
                .wrapping_add(synthetic_seq),
        );

        // The parent's painted right edge (icicle containment — the remainder
        // bar, like any child, never paints past its parent). The parent is in
        // `bars` (it precedes its children), found by id.
        let parent_right = bars
            .iter()
            .find(|b| b.id == *parent_id)
            .map(|p| p.rect.origin.x + p.rect.size.width)
            .unwrap_or(f32::INFINITY);
        // Honest summed width, floored to a visible tick; clamped so the bar
        // never extends past the parent's right edge (the members' summed honest
        // width is ≤ the parent's, but the tick floor + a leftmost-x origin could
        // otherwise nudge a degenerate remainder over the edge).
        let width = (summed_w.max(MIN_TICK_PX)).min((parent_right - left_x).max(MIN_TICK_PX));
        let rect = Rect {
            origin: Point::new(left_x, row_y),
            size: Size {
                width,
                height: row_h,
            },
        };
        for &i in &subs {
            drop[i] = true;
        }
        remainder_at.insert(
            subs[0],
            LaidOutBar {
                name: format!("[other ×{count}]"),
                id: synthetic_id,
                parent: Some(*parent_id),
                depth,
                duration_ns: summed_dur,
                rect,
                other_members: Some(members_names),
            },
        );
    }

    if remainder_at.is_empty() {
        return bars; // no group collapsed — byte-identical to the input
    }

    // Emit: keep every non-dropped bar in order; where a group's FIRST collapsed
    // member sat, splice in the remainder bar (so it lands in the group's place,
    // after its parent — the containment-clamp order `compute_classic_flame_layout`
    // requires, since the remainder shares its members' depth which is ≥1).
    let mut result: Vec<LaidOutBar> = Vec::with_capacity(bars.len());
    for (i, bar) in bars.into_iter().enumerate() {
        if let Some(rem) = remainder_at.remove(&i) {
            result.push(rem);
        }
        if !drop[i] {
            result.push(bar);
        }
    }
    result
}

// ─── P4.7.14d — Aggregate merge (same-stack collapse across the window) ──────

/// Merge every depth-0 `frame` slot's tree across the window
/// into ONE synthetic tree, keyed by root-to-node NAME path.
///
/// AGGREGATE mode is the canonical Brendan-Gregg "sum identical stacks" view:
/// it collapses same-call-stack spans across the WHOLE window into one classic
/// flame so the WIDEST bars are the hottest call paths integrated over the
/// whole window (not just one frame's tree, which Recent/Worst answer).
///
/// **Merge key = the root-to-node NAME path.** Two bars merge iff their full
/// root-to-node sequence of span NAMES is identical (e.g.
/// `["frame", "paint::pass", "widget::paint"]`). A merged node's `duration_ns`
/// is the SUM of every merged node's `duration_ns`; one merged bar exists per
/// distinct NAME path. NAME path (not id path) is the only key under which the
/// per-frame copies collide (real `SpanId`s differ every frame), which is
/// exactly the aggregate intent and makes the cross-frame SUM well-defined.
///
/// **Synthetic tree shape.** The merged result is the merged nodes in
/// parent-before-child order, ready for [`compute_classic_flame_layout`]: each
/// merged node carries the LAST path segment as its `name` (so `color_for_phase`
/// + the per-bar label resolve unchanged), a deterministic synthetic
/// [`SpanId::synthetic`] (high-bit-set, collision-free with real ids), its
/// `parent` = the synthetic id of its path PREFIX (or `None` for a root path),
/// and its summed `duration_ns`. `start_wall_time_ns` is `0` (classic layout
/// lays children by `duration_ns / parent.duration_ns`, NOT by wall-time offset
/// — R4: there is no per-parent offset field).
///
/// `slots: &[Vec<FlameBarSnapshot>]` is one `Vec` per depth-0 `frame` slot (the
/// group-by-frame buckets the paint pass builds). Returns the merged bars in
/// parent-before-child order (a parent precedes its children — the order
/// `compute_classic_flame_layout`'s containment clamp requires).
///
/// **Edge cases.** A zero-duration point bar merges into a synthetic node that
/// may still sum to 0 → [`MIN_TICK_PX`]'s width floor keeps it visible (no
/// special-case). A single-slot window degenerates to that one slot's tree (the
/// merge of one frame is that frame). An empty `slots` returns an empty `Vec`.
pub(super) fn aggregate_merge(slots: &[Vec<FlameBarSnapshot>]) -> Vec<FlameBarSnapshot> {
    /// One accumulated merged node, keyed by its root-to-node NAME path. Its
    /// parent link is NOT stored here — it is derived in the emit pass from the
    /// path key's prefix (the parent path), once every distinct path has a
    /// minted id.
    struct MergedNode {
        /// Last path segment — the node's painted/colored/labeled name.
        name: String,
        /// The synthetic id minted for this distinct path.
        id: SpanId,
        /// Summed `duration_ns` across every merged occurrence.
        duration_ns: u64,
        /// Parent-first emit order (the seq this node was first seen at).
        order: usize,
    }

    // Path → accumulated node. The key is the `\u{1f}`-joined NAME path (a
    // cheap-to-hash unit-separator join; `\u{1f}` cannot appear in a span name).
    let mut acc: HashMap<String, MergedNode> = HashMap::new();
    // Running synthetic-id / order counter (deterministic given the parent-first
    // walk over each slot). Each DISTINCT path gets one stable synthetic id.
    let mut seq: u64 = 0;

    for slot in slots {
        // (a) `id -> index` over THIS slot's bars so the per-bar NAME path can
        // be reconstructed by walking the `parent` chain to the slot root.
        let index_of: HashMap<SpanId, usize> =
            slot.iter().enumerate().map(|(i, b)| (b.id, i)).collect();

        for bar in slot {
            // (b) Reconstruct this bar's root-to-node NAME path (root segment
            // first) by walking its `parent` chain — the SAME bounded walk the
            // depth derivation uses (`MAX_DEPTH_HOPS` cap + visited-set guard
            // against a malformed / cyclic ring).
            let mut chain: Vec<&str> = vec![bar.name.as_str()];
            let mut cur = bar.parent;
            let mut hops = 0usize;
            let mut visited: Vec<SpanId> = Vec::new();
            while let Some(pid) = cur {
                if hops >= MAX_DEPTH_HOPS || visited.contains(&pid) {
                    break;
                }
                let Some(&pi) = index_of.get(&pid) else {
                    break;
                };
                visited.push(pid);
                hops += 1;
                chain.push(slot[pi].name.as_str());
                cur = slot[pi].parent;
            }
            // `chain` is node→root; reverse to root→node (root segment first).
            chain.reverse();

            // (c) The path key — the unit-separator join of the NAME path. The
            // parent link is derived in the emit pass from this key's prefix.
            let path_key = chain.join("\u{1f}");

            // (d) Accumulate. On a path COLLISION, ADD the duration into the
            // existing node; the first occurrence seeds it with a fresh
            // synthetic id + emit order.
            if let Some(node) = acc.get_mut(&path_key) {
                node.duration_ns = node.duration_ns.saturating_add(bar.duration_ns);
            } else {
                let id = SpanId::synthetic(seq);
                let order = seq as usize;
                seq += 1;
                acc.insert(
                    path_key,
                    MergedNode {
                        name: bar.name.clone(),
                        id,
                        duration_ns: bar.duration_ns,
                        order,
                    },
                );
            }
        }
    }

    // (e) Resolve each node's parent synthetic id from its path prefix, then
    // emit in parent-before-child (seed/`order`) order. We rebuild a `path →
    // id` map first, then a `path → parent path` is derivable by splitting.
    let id_of_path: HashMap<String, SpanId> = acc.iter().map(|(k, n)| (k.clone(), n.id)).collect();

    // Collect (order, path) so we can emit deterministically parent-first.
    let mut ordered: Vec<(usize, String)> = acc.iter().map(|(k, n)| (n.order, k.clone())).collect();
    ordered.sort_by_key(|(order, _)| *order);

    let mut out: Vec<FlameBarSnapshot> = Vec::with_capacity(ordered.len());
    for (_, path_key) in ordered {
        let node = &acc[&path_key];
        // Parent path = the key with its last `\u{1f}`-segment dropped.
        let parent = match path_key.rfind('\u{1f}') {
            Some(cut) => id_of_path.get(&path_key[..cut]).copied(),
            None => None,
        };
        out.push(FlameBarSnapshot {
            name: node.name.clone(),
            id: node.id,
            parent,
            duration_ns: node.duration_ns,
            // Classic layout ignores wall-time offset (lays children by
            // duration ratio); the merge has no meaningful wall clock.
            start_wall_time_ns: 0,
        });
    }
    out
}

// ─── P4.15.17 / ruling #18 — deterministic structural __test-support seam ──────

/// **One laid-out flame bar in a DETERMINISTIC
/// structural view.** The public, timing-independent projection of a
/// `LaidOutBar` (which is `pub(super)`) the flame witnesses assert
/// against: the bar's `name` / `depth` / `duration_ns`, its painted width +
/// left x (DERIVED from the caller's chosen durations — deterministic, NOT
/// wall-clock timing), its resolved phase color, and the `[other]` breakdown.
///
/// This is the structural surface: a witness drives a
/// synthetic frame through the EXACT production layout
/// (`compute_classic_flame_layout`) + color (`color_for_phase`) + `[other]`
/// collapse path and asserts presence / nesting / depth / ordering /
/// monotonicity / the `layout::commit`-amber-and-bundled guardrail / the
/// `[other]`-width-equals-true-sum invariant — none of which depend on
/// run-to-run timing, so the flame flake dies by construction.
#[derive(Debug, Clone)]
#[cfg(any(test, feature = "__test-support"))]
pub struct StructuralFlameBar {
    /// Span/phase name (`"frame"`, `"layout::commit"`, `"[other ×N]"`, …).
    pub name: String,
    /// Ancestry depth (0 = root `frame`; ≥1 = nested).
    pub depth: usize,
    /// The (caller-chosen, deterministic) duration this bar's width derives
    /// from. For an `[other ×N]` bar this is the TRUE SUM of its members.
    pub duration_ns: u64,
    /// The painted width (logical px) — proportional to `duration_ns` within a
    /// sibling group (the monotonicity PROPERTY), never an absolute clock read.
    pub width: f32,
    /// The painted left x (logical px).
    pub x: f32,
    /// The resolved phase color (`color_for_phase`) — deterministic, keyed on
    /// `name` + the pane background.
    pub color: Color,
    /// `Some(member_names)` iff this is the synthetic `[other ×N]` remainder bar
    /// (the discoverable breakdown — the bundled sub-threshold span names, incl.
    /// `layout::commit`). `None` for an ordinary bar.
    pub other_members: Option<Vec<String>>,
}

/// **Lay out a synthetic frame through the REAL
/// production classic-flame layout + color + `[other]` collapse, returning a
/// DETERMINISTIC structural view.**
///
/// `nodes` is `(name, parent_index, duration_ns)` in parent-before-child order
/// (`parent_index = None` for the depth-0 root; `Some(i)` references an EARLIER
/// node). The function synthesizes contiguously-offset [`FlameBarSnapshot`]s,
/// runs [`compute_classic_flame_layout`] over the standard pane viz box, and
/// projects each laid-out bar to a [`StructuralFlameBar`] with its resolved
/// [`color_for_phase`] color. Because the geometry is derived purely from the
/// caller's chosen durations (NOT a wall clock), the result is byte-identical
/// run-to-run — the structural witness the flame cells assert against.
///
/// `#[doc(hidden)]` — a __test-support seam, exposed via `pub use
/// inner::test_support` paths; not part of the supported render API.
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub fn structural_layout_for_test(
    nodes: &[(&str, Option<usize>, u64)],
    viz_width: f32,
    viz_height: f32,
    bg: Color,
) -> Vec<StructuralFlameBar> {
    // Synthesize snapshots: each node gets a distinct synthetic id; children
    // start at their parent's running offset so the in-parent offsets are
    // well-formed (contiguous siblings).
    let mut snaps: Vec<FlameBarSnapshot> = Vec::with_capacity(nodes.len());
    let mut ids: Vec<SpanId> = Vec::with_capacity(nodes.len());
    // Running start offset per node id (so siblings lay out contiguously).
    let mut next_child_start: HashMap<SpanId, u64> = HashMap::new();
    for (i, (name, parent_idx, dur)) in nodes.iter().enumerate() {
        let id = SpanId::synthetic(0x4000_0000 + i as u64 + 1);
        ids.push(id);
        let (parent, start) = match parent_idx {
            None => (None, 0u64),
            Some(pi) => {
                let pid = ids[*pi];
                let s = next_child_start.get(&pid).copied().unwrap_or(0);
                next_child_start.insert(pid, s + *dur);
                (Some(pid), s)
            }
        };
        next_child_start.entry(id).or_insert(start);
        snaps.push(FlameBarSnapshot {
            name: (*name).to_string(),
            id,
            parent,
            duration_ns: *dur,
            start_wall_time_ns: start,
        });
    }
    let layout = compute_classic_flame_layout(&snaps, 0.0, 0.0, viz_width, viz_height);
    layout
        .bars
        .iter()
        .map(|b| StructuralFlameBar {
            name: b.name.clone(),
            depth: b.depth,
            duration_ns: b.duration_ns,
            width: b.rect.size.width,
            x: b.rect.origin.x,
            color: color_for_phase(&b.name, bg),
            other_members: b.other_members.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    //! **Per-phase hue WCAG legibility.**
    //!
    //! The companion to the rendered-output phase-hue pixel witness: the
    //! *legibility* half. Every per-phase hue
    //! [`color_for_phase`] can return MUST clear the WCAG 2.1 AA ≥ 4.5:1
    //! floor against the pane background it paints on, in BOTH themes —
    //! riding the same precedent `chrome_fallback.rs`'s
    //! `root_default_fallback_pairs_light_text_with_dark_grey` test sets
    //! (assert `wcag_contrast_ratio(color, bg) >= 4.5`). A second test
    //! proves the hues are genuinely DISTINCT in chroma (not just brightness
    //! tiers), the unit-level mirror of the rendered hue-distinctness check.

    use super::*;

    /// The cascaded dark backdrop (`Theme::dark().background`).
    const BG_DARK_THEME: Color = Color::rgb(0x1E, 0x1E, 0x1E);
    /// The `resolve_chrome_paint` dark-grey fallback — the background the
    /// production-shape pixel-witness actually drives.
    const BG_DARK_FALLBACK: Color = Color::rgb(0x33, 0x33, 0x36);
    /// The cascaded light backdrop (`Theme::light().background`).
    const BG_LIGHT_THEME: Color = Color::rgb(0xF5, 0xF5, 0xF7);

    /// Every canonical phase name `color_for_phase` maps, plus an unknown
    /// name that exercises the fork-agnostic `_` default arm.
    const PHASES: &[&str] = &[
        "frame",
        // P4.15.17 — ADR §(g) layout-phase span names (both → amber).
        "layout::solve",
        "layout::commit",
        "widget::paint",
        "signal::set",
        "effect::run",
        "derived::recompute",
        "event::dispatch",
        "definitely::not::a::known::phase", // → default arm
    ];

    // SEAM-TEST-TAXONOMY: cell=D7 × L2; kind=behavioural; mechanism=actual phase-hue resolution remains readable on the two middle-band pane backgrounds that the independent 0.5 split misclassified
    #[test]
    fn phase_hues_clear_aa_in_the_middle_band() {
        for &name in PHASES {
            for bg in [Color::rgb(119, 119, 119), Color::rgb(128, 128, 128)] {
                let hue = color_for_phase(name, bg);
                assert!(
                    hue.contrast_against(bg) >= Color::AA_TEXT_CONTRAST,
                    "phase {name} on {bg:?}: hue {hue:?} only clears {}",
                    hue.contrast_against(bg)
                );
            }
        }
    }

    /// **AC-2.** Each per-phase hue clears WCAG 2.1 AA ≥ 4.5:1 against its
    /// pane background. The DARK set (selected when `bg` is dark) is checked
    /// against BOTH the cascaded dark backdrop and the `#333336` chrome
    /// fallback; the LIGHT set against the light backdrop. Asserted via the
    /// dt-contrast-1 helper (`wcag_contrast_ratio`), NOT mere hex
    /// inequality.
    #[test]
    fn per_phase_hues_clear_wcag_aa_in_both_themes() {
        // Dark hue set (selected by a dark bg) on BOTH dark backgrounds.
        for &name in PHASES {
            for bg in [BG_DARK_THEME, BG_DARK_FALLBACK] {
                let hue = color_for_phase(name, bg);
                let ratio = (hue).contrast_against(bg);
                assert!(
                    ratio >= 4.5,
                    "[P4.7.13a] dark-theme hue for phase {name:?} must clear \
                     WCAG AA ≥4.5:1 against bg {bg:?}; got {ratio:.2}:1 \
                     (hue {hue:?})",
                );
                // Opaque fill — a hue that alpha-blended back toward the
                // background would re-introduce the monochrome smear.
                assert_eq!(
                    hue.a(),
                    0xFF,
                    "[P4.7.13a] phase {name:?} hue must be a full-alpha SOLID \
                     fill (alpha-blending re-introduces the monochrome \
                     defect); got alpha {:#x}",
                    hue.a(),
                );
            }
        }
        // Light hue set (selected by the light bg) on the light backdrop.
        for &name in PHASES {
            let hue = color_for_phase(name, BG_LIGHT_THEME);
            let ratio = (hue).contrast_against(BG_LIGHT_THEME);
            assert!(
                ratio >= 4.5,
                "[P4.7.13a] light-theme hue for phase {name:?} must clear \
                 WCAG AA ≥4.5:1 against the light backdrop {BG_LIGHT_THEME:?}; \
                 got {ratio:.2}:1 (hue {hue:?})",
            );
            assert_eq!(hue.a(), 0xFF, "[P4.7.13a] light hue must be opaque");
        }
    }

    /// **Rendered-hue mirror (unit level).** The per-phase hues are genuinely
    /// DISTINCT in chroma DIRECTION — not one hue at several brightness
    /// tiers. Uses the same normalized-chroma measure the rendered-output
    /// phase-hue witness applies:
    /// subtract the achromatic floor, normalize to unit L1, cluster. The
    /// six colored phases (`frame` / layout / paint / signal / effect /
    /// derived) yield ≥ 3 distinct directions — proving the map is not a
    /// monochrome ramp — in BOTH themes.
    #[test]
    fn per_phase_hues_are_chromatically_distinct() {
        /// Normalized chroma direction (achromatic floor removed, unit-L1).
        /// `None` if the color is effectively grey (no usable hue).
        fn hue_direction(c: Color) -> Option<[f32; 3]> {
            let r = c.r() as f32;
            let g = c.g() as f32;
            let b = c.b() as f32;
            let min = r.min(g).min(b);
            let (cr, cg, cb) = (r - min, g - min, b - min);
            let sum = cr + cg + cb;
            if sum < 18.0 {
                return None;
            }
            Some([cr / sum, cg / sum, cb / sum])
        }
        fn same_hue(a: [f32; 3], b: [f32; 3]) -> bool {
            (a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs() <= 0.18
        }
        fn count_distinct(colors: &[Color]) -> usize {
            let mut clusters: Vec<[f32; 3]> = Vec::new();
            for &c in colors {
                if let Some(dir) = hue_direction(c) {
                    if !clusters.iter().any(|cl| same_hue(*cl, dir)) {
                        clusters.push(dir);
                    }
                }
            }
            clusters.len()
        }

        // The six colored phases (exclude `event::dispatch`/default which
        // may be near a neighbor; the witness needs ≥3 and these alone prove
        // it richly).
        let colored = [
            "frame",
            "layout::commit", // ADR §(g) layout-phase (P4.15.17)
            "widget::paint",
            "signal::set",
            "effect::run",
            "derived::recompute",
        ];
        for bg in [BG_DARK_THEME, BG_LIGHT_THEME] {
            let colors: Vec<Color> = colored.iter().map(|n| color_for_phase(n, bg)).collect();
            let distinct = count_distinct(&colors);
            assert!(
                distinct >= 3,
                "[P4.7.13a] per-phase hues must be chromatically distinct \
                 (≥3 directions, not a brightness ramp) for bg {bg:?}; got \
                 {distinct}",
            );
        }
    }

    // ─── P4.15.17 / ruling #18 — the honest "[other]" aggregate remainder bar ──

    /// Build a `FlameBarSnapshot` with the given id/parent/duration. Starts are
    /// laid contiguously by the caller via explicit `start`.
    fn snap(id: u64, parent: Option<u64>, start: u64, dur: u64, name: &str) -> FlameBarSnapshot {
        FlameBarSnapshot {
            name: name.to_string(),
            id: SpanId::synthetic(id),
            parent: parent.map(SpanId::synthetic),
            duration_ns: dur,
            start_wall_time_ns: start,
        }
    }

    /// The viz box the unit fixtures lay out into (a representative pane viz).
    const VIZ_W: f32 = 776.0;
    const VIZ_H: f32 = 552.0;

    /// **Honest collapse.** A depth-0 `frame` (1000ns) with one WIDE child
    /// (`paint::pass`, 940ns → ~726px) and FOUR tiny sub-threshold children
    /// (`layout::commit` ×2 + two unknown slivers, each 2ns → ~1.5px, below the
    /// 4px collapse floor) must collapse the FOUR slivers into ONE `"[other ×4]"`
    /// remainder bar whose width == the TRUE SUM of their honest widths, with the
    /// bundled names (incl. `layout::commit`) discoverable in `other_members`.
    /// The wide `paint::pass` child is NOT collapsed.
    #[test]
    fn sub_threshold_siblings_collapse_to_one_honest_other_bar() {
        let bars = vec![
            snap(1, None, 0, 1000, "frame"),
            snap(2, Some(1), 0, 940, "paint::pass"),
            snap(3, Some(1), 940, 2, "layout::commit"),
            snap(4, Some(1), 942, 2, "layout::commit"),
            snap(5, Some(1), 944, 2, "derived::recompute"),
            snap(6, Some(1), 946, 2, "effect::run"),
        ];
        let layout = compute_classic_flame_layout(&bars, 0.0, 0.0, VIZ_W, VIZ_H);

        // Exactly ONE remainder bar, collapsing the 4 slivers.
        let others: Vec<&LaidOutBar> = layout
            .bars
            .iter()
            .filter(|b| b.other_members.is_some())
            .collect();
        assert_eq!(
            others.len(),
            1,
            "exactly one [other] remainder bar; saw {} (names {:?})",
            others.len(),
            layout.bars.iter().map(|b| &b.name).collect::<Vec<_>>()
        );
        let other = others[0];
        assert_eq!(other.name, "[other ×4]", "count-labeled remainder name");
        // The discoverable breakdown carries every bundled name, incl. commit.
        let members = other.other_members.as_ref().unwrap();
        assert_eq!(members.len(), 4, "breakdown lists all 4 members");
        let commit_count = members.iter().filter(|n| *n == "layout::commit").count();
        assert_eq!(commit_count, 2, "layout::commit bundled into [other]");
        assert!(members.contains(&"derived::recompute".to_string()));
        assert!(members.contains(&"effect::run".to_string()));

        // HONEST width: the remainder's duration == the TRUE SUM of members.
        assert_eq!(other.duration_ns, 8, "summed duration honest (2+2+2+2)");
        // The wide paint::pass child survives uncollapsed.
        assert!(
            layout
                .bars
                .iter()
                .any(|b| b.name == "paint::pass" && b.other_members.is_none()),
            "the wide paint::pass child is NOT collapsed"
        );
        // No `layout::commit` survives as its own bar (both were sub-threshold).
        assert!(
            !layout.bars.iter().any(|b| b.name == "layout::commit"),
            "both sub-threshold layout::commit spans folded into [other]"
        );
    }

    /// **The remainder width is the TRUE SUM — never faked.** With a degenerate
    /// 0×0.95 reserve-free root the depth-1 child widths are exactly
    /// `(dur/parent_dur)·parent_w`; the remainder's painted width must equal the
    /// SUM of the collapsed members' honest widths (within float tolerance), NOT
    /// any inflated/faked value.
    #[test]
    fn other_bar_width_equals_true_sum_of_member_honest_widths() {
        let bars = vec![
            snap(1, None, 0, 1000, "frame"),
            snap(2, Some(1), 0, 970, "paint::pass"),
            snap(3, Some(1), 970, 3, "layout::commit"),
            snap(4, Some(1), 973, 3, "a::sliver"),
            snap(5, Some(1), 976, 3, "b::sliver"),
        ];
        // honest width per 3ns sliver = 3/1000 * 776 ≈ 2.328px (< 4px floor).
        let layout = compute_classic_flame_layout(&bars, 0.0, 0.0, VIZ_W, VIZ_H);
        let other = layout
            .bars
            .iter()
            .find(|b| b.other_members.is_some())
            .expect("a remainder bar formed (3 slivers)");
        let per = 3.0 / 1000.0 * VIZ_W; // ≈ 2.328
        let true_sum = (3.0 * per).max(MIN_TICK_PX); // honest sum, floored to a visible tick
        assert!(
            (other.rect.size.width - true_sum).abs() < 0.5,
            "remainder width {} must equal the TRUE SUM of members ≈{true_sum} \
             (3 × {per:.3}px), never a faked width",
            other.rect.size.width
        );
    }

    /// **A click on the `[other ×N]` bar drills into the span that holds it.**
    /// The remainder's id is minted by the layout and names no span, so a drill
    /// into it would leave the flame empty; every other bar drills into itself.
    #[test]
    fn a_click_on_the_other_bar_drills_into_the_span_that_holds_it() {
        let bars = vec![
            snap(1, None, 0, 1000, "frame"),
            snap(2, Some(1), 0, 970, "paint::pass"),
            snap(3, Some(1), 970, 3, "layout::commit"),
            snap(4, Some(1), 973, 3, "a::sliver"),
            snap(5, Some(1), 976, 3, "b::sliver"),
        ];
        let layout = compute_classic_flame_layout(&bars, 0.0, 0.0, VIZ_W, VIZ_H);
        let other = layout
            .bars
            .iter()
            .find(|b| b.other_members.is_some())
            .expect("a remainder bar formed (3 slivers)");
        assert!(
            bars.iter().all(|b| b.id != other.id),
            "the remainder's id names no span of the frame"
        );
        assert_eq!(
            drill_target(&layout.bars, other.id),
            other.parent,
            "the remainder drills into the span that holds the bundled slivers"
        );
        assert_eq!(other.parent, Some(bars[0].id), "that span is the frame");
        let pass = layout
            .bars
            .iter()
            .find(|b| b.name == "paint::pass")
            .expect("the wide child");
        assert_eq!(
            drill_target(&layout.bars, pass.id),
            Some(pass.id),
            "an ordinary bar drills into itself"
        );
    }

    /// **A single sub-threshold sibling is NOT collapsed** (collapsing one bar
    /// gains nothing — the remainder bar appears only at ≥2 members).
    #[test]
    fn single_sub_threshold_sibling_is_not_collapsed() {
        let bars = vec![
            snap(1, None, 0, 1000, "frame"),
            snap(2, Some(1), 0, 997, "paint::pass"),
            snap(3, Some(1), 997, 3, "layout::commit"),
        ];
        let layout = compute_classic_flame_layout(&bars, 0.0, 0.0, VIZ_W, VIZ_H);
        assert!(
            layout.bars.iter().all(|b| b.other_members.is_none()),
            "one sub-threshold sibling alone forms no [other] bar"
        );
        assert!(
            layout.bars.iter().any(|b| b.name == "layout::commit"),
            "the lone sub-threshold commit bar survives as itself"
        );
    }

    /// **Point-event ticks (`duration_ns == 0`) are EXEMPT** — a `signal::set`
    /// inner bar stays visible as a `MIN_TICK_PX` tick, never folded into
    /// [other], even when several share a parent.
    #[test]
    fn zero_duration_point_events_are_exempt_from_collapse() {
        let bars = vec![
            snap(1, None, 0, 1000, "frame"),
            snap(2, Some(1), 0, 994, "paint::pass"),
            // Two zero-duration signal::set ticks + two tiny duration-bearing
            // slivers. Only the slivers collapse; the ticks survive.
            snap(3, Some(1), 994, 0, "signal::set"),
            snap(4, Some(1), 994, 0, "signal::set"),
            snap(5, Some(1), 994, 3, "layout::commit"),
            snap(6, Some(1), 997, 3, "layout::commit"),
        ];
        let layout = compute_classic_flame_layout(&bars, 0.0, 0.0, VIZ_W, VIZ_H);
        let signal_ticks = layout
            .bars
            .iter()
            .filter(|b| b.name == "signal::set")
            .count();
        assert_eq!(
            signal_ticks, 2,
            "both zero-duration signal::set ticks stay visible (exempt)"
        );
        let others: Vec<&LaidOutBar> = layout
            .bars
            .iter()
            .filter(|b| b.other_members.is_some())
            .collect();
        assert_eq!(others.len(), 1, "the 2 duration-bearing slivers collapse");
        assert!(
            others[0]
                .other_members
                .as_ref()
                .unwrap()
                .iter()
                .all(|n| n == "layout::commit"),
            "only the duration-bearing slivers, never the point-event ticks"
        );
    }

    /// **The [other] hue is neutral (no false chroma) yet distinct from the
    /// background + the grey DEFAULT.** It must register as "no hue" under the
    /// same chroma-direction measure the rendered-hue witness uses (so the remainder bar never
    /// inflates the distinct-hue count) AND clear WCAG AA against the pane bg.
    #[test]
    fn other_bar_hue_is_neutral_and_legible() {
        fn hue_direction(c: Color) -> Option<[f32; 3]> {
            let r = c.r() as f32;
            let g = c.g() as f32;
            let b = c.b() as f32;
            let min = r.min(g).min(b);
            let (cr, cg, cb) = (r - min, g - min, b - min);
            let sum = cr + cg + cb;
            if sum < 18.0 {
                return None;
            }
            Some([cr / sum, cg / sum, cb / sum])
        }
        for bg in [BG_DARK_THEME, BG_DARK_FALLBACK, BG_LIGHT_THEME] {
            let hue = color_for_phase("[other ×3]", bg);
            // Near-achromatic → no usable hue direction (won't masquerade as a
            // distinct phase in the p4_7_13 count).
            assert!(
                hue_direction(hue).is_none(),
                "[other] hue must read as neutral (no chroma direction) for bg \
                 {bg:?}; got {hue:?}"
            );
            assert!(
                (hue).contrast_against(bg) >= 4.5,
                "[other] hue must clear WCAG AA against bg {bg:?}; got {:.2}",
                (hue).contrast_against(bg)
            );
            assert_eq!(hue.a(), 0xFF, "[other] hue is an opaque solid fill");
        }
    }

    /// **Non-collapsing input is byte-identical.** When no sibling group has ≥2
    /// sub-threshold members, the layout is unchanged (the collapse pass is a
    /// no-op — the regression guard against the collapse perturbing ordinary
    /// flames).
    #[test]
    fn no_sub_threshold_group_leaves_layout_unchanged() {
        let bars = vec![
            snap(1, None, 0, 1000, "frame"),
            snap(2, Some(1), 0, 500, "paint::pass"),
            snap(3, Some(1), 500, 500, "layout::commit"),
        ];
        let layout = compute_classic_flame_layout(&bars, 0.0, 0.0, VIZ_W, VIZ_H);
        assert!(
            layout.bars.iter().all(|b| b.other_members.is_none()),
            "no remainder bar when all siblings are above the collapse floor"
        );
        assert_eq!(layout.bars.len(), 3, "all 3 bars preserved 1:1");
    }
}
