//! # BEHAVIORAL LOCK — sizing-ssot-42 square-vocabulary committed-rect arms
//!
//! The `sizing-ssot-42` card's OWN behavioral arms (authored once the API
//! compiled; the RED→GREEN acceptance gate for the card is the source-presence
//! witness `crates/openapp-widget/tests/spec_2/spec_red_sizable_square_vocabulary.rs`
//! — a behavioral RED could not be authored against absent methods). Each arm
//! drives one of the three new per-axis square builders end-to-end through the
//! ONE `LayoutStyle` channel to the committed child arena `Rect`
//! (`Runtime::bounds_for_test_support` — the same observable the S1/S2/S3
//! sizing-ssot witnesses pin):
//!
//! * `.fill_main()`  ⇒ `flex_grow(1.0).flex_shrink(1.0)` — absorbs the
//!   parent's free MAIN extent (committed width in a `Row`).
//! * `.hug_cross()`  ⇒ `align_self(SelfAlign::Start)` — committed CROSS extent
//!   stays at the child's intrinsic under a Stretch-defaulting parent.
//! * `.fill_cross()` ⇒ `align_self(SelfAlign::Stretch)` — committed CROSS
//!   extent fills the parent content box under a Start-defaulting parent.
//!
//! ## Non-vacuity (the card's greenability note, honored)
//!
//! Each fixture's discriminating parent regime is pinned EXPLICITLY — never a
//! bare-builder default — so the arms stay valid (and stay DISCRIMINATING)
//! before AND after the later S3 default flip (`sizing-ssot-31` flips bare
//! `row()`/`column()` cross defaults Start→Stretch):
//!
//! * the `hug_cross` arm uses `row().align(AlignItems::Stretch)` — the family
//!   cross regime DIFFERS from the asserted outcome (intrinsic), so only the
//!   builder's `align_self(Start)` write (via the Some-gated W1b overlay) can
//!   green it;
//! * the `fill_cross` arm uses `row().align(AlignItems::Start)` — only the
//!   builder's `align_self(Stretch)` write can stretch the child;
//! * the `fill_main` arm's carrier is a hug-natural measure-context leaf with
//!   NO declared main extent (CSZ-1 would zero the grow) — only the builder's
//!   `flex_grow(1.0)` write can absorb the free extent.
//!
//! A BARE sibling leaf rides in every fixture and is asserted to keep the
//! family-default outcome — proving the parent regime is live (the arm cannot
//! be greened by a fixture-wide behavior change) and defeating uniform
//! stretch-everything / crush-everything band-aids.
//!
//! ## The carrier fixture
//!
//! `SizableBox` is a LOCAL measure-context leaf (Auto×Auto on the connected
//! tree — the stretch-responsive shape; a definite `Length` would defeat
//! `Stretch` and CSZ-1 would zero a declared-main grow) that embeds the real
//! `sizing: Sizing` carrier, the 2-line `impl Sizable`, and the 1-line
//! `Widget::layout_style` delegate — exactly the participation contract
//! `sizable.rs` documents. The shared `common::TestBox` deliberately does NOT
//! implement `Sizable`, so the builder writes here go through the genuine
//! trait-default → `sizing_mut()` → `into_layout_style()` → W1b overlay path.
//!
//! ## AP#18 revert-replay (recorded at the -42 landing)
//!
//! Stubbing any one builder body to `{ self }` in
//! `crates/openapp-widget/src/sizable.rs` re-REDs exactly its arm here (the
//! carrier falls back to the family default the bare sibling pins) while the
//! other two arms stay green — verified empirically per-builder at the
//! landing. Only the real single-channel write moves the committed geometry.
//!
//! ## Registry
//!
//! `docs/build/sizing-ssot/INDEX.md` — sizing-ssot phase (card
//! `sizing-ssot-42`; deficiency source `docs/openapp-sizing-ssot-deficiency.md`
//! entry S4).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::AlignItems;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{LayoutStyle, Runtime, Sizable, WidgetArena};
use openapp_widgets::row;

use common::{on_main, test_box};
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

/// Viewport: far wider than every main-axis fixture (no shrink confound) and
/// far taller than every leaf intrinsic (the cross axis has ≈260 px of slack,
/// so "stretched to fill" ≈300 is unmistakably distinct from every intrinsic).
const VP_W: f32 = 600.0;
const VP_H: f32 = 300.0;

/// Carrier-leaf intrinsic size. Height 40 ≪ 300 content box; width 60 ≪ the
/// ≈492-px fill_main outcome.
const CARRIER_W: f32 = 60.0;
const CARRIER_H: f32 = 40.0;

/// Bare-sibling intrinsics. The fill_main sibling is WIDER than the carrier
/// (100 vs 60) so "sibling kept intrinsic" is distinct from any uniform
/// redistribution; the fill_cross sibling is SHORTER (30 vs 40) so the two
/// committed heights diverge on both the stretch and the hug side.
const SIBLING_W: f32 = 100.0;
const SIBLING_H: f32 = 30.0;

/// Horizontal gap between the two Row children (logical px).
const GAP: f32 = 8.0;

/// Tolerance for floating-point `Rect` comparisons (logical px). Every pinned
/// signal diverges from its mutant outcome by ≳50 px (intrinsic deltas) up to
/// ≈260-430 px (hug-vs-fill gaps), so a 1-px window never admits a regression.
const EPS: f32 = 1.0;

// ─── SizableBox — the local Sizable measure-context leaf (see banner) ────────

struct SizableBox {
    width: f32,
    height: f32,
    sizing: LayoutStyle,
}

fn sizable_box(width: f32, height: f32) -> SizableBox {
    SizableBox {
        width,
        height,
        sizing: LayoutStyle::default(),
    }
}

impl openapp_widget::Renderable for SizableBox {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl openapp_widget::Widget for SizableBox {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "SizableBox"
    }

    /// Width-agnostic fixed measure — the measure-context leaf shape the
    /// connected reconciler stamps `Auto × Auto` for (stretch-responsive; no
    /// definite extent to defeat `Stretch` or trip CSZ-1).
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let (w, h) = (self.width, self.height);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed_width = input.width;
            let size = {
                Size {
                    width: w,
                    height: h,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }

    /// The participation contract from `sizable.rs`: reuse the EXISTING
    /// `Widget::layout_style` hook, delegated to the trait's sole read point.
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        Sizable::into_layout_style(self)
    }
}

impl Sizable for SizableBox {
    fn sizing(&self) -> &LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut LayoutStyle {
        &mut self.sizing
    }
}

// ─── Harness helpers (mirroring the sibling sizing-ssot witnesses) ───────────

fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(seed).expect("non-zero window seed"),
    ))
}

fn collect_descendants_preorder(arena: &WidgetArena, root: WidgetId, out: &mut Vec<WidgetId>) {
    out.push(root);
    let mut child_ids: Vec<WidgetId> = Vec::new();
    if let Some(widget) = arena.get(root) {
        widget.children(&mut child_ids);
    }
    for child_id in child_ids {
        collect_descendants_preorder(arena, child_id, out);
    }
}

/// The SOLE node of `type_name` reachable from `root` — the fixtures mount
/// exactly one carrier (`SizableBox`) and one bare sibling (`TestBox`) each,
/// so uniqueness is a precondition, not the observable.
fn sole_node_of_type(arena: &WidgetArena, root: WidgetId, type_name: &str) -> WidgetId {
    let mut all_ids: Vec<WidgetId> = Vec::new();
    collect_descendants_preorder(arena, root, &mut all_ids);
    let matches: Vec<WidgetId> = all_ids
        .into_iter()
        .filter(|id| {
            arena
                .get(*id)
                .map(|w| w.type_name() == type_name)
                .unwrap_or(false)
        })
        .collect();
    assert_eq!(
        matches.len(),
        1,
        "sizing-ssot-42 rects — expected exactly one `{type_name}` node in the \
         fixture; found {found}.",
        found = matches.len(),
    );
    matches[0]
}

/// Read a widget's committed absolute rect from the production `WidgetBounds`
/// sidecar. A missing entry is a PRECONDITION failure (the connected solve
/// never reached the node), NOT the square observable these arms pin.
fn bounds_of(rt: &Runtime, id: WidgetId, label: &str) -> Rect {
    rt.bounds_for_test_support().get(id).unwrap_or_else(|| {
        panic!(
            "sizing-ssot-42 rects — node `{label}` (id {raw}) has NO entry in \
             the WidgetBounds sidecar after Runtime::layout(...). The connected \
             flex solve did not reach this widget (precondition failure).",
            raw = id.raw().get(),
        )
    })
}

/// Mount `tree` as the window root, lay out at the standard viewport, and
/// return `(runtime, root_id)`.
fn mount_and_layout<W: openapp_widget::Widget + 'static>(
    runtime: &mut Runtime,
    tree: W,
) -> WidgetId {
    let (root_id, _handle) = runtime.insert_dyn_scoped(Box::new(tree));
    runtime.set_root(root_id);
    runtime.layout(Size {
        width: VP_W,
        height: VP_H,
    });
    root_id
}

// ─── Arm 1 — `.fill_main()` absorbs the free MAIN extent; bare sibling hugs ──
//
// Bare `row()` (main axis = width; main-axis grow defaults are NOT touched by
// any sizing-ssot flip card) over the `.fill_main()` carrier and a WIDER bare
// sibling. Only the builder's `flex_grow(1.0)` write (through the W1b overlay)
// can move the carrier off its 60-px hug intrinsic.
#[test]
fn fill_main_absorbs_free_main_extent_while_bare_sibling_hugs() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = make_runtime(0x0042_0001);
            let tree = runtime.scope_run(|| {
                row()
                    .gap(GAP)
                    .child(sizable_box(CARRIER_W, CARRIER_H).fill_main())
                    .child(test_box(SIBLING_W, CARRIER_H))
            });
            let root_id = mount_and_layout(&mut runtime, tree);

            let carrier_id = sole_node_of_type(&runtime.arena(), root_id, "SizableBox");
            let sibling_id = sole_node_of_type(&runtime.arena(), root_id, "TestBox");

            let row_rect = bounds_of(&runtime, root_id, "row(root)");
            let carrier = bounds_of(&runtime, carrier_id, "fill_main carrier");
            let sibling = bounds_of(&runtime, sibling_id, "bare sibling");

            // Precondition: the row has real free main extent to absorb.
            assert!(
                row_rect.size.width > CARRIER_W + SIBLING_W + GAP + EPS,
                "sizing-ssot-42 fill_main precondition — the row content box \
                 ({row_w} px) must exceed the packed intrinsics; widen the \
                 viewport if this trips.",
                row_w = row_rect.size.width,
            );

            // NON-VACUITY: the bare sibling keeps its hug intrinsic — the
            // main-axis hug default is live, so only the carrier's declared
            // grow can explain the fill.
            assert!(
                (sibling.size.width - SIBLING_W).abs() <= EPS,
                "sizing-ssot-42 fill_main — the BARE sibling must keep its hug \
                 intrinsic width {SIBLING_W} px (got {got} px). A moved sibling \
                 means the fixture regime changed, not the builder.",
                got = sibling.size.width,
            );

            // THE OBSERVABLE: the carrier's committed width absorbs the whole
            // free main extent (row content box minus sibling minus gap).
            let expected_fill_w = row_rect.size.width - sibling.size.width - GAP;
            assert!(
                (carrier.size.width - expected_fill_w).abs() <= EPS,
                "sizing-ssot-42 — `.fill_main()` must absorb the parent's free \
                 MAIN extent: expected the carrier's committed width ≈ \
                 {expected_fill_w} px (row {row_rect:?} minus sibling minus \
                 gap), got {got} px (its hug intrinsic is {CARRIER_W} px). The \
                 carrier sitting at intrinsic means the `flex_grow(1.0)` \
                 delegation did not reach the taffy style.",
                got = carrier.size.width,
            );
        });
    });
}

// ─── Arm 2 — `.hug_cross()` keeps intrinsic under an EXPLICIT Stretch parent ─
//
// `row().align(AlignItems::Stretch)` (EXPLICIT — the regime differs from the
// asserted outcome regardless of the bare-builder default era) over the
// `.hug_cross()` carrier and a bare sibling. The sibling stretches to the
// ≈300-px content box (proving Stretch is live); only the builder's
// `align_self(SelfAlign::Start)` write (the Some-gated W1b overlay) can keep
// the carrier at its 40-px cross intrinsic.
#[test]
fn hug_cross_keeps_intrinsic_cross_extent_under_explicit_stretch_parent() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = make_runtime(0x0042_0002);
            let tree = runtime.scope_run(|| {
                row()
                    .align(AlignItems::Stretch)
                    .gap(GAP)
                    .child(sizable_box(CARRIER_W, CARRIER_H).hug_cross())
                    .child(test_box(SIBLING_W, CARRIER_H))
            });
            let root_id = mount_and_layout(&mut runtime, tree);

            let carrier_id = sole_node_of_type(&runtime.arena(), root_id, "SizableBox");
            let sibling_id = sole_node_of_type(&runtime.arena(), root_id, "TestBox");

            let row_rect = bounds_of(&runtime, root_id, "row(align Stretch)");
            let carrier = bounds_of(&runtime, carrier_id, "hug_cross carrier");
            let sibling = bounds_of(&runtime, sibling_id, "bare sibling");
            let content_box_h = row_rect.size.height;

            // Precondition: the cross axis has real slack above the intrinsic.
            assert!(
                content_box_h > CARRIER_H + EPS,
                "sizing-ssot-42 hug_cross precondition — the row content-box \
                 height ({content_box_h} px) must exceed the carrier intrinsic \
                 ({CARRIER_H} px); heighten the viewport if this trips.",
            );

            // NON-VACUITY: the bare sibling STRETCHES to the content box — the
            // explicit Stretch regime is live, so hugging cannot come from the
            // fixture itself.
            assert!(
                (sibling.size.height - content_box_h).abs() <= EPS,
                "sizing-ssot-42 hug_cross — the BARE sibling must stretch to \
                 the row content-box height {content_box_h} px under the \
                 EXPLICIT `.align(Stretch)` parent (got {got} px). A hugging \
                 sibling means the fixture regime changed, not the builder.",
                got = sibling.size.height,
            );

            // THE OBSERVABLE: the carrier's committed height stays at its
            // cross intrinsic — the declared `align_self(Start)` defeated the
            // parent's Stretch.
            assert!(
                (carrier.size.height - CARRIER_H).abs() <= EPS,
                "sizing-ssot-42 — `.hug_cross()` must keep the carrier at its \
                 cross intrinsic {CARRIER_H} px under the EXPLICIT Stretch \
                 parent, got {got} px (content box {content_box_h} px). The \
                 carrier stretching means the `align_self(SelfAlign::Start)` \
                 delegation did not reach the taffy style.",
                got = carrier.size.height,
            );
        });
    });
}

// ─── Arm 3 — `.fill_cross()` fills the cross box under an EXPLICIT Start
//     parent ─
//
// `row().align(AlignItems::Start)` (EXPLICIT — the sanctioned opt-out that
// stays valid after the S3 flip, so this arm never silently inverts) over the
// `.fill_cross()` carrier and a SHORTER bare sibling. The sibling keeps its
// 30-px intrinsic (proving Start is live); only the builder's
// `align_self(SelfAlign::Stretch)` write can stretch the carrier to the
// ≈300-px content box.
#[test]
fn fill_cross_fills_cross_content_box_under_explicit_start_parent() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = make_runtime(0x0042_0003);
            let tree = runtime.scope_run(|| {
                row()
                    .align(AlignItems::Start)
                    .gap(GAP)
                    .child(sizable_box(CARRIER_W, CARRIER_H).fill_cross())
                    .child(test_box(SIBLING_W, SIBLING_H))
            });
            let root_id = mount_and_layout(&mut runtime, tree);

            let carrier_id = sole_node_of_type(&runtime.arena(), root_id, "SizableBox");
            let sibling_id = sole_node_of_type(&runtime.arena(), root_id, "TestBox");

            let row_rect = bounds_of(&runtime, root_id, "row(align Start)");
            let carrier = bounds_of(&runtime, carrier_id, "fill_cross carrier");
            let sibling = bounds_of(&runtime, sibling_id, "bare sibling");
            let content_box_h = row_rect.size.height;

            // Precondition: the filled outcome is distinct from BOTH intrinsics.
            assert!(
                content_box_h > CARRIER_H + EPS,
                "sizing-ssot-42 fill_cross precondition — the row content-box \
                 height ({content_box_h} px) must exceed the carrier intrinsic \
                 ({CARRIER_H} px); heighten the viewport if this trips.",
            );

            // NON-VACUITY: the bare sibling keeps its intrinsic — the explicit
            // Start regime is live, so the carrier's stretch cannot come from
            // the fixture.
            assert!(
                (sibling.size.height - SIBLING_H).abs() <= EPS,
                "sizing-ssot-42 fill_cross — the BARE sibling must keep its \
                 cross intrinsic {SIBLING_H} px under the EXPLICIT \
                 `.align(Start)` parent (got {got} px). A stretched sibling \
                 means the fixture regime changed, not the builder.",
                got = sibling.size.height,
            );

            // THE OBSERVABLE: the carrier's committed height fills the row's
            // cross content box — the declared `align_self(Stretch)` defeated
            // the parent's Start.
            assert!(
                (carrier.size.height - content_box_h).abs() <= EPS,
                "sizing-ssot-42 — `.fill_cross()` must stretch the carrier to \
                 the row content-box height {content_box_h} px under the \
                 EXPLICIT Start parent, got {got} px (its cross intrinsic is \
                 {CARRIER_H} px). The carrier hugging means the \
                 `align_self(SelfAlign::Stretch)` delegation did not reach the \
                 taffy style.",
                got = carrier.size.height,
            );
        });
    });
}
