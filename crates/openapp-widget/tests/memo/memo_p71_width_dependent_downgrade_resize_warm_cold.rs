//! Phase 7.1 — **T1 measure-memo short-circuit**, WIDTH-DEPENDENT downgrade
//! across a RESIZE: warm/cold equality (mutation-resistant GREEN SEAM;
//! `is_red = false`).
//!
//! ╔══════════════════════════════════════════════════════════════════════╗
//! ║ GREEN SEAM (is_red = false) — EXPECTED TO PASS today AND after the    ║
//! ║ phase7.1 T1 card (p7-1-01) lands. This is the MUST-STAY-GREEN         ║
//! ║ coherence gate that closes the width-dependent-downgrade failure      ║
//! ║ class Council #2 (defensive lens) found UNCOVERED by the other T1     ║
//! ║ witnesses. Registered to p7-1-01.                                     ║
//! ║                                                                       ║
//! ║ Registry: docs/build/phase7.1/INDEX.md (T1 must-stay-green set).      ║
//! ║ Entries source: docs/build/phase7.1/ENTRIES.md §"T1 — Measure-memo    ║
//! ║ short-circuit (the cascade stopper)".                                 ║
//! ║                                                                       ║
//! ║ DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken `to_bits` equality   ║
//! ║ to an approximate compare. DO NOT replace the fresh-runtime COLD      ║
//! ║ oracle with a same-runtime re-pass (a same-runtime re-pass would      ║
//! ║ inherit the SAME stale taffy cache the bug produces, vacuating the    ║
//! ║ whole property — the cold side MUST be a fresh arena so it computes   ║
//! ║ genuinely and has nothing cached to replay).                          ║
//! ╚══════════════════════════════════════════════════════════════════════╝
//!
//! # The failure class this seam pins (Council #2 re-run, defensive lens)
//!
//! T1 downgrades a **same-size** content edit to `mark_paint` only: it leaves
//! the leaf's arena `layout_dirty` **false** and skips the ancestor cascade so
//! the P4.15.15 nothing-dirty skip gate rides the frame. The council's concern
//! is that this downgrade is NOT provably equivalent to the full cascade,
//! because of taffy-side state retention across a LATER resize:
//!
//!  1. The reconciler's `set_node_context` change guard only re-stamps a
//!     leaf's taffy node-context when `style_changed || node_layout_dirty`
//!     (`crates/openapp-widget/src/shadow.rs:1198`; the in-tree comment calls
//!     the `layout_dirty` term LOAD-BEARING). A downgraded leaf is
//!     `layout_dirty`-clear, so its node-context is NEVER re-stamped after the
//!     edit.
//!  2. A real content leaf CAPTURES its content at closure-creation time (a
//!     `Text` reads `let content = self.content.get();` when the closure is
//!     built — `crates/openapp-widgets/src/text.rs`), so the taffy-side closure
//!     that is NOT re-stamped keeps measuring the OLD content.
//!  3. taffy 0.7.7 replays input-keyed cache entries for **unmarked** nodes.
//!     A same-size edit measures EQUAL only at the width probed at edit time
//!     (the committed bounds width); at any OTHER width the old and new content
//!     can measure DIFFERENTLY. A subsequent viewport resize marks NO widget
//!     (a resize-only frame writes no signal), so no re-stamp happens on
//!     resize either — taffy re-probes the leaf at the NEW width and replays
//!     the STALE closure, committing geometry measured from the OLD content.
//!
//! The other T1 fixtures cannot catch this: they all use width-INDEPENDENT
//! fixed-size closures (`FIXED_W × FIXED_H` regardless of proposed width), and
//! `memo_p71_warm_cold_equality_mixed_edit_sequence` runs at a SINGLE constant
//! viewport — so no re-probe at a second width ever happens. This seam is the
//! missing coverage: a genuinely WIDTH-DEPENDENT closure + a resize to a
//! second width after a same-height-at-W edit.
//!
//! # The property (band-aid-immune, vacuity-immune)
//!
//! Drive a WARM runtime: mount + solve at a WIDE viewport where the content
//! leaf resolves at width `W`; perform a content edit that measures EQUAL
//! HEIGHT at `W` but a DIFFERENT height at a narrower width `W'` (the exact
//! same-size-at-the-committed-width edit T1 downgrades); flush + tick (paint
//! clears the dirty bits, exactly like a real frame loop); then change the
//! viewport width so the leaf re-resolves at `W'`; solve; record ALL committed
//! `WidgetBounds`. A FRESH COLD runtime solves the identical FINAL tree (final
//! content, final `W'` viewport) from scratch. The two committed-bounds maps
//! must be **bit-equal** (`f32::to_bits` on all four rect fields, identical id
//! set / DFS structure).
//!
//! ```text
//!   warm_after_edit_then_resize[id].{x,y,w,h}.to_bits()
//!     == cold_final_tree_at_W_prime[id].{x,y,w,h}.to_bits()
//! ```
//!
//! The cold side genuinely computes (a fresh arena has nothing cached and
//! nothing to replay), so no present or future nothing-dirty / memo / taffy
//! cache-replay skip can vacuate this witness — that is the design delta over a
//! plain same-runtime relayout shape (which would inherit the very stale cache
//! the bug produces and degenerate to `x == x`).
//!
//! # Eligibility arithmetic (why the A->B edit genuinely DOWNGRADES — the
//! Council #2 round-3 vacuity fix)
//!
//! p7-1-01's **settled compare** decides downgrade-eligibility as: memo lookup
//! keyed at the leaf's **committed width**, then an `f32::to_bits` compare of the
//! **RAW** measure on **ALL FOUR fields**. An edit downgrades to paint-only iff
//! the NEW content's raw `measure(openapp_widget::MeasureInput { width: Some(committed_width), height: None }).size` is bit-identical to the
//! OLD content's raw pair recorded at that same committed-width key. So the two
//! contents must be **raw-bit-equal at the wide committed width** but **divergent
//! at the narrow one**, within the SAME wrap model. This fixture achieves that by
//! choosing glyph counts that EXCEED the wide line budget (derived against the
//! ACTUAL committed interior width, re-derived from a runtime probe of this exact
//! harness geometry — `StretchColumn` padding 4+4=8px):
//!
//! ```text
//!   CHAR_W = 10, LINE_H = 20; per_line(width) = floor(width / CHAR_W)
//!   WIDE viewport 200 → committed interior width W  = 192  (per_line = 19)
//!   NARROW viewport 108 → committed interior W'      = 100  (per_line = 10)
//!
//!   content A = 20 glyphs, content B = 25 glyphs (BOTH exceed the wide budget 19):
//!
//!   RAW measure at W = 192 (the memo key & the flush re-measure width):
//!     A: width = min(20*10, 192) = 192,  height = ceil(20/19)*20 = 40  → (192, 40)
//!     B: width = min(25*10, 192) = 192,  height = ceil(25/19)*20 = 40  → (192, 40)
//!     → BIT-EQUAL on all fields ⇒ the A->B edit is DOWNGRADE-ELIGIBLE. ✔
//!     (`measure_node` passes the width through unchanged because the raw width
//!      reaches the budget — `size.width >= budget` takes the else arm at
//!      shadow.rs:2727, so committed width == proposed width == 192, and the
//!      memo key == `bounds[leaf].size.width` == 192.)
//!
//!   RAW measure at W' = 100 (the resize width — the observable divergence):
//!     A: height = ceil(20/10)*20 = 40
//!     B: height = ceil(25/10)*20 = 60
//!     → DIFFERENT height ⇒ a stale (old-content) replay commits an OBSERVABLY
//!       wrong height at the resize. ✔
//! ```
//!
//! The earlier 8-vs-12 glyph counts were **NOT** eligible: they measured raw
//! `(80, 20)` vs `(120, 20)` at the wide committed width 192 — never bit-equal at
//! ANY committed-width key — so the downgrade never fired, the documented RED-flip
//! mutation ("land the downgrade WITHOUT the restamp-queue consumption") left the
//! file GREEN, and the seam was VACUOUS. Council #2 round-3 (defensive lens)
//! flagged exactly that. The counts above (both exceeding the wide budget so the
//! raw WIDTH clamps to the budget for both contents, and both wrapping to the same
//! line count at the wide width so the HEIGHT matches too) restore genuine
//! eligibility. Premise 3 in the test body is the runtime FENCE that fails LOUDLY
//! if this arithmetic ever silently stops holding.
//!
//! # Why GREEN today / what the memo must preserve
//!
//! Today there is NO downgrade path: every `LayoutAffecting` edit
//! unconditionally marks the leaf `layout_dirty`
//! (`crates/openapp-widget/src/runtime.rs` `LayoutAffecting` arm). So the
//! edit's flush marks the leaf `layout_dirty`, the reconciler's
//! `node_layout_dirty` term is TRUE, and `set_node_context` RE-STAMPS the
//! leaf's taffy node-context with a closure closing over the NEW content
//! (shadow.rs:1198). The subsequent resize then measures the NEW content at
//! `W'` — matching the fresh cold solve. GREEN.
//!
//! After T1 (measure-memo short-circuit): the same-height-at-`W` edit is
//! downgraded to `mark_paint` only, so `layout_dirty` stays clear and the
//! node-context is NOT re-stamped at the edit. **For this witness to STAY
//! GREEN, T1 MUST also consume its restamp queue: the leaf whose downgrade
//! deferred the node-context re-stamp must be re-stamped (its taffy
//! node-context refreshed with the new content's closure, and/or the taffy
//! node marked) so the next resize measures the NEW content, NOT the stale
//! one.** T1's card owns exactly this coherence obligation (p7-1-01); this seam
//! is its executable proof.
//!
//! # Mutation that flips it RED (greenability trace, Phase-4.8 discipline)
//!
//! Land T1's equal-path downgrade WITHOUT the restamp-queue consumption:
//! downgrade the same-height-at-`W` edit to `mark_paint` only (leaf stays
//! `layout_dirty`-clear) and do NOT re-stamp the leaf's taffy node-context (nor
//! taffy-mark the node). The ANALYTIC walk — now that the fixture's edit is
//! genuinely downgrade-eligible (see "# Eligibility arithmetic"):
//!   1. Post-T1, the A->B edit (20g->25g) is DOWNGRADE-ELIGIBLE: the fresh
//!      re-measure at the committed width `W = 192` is `(192, 40)` and the memo
//!      entry recorded there for the old content is `(192, 40)` — bit-equal on
//!      all four fields ⇒ the flush arm demotes the edit to `mark_paint` and
//!      (in the mutation) does NOT enqueue/consume the restamp queue. So this
//!      is a REAL downgrade, not a no-op — the mutation actually exercises the
//!      failure path (the whole point of the round-3 rebuild).
//!   2. Because the leaf is `layout_dirty`-clear and its `Auto×Auto` taffy
//!      `Style` is unchanged, the reconciler's `set_node_context` guard
//!      (shadow.rs:1198, `style_changed || node_layout_dirty`) sees the leaf
//!      clean → the OLD closure (closing over the 20-glyph content) SURVIVES.
//!   3. The resize to `W' = 100` marks no widget → no re-stamp on resize either.
//!   4. taffy re-probes the unmarked leaf at `W' = 100` and REPLAYS the stale
//!      20-glyph closure → the WARM side commits `ceil(20/10)*20 = 40` at `W'`,
//!      while the fresh COLD runtime measures the NEW 25-glyph content at `W'`
//!      and commits `ceil(25/10)*20 = 60` → **height bit-divergence 40 vs 60 →
//!      RED at the load-bearing `to_bits` compare** (and, downstream, the
//!      trailing `FixedLeaf` below is displaced by the 20px height error → a
//!      second RED axis).
//!
//! With the restamp-queue consumption PRESENT (the real T1 fix), step 2's guard
//! is extended with `|| restamp.contains(id)`, so the queued leaf is re-stamped
//! with a FRESH closure over the 25-glyph content and `set_node_context`
//! `mark_dirty`s the node + spine → the resize measures the NEW content at `W'`
//! → warm commits 60 == cold → GREEN.
//!
//! AP#18 revert-replay: with the restamp-queue consumption PRESENT this file is
//! GREEN; reverting only that consumption (leaving the downgrade) re-REDs it —
//! and, crucially, the edit IS eligible so the revert genuinely reaches the
//! stale-closure path (the round-2 8-vs-12 fixture did NOT: the ineligible edit
//! never downgraded, so the revert was inert and the "RED-flip" was a phantom).
//! The seam asserts the downstream BEHAVIOR (a downgraded leaf still measures
//! correctly after a later resize), not the restamp mechanism's internals.
//!
//! # Seam (canonical)
//!
//! The content leaf is a genuine `measure_context` (ARCH §6.2 Mechanism-B)
//! content-sized leaf whose closure re-shapes at the PROPOSED width — modeled
//! as a wrap table `height = ceil(glyphs / floor(width / CHAR_W)) * LINE_H`, so
//! two glyph counts (BOTH exceeding the wide line budget) wrap to the SAME line
//! count AND clamp to the SAME (budget) width at the wide width — hence
//! raw-bit-equal there and downgrade-eligible — but wrap to DIFFERENT line
//! counts (DIFFERENT height) at the narrow width. The leaf sits under a root flex `Column`
//! with `align: Stretch`, so the connected solve stretches the leaf to the
//! container's (viewport-tracking) width and hands that DEFINITE width to the
//! closure via `measure_node` — the leaf's resolved width follows the viewport,
//! and its committed HEIGHT is the width×content-dependent observable. All
//! rects via `Runtime::bounds_for_test_support().get(id)`; ids from the
//! recursive `Widget::children` DFS from `Runtime::root()`. Fresh-arena id
//! allocation is deterministic so warm and cold enumerate the IDENTICAL
//! structure — asserted, not assumed. Edits go through the REAL `Signal::set` +
//! `Runtime::flush_signals` path (NOT a test-only mark seam), each followed by
//! a real `Runtime::paint` so `DirtyBits` clear between frames exactly as a
//! production frame loop does. Main-thread affinity: the openapp-signals
//! runtime is main-thread-pinned, so every runtime touch runs on the singleton
//! `on_main` worker (the crate's established pattern).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Insets, Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{
    FlexDirection, PaintCtx, Renderable, Runtime, TaffyStyleContribution, Widget, WidgetArena,
};

// ── Singleton main-thread worker (P1.1 thread-affinity routing) ─────────
//
// The openapp-signals runtime is main-thread-pinned (`assert_main_thread`);
// cargo runs each `#[test]` on its own OS thread, so ALL runtime touches must
// be serialized onto ONE long-lived worker thread. Same pattern every sibling
// T1 witness in this crate uses.

use openapp_test_worker::on_main;

/// Bit-pattern equality on all four rect fields via `f32::to_bits`.
fn rect_bits_equal(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0].to_bits() == b[0].to_bits()
        && a[1].to_bits() == b[1].to_bits()
        && a[2].to_bits() == b[2].to_bits()
        && a[3].to_bits() == b[3].to_bits()
}

// ── The width-dependent wrap model ──────────────────────────────────────
//
// A faithful (bit-stable) stand-in for real glyph shaping: a content marker
// maps to a GLYPH COUNT, and the measured HEIGHT is the number of wrapped
// lines at the proposed width. Modeling text as a deterministic wrap table
// (rather than shaping real glyphs) keeps the size boundary EXACT so `to_bits`
// equality is a deterministic oracle, while preserving the ONE property the
// council's failure class needs and the other T1 fixtures LACK: the measured
// size is a function of BOTH content AND the proposed width, so two contents
// can measure equal at one width and differ at another.

const CHAR_W: f32 = 10.0;
const LINE_H: f32 = 20.0;

/// Glyph count for a content marker. Markers {0,1} = 20 glyphs (content class
/// "A"); marker 2 = 25 glyphs (content class "B"). Both counts EXCEED the WIDE
/// line budget (19 chars/line at the committed interior width 192), so at the
/// WIDE width both wrap to **2 lines** (EQUAL height 40) AND both raw measures
/// clamp their width to the budget (`min(glyphs*10, 192) == 192`) — so the two
/// contents' RAW `measure(openapp_widget::MeasureInput { width: Some(192), height: None }).size` pairs are `(192, 40)` for BOTH, BIT-EQUAL
/// on all fields. That bit-equality at the committed width is precisely what
/// makes the A->B edit **downgrade-eligible under p7-1-01's settled compare**
/// (memo lookup keyed at the committed width, then f32-bits compare of the RAW
/// measure on ALL fields — see the module banner "# Eligibility arithmetic").
/// At the NARROW width (10 chars/line at the committed interior width 100) A
/// wraps to 2 lines (height 40) and B to 3 lines (height 60) — DIFFERENT
/// height, the observable divergence a stale replay commits wrong. This is the
/// exact eligible-at-W / divergent-at-W' pair the failure class needs.
///
/// (The earlier 8-vs-12 glyph counts were NOT downgrade-eligible: they measured
/// raw (80,20) vs (120,20) at the wide committed width 192 — never bit-equal at
/// ANY committed-width key — so the downgrade never fired and the seam's
/// RED-flip mutation left the file GREEN. Council #2 round-3 flagged that
/// vacuity; the counts here fix it by exceeding the wide budget so the raw
/// width clamps to the budget for both contents.)
fn glyphs_for_marker(marker: u32) -> f32 {
    match marker {
        0 | 1 => 20.0,
        2 => 25.0,
        _ => 30.0,
    }
}

/// Wrapped height for `glyphs` at proposed pixel `width`:
/// `ceil(glyphs / floor(width / CHAR_W)) * LINE_H`, min one line.
fn wrapped_height(glyphs: f32, width: f32) -> f32 {
    let per_line = (width / CHAR_W).floor().max(1.0);
    (glyphs / per_line).ceil().max(1.0) * LINE_H
}

/// A genuinely WIDTH-DEPENDENT `measure_context` (Mechanism-B) content leaf.
/// The closure READS the `marker` `Signal` (registering the
/// `(leaf, marker, LayoutAffecting)` edge so a `Signal::set` takes the
/// `LayoutAffecting` arm — the production per-keystroke mark path T1 hooks) and
/// re-shapes at the PROPOSED width: a `Some(w)` proposal returns the wrapped
/// height at `w`; a `None` (max-content) proposal returns the single-line
/// extent. So the SAME leaf measures a DIFFERENT height at a different resolved
/// width — the property the width-INDEPENDENT sibling fixtures cannot express.
struct WrapLeaf {
    marker: Signal<u32>,
}
impl Renderable for WrapLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for WrapLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "WrapLeaf"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        // CAPTURE the content at closure-creation time — the exact real-leaf
        // shape (`Text` does `let content = self.content.get();` at closure
        // build). This is WHY a stale, un-re-stamped closure measures the OLD
        // content: the value is frozen into the closure. A `marker.set(..)`
        // that is NOT followed by a node-context re-stamp leaves taffy holding
        // THIS closure, bound to the old glyph count.
        let glyphs = glyphs_for_marker(self.marker.get());
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let proposed_width = input.width;
            let size = {
                match proposed_width {
                    Some(w) => Size {
                        // The leaf never exceeds the proposed width; its HEIGHT is the
                        // width-dependent wrapped height — the load-bearing observable.
                        width: (glyphs * CHAR_W).min(w),
                        height: wrapped_height(glyphs, w),
                    },
                    None => Size {
                        width: glyphs * CHAR_W,
                        height: LINE_H,
                    },
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

/// Fixed-size leaf — a clean trailing sibling BELOW the wrap leaf. In a
/// top-to-bottom Column its Y position is downstream of the wrap leaf's
/// committed HEIGHT, so a warm pass that commits the wrap leaf's height from
/// STALE content displaces this sibling and breaks equality even if the wrap
/// leaf's own rect somehow matched. A second, independent bit-compare axis for
/// the failure class.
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

/// Root flex `Column` with `align: Stretch`. As the window root it is sized to
/// the viewport (shadow.rs FlexContainer ROOT half), so `align_items: Stretch`
/// stretches each `Auto × Auto` `measure_context` child to the viewport WIDTH —
/// which the connected solve then hands to the child's closure as a DEFINITE
/// proposed width (`measure_node`, `known.width == Some(w)`). Thus the wrap
/// leaf's resolved width TRACKS the viewport width, and a viewport-width change
/// re-probes the leaf at a new width. Self-contained (not the `column()`
/// builder) so the fixture is robust against builder-surface churn.
struct StretchColumn {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl StretchColumn {
    fn new(children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            inline: children,
            ids: Vec::new(),
        }
    }
}
impl Renderable for StretchColumn {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for StretchColumn {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "StretchColumn"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut self.inline);
        self.ids.reserve(drained.len());
        for child in drained {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(
            TaffyStyleContribution::flex(FlexDirection::Column)
                .with_gap(6.0)
                .with_padding(Insets {
                    top: 4.0,
                    right: 4.0,
                    bottom: 4.0,
                    left: 4.0,
                }), // Stretch each child to the container's (viewport-tracking) width
                    // so the measure closure receives a DEFINITE, viewport-driven
                    // proposed width — the whole point of the fixture.
        )
    }
}

/// Root over [WrapLeaf, trailing FixedLeaf]. One width-dependent content leaf
/// (the downgrade-eligible one) plus a clean trailing sibling whose Y is
/// downstream of the wrap leaf's committed height.
fn build_tree(marker: Signal<u32>) -> Box<dyn Widget> {
    Box::new(StretchColumn::new(vec![
        Box::new(WrapLeaf { marker }),
        Box::new(FixedLeaf { w: 50.0, h: 20.0 }),
    ]))
}

// Viewports. WIDE resolves the leaf at committed interior width `W == 192`
// (200 - 8px padding => floor(192/10) = 19 chars/line; A(20g) and B(25g) BOTH
// wrap to 2 lines ⇒ EQUAL height 40 at W, AND both raw measures clamp their
// width to the budget `min(glyphs*10, 192) == 192` ⇒ the RAW pairs are BIT-EQUAL
// `(192, 40)` for both — downgrade-eligible under p7-1-01's settled compare).
// NARROW resolves it at committed interior width `W' == 100` (108 - 8px padding
// => floor(100/10) = 10 chars/line; A(20g) wraps to 2 lines ⇒ 40, B(25g) to 3
// lines ⇒ 60 ⇒ DIFFERENT height at W'). The EXACT boundary is ALSO asserted at
// runtime from fresh cold oracles (premises 1, 2 & 3 below): premise 1 = A==B
// height at W; premise 2 = A!=B height at W'; premise 3 = the two contents'
// COLD committed WrapLeaf rects at W are BIT-IDENTICAL on all four fields
// (fencing downgrade-eligibility the way premises 1-2 fence the heights) — so
// the harness never silently depends on the arithmetic staying fixed under a
// padding/CHAR_W change, and can never go silently VACUOUS (a change that made
// the edit non-eligible fails LOUDLY at premise 3 instead).
const VP_WIDE: Size = Size {
    width: 200.0,
    height: 600.0,
};
const VP_NARROW: Size = Size {
    width: 108.0,
    height: 600.0,
};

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

fn assert_warm_equals_cold(warm: &Geometry, cold: &Geometry) {
    assert_eq!(
        warm.len(),
        cold.len(),
        "WARM/COLD EQUALITY VIOLATION: warm walked {} widgets, cold {} — identical \
         final specs must enumerate identical structures.",
        warm.len(),
        cold.len()
    );
    for (i, ((wn, wr), (cn, cr))) in warm.iter().zip(cold.iter()).enumerate() {
        assert_eq!(
            wn, cn,
            "WARM/COLD EQUALITY VIOLATION: DFS position {i} is `{wn}` warm but `{cn}` \
             cold — structural correspondence broken (id/DFS determinism)."
        );
        let wr = wr.unwrap_or_else(|| {
            panic!(
                "WARM/COLD EQUALITY VIOLATION: `{wn}` (pos {i}) has NO rect after the WARM \
                 edit+resize sequence — a skip gate suppressed the bounds-commit walk for a \
                 widget the cold oracle DID commit."
            )
        });
        let cr = cr.unwrap_or_else(|| {
            panic!("HARNESS PREMISE BROKEN: cold `{cn}` (pos {i}) has no rect.")
        });
        assert!(
            wr.iter().all(|v| v.is_finite()) && cr.iter().all(|v| v.is_finite()),
            "WARM/COLD EQUALITY VIOLATION: non-finite rect at `{wn}`: {wr:?} vs {cr:?}."
        );
        assert!(
            rect_bits_equal(wr, cr),
            "WARM/COLD EQUALITY VIOLATION: `{wn}` (pos {i}) differs BIT-PATTERN between the \
             WARM runtime (a same-height-at-W content edit, then a resize to W') and the COLD \
             fresh-runtime oracle solving the identical FINAL tree at W'.\n  warm = {wr:?}\n  \
             cold = {cr:?}\nThe load-bearing T1 failure class: a downgraded same-height-at-W \
             edit that does NOT re-stamp the leaf's taffy node-context leaves taffy replaying \
             the STALE (old-content) width-dependent closure after the resize, so the warm side \
             commits the OLD content's height at W' while the cold tree measures the NEW content \
             — bit-divergence. T1 (p7-1-01) must consume the restamp queue so the downgraded \
             leaf's node-context is refreshed; do NOT weaken to an approximate compare; do NOT \
             replace the cold oracle with a same-runtime re-pass (it would inherit the same \
             stale taffy cache)."
        );
    }
    assert!(
        warm.len() >= 3,
        "NON-VACUITY: only {} widgets compared (need >= 3: StretchColumn + WrapLeaf + FixedLeaf).",
        warm.len()
    );
}

/// Build a warm runtime, drive `initial → edited` marker edits through the REAL
/// `Signal::set` + `flush_signals` + `layout` + `paint` frame loop across a
/// viewport RESIZE, and return the committed geometry after the resize. The
/// leaf resolves at `W` under `vp1` (first frame + the edit), then at `W'` under
/// `vp2` (the resize frame).
fn warm_edit_then_resize(
    window_raw: u64,
    initial: u32,
    edited: u32,
    vp1: Size,
    vp2: Size,
) -> Geometry {
    let scope = SignalScope::new();
    scope.run(|| {
        let marker = Signal::new(initial);
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(window_raw).unwrap()));
        let (root_id, _h) = runtime.arena_mut().insert_dyn(build_tree(marker.clone()));
        runtime.set_root(root_id);

        // ── Frame 1 @ vp1 (leaf resolves at W): full solve + paint. Clears
        //    DirtyBits and populates the committed bounds / taffy node-context
        //    at width W.
        runtime.layout(vp1);
        let mut spy = openapp_paint::test_support::MockPainter::default();
        runtime.paint(&mut spy);

        // ── Frame 2 @ vp1: the same-height-at-W content edit. `initial→edited`
        //    measures EQUAL height at W (asserted via the cold oracle in the
        //    test body) — the class T1 downgrades to paint-only. The edit goes
        //    through the REAL signal path (the tracked value changed), so the
        //    leaf genuinely dirties; the downgrade — not the absence of a
        //    dirty — is what would leave layout_dirty clear once T1 lands.
        marker.set(edited);
        let _ = runtime.flush_signals();
        runtime.layout(vp1);
        let mut spy = openapp_paint::test_support::MockPainter::default();
        runtime.paint(&mut spy);

        // ── Frame 3 @ vp2 (RESIZE — leaf re-resolves at W'): NO signal write,
        //    NO manual dirtying. A resize-only frame marks no widget, so no
        //    re-stamp happens here. taffy re-probes the leaf at W'. With T1's
        //    restamp queue consumed, the leaf's node-context carries the NEW
        //    content → correct height at W'. Without it (the mutation), taffy
        //    replays the STALE closure → OLD content's height at W'.
        runtime.layout(vp2);
        let mut spy = openapp_paint::test_support::MockPainter::default();
        runtime.paint(&mut spy);

        geometry(&runtime, root_id)
    })
}

/// Build a FRESH COLD runtime that solves the identical FINAL tree (final
/// marker, final viewport) in one solve — nothing cached, nothing to replay.
fn cold_at_final(window_raw: u64, final_marker: u32, vp: Size) -> Geometry {
    let scope = SignalScope::new();
    scope.run(|| {
        let marker = Signal::new(final_marker);
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(window_raw).unwrap()));
        let (root_id, _h) = runtime.arena_mut().insert_dyn(build_tree(marker));
        runtime.set_root(root_id);
        runtime.layout(vp);
        geometry(&runtime, root_id)
    })
}

/// Return the committed rect (`[x, y, w, h]`) of the sole `WrapLeaf` in a
/// geometry map.
fn wrap_leaf_rect(geo: &Geometry) -> [f32; 4] {
    let rects: Vec<[f32; 4]> = geo
        .iter()
        .filter(|(n, _)| n == "WrapLeaf")
        .filter_map(|(_, r)| *r)
        .collect();
    assert_eq!(
        rects.len(),
        1,
        "HARNESS PREMISE BROKEN: expected exactly 1 WrapLeaf rect, got {}.",
        rects.len()
    );
    rects[0]
}

/// Return the committed height of the sole `WrapLeaf` in a geometry map.
fn wrap_leaf_height(geo: &Geometry) -> f32 {
    wrap_leaf_rect(geo)[3]
}

/// GREEN SEAM — width-dependent same-height-at-W edit, then a resize to W':
/// warm bounds must bit-equal a fresh cold solve of the final tree at W'.
#[test]
fn width_dependent_downgrade_then_resize_equals_cold() {
    // Content markers: A = 0 (20 glyphs), B = 2 (25 glyphs) — both EXCEED the
    // WIDE line budget (19 chars/line), so:
    //   WIDE viewport (interior W=192)   → both wrap to 2 lines ⇒ EQUAL height
    //     40, AND both raw widths clamp to the budget 192 ⇒ RAW pairs BIT-EQUAL
    //     `(192, 40)` ⇒ the A->B edit is DOWNGRADE-ELIGIBLE (fenced by premise 3);
    //   NARROW viewport (interior W'=100) → A wraps to 2 lines (40), B to 3 lines
    //     (60) ⇒ DIFFERENT height ⇒ a stale replay commits an OBSERVABLY wrong
    //     height (fenced by premise 2).
    let initial = 0u32; // content A (20 glyphs)
    let edited = 2u32; // content B (25 glyphs)

    let (warm, cold, cold_at_wide_a, cold_at_wide_b) = on_main(move || {
        let warm = warm_edit_then_resize(0x7101_0001, initial, edited, VP_WIDE, VP_NARROW);
        let cold = cold_at_final(0x7101_0002, edited, VP_NARROW);
        // Harness-premise oracles (fresh runtimes, one solve each):
        //   - both contents measure EQUAL height at the WIDE width W;
        //   - the two contents measure DIFFERENT heights at the NARROW width W'
        //     (asserted below via `cold` for B vs a fresh A-at-W' solve).
        let cold_at_wide_a = cold_at_final(0x7101_0003, initial, VP_WIDE);
        let cold_at_wide_b = cold_at_final(0x7101_0004, edited, VP_WIDE);
        (warm, cold, cold_at_wide_a, cold_at_wide_b)
    });

    // ── Harness premise 1: the edit IS same-height at the WIDE width W.
    // If A and B measured differently at W, the edit would NOT be in the class
    // T1 downgrades, and the witness would not exercise the failure mode.
    let h_a_wide = wrap_leaf_height(&cold_at_wide_a);
    let h_b_wide = wrap_leaf_height(&cold_at_wide_b);
    assert_eq!(
        h_a_wide.to_bits(),
        h_b_wide.to_bits(),
        "HARNESS PREMISE BROKEN: contents A and B must measure EQUAL height at the WIDE width W \
         (so the edit is the same-height-at-W class T1 downgrades), but A={h_a_wide} B={h_b_wide}."
    );

    // ── Harness premise 3 (DOWNGRADE-ELIGIBILITY FENCE — the fix for the
    // Council #2 round-3 vacuity finding). The load-bearing gate below only
    // exercises the T1 failure class if the A->B edit is genuinely
    // DOWNGRADE-ELIGIBLE under p7-1-01's settled compare: memo lookup keyed at
    // the leaf's COMMITTED width, then an f32-bits compare of the RAW measure on
    // ALL FOUR fields. The proxy for that eligibility, observable from the
    // outside, is that the two contents' COLD committed WrapLeaf RECTS at the
    // WIDE viewport are BIT-IDENTICAL on ALL FOUR fields (x, y, w, h) — if they
    // are, the same-width memo entry and the fresh re-measure are bit-equal and
    // the flush arm downgrades; if execution-time details ever changed
    // eligibility (a padding/CHAR_W/budget shift that made the raw widths or
    // heights diverge at the committed wide width), the edit would NO LONGER
    // downgrade, the RED-flip mutation would leave the file GREEN, and the seam
    // would go SILENTLY VACUOUS. This premise makes that failure LOUD: it fails
    // HERE, at the premise, instead of the gate passing for the wrong reason.
    // (Premise 1 fences only the height; this fences the full four-field rect —
    // the exact tuple the settled compare keys on.)
    let rect_a_wide = wrap_leaf_rect(&cold_at_wide_a);
    let rect_b_wide = wrap_leaf_rect(&cold_at_wide_b);
    assert!(
        rect_bits_equal(rect_a_wide, rect_b_wide),
        "HARNESS PREMISE BROKEN (downgrade-eligibility fence): contents A and B must commit \
         BIT-IDENTICAL WrapLeaf rects at the WIDE width W on all four fields — otherwise the \
         A->B edit is NOT downgrade-eligible under p7-1-01's settled compare (memo lookup at the \
         committed width + f32-bits RAW compare on ALL fields) and this seam is VACUOUS (its \
         RED-flip mutation would leave the file green). A={rect_a_wide:?} B={rect_b_wide:?}. If \
         this trips, the glyph counts no longer straddle the wide line budget the way the \
         `glyphs_for_marker` doc derives — re-derive against the actual committed interior width."
    );

    // ── Harness premise 2: the two contents measure DIFFERENT heights at the
    // NARROW width W'. This is what makes the stale-vs-fresh divergence
    // OBSERVABLE: if they measured equal at W' too, a stale replay would
    // coincidentally match and the seam would be vacuous. `cold` is content B
    // at W'; compare against a fresh content-A-at-W' solve.
    let cold_at_narrow_a = on_main(move || cold_at_final(0x7101_0005, initial, VP_NARROW));
    let h_a_narrow = wrap_leaf_height(&cold_at_narrow_a);
    let h_b_narrow = wrap_leaf_height(&cold); // cold == content B at W'
    assert_ne!(
        h_a_narrow.to_bits(),
        h_b_narrow.to_bits(),
        "HARNESS PREMISE BROKEN: contents A and B must measure DIFFERENT heights at the NARROW \
         width W' (so a stale-content replay is observably wrong), but A={h_a_narrow} \
         B={h_b_narrow}. Without this, the seam cannot distinguish a stale replay from a correct \
         solve.",
    );

    // ── The load-bearing property: warm (edit-at-W then resize-to-W') bounds
    // are bit-exactly the cold (fresh, final content B at W') bounds.
    assert_warm_equals_cold(&warm, &cold);
}
