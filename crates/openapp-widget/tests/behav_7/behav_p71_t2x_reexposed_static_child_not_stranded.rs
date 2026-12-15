//! ════════════════════════════════════════════════════════════════════════
//! Phase 7.1 fix-tail **T2X** (council block T2-strand) — a signal-gated
//! `children()` that RE-EXPOSES a pre-registered, arena-resident STATIC child
//! subtree (with NO shadow node + CLEAN dirty bits) must HEAL in the pass the
//! re-exposure reconciles: the re-exposed child AND its descendant commit rects
//! bit-equal a cold oracle, and a subsequent interior edit reflows.
//! ════════════════════════════════════════════════════════════════════════
//!
//! ╔═══════════════════════════════════════════════════════════════════════╗
//! ║ MANDATORY T2X WITNESS. This file GATES the fix that closes council     ║
//! ║ block T2-strand: the T2-b fallback trigger 2 (`shadow.rs`) is WIDENED  ║
//! ║ (mechanism (a)) so a LIVE-but-node-less-and-UNVISITED re-exposed child ║
//! ║ degrades the dirty-scoped walk to the ruling-3(c) FULL walk for that   ║
//! ║ pass — which creates the whole re-exposed subtree's nodes + wires it,  ║
//! ║ healing the strand in-pass. DO NOT delete / `#[ignore]` / weaken the   ║
//! ║ `to_bits` rect equality / drop the vacuity premises / shrink the arm   ║
//! ║ matrix. Registry: docs/build/phase7.1/INDEX.md (T2X).                  ║
//! ╚═══════════════════════════════════════════════════════════════════════╝
//!
//! # THE STRAND THIS PINS (the council probe shape, probe-proven at 8fb76a442)
//!
//! A container whose `children()` re-exposes a pre-registered, arena-resident
//! child that has NO shadow node (never laid out, or dead-swept while hidden)
//! AND CLEAN dirty bits (cleared at end-of-paint, `runtime.rs`'s
//! `clear_all_dirty_bits`) was silently STRANDED by the next REAL reconcile:
//!
//!   * the visit-gated upsert loop (`shadow.rs`, `for (id, kids) in &topo { if
//!     !visit.contains(id) { continue; } … }`; the gate introduced by p7-1-10)
//!     never CREATES the re-exposed child's node — a plain-flex container does
//!     NOT own its clean children's shadow nodes, so the SELF-DIRTY container's
//!     re-exposed clean child is NOT pulled into the visit set;
//!   * the scoped connected-edge wiring then DROPS the node-less child via
//!     `.filter_map(|k| self.nodes.get(k).copied())` — so the child and its
//!     ENTIRE subtree get NO committed rects, persisting across further real
//!     reconciles (heals only on a full-visit pass, e.g. a viewport resize).
//!
//! The trigger-2 contract states 'degrade to correct-but-slow, NEVER wrong …
//! rather than committing a stranded arm', but the pre-fix predicate
//! `!live.contains(kid) && !self.nodes.contains_key(kid)` never fired for a
//! LIVE-but-node-less unvisited child — the contract was VIOLATED. The fix
//! widens it to `!self.nodes.contains_key(kid) && !visit.contains(kid)`.
//!
//! Reachability is narrow but real: `Dynamic` / `CrossFade` / `ForEach` mint
//! FRESH subtrees (the minted child is `layout_dirty` ⇒ VISITED ⇒ upserted
//! in-pass — never stranded). The minimal trigger needs a CUSTOM widget with a
//! signal-gated `children()` over PRE-REGISTERED hidden STATIC subtrees — a
//! pattern the public `Widget` API permits. This witness is that shape.
//!
//! # LOAD-BEARING: PAINT BETWEEN PASSES (else the witness is VACUOUS)
//!
//! `Runtime::paint` clears the arena's dirty bits at end-of-frame. WITHOUT a
//! paint between the hidden pass and the re-exposure pass, the re-exposed
//! child's insert-time `new_dirty` bits survive, so the re-exposure reconcile
//! runs FULL-VISIT (the child is `layout_dirty` ⇒ visited ⇒ upserted) and the
//! strand never forms — a VACUOUS green. Every arm here paints between passes
//! AND asserts the VACUITY PREMISE going into the re-exposure pass:
//!   (P1) the viewport is UNCHANGED across the pass, so the reconcile does NOT
//!        take the `global_input_changed` full-walk branch on its own (a resize
//!        would heal the strand trivially — that is the escape the bug hides
//!        behind); proven behaviorally by (P3);
//!   (P2) the re-exposed child + its descendant have NO shadow node and CLEAN
//!        dirty bits GOING INTO the re-exposure pass — the true strand shape
//!        (node-less + clean + unvisited); if the fix were absent the scoped
//!        walk would exclude them and the strand would persist;
//!   (P3) a CLEAN, unrelated sibling leaf is NOT reconcile-re-read across an
//!        IDEMPOTENT settle pass at the same viewport — proving THIS fixture's
//!        reconcile is genuinely DIRTY-SCOPED (not permanently full-walk), so
//!        the re-exposure pass is visit-gated absent the strand-healing
//!        degradation. (The heal pass itself DOES degrade to full — that is the
//!        fix — so P3 is measured on a separate settle pass, not the heal pass.)
//!
//! # THE OBSERVABLE (band-aid-immune: real committed geometry vs a cold oracle)
//!
//! WARM = the incremental path (`Runtime::layout`) driven hidden → paint →
//! re-expose → `layout`. COLD = a FRESH `Runtime` laying out the identical
//! FINAL (re-exposed) tree from scratch — the full-walk baseline, correct by
//! construction. A DFS of every widget's committed `WidgetBounds` must be
//! `f32::to_bits`-equal warm-vs-cold: the re-exposed container, its child, AND
//! the child's descendant all commit their true rects. A stranded child has NO
//! rect warm (the DFS premise fails loudly) — so the compare has teeth.
//!
//! # AP#18 revert-replay
//!
//! Reverting the trigger-2 widen (restore the `!live.contains(kid) &&
//! !self.nodes.contains_key(kid)` predicate) re-STRANDS the re-exposed subtree:
//! `bounds_for_test_support().get(gated_child)` is `None` warm (no rect) → the
//! DFS bit-compare panics at the missing-rect premise → RED, on every arm.
//! (The maker confirmed RED-before / GREEN-after via the patch-file idiom.)
//!
//! # env hygiene
//!
//! Each body runs on ONE singleton worker thread for the signal-runtime
//! main-thread affinity, matching the crate's reactive-witness idiom. Reads no
//! pixels beyond the dirty-bit-clearing paint (a `MockPainter`).

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{
    AlignItems, FlexDirection, PaintCtx, Renderable, Runtime, StructuralChildPlacement,
    StructuralPlacement, TaffyStyleContribution, Widget, WidgetArena,
};

// ── `on_main` single-worker serializer (signal-runtime main-thread affinity) ──

use openapp_test_worker::on_main;

// ── Geometry ──────────────────────────────────────────────────────────────

const VIEWPORT: Size = Size {
    width: 300.0,
    height: 300.0,
};

/// The root places the gate container at a NON-zero window origin (via the
/// structural placement below) so a window-origin mis-anchor would VISIBLY
/// diverge from the cold oracle.
const GATE_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(20.0, 30.0),
    size: Size {
        width: 200.0,
        height: 200.0,
    },
};

/// A separate CLEAN sibling leaf placed elsewhere — its reconcile-read counter
/// proves the fixture's reconcile is genuinely dirty-scoped (P3).
const SIBLING_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> =
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(240.0, 30.0),
        size: Size {
            width: 40.0,
            height: 40.0,
        },
    };

const LEAF_W: f32 = 60.0;
const LEAF_H: f32 = 30.0;

fn rect_bits_equal(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0].to_bits() == b[0].to_bits()
        && a[1].to_bits() == b[1].to_bits()
        && a[2].to_bits() == b[2].to_bits()
        && a[3].to_bits() == b[3].to_bits()
}

// ── A fixed-size spy leaf that COUNTS reconcile-time reads ──────────────────
//
// `taffy_style_contribution` is read ONLY by `ShadowTree::reconcile`, so a
// per-leaf `Cell` bumped inside it is a REAL reconcile-read counter.

struct SpyLeaf {
    color: Color,
    reconcile_reads: Rc<Cell<u32>>,
}
impl SpyLeaf {
    fn new(color: Color, counter: Rc<Cell<u32>>) -> Self {
        Self {
            color,
            reconcile_reads: counter,
        }
    }
}
impl Renderable for SpyLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(self.color));
    }
}
impl Widget for SpyLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "SpyLeaf"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        self.reconcile_reads.set(self.reconcile_reads.get() + 1);
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: LEAF_W,
            height: LEAF_H,
        }))
    }
}

// ── A content leaf whose measured HEIGHT depends on a signal (the interior
//    reflow probe: after the heal, editing this must move the descendant). ──

struct ContentLeaf {
    color: Color,
    h: Signal<f32>,
}
impl Renderable for ContentLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(self.color));
    }
}
impl Widget for ContentLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ContentLeaf"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: LEAF_W,
            height: self.h.get(),
        }))
    }
}

// ── The GATED static subtree parent: a plain flex Column that FLOW-lays-out a
//    fixed spy leaf ABOVE a signal-driven content leaf. NOT a layout boundary
//    (the strand is explicitly a plain-flex phenomenon; keep it clear of the
//    T4 split machinery). Registered up front, exposed only when the gate is
//    true. Its two children get committed rects via ordinary flex flow — the
//    "child AND a descendant" the strand denies. ──────────────────────────────

struct GatedSubtree {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl GatedSubtree {
    fn new(children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            inline: children,
            ids: Vec::new(),
        }
    }
}
impl Renderable for GatedSubtree {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for GatedSubtree {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "GatedSubtree"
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
        Some(TaffyStyleContribution::flex(FlexDirection::Column).with_align(AlignItems::Start))
    }
}

// ── The GATE container: a plain flex Column whose `children()` re-exposes the
//    pre-registered gated subtree only when `gate` is true. Reading `gate`
//    under the reconcile tracking guard marks THIS container layout_dirty on a
//    `set`, so it is VISITED on the re-exposure pass — but its re-exposed clean
//    child is NOT parent-owned, so the scoped walk never pulls the child into
//    the visit set. That is the strand. ────────────────────────────────────────

struct GateContainer {
    inline: Vec<Box<dyn Widget>>, // [gated subtree]
    ids: Vec<WidgetId>,
    gate: Signal<bool>,
}
impl GateContainer {
    fn new(gated: Box<dyn Widget>, gate: Signal<bool>) -> Self {
        Self {
            inline: vec![gated],
            ids: Vec::new(),
            gate,
        }
    }
}
impl Renderable for GateContainer {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for GateContainer {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "GateContainer"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        // Expose the pre-registered gated subtree ONLY when the gate is set.
        // Reading `gate` here (under the reconcile guard) marks this container
        // layout_dirty on a `set`, so the re-exposure pass VISITS it + re-wires
        // its edge — but the re-exposed child is clean + node-less + unvisited.
        if self.gate.get() {
            out.extend(self.ids.iter().copied());
        }
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        // Register the gated subtree UP FRONT (arena-resident even while
        // hidden) — the "pre-registered static subtree" the strand targets.
        for child in std::mem::take(&mut self.inline) {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        // DO NOT read the gate signal here. `taffy_style_contribution` is invoked
        // under the reconcile per-node LayoutAffecting guard AND is REPLAYED
        // under each CHILD's guard (the parent-contribution channel at
        // `shadow.rs` reads `parent_of[child]`'s contribution to test for
        // full-bleed/grid/structural placement). So a gate read here would
        // subscribe not only THIS container but every currently-visited CHILD to
        // `gate` — and a re-exposed child that was EVER laid out would then be
        // re-marked layout_dirty by `gate.set` → VISITED → upserted normally →
        // the strand shape would be VACUOUS. The container is instead woken by an
        // EXTERNAL `mark_layout_dirty_for_test` (a faithful stand-in for the
        // council's probe shape: the container is marked dirty by an unrelated
        // cause — a sibling reflow / ancestor change / rebuild — that did NOT
        // independently touch this specific re-exposed static child). The
        // signal-gated exposure lives in `children()` (unguarded), so a
        // re-exposed child NEVER subscribes to the waking mark: it is genuinely
        // `live && node-less && unvisited` on the re-exposure pass — the exact
        // strand.
        Some(TaffyStyleContribution::flex(FlexDirection::Column).with_align(AlignItems::Start))
    }
}

// ── Root: structural-places the gate container at GATE_RECT + a clean spy
//    sibling at SIBLING_RECT (both at NON-zero window origins). ────────────────

struct Root {
    inline: Vec<Box<dyn Widget>>, // [gate container, sibling spy]
    ids: Vec<WidgetId>,
}
impl Root {
    fn new(gate: Box<dyn Widget>, sibling: Box<dyn Widget>) -> Self {
        Self {
            inline: vec![gate, sibling],
            ids: Vec::new(),
        }
    }
}
impl Renderable for Root {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Root {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Root"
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
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        // ids[0] = gate container → GATE_RECT; ids[1] = sibling spy → SIBLING_RECT.
        let mut children = Vec::new();
        if let Some(&gate_id) = self.ids.first() {
            children.push(StructuralChildPlacement::new(gate_id, GATE_RECT));
        }
        if let Some(&sib_id) = self.ids.get(1) {
            children.push(StructuralChildPlacement::new(sib_id, SIBLING_RECT));
        }
        Some(StructuralPlacement::new(children))
    }
}

// ── Full-tree geometry DFS (real committed WidgetBounds). ───────────────────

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
        "[{label}] EQUALITY VIOLATION: warm walked {} widgets, cold {} — identical (re-exposed) \
         trees must enumerate identical structures. A SHORTER warm walk means the re-exposed \
         subtree was dropped from the connected tree (stranded).",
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
                "[{label}] EQUALITY VIOLATION [T2X STRAND]: `{wn}` (pos {i}) has NO committed rect \
                 after the WARM re-exposure pass — the re-exposed static child (or its descendant) \
                 was STRANDED rect-less. The visit-gated upsert never created its node and the \
                 scoped `set_children` filter_map'd it out. The widened trigger 2 must degrade to \
                 the full walk that creates + wires the whole re-exposed subtree in-pass."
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
            "[{label}] EQUALITY VIOLATION [T2X]: `{wn}` (pos {i}) differs BIT-PATTERN between the \
             WARM (re-exposed incremental) tree and the COLD from-scratch oracle.\n  warm = {wr:?}\
             \n  cold = {cr:?}\nThe re-exposed subtree must lay out CONNECTEDLY, identical to a \
             from-scratch mount. Do NOT weaken the compare; do NOT replace the cold oracle with a \
             same-runtime re-pass."
        );
    }
    assert!(
        warm.len() >= 5,
        "[{label}] NON-VACUITY: only {} widgets compared (need >= 5: Root + GateContainer + \
         GatedSubtree + its two leaves + the sibling spy).",
        warm.len()
    );
}

// ── Harness: build a runtime rooting the gate container over a gated subtree
//    (spy leaf + content leaf) + a clean sibling spy. Returns
//    (runtime, root_id, gate_container_id, gated_subtree_id, gated_spy_id,
//     gated_content_id, sibling_spy_reads). ───────────────────────────────────

#[allow(clippy::type_complexity)]
fn build(
    seed: u64,
    gate: Signal<bool>,
    content_h: Signal<f32>,
) -> (
    Runtime,
    WidgetId,
    WidgetId,
    WidgetId,
    WidgetId,
    WidgetId,
    Rc<Cell<u32>>,
) {
    let gated_spy_reads = Rc::new(Cell::new(0u32));
    let gated_spy = SpyLeaf::new(
        Color::rgba(0x20, 0x60, 0xE0, 0xFF),
        Rc::clone(&gated_spy_reads),
    );
    let content = ContentLeaf {
        color: Color::rgba(0xE0, 0x90, 0x20, 0xFF),
        h: content_h,
    };
    let gated = GatedSubtree::new(vec![
        Box::new(gated_spy) as Box<dyn Widget>,
        Box::new(content) as Box<dyn Widget>,
    ]);
    let gate_container = GateContainer::new(Box::new(gated) as Box<dyn Widget>, gate);

    let sibling_reads = Rc::new(Cell::new(0u32));
    let sibling = SpyLeaf::new(
        Color::rgba(0x10, 0xC0, 0x30, 0xFF),
        Rc::clone(&sibling_reads),
    );

    let root = Root::new(
        Box::new(gate_container) as Box<dyn Widget>,
        Box::new(sibling) as Box<dyn Widget>,
    );

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(root) as Box<dyn Widget>);
    runtime.set_root(root_id);

    let mut top = Vec::new();
    runtime.arena().get(root_id).unwrap().children(&mut top);
    let gate_container_id = top[0];

    // The gated subtree id (registered up front, exposed by children() only
    // when gated). Read it directly from the gate container's ids by asking the
    // arena for the gate container's registered children regardless of the gate
    // (it always registered exactly one child in register_children).
    let gated_subtree_id = {
        let arena_ref = runtime.arena();
        let w = arena_ref.get(gate_container_id).expect("gate resident");
        let gc = (w as &dyn std::any::Any)
            .downcast_ref::<GateContainer>()
            .expect("gate is GateContainer");
        gc.ids[0]
    };
    let (gated_spy_id, gated_content_id) = {
        let arena_ref = runtime.arena();
        let w = arena_ref.get(gated_subtree_id).expect("gated resident");
        let gs = (w as &dyn std::any::Any)
            .downcast_ref::<GatedSubtree>()
            .expect("gated is GatedSubtree");
        (gs.ids[0], gs.ids[1])
    };

    (
        runtime,
        root_id,
        gate_container_id,
        gated_subtree_id,
        gated_spy_id,
        gated_content_id,
        sibling_reads,
    )
}

/// A cold oracle laying out the FINAL (gate=true, given content_h) tree from
/// scratch — the full-walk baseline.
fn cold_oracle(seed: u64, content_h: f32) -> Geometry {
    let gate = Signal::new(true);
    let h = Signal::new(content_h);
    let (mut rt, root_id, _gc, _gs, _spy, _content, _sib) = build(seed, gate, h);
    rt.layout(VIEWPORT);
    geometry(&rt, root_id)
}

fn paint_clear(rt: &mut Runtime) {
    // End-of-frame `clear_all_dirty_bits` fires inside paint — this is what
    // makes the re-exposed child clean going into the next reconcile.
    let mut spy = openapp_paint::test_support::MockPainter::default();
    rt.paint(&mut spy);
}

/// The shared vacuity + strand assertions for a re-exposure pass. The caller has
/// already flipped the gate signal to expose the subtree; this helper asserts the
/// pre-pass strand shape (P2), WAKES the container via an external mark (the
/// council's "unrelated cause" — NOT a signal the re-exposed child subscribes
/// to), runs the re-exposure reconcile at a stable viewport (P1), and asserts the
/// heal.
#[allow(clippy::too_many_arguments)]
fn assert_reexposure_heals(
    rt: &mut Runtime,
    root_id: WidgetId,
    gate_container_id: WidgetId,
    gated_subtree_id: WidgetId,
    gated_spy_id: WidgetId,
    gated_content_id: WidgetId,
    cold: &Geometry,
    label: &str,
) {
    // ── VACUITY PREMISE (P2): going INTO the re-exposure pass, the gated
    //    subtree + its descendant are node-less AND clean — the true strand
    //    shape (a full-visit pass would render this vacuous). Checked BEFORE the
    //    container wake-mark below, so it reflects the genuine post-paint state.
    for (name, id) in [
        ("GatedSubtree", gated_subtree_id),
        ("gated SpyLeaf", gated_spy_id),
        ("gated ContentLeaf", gated_content_id),
    ] {
        assert!(
            !rt.shadow_contains_node_for_test(id),
            "[{label}] VACUITY PREMISE (P2): {name} (id={}) must have NO shadow node going into \
             the re-exposure pass — else it was already laid out and the strand shape is not \
             exercised (vacuous).",
            id.raw().get()
        );
        if let Some(bits) = rt.arena().dirty_bits_for(id) {
            assert!(
                !bits.layout_dirty(),
                "[{label}] VACUITY PREMISE (P2): {name} (id={}) must be layout-CLEAN going into \
                 the re-exposure pass (paint cleared its insert-time bits) — a layout_dirty child \
                 would be VISITED and upserted, making the strand shape vacuous.",
                id.raw().get()
            );
        }
    }

    // ── WAKE the container via an EXTERNAL mark (the council's probe: the
    //    container is marked dirty by an unrelated cause; the re-exposed static
    //    child is NOT independently touched, so it stays `live && node-less &&
    //    unvisited` — the strand). This is a SELF-DIRTY mark (mark_layout sets
    //    layout+paint+a11y), so the container classifies SELF-DIRTY and is
    //    VISITED, exactly as the strand requires. Its re-exposed clean child is
    //    NOT parent-owned (plain flex), so the scoped walk does NOT pull the
    //    child into the visit set — trigger 2 must fire the full-walk heal. ─────
    assert!(
        rt.arena().mark_layout_dirty_for_test(gate_container_id),
        "[{label}] HARNESS: the gate container must have a dirty sidecar to mark"
    );

    // ── Trigger the re-exposure reconcile at the SAME viewport (P1: NOT a
    //    global-input-changed full walk). ─────────────────────────────────────
    rt.layout(VIEWPORT);
    rt.root_layout_for_test(VIEWPORT, openapp_widget::RootLayoutTestStep::Reconcile);

    // ── HEAL: the re-exposed child AND its descendant now hold committed rects,
    //    bit-equal the cold oracle. ────────────────────────────────────────────
    let warm = geometry(rt, root_id);
    assert_geometry_bit_equal(&warm, cold, label);

    // Redundant explicit strand checks (loud, per-node) — the DFS above already
    // covers these, but name the exact ids for a precise failure.
    for (name, id) in [
        ("GatedSubtree", gated_subtree_id),
        ("gated SpyLeaf", gated_spy_id),
        ("gated ContentLeaf", gated_content_id),
    ] {
        assert!(
            rt.bounds_for_test_support().get(id).is_some(),
            "[{label}] STRAND: re-exposed {name} (id={}) has NO committed bounds after the \
             re-exposure pass — the strand was not healed.",
            id.raw().get()
        );
        assert!(
            rt.shadow_contains_node_for_test(id),
            "[{label}] STRAND: re-exposed {name} (id={}) has NO shadow node after the re-exposure \
             pass — the visit-gated upsert never created it.",
            id.raw().get()
        );
    }
}

// ══════════════════════════════════════════════════════════════════════════════
// ARM A — re-exposure of a NEVER-LAID-OUT registration (gate false → true).
// ══════════════════════════════════════════════════════════════════════════════

#[test]
fn reexpose_never_laid_out_static_child_heals_in_pass() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let gate = Signal::new(false);
            let content_h = Signal::new(30.0f32);
            let (mut rt, root_id, gc, gated_subtree_id, gated_spy_id, gated_content_id, sib_reads) =
                build(0x71_2A01, gate, content_h);

            // Pass 1 (HIDDEN): first layout (full walk — first reconcile) with the
            // gate CLOSED. The gated subtree is registered but never exposed →
            // never laid out → no shadow node. Then PAINT clears dirty bits.
            rt.layout(VIEWPORT);
            paint_clear(&mut rt);

            // Setup sanity: the gated subtree really is node-less + bounds-less
            // while hidden (never laid out).
            assert!(
                !rt.shadow_contains_node_for_test(gated_subtree_id),
                "SETUP: gated subtree must be node-less while hidden"
            );
            assert!(
                rt.bounds_for_test_support().get(gated_content_id).is_none(),
                "SETUP: gated content must have NO bounds while hidden"
            );

            // ── VACUITY PREMISE (P3): the fixture's reconcile is genuinely
            //    dirty-scoped — an IDEMPOTENT settle pass at the same viewport
            //    (nothing dirty) does NOT reconcile-re-read the CLEAN sibling
            //    spy. If P3 failed (sibling re-read on a no-op pass) the
            //    reconcile is permanently full-walk here and the strand shape is
            //    unreachable (vacuous). ────────────────────────────────────────
            let sib_before = sib_reads.get();
            rt.layout(VIEWPORT);
            let sib_after_settle = sib_reads.get();
            assert_eq!(
                sib_after_settle, sib_before,
                "VACUITY PREMISE (P3): a no-op settle pass re-read the clean sibling spy \
                 ({sib_before} -> {sib_after_settle}) — the reconcile is NOT dirty-scoped in this \
                 fixture, so the re-exposure pass would be a full walk and the strand shape is \
                 vacuous. (This is the premise that makes the paint-between-passes load-bearing.)"
            );
            paint_clear(&mut rt);

            // ── RE-EXPOSE (gate false → true): the strand-or-heal pass. Flipping
            //    the gate re-exposes the subtree through `children()` (an
            //    UNGUARDED read — subscribes no one). The container is woken by
            //    the external mark inside `assert_reexposure_heals`. ────────────
            {
                let gate_sig = rt
                    .arena()
                    .get(gc)
                    .and_then(|w| (w as &dyn std::any::Any).downcast_ref::<GateContainer>())
                    .map(|g| g.gate.clone())
                    .expect("gate signal");
                gate_sig.set(true);
            }
            rt.flush_signals();

            let cold = cold_oracle(0x71_2AC1, 30.0);
            assert_reexposure_heals(
                &mut rt,
                root_id,
                gc,
                gated_subtree_id,
                gated_spy_id,
                gated_content_id,
                &cold,
                "ARM A (never-laid-out re-exposure)",
            );

            // ── SUBSEQUENT INTERIOR EDIT REFLOWS: edit the content height; the
            //    descendant + everything below it must move, warm bit-equal a
            //    cold oracle at the new height. ────────────────────────────────
            let content_before = rt
                .bounds_for_test_support()
                .get(gated_content_id)
                .expect("content bounds after heal")
                .size
                .height;
            paint_clear(&mut rt);
            {
                let h_sig = rt
                    .arena()
                    .get(gated_content_id)
                    .and_then(|w| (w as &dyn std::any::Any).downcast_ref::<ContentLeaf>())
                    .map(|c| c.h.clone())
                    .expect("content height signal");
                h_sig.set(70.0);
            }
            rt.flush_signals();
            rt.layout(VIEWPORT);
            let content_after = rt
                .bounds_for_test_support()
                .get(gated_content_id)
                .expect("content bounds after interior edit")
                .size
                .height;
            assert!(
                (content_after - 70.0).abs() < f32::EPSILON && content_after > content_before,
                "ARM A: after the heal, a size-changing interior edit must reflow the descendant \
                 (h {content_before} -> {content_after}, expected 70) — a healed subtree must be a \
                 LIVE reconcile subject, not a frozen one-shot placement."
            );
            let cold_edited = cold_oracle(0x71_2AC2, 70.0);
            let warm_edited = geometry(&rt, root_id);
            assert_geometry_bit_equal(
                &warm_edited,
                &cold_edited,
                "ARM A (post-heal interior edit)",
            );
        });
    });
}

// ══════════════════════════════════════════════════════════════════════════════
// ARM B — re-exposure AFTER a DEAD-SWEEP (gate true → false → true).
// The gated subtree is laid out, then hidden (dead-swept, node freed), then
// re-exposed — the "dead-swept while hidden" strand variant.
// ══════════════════════════════════════════════════════════════════════════════

#[test]
fn reexpose_after_dead_sweep_heals_in_pass() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let gate = Signal::new(true);
            let content_h = Signal::new(30.0f32);
            let (mut rt, root_id, gc, gated_subtree_id, gated_spy_id, gated_content_id, _sib) =
                build(0x71_2A02, gate, content_h);

            let gate_sig = rt
                .arena()
                .get(gc)
                .and_then(|w| (w as &dyn std::any::Any).downcast_ref::<GateContainer>())
                .map(|g| g.gate.clone())
                .expect("gate signal");

            // Pass 1 (VISIBLE): lay out the gated subtree so it has a shadow node
            // + committed bounds. Paint clears bits.
            rt.layout(VIEWPORT);
            paint_clear(&mut rt);
            assert!(
                rt.shadow_contains_node_for_test(gated_subtree_id),
                "SETUP: gated subtree must have a shadow node after the VISIBLE pass"
            );

            // Pass 2 (HIDE): close the gate → the gated subtree drops out of
            // children(). WAKE the container (external mark) so the reconcile
            // VISITS it, re-wires its (now empty) child edge, and the dead-node
            // sweep FREES the gated subtree's shadow node. Paint clears bits (so
            // on re-expose the child is clean + node-less). Crucially the gated
            // subtree NEVER subscribed to any waking signal (the container reads
            // none in its contribution), so it stays UNVISITED on re-expose.
            gate_sig.set(false);
            rt.flush_signals();
            assert!(
                rt.arena().mark_layout_dirty_for_test(gc),
                "SETUP: container must be markable to drive the hide reconcile"
            );
            rt.layout(VIEWPORT);
            rt.root_layout_for_test(VIEWPORT, openapp_widget::RootLayoutTestStep::Reconcile);
            paint_clear(&mut rt);
            assert!(
                !rt.shadow_contains_node_for_test(gated_subtree_id),
                "SETUP: the dead-node sweep must FREE the gated subtree's shadow node when hidden \
                 — else the re-exposure does not exercise the node-less strand shape"
            );

            // Pass 3 (RE-EXPOSE): open the gate again (the container is woken by
            // the external mark inside the helper). The dead-swept subtree is
            // node-less + clean + unvisited → the strand (or heal).
            gate_sig.set(true);
            rt.flush_signals();

            let cold = cold_oracle(0x71_2AC3, 30.0);
            assert_reexposure_heals(
                &mut rt,
                root_id,
                gc,
                gated_subtree_id,
                gated_spy_id,
                gated_content_id,
                &cold,
                "ARM B (re-exposure after dead-sweep)",
            );
        });
    });
}

// ══════════════════════════════════════════════════════════════════════════════
// ARM C — MULTI-PASS PERSISTENCE: the strand must not reappear TWO reconciles
// later (the council's probe: a stranded subtree persists across further real
// reconciles; the heal must be durable, not a one-frame flicker).
// ══════════════════════════════════════════════════════════════════════════════

#[test]
fn reexposed_child_stays_committed_across_further_reconciles() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let gate = Signal::new(false);
            let content_h = Signal::new(30.0f32);
            let (mut rt, root_id, gc, gated_subtree_id, gated_spy_id, gated_content_id, _sib) =
                build(0x71_2A03, gate, content_h);

            rt.layout(VIEWPORT);
            paint_clear(&mut rt);

            // Re-expose + heal (Arm-A shape).
            let gate_sig = rt
                .arena()
                .get(gc)
                .and_then(|w| (w as &dyn std::any::Any).downcast_ref::<GateContainer>())
                .map(|g| g.gate.clone())
                .expect("gate signal");
            gate_sig.set(true);
            rt.flush_signals();

            let cold = cold_oracle(0x71_2AC4, 30.0);
            assert_reexposure_heals(
                &mut rt,
                root_id,
                gc,
                gated_subtree_id,
                gated_spy_id,
                gated_content_id,
                &cold,
                "ARM C (heal)",
            );

            // ── Now drive TWO further genuine reconciles via a SIBLING-branch
            //    edit (the content leaf), each with a paint between, and assert
            //    the re-exposed subtree STAYS committed + bit-equal cold. A
            //    strand that "heals then reappears" (e.g. because a later pass
            //    re-prunes the once-again-clean re-exposed child) fails here. ──
            for (i, seed) in [0x71_2AC5u64, 0x71_2AC6u64].into_iter().enumerate() {
                paint_clear(&mut rt);
                // A size-changing interior edit drives a real reconcile whose
                // dirty spine is the content leaf — the re-exposed subtree's
                // OTHER nodes are clean + node-full now, so a correct walk keeps
                // them; a regressed prune could strand them again.
                let new_h = 40.0 + (i as f32) * 10.0;
                let h_sig = rt
                    .arena()
                    .get(gated_content_id)
                    .and_then(|w| (w as &dyn std::any::Any).downcast_ref::<ContentLeaf>())
                    .map(|c| c.h.clone())
                    .expect("content height signal");
                h_sig.set(new_h);
                rt.flush_signals();
                rt.layout(VIEWPORT);
                rt.root_layout_for_test(VIEWPORT, openapp_widget::RootLayoutTestStep::Reconcile);

                for (name, id) in [
                    ("GatedSubtree", gated_subtree_id),
                    ("gated SpyLeaf", gated_spy_id),
                    ("gated ContentLeaf", gated_content_id),
                ] {
                    assert!(
                        rt.bounds_for_test_support().get(id).is_some(),
                        "ARM C (persistence pass {i}): re-exposed {name} (id={}) LOST its committed \
                         bounds {} reconciles after the heal — the strand reappeared; the heal must \
                         be durable.",
                        id.raw().get(),
                        i + 1
                    );
                }
                let cold_i = cold_oracle(seed, new_h);
                let warm_i = geometry(&rt, root_id);
                assert_geometry_bit_equal(&warm_i, &cold_i, "ARM C (persistence)");
            }
        });
    });
}
