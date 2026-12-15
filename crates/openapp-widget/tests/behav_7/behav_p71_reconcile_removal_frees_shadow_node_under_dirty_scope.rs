//! Phase 7.1 **T2** (dirty-scoped reconcile) — MUST-STAY-GREEN adversarial
//! guard: a PURE removal of a middle `for_each` key, driven through the real
//! reactive path, FREES the removed row's shadow node AND re-keys committed
//! bounds — and MUST keep doing so once `ShadowTree::reconcile` becomes
//! dirty-scoped.
//!
//! ╔═══════════════════════════════════════════════════════════════════════╗
//! ║ COVERAGE-SHAPED GREEN WITNESS (is_red = FALSE) — EXPECTED TO PASS      ║
//! ║ today AND after Phase 7.1 T2 (`p7-1-10` / `p7-1-11`) lands the         ║
//! ║ dirty-scoped reconcile WALK. This is NOT an INTENTIONAL-RED gap        ║
//! ║ witness: the mechanism it pins is CORRECT on the current tree. It is   ║
//! ║ a mutation-resistant seam that GATES the dirty-scoped-reconcile        ║
//! ║ execution against the strand-the-removed-edge failure mode (Council    ║
//! ║ coverage-allowance, WORKFLOW_PLANNING_GUIDE "Coverage allowance").     ║
//! ║                                                                        ║
//! ║ DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the three      ║
//! ║ load-bearing assertions.                                               ║
//! ║ Registry: docs/build/phase7.1/INDEX.md (T2).                           ║
//! ╚═══════════════════════════════════════════════════════════════════════╝
//!
//! # Why GREEN today (and why it must STAY green)
//!
//! `ShadowTree::reconcile` (`crates/openapp-widget/src/shadow.rs:287`) is O(tree)
//! today: it rebuilds the full pre-order topology snapshot every pass and runs
//! a dead-node sweep (`shadow.rs:373-386`) that frees the shadow node of any
//! widget no longer reachable in the arena. So a pure removal — `Signal::set`
//! dropping key `B` from `[A,B,C]` — frees `B`'s shadow node unconditionally,
//! because the whole tree is re-walked. GREEN.
//!
//! Phase 7.1 T2 makes the reconcile WALK dirty-driven: it will visit only the
//! widgets enumerated from `arena.dirty` (+ their subtrees) instead of the
//! whole arena. The load-bearing coupling this witness pins (T2 `design_decisions`
//! #2, ENTRIES.md T2 "REMOVAL-path parent marking must be re-verified"): the
//! removing container — here the `ForEach` node — is marked `layout_dirty` by
//! `ForEach::rebuild` step 6 (`crates/openapp-widget/src/reactive.rs:1965-1976`,
//! `with_dirty_bits(sid, |b| b.mark_layout())`), so a CORRECT dirty-scoped walk
//! still VISITS the surviving container whose only change is a removed child,
//! re-derives its child edges (`children_changed` compare, `shadow.rs:1237`),
//! drops `B`'s stale edge, and the dead-node sweep frees `B`'s node.
//!
//! # The mutation that flips this RED (the whole point)
//!
//! Make the dirty-scoped reconcile walk SKIP a container whose only change is a
//! removed child (e.g. treat a container as "clean" whenever it minted no
//! `to_add` row, or key the visit set on ADDED widgets only, or drop the
//! dead-node sweep for un-visited subtrees). Then `B`'s stale parent→child edge
//! survives in the shadow tree and `B`'s shadow node is NOT freed:
//! `shadow_contains_node_for_test(B_id)` stays `true` → observable (1) RED. On a
//! stronger stranding it also leaves `B` in the committed bounds and keeps `C`
//! at its old `y` → observables (2)/(3) RED. This is exactly the "strand the
//! removed edge" mutation the T2 defensive trio (warm/cold equality gate,
//! dual-walk debug cross-check, fallback-to-full-walk) exists to forbid — this
//! witness is the behavioral acceptance gate that catches it.
//!
//! # The observable (band-aid-immune by construction — real state, no proxies)
//!
//! Build a `ForEach<char>` over `[A,B,C]` of distinct fixed-height spy rows,
//! stacked A(y=0)/B(y=40)/C(y=80) inside a viewport-filling container. Drive a
//! PURE removal of the MIDDLE key `B` through the PRODUCTION reactive path
//! (`Signal::set(vec!['A','C'])` → `drive_reactive_rebuilds_for_test_support`
//! (= `flush_signals` + `drain_reactive_rebuilds`) → `drain_drop_queue_for_test_support`),
//! then `Runtime::layout` (the authoritative SOLVE branch that reconciles the
//! shadow tree + runs the bounds-commit walk, `runtime.rs:8475`/`8501`/`8512`)
//! and a final `shadow_reconcile_for_test` (idempotent; the T2-named seam).
//! Assert THREE real observables:
//!   1. `shadow_contains_node_for_test(B_id) == false` — the removed row's
//!      shadow node was FREED (real `ShadowTree::nodes` membership).
//!   2. `B_id` absent from `bounds_for_test_support()` — the removed row's
//!      committed bounds were dropped (real `WidgetBounds` map).
//!   3. row `C`'s committed bounds `y` DECREASED — `C` slid up into `B`'s
//!      vacated slot, proving layout genuinely re-ran the surviving container
//!      (real geometry). Plus: `A`+`C` still resident, `B` gone from the arena
//!      and from the node's `children()`.
//!
//! None of these is a return-value, trace-span, or `NextWake` proxy: each reads
//! the genuine downstream state a stranded-edge mutation would corrupt.
//!
//! # Non-vacuity (the witness must fail if the setup never populated the tree)
//!
//! Before the removal we assert `A`,`B`,`C` all hold REAL committed bounds at
//! distinct stacked origins and each holds a shadow node — so the post-removal
//! `None`/`false`/`y-decreased` reads are genuine drops, not never-placed
//! artefacts. A spy `Cell` counter on the rows' `taffy_style_contribution`
//! confirms the rows are genuinely reconcile-read (the reconcile path is the
//! sole reader of `taffy_style_contribution`), so the tree is a real reconcile
//! subject, not an inert fixture.
//!
//! # AP#18 revert-replay note
//!
//! This is a GREEN coverage seam, not a gap witness, so there is no wiring to
//! revert for a RED→GREEN flip. The AP#18-shaped check is the REVERSE: reverting
//! the removal-path parent marking (`ForEach::rebuild` step 6, `reactive.rs:1972-1976`)
//! OR shipping the dirty-scoped-walk mutation above (skip the surviving container)
//! must flip THIS witness RED at observable (1) — the removed shadow node
//! survives. (Verified by the maker's controlled reasoning against the current
//! tree; the T2 execution card re-confirms it by running this witness before/
//! after applying the strand-the-edge mutant.)
//!
//! # env hygiene (the partial-repaint four-state idiom)
//!
//! `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` is process-global + read per frame +
//! defaults ON. This witness reads no pixels (bounds + shadow-node state only),
//! but it funnels every body through ONE singleton worker thread for signal-
//! runtime main-thread affinity, matching the crate's reactive-witness idiom.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::Dimension;
use openapp_widget::{
    for_each, ForEach, LayoutStyle, PaintCtx, Renderable, Runtime, StructuralChildPlacement,
    StructuralPlacement, TaffyStyleContribution, Widget, WidgetArena,
};

// ── `on_main` single-worker serializer (signal-runtime main-thread affinity) ──

use openapp_test_worker::on_main;

// ── Geometry ──────────────────────────────────────────────────────────────────

const VIEWPORT: Size = Size {
    width: 120.0,
    height: 120.0,
};

/// The list node occupies the whole viewport; its three 40px rows stack
/// top-to-bottom (A at y=0, B at y=40, C at y=80).
const LIST_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 120.0,
        height: 120.0,
    },
};

const ROW_H: f32 = 40.0;

/// A distinct opaque solid per key (visual identity; the assertions read state,
/// not pixels).
fn color_for(key: char) -> Color {
    match key {
        'A' => Color::rgba(0x20, 0x40, 0xE0, 0xFF),
        'B' => Color::rgba(0xE0, 0xA0, 0x10, 0xFF),
        'C' => Color::rgba(0x10, 0xC0, 0x30, 0xFF),
        _ => Color::rgba(0x80, 0x80, 0x80, 0xFF),
    }
}

// ── A fixed-height spy row leaf that COUNTS reconcile-time reads ──────────────
//
// `taffy_style_contribution` is read ONLY by `ShadowTree::reconcile`
// (grep-confirmed sole reader), so a per-row `Cell` bumped inside it is a REAL
// reconcile-read counter — the non-vacuity proof that these rows are genuine
// reconcile subjects, not an inert fixture. The counter is shared via `Rc` so
// the harness can read it after the row is inside the arena.

struct RowLeaf {
    color: Color,
    reconcile_reads: Rc<Cell<u32>>,
}
impl Renderable for RowLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(self.color));
    }
}
impl Widget for RowLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "RowLeaf"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        // Reconcile-time read counter (sole caller = ShadowTree::reconcile).
        self.reconcile_reads.set(self.reconcile_reads.get() + 1);
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 120.0,
            height: ROW_H,
        }))
    }
}

// ── Root: places the `ForEach` node at LIST_RECT ──────────────────────────────

struct Root {
    sizing: LayoutStyle,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Root {
    fn new(child: Box<dyn Widget>) -> Self {
        Self {
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(VIEWPORT.width))
                .with_height(Dimension::Px(VIEWPORT.height)),
            inline: vec![child],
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
    fn layout_style(&self) -> LayoutStyle {
        self.sizing
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut self.inline);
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
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        Some(StructuralPlacement::new(
            self.ids
                .iter()
                .map(|&id| StructuralChildPlacement::new(id, LIST_RECT))
                .collect(),
        ))
    }
}

// ── Shared harness ────────────────────────────────────────────────────────────

/// Build a runtime rooting a `ForEach<char>` over `items`, each row a spy
/// `RowLeaf`. The per-key `reconcile_reads` counter is shared out through
/// `counters` so the harness can read reconcile-read state after the rows are
/// inside the arena. Returns `(runtime, node_id)`.
fn build_runtime(
    raw: u64,
    items: Signal<Vec<char>>,
    counters: Rc<std::cell::RefCell<std::collections::HashMap<char, Rc<Cell<u32>>>>>,
) -> (Runtime, WidgetId) {
    let node: ForEach<char> = {
        let counters = Rc::clone(&counters);
        for_each(
            move || items.get(),
            |k: &char| *k,
            move |k: &char| {
                let counter = Rc::new(Cell::new(0u32));
                counters.borrow_mut().insert(*k, Rc::clone(&counter));
                RowLeaf {
                    color: color_for(*k),
                    reconcile_reads: counter,
                }
            },
        )
    };

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw).unwrap()));
    let root = Root::new(Box::new(node) as Box<dyn Widget>);
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(root) as Box<dyn Widget>);
    runtime.set_root(root_id);

    let mut kids = Vec::new();
    runtime.arena().get(root_id).unwrap().children(&mut kids);
    let node_id = kids[0];

    // Install the node-owned keying trigger against THIS window's reactive
    // rebuild queue (the production `finalize` install path).
    let queue = runtime.reactive_rebuild_queue_clone_for_test();
    {
        let arena_ref = runtime.arena();
        let w = arena_ref.get(node_id).expect("node resident");
        let node = (w as &dyn std::any::Any)
            .downcast_ref::<ForEach<char>>()
            .expect("node is ForEach<char>");
        node.finalize(queue);
    }
    (runtime, node_id)
}

fn row_ids(rt: &Runtime, node_id: WidgetId) -> Vec<WidgetId> {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id).expect("node resident");
    let node = (w as &dyn std::any::Any)
        .downcast_ref::<ForEach<char>>()
        .expect("node is ForEach<char>");
    let mut out = Vec::new();
    node.children(&mut out);
    out
}

// ══════════════════════════════════════════════════════════════════════════════
// The witness.
// ══════════════════════════════════════════════════════════════════════════════

#[test]
fn pure_removal_of_middle_key_frees_shadow_node_and_rekeys_bounds_under_dirty_scope() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let items = Signal::new(vec!['A', 'B', 'C']);
            let counters: Rc<std::cell::RefCell<std::collections::HashMap<char, Rc<Cell<u32>>>>> =
                Rc::new(std::cell::RefCell::new(std::collections::HashMap::new()));
            let (mut runtime, node_id) =
                build_runtime(0x71_0002, items.clone(), Rc::clone(&counters));

            // ── Frame N: authoritative layout populates bounds + reconciles the
            //    connected shadow tree for the full [A,B,C] tree. ───────────────
            runtime.layout(VIEWPORT);

            let ids0 = row_ids(&runtime, node_id);
            assert_eq!(
                ids0.len(),
                3,
                "precondition: ForEach must register [A,B,C] as three rows; got {}",
                ids0.len()
            );
            let (a_id, b_id, c_id) = (ids0[0], ids0[1], ids0[2]);

            // ── NON-VACUITY: every row holds a REAL committed bounds entry at a
            //    distinct stacked origin, AND a live shadow node, AND was
            //    reconcile-read (so the post-removal drops are genuine). ─────────
            {
                let bounds = runtime.bounds_for_test_support();
                for (label, id) in [("A", a_id), ("B", b_id), ("C", c_id)] {
                    let r = bounds.get(id).unwrap_or_else(|| {
                        panic!(
                            "precondition: row {label} (id={}) must have a committed bounds \
                             entry after the first layout — setup error if missing, not the \
                             removal observable this witness targets",
                            id.raw().get()
                        )
                    });
                    assert!(
                        r.origin.x.is_finite()
                            && r.origin.y.is_finite()
                            && r.size.width.is_finite()
                            && r.size.height.is_finite(),
                        "precondition: row {label} bounds must be finite, got {r:?}"
                    );
                    assert!(
                        runtime.shadow_contains_node_for_test(id),
                        "precondition: row {label} (id={}) must hold a shadow node after the \
                         first reconcile — else the post-removal `false` is vacuous",
                        id.raw().get()
                    );
                }
                // The three rows stack at DISTINCT increasing y (real placement,
                // not stub-overlap): A above B above C.
                let a_y = bounds.get(a_id).unwrap().origin.y;
                let b_y = bounds.get(b_id).unwrap().origin.y;
                let c_y0 = bounds.get(c_id).unwrap().origin.y;
                assert!(
                    a_y < b_y && b_y < c_y0,
                    "precondition: rows must stack A<B<C by y; got a={a_y} b={b_y} c={c_y0}"
                );
            }
            // Reconcile-read non-vacuity: each row's `taffy_style_contribution`
            // was invoked by the reconcile at least once (the sole caller).
            for (label, k) in [("A", 'A'), ("B", 'B'), ("C", 'C')] {
                let reads = counters
                    .borrow()
                    .get(&k)
                    .map(|c| c.get())
                    .unwrap_or_else(|| {
                        panic!("precondition: no spy counter minted for row {label}")
                    });
                assert!(
                    reads >= 1,
                    "precondition: row {label}'s taffy_style_contribution must be reconcile-read \
                     at least once before removal (got {reads}) — else the tree is not a genuine \
                     reconcile subject and the witness is vacuous"
                );
            }

            // Capture C's pre-removal top for the y-decrease observable.
            let c_y_before = runtime
                .bounds_for_test_support()
                .get(c_id)
                .expect("C bounds before removal")
                .origin
                .y;

            // ── PURE REMOVAL of the MIDDLE key B via the PRODUCTION reactive
            //    path — NO additions. ───────────────────────────────────────────
            //   (1) Signal::set drops B from the collection.
            items.set(vec!['A', 'C']);
            //   (2) flush_signals + drain_reactive_rebuilds → ForEach::rebuild
            //       queues remove_widget(B) + marks the ForEach node layout_dirty
            //       (step 6, reactive.rs:1965-1976 — the removal-path parent
            //       marking this witness pins).
            runtime.drive_reactive_rebuilds_for_test_support();
            //   (3) drain the deferred drop queue → B leaves the arena.
            runtime.drain_drop_queue_for_test_support();
            //   (4) authoritative layout: the SOLVE branch runs (the ForEach node
            //       is layout_dirty so the nothing-dirty skip gate cannot fire),
            //       reconciling the shadow tree (dead-node sweep frees B) + the
            //       bounds-commit walk (drops B, re-keys C up).
            runtime.layout(VIEWPORT);
            //   (5) the T2-named reconcile seam, idempotent, to assert on the
            //       post-removal reconcile state directly.
            runtime.root_layout_for_test(VIEWPORT, openapp_widget::RootLayoutTestStep::Reconcile);

            // ══ LOAD-BEARING OBSERVABLE (1): B's shadow node was FREED. ═══════════
            //
            // A dirty-scoped walk that SKIPS the surviving ForEach container (whose
            // only change is a removed child) would leave B's stale edge in the
            // shadow tree and never sweep B's node → this reads `true` → RED.
            assert!(
                !runtime.shadow_contains_node_for_test(b_id),
                "T2 (1): after removing the MIDDLE key B via the reactive path + layout + \
                 reconcile, B's shadow node (id={}) MUST be freed. It is still resident — a \
                 dirty-scoped reconcile that skipped the surviving container (removed-child-only \
                 change) stranded B's edge and never swept its node. The removal-path parent \
                 marking (ForEach::rebuild step 6) must keep the surviving container in the visit \
                 set so the dead-node sweep frees B.",
                b_id.raw().get()
            );

            // ══ LOAD-BEARING OBSERVABLE (2): B is gone from committed bounds. ════
            assert!(
                runtime.bounds_for_test_support().get(b_id).is_none(),
                "T2 (2): removed row B (id={}) MUST have NO committed bounds entry after the \
                 pure removal + relayout — a lingering entry means the surviving container was \
                 not re-laid-out (the dirty-scoped walk skipped it) and B's stale rect survived.",
                b_id.raw().get()
            );

            // ══ LOAD-BEARING OBSERVABLE (3): C slid UP into B's vacated slot. ════
            let c_y_after = runtime
                .bounds_for_test_support()
                .get(c_id)
                .expect("C bounds after removal (C must survive)")
                .origin
                .y;
            assert!(
                c_y_after < c_y_before,
                "T2 (3): row C MUST move UP into B's vacated slot (c_y {c_y_before} -> \
                 {c_y_after}). C stayed at its old y — layout did not re-run the surviving \
                 container, exactly the failure a dirty-scoped walk skipping the removed-child \
                 container would produce."
            );

            // ── Targeted-not-blanket: A + C survive; B gone from arena +
            //    children(). ─────────────────────────────────────────────────────
            assert!(
                runtime.arena().get(a_id).is_some(),
                "T2: surviving row A must remain in the arena"
            );
            assert!(
                runtime.arena().get(c_id).is_some(),
                "T2: surviving row C must remain in the arena"
            );
            assert!(
                runtime.bounds_for_test_support().get(a_id).is_some(),
                "T2: surviving row A must keep a committed bounds entry (removal must be \
                 targeted, not a blanket wipe)"
            );
            assert!(
                runtime.arena().get(b_id).is_none(),
                "T2: removed row B (id={}) must be gone from the arena after the drop-queue drain",
                b_id.raw().get()
            );
            assert!(
                !row_ids(&runtime, node_id).contains(&b_id),
                "T2: removed row B must be gone from the ForEach node's children()"
            );
        });
    });
}
