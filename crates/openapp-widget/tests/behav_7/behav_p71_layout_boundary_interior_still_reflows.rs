//! Phase 7.1 **T4** (first-class `LayoutBoundary`) — MUST-STAY-GREEN adversarial
//! geometry gate: an edit or resize that must reflow a boundary's interior/exterior
//! STILL does — and MUST keep doing so once T4's mechanism (a) (arena-side cascade
//! stop) lands.
//!
//! ╔═══════════════════════════════════════════════════════════════════════╗
//! ║ COVERAGE-SHAPED GREEN WITNESS (is_red = FALSE) — EXPECTED TO PASS      ║
//! ║ today AND after Phase 7.1 T4 (mechanism (a): `Container::layout_boundary` ║
//! ║ + the `ancestor_walk_for_layout` stop) lands. This is NOT an           ║
//! ║ INTENTIONAL-RED gap witness: the correctness it pins holds on the      ║
//! ║ current tree (the interior always reflows both before and after the    ║
//! ║ mechanism, so there is no clean behavioral RED). It is a               ║
//! ║ mutation-resistant seam that GATES T4's cascade-stop against the       ║
//! ║ classic pruning bug — a boundary that SILENTLY FREEZES its interior /  ║
//! ║ EATS a genuine resize (WORKFLOW_PLANNING_GUIDE "Coverage allowance").  ║
//! ║                                                                        ║
//! ║ DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the strict     ║
//! ║ `assert_ne!` rect inequalities (do NOT relax them to size-only /       ║
//! ║ approximate / probe-only forms — see "THE MUTATION THAT FLIPS THIS     ║
//! ║ RED"). Green-preservation is the whole point; a RED here is a real     ║
//! ║ regression, never a reason to edit this test.                          ║
//! ║ Registry: docs/build/phase7.1/INDEX.md (T4). ENTRIES source:          ║
//! ║ docs/build/phase7.1/ENTRIES.md §"T4 — First-class `LayoutBoundary`".   ║
//! ╚═══════════════════════════════════════════════════════════════════════╝
//!
//! # WHY THIS IS GREEN, NOT RED (coverage-allowance, said explicitly)
//!
//! T4's *payoff* witness (a signal write on a leaf INSIDE a boundary leaves the
//! window-root widget's `DirtyBits` clean — the cascade stops at the boundary) is
//! RED today and greens when mechanism (a) lands. THIS file is its adversarial
//! TWIN: the anti-band-aid guard that a cascade-stop which ALSO suppresses the
//! interior's own reflow would flip RED. It asserts the behavior mechanism (a)
//! must NEVER break — the interior + its siblings STILL reflow on a size-changing
//! interior edit, and the interior AND the exterior STILL reflow on a viewport
//! resize that changes the boundary's own resolved size — which is **already
//! correct on today's unconditional cascade**, so it is GREEN now and MUST STAY
//! GREEN through T4. The safe-by-default ruling (ENTRIES.md T4 constraints /
//! ruling 5) is exactly this contract: the flag is an optimization hint, NEVER a
//! correctness lever — if the boundary's own resolved size changes, everything
//! reflows exactly as today.
//!
//! # WHAT THIS PINS (the genuine observable — committed `WidgetBounds`, the map
//! hit-testing + paint + the commit-walk consume; never a return-value /
//! trace-span / `NextWake` proxy)
//!
//! The tree models T4's stated target — "a sidebar pane, an editor viewport, a
//! dock panel" (ENTRIES.md T4 §Gap): a **BOUNDARY PANE** whose box is determined
//! by its surroundings (a fill/structural container — the Sidebar / SplitView /
//! DevTools-root shape, `crates/openapp-widget/src/layout.rs:459-492`
//! `StructuralContainer`; mirrors the `FillRoot` fixture in
//! `tests/seam_resize_reflows_layout.rs`). Interior content sits INSIDE it,
//! center-anchored, so the interior geometry is a genuine function of BOTH the
//! interior content size AND the boundary's own box. An EXTERIOR sibling sits
//! OUTSIDE the boundary. Concretely:
//!
//!   `SplitRoot` (fills the viewport; structural-places a TOP boundary band +
//!    a BOTTOM exterior band)
//!     ├── `BoundaryPane` (Auto-sized fill/structural container — the boundary)
//!     │     ├── `ContentProbe` (content leaf: width == CHAR_W * len.get())
//!     │     └── `InteriorSibling` (fixed-width interior sibling)
//!     └── `ExteriorLeaf` (fixed leaf OUTSIDE the boundary)
//!
//! The `BoundaryPane` is **Auto-sized** (`StructuralContainer { own_size: None }`),
//! so `ancestor_intrinsic_dep_check` (`crates/openapp-widget/src/runtime.rs:3449`)
//! returns `true` for it — the dirty cascade walks THROUGH it today (verified: an
//! edit to the interior `ContentProbe` marks `probe.layout_dirty` AND cascades
//! `boundary.layout_dirty` AND `root.layout_dirty`, while the exterior sibling
//! stays `layout_dirty == false`). That is EXACTLY the shape mechanism (a) makes
//! its stop apply to: a boundary the intrinsic-dep-check would otherwise continue
//! past. This gate proves the interior still reflows whether the cascade walks
//! past the boundary (today) or stops AT it (post-(a) — the boundary itself goes
//! `mark_layout_only`, so it + the interior leaf are still taffy-marked, the solve
//! runs, and the commit walk rewrites the interior `WidgetBounds`).
//!
//! End-to-end, exercising the EXACT production path T4 wires into:
//!
//!   1. `Runtime::layout(vp_a)` — pass 1 at `len == 2`: the interior is
//!      center-anchored inside the boundary; the exterior sits below.
//!   2. `Runtime::paint` — settles the end-of-frame dirty-bit clear so the next
//!      pass is a genuine dirty-driven frame (not a first-touch pass).
//!   3. **Leg A** — `len.set(6)` (a size-CHANGING interior-leaf edit) +
//!      `Runtime::flush_signals()` drains the `(probe, LayoutAffecting)` entry
//!      through the arm at `runtime.rs:3275-3292` (`mark_layout` on the probe +
//!      `ancestor_walk_for_layout` up the boundary). `Runtime::layout(vp_a)`
//!      pass 2 re-solves; the probe's grown content width re-centers the interior
//!      row (probe rect moves+resizes, the interior sibling after it moves), the
//!      boundary's own box is UNCHANGED (it absorbs the growth), and the EXTERIOR
//!      stays put (the reflow is contained).
//!   4. `Runtime::paint` — settle again.
//!   5. **Leg B** — `Runtime::layout(vp_b)` at a LARGER viewport with NO signal
//!      write: the boundary's OWN resolved size grows (`commit_cache_hit == false`
//!      at `runtime.rs:8534`/:8601), which re-centers the interior AND shifts the
//!      exterior band down — interior AND exterior committed rects all move.
//!
//! Assertions (strict `Rect` PartialEq — `openapp-geo` derives it; the observable
//! is real geometry, read via `Runtime::bounds_for_test_support`,
//! `crates/openapp-widget/src/runtime.rs:10217`):
//!   - **Leg A** — the interior probe's committed rect STRICTLY changed AND the
//!     interior sibling's committed rect STRICTLY changed (interior reflows on a
//!     size-changing interior edit), while the exterior rect is UNCHANGED (the
//!     reflow stayed inside the boundary — the property the boundary buys).
//!   - **Leg B** — the boundary's OWN committed rect STRICTLY changed AND the
//!     interior probe, the interior sibling, AND the exterior committed rects all
//!     STRICTLY changed (a genuine resize reflows everything).
//!
//! # THE MUTATION THAT FLIPS THIS RED (the band-aid this guard forbids)
//!
//! T4 mechanism (a): `ancestor_walk_for_layout` (`runtime.rs:3364`) consults a new
//! `Widget::layout_boundary()`; when it reaches a boundary parent it marks THAT
//! boundary `mark_layout_only()` and BREAKS, leaving ancestors clean. The CORRECT
//! stop leaves the boundary + the interior leaf `layout_dirty`, so the selective
//! taffy `mark_dirty` (`runtime.rs:8039-8066`) marks them, the solve runs, and the
//! commit walk (`runtime.rs:8504+`) rewrites the interior `WidgetBounds`.
//!
//! A BAND-AID cascade-stop that "greens the perf/dirty witness" by ALSO
//! suppressing the interior's own dirtying — e.g. it marks the boundary but
//! CLEARS / never applies the interior leaf's `layout_dirty` (or it treats the
//! boundary as an opaque frozen box and skips taffy-marking/solving the boundary
//! subtree, or it prunes the commit descent into the boundary) — leaves the
//! interior's committed `WidgetBounds` STALE:
//!   - Leg A: the probe + interior sibling FREEZE at their `len == 2` rects →
//!     both `assert_ne!`s FAIL (RED). The boundary silently froze its interior.
//!   - Leg B: if the boundary is (wrongly) treated as size-frozen, the interior
//!     and/or exterior FREEZE across the resize → the resize-leg `assert_ne!`s
//!     FAIL (RED). The boundary ate a genuine resize.
//! This is precisely the classic pruning bug the guard exists to catch; it makes
//! the cascade-stop-that-still-reflows-the-interior the ONLY passing
//! implementation.
//!
//! # AP#18 REVERT-REPLAY NOTE
//!
//! Authored GREEN on Phase 7.1 planning HEAD (`b9313ab4d`, pre-T4); it MUST STAY
//! GREEN when T4 mechanism (a) lands (the boundary itself goes `mark_layout_only`
//! + the interior leaf stays `layout_dirty`, so a size-changing interior edit and
//! a genuine resize both still reflow) AND when T4 is reverted (reverting T4
//! restores the unconditional cascade, which also reflows). It asserts the ARCH
//! §12.3 LayoutAffecting-reflow CONTRACT + T4's safe-by-default ruling (the flag
//! is an optimization hint, never a correctness lever), not the flag mechanism. A
//! change that REDS this file broke interior/resize reflow — a real regression,
//! never a reason to edit this test. Conversely, a cascade-stop that suppresses
//! the interior's own dirtying (the band-aid above) MUST re-RED this file: that is
//! the AP#18 replay that proves the guard bites.
//!
//! # Seam discipline
//!
//! Committed `WidgetBounds` are REAL geometry read via
//! `Runtime::bounds_for_test_support` (AP#15: never a return / trace / `NextWake`
//! proxy). The dirtying goes through the production `Signal::set` +
//! `Runtime::flush_signals` path (Leg A) and `Runtime::layout` at a fresh viewport
//! (Leg B), NOT a test-only mark seam, so the `LayoutAffecting` edge + ancestor
//! cascade + the resize solve are exercised exactly as production. The `!Send`
//! `Runtime` + thread-affine signals runtime run on the crate's singleton
//! main-thread worker (the `on_main` idiom the sibling `seam_resize_reflows_layout`
//! / `memo_p71_*` witnesses use); the whole scenario executes inside the worker
//! and asserts there, so panics surface as ordinary test failures.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{
    PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena, WidgetId,
};

// ── Singleton main-thread worker (thread-affinity routing, ARCH §4.3). The
//    signals runtime is pinned to the first thread that touches it and panics on
//    cross-thread access; `cargo test` runs test fns on a worker pool, so the
//    signal-touching body funnels onto ONE shared worker thread. Mirrors the
//    `on_main` idiom in `seam_resize_reflows_layout.rs` /
//    `memo_p71_size_changing_edit_still_reflows_and_moves_bounds.rs`. ─────────

use openapp_test_worker::on_main;

// ── Content oracle ─────────────────────────────────────────────────────────
// The interior probe's measured WIDTH is the content-driven axis (`CHAR_W * len`)
// so a strictly-different `len` is a strictly-different content width — a GENUINE
// content-driven reflow. Fixed height keeps the axis unambiguous.
const CHAR_W: f32 = 12.0;
const CONTENT_H: f32 = 20.0;

/// `len` → the interior leaf's measured content size. Strictly monotonic in
/// `len`, so `content_width_for(a) != content_width_for(b)` whenever `a != b`.
fn content_size_for(len: i32) -> Size {
    Size {
        width: CHAR_W * (len.max(1) as f32),
        height: CONTENT_H,
    }
}

/// The exterior band's fixed height (the bottom split region). The boundary band
/// is `viewport_height - EXTERIOR_H`, so a viewport-height change moves the
/// exterior band AND grows the boundary's own box.
const EXTERIOR_H: f32 = 25.0;
/// The interior sibling's fixed content width.
const SIBLING_W: f32 = 30.0;

// ── Fixtures ────────────────────────────────────────────────────────────────

/// A content leaf whose measured content WIDTH tracks a `Signal<i32>` — the shape
/// of a real content-sized leaf (reads its content signal inside the measure
/// closure). Reading `len` in `measure_context` registers the
/// `(id, len, LayoutAffecting)` edge, so `len.set(..)` enqueues a
/// `(id, LayoutAffecting)` entry that the runtime applies as `mark_layout` +
/// ancestor walk.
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

    /// Content-sized leaf hook: the closure reads the content signal, so its
    /// measured content width tracks `len`. Reading `len` here (both at
    /// construction and at every invocation) registers the `LayoutAffecting`
    /// edge whose `set` dirties this leaf — the interior dirtying T4's cascade
    /// stop must never suppress.
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let len = self.len.clone();
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed_width = input.width;
            let size = { content_size_for(len.get()) };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

/// A fixed-content-width interior sibling. It does NOT subscribe to `len`, so an
/// over-eager band-aid cannot "accidentally" reflow it: it moves ONLY because the
/// boundary re-centered the interior row (Leg A: the probe's growth shifted the
/// center; Leg B: the boundary's own box grew). Distinct fixed width so its rect
/// is unambiguous.
struct InteriorSibling;

impl Renderable for InteriorSibling {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for InteriorSibling {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "InteriorSibling"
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
                    width: SIBLING_W,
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

/// A fixed leaf OUTSIDE the boundary (the exterior). It reflows ONLY when the
/// exterior band moves (Leg B) — never on an interior edit (Leg A), which is the
/// containment property the boundary buys.
struct ExteriorLeaf;

impl Renderable for ExteriorLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for ExteriorLeaf {
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(|input| {
            openapp_widget::Measured::new(Size {
                width: input.width.unwrap_or(0.0),
                height: EXTERIOR_H,
            })
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ExteriorLeaf"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
}

/// **The BOUNDARY PANE** — an Auto-sized fill/structural container (the
/// Sidebar / SplitView / DevTools-root shape, `layout.rs:459` `StructuralContainer`
/// with `own_size: None`): it fills the box its parent assigns and CENTER-anchors
/// a horizontal row of its interior children by their content widths. Because it
/// is Auto-sized, `ancestor_intrinsic_dep_check` returns `true` for it, so the
/// dirty cascade walks THROUGH it today — the exact shape mechanism (a) makes its
/// author-declared stop apply to. Centering makes BOTH interior children move on
/// BOTH a content edit (the row's total width grows → center shifts) AND a resize
/// (the boundary's own box changes). Mirrors `FillRoot` /
/// `structural_placement` from `seam_resize_reflows_layout.rs`.
struct BoundaryPane {
    /// Inline-boxed interior children pending `register_children` insertion.
    inline: Vec<Box<dyn Widget>>,
    /// Arena ids after insertion (declaration order).
    ids: Vec<WidgetId>,
}

impl BoundaryPane {
    fn new(children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            inline: children,
            ids: Vec::new(),
        }
    }
}

impl Renderable for BoundaryPane {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for BoundaryPane {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "BoundaryPane"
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
        // Auto-sized structural container (root → viewport, non-root → Auto per
        // the ADR §(a) size-unpin rule) — the cascade walks THROUGH it today.
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        // CENTER-anchor a horizontal row by CONTENT WIDTH. `solved_children`
        // widths are content-measured (the len-driven axis); heights are
        // stretched to the box, so we pin the height to CONTENT_H. Centering
        // makes BOTH the probe AND the sibling move on BOTH legs.
        let total: f32 = solved_children.iter().map(|child| child.size.width).sum();
        let mut x = ((own_solved_size.width - total) / 2.0).max(0.0);
        let children = solved_children
            .iter()
            .map(|openapp_widget::SolvedChild { id, size: s, .. }| {
                let rect = openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                    x, 0.0, s.width, CONTENT_H,
                );
                x += s.width;
                StructuralChildPlacement::new(*id, rect)
            })
            .collect();
        Some(StructuralPlacement::new(children))
    }
}

/// **The window root** — fills the viewport and structural-places a TOP boundary
/// band (`viewport_height - EXTERIOR_H` tall) + a BOTTOM exterior band. A viewport
/// resize grows the top band (→ the boundary's own box grows) AND shifts the
/// exterior band down (→ the exterior moves). Mirrors `FillRoot`.
struct SplitRoot {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}

impl SplitRoot {
    fn new(children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            inline: children,
            ids: Vec::new(),
        }
    }
}

impl Renderable for SplitRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for SplitRoot {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "SplitRoot"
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
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        let boundary_h = (own_solved_size.height - EXTERIOR_H).max(0.0);
        let mut children = Vec::new();
        // child[0] = the boundary pane (top band).
        if let Some(&bid) = self.ids.first() {
            children.push(StructuralChildPlacement::new(
                bid,
                openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                    0.0,
                    0.0,
                    own_solved_size.width,
                    boundary_h,
                ),
            ));
        }
        // child[1] = the exterior leaf (bottom band).
        if let Some(&eid) = self.ids.get(1) {
            children.push(StructuralChildPlacement::new(
                eid,
                openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                    0.0,
                    boundary_h,
                    own_solved_size.width,
                    EXTERIOR_H,
                ),
            ));
        }
        Some(StructuralPlacement::new(children))
    }
}

/// Ids resolved from the built tree.
struct Ids {
    root: WidgetId,
    boundary: WidgetId,
    probe: WidgetId,
    interior_sib: WidgetId,
    exterior: WidgetId,
}

/// Build `SplitRoot[ BoundaryPane[ContentProbe(len), InteriorSibling], ExteriorLeaf ]`,
/// resolving every id via `Widget::children` (declaration order, the P1.5.5
/// children-arena contract).
fn build(runtime: &mut Runtime, len: Signal<i32>) -> Ids {
    let interior: Vec<Box<dyn Widget>> =
        vec![Box::new(ContentProbe { len }), Box::new(InteriorSibling)];
    let boundary = BoundaryPane::new(interior);
    let root = SplitRoot::new(vec![Box::new(boundary), Box::new(ExteriorLeaf)]);

    let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(root));
    runtime.set_root(root_id);

    let mut root_kids = Vec::new();
    runtime
        .arena()
        .get(root_id)
        .expect("root SplitRoot resides in the arena")
        .children(&mut root_kids);
    assert_eq!(
        root_kids.len(),
        2,
        "fixture sanity: SplitRoot registered exactly its 2 children (boundary + exterior)"
    );
    let boundary_id = root_kids[0];
    let exterior_id = root_kids[1];
    assert_eq!(
        runtime.arena().get(boundary_id).unwrap().type_name(),
        "BoundaryPane",
        "fixture sanity: child[0] is the BoundaryPane"
    );

    let mut b_kids = Vec::new();
    runtime
        .arena()
        .get(boundary_id)
        .expect("boundary resides in the arena")
        .children(&mut b_kids);
    assert_eq!(
        b_kids.len(),
        2,
        "fixture sanity: BoundaryPane registered exactly its 2 interior children"
    );

    Ids {
        root: root_id,
        boundary: boundary_id,
        probe: b_kids[0],
        interior_sib: b_kids[1],
        exterior: exterior_id,
    }
}

// ── The guard ────────────────────────────────────────────────────────────────

/// MUST-STAY-GREEN: a size-CHANGING interior-leaf edit STILL reflows the interior
/// (leaf + sibling) while the exterior stays put; AND a viewport resize that
/// changes the boundary's OWN resolved size STILL reflows the boundary, the
/// interior, AND the exterior.
///
/// GREEN today (unconditional LayoutAffecting cascade + the resize solve). GREEN
/// after T4 mechanism (a) (the boundary itself goes `mark_layout_only`, so the
/// interior leaf stays `layout_dirty` and the solve/commit still rewrites the
/// interior bounds; a resize changes the boundary's own size → everything
/// reflows). RED under the band-aid (a cascade-stop that ALSO suppresses the
/// interior's own dirtying → the interior freezes; or a boundary wrongly treated
/// as size-frozen → the resize is eaten). See the module banner for the exact
/// mutation.
#[test]
fn boundary_interior_still_reflows_on_edit_and_resize() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let len = Signal::new(2_i32);
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let ids = build(&mut runtime, len.clone());

            let vp_a = Size {
                width: 200.0,
                height: 400.0,
            };
            let vp_b = Size {
                width: 600.0,
                height: 900.0,
            };

            let get = |runtime: &Runtime,
                       id: WidgetId|
             -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
                runtime
                    .bounds_for_test_support()
                    .get(id)
                    .expect("widget has committed bounds")
            };

            // ── Pass 1 — layout at vp_a / len == 2, then paint so the
            //    end-of-frame clear settles the dirty bits. After this the tree
            //    is CLEAN: the next frame is a genuine dirty-driven frame.
            runtime.layout(vp_a);
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);

            let probe_0 = get(&runtime, ids.probe);
            let sib_0 = get(&runtime, ids.interior_sib);
            let boundary_0 = get(&runtime, ids.boundary);
            let exterior_0 = get(&runtime, ids.exterior);

            // HARNESS PREMISE — the interior IS inside a boundary the cascade
            // walks through: a `len` edit must mark the probe `layout_dirty` AND
            // cascade `layout_dirty` onto the boundary AND the root, while the
            // exterior sibling stays clean. If this is false the guard would be
            // exercising the wrong shape (a fixed-Px boundary the dep-check
            // already stops at, or a detached leaf).
            len.set(6);
            let _pending = runtime.flush_signals();
            let probe_dirty = runtime
                .arena()
                .dirty_bits_for(ids.probe)
                .expect("probe has a DirtyBits sidecar")
                .layout_dirty();
            let boundary_dirty = runtime
                .arena()
                .dirty_bits_for(ids.boundary)
                .expect("boundary has a DirtyBits sidecar")
                .layout_dirty();
            let root_dirty = runtime
                .arena()
                .dirty_bits_for(ids.root)
                .expect("root has a DirtyBits sidecar")
                .layout_dirty();
            let exterior_dirty = runtime
                .arena()
                .dirty_bits_for(ids.exterior)
                .expect("exterior has a DirtyBits sidecar")
                .layout_dirty();
            assert!(
                probe_dirty && boundary_dirty && root_dirty,
                "HARNESS PREMISE BROKEN: the interior-leaf edit must mark the \
                 probe `layout_dirty` (got {probe_dirty}) AND cascade through the \
                 Auto-sized boundary (got {boundary_dirty}) up to the root (got \
                 {root_dirty}). If the cascade did NOT walk through the boundary, \
                 this guard is not exercising the T4 cascade-stop shape — \
                 re-derive the fixture."
            );
            assert!(
                !exterior_dirty,
                "HARNESS PREMISE BROKEN: the exterior sibling must stay clean on \
                 an interior edit (only the boundary spine was dirtied), but it \
                 is `layout_dirty`."
            );

            // ── Leg A — pass 2 at vp_a (viewport CONSTANT): the size-changing
            //    interior edit reflows the interior; the exterior stays put.
            runtime.layout(vp_a);

            let probe_a = get(&runtime, ids.probe);
            let sib_a = get(&runtime, ids.interior_sib);
            let boundary_a = get(&runtime, ids.boundary);
            let exterior_a = get(&runtime, ids.exterior);

            // Leg A.1 — the interior probe's committed rect STRICTLY changed.
            assert_ne!(
                probe_0, probe_a,
                "T4 anti-band-aid (Leg A / interior leaf): a size-changing \
                 interior-leaf edit (len 2 → 6) MUST reflow the probe's committed \
                 bounds, but the rect is unchanged ({probe_0:?}). A cascade-stop \
                 that suppressed the interior's own dirtying froze the interior — \
                 the boundary silently froze its content."
            );
            // Leg A.2 — the interior SIBLING's committed rect STRICTLY changed
            //    (the boundary re-centered the interior row). Catches a
            //    probe-only band-aid that reflowed the leaf but not the interior
            //    layout around it.
            assert_ne!(
                sib_0, sib_a,
                "T4 anti-band-aid (Leg A / interior sibling): the interior sibling \
                 MUST move when the probe beside it grows (the boundary re-centered \
                 the interior row), but its committed rect is unchanged ({sib_0:?}). \
                 The interior reflow did not propagate through the boundary's \
                 placement to the sibling."
            );
            // Leg A.3 — containment: the boundary's OWN box AND the exterior are
            //    UNCHANGED (the reflow stayed inside the boundary — the property
            //    the boundary buys). This is the GREEN half T4's payoff witness
            //    turns from cascade-to-root into cascade-stopped-at-boundary; the
            //    committed geometry is identical either way.
            assert_eq!(
                boundary_0, boundary_a,
                "T4 (Leg A / containment): the boundary's own committed box must be \
                 UNCHANGED by an interior edit (it absorbs the interior growth), \
                 but it changed ({boundary_0:?} → {boundary_a:?})."
            );
            assert_eq!(
                exterior_0, exterior_a,
                "T4 (Leg A / containment): the EXTERIOR must be UNCHANGED by an \
                 interior edit (the reflow is contained inside the boundary), but \
                 it moved ({exterior_0:?} → {exterior_a:?})."
            );

            // ── Settle again, then Leg B — a viewport resize with NO signal
            //    write. The boundary's OWN resolved size changes
            //    (commit_cache_hit == false) → interior AND exterior all reflow.
            runtime.paint(&mut spy);
            runtime.layout(vp_b);

            let probe_b = get(&runtime, ids.probe);
            let sib_b = get(&runtime, ids.interior_sib);
            let boundary_b = get(&runtime, ids.boundary);
            let exterior_b = get(&runtime, ids.exterior);

            // Leg B.1 — the boundary's OWN committed rect STRICTLY changed (its
            //    resolved size is a function of the viewport). This is the
            //    commit-walk `!commit_cache_hit` re-mark (runtime.rs:8601) the
            //    resize leg exercises.
            assert_ne!(
                boundary_a, boundary_b,
                "T4 anti-band-aid (Leg B / boundary): a viewport resize MUST change \
                 the boundary's OWN committed box, but it is unchanged \
                 ({boundary_a:?}). A boundary wrongly treated as size-frozen ate a \
                 genuine resize."
            );
            // Leg B.2/.3 — the interior probe AND interior sibling STRICTLY
            //    changed (the boundary re-centered them within its grown box).
            assert_ne!(
                probe_a, probe_b,
                "T4 anti-band-aid (Leg B / interior leaf): a viewport resize that \
                 changed the boundary's own size MUST reflow the interior probe, \
                 but its committed rect is unchanged ({probe_a:?}). The boundary \
                 froze its interior across a genuine resize (the classic pruning \
                 bug)."
            );
            assert_ne!(
                sib_a, sib_b,
                "T4 anti-band-aid (Leg B / interior sibling): a viewport resize \
                 MUST reflow the interior sibling, but its committed rect is \
                 unchanged ({sib_a:?})."
            );
            // Leg B.4 — the exterior STRICTLY changed (its band shifted down as
            //    the boundary band grew).
            assert_ne!(
                exterior_a, exterior_b,
                "T4 anti-band-aid (Leg B / exterior): a viewport resize MUST reflow \
                 the exterior (its band moves as the boundary band grows), but its \
                 committed rect is unchanged ({exterior_a:?})."
            );
        });
    });
}
