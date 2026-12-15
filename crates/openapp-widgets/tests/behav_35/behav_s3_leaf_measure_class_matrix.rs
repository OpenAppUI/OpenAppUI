//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ GREEN CLASSIFICATION SEAM — sizing-ssot **S3** (`is_red = false`). ║
//! ║ Amendment-3 leaf-measure-path classification as an EXECUTABLE      ║
//! ║ matrix over COMMITTED arena rects, under an explicit               ║
//! ║ `.align(AlignItems::Stretch)` column parent.                      ║
//! ║ DO NOT delete. DO NOT `#[ignore]`. DO NOT widen the EPS window to  ║
//! ║ absorb a classification flip.                                     ║
//! ║ Registry: docs/build/sizing-ssot/INDEX.md (S3).                  ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! # Why this is GREEN today (and stays GREEN post-flip)
//!
//! S3 flips the *default* cross-axis alignment of `column()`/`row()`/
//! `container()` from `AlignItems::Start` to `AlignItems::Stretch`. This file
//! does NOT ride the default: it applies `.align(AlignItems::Stretch)`
//! **explicitly**, so it is green on today's `Start`-default tree AND after the
//! flip lands (when the same behavior becomes the *bare*-`column()` contract).
//! It is the executable form of amendment 3 in
//! `docs/openapp-sizing-ssot-deficiency.md`:
//!
//! > *"The global Stretch flip is a classification task. Definite cross sizes
//! > defeat Stretch — which leaf measure paths stamp definite `Length`s vs
//! > min-floors decides the real blast."*
//!
//! Under an explicit-`Stretch` column, the reconciler's per-leaf style-stamp
//! arms fall into four observable classes, and THIS is the table (measured on
//! COMMITTED rects, never on source / config getters):
//!
//! | leaf class                     | production stamp arm       | cross extent under Stretch |
//! |--------------------------------|----------------------------|----------------------------|
//! | `IntrinsicSize::rigid(size)`       | shadow.rs:4206-4216 (`Length×Length`) | **stays at its intrinsic** (a definite cross `Length` DEFEATS Stretch) |
//! | `measure_context` (Auto×Auto)  | shadow.rs:2028-2029 + 2149 | **stretches to the content-box line** |
//! | no-hook `Renderable` (min-floor)| shadow.rs:2089-2096 (`min_size` floor + `Auto` size) | **stretches ABOVE its floor** to the content box |
//! | full-bleed child (`Percent(1.0)`)| shadow.rs:2032-2036 (parent full-bleed) | **stays `Percent(1.0)`** — 100% of its FILL parent, align-independent |
//!
//! # What this SEAM gates (the blast-analysis precondition)
//!
//! S3's blast analysis rests on knowing exactly which leaf paths stamp a
//! **definite cross `Length`** (immune to the flip — they never stretch) vs a
//! **min-floor / `Auto`** (governed by the flip — they DO stretch). This seam
//! pins that classification behaviorally so the flip card can trust it. The two
//! load-bearing stamp sites are:
//!
//! - `crates/openapp-widget/src/shadow.rs:2092` — the no-hook `Renderable`-leaf
//!   `min_size` FLOOR (`Dimension::Length` on `min_size`, `Auto` on `size`).
//! - `crates/openapp-widget/src/shadow.rs:4206` — the `RigidLeaf`
//!   definite `Length × Length` `size`.
//!
//! # Mutation resistance (the documented flips)
//!
//! This is a coverage seam (`is_red = false`), so the RED bar is a MUTATION,
//! not a gap. Each mutation below flips a distinct matrix cell RED:
//!
//! 1. **min-floor → definite `Length`** at `shadow.rs:2092-2095`: change the
//!    no-hook stamp from `min_size = Length` (+ `size` `Auto`) to
//!    `size = Length`. A definite cross `Length` defeats Stretch, so the
//!    no-hook leaf would STOP stretching — `no_hook_leaf_stretches_above_floor`
//!    reads its 40px intrinsic instead of the ~320px content box → RED.
//! 2. **`RigidLeaf` `Length` → min-floor** at `shadow.rs:4206-4215`: change
//!    the `RigidLeaf` non-root stamp from a definite `size = Length×Length`
//!    to a `min_size` floor (+ `size` `Auto`). The intrinsic leaf would START
//!    stretching — `intrinsic_leaf_does_not_stretch` reads ~320px instead of
//!    its 56px intrinsic → RED.
//! 3. **drop the `Auto×Auto` measure override** (force the captured frozen
//!    `Length` at `shadow.rs:2028-2029`): the measure-context leaf would freeze
//!    at its intrinsic — `measure_context_leaf_stretches_to_line` reads 72px
//!    instead of the content box → RED.
//! 4. **`Percent(1.0)` → intrinsic** at `shadow.rs:2033-2035`: the full-bleed
//!    child would collapse to its inner leaf's 40px intrinsic instead of
//!    tracking its FILL parent — `full_bleed_child_stays_percent_one` reads a
//!    sub-unity ratio → RED.
//!
//! A comparator hard-wired to pass, or an EPS window widened past the
//! intrinsic/content-box gap (≥ 248px on these fixtures), cannot survive any of
//! the four.
//!
//! # AP#18 revert-replay note
//!
//! S3's default flip does NOT green or re-RED this file — it rides an
//! *explicit* `.align(Stretch)`, invariant across the flip. Its RED bar is the
//! stamp-site mutations above (revert each mutation ⇒ the cell greens again).
//! It is the STABLE classification the flip's blast card cites; the flip's own
//! RED gate lives in `redx_s3_column_default_cross_stretch.rs` /
//! `redx_s3_row_default_cross_stretch.rs` / `redx_s3_container_default_child_cross_fill.rs`.
//!
//! Run (single named target only — never the whole-crate suite, which carries
//! an intentional RED-spec backlog):
//! ```text
//! cargo test -p openapp-widgets --test behav_s3_leaf_measure_class_matrix
//! ```

#![forbid(unsafe_code)]
use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::AlignItems;
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{column, selectable_row};

// ── `on_main` single-worker serializer (canonical crate template). The
//    `openapp-signals` runtime is main-thread-pinned; a single-worker
//    serializer runs every test body on ONE worker thread so the
//    thread-affinity debug-assert cannot fire under parallel `cargo test`. ─────

use openapp_widgets_testkit::on_main;

// ═══════════════════════════════════════════════════════════════════════
// The four leaf classes — each a MINIMAL custom leaf that reaches EXACTLY
// one production style-stamp arm, so a mutation to that arm flips its cell.
// ═══════════════════════════════════════════════════════════════════════

const LEAF_H: f32 = 24.0;
const LEAF_FILL: u32 = 0x00_40_A0_FF;

// Intrinsic widths, all far below the column content box (~320) so the
// stretch / no-stretch verdict is a ≥248px gap, not an EPS-sized nudge.
const INTRINSIC_LEAF_W: f32 = 56.0; // Mechanism-A definite Length (no stretch)
const MEASURE_LEAF_W: f32 = 72.0; //   Mechanism-B Auto×Auto (stretches)
const NO_HOOK_LEAF_W: f32 = 40.0; //   no-hook min-floor (stretches above floor)
const FULL_BLEED_INNER_W: f32 = 40.0; // inner leaf inside a full-bleed FILL

fn paint_solid(ctx: &mut PaintCtx<'_>, bounds: Rect) {
    ctx.painter
        .fill_rect(bounds, &Paint::Solid(Color::from_rgba_u32(LEAF_FILL)));
}

/// CLASS 1 — a RIGID intrinsic leaf: its one size door answers
/// `IntrinsicSize::rigid(size)`, routing to `ShadowTree::rigid_leaf_style`,
/// which stamps a definite `Length × Length` `size`. (Heat 2 / U5-1 a3: was the
/// `IntrinsicLeaf` contribution; the cell is re-pinned on the one door's stretch
/// policy — a rigid leaf does not reach the content box, a default one does.) A definite cross `Length` DEFEATS the parent's
/// `align_items: Stretch` (taffy honors a definite size over align-stretch), so
/// this leaf stays at its intrinsic width even under an explicit-Stretch column.
struct RigidLeaf {
    w: f32,
}
impl Renderable for RigidLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        paint_solid(ctx, bounds);
    }
}
impl Widget for RigidLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "S3RigidLeaf"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: self.w,
            height: LEAF_H,
        }))
    }
}

/// CLASS 2 — a `measure_context` (Mechanism-B) leaf: overrides
/// `measure_context` to return a width→`Size` closure, routing to the None
/// arm's `leaf_measure_present` branch (shadow.rs:2028-2029) → `Style::default()`
/// → the measure block stamps an `Auto × Auto` node carrying the closure. An
/// `Auto` cross size is exactly what `align_items: Stretch` grows to the
/// content-box line — so this leaf stretches. (NO `intrinsic_size` override, so
/// the derived-default path is NOT taken; NO `taffy_style_contribution`.)
struct MeasureLeaf {
    w: f32,
}
impl Renderable for MeasureLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        paint_solid(ctx, bounds);
    }
}
impl Widget for MeasureLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "S3MeasureLeaf"
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        // A width→Size measure closure (the P4.15.6 leaf contract). It reports
        // the leaf's intrinsic content; the CROSS axis under Stretch is grown by
        // taffy independently of this closure. Deliberately NOT `width.unwrap_or`
        // pinning the cross — the content-size vs stretch distinction is the
        // point.
        let w = self.w;
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed_width = input.width;
            let size = {
                Size {
                    width: w,
                    height: LEAF_H,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

/// CLASS 3 — a no-hook `Renderable` leaf: NO `taffy_style_contribution`, NO
/// `measure_context`. Reaches the None arm's no-hook fallback
/// (shadow.rs:2089-2096), which stamps its measured size as a per-axis
/// `min_size` FLOOR (+ `Auto` `size` + `flex_grow 0`). Under `Start`/`Center`
/// it sits AT the floor; under `Stretch` the cross axis grows ABOVE the floor
/// to fill the container. This is the leaf shape S3's default flip governs.
struct NoHookLeaf {
    w: f32,
}
impl Renderable for NoHookLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        paint_solid(ctx, bounds);
    }
}
impl Widget for NoHookLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: self.w,
            height: LEAF_H,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "S3NoHookLeaf"
    }
    // NO hook overrides → the no-hook measure-fallback governs this node.
}

// ── Fixture geometry. A root `column()` fills the viewport; padding defaults
//    to 0 ⇒ content-box width == the column's committed width. The viewport is
//    wide enough that the content box (~320) dwarfs every intrinsic leaf width
//    (40/56/72), so a 0.5px window admits no real regression: the stretch law
//    diverges by ≥248px on these fixtures. ────────────────────────────────────

const VIEW: Size = Size {
    width: 320.0,
    height: 240.0,
};
const EPS: f32 = 0.5;

fn children_of(rt: &Runtime, id: WidgetId) -> Vec<WidgetId> {
    let mut out = Vec::new();
    if let Some(w) = rt.arena().get(id) {
        w.children(&mut out);
    }
    out
}

/// Mount `leaf` as the SOLE child of an explicit-`Stretch` root `column()`,
/// drive the production `Runtime::layout`, and return `(column_content_box_w,
/// leaf_committed_w)` read from the runtime's committed-bounds sidecar.
fn stretch_column_leaf_widths<W: Widget + 'static>(window_raw: u64, leaf: W) -> (f32, f32) {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut rt = Runtime::new(WindowId::from_raw(
            NonZeroU64::new(window_raw).expect("non-zero window seed"),
        ));
        let col = rt.scope_run(|| column().align(AlignItems::Stretch).child(leaf));

        let (root_id, _h) = rt.insert_dyn_scoped(Box::new(col));
        rt.set_root(root_id);
        rt.layout(VIEW);

        let kids = children_of(&rt, root_id);
        assert_eq!(
            kids.len(),
            1,
            "fixture: the Stretch column must register exactly ONE child, got {}",
            kids.len()
        );

        let bounds = rt.bounds_for_test_support();
        let rect_of = |id: WidgetId| -> Rect {
            bounds
                .get(id)
                .expect("every node has a committed bounds entry after Runtime::layout")
        };
        let col_rect = rect_of(root_id);
        let leaf_rect = rect_of(kids[0]);
        (col_rect.size.width, leaf_rect.size.width)
    })
}

// ═══════════════════════════════════════════════════════════════════════
// THE MATRIX — one #[test] per class cell.
// ═══════════════════════════════════════════════════════════════════════

/// CELL 1 — `RigidLeaf` (definite `Length` stamp) does NOT change cross
/// extent: it stays at its 56px intrinsic even under explicit Stretch.
/// Mutation flip: `shadow.rs:4206` `Length` → min-floor ⇒ this reads ~320 → RED.
#[test]
fn intrinsic_leaf_does_not_stretch() {
    let (content_w, leaf_w) = on_main(|| {
        stretch_column_leaf_widths(
            0x53_10_01,
            RigidLeaf {
                w: INTRINSIC_LEAF_W,
            },
        )
    });

    // Setup sanity: the column filled the viewport, so its content box dwarfs
    // the leaf's intrinsic — a stretch and a no-stretch verdict are ≥248px apart.
    assert!(
        (content_w - VIEW.width).abs() <= EPS,
        "SETUP: root Stretch column must fill the {vw}px viewport width; got \
         {content_w}.",
        vw = VIEW.width,
    );
    assert!(
        content_w > INTRINSIC_LEAF_W + 200.0,
        "SETUP: content box {content_w} must dwarf the intrinsic width \
         {INTRINSIC_LEAF_W} for the classification to be observable.",
    );

    assert!(
        (leaf_w - INTRINSIC_LEAF_W).abs() <= EPS,
        "sizing-ssot S3 classification — a `RigidLeaf` (definite \
         `Length × Length` stamp, shadow.rs:4206-4216) must KEEP its intrinsic \
         cross width {INTRINSIC_LEAF_W} under an explicit `.align(Stretch)` \
         column; got committed width {leaf_w}. A definite cross `Length` DEFEATS \
         `align_items: Stretch`. If this reads the content box {content_w}, the \
         4206 stamp became a min-floor (Stretch no longer defeated) — the \
         mutation this cell gates.",
    );
}

/// CELL 2 — a `measure_context` (Auto×Auto) leaf DOES stretch to the content-box
/// line. Mutation flip: drop the `Auto×Auto` override (freeze the captured
/// `Length` at `shadow.rs:2028-2029`) ⇒ this reads 72 → RED.
#[test]
fn measure_context_leaf_stretches_to_line() {
    let (content_w, leaf_w) =
        on_main(|| stretch_column_leaf_widths(0x53_10_02, MeasureLeaf { w: MEASURE_LEAF_W }));

    assert!(
        content_w > MEASURE_LEAF_W + 200.0,
        "SETUP: content box {content_w} must dwarf the intrinsic {MEASURE_LEAF_W}.",
    );
    assert!(
        (leaf_w - content_w).abs() <= EPS,
        "sizing-ssot S3 classification — a `measure_context` leaf is stamped \
         `Auto × Auto` (shadow.rs:2028-2029 + the measure block), so under an \
         explicit `.align(Stretch)` column its cross axis STRETCHES to the \
         content-box line {content_w}; got {leaf_w} (intrinsic {MEASURE_LEAF_W}). \
         If this reads ~{MEASURE_LEAF_W}, the Auto×Auto override was dropped and \
         the leaf re-froze at its captured `Length` — the mutation this cell \
         gates.",
    );
}

/// CELL 3 — a no-hook `Renderable` leaf (min-floor stamp) DOES stretch ABOVE its
/// 40px floor to the content box. Mutation flip: `shadow.rs:2092` min-floor →
/// definite `Length` ⇒ this reads 40 → RED.
#[test]
fn no_hook_leaf_stretches_above_floor() {
    let (content_w, leaf_w) =
        on_main(|| stretch_column_leaf_widths(0x53_10_03, NoHookLeaf { w: NO_HOOK_LEAF_W }));

    assert!(
        content_w > NO_HOOK_LEAF_W + 200.0,
        "SETUP: content box {content_w} must dwarf the floor {NO_HOOK_LEAF_W}.",
    );
    assert!(
        (leaf_w - content_w).abs() <= EPS,
        "sizing-ssot S3 classification — a no-hook `Renderable` leaf is stamped \
         a `min_size` FLOOR + `Auto` size (shadow.rs:2089-2096), so under an \
         explicit `.align(Stretch)` column its cross axis grows ABOVE the \
         {NO_HOOK_LEAF_W} floor to the content-box line {content_w}; got \
         {leaf_w}. If this reads ~{NO_HOOK_LEAF_W}, the 2092 stamp became a \
         definite `size = Length` (which defeats Stretch) — the mutation this \
         cell gates.",
    );
}

/// CELL 4 — a full-bleed child (`Percent(1.0)`) stays 100% of its FILL parent,
/// align-independent. A `selectable_row` is `FillContainer { full_bleed_child:
/// true }`, so its inner child is sized `Percent(1.0) × Percent(1.0)`
/// (shadow.rs:2032-2036), OVERRIDING the child's own intrinsic. The observable
/// is the ratio inner_width / row_width == 1.0 (align-invariant). Mutation flip:
/// `shadow.rs:2033-2035` `Percent(1.0)` → intrinsic ⇒ the ratio drops below 1
/// (inner collapses to its 40px intrinsic) → RED.
#[test]
fn full_bleed_child_stays_percent_one() {
    let (row_w, inner_w) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(
                NonZeroU64::new(0x53_10_04).expect("non-zero window seed"),
            ));
            let col = rt.scope_run(|| {
                column()
                    .align(AlignItems::Stretch)
                    .child(selectable_row(NoHookLeaf {
                        w: FULL_BLEED_INNER_W,
                    }))
            });

            let (root_id, _h) = rt.insert_dyn_scoped(Box::new(col));
            rt.set_root(root_id);
            rt.layout(VIEW);

            let col_kids = children_of(&rt, root_id);
            assert_eq!(
                col_kids.len(),
                1,
                "fixture: the Stretch column must register exactly ONE child \
                 (the selectable_row), got {}",
                col_kids.len()
            );
            let row_id = col_kids[0];
            let row_kids = children_of(&rt, row_id);
            assert_eq!(
                row_kids.len(),
                1,
                "fixture: the selectable_row must register exactly ONE full-bleed \
                 content child, got {}",
                row_kids.len()
            );

            let bounds = rt.bounds_for_test_support();
            let rect_of = |id: WidgetId| -> Rect {
                bounds
                    .get(id)
                    .expect("committed bounds present after Runtime::layout")
            };
            (rect_of(row_id).size.width, rect_of(row_kids[0]).size.width)
        })
    });

    // Setup sanity: the full-bleed row is materially wider than the inner leaf's
    // intrinsic, so a collapse-to-intrinsic mutation is a ≥200px divergence.
    assert!(
        row_w > FULL_BLEED_INNER_W + 200.0,
        "SETUP: the FILL row width {row_w} must dwarf the inner leaf's intrinsic \
         {FULL_BLEED_INNER_W} for the `Percent(1.0)` verdict to be observable.",
    );
    assert!(
        (inner_w - row_w).abs() <= EPS,
        "sizing-ssot S3 classification — a full-bleed child of a \
         `FillContainer {{ full_bleed_child: true }}` (selectable_row) is sized \
         `Percent(1.0)` (shadow.rs:2032-2036), so it stays 100% of its FILL \
         parent regardless of the column's cross-axis default; got inner width \
         {inner_w} vs row width {row_w}. If inner collapses toward \
         {FULL_BLEED_INNER_W}, the `Percent(1.0)` stamp was replaced by the \
         child's intrinsic — the mutation this cell gates.",
    );
}

/// THE MATRIX AS ONE ASSERTION — the four cells together are the amendment-3
/// classification: exactly ONE class (`RigidLeaf`) does NOT reach the
/// content box; the other three DO. This composite fails if ANY single-arm
/// mutation collapses the table to "all stretch" or "none stretch" — the
/// signature a naive flip-everything or freeze-everything change would produce.
#[test]
fn amendment3_classification_matrix_holds() {
    let (c_intrinsic, w_intrinsic) = on_main(|| {
        stretch_column_leaf_widths(
            0x53_20_01,
            RigidLeaf {
                w: INTRINSIC_LEAF_W,
            },
        )
    });
    let (c_measure, w_measure) =
        on_main(|| stretch_column_leaf_widths(0x53_20_02, MeasureLeaf { w: MEASURE_LEAF_W }));
    let (c_nohook, w_nohook) =
        on_main(|| stretch_column_leaf_widths(0x53_20_03, NoHookLeaf { w: NO_HOOK_LEAF_W }));

    // All three columns are the same root-viewport-filling content box.
    for c in [c_intrinsic, c_measure, c_nohook] {
        assert!(
            (c - VIEW.width).abs() <= EPS,
            "SETUP: every Stretch column content box must be {vw}; got {c}.",
            vw = VIEW.width,
        );
    }

    let stretches = |committed_w: f32, content_w: f32| (committed_w - content_w).abs() <= EPS;

    // The classification table, as booleans.
    assert!(
        !stretches(w_intrinsic, c_intrinsic),
        "MATRIX: `RigidLeaf` must NOT stretch (definite cross `Length` \
         defeats Stretch); got committed {w_intrinsic} == content {c_intrinsic}.",
    );
    assert!(
        stretches(w_measure, c_measure),
        "MATRIX: a `measure_context` (Auto×Auto) leaf MUST stretch; got \
         committed {w_measure} != content {c_measure}.",
    );
    assert!(
        stretches(w_nohook, c_nohook),
        "MATRIX: a no-hook (min-floor) leaf MUST stretch above its floor; got \
         committed {w_nohook} != content {c_nohook}.",
    );

    // The distinguishing signature: the definite-Length class is the SOLE
    // non-stretcher. If a mutation flips its classification, the intrinsic
    // leaf's committed width converges to the content box and this fails.
    assert!(
        (w_intrinsic - INTRINSIC_LEAF_W).abs() <= EPS
            && (w_measure - c_measure).abs() <= EPS
            && (w_nohook - c_nohook).abs() <= EPS,
        "MATRIX: the amendment-3 classification must hold as a whole — \
         RigidLeaf stays at {INTRINSIC_LEAF_W} (got {w_intrinsic}), \
         measure_context fills {c_measure} (got {w_measure}), no-hook fills \
         {c_nohook} (got {w_nohook}). A collapse of this table is the blast the \
         S3 flip card's analysis depends on being false.",
    );
}
