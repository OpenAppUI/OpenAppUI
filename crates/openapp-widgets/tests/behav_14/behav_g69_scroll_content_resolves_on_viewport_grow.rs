//! **G69 (card F7) — a `ScrollArea`'s content root RE-SOLVES when the viewport
//! GROWS, not only when it shrinks.**
//!
//! # The bug (GAPS G69)
//!
//! A default (vertical) `scroll_area` solves its content as a SEPARATE detached
//! root whose CROSS (X) axis budget is the viewport width (`shadow.rs` content-
//! root solve). To make an undeclared `FillContainer` / `column` root FILL that
//! budget (so a wrapping `Text` reflows instead of running off one line), the
//! solve stamps the content node's `size.width = Length(vp_w)`. The stamp used
//! to decide "undeclared" from the taffy node's LIVE `size.width == Auto` — but
//! reconcile is DIRTY-SCOPED: a resize driven by an OUTER growth (a sidebar-rail
//! drag / a `container.width` signal widening the viewport) dirties the outer
//! box but NOT the detached scroll content subtree, so the content node keeps
//! the `Length(vp_w_prev)` stamp from the previous solve. The live check then
//! misfires (`Length` is not `Auto`), the preserve arm freezes the stamp, and:
//!
//!  - on a **SHRINK** the `max_size` cap (which DOES track `vp_w`) clamps the
//!    frozen `Length` down → narrowing looks correct;
//!  - on a **GROW** the smaller stale `Length` BINDS below the larger cap → the
//!    content stays at the PRE-GROWTH width. Only growth is dropped — the exact
//!    G69 asymmetry. In the app a user bubble stayed pinned at `x 76..220`
//!    under a 420px panel after the rail widened from 230.
//!
//! Same stale-definite-stamp family as G59/FT1's `own_size_pin_size`: a clean-
//! unvisited node keeps last frame's `Length` and freezes redistribution.
//!
//! # The fix (root cause)
//!
//! Decide "undeclared" from the widget's DECLARED `layout_style().width` (STABLE
//! across solves — the declaration, not the node's prior-pass mutated `size`),
//! mirroring FT1. An UNDECLARED (`Auto`/None) content root is ALWAYS re-filled
//! to the CURRENT `vp_w` every solve (so a grow re-wraps in the same frame the
//! ordinary siblings do); only a developer-DECLARED definite width is preserved.
//!
//! # Witnesses
//!
//! 1. `grow_rewraps_content_to_wider_viewport` (RED at HEAD) — the repro spec:
//!    grow the container → content.width == the new (wider) viewport width AND
//!    the wrapped height SHRINKS (narrower lines gone / re-wrapped wider).
//! 2. `narrow_then_grow_round_trip` (RED at HEAD) — narrow→grow→narrow returns
//!    to the narrow wrap each way; the middle grow tracks the wider viewport.
//! 3. `grow_while_scrolled_keeps_offset_clamped` (RED at HEAD) — after a grow
//!    re-wraps to a SHORTER content, the scroll offset is re-clamped into the
//!    new (smaller) range; never negative, never past the new bottom.
//! 4. `no_relayout_loop_at_fixed_viewport` (guard) — the fix converges: repeated
//!    solves at a fixed viewport produce bit-identical content_size (no feedback
//!    oscillation the always-restamp could otherwise introduce).
//! 5. `declared_width_child_unaffected_by_grow` (guard) — a content root with a
//!    developer-DECLARED width is NOT stretched to fill on grow (the declared-
//!    preserve path stays intact).
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! CARGO_TARGET_DIR=/tmp/openapp-tgt-g69 \
//!   cargo test -p openapp-widgets --features __test-support \
//!   --test behav_g69_scroll_content_resolves_on_viewport_grow
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::Dimension;
use openapp_widget::{
    FlexDirection, LayoutStyle, PaintCtx, Renderable, Runtime, Sizable, TaffyStyleContribution,
    Widget, WidgetArena,
};
use openapp_widgets::{container, scroll_area, text, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// A long sentence WITH break opportunities. Its one-line natural width (≈1111px)
/// far exceeds the test viewports, so it WRAPS to whatever definite width the
/// content root receives — the discriminator between one-line and wrapped, and
/// between a narrow wrap (many lines) and a wide one (fewer lines).
const LONG: &str = "The quick brown fox jumps over the lazy dog while the \
     industrious beavers construct an elaborate dam across the rushing mountain \
     stream near the ancient forest clearing at dawn";

const WINDOW: Size = Size {
    width: 900.0,
    height: 260.0,
};

// ── The outer container whose width GROWS (the sidebar-rail stand-in) ────
//
// A column whose OWN width is a `Signal<f32>` (read in `layout_style`, so ONLY
// this widget subscribes to it) and that cross-STRETCHES its single child.
// Growing the signal grows only this box — the detached scroll content subtree
// is NEVER dirtied, exactly reproducing the dirty-scoped resize G69 needs.
// `width()`/`height()` on the real `Sizable` builders are build-time-fixed
// (`impl Into<Dimension>`, no signal), so a reactively-grown container IS a
// signal-driven `layout_style` like this — the faithful vehicle, not a band-aid.
struct WidthBox {
    width: Signal<f32>,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl WidthBox {
    fn new(width: Signal<f32>, child: Box<dyn Widget>) -> Self {
        Self {
            width,
            inline: vec![child],
            ids: Vec::new(),
        }
    }
}
impl Renderable for WidthBox {
    fn paint(
        &self,
        _c: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for WidthBox {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "WidthBox"
    }
    fn layout_style(&self) -> LayoutStyle {
        LayoutStyle::default()
            .with_width(Dimension::Px(self.width.get()))
            .with_height(Dimension::Px(WINDOW.height))
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        for child in std::mem::take(&mut self.inline) {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::flex(FlexDirection::Column))
    }
}

fn surface() -> skia_safe::Surface {
    let info =
        skia_safe::ImageInfo::new_n32_premul((WINDOW.width as i32, WINDOW.height as i32), None);
    let mut s = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
    s.canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    s
}

/// One connected layout + paint pass at the CURRENT `WidthBox` width.
fn frame(runtime: &mut Runtime) {
    let mut painter = openapp_paint::test_support::build_test_painter(surface());
    runtime.layout(WINDOW);
    runtime.paint(&mut painter);
}

/// A harness: `scroll_area(build_content())` cross-stretched inside a
/// signal-width `WidthBox`. Returns the `Runtime`, the width `Signal`, and a
/// cloned `ScrollController` OBSERVER for reading committed `content_size` /
/// `viewport_size` / `offset`.
fn harness<W: Widget + 'static>(
    tag: u64,
    initial_w: f32,
    build_content: impl FnOnce() -> W,
) -> (Runtime, Signal<f32>, ScrollController) {
    let controller = ScrollController::new();
    let observer = controller.clone();
    let width = Signal::new(initial_w);

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(tag).unwrap()));
    let area = runtime.scope_run(|| scroll_area(build_content()).with_controller(controller));
    let root = WidthBox::new(width.clone(), Box::new(area) as Box<dyn Widget>);
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(root) as Box<dyn Widget>);
    runtime.set_root(id);
    (runtime, width, observer)
}

// ════════════════════════════════════════════════════════════════════════
// Witness 1 — the repro spec: GROW re-wraps to the wider viewport (RED@HEAD).
// ════════════════════════════════════════════════════════════════════════
#[test]
fn grow_rewraps_content_to_wider_viewport() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut runtime, width, obs) =
                harness(0x6900_0001, 200.0, || container().body(text(LONG)));

            frame(&mut runtime);
            let narrow_c = obs.content_size_signal().get();
            let narrow_vp = obs.viewport_size_signal().get();
            // Vacuity guard: at 200px the paragraph genuinely wrapped to several
            // lines (a multi-line block), and content fills the viewport width.
            let single_line = 40.0_f32; // generous upper bound for one text line
            assert!(
                narrow_c.height > 2.0 * single_line,
                "fixture/vacuity: at the NARROW viewport the paragraph must wrap \
                 to multiple lines (content.height {} must exceed 2 lines ≈ {}); \
                 otherwise the grow re-wrap is untestable.",
                narrow_c.height,
                2.0 * single_line
            );
            assert!(
                (narrow_c.width - narrow_vp.width).abs() <= 1.0,
                "fixture: the FillContainer content should FILL the narrow \
                 viewport width (content.width {} ≈ viewport.width {}).",
                narrow_c.width,
                narrow_vp.width
            );

            // GROW the outer container 200 → 500 (only WidthBox dirties).
            width.set(500.0);
            let _ = runtime.flush_signals();
            frame(&mut runtime);
            let wide_c = obs.content_size_signal().get();
            let wide_vp = obs.viewport_size_signal().get();

            // The viewport genuinely grew.
            assert!(
                wide_vp.width > narrow_vp.width + 100.0,
                "fixture: the viewport must have GROWN (was {}, now {}).",
                narrow_vp.width,
                wide_vp.width
            );
            // CORE G69: content.width RE-SOLVES to the new (wider) viewport
            // width — NOT frozen at the pre-growth 200. (RED at HEAD: content
            // stays ≈200.)
            assert!(
                (wide_c.width - wide_vp.width).abs() <= 1.0,
                "G69: after the viewport GREW to {}, the content root must \
                 re-solve to FILL it — content.width ({}) must equal the new \
                 viewport width ({}), not stay frozen at the pre-growth width \
                 ({}). A frozen content.width is the G69 bug (only shrink \
                 re-solved).",
                wide_vp.width,
                wide_c.width,
                wide_vp.width,
                narrow_c.width
            );
            // And the paragraph RE-WRAPPED wider → fewer lines → shorter (the
            // brief's "narrower lines gone"). A width-only stamp that clipped
            // would leave the height at the narrow wrap and FAIL here.
            assert!(
                wide_c.height < narrow_c.height,
                "G69: a wider viewport must RE-WRAP the paragraph to FEWER, \
                 wider lines — content.height must SHRINK (narrow {} → wide {}). \
                 An unchanged height means the text kept the narrow wrap (the \
                 content root never re-solved).",
                narrow_c.height,
                wide_c.height
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// Witness 2 — narrow → grow → narrow round trip (RED@HEAD on the grow leg).
// ════════════════════════════════════════════════════════════════════════
#[test]
fn narrow_then_grow_round_trip() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut runtime, width, obs) =
                harness(0x6900_0002, 220.0, || container().body(text(LONG)));

            frame(&mut runtime);
            let a = obs.content_size_signal().get();
            let a_vp = obs.viewport_size_signal().get();

            width.set(560.0);
            let _ = runtime.flush_signals();
            frame(&mut runtime);
            let b = obs.content_size_signal().get();
            let b_vp = obs.viewport_size_signal().get();

            width.set(220.0);
            let _ = runtime.flush_signals();
            frame(&mut runtime);
            let c = obs.content_size_signal().get();

            // The middle (grow) state tracks the wider viewport.
            assert!(
                (b.width - b_vp.width).abs() <= 1.0 && b.width > a_vp.width + 100.0,
                "round-trip: the grown state's content.width ({}) must track the \
                 wider viewport ({}), not the narrow {}.",
                b.width,
                b_vp.width,
                a_vp.width
            );
            // Returning to the narrow width restores the narrow wrap EXACTLY
            // (both the filled width and the wrapped height).
            assert!(
                (c.width - a.width).abs() <= 0.5 && (c.height - a.height).abs() <= 0.5,
                "round-trip: narrowing BACK must restore the original narrow \
                 wrap — got width {} vs {}, height {} vs {}. A hysteresis here \
                 means a stale stamp survived a grow→narrow cycle.",
                c.width,
                a.width,
                c.height,
                a.height
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// Witness 3 — a GROW that re-wraps SHORTER keeps the scroll offset clamped.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn grow_while_scrolled_keeps_offset_clamped() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // A NARROW viewport wraps a LONG paragraph (3× the sentence) tall
            // enough to overflow the 260px window and give real scroll range.
            let tall = format!("{LONG} {LONG} {LONG}");
            let (mut runtime, width, obs) =
                harness(0x6900_0003, 150.0, move || container().body(text(tall)));

            frame(&mut runtime);
            let narrow_c = obs.content_size_signal().get();
            let vp = obs.viewport_size_signal().get();
            let narrow_max = (narrow_c.height - vp.height).max(0.0);
            assert!(
                narrow_max > 0.0,
                "fixture: the narrow wrap must OVERFLOW the {}px window for a \
                 real scroll range (content.height {} ≤ viewport.height {}).",
                vp.height,
                narrow_c.height,
                vp.height
            );

            // Scroll to the bottom, then re-settle so the offset is pinned at
            // the narrow max.
            obs.scroll_to_bottom();
            obs.scroll_by(openapp_geo::space::Point::<openapp_geo::space::Content>::ZERO);
            frame(&mut runtime);
            let scrolled = obs.offset_signal().peek();
            assert!(
                scrolled.y > 0.0,
                "fixture: after scroll_to_bottom the offset must be positive \
                 (got {:?}).",
                scrolled
            );

            // GROW → re-wraps to FEWER lines → SHORTER content → SMALLER max.
            width.set(520.0);
            let _ = runtime.flush_signals();
            frame(&mut runtime);
            // The standard re-settle call the field rustdoc documents.
            obs.scroll_by(openapp_geo::space::Point::<openapp_geo::space::Content>::ZERO);
            frame(&mut runtime);

            let wide_c = obs.content_size_signal().get();
            let wide_vp = obs.viewport_size_signal().get();
            let wide_max = (wide_c.height - wide_vp.height).max(0.0);
            let off = obs.offset_signal().peek();

            // The content actually re-solved shorter/wider (RED@HEAD: it would
            // stay the tall narrow wrap).
            assert!(
                wide_c.height < narrow_c.height,
                "G69: the grow must re-wrap SHORTER (content.height {} → {}).",
                narrow_c.height,
                wide_c.height
            );
            // The offset stays SANE: never negative, never past the new bottom.
            assert!(
                off.y.is_finite() && off.y >= 0.0 && off.y <= wide_max + 0.5,
                "G69: after a grow that shrank the content, the scroll offset \
                 must be re-clamped into the new range [0, {}] — got offset.y \
                 {} (content.height {}, viewport.height {}).",
                wide_max,
                off.y,
                wide_c.height,
                wide_vp.height
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// Witness 4 — the fix CONVERGES: no relayout loop at a fixed viewport.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn no_relayout_loop_at_fixed_viewport() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut runtime, width, obs) =
                harness(0x6900_0004, 300.0, || container().body(text(LONG)));

            // Establish the wide state, then re-solve MANY times unchanged.
            frame(&mut runtime);
            width.set(600.0);
            let _ = runtime.flush_signals();
            frame(&mut runtime);
            let settled = obs.content_size_signal().get();

            for i in 0..6 {
                frame(&mut runtime);
                let c = obs.content_size_signal().get();
                assert!(
                    c.width.to_bits() == settled.width.to_bits()
                        && c.height.to_bits() == settled.height.to_bits(),
                    "convergence: repeated solves at a FIXED viewport must leave \
                     content_size bit-stable — pass {} gave {:?} vs settled {:?}. \
                     Drift/oscillation would mean the always-restamp fix created \
                     a feedback loop.",
                    i,
                    c,
                    settled
                );
            }
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// Witness 5 — a DECLARED-width content root is NOT stretched to fill on grow.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn declared_width_child_unaffected_by_grow() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const DECLARED: f32 = 120.0;
            // A content root with an EXPLICIT `.width(120)` — the declared-
            // preserve path. It must keep 120 under BOTH viewport widths.
            let (mut runtime, width, obs) = harness(0x6900_0005, 200.0, || {
                container().width(DECLARED).height(80.0).body(text("Fixed"))
            });

            frame(&mut runtime);
            let a = obs.content_size_signal().get();
            assert!(
                (a.width - DECLARED).abs() <= 0.5,
                "fixture: a `.width(120)` content root should report content.width \
                 ≈ 120 at the narrow viewport, got {}.",
                a.width
            );

            width.set(560.0);
            let _ = runtime.flush_signals();
            frame(&mut runtime);
            let b = obs.content_size_signal().get();
            assert!(
                (b.width - DECLARED).abs() <= 0.5,
                "declared-preserve: a developer-DECLARED width (120) must NOT be \
                 stretched to fill when the viewport grows — content.width must \
                 stay ≈ 120, got {}. The G69 fix must only re-fill UNDECLARED \
                 content roots.",
                b.width
            );
        });
    });
}
