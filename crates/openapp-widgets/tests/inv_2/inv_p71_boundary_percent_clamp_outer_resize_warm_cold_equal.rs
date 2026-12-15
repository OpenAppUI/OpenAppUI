//! Phase 7.1 **T4-b F1-A fix** — a `layout_boundary()` with a DEFINITE
//! `Length × Length` `size` but a `Percent` `max_width` CLAMP is NON-definite
//! (the clamp is outer-driven), so it is EXCLUDED from the p7-1-32 boundary-root
//! split and reflows EXACTLY like an UNFLAGGED tree across a viewport resize that
//! crosses the clamp transition in BOTH directions.
//!
//! ╔═══════════════════════════════════════════════════════════════════╗
//! ║ MANDATORY F1-A WITNESS. Authored GREEN (is_red = false): it PASSES   ║
//! ║ after the F1-A fix (the definiteness predicate now ALSO rejects any  ║
//! ║ `Percent` in `min_size`/`max_size` on either axis → this boundary is ║
//! ║ NON-definite → EXCLUDED from the split → taffy's own outer solve     ║
//! ║ re-sizes it on every viewport change, exactly like an unflagged      ║
//! ║ tree). It goes RED under AP#18 revert-replay (revert the min/max      ║
//! ║ predicate extension → `size` is `Length×Length` + `flex_grow 0` so   ║
//! ║ the boundary is wrongly admitted DEFINITE → split-eligible → the     ║
//! ║ fixed proxy FREEZES its width at the FIRST-recorded (clamp-inactive)  ║
//! ║ box → a shrink that should activate the Percent clamp does NOT re-    ║
//! ║ size it → warm-flagged ≠ cold-unflagged).                            ║
//! ║ DO NOT delete / `#[ignore]` / weaken `to_bits` equality / swap the   ║
//! ║ fresh-runtime COLD oracle for a same-runtime re-pass.                 ║
//! ║ Registry: docs/build/phase7.1/INDEX.md.                             ║
//! ╚═══════════════════════════════════════════════════════════════════╝
//!
//! # The council-F1-A probe topology (verbatim)
//!
//! ```text
//!   root RootColumn (fills the viewport, width = viewport width)
//!     ├─ ClampBoundary(flag, size = Px(300) × Px(50),
//!     │                     max_width = Percent(0.5), flex Column)
//!     │    └─ FixedLeaf (interior content: w = 40, h = 30)
//!     └─ FixedLeaf (sibling below)
//! ```
//!
//! The boundary declares a DEFINITE `size` (`width = Px(300)`, `height =
//! Px(50)`) but a `Percent(0.5)` `max_width` CLAMP. `max_width` resolves against
//! the boundary's PARENT (the root, = the viewport width), so the clamp is:
//!
//!   - **INACTIVE** at a WIDE viewport — e.g. width 800: `max_width = 0.5·800 =
//!     400`, and `width = 300 < 400`, so the committed width is **300**.
//!   - **ACTIVE** at a NARROW viewport — e.g. width 400: `max_width = 0.5·400 =
//!     200`, and `width = 300 > 200`, so the committed width is CLAMPED to
//!     **200**.
//!
//! The boundary's SOLVED width therefore CHANGES with the OUTER viewport (300 ↔
//! 200) — the exact "outer-driven freeze class" ruling F1 orders excluded. The
//! (4b) proxy, if the boundary were split, would pin the FIRST-recorded width
//! (300 at the wide viewport) and FREEZE it; no path feeds the clamp-resolved
//! natural size back. So the F1-A fix rejects a `Percent` `min_size`/`max_size`
//! and keeps this boundary UNSPLIT (T4-a cascade-stop only): taffy's own solve
//! re-clamps it on every resize — "missed optimization, never frozen".
//!
//! # The compare (band-aid- / vacuity-immune)
//!
//! Two legs (BOTH crossing the clamp transition):
//!   - FORWARD: build FLAGGED wide (clamp INACTIVE, width 300), SETTLE (so the
//!     one-pass-lagged split would engage if it were eligible), shrink to the
//!     NARROW viewport (clamp ACTIVE) → assert warm bit-equal a FRESH COLD
//!     UNFLAGGED oracle solved at the narrow viewport (the CLAMPED size); then
//!     grow back to WIDE → assert warm bit-equal a COLD oracle at the wide
//!     viewport (the UNCLAMPED size).
//!   - An UNFLAGGED CONTROL runs the identical resize sequence with NO flag,
//!     proving the flag is the only variable (attribution).
//! Equality is `f32::to_bits` on all four rect fields for EVERY widget. A
//! WIDTH-CROSSED gate (the flagged boundary's committed width GENUINELY moved
//! 300 → 200 → 300) proves the compare targets a recomputed state, not a frozen
//! one.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::inv_p413_common;
use inv_p413_common::on_main;

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, TaffyStyleContribution, Widget, WidgetArena};

fn rect_bits_equal(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0].to_bits() == b[0].to_bits()
        && a[1].to_bits() == b[1].to_bits()
        && a[2].to_bits() == b[2].to_bits()
        && a[3].to_bits() == b[3].to_bits()
}

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.5
}

const BOX_W: f32 = 300.0;
const BOX_H: f32 = 50.0;
/// `max_width` = `Percent(0.5)` of the parent (= viewport) width.
const MAX_W_FRACTION: f32 = 0.5;
const INTERIOR_W: f32 = 40.0;
const INTERIOR_H: f32 = 30.0;
const SIBLING_W: f32 = 60.0;
const SIBLING_H: f32 = 20.0;

/// WIDE viewport: `max_width = 0.5·800 = 400 > 300` ⇒ clamp INACTIVE ⇒ width 300.
const VIEWPORT_WIDE: Size = Size {
    width: 800.0,
    height: 600.0,
};
/// NARROW viewport: `max_width = 0.5·400 = 200 < 300` ⇒ clamp ACTIVE ⇒ width 200.
const VIEWPORT_NARROW: Size = Size {
    width: 400.0,
    height: 600.0,
};

/// The clamp-resolved committed boundary width at a given viewport width:
/// `min(BOX_W, MAX_W_FRACTION · viewport_width)`.
fn expected_width(viewport_width: f32) -> f32 {
    BOX_W.min(MAX_W_FRACTION * viewport_width)
}

// ── Fixtures ──────────────────────────────────────────────────────────

/// A fixed-size interior/sibling leaf (this leg isolates the OUTER-driven clamp
/// transition from any interior edit).
struct FixedLeaf {
    w: f32,
    h: f32,
}
impl Renderable for FixedLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FixedLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FixedLeaf"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: self.w,
            height: self.h,
        }))
    }
}

/// The boundary: a flex `Column` with a DEFINITE `size` (`Px(300) × Px(50)`) but
/// a `Percent(0.5)` `max_width` clamp — the F1-A case. `flag` toggles
/// `layout_boundary()`. The interior is a fixed leaf (no interior edit here).
struct ClampBoundary {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
    flag: bool,
}
impl Renderable for ClampBoundary {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ClampBoundary {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ClampBoundary"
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
        Some(
            TaffyStyleContribution::flex(openapp_widget::FlexDirection::Column)
                .with_align(openapp_widget::AlignItems::Start),
        )
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        // DEFINITE size (Px×Px → Length×Length) + a Percent max_width CLAMP.
        // Under F1-A the Percent max_width makes the boundary NON-definite →
        // EXCLUDED from the split. Pre-fix (AP#18 revert) the predicate ignored
        // min/max, so `Length×Length` size + `flex_grow 0` wrongly admitted it.
        openapp_widget::LayoutStyle::default()
            .with_width(openapp_widget::Dimension::Px(BOX_W))
            .with_height(openapp_widget::Dimension::Px(BOX_H))
            .with_max_width(openapp_widget::Dimension::Percent(MAX_W_FRACTION))
    }
    fn layout_boundary(&self) -> bool {
        self.flag
    }
}

/// The root: a flex `Column` (fills the viewport) over `[ boundary, sibling ]`.
struct RootColumn {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Renderable for RootColumn {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for RootColumn {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "RootColumn"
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
        Some(
            TaffyStyleContribution::flex(openapp_widget::FlexDirection::Column)
                .with_align(openapp_widget::AlignItems::Start),
        )
    }
}

fn build_tree(flag: bool) -> Box<dyn Widget> {
    let boundary = ClampBoundary {
        inline: vec![Box::new(FixedLeaf {
            w: INTERIOR_W,
            h: INTERIOR_H,
        })],
        ids: Vec::new(),
        flag,
    };
    Box::new(RootColumn {
        inline: vec![
            Box::new(boundary),
            Box::new(FixedLeaf {
                w: SIBLING_W,
                h: SIBLING_H,
            }),
        ],
        ids: Vec::new(),
    })
}

type Geometry = Vec<(String, Option<[f32; 4]>)>;

fn geometry(runtime: &Runtime, root: WidgetId) -> Geometry {
    let bounds = runtime.bounds_for_test_support();
    let arena = runtime.arena();
    let mut out: Geometry = Vec::new();
    let mut stack: Vec<WidgetId> = vec![root];
    while let Some(id) = stack.pop() {
        let Some(w) = arena.get(id) else { continue };
        let rect = bounds
            .get(id)
            .map(|r| [r.origin.x, r.origin.y, r.size.width, r.size.height]);
        out.push((w.type_name().to_string(), rect));
        let mut kids: Vec<WidgetId> = Vec::new();
        w.children(&mut kids);
        for k in kids.into_iter().rev() {
            stack.push(k);
        }
    }
    out
}

fn find_rect(g: &Geometry, name: &str) -> [f32; 4] {
    g.iter()
        .find(|(n, _)| n == name)
        .and_then(|(_, r)| *r)
        .unwrap_or_else(|| panic!("geometry missing a committed rect for `{name}`"))
}

fn boundary_width(runtime: &Runtime, boundary_id: WidgetId) -> f32 {
    runtime
        .bounds_for_test_support()
        .get(boundary_id)
        .map(|r| r.size.width)
        .expect("boundary has committed bounds")
}

/// A snapshot of one warm leg: the geometry after this viewport + the
/// boundary's committed width (for the WIDTH-CROSSED gate).
struct Leg {
    geom: Geometry,
    boundary_w: f32,
}

/// WARM (flag toggleable): build at the WIDE viewport, settle (a second solve so
/// the one-pass-lagged split would engage IF the boundary were split-eligible),
/// paint, then SHRINK to narrow (clamp becomes active) and GROW back to wide.
/// Returns the (narrow-leg, wide-leg) snapshots.
fn run_warm(flag: bool, window_lo: u64) -> (Leg, Leg) {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(
            NonZeroU64::new(0x4713_0000 | window_lo).unwrap(),
        ));
        let (root_id, _h) = runtime.insert_dyn_scoped(build_tree(flag));
        runtime.set_root(root_id);

        let mut top = Vec::new();
        runtime.arena().get(root_id).unwrap().children(&mut top);
        assert_eq!(top.len(), 2, "HARNESS PREMISE: root = [boundary, sibling]");
        let boundary_id = top[0];
        assert_eq!(
            runtime.arena().get(boundary_id).unwrap().type_name(),
            "ClampBoundary",
            "HARNESS PREMISE: root child 0 is the ClampBoundary"
        );

        // Pass 1 — solve at the WIDE viewport (clamp INACTIVE, width 300).
        runtime.layout(VIEWPORT_WIDE);
        // Pass 2 — a SETTLE frame at the same viewport. This is the pass the
        // one-pass-lagged boundary-root split would ENGAGE on (pass 1 recorded
        // the definite box + size; pass 2 reads them and splits). If the fix
        // is present the boundary is NON-definite so it is NEVER split; if
        // AP#18-reverted it is split HERE and its 300px width is pinned.
        runtime.layout(VIEWPORT_WIDE);
        let mut spy = openapp_paint::test_support::MockPainter::default();
        runtime.paint(&mut spy);

        // ── SHRINK to the NARROW viewport: the Percent max_width clamp becomes
        //    ACTIVE (0.5·400 = 200 < 300), so the committed width must drop to
        //    200. A wrongly-split (pinned) boundary FREEZES at 300. ────────────
        runtime.layout(VIEWPORT_NARROW);
        let narrow = Leg {
            geom: geometry(&runtime, root_id),
            boundary_w: boundary_width(&runtime, boundary_id),
        };
        let mut spy = openapp_paint::test_support::MockPainter::default();
        runtime.paint(&mut spy);

        // ── GROW back to WIDE: the clamp goes INACTIVE again, width back to 300.
        runtime.layout(VIEWPORT_WIDE);
        let wide = Leg {
            geom: geometry(&runtime, root_id),
            boundary_w: boundary_width(&runtime, boundary_id),
        };

        (narrow, wide)
    })
}

/// COLD (UNFLAGGED): a FRESH runtime of the UNFLAGGED tree, single solve at the
/// given viewport — the from-scratch oracle proving the flag changed NOTHING.
fn cold_unflagged_at(viewport: Size, window_lo: u64) -> Geometry {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(
            NonZeroU64::new(0x4714_0000 | window_lo).unwrap(),
        ));
        let (root_id, _h) = runtime.insert_dyn_scoped(build_tree(false));
        runtime.set_root(root_id);
        runtime.layout(viewport);
        geometry(&runtime, root_id)
    })
}

fn assert_geometry_bit_equal(warm: &Geometry, cold: &Geometry, leg: &str) {
    assert_eq!(
        warm.len(),
        cold.len(),
        "EQUALITY VIOLATION [{leg}]: flagged-warm walked {} widgets, unflagged-cold {}.",
        warm.len(),
        cold.len()
    );
    for (i, ((wn, wr), (cn, cr))) in warm.iter().zip(cold.iter()).enumerate() {
        assert_eq!(
            wn, cn,
            "EQUALITY VIOLATION [{leg}]: DFS position {i} is `{wn}` flagged but `{cn}` unflagged."
        );
        let wr = wr.unwrap_or_else(|| {
            panic!("EQUALITY VIOLATION [{leg}]: `{wn}` (pos {i}) has NO rect after the resize.")
        });
        let cr = cr.unwrap_or_else(|| {
            panic!("HARNESS PREMISE: unflagged cold `{cn}` (pos {i}) has no rect.")
        });
        assert!(
            wr.iter().all(|x| x.is_finite()) && cr.iter().all(|x| x.is_finite()),
            "EQUALITY VIOLATION [{leg}]: non-finite rect at `{wn}`: {wr:?} vs {cr:?}."
        );
        assert!(
            rect_bits_equal(wr, cr),
            "EQUALITY VIOLATION [F1-A / {leg}]: `{wn}` (pos {i}) differs BIT-PATTERN between the \
             FLAGGED warm-after-resize and the UNFLAGGED cold oracle.\n  flagged   = {wr:?}\n  \
             unflagged = {cr:?}\nThe flag on a boundary with a `Percent` max_width CLAMP was NOT a \
             no-op — the F1-A defect: the definiteness predicate ignored min_size/max_size, so a \
             `Length×Length` size wrongly admitted the boundary DEFINITE → it was boundary-root-\
             split, and the fixed proxy FROZE its width at the clamp-INACTIVE (wide) viewport, so \
             the shrink that should activate the Percent clamp did not re-size it. Under the F1-A \
             fix a Percent min/max clamp makes the boundary NON-definite → EXCLUDED from the split \
             (kept T4-a cascade-stop only), so the outer solve re-clamps it exactly as unflagged. \
             Do NOT weaken to an approximate compare; do NOT replace the cold oracle."
        );
    }
    assert!(
        warm.len() >= 4,
        "NON-VACUITY [{leg}]: only {} widgets compared (need >= 4).",
        warm.len()
    );
}

/// F1-A witness: a definite-size boundary with a `Percent` max_width clamp
/// reflows EXACTLY like unflagged across a viewport resize that crosses the
/// clamp transition in BOTH directions (shrink → clamp active; grow → inactive).
#[test]
fn percent_clamp_boundary_outer_resize_reflows_like_unflagged() {
    on_main(|| {
        let (narrow, wide) = run_warm(true, 0x00a1);
        let cold_narrow = cold_unflagged_at(VIEWPORT_NARROW, 0x00a1);
        let cold_wide = cold_unflagged_at(VIEWPORT_WIDE, 0x00a2);

        let exp_narrow = expected_width(VIEWPORT_NARROW.width); // 200
        let exp_wide = expected_width(VIEWPORT_WIDE.width); // 300

        // ── HARNESS PREMISE: the two viewports genuinely straddle the clamp. ──
        assert!(
            approx(exp_wide, BOX_W) && exp_wide > exp_narrow,
            "HARNESS PREMISE: wide viewport must be clamp-INACTIVE (width ≈{BOX_W}) and narrow \
             clamp-ACTIVE (width {exp_narrow} < {exp_wide})."
        );

        // ── The UNFLAGGED cold oracles ARE the clamp-resolved widths. ─────────
        let cold_narrow_b = find_rect(&cold_narrow, "ClampBoundary");
        let cold_wide_b = find_rect(&cold_wide, "ClampBoundary");
        assert!(
            approx(cold_narrow_b[2], exp_narrow),
            "HARNESS PREMISE: unflagged cold boundary width at the NARROW viewport must be \
             ≈{exp_narrow} (clamp active), got {cold_narrow_b:?}."
        );
        assert!(
            approx(cold_wide_b[2], exp_wide),
            "HARNESS PREMISE: unflagged cold boundary width at the WIDE viewport must be ≈{exp_wide} \
             (clamp inactive), got {cold_wide_b:?}."
        );

        // ── WIDTH-CROSSED gate: the FLAGGED boundary's committed width GENUINELY
        //    moved 300 → 200 → 300 across the resizes. A frozen (wrongly-split)
        //    boundary reports 300 at the narrow viewport → this fires FIRST. ───
        assert!(
            approx(narrow.boundary_w, exp_narrow),
            "F1-A FREEZE: after shrinking to the NARROW viewport (max_width = 0.5·{} = {exp_narrow}), \
             the flagged boundary's committed width is {}, not ≈{exp_narrow} — it FROZE at the \
             clamp-INACTIVE width (the F1-A defect: a Percent-clamped boundary wrongly split, the \
             fixed proxy pinned its wide-viewport width).",
            VIEWPORT_NARROW.width, narrow.boundary_w,
        );
        assert!(
            approx(wide.boundary_w, exp_wide),
            "F1-A: after growing back to the WIDE viewport the flagged boundary width is {}, not \
             ≈{exp_wide}.",
            wide.boundary_w,
        );
        assert!(
            !approx(narrow.boundary_w, wide.boundary_w),
            "HARNESS PREMISE: the two viewports must give DIFFERENT boundary widths (narrow={}, \
             wide={}).",
            narrow.boundary_w,
            wide.boundary_w,
        );

        // ── THE LOAD-BEARING compares: flagged-warm == unflagged-cold, bit-for-
        //    bit, every widget, at BOTH ends of the clamp transition. ──────────
        assert_geometry_bit_equal(&narrow.geom, &cold_narrow, "narrow/clamp-active");
        assert_geometry_bit_equal(&wide.geom, &cold_wide, "wide/clamp-inactive");
    });
}

/// F1-A MIRROR witness (the direction the defensive lens also proved): build
/// FLAGGED starting NARROW (clamp ACTIVE first, width 200), settle so a split
/// would engage, then GROW to the wide viewport (clamp inactive, width 300). A
/// wrongly-split boundary freezes at the CLAMPED 200 vs the cold 300.
#[test]
fn percent_clamp_boundary_active_first_then_grow_reflows_like_unflagged() {
    on_main(|| {
        let scope = SignalScope::new();
        let (warm_geom, warm_w) = scope.run(|| {
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x4713_00b1).unwrap()));
            let (root_id, _h) = runtime.insert_dyn_scoped(build_tree(true));
            runtime.set_root(root_id);
            let mut top = Vec::new();
            runtime.arena().get(root_id).unwrap().children(&mut top);
            let boundary_id = top[0];

            // Start NARROW (clamp ACTIVE, width 200), settle so a split engages.
            runtime.layout(VIEWPORT_NARROW);
            runtime.layout(VIEWPORT_NARROW);
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);

            // GROW to WIDE (clamp INACTIVE, width must go 200 → 300).
            runtime.layout(VIEWPORT_WIDE);
            (
                geometry(&runtime, root_id),
                boundary_width(&runtime, boundary_id),
            )
        });
        let cold_wide = cold_unflagged_at(VIEWPORT_WIDE, 0x00b2);

        let exp_wide = expected_width(VIEWPORT_WIDE.width); // 300
        assert!(
            approx(warm_w, exp_wide),
            "F1-A MIRROR FREEZE: after growing from the NARROW (clamp-active, 200) start to the \
             WIDE viewport, the flagged boundary width is {warm_w}, not ≈{exp_wide} — it FROZE at \
             the clamped 200 (the mirror of the F1-A defect)."
        );
        assert_geometry_bit_equal(&warm_geom, &cold_wide, "mirror/grow-to-wide");
    });
}
