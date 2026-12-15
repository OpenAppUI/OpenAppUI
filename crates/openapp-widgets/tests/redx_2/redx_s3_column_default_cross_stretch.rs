//! STANDING REGRESSION PIN — **GREENED BY sizing-ssot-31** (2026-08-06; was
//! the intentional-RED acceptance witness for the S3 cross-axis default flip
//! `AlignItems::Start` → `Stretch` for `column()`/`row()`; banner normalized
//! at the greening per the registry convention — assertions verbatim).
//!
//! # The flipped seam (file:line)
//!
//! `Column::new` seeds its `align` field from the ONE shared policy const
//! `openapp_widget::DEFAULT_FLEX_CROSS_ALIGN` (`shadow.rs`, sizing-ssot-41),
//! which sizing-ssot-31 flipped `Start → Stretch`. (Sibling consumer:
//! `Row::new`; the `Container` cross story rides the FillContainer
//! `Option<Alignment>` regime, greened by sizing-ssot-21 per INDEX R2.) The
//! `align` field is the declared SSOT read by the retained production path:
//! `Column::taffy_style_contribution` (`column.rs:532-537`) →
//! `TaffyStyleContribution::FlexContainer { align: align_to_style(self.align) }`
//! → `crates/openapp-widget/src/shadow.rs:6915 to_taffy_align` (Stretch maps 1:1)
//! → the connected taffy solve → the committed arena child `Rect`s the runtime
//! paints from and hit-tests against.
//!
//! # Why this was RED pre-31 (kept as the regression rationale)
//!
//! A BARE `column()` (no `.align(..)`) defaults its cross-axis alignment to
//! `AlignItems::Start`. Two **stretch-responsive** leaves (no-hook custom
//! `Renderable` leaves — measured via `Renderable::layout` and stamped as a
//! `min_size` FLOOR + `Auto` size + `flex_grow 0` at `shadow.rs:2089-2096`, the
//! stretch-preserving leaf shape) therefore sit AT their measured intrinsic
//! width on the cross axis: leaf A commits width 40, leaf B commits width 120.
//! Under the S3 target contract (default `Stretch`, flexbox parity) each child's
//! cross size would grow ABOVE its floor to the column's content-box width, so
//! both children would commit a width equal to the column's inner width. The RED
//! assertion — each child's committed width == the column's content-box width —
//! fails at the genuine downstream committed `Rect` (leaf A: 40 ≠ ~300), NOT at
//! setup: the companion `explicit_align_start_keeps_intrinsic_widths` proves the
//! fixture, the leaves, and the read-back are all sound (it is GREEN today and
//! stays GREEN after the flip — the sanctioned `.align(Start)` opt-out).
//!
//! # AP#18 revert-replay (verified at the -31 landing)
//!
//! Reverting the policy const `Stretch → Start` re-REDs this file at the same
//! width assertion — the assertion is anchored to the committed cross-axis
//! `Rect` extent that `align_items` on the container node directly governs in
//! the connected solve, so nothing but the genuine default flip greens it.
//!
//! # DO NOT
//!
//! DO NOT delete this file, DO NOT add `#[ignore]`, DO NOT weaken or invert
//! the width assertions. This file is now the standing regression gate on the
//! `column()` bare-default Stretch contract. See the phase INDEX at
//! `docs/build/sizing-ssot/INDEX.md`.
//!
//! # Band-aid-immunity
//!
//! The observable is each child's COMMITTED absolute `Rect`, read from the
//! runtime's `bounds_for_test_support()` sidecar AFTER the real production
//! `Runtime::layout` → connected `ShadowTree` solve — the very rects the runtime
//! paints from and hit-tests against. NOT a return value, NOT a config getter,
//! NOT the `align` field, NOT source text.
//!
//! Run (single named target only — never the whole-crate suite, which carries an
//! intentional RED-spec backlog):
//! ```text
//! cargo test -p openapp-widgets --test redx_s3_column_default_cross_stretch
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
use openapp_widgets::column;

// ── `on_main` single-worker serializer (canonical crate template). The
//    `openapp-signals` runtime is main-thread-pinned (`assert_main_thread`); a
//    single-worker serializer runs every test body on ONE worker thread so the
//    thread-affinity flake cannot fire. ────────────────────────────────────────

use openapp_widgets_testkit::on_main;

// ── A STRETCH-RESPONSIVE no-hook leaf. It reports a FIXED intrinsic size via
//    `Renderable::layout` ONLY — NO `taffy_style_contribution` (the `None`
//    default), NO `measure_context`, NO `IntrinsicLeaf`. The reconciler's no-hook
//    fallback (`shadow.rs:2089-2096`) measures it and stamps its reported size as
//    a per-axis `min_size` FLOOR with `Auto` size + `flex_grow 0`. Under
//    `align_items: Start` the cross axis sits AT the floor (its intrinsic width);
//    under `align_items: Stretch` the cross axis grows ABOVE the floor to fill
//    the container. This is precisely the leaf shape S3's default flip governs. ──

const LEAF_H: f32 = 24.0;
const LEAF_A_W: f32 = 40.0;
const LEAF_B_W: f32 = 120.0;
const LEAF_FILL: u32 = 0x00_40_A0_FF;

struct NoHookLeaf {
    intrinsic_w: f32,
}

impl Renderable for NoHookLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::from_rgba_u32(LEAF_FILL)));
    }
}

impl Widget for NoHookLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: self.intrinsic_w,
            height: LEAF_H,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "NoHookLeaf"
    }
    // NO `taffy_style_contribution` override → default `None` → the no-hook
    // measure-fallback branch (`min_size` floor + `Auto` size) governs this node.
}

// ── Fixture geometry. Column padding defaults to 0 ⇒ content-box width == the
//    column's committed width. The viewport is wide enough that the content-box
//    width (~300) dwarfs both intrinsic leaf widths (40, 120), so a 0.5 px
//    window admits no real regression: the law under test diverges by 260 px /
//    180 px on these fixtures. ─────────────────────────────────────────────────

const VIEW: Size = Size {
    width: 300.0,
    height: 200.0,
};
const EPS: f32 = 0.5;

/// Solved committed rects: `(column_rect, [leaf_a_rect, leaf_b_rect])`.
struct Solved {
    col: Rect,
    children: [Rect; 2],
}

/// Mount a two-leaf `column()` as the connected-tree ROOT, drive it through the
/// production `Runtime::layout` path, and read back the column's + each leaf's
/// committed absolute rect from the runtime's `WidgetBounds` sidecar.
///
/// `explicit_start = false` builds a BARE column (the S3 default under test);
/// `explicit_start = true` calls `.align(AlignItems::Start)` (the sanctioned
/// opt-out companion).
fn solve(explicit_start: bool) -> Solved {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut rt = Runtime::new(WindowId::from_raw(
            NonZeroU64::new(0x53_03_03).expect("non-zero window seed"),
        ));
        let col = rt.scope_run(|| {
            let base = column()
                .child(NoHookLeaf {
                    intrinsic_w: LEAF_A_W,
                })
                .child(NoHookLeaf {
                    intrinsic_w: LEAF_B_W,
                });
            if explicit_start {
                base.align(AlignItems::Start)
            } else {
                base
            }
        });

        let (root_id, _h) = rt.insert_dyn_scoped(Box::new(col));
        rt.set_root(root_id);
        rt.layout(VIEW);

        let mut child_ids: Vec<WidgetId> = Vec::new();
        rt.arena()
            .get(root_id)
            .expect("column root present in arena")
            .children(&mut child_ids);
        assert_eq!(
            child_ids.len(),
            2,
            "the fixture Column must register exactly TWO children, got {}",
            child_ids.len()
        );

        let bounds = rt.bounds_for_test_support();
        let rect_of = |id: WidgetId| {
            bounds
                .get(id)
                .expect("every node must have a committed bounds entry after Runtime::layout")
        };
        Solved {
            col: rect_of(root_id),
            children: [rect_of(child_ids[0]), rect_of(child_ids[1])],
        }
    })
}

// ── THE LAW (RED today) — a BARE column stretches both children to content box. ─

#[test]
fn bare_column_default_stretches_children_to_content_box() {
    let s = on_main(|| solve(false));

    let content_w = s.col.size.width; // column padding == 0 ⇒ content-box width.

    // Setup sanity: the column filled the viewport width, so the content box is
    // materially wider than either leaf's intrinsic width. If THIS fails the
    // fixture is broken and the width law below proves nothing.
    assert!(
        (content_w - VIEW.width).abs() <= EPS,
        "SETUP: a bare root column must fill the {vw}px viewport width; got \
         committed width {content_w}. (This is not the law under test — it \
         guards the content-box baseline.)",
        vw = VIEW.width,
    );
    assert!(
        content_w > LEAF_B_W + 1.0,
        "SETUP: content-box width {content_w} must dwarf both intrinsic leaf \
         widths ({LEAF_A_W}, {LEAF_B_W}) for the stretch gap to be observable.",
    );

    // THE LAW: under the S3 target default (`Stretch`), each stretch-responsive
    // child's committed CROSS-axis width equals the column's content-box width.
    let a_w = s.children[0].size.width;
    let b_w = s.children[1].size.width;
    assert!(
        (a_w - content_w).abs() <= EPS,
        "sizing-ssot S3 — leaf A (intrinsic {LEAF_A_W}) committed width {a_w} \
         must equal the column content-box width {content_w}. A BARE `column()` \
         must default its cross-axis alignment to `Stretch` (flexbox parity) so \
         a stretch-responsive child fills the content box. A failure here means \
         the shared policy const (DEFAULT_FLEX_CROSS_ALIGN) reverted to `Start`, \
         pinning the child AT its `min_size` intrinsic floor (40) — the \
         sizing-ssot-31 contract regressed. The const flows through \
         `FlexContainer{{align}}` → `shadow.rs to_taffy_align` → the connected \
         solve's committed rects.",
    );
    assert!(
        (b_w - content_w).abs() <= EPS,
        "sizing-ssot S3 — leaf B (intrinsic {LEAF_B_W}) committed width {b_w} \
         must equal the column content-box width {content_w} under the default \
         `Stretch` contract. A failure means the default reverted to \
         `AlignItems::Start` (child pinned at its intrinsic 120).",
    );
    // The two DIFFERING-intrinsic leaves must resolve to the SAME committed
    // width — the defining signature of cross-axis Stretch (vs Start, which
    // preserves the 40/120 divergence).
    assert!(
        (a_w - b_w).abs() <= EPS,
        "sizing-ssot S3 — two children of DIFFERING intrinsic widths \
         ({LEAF_A_W}, {LEAF_B_W}) must commit EQUAL widths under default \
         `Stretch`; got {a_w} and {b_w}. A divergence means the `Start` \
         default came back in force (policy-const regression).",
    );
}

// ── THE OPT-OUT (GREEN in both worlds) — explicit `.align(Start)` keeps the
//    intrinsic widths, locking the sanctioned escape hatch. ────────────────────

#[test]
fn explicit_align_start_keeps_intrinsic_widths() {
    let s = on_main(|| solve(true));

    let a_w = s.children[0].size.width;
    let b_w = s.children[1].size.width;

    assert!(
        (a_w - LEAF_A_W).abs() <= EPS,
        "OPT-OUT: explicit `.align(AlignItems::Start)` must keep leaf A at its \
         intrinsic width {LEAF_A_W}; got {a_w}. This arm is GREEN in BOTH worlds \
         (today's default AND after the S3 flip) — it locks the sanctioned \
         `.align(Start)` opt-out. If it ever reads the content-box width, the \
         opt-out stopped reaching the node.",
    );
    assert!(
        (b_w - LEAF_B_W).abs() <= EPS,
        "OPT-OUT: explicit `.align(AlignItems::Start)` must keep leaf B at its \
         intrinsic width {LEAF_B_W}; got {b_w}.",
    );
    // And the divergence is preserved — the signature that Start did NOT stretch.
    assert!(
        (b_w - a_w).abs() > 1.0,
        "OPT-OUT: under explicit `.align(Start)` the two differing-intrinsic \
         leaves must KEEP their {LEAF_A_W}/{LEAF_B_W} divergence; got {a_w} and \
         {b_w} (collapsed to equal ⇒ Start stopped defeating Stretch).",
    );
}
