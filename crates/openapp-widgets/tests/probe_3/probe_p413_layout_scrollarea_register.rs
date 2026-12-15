//! **P4.13 probe L4 — ScrollArea child-registration + finite content
//! height (intended RED).**
//!
//! # Seam
//!
//! `crates/openapp-widgets/src/scroll.rs`:
//!   - `ScrollArea::children` (~:840) + `ScrollArea::register_children`
//!     (~:855) are BOTH **no-ops** — the v0.1 inline-paint shape owns the
//!     child via the generic `child: C` field and recurses into
//!     `self.child.paint(...)` from `ScrollArea::paint` (the inline
//!     pattern), so the child subtree is NEVER migrated into the
//!     `WidgetArena`. `Runtime::arena_mut().insert_dyn(ScrollArea)`
//!     calls `ScrollArea::register_children` (arena.rs:976) — a no-op —
//!     so neither the inner Column NOR its N Text items get an arena id.
//!   - `ScrollArea::layout` (~:441-459) lays the child out with
//!     `max.height = f32::INFINITY` (unbounded Y so the child reports its
//!     natural height) and stores `child_size` into
//!     `controller.content_size`. Because the child Column resolves its
//!     Taffy parent box to `style.size.height = Length(constraints.max
//!     .height) = Length(INFINITY)` (openapp-layout `compute_flex_inner`
//!     :408-410, then `constraints.constrain(..)` with `max.height =
//!     INFINITY` at :605), `content_size.height` comes back
//!     **`f32::INFINITY`** (DEFECT C).
//!
//! # What this probe asserts (band-aid-immune downstream observables)
//!
//! Build `scroll_area(column().child(text(..)) × N)` under a real
//! `Runtime`, drive `Runtime::layout(viewport)` (the production tight-
//! viewport layout walk), then assert THREE real, measured observables —
//! NONE of them a return value, trace, or source grep:
//!
//!   1. **The inner Column is arena-reachable.** Walking the arena from
//!      the root via the canonical `Widget::children` walk MUST reach a
//!      `"Column"` widget (the ScrollArea's content) — i.e. the child was
//!      migrated into the arena like `Container`/`Column` do.
//!   2. **The Column AND the N Text items have bounds entries** in the
//!      runtime's `WidgetBounds` sidecar (read via the CORRECT accessor
//!      `Runtime::bounds_for_test_support()`, runtime.rs:6350 — NOT the
//!      corrupted `bounds_snapshot_for_test`, DEFECT E). A registered +
//!      laid-out widget gets a bounds rect; an unregistered one gets
//!      nothing.
//!   3. **`controller.content_size.height` is finite and positive** —
//!      a scrollable viewport with real content has a finite content
//!      extent. `INFINITY` (the current value) is neither finite nor a
//!      usable scroll range.
//!
//! The content_size is read through an EXTERNAL `ScrollController` clone
//! installed via `ScrollArea::with_controller`. `ScrollController`
//! is `Clone` and its `content_size: Signal<Size>` is a shared handle
//! into the signal registry (scroll.rs:83-90), so the clone observes the
//! exact value `ScrollArea::layout` wrote.
//!
//! # CURRENT (broken) vs CORRECT
//!
//! - CURRENT: `children`/`register_children` are no-ops → the Column +
//!   items are NOT in the arena (no reachable `"Column"`, no bounds
//!   entries); `content_size.height = INFINITY` → this probe FAILS RED at
//!   observable 1/2/3.
//! - CORRECT: ScrollArea folds its child into the arena like Column/
//!   Container; the inner Column + items are reachable + have bounds;
//!   `content_size.height` is finite + positive → the probe flips GREEN.
//!
//! # Why each assertion is band-aid-immune
//!
//! Observable 1/2 are pulled from the runtime's real arena + bounds
//! sidecar after the production layout walk; observable 3 is the actual
//! stored `Signal<Size>` the widget wrote — there is no proxy. A
//! "fix" that returns the right thing from a getter but does NOT
//! register the child / does NOT bound the content height cannot satisfy
//! these.
//!
//! # SEAM-TEST-TAXONOMY
//!
//! `cell=D3×L4; kind=diagnostic; mechanism=scroll_area-wrapped-column-of-
//! N-text-items-driven-through-Runtime::layout-must-register-its-child-
//! subtree-into-the-arena-(reachable+bounds)-and-report-a-finite-positive
//! -content_size.height (DEFECT C: ScrollArea children/register_children
//! no-op + INFINITY content extent); P4.13 RED-on-landing carrier`

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::Styled;
use openapp_widgets::{column, scroll_area, text, ScrollController}; // CARD A7 — text-family style-PROPERTY builders come from this trait

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Number of Text items stacked inside the scrolled Column. Each is a
/// short single-line body string so the Column's natural (intrinsic)
/// height is the sum of N one-line heights — comfortably finite and
/// positive, far above the tight viewport so the content is genuinely
/// scrollable (content extent > viewport extent).
const N_ITEMS: usize = 8;

/// Font size for the Text leaves. Pinned so the shaped intrinsic height
/// is deterministic per host. (Mirrors the FONT_SIZE convention in the
/// sibling P4.13 flex-rect probe.)
const FONT_SIZE: f32 = 14.0;

/// Mint a per-test `Runtime` with a seeded `WindowId` for isolation
/// under the shared singleton signal scope. Mirrors
/// `probe_p413_text_flex_rect_heights.rs::make_runtime`.
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Pre-order traversal of every `WidgetId` reachable from `root` via the
/// canonical `Widget::children` walk (parent before children). Used to
/// discover whether the ScrollArea's child subtree was migrated into the
/// arena (DEFECT C makes the subtree unreachable).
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

/// Collect `(WidgetId, type_name)` for every widget reachable from
/// `root` via the children walk.
fn reachable_id_types(arena: &WidgetArena, root: WidgetId) -> Vec<(WidgetId, &'static str)> {
    let mut ids: Vec<WidgetId> = Vec::new();
    collect_descendants_preorder(arena, root, &mut ids);
    ids.into_iter()
        .filter_map(|id| arena.get(id).map(|w| (id, w.type_name())))
        .collect()
}

// SEAM-TEST-TAXONOMY: cell=D3 × L4; kind=diagnostic; mechanism=scroll_area-wrapped-column-of-N-text-items-driven-through-Runtime::layout-must-register-its-child-subtree-into-the-arena-(reachable+bounds)-and-report-a-finite-positive-content_size.height (DEFECT C: ScrollArea children/register_children no-op + INFINITY content extent)
#[test]
fn scroll_area_registers_child_subtree_and_reports_finite_content_height() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Build a scrollable Column of N single-line Text items.
            //    External controller clone lets us read content_size
            //    AFTER the area is consumed by the arena (ScrollController
            //    is Clone; content_size is a shared Signal handle).
            let controller = ScrollController::new();
            let observer = controller.clone();

            let mut inner = column().gap(4.0);
            let mut runtime = make_runtime(0x0413_004C);
            for i in 0..N_ITEMS {
                inner = runtime.scope_run(|| {
                    inner.child(
                        text(format!("Scroll body line {i:02} — lorem ipsum")).font_size(FONT_SIZE),
                    )
                });
            }
            let area = runtime.scope_run(|| scroll_area(inner).with_controller(controller));

            // ── Drive the production layout walk under a TIGHT viewport
            //    whose height is far below the N-item content height, so
            //    the area is genuinely scrollable (content extent must be
            //    finite AND exceed the viewport). Width is generous so
            //    each line fits on one line.
            let viewport = Size {
                width: 600.0,
                height: 80.0,
            };

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(area));
            runtime.set_root(root_id);
            runtime.layout(viewport);

            // ── Sanity baseline: the ScrollArea root IS in the arena and
            //    has a bounds entry (it is the root the runtime laid out).
            //    This is a precondition check that is GREEN at HEAD — it
            //    must NOT be where the probe goes red.
            let root_type = runtime
                .arena()
                .get(root_id)
                .map(|w| w.type_name())
                .unwrap_or("<missing>");
            assert_eq!(
                root_type, "ScrollArea",
                "P4.13 L4 setup invariant — the root widget must be the \
                 ScrollArea (got {root_type:?}). If this trips, the probe \
                 wiring (insert_dyn/set_root) regressed, not the seam."
            );
            assert!(
                runtime.bounds_for_test_support().get(root_id).is_some(),
                "P4.13 L4 setup invariant — the ScrollArea root must have a \
                 bounds entry after Runtime::layout (it is the laid-out root). \
                 If this trips the runtime did not lay out the root at all."
            );

            // ── Map the arena subtree reachable from the root via the
            //    children() walk. At HEAD the ScrollArea's children()
            //    no-op makes this list contain ONLY the ScrollArea root.
            let reachable = reachable_id_types(&runtime.arena(), root_id);

            // ── OBSERVABLE 1 — the inner Column is arena-reachable. ───
            //    DEFECT C: children()/register_children no-op → the
            //    Column was never migrated to the arena → NOT reachable
            //    → RED here.
            let column_id: Option<WidgetId> = reachable
                .iter()
                .find(|(_, name)| *name == "Column")
                .map(|(id, _)| *id);
            assert!(
                column_id.is_some(),
                "P4.13 L4 — DEFECT C (ScrollArea no-register) RED witness #1.\n\
                 \n\
                 The inner Column of the ScrollArea is NOT reachable in the \
                 WidgetArena via the canonical Widget::children() walk from the \
                 ScrollArea root after Runtime::layout({viewport:?}).\n\
                 \n\
                   reachable widgets (id, type) : {reachable:?}\n\
                 \n\
                 `ScrollArea::children`/`register_children` (scroll.rs ~:840/855) \
                 are no-ops, so `insert_dyn` (arena.rs:976) never migrates the child \
                 subtree into the arena. The fix must fold ScrollArea into the same \
                 `register_children` arena-driven path as Column/Container so the \
                 child is registered + reachable + painted via the runtime walk."
            );

            // ── OBSERVABLE 2 — the Column AND the N Text items have
            //    bounds entries in the runtime's WidgetBounds sidecar.
            //    Read via the CORRECT accessor bounds_for_test_support
            //    (NOT bounds_snapshot_for_test — DEFECT E). Unregistered
            //    widgets get no bounds rect → RED here.
            let bounds = runtime.bounds_for_test_support();
            if let Some(col_id) = column_id {
                assert!(
                    bounds.get(col_id).is_some(),
                    "P4.13 L4 — DEFECT C RED witness #2a.\n\
                     \n\
                     The inner Column (id {col_raw}) is reachable in the arena but \
                     has NO entry in the runtime WidgetBounds sidecar after \
                     Runtime::layout — it was not laid out / placed. A registered \
                     + laid-out container always gets a bounds rect.",
                    col_raw = col_id.raw().get(),
                );
            }
            let text_ids: Vec<WidgetId> = reachable
                .iter()
                .filter(|(_, name)| *name == "Text")
                .map(|(id, _)| *id)
                .collect();
            assert_eq!(
                text_ids.len(),
                N_ITEMS,
                "P4.13 L4 — DEFECT C RED witness #2b.\n\
                 \n\
                 Expected the ScrollArea's child subtree to expose {N_ITEMS} Text \
                 items in the arena via the children() walk, found {found}.\n\
                 \n\
                   reachable widgets (id, type) : {reachable:?}\n\
                 \n\
                 With the no-op children()/register_children the Text items are \
                 never migrated into the arena, so the walk finds zero of them. A \
                 correct ScrollArea registers its whole child subtree.",
                found = text_ids.len(),
            );
            for (i, tid) in text_ids.iter().enumerate() {
                assert!(
                    bounds.get(*tid).is_some(),
                    "P4.13 L4 — DEFECT C RED witness #2c.\n\
                     \n\
                     Text item [{i}] (id {t_raw}) is reachable in the arena but has \
                     NO entry in the runtime WidgetBounds sidecar after \
                     Runtime::layout — it was never placed/painted.",
                    t_raw = tid.raw().get(),
                );
            }

            // ── OBSERVABLE 3 — content_size.height is finite + positive.
            //    DEFECT C: ScrollArea::layout sizes the child at
            //    max.height = INFINITY, and compute_flex_inner pins the
            //    Column's Taffy box to Length(INFINITY), so content_size
            //    .height comes back INFINITY → RED here.
            let content = observer.content_size_signal().get();
            assert!(
                content.height.is_finite(),
                "P4.13 L4 — DEFECT C (INFINITY content extent) RED witness #3.\n\
                 \n\
                 ScrollController.content_size.height is NOT finite after \
                 Runtime::layout({viewport:?}):\n\
                 \n\
                   content_size            : {content:?}\n\
                   content_size.height     : {h}\n\
                 \n\
                 `ScrollArea::layout` (scroll.rs ~:441-459) lays the child out with \
                 `max.height = f32::INFINITY`; the Column's Taffy parent box resolves \
                 to `style.size.height = Length(INFINITY)` (openapp-layout \
                 compute_flex_inner :408-410 / :605), so the stored content height is \
                 INFINITY — an unusable scroll range. The fix must report the child's \
                 FINITE natural height as the content extent.",
                h = content.height,
            );
            assert!(
                content.height > 0.0,
                "P4.13 L4 — DEFECT C RED witness #3b.\n\
                 \n\
                 ScrollController.content_size.height must be POSITIVE for a \
                 ScrollArea wrapping {N_ITEMS} non-empty Text items \
                 (content_size = {content:?}). A zero/negative content extent means \
                 the child was never measured into the controller."
            );

            // ── Scroll-range sanity: content must EXCEED the viewport so
            //    the area is genuinely scrollable. (Only meaningful once
            //    observable 3 is finite; under the current INFINITY it is
            //    vacuously true, so this is not the red site — it is the
            //    post-fix range pin.)
            assert!(
                content.height > viewport.height,
                "P4.13 L4 — content extent ({h}) must exceed the tight viewport \
                 height ({vh}) so the ScrollArea is genuinely scrollable. If this \
                 trips post-fix, add more items or shrink the viewport.",
                h = content.height,
                vh = viewport.height,
            );
        });
    });
}
