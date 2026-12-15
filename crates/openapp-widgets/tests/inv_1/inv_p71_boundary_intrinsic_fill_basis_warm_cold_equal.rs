//! Phase 7.1 **T4-b F1-F fix** — the boundary definiteness predicate's
//! `flex_basis == Auto` term (F1-E) is **LOAD-BEARING**, not the dead no-op the
//! round-4/round-5 prose claimed. A `layout_boundary()` widget that contributes
//! [`TaffyStyleContribution::IntrinsicFill`] AND declares a `Px × Px`
//! [`Widget::layout_style`] size, placed in a flex `Row`, reaches the predicate
//! with `flex_basis Length(0)` on its FINAL overlay-mutated style — so WITHOUT
//! the F1-E term it is wrongly admitted DEFINITE and SPLIT, and the childless
//! outer proxy collapses to its flex base 0 on the main axis.
//!
//! ╔═══════════════════════════════════════════════════════════════════════╗
//! ║ MANDATORY F1-F WITNESS. Authored GREEN (is_red = false): PASSES at HEAD ║
//! ║ (the F1-E `flex_basis == Auto` term rejects the boundary → NON-definite ║
//! ║ → never split → laid out connectedly → warm bit-equals cold). Goes RED  ║
//! ║ under AP#18 revert-replay: NEUTRALIZE the `flex_basis == Auto` predicate ║
//! ║ term (e.g. widen the `matches!` to admit `Length(_)`) → the boundary is ║
//! ║ admitted DEFINITE → SPLIT → its children detach → the childless outer    ║
//! ║ proxy's used MAIN-axis size is its clamped flex base `Length(0)` (a      ║
//! ║ childless node has no automatic-minimum floor to raise it) → the         ║
//! ║ boundary collapses to width 0 and the sibling slides to x = 0, diverging ║
//! ║ from the connected cold oracle (boundary width 80, sibling x 80).        ║
//! ║ DO NOT delete / `#[ignore]` / weaken the `to_bits` equality / swap the   ║
//! ║ fresh-runtime COLD oracle for a same-runtime re-pass. DO NOT change the  ║
//! ║ IntrinsicFill contribution or the `Px × Px` layout_style to a shape that ║
//! ║ does NOT reach the predicate (that is the exact channel this witness     ║
//! ║ pins). Registry: docs/build/phase7.1/INDEX.md.                          ║
//! ╚═══════════════════════════════════════════════════════════════════════╝
//!
//! # Why the F1-E term is load-bearing (council block F1-F, probe-proven)
//!
//! The round-4/round-5 argument that the `flex_basis == Auto` term is a dead
//! no-op evaluated the `IntrinsicFill` BASE stamp
//! (`shadow.rs`'s `style_from_contribution` non-root `IntrinsicFill` arm:
//! `size Auto × Auto` + `flex_grow 1` + `flex_shrink 1` + `flex_basis
//! Length(0)` + `align_self Stretch`), which indeed fails the `size` + `grow` +
//! `shrink` terms. But the predicate reads the FINAL OVERLAY-MUTATED style, not
//! that base stamp:
//!
//!   1. The base `IntrinsicFill` non-root stamp is `flex_basis Length(0)`, `size
//!      Auto × Auto`, `flex_grow 1`, `flex_shrink 1`.
//!   2. The **W1b overlay** (`shadow.rs`, the `layout_overlay_applies` block) is
//!      the LAST writer of `style.size`: with `layout_style` declaring `Px`
//!      width AND height it stamps `style.size = Length × Length`.
//!   3. **CSZ-1** (in the same overlay block) sees a definite MAIN-axis
//!      declaration (`declares_main_axis_extent` — width IS the main axis in a
//!      `Row`) and zeroes `flex_grow` AND `flex_shrink`.
//!   4. **NOTHING resets `flex_basis`** — it stays `Length(0)` from step 1.
//!
//! So the FINAL style the predicate sees is `size Length × Length` (passes),
//! `flex_grow 0` (passes), `flex_shrink 0` (passes), `flex_basis Length(0)`. The
//! ONLY term that rejects it is F1-E (`flex_basis == Auto`). Remove F1-E and the
//! boundary is admitted DEFINITE and SPLIT; the split detaches its children, and
//! the childless outer proxy — carrying `flex_basis Length(0)`, `flex_grow 0`,
//! `flex_shrink 0` — has its used main size clamped to its flex base
//! `flex_basis.or(main_size) == Length(0)` (`taffy flexbox.rs:695`), with no
//! child min-content contribution to raise it via the automatic-minimum floor
//! (the children are gone). It collapses to width 0. The CONNECTED node keeps
//! its children, whose min-content floors the box back up to the declared width
//! — so cold (never split on a fresh runtime's first pass) holds at 80.
//!
//! Every hook here is a PUBLIC `Widget` trait method with a default impl
//! (`taffy_style_contribution`, `layout_style`, `layout_boundary`) — a custom
//! widget overriding all three is entirely constructible with no `openapp-widget`
//! internals, so this is a real reachable channel, not a synthetic one.
//!
//! # The property (band-aid-immune, vacuity-immune)
//!
//! Build a `Row` root holding [an `IntrinsicFill` + `Px × Px` +
//! `layout_boundary()` boundary (with a content child), a fixed sibling].
//! Bootstrap-settle (records the boundary's solved size; the split is NOT yet
//! engaged — the one-pass-lagged bootstrap engages on the first REAL interior
//! edit, since a pure settle frame is elided by the P4.15.15 nothing-dirty skip
//! gate), then drive a SIZE-CHANGING interior edit that WOULD engage the split
//! under the neutralized term, and settle to steady state. The WARM committed
//! `WidgetBounds` — for the boundary AND the exterior sibling — must be
//! `f32::to_bits`-equal to a FRESH COLD runtime's single from-scratch solve at
//! the edited value (which lays the boundary out CONNECTEDLY — a fresh runtime
//! has no recorded size, so the bootstrap fallback never splits its first pass).
//!
//! The size-changing edit is LOAD-BEARING: it is what would engage the split
//! under the revert, so the compared warm state is the genuinely-split (or, at
//! HEAD, still-connected) interior the term governs — not a vacuous
//! connected-bootstrap pass. The COLD side genuinely computes by construction (a
//! fresh runtime caches nothing), so no nothing-dirty skip gate can vacuate the
//! comparison.
//!
//! # AP#18 revert-replay
//!
//! Neutralize the `style.flex_basis.is_auto()` predicate
//! term (widen the `matches!` to admit `Length(_)` / `Percent(_)`, or delete the
//! `&& matches!(...)` conjunct): the flagged boundary is admitted DEFINITE →
//! SPLIT → the childless proxy collapses to width 0 (`[0,0,0,120]`) and the
//! sibling slides to `x = 0` (`[0,0,...]`), diverging from the connected cold
//! oracle (boundary `[0,0,80,120]`, sibling `[80,0,...]`). The unflagged CONTROL
//! leg stays GREEN under the revert (no `layout_boundary()` opt-in → never in the
//! boundary set → never split) — the attribution proof that the SPLIT is the
//! sole cause.
//!
//! # Seam (canonical)
//!
//! Rects via `Runtime::bounds_for_test_support().get(id)`; ids from the recursive
//! `Widget::children` walk from `Runtime::root()`. Fresh-arena id allocation is
//! deterministic, so warm and cold enumerate the identical id set. Runs on the
//! singleton main worker (`on_main`): `Runtime` + the openapp-signals runtime are
//! thread-affine.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::inv_p413_common;
use inv_p413_common::on_main;

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{
    AlignItems, FlexDirection, LayoutStyle, PaintCtx, Renderable, Runtime, TaffyStyleContribution,
    Widget, WidgetArena,
};

// ── Shared helpers ────────────────────────────────────────────────────

fn rect_bits_equal(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0].to_bits() == b[0].to_bits()
        && a[1].to_bits() == b[1].to_bits()
        && a[2].to_bits() == b[2].to_bits()
        && a[3].to_bits() == b[3].to_bits()
}

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.5
}

const VIEWPORT: Size = Size {
    width: 640.0,
    height: 480.0,
};

// The boundary's declared box: width 80 is the MAIN axis (Row), height 120 the
// cross axis. Under the neutralized term the childless split proxy collapses the
// MAIN axis (width) to flex base 0 while the cross axis (height) survives at 120
// — the `[0,0,0,120]`-class collapse the council names.
const BOUNDARY_W: f32 = 80.0;
const BOUNDARY_H: f32 = 120.0;

const SIBLING_W: f32 = 30.0;
const SIBLING_H: f32 = 30.0;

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

fn assert_geometry_bit_equal(warm: &Geometry, cold: &Geometry, label: &str) {
    assert_eq!(
        warm.len(),
        cold.len(),
        "[{label}] EQUALITY VIOLATION: warm walked {} widgets, cold {} — identical trees must \
         enumerate identical structures.",
        warm.len(),
        cold.len()
    );
    for (i, ((wn, wr), (cn, cr))) in warm.iter().zip(cold.iter()).enumerate() {
        assert_eq!(
            wn, cn,
            "[{label}] EQUALITY VIOLATION: DFS position {i} is `{wn}` warm but `{cn}` cold."
        );
        let wr = wr.unwrap_or_else(|| {
            panic!(
                "[{label}] EQUALITY VIOLATION: `{wn}` (pos {i}) has NO rect after the WARM settle."
            )
        });
        let cr = cr.unwrap_or_else(|| {
            panic!("[{label}] HARNESS PREMISE: cold `{cn}` (pos {i}) has no rect.")
        });
        assert!(
            wr.iter().all(|x| x.is_finite()) && cr.iter().all(|x| x.is_finite()),
            "[{label}] EQUALITY VIOLATION: non-finite rect at `{wn}`: {wr:?} vs {cr:?}."
        );
        assert!(
            rect_bits_equal(wr, cr),
            "[{label}] EQUALITY VIOLATION [F1-F]: `{wn}` (pos {i}) differs BIT-PATTERN between the \
             WARM run (the boundary is split-eligible IFF the definiteness predicate wrongly \
             admits it) and the COLD connected oracle.\n  warm = {wr:?}\n  cold = {cr:?}\nThe F1-E \
             `flex_basis == Auto` predicate term is LOAD-BEARING: an `IntrinsicFill` + `Px × Px` \
             `layout_boundary()` reaches the predicate with `flex_basis Length(0)` on its final \
             overlay-mutated style; without the term it is wrongly SPLIT and the childless outer \
             proxy collapses to its flex base 0 on the main axis. Do NOT weaken the compare; do \
             NOT replace the cold oracle with a same-runtime re-pass."
        );
    }
    assert!(
        warm.len() >= 3,
        "[{label}] NON-VACUITY: only {} widgets compared (need >= 3).",
        warm.len()
    );
}

// ── Fixtures ──────────────────────────────────────────────────────────

/// A fixed-size intrinsic leaf (the exterior sibling).
struct FixedLeaf {
    name: &'static str,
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
        self.name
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

/// An interior content leaf whose square side tracks a `LayoutAffecting`
/// signal — the size-changing edit drives it to engage the split. Its
/// min-content in a Row is what floors the CONNECTED boundary back up to its
/// declared width (the discrimination against the childless split proxy, which
/// loses this floor entirely).
struct ContentLeaf {
    name: &'static str,
    side: Signal<f32>,
}
impl Renderable for ContentLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ContentLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        self.name
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        let s = self.side.get();
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: s,
            height: s,
        }))
    }
}

/// The F1-F boundary: an `IntrinsicFill` contribution (the sole non-`Auto`
/// `flex_basis` base stamp in the codebase — `flex_basis Length(0)`) + a `Px ×
/// Px` `layout_style` (so the W1b overlay stamps `size Length × Length` and
/// CSZ-1 zeroes grow/shrink) + the `layout_boundary()` opt-in toggled by `flag`.
/// The SAME fixture is the flagged boundary AND the unflagged CONTROL.
struct FillBoundary {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
    w: f32,
    h: f32,
    flag: bool,
}
impl Renderable for FillBoundary {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FillBoundary {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FillBoundary"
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
        Some(TaffyStyleContribution::IntrinsicFill)
    }
    fn layout_style(&self) -> LayoutStyle {
        LayoutStyle::default()
            .with_width(openapp_widget::Dimension::Px(self.w))
            .with_height(openapp_widget::Dimension::Px(self.h))
    }
    fn layout_boundary(&self) -> bool {
        self.flag
    }
}

/// The window root: a `Row` filling the viewport, holding [boundary, sibling].
/// The Row makes WIDTH the main axis, so CSZ-1's `declares_main_axis_extent`
/// fires on the boundary's `Px` width and zeroes its grow/shrink (the precise
/// path that leaves `flex_basis Length(0)` reaching the predicate on a definite,
/// grow-0/shrink-0 node).
struct RootRow {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Renderable for RootRow {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for RootRow {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "RootRow"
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
        Some(TaffyStyleContribution::flex(FlexDirection::Row).with_align(AlignItems::Start))
    }
}

fn tree(flag: bool) -> impl Fn(Signal<f32>) -> Box<dyn Widget> {
    move |side: Signal<f32>| {
        Box::new(RootRow {
            inline: vec![
                Box::new(FillBoundary {
                    inline: vec![Box::new(ContentLeaf {
                        name: "Inner0",
                        side,
                    })],
                    ids: Vec::new(),
                    w: BOUNDARY_W,
                    h: BOUNDARY_H,
                    flag,
                }),
                Box::new(FixedLeaf {
                    name: "Sibling",
                    w: SIBLING_W,
                    h: SIBLING_H,
                }),
            ],
            ids: Vec::new(),
        })
    }
}

/// Run the WARM protocol: build `tree(flag)(side)` at `initial` → settle
/// (records the boundary's solved size; the split is NOT yet engaged — the
/// one-pass-lagged bootstrap engages on the first REAL interior edit, not on a
/// settle frame the P4.15.15 nothing-dirty skip gate elides) → drive a
/// SIZE-CHANGING interior edit (`side.set(edit_to)`) that WOULD engage the split
/// under the neutralized term → settle to steady state → capture.
fn warm_geometry(win: u64, flag: bool, initial: f32, edit_to: f32) -> Geometry {
    assert!(
        !approx(initial, edit_to),
        "HARNESS: the warm edit must CHANGE the interior size (initial {initial} != {edit_to}) so \
         the split genuinely engages under the neutralized term."
    );
    let scope = SignalScope::new();
    scope.run(|| {
        let side = Signal::new(initial);
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(win).unwrap()));
        let (root_id, _h) = runtime.insert_dyn_scoped(tree(flag)(side.clone()));
        runtime.set_root(root_id);

        // Bootstrap settle (records the boundary's solved size; NO split yet).
        for _ in 0..3 {
            runtime.layout(VIEWPORT);
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);
        }

        // THE size-changing interior edit that would ENGAGE the split.
        side.set(edit_to);
        let _ = runtime.flush_signals();
        for _ in 0..3 {
            runtime.layout(VIEWPORT);
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);
        }

        geometry(&runtime, root_id)
    })
}

fn cold_geometry(win: u64, flag: bool, side: f32) -> Geometry {
    let scope = SignalScope::new();
    scope.run(|| {
        let s = Signal::new(side);
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(win).unwrap()));
        let (root_id, _h) = runtime.insert_dyn_scoped(tree(flag)(s));
        runtime.set_root(root_id);
        runtime.layout(VIEWPORT);
        geometry(&runtime, root_id)
    })
}

fn check_shape(win_base: u64, flag: bool, initial: f32, edit_to: f32, label: &str) {
    let warm = warm_geometry(win_base, flag, initial, edit_to);
    let cold = cold_geometry(win_base + 1, flag, edit_to);
    assert_geometry_bit_equal(&warm, &cold, label);
}

// ── (a) The council probe: flagged IntrinsicFill + Px×Px boundary in a Row ──

/// F1-F MANDATORY (a): a `layout_boundary()` widget contributing
/// `IntrinsicFill` + declaring `Px × Px` via `layout_style`, in a `Row`, lays
/// out bit-equal to the connected cold oracle AFTER a bootstrap settle + a
/// size-changing interior edit. GREEN at HEAD (the F1-E term keeps it
/// NON-definite → never split → connected). Under AP#18 (neutralize the
/// `flex_basis == Auto` term) it splits → the childless proxy collapses to
/// width 0 → the boundary reads `[0,0,0,120]` and the sibling `[0,0,...]` vs the
/// cold `[0,0,80,120]` / `[80,0,...]` — RED.
#[test]
fn boundary_intrinsic_fill_basis_flagged_warm_cold_equal() {
    on_main(|| {
        check_shape(0x471F_0100, true, 40.0, 95.0, "fill-boundary/flagged");
    });
}

// ── (b) Unflagged control (attribution) ─────────────────────────────────

/// F1-F MANDATORY (b): the IDENTICAL `IntrinsicFill` + `Px × Px` shape with
/// `layout_boundary() == false` is warm==cold GREEN with or without the F1-E
/// term — the boundary opt-in (hence the split) is the SOLE cause of the
/// collapse. Under AP#18 revert this leg stays GREEN (never in the boundary set,
/// so the neutralized predicate is never consulted), pinning attribution.
#[test]
fn boundary_intrinsic_fill_basis_unflagged_control_warm_cold_equal() {
    on_main(|| {
        check_shape(0x471F_0300, false, 40.0, 95.0, "fill-boundary/control");
    });
}

// ── Fixture premise: the flagged boundary genuinely reaches the predicate
//    with the declared box (non-vacuity of the load-bearing channel) ──

/// Proves the fixture genuinely exercises the channel: at HEAD the flagged
/// boundary's OWN committed box is its declared `80 × 120` (NOT a collapsed
/// `0 × 120`), and the sibling sits at `x = 80` (NOT `x = 0`). If the boundary
/// ever reads width ≈ 0 at HEAD the F1-E term has regressed (or the fixture no
/// longer reaches the predicate) — the exact failure this witness exists to
/// catch. This is the POSITIVE image of the AP#18 RED: the numbers here are
/// what the collapse would replace.
#[test]
fn probe_flagged_boundary_holds_declared_box_at_head() {
    on_main(|| {
        let warm = warm_geometry(0x471F_0500, true, 40.0, 95.0);
        let boundary = warm
            .iter()
            .find(|(n, _)| n == "FillBoundary")
            .and_then(|(_, r)| *r)
            .expect("FillBoundary has a rect");
        assert!(
            approx(boundary[2], BOUNDARY_W) && approx(boundary[3], BOUNDARY_H),
            "NON-VACUITY: the flagged boundary must hold its declared {BOUNDARY_W}×{BOUNDARY_H} \
             box at HEAD, got {boundary:?}. A collapsed 0×{BOUNDARY_H} means the F1-E \
             `flex_basis == Auto` term regressed (the childless split proxy collapsed to flex base \
             0) or the fixture no longer reaches the definiteness predicate."
        );
        let sibling = warm
            .iter()
            .find(|(n, _)| n == "Sibling")
            .and_then(|(_, r)| *r)
            .expect("Sibling has a rect");
        assert!(
            approx(sibling[0], BOUNDARY_W),
            "NON-VACUITY: the sibling must sit at x = {BOUNDARY_W} (immediately after the \
             full-width boundary in the Row) at HEAD, got {sibling:?}. x ≈ 0 means the boundary \
             collapsed to width 0 — the F1-F defect."
        );
    });
}
