//! # STANDING REGRESSION PIN — GREENED BY sizing-ssot-31 (2026-08-06)
//!
//! It pins the `row()` bare-default Stretch contract (flexbox parity,
//! through the one shared policy const
//! `openapp_widget::DEFAULT_FLEX_CROSS_ALIGN`).
//!
//! ## Gap (file:line)
//!
//! * `crates/openapp-widgets/src/row.rs:79` — `Row::new` seeds
//!   `align: AlignItems::Start` (the sibling `column.rs:115` seeds the
//!   same for `Column`; `container.rs:492` seeds `Alignment::TopLeft`,
//!   which `fill_align_to_taffy` buckets to `Start`).
//! * That field is the declared cross-axis SSOT read by the production
//!   retained path: `row.rs:346` `taffy_style_contribution` →
//!   `TaffyStyleContribution::FlexContainer { align:
//!   align_to_style(self.align) }` → the `C::FlexContainer` reconciler arm
//!   (`crates/openapp-widget/src/shadow.rs` ~:3658 / ~:4007) → `to_taffy_align`
//!   (Stretch maps 1:1 at `shadow.rs:6920`) → the connected taffy solve →
//!   the committed arena child `Rect`s (`Runtime::bounds_for_test_support`).
//!
//! ## Why this was RED pre-31 (the genuine downstream observable)
//!
//! A **bare** `row()` (no explicit `.align(..)`) of two stretch-responsive
//! leaves of DIFFERING intrinsic height defaults to `AlignItems::Start`, so
//! each leaf's committed cross-axis (height) `Rect` extent stays at its OWN
//! intrinsic (80 px and 30 px) instead of filling the row's content-box
//! height. This witness asserts the flexbox-parity contract: under the flip
//! each child's committed `Rect` HEIGHT equals the row's content-box height
//! (both leaves fill to the same extent, well above either intrinsic).
//! Today the heights are the two DISTINCT intrinsics → RED at the
//! height-equals-content-box assertion.
//!
//! The leaves are `test_box(..)` — a `measure_context` leaf, so the
//! connected reconciler stamps `size: Auto × Auto` + `min_size: Auto × Auto`
//! (`shadow.rs` ~:2280) with NO definite cross extent. A definite cross
//! `Length` would DEFEAT `align_items: Stretch` (taffy honors a definite
//! size over stretch — `shadow.rs` ~:2059-2075); the `Auto` cross size is
//! the stretch-RESPONSIVE shape, so the leaf grows to the container cross
//! extent the moment the container default becomes `Stretch`. This is the
//! band-aid-immune, mechanism-honest observable: real committed Rect
//! geometry pulled from the runtime bounds sidecar — never a return value,
//! trace, or `NextWake` proxy.
//!
//! ## Production mechanism it greened on (sizing-ssot-31)
//!
//! The ONE shared policy const `openapp_widget::DEFAULT_FLEX_CROSS_ALIGN`
//! flipped `Start → Stretch`; `Row::new`/`Column::new` seed their `align`
//! field from it (sizing-ssot-41 seam), and `Container` rides the
//! FillContainer `Option<Alignment>` regime (sizing-ssot-21 per INDEX R2).
//! The field is the declared SSOT read by BOTH production paths — one flip
//! site covers the retained (`FlexContainer` → `to_taffy_align` →
//! connected solve) and the ephemeral (`lay_out_flex` →
//! `constrain_child_for_flex` Stretch branch) reconcilers. The sanctioned
//! opt-outs (a declared cross extent, explicit `.align(AlignItems::Start)`,
//! child `.align_self(Start)` via the Some-gated W1b overlay) are already
//! wired and are NOT exercised here.
//!
//! ## AP#18 revert-replay (verified at the -31 landing)
//!
//! Reverting the policy const back to `Start`
//! MUST re-RED this witness (child heights collapse back to the two
//! distinct intrinsics). If a revert leaves it green, the assertion is
//! being satisfied by something other than the cross-axis default — treat
//! that as a false-green and re-derive the observable.
//!
//! ## DO-NOT
//!
//! DO NOT delete, `#[ignore]`, comment out, or weaken/invert this test to
//! make CI green. It is the standing regression gate on the `row()`
//! bare-default Stretch contract (greened by the -31 const flip). See
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` §"RED tests are the point".
//!
//! ## Registry
//!
//! `docs/build/sizing-ssot/INDEX.md` — sizing-ssot phase RED-test registry
//! (entry S3; deficiency source `docs/openapp-sizing-ssot-deficiency.md`).
//!
//! ## Analog / non-duplication
//!
//! `probe_p413_cov_layout_row_cross_axis_align_start_height` pins the OLD
//! contract with an EXPLICIT `.align(AlignItems::Start)` (heights preserved
//! at intrinsic) — that pin stays valid as the opt-out under S3. THIS
//! witness pins the NEW default-contract on a BARE `row()`: no `.align`
//! call, cross-axis fill by default.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::row;

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

/// Tall leaf intrinsic height (logical px). Distinct from [`SHORT_H`] so a
/// no-flip (default `Start`) state leaves the two committed heights DISTINCT
/// — the RED signal.
const TALL_H: f32 = 80.0;
/// Short leaf intrinsic height (logical px).
const SHORT_H: f32 = 30.0;
/// Shared leaf width — the Row MAIN axis. Two of these plus the gap fit
/// comfortably in the wide viewport, so there is NO main-axis shrink to
/// confound the cross-axis (height) assertions.
const LEAF_W: f32 = 50.0;
/// Horizontal gap between the two Row children (logical px).
const GAP: f32 = 8.0;

/// Viewport far taller than either intrinsic (300 ≫ 80) so the cross axis
/// has slack: under `Stretch` each child fills to the row content box
/// (≈300), a value DISTINCT from BOTH intrinsics — no assertion is
/// vacuously satisfiable by a preserved intrinsic. Width far exceeds
/// `2·LEAF_W + GAP` so the main axis never shrinks.
const VP_W: f32 = 600.0;
const VP_H: f32 = 300.0;

/// Tolerance for floating-point Rect comparisons (logical px). Taffy rounds
/// to whole pixels; sub-pixel drift is not user-observable. Far smaller than
/// both the RED gap (intrinsic 80/30 vs content-box ≈300) and the
/// intrinsic delta (`TALL_H - SHORT_H == 50`).
const EPS: f32 = 1.0;

/// Mint a per-test `Runtime` with a no-op repaint callback (seeded for
/// isolation under the shared singleton scope). Mirrors
/// `probe_p413_cov_layout_row_cross_axis_align_start_height::make_runtime`.
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Pre-order traversal of every `WidgetId` reachable from `root` via the
/// canonical `Widget::children` walk (parent before children, declaration
/// order).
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

/// Find every `TestBox` leaf id in declaration order (the Row's two
/// children). `TestBox::type_name()` returns `"TestBox"`.
fn find_testbox_ids_in_order(arena: &WidgetArena, root: WidgetId) -> Vec<WidgetId> {
    let mut all_ids: Vec<WidgetId> = Vec::new();
    collect_descendants_preorder(arena, root, &mut all_ids);
    all_ids
        .into_iter()
        .filter(|id| {
            arena
                .get(*id)
                .map(|w| w.type_name() == "TestBox")
                .unwrap_or(false)
        })
        .collect()
}

/// Read a widget's committed bounds `Rect` from the CORRECT accessor
/// (`bounds_for_test_support`). A missing entry is a precondition failure
/// (the flex rects-out path did not reach the widget), not the cross-axis
/// observable this witness pins.
fn bounds_of(runtime: &Runtime, id: WidgetId, label: &str, viewport: Size) -> Rect {
    runtime
        .bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| {
            panic!(
                "sizing-ssot S3 — `{label}` (id {id_raw}) has NO entry in the \
                 WidgetBounds sidecar after Runtime::layout({viewport:?}). The \
                 Row flex rects-out path did not reach this widget — see \
                 shadow.rs FlexContainer arm + row.rs.",
                id_raw = id.raw().get(),
            )
        })
}

#[test]
fn bare_row_default_stretches_each_child_to_content_box_height() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── A BARE row() — NO `.align(..)` — of two stretch-responsive
            //    leaves of DISTINCT intrinsic height. The Row main axis is
            //    WIDTH; cross axis is HEIGHT. Under the flexbox-parity
            //    default (Stretch) every child fills the row's content-box
            //    height; today the default is Start so each keeps its own
            //    intrinsic (the RED).
            let mut runtime = make_runtime(0x0053_C0A5);
            let tree = runtime.scope_run(|| {
                row()
                    .gap(GAP)
                    .child(test_box(LEAF_W, TALL_H))
                    .child(test_box(LEAF_W, SHORT_H))
            });

            let viewport = Size {
                width: VP_W,
                height: VP_H,
            };

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(tree));
            runtime.set_root(root_id);
            runtime.layout(viewport);

            let leaf_ids = find_testbox_ids_in_order(&runtime.arena(), root_id);
            assert_eq!(
                leaf_ids.len(),
                2,
                "sizing-ssot S3 — the bare Row must enumerate exactly 2 TestBox \
                 leaves under Runtime::layout({viewport:?}); found {found}.",
                found = leaf_ids.len(),
            );

            // The Row is the window root → its committed box is pinned to the
            // viewport; padding is 0, so its content-box height IS its Rect
            // height. Read it from the same committed sidecar (never hardcode
            // the expected extent — the assertion tracks the REAL container
            // content box).
            let row_rect = bounds_of(&runtime, root_id, "row(root)", viewport);
            let content_box_h = row_rect.size.height;

            let tall = bounds_of(&runtime, leaf_ids[0], "tall(intrinsic 80)", viewport);
            let short = bounds_of(&runtime, leaf_ids[1], "short(intrinsic 30)", viewport);

            // ── OBSERVABLE 1 — each child's committed Rect HEIGHT equals the
            //    row's content-box height (cross-axis Stretch default). This
            //    is the RED assertion: today, under the Start default, the
            //    tall leaf commits ≈80 and the short leaf ≈30 — neither
            //    equals the ≈300 content box.
            for (label, rect, intrinsic) in [
                ("tall(intrinsic 80)", tall, TALL_H),
                ("short(intrinsic 30)", short, SHORT_H),
            ] {
                assert!(
                    (rect.size.height - content_box_h).abs() <= EPS,
                    "sizing-ssot S3 — cross-axis Stretch DEFAULT not applied.\n\
                     \n\
                     Leaf {label:?} committed height {got} px, expected the row's \
                     content-box height {content_box_h} px (its own intrinsic is \
                     {intrinsic} px).\n\
                       leaf rect : {rect:?}\n\
                       row  rect : {row_rect:?}\n\
                       viewport  : {viewport:?}\n\
                     \n\
                     A bare row() must default to AlignItems::Stretch (flexbox \
                     parity) so each stretch-responsive child fills the row's \
                     cross-axis content box. The leaf sitting at its own \
                     intrinsic height means the shared policy const \
                     (DEFAULT_FLEX_CROSS_ALIGN) reverted to Start — the \
                     sizing-ssot-31 contract regressed.",
                    got = rect.size.height,
                );
            }

            // ── OBSERVABLE 2 — the two children's committed heights are now
            //    EQUAL (both filled the same content box). This is the
            //    band-aid-immunity arm: it FALSIFIES the current Start state
            //    (heights differ by the 50 px intrinsic delta) and cannot be
            //    satisfied by preserving intrinsics.
            assert!(
                (tall.size.height - short.size.height).abs() <= EPS,
                "sizing-ssot S3 — the two leaves' committed heights are still \
                 DISTINCT ({tall_h} vs {short_h} px), i.e. each kept its own \
                 intrinsic. Under the Stretch default both must fill the same \
                 content box (≈{content_box_h} px) and thus be equal — the \
                 sizing-ssot-31 contract regressed.",
                tall_h = tall.size.height,
                short_h = short.size.height,
            );

            // ── OBSERVABLE 3 — the filled height EXCEEDS the larger intrinsic
            //    (content box ≈300 > 80). This forecloses the degenerate
            //    "both crushed to a single small uniform height" false-green:
            //    Stretch grows ABOVE the floor, it does not collapse.
            assert!(
                content_box_h > TALL_H + EPS,
                "sizing-ssot S3 — precondition: the content-box height \
                 ({content_box_h} px) must exceed the larger intrinsic \
                 ({TALL_H} px) so a filled height is DISTINCT from both \
                 intrinsics. Widen the viewport height if this trips.",
            );
        });
    });
}
