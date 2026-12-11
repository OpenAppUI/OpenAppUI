//! Phase 6.6 AIRTIGHT — fix unit **reactive** regression witnesses (band-aid
//! immune). Three confirmed bugs from the Wave-1 hunt ledger:
//!
//! - **RTP-1** (`text.rs`) — a reactive `Text::color` write must enqueue ONLY a
//!   `(id, PaintOnly)` widget-dirty edge, NEVER a `(id, LayoutAffecting)` edge.
//!   Pre-fix, the MEASURE-path style builder `layout_text_style` resolved color
//!   via a SUBSCRIBING `.get()`, so a color write under the reconciler's
//!   `push_widget_tracking(id, LayoutAffecting)` scope registered a
//!   LayoutAffecting subscriber → a spurious relayout. Color does not change the
//!   measured box (re-shaping yields an identical `Size`), so the relayout is
//!   wrong-granularity over-invalidation. The fix resolves color in the measure
//!   path WITHOUT subscribing (`.peek()`), while the paint path keeps `.get()`.
//!
//! - **RTP-2** (`progress.rs`) — a NaN determinate fraction must publish a
//!   FINITE AccessKit numeric value (`Some(0.0)`), consistent with the `"0%"`
//!   percent readout. Pre-fix, the accessibility read used a bare
//!   `.clamp(0.0, 1.0)`, which is a NO-OP on NaN (`f32::clamp` compares, and all
//!   NaN comparisons are false), so `fraction_as_f64(NaN) == f64::NAN` shipped
//!   into `numeric.value` while `format_percent(NaN) == "0%"` — divergent
//!   announcements + a non-finite f64 reaching `accesskit::Node::set_numeric_value`.
//!
//! - **RTP-3** (`text.rs`) — an explicit `Text::font_size(N)` override (static OR
//!   reactive) must honor the accessibility `text_scale` the no-override path
//!   already honors. Pre-fix, the three shaping helpers resolved the override as
//!   `self.font_size.unwrap_or(theme.font_size)`, attaching the `text_scale`
//!   multiply ONLY to the `None` fallback (`scaled_theme`'s pre-scaled
//!   `theme.font_size`) — so a `.font_size(20.0)` Text rendered 1.0× at every
//!   `text_scale`, freezing user-sized headings/captions out of the low-vision
//!   affordance.
//!
//! DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::{Color, Painter};
use openapp_platform::WindowId;
use openapp_signals::{FieldTag, Signal, SignalRuntime, SignalScope};
use openapp_style::{AccessibilityPreferences, ComputedStyle};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::Styled;
use openapp_widgets::{text, ProgressBar}; // CARD A7 — text-family style-PROPERTY builders come from this trait

#[allow(unused_imports)]
use crate::common;
use common::on_main;

fn cid(raw: u64) -> WidgetId {
    WidgetId::from_raw(NonZeroU64::new(raw).unwrap())
}

// ───────────────────────────────────────────────────────────────────────────
// RTP-1 — a reactive Text::color write enqueues ONLY a (id, PaintOnly) edge,
// NEVER a (id, LayoutAffecting) edge. We exercise the MEASURE path under the
// reconciler's `push_widget_tracking(id, LayoutAffecting)` scope (the exact
// scope `shadow.rs` wraps `measure_context` + `Renderable::layout` in), then
// write the bound color signal and read the REAL pending-widget-dirty queue.
// ───────────────────────────────────────────────────────────────────────────

#[test]
fn reactive_text_color_write_does_not_enqueue_layout_affecting_edge_rtp1() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let theme = ComputedStyle::root_default();
            let color = Signal::<Color>::new(Color::rgb(10, 20, 30));
            let w = text("hello").color(color.clone());
            let id = cid(0x3333);

            // Drive the MEASURE path under the reconciler's LayoutAffecting
            // tracking scope (shadow.rs site-1/site-2 guard) — exactly how the
            // connected-tree reconciler invokes `measure_context`.
            SignalRuntime::clear_pending_widget_dirty();
            {
                let _g = SignalRuntime::push_widget_tracking(id, FieldTag::LayoutAffecting);
                if let Some(measure) = w.measure_context(&openapp_widget::MeasureCtx::new(
                    &theme,
                    openapp_geo::LayoutDirection::Ltr,
                    1.0,
                )) {
                    let _ = measure(openapp_widget::MeasureInput::new(Some(200.0), None)).size;
                }
            }
            // Drop the construction-time edges; observe ONLY the post-write edge.
            SignalRuntime::clear_pending_widget_dirty();

            color.set(Color::rgb(200, 100, 50));

            let edges = SignalRuntime::peek_pending_widget_dirty();
            let layout_edge = edges
                .iter()
                .any(|(wid, tag)| *wid == id && *tag == FieldTag::LayoutAffecting);
            SignalRuntime::clear_pending_widget_dirty();

            assert!(
                !layout_edge,
                "RTP-1 — a bound `Text::color` write must NOT enqueue a \
                 (id, LayoutAffecting) edge. Color is a paint-only concern: it \
                 does not change the measured glyph box, so resolving it via a \
                 SUBSCRIBING `.get()` in the MEASURE-path style builder \
                 (`layout_text_style`) — which runs under \
                 `push_widget_tracking(id, LayoutAffecting)` — registers a \
                 spurious LayoutAffecting subscriber and triggers a wasteful \
                 relayout (the strongest-tag reduce makes LayoutAffecting swallow \
                 the PaintOnly tag). The measure path must read color WITHOUT \
                 subscribing (`.peek()`); only the PAINT path subscribes. AP#18: \
                 reverting the measure-path `.peek()` → `.get()` re-introduces the \
                 edge → RED. Observed edges: {edges:?}"
            );
        });
    });
}

// ───────────────────────────────────────────────────────────────────────────
// RTP-2 — a NaN determinate fraction publishes a FINITE AccessKit numeric value
// (Some(0.0)), consistent with the "0%" percent readout. The accessibility read
// must finitize NaN before the publish.
// ───────────────────────────────────────────────────────────────────────────

#[test]
fn progressbar_nan_fraction_publishes_finite_numeric_value_rtp2() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let bar = ProgressBar::new(Signal::new(f32::NAN));
            let node = <ProgressBar as Widget>::accessibility(&bar)
                .expect("determinate ProgressBar publishes an accessibility node");

            let numeric = node
                .state
                .numeric
                .expect("a determinate ProgressBar carries a numeric range");
            let value = numeric.value.expect("the numeric range carries a value");

            assert!(
                value.is_finite(),
                "RTP-2 — a NaN determinate fraction must publish a FINITE \
                 AccessKit numeric value, not NaN. The bare \
                 `self.progress.peek().clamp(0.0, 1.0)` is a NO-OP on NaN \
                 (f32::clamp compares; all NaN comparisons are false), so a \
                 non-finite f64 ships into `accesskit::Node::set_numeric_value` \
                 unguarded. Got value={value}."
            );
            assert_eq!(
                value, 0.0,
                "RTP-2 — a NaN determinate fraction must saturate to 0.0 (the \
                 module's documented out-of-range saturate contract), matching \
                 the '0%' readout. Got value={value}."
            );

            // The two announced values must AGREE: numeric 0.0 and readout "0%".
            assert_eq!(
                node.value.as_deref(),
                Some("0%"),
                "RTP-2 — the human-readable percent readout for a NaN fraction is \
                 '0%' (format_percent saturates NaN via the float→int cast). The \
                 numeric value (0.0) and the readout ('0%') must announce the SAME \
                 progress. Got readout={:?}.",
                node.value
            );
        });
    });
}

// ───────────────────────────────────────────────────────────────────────────
// RTP-3 — an explicit `Text::font_size(N)` override honors the accessibility
// `text_scale` (the no-override path already does). Drives the real
// Runtime::layout + paint walk and reads the recorded DrawParagraph width.
// ───────────────────────────────────────────────────────────────────────────

const RTP3_CONTENT: &str = "Hello world";
const RTP3_OVERRIDE_SIZE: f32 = 20.0;
const RTP3_EPS: f32 = 0.01;

/// Render a bare `text(CONTENT).font_size(OVERRIDE)` under `scale` and return
/// the first recorded DrawParagraph width (the shaped-ink width).
fn override_paragraph_width(scale: f32, seed: u64) -> f32 {
    let mut prefs = AccessibilityPreferences::default();
    prefs.text_scale = scale;
    AccessibilityPreferences::set_system_for_test(prefs);

    let node: Box<dyn Widget> = Box::new(text(RTP3_CONTENT).font_size(RTP3_OVERRIDE_SIZE));
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    let mut cs = ComputedStyle::root_default();
    cs.font_size = 16.0;
    runtime.set_theme(cs);
    let (root_id, _h) = runtime.insert_dyn_scoped(node);
    runtime.set_root(root_id);
    runtime.layout(Size {
        width: 400.0,
        height: 200.0,
    });
    let mut painter = MockPainter::new();
    runtime.paint(&mut painter as &mut dyn Painter);
    let w = painter
        .paragraph_calls()
        .map(|(_, size)| size.width)
        .next()
        .expect("the override Text leaf shaped a paragraph");

    AccessibilityPreferences::set_system_for_test(AccessibilityPreferences::default());
    w
}

#[test]
fn text_explicit_font_size_override_honors_text_scale_rtp3() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };

            let scale = 1.5_f32;
            let base = override_paragraph_width(1.0, 0xB001);
            let scaled = override_paragraph_width(scale, 0xB002);

            assert!(
                base > 1.0,
                "RTP-3 — degenerate base paragraph width {base}; the host font \
                 collection yields zero-width advances and the scale ratio would \
                 be vacuous. Re-run on a host with real system fonts."
            );

            let ratio = scaled / base;
            assert!(
                (ratio - scale).abs() < RTP3_EPS,
                "RTP-3 — a `text(...).font_size({RTP3_OVERRIDE_SIZE})` override must \
                 render {scale}× as wide at text_scale={scale} as at text_scale=1.0 \
                 (the override participates in the same accessibility text_scale the \
                 no-override path honors). Got ratio {ratio} (width {scaled} vs \
                 {base}). 1.0 means the explicit font_size bypasses text_scale — \
                 the resolution attaches the multiply only to the None fallback. \
                 AP#18: reverting the override-scaling makes the ratio 1.0 → RED."
            );
        });
    });
}
