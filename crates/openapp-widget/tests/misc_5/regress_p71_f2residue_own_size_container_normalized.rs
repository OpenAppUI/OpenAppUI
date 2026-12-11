//! ════════════════════════════════════════════════════════════════════════
//! Phase 7.1 fix-tail **F2-RESIDUE** — the dual-walk digest is SOLVE-STATE-AWARE
//! for the CONTAINER's OWN `own_size`-stamped `size` field. MUST-STAY-GREEN
//! regression witness.
//! ════════════════════════════════════════════════════════════════════════
//!
//! ╔═══════════════════════════════════════════════════════════════════════╗
//! ║ MUST-STAY-GREEN (is_red = FALSE). This witness GATES the F2-RESIDUE fix ║
//! ║ (`normalize_own_size_stamped_style` + the CONTAINER-arm dispatch in     ║
//! ║ `dual_walk_digest`, `shadow.rs`) that closes council block F2-RESIDUE:  ║
//! ║ the landed F2 normalization masked only the KIDS of registered          ║
//! ║ structural containers, but the pass ALSO post-solve-stamps the          ║
//! ║ CONTAINER'S OWN `style.size` via the `placement.own_size` arm (the real ║
//! ║ `DisclosureGroup` / `Toolbar` `own_size: Some` contract). A clean,      ║
//! ║ unvisited own-size-pinned container false-diverged the dual walk one    ║
//! ║ level up, re-panicking the in-`reconcile` `debug_assert!` under         ║
//! ║ `OPENAPP_SHADOW_DUAL_WALK=1`. DO NOT delete / `#[ignore]` / weaken.      ║
//! ║ Registry: docs/build/phase7.1.                                          ║
//! ╚═══════════════════════════════════════════════════════════════════════╝
//!
//! # THE BUG THIS PINS (the residual false divergence one level up)
//!
//! The landed F2 fix (`regress_p71_f2_dual_walk_placement_normalized`) normalized
//! the placement-owned style fields of the CHILDREN of a registered
//! `structural_placement_containers` entry (`placement_owned` = flat_map over the
//! kids). But the POST-solve `structural_placement` pass ALSO stamps the
//! CONTAINER node's OWN `style.size` — the `if let Some(own) = placement.own_size`
//! arm rewrites the container to `Length × Length` — whenever a driver returns
//! `own_size: Some`. The real `DisclosureGroup` (`disclosure_group.rs`) and
//! `Toolbar` (`toolbar.rs`) BOTH return `own_size: Some` (they pin their own
//! footprint).
//!
//! That container `size` stamp is EXACTLY the same TWO-LIFECYCLE snapshot as the
//! children's, one level up:
//!
//!   * the LIVE (incremental) tree: a CLEAN own-size-pinned container that a
//!     typing-style dirty-scoped walk LEAVES UNVISITED keeps the PREVIOUS pass's
//!     POST-solve `Length × Length` stamp;
//!   * the SCRATCH full tree: `scratch_full_reconcile` is a FRESH reconcile and
//!     the structural pass runs only in `solve` (which the pre-solve cross-check
//!     never calls), so the container holds its PRE-solve FLOW size (`Auto × Auto`).
//!
//! Comparing those two lifecycle snapshots is the SAME false divergence in the
//! SAME fail-safe direction — geometry is UNAFFECTED (the pass re-stamps
//! `own_size` on the next solve regardless) — but it re-PANICS the in-`reconcile`
//! `debug_assert!` under `OPENAPP_SHADOW_DUAL_WALK=1` on ANY tree containing an
//! own-size-pinned structural container (a `DisclosureGroup` / `Toolbar`) after a
//! typing edit: `per-node taffy Style differs at WidgetId 2: incremental size
//! Length(120.0) × Length(80.0) vs full Auto × Auto at the container node` — the
//! exact defect the council named. The landed F2 witness cannot catch it (its
//! containers all use `own_size: None`).
//!
//! The F2-RESIDUE fix: normalize the CONTAINER-side stamp too. For a registered
//! `structural_placement_containers` CONTAINER node, EXCLUDE the ONE field the
//! `own_size` arm writes — `size` — from the per-node `Style` digest on BOTH
//! sides (`normalize_own_size_stamped_style`). Every OTHER field of the container
//! (position, inset, margin, padding, flex, gap), every field of every non-
//! container node, and all children edges + pre-scan membership, still compare
//! byte-for-byte.
//!
//! # WHAT THIS WITNESS DOES (three legs, all real observables)
//!
//!   * **Leg 1 — the production panic path (the own_size arm), GREEN under the
//!     fix.** With `OPENAPP_SHADOW_DUAL_WALK=1` set for the whole process, drive a
//!     tree whose registered structural container returns `own_size: Some` (a
//!     fixture mirroring the `DisclosureGroup` / `Toolbar` `own_size` contract),
//!     sitting under a plain FLEX parent (so the container node is NOT itself a
//!     placement-owned child — the child-arm normalization does NOT mask it),
//!     through a typing-style dirty edit in a SIBLING branch. Every `layout`
//!     re-runs the incremental reconcile with the env-gated in-`reconcile`
//!     cross-check ARMED: with the F2-RESIDUE fix it does NOT panic (digest
//!     agreement). AP#18: reverting `normalize_own_size_stamped_style` (or the
//!     container-arm dispatch) re-panics THIS leg at `shadow.rs`'s `debug_assert!`
//!     with the `size: Length(120.0) × Length(80.0)` vs `Auto × Auto` diff.
//!
//!   * **Leg 2 — explicit accessor agreement.** After the same typing edit,
//!     `Runtime::shadow_dual_walk_divergence_for_test` returns `None`.
//!
//!   * **Leg 3 — the anti-over-mask NEGATIVE CONTROL.** Corrupt a NON-`size`
//!     field (`margin`) of the CLEAN own-size-pinned CONTAINER, then run the
//!     accessor: it MUST return `Some`. This proves the container-side
//!     normalization drops ONLY `size` — a genuine divergence on ANY other field
//!     of the container still surfaces. A normalization that (wrongly) dropped the
//!     whole style for containers, or reset extra fields, would MISS this and
//!     return `None` → this leg RED.
//!
//! # AP#18 REVERT-REPLAY
//!
//! Revert the body of `normalize_own_size_stamped_style` (make it a no-op) OR the
//! `else if placement_container.contains(wid)` dispatch arm: Leg 1 re-panics under
//! the env var (the in-`reconcile` cross-check) AND Leg 2 returns `Some` (accessor
//! divergence at the container node's `size`) — the false-divergence bug is back.
//! Restore → all three legs GREEN. Leg 3 is invariant to the fix direction (its
//! corruption is on a non-normalized field), so it stays `Some` either way — it
//! guards against an OVER-broad normalization, not the fix itself.
//!
//! # Seam discipline (AP#15)
//!
//! The observable is the digest verdict over the REAL production `taffy::Style`
//! surface the next solve consumes (the in-`reconcile` `debug_assert!` and the
//! accessor's own `dual_walk_divergence`), NOT a trace span / return sentinel.
//! The dirtying goes through the production `Signal::set` +
//! `Runtime::flush_signals` + `Runtime::layout` path. The `!Send` `Runtime` +
//! thread-affine signals runtime run on the crate's singleton main-thread worker
//! (the `on_main` idiom the sibling `regress_p71_f2_*` / `behav_p71_*` witnesses
//! use).

#![deny(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{
    AlignItems, FlexDirection, PaintCtx, Renderable, Runtime, StructuralChildPlacement,
    StructuralPlacement, TaffyStyleContribution, Widget, WidgetArena, WidgetId,
};

// ── Singleton main-thread worker (thread-affinity routing, ARCH §4.3). ───────

use openapp_test_worker::on_main;

// ── Content oracle ───────────────────────────────────────────────────────────
const CHAR_W: f32 = 12.0;
const CONTENT_H: f32 = 20.0;
const LEAF_W: f32 = 40.0;
/// The own-size-pin the container stamps on ITS OWN node (mirrors the
/// `DisclosureGroup` `HEADER_HEIGHT + rendered_h` / `Toolbar` solve-derived pin).
/// These are the exact numbers the council's diff named (`Length(120.0) ×
/// Length(80.0)` at the container node).
const OWN_W: f32 = 120.0;
const OWN_H: f32 = 80.0;

fn content_size_for(len: i32) -> Size {
    Size {
        width: CHAR_W * (len.max(1) as f32),
        height: CONTENT_H,
    }
}

// ── Fixtures ─────────────────────────────────────────────────────────────────

/// Content leaf whose measured content WIDTH tracks a `Signal<i32>` (a real
/// typing-style content-sized leaf). It is a placed child of `ProbeHost`.
struct ContentProbe {
    len: Signal<i32>,
}
impl Renderable for ContentProbe {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ContentProbe {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ContentProbe"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let len = self.len.clone();
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _p = input.width;
            let size = { content_size_for(len.get()) };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

/// A fixed leaf — the sole child of the own-size container. Never edited.
struct FixedLeaf;
impl Renderable for FixedLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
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
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _p = input.width;
            let size = {
                Size {
                    width: LEAF_W,
                    height: CONTENT_H,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

/// **The OWN-SIZE-PINNED structural container** — a `StructuralContainer` whose
/// `structural_placement` returns `own_size: Some` (mirroring the real
/// `DisclosureGroup` / `Toolbar` `own_size: Some` contract: it pins its OWN
/// footprint). This is the CLEAN container the witness holds unvisited. It sits
/// under a plain FLEX parent (below), so its node is NOT a placement-owned CHILD
/// of any registered container — the child-arm F2 normalization does NOT mask it,
/// exposing the residual container-side false divergence.
struct OwnSizeContainer {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl OwnSizeContainer {
    fn new(children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            inline: children,
            ids: Vec::new(),
        }
    }
}
impl Renderable for OwnSizeContainer {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for OwnSizeContainer {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "OwnSizeContainer"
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
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        _own_solved_size: Size,
        solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        let children = solved_children
            .iter()
            .map(|openapp_widget::SolvedChild { id, size: s, .. }| {
                StructuralChildPlacement::new(
                    *id,
                    openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                        0.0, 0.0, s.width, s.height,
                    ),
                )
            })
            .collect();
        // own_size: Some — pin our OWN footprint. This is the residual stamp
        // F2-RESIDUE normalizes: the pass rewrites this container's `style.size`
        // to `Length(120.0) × Length(80.0)` post-solve.
        Some(StructuralPlacement::new(children).with_own_size(Size {
            width: OWN_W,
            height: OWN_H,
        }))
    }
}

/// A reflow-absorbing structural host for the probe (`own_size: None`), like the
/// landed F2 witness's `BoundaryPane`: its EMPTY `StructuralContainer`
/// contribution + post-solve child placement absorb the probe's content-size
/// change so the typing edit does NOT reflow the flex root and re-visit the
/// clean own-size container sibling.
struct ProbeHost {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl ProbeHost {
    fn new(children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            inline: children,
            ids: Vec::new(),
        }
    }
}
impl Renderable for ProbeHost {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ProbeHost {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ProbeHost"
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
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        _own_solved_size: Size,
        solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        let children = solved_children
            .iter()
            .map(|openapp_widget::SolvedChild { id, size: s, .. }| {
                StructuralChildPlacement::new(
                    *id,
                    openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                        0.0, 0.0, s.width, s.height,
                    ),
                )
            })
            .collect();
        Some(StructuralPlacement::new(children))
    }
}

/// The window root — a plain FLEX (`Column`) container. Its two children
/// (`OwnSizeContainer`, `ProbeHost`) are ordinary flow children, so NEITHER is a
/// placement-owned child of a registered structural container. The own-size
/// container is thus a registered CONTAINER but NOT a placed CHILD — the residual
/// container-side false divergence the child-arm F2 normalization does not mask.
struct FlexRoot {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl FlexRoot {
    fn new(children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            inline: children,
            ids: Vec::new(),
        }
    }
}
impl Renderable for FlexRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FlexRoot {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FlexRoot"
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
        Some(TaffyStyleContribution::flex(FlexDirection::Column).with_align(AlignItems::Start))
    }
}

// The full resolved topology; `own` (the clean own-size container) is the
// load-bearing node; the rest document the fixture shape.
#[allow(dead_code)]
struct Ids {
    root: WidgetId,
    own: WidgetId,
    own_leaf: WidgetId,
    host: WidgetId,
    probe: WidgetId,
}

/// Build `FlexRoot[ OwnSizeContainer[FixedLeaf], ProbeHost[ContentProbe(len)] ]`.
fn build(runtime: &mut Runtime, len: Signal<i32>) -> Ids {
    let own = OwnSizeContainer::new(vec![Box::new(FixedLeaf)]);
    let host = ProbeHost::new(vec![Box::new(ContentProbe { len })]);
    let root = FlexRoot::new(vec![Box::new(own), Box::new(host)]);

    let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(root));
    runtime.set_root(root_id);

    let mut root_kids = Vec::new();
    runtime
        .arena()
        .get(root_id)
        .expect("root FlexRoot in arena")
        .children(&mut root_kids);
    assert_eq!(root_kids.len(), 2, "fixture: FlexRoot has 2 children");
    let own_id = root_kids[0];
    let host_id = root_kids[1];
    assert_eq!(
        runtime.arena().get(own_id).unwrap().type_name(),
        "OwnSizeContainer",
        "fixture: child[0] is OwnSizeContainer"
    );
    assert_eq!(
        runtime.arena().get(host_id).unwrap().type_name(),
        "ProbeHost",
        "fixture: child[1] is ProbeHost"
    );

    let mut own_kids = Vec::new();
    runtime
        .arena()
        .get(own_id)
        .expect("own container in arena")
        .children(&mut own_kids);
    assert_eq!(own_kids.len(), 1, "fixture: OwnSizeContainer has 1 child");

    let mut host_kids = Vec::new();
    runtime
        .arena()
        .get(host_id)
        .expect("probe host in arena")
        .children(&mut host_kids);
    assert_eq!(host_kids.len(), 1, "fixture: ProbeHost has 1 child");

    Ids {
        root: root_id,
        own: own_id,
        own_leaf: own_kids[0],
        host: host_id,
        probe: host_kids[0],
    }
}

const VP: Size = Size {
    width: 400.0,
    height: 600.0,
};

/// Assert the HARNESS PREMISE: the own-size container IS a registered structural
/// container (so the container-arm normalization applies to it) and is NOT a
/// placement-owned child (so the child-arm normalization does NOT mask it — the
/// residual container-side divergence is genuinely exposed).
fn assert_harness_premise(runtime: &Runtime, ids: &Ids) {
    let containers = runtime.shadow_structural_placement_containers_for_test();
    let children = runtime.shadow_structural_placement_children_for_test();
    assert!(
        containers.contains(&ids.own),
        "HARNESS PREMISE BROKEN: the own-size container must be a REGISTERED \
         structural container (in structural_placement_containers) so the \
         container-arm normalization applies to it. Registered containers = \
         {containers:?}. Re-derive the fixture."
    );
    assert!(
        !children.contains(&ids.own),
        "HARNESS PREMISE BROKEN: the own-size container must NOT be a \
         placement-owned CHILD (else the child-arm F2 normalization already \
         masks its `size` and this witness proves nothing about the residual \
         container-side stamp). Placement-owned children = {children:?}. The \
         container must sit under a NON-structural (flex) parent."
    );
}

/// **F2-RESIDUE — Leg 1 (production panic path, the own_size arm) + Leg 2
/// (accessor agreement).**
///
/// With `OPENAPP_SHADOW_DUAL_WALK=1` a typing-style dirty edit in a sibling
/// branch re-runs the env-gated in-`reconcile` dual-walk cross-check on a tree
/// with a clean own-size-pinned structural container. Under the F2-RESIDUE
/// normalization it does NOT panic (Leg 1) and the accessor agrees (`None`, Leg
/// 2). AP#18: reverting `normalize_own_size_stamped_style` (or the container-arm
/// dispatch) re-panics Leg 1 + reds Leg 2 at the container node's `size`.
#[test]
#[allow(unsafe_code)]
fn typing_edit_under_dual_walk_env_with_own_size_container_does_not_panic_and_accessor_agrees() {
    on_main(|| {
        // Arm the env-gated in-reconcile cross-check. Set INSIDE the worker
        // closure so the write happens on the SAME singleton worker thread that
        // later READS it during reconcile (`std::env::var_os`) — no cross-thread
        // env data race. Both F2-RESIDUE tests funnel their Runtime work onto this
        // one worker; the negative-control leg is flag-agnostic (its accessor
        // suppresses the in-reconcile check), so a set-and-never-clear is safe.
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env("OPENAPP_SHADOW_DUAL_WALK", "1") };
        let scope = SignalScope::new();
        scope.run(|| {
            let len = Signal::new(2_i32);
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x0701_00F4).unwrap()));
            let ids = build(&mut runtime, len.clone());

            // Pass 1 — full layout at len == 2 (the in-reconcile cross-check runs
            // here too; a first pass has no clean-unvisited container so it agrees
            // regardless). Paint settles the dirty bits.
            runtime.layout(VP);
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);

            assert_harness_premise(&runtime, &ids);

            // Confirm the own-size arm actually stamped the container's OWN size
            // to `Length × Length` (the residual stamp F2-RESIDUE normalizes) —
            // else the leg would exercise nothing.
            let own_size = runtime
                .shadow_node_style_for_test(ids.own)
                .expect("own container has a live shadow node style")
                .size;
            assert_eq!(
                own_size,
                taffy::Size {
                    width: taffy::Dimension::length(OWN_W),
                    height: taffy::Dimension::length(OWN_H),
                },
                "HARNESS PREMISE: the own_size arm must stamp the container's own \
                 `style.size` to Length({OWN_W}) × Length({OWN_H}) post-solve; got \
                 {own_size:?}. Without this stamp there is no residual divergence to \
                 normalize."
            );

            // ── Leg 1 — the typing-style dirty edit in the SIBLING probe branch.
            //    `len.set` + flush_signals marks the probe layout_dirty; the
            //    dirty-scoped walk leaves the CLEAN own-size container sibling
            //    unvisited (it keeps its post-solve `Length × Length` stamp).
            //    `layout` re-runs the incremental reconcile with the env-gated
            //    in-reconcile cross-check ARMED — under F2-RESIDUE it does NOT
            //    panic. If normalize_own_size_stamped_style were a no-op (AP#18
            //    revert), THIS `layout` panics inside reconcile's debug_assert! on
            //    the container's `size` mismatch (`Length(120.0) × Length(80.0)`
            //    vs `Auto × Auto`).
            for k in 3..=6 {
                len.set(k);
                let _ = runtime.flush_signals();
                runtime.layout(VP);
                runtime.paint(&mut spy);
            }

            // ── Leg 2 — explicit accessor agreement after the same edit.
            len.set(7);
            let _ = runtime.flush_signals();
            let divergence = runtime.shadow_dual_walk_divergence_for_test(VP);
            assert!(
                divergence.is_none(),
                "F2-RESIDUE (Leg 2 / accessor agreement): after a typing-style \
                 dirty edit on a tree with a clean own-size-pinned structural \
                 container, the dual-walk accessor must return None (the \
                 container's own_size-stamped `size` field is normalized on both \
                 sides), but it diverged:\n\n  diff = {divergence:?}\n\n\
                 This is the residual container-side false divergence F2-RESIDUE \
                 fixes — do NOT weaken the accessor; restore \
                 normalize_own_size_stamped_style + its container-arm dispatch."
            );
        });
    });
}

/// **F2-RESIDUE — Leg 3 (anti-over-mask negative control).**
///
/// Corrupt a NON-`size` field (`margin`) of the CLEAN own-size-pinned CONTAINER,
/// then run the accessor: it MUST return `Some`. This proves the F2-RESIDUE
/// normalization drops ONLY `size` for container nodes — a genuine divergence on
/// any OTHER field of a container still surfaces. An over-broad normalization
/// (dropping the whole style for containers, or resetting extra fields) would
/// MISS this and return `None` → this leg RED.
#[test]
fn corrupting_a_non_size_field_on_the_own_size_container_still_diverges() {
    // The env var is process-global; whether armed or not, the accessor
    // suppresses the in-reconcile check and returns the diff as a value, so this
    // leg is independent of the flag.
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let len = Signal::new(2_i32);
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x0701_00F5).unwrap()));
            let ids = build(&mut runtime, len);

            // Settle a clean tree: full layout + paint clears every DirtyBits, so
            // the corrupted container node is CLEAN and the incremental walk leaves
            // it untouched (the corruption survives to the compare).
            runtime.layout(VP);
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);

            assert_harness_premise(&runtime, &ids);

            // Sanity: the settled clean tree agrees before the corruption (so the
            // leg measures the DELTA the corruption causes, not a pre-existing
            // divergence — and confirms F2-RESIDUE normalization does not
            // spuriously report Some on a genuinely-agreeing tree with an
            // own-size-pinned container).
            assert!(
                runtime.shadow_dual_walk_divergence_for_test(VP).is_none(),
                "HARNESS PREMISE: a settled clean tree with an own-size-pinned \
                 container must dual-walk-agree (None) before the corruption."
            );

            // Corrupt the CONTAINER's shadow style: keep its `size` at whatever the
            // live tree holds (the own_size stamp), but set a NON-DEFAULT `margin`
            // (a field F2-RESIDUE does NOT normalize). Read the live style first so
            // only `margin` diverges from what the scratch full walk stamps.
            let mut corrupt = runtime
                .shadow_node_style_for_test(ids.own)
                .expect("own-size container has a live shadow node style");
            corrupt.margin = taffy::Rect {
                left: taffy::LengthPercentageAuto::length(13.0),
                right: taffy::LengthPercentageAuto::length(17.0),
                top: taffy::LengthPercentageAuto::length(0.0),
                bottom: taffy::LengthPercentageAuto::length(0.0),
            };
            runtime.corrupt_shadow_style_for_test(ids.own, corrupt);

            // The incremental walk leaves the CLEAN corrupt container untouched
            // while the scratch FULL walk stamps the CORRECT (default-margin) style
            // ⇒ the NON-normalized `margin` field diverges ⇒ accessor MUST see it.
            let divergence = runtime.shadow_dual_walk_divergence_for_test(VP);
            assert!(
                divergence.is_some(),
                "F2-RESIDUE (Leg 3 / anti-over-mask): after corrupting a NON-`size` \
                 field (margin) of the clean own-size-pinned CONTAINER, the \
                 accessor returned None — the container-side normalization is \
                 OVER-BROAD (it dropped more than `size`, masking a genuine \
                 divergence). F2-RESIDUE must drop ONLY the container's `size`."
            );
            // Belt-and-braces: the reported diff names the container's Style
            // surface, so we know it is the margin edge (not some unrelated node).
            let diff = divergence.unwrap();
            assert!(
                diff.contains("Style"),
                "F2-RESIDUE (Leg 3): the divergence must be on the per-node Style \
                 surface (the corrupted margin), got: {diff}"
            );
        });
    });
}
