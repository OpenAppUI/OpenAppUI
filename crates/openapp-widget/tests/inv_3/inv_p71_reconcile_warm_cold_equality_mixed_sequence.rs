//! Phase 7.1 **T2 — dirty-scoped reconcile** — GREEN-SEAM defensive gate (a):
//! warm/cold layout equality across a randomized mixed edit sequence.
//!
//! ╔═══════════════════════════════════════════════════════════════════╗
//! ║ GREEN SEAM (is_red = false) — EXPECTED TO PASS today AND after     ║
//! ║ phase7.1 T2 (cards p7-1-10 / p7-1-11, the dirty-scoped-reconcile   ║
//! ║ transparency gate). This is the ruling-3 defensive-trio member (a) ║
//! ║ (the warm/cold equality gate) for T2. It is a COVERAGE-shaped      ║
//! ║ witness, not an INTENTIONAL RED: a clean behavioral RED is         ║
//! ║ infeasible here because the O(tree) reconcile that ships today     ║
//! ║ ALREADY produces correct geometry (it just visits every node),     ║
//! ║ so warm == cold holds BEFORE the optimization lands too. Its job   ║
//! ║ is to STAY GREEN across the reconcile-walk becoming dirty-driven   ║
//! ║ and to go RED the instant that dirty-scoped walk strands a stale   ║
//! ║ style/edge or skips a needed re-visit.                             ║
//! ║ DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken `to_bits`         ║
//! ║ equality to an approximate compare. DO NOT replace the COLD        ║
//! ║ fresh-runtime oracle with a same-runtime re-pass (that would let   ║
//! ║ a future nothing-dirty skip gate vacuate the property).            ║
//! ║ Registry: docs/build/phase7.1/INDEX.md (T2).                       ║
//! ╚═══════════════════════════════════════════════════════════════════╝
//!
//! # Why a GREEN seam and not an INTENTIONAL RED
//!
//! T2 makes `ShadowTree::reconcile` (`crates/openapp-widget/src/shadow.rs:287`)
//! dirty-driven instead of O(tree)-per-pass. Today the reconcile does a full
//! pre-order topology snapshot from the window root
//! (`shadow.rs:324-355`, no dirty short-circuit — the only `continue` is the
//! stale-arena-slot tolerance at `:343`), clears + re-derives its three
//! pre-scan sets wholesale each pass (`scroll_content_roots` /
//! `natural_measure_bodies` / `structural_placement_containers`,
//! `shadow.rs:304-317`), and re-reads every node's `taffy_style_contribution`
//! + `measure_context` — CORRECTLY, just expensively. Because the current
//! walk is exhaustive, the WARM geometry it commits already matches a COLD
//! from-scratch solve; the property is GREEN on `b9313ab4d`. There is no
//! keystroke, signal write, or tree edit at HEAD that makes warm ≠ cold, so
//! there is no honest behavioral RED to author (workflow "Coverage
//! allowance": set `is_red = false`, gate on a mutation-resistant GREEN
//! seam). The perf-shaped RED for T2 — a spy widget outside the dirty spine
//! recording ZERO reconcile-time reads once the walk is dirty-scoped — is a
//! SEPARATE witness (the T2 reconcile-visit-count witness); THIS file is the
//! ruling-3 (a) correctness backstop that must survive that optimization.
//!
//! # The property (band-aid-immune, vacuity-immune)
//!
//! A **WARM** runtime is built ONCE and driven through a randomized
//! (proptest) sequence of edits — same-size resizes, size-CHANGING resizes,
//! row INSERTS, and row REMOVALS — each applied through the REAL production
//! reactive path (`Signal::set` → `flush_signals` → `drain_reactive_rebuilds`
//! for the keyed `for_each` diff → `drain_drop_queue` for removals) and each
//! followed by a real `Runtime::layout(viewport)` pass. A **COLD** fresh
//! runtime is then built directly at the sequence's FINAL state (final key
//! set + final per-row sizes) and solved ONCE. Their committed
//! `WidgetBounds` must be **bit-equal** (`f32::to_bits` on all four rect
//! fields, `rect_bits_equal`) at every corresponding node:
//!
//! ```text
//!   warm_final[node_i].{x,y,w,h}.to_bits() == cold[node_i].{x,y,w,h}.to_bits()
//! ```
//!
//! The COLD side genuinely computes by construction (a fresh runtime has
//! nothing cached and no incremental state), so **no present or future skip
//! gate can vacuate the oracle**. Correspondence is BY STRUCTURE, not by raw
//! `WidgetId`: inserts/removals make the warm arena's id allocation diverge
//! from the cold arena's, so the walk keys each node by its DFS position +
//! `type_name` + (for rows) its stable `for_each` key. The keyed `for_each`
//! diff enumerates surviving rows in `live_keys` (= item-Vec) order in BOTH
//! runtimes, so ordinal position ⇒ same key ⇒ a legitimate compare.
//!
//! # Why it survives dirty-scoped reconcile (greenability trace)
//!
//! Under a dirty-driven reconcile the warm side visits only the layout-dirty
//! widgets + the subtrees a visit requires; clean subtrees keep their prior
//! taffy style / node context / children wiring and are served from the
//! change-guarded taffy solve. IF the dirty walk is correct, every warm edit
//! still converges to the same geometry the exhaustive walk would compute —
//! which the COLD oracle independently confirms. So the seam stays GREEN
//! exactly when the optimization is transparent.
//!
//! # Mutation that flips it RED (documented, ruling 3 (a) failure mode)
//!
//! **Skip a dirty container subtree re-visit.** A dirty CONTAINER may have
//! changed placements / full-bleed / grid tracks that its CLEAN children read
//! via `parent_of` (`shadow.rs:585/607/628`); a dirty-scoped reconcile that
//! visits the dirty container but NOT its children (or that strands a stale
//! pre-scan-set entry / a stale `taffy::Style` / a stale children edge for a
//! subtree it wrongly deems clean) serves WRONG warm geometry while the COLD
//! fresh runtime computes the CORRECT geometry ⇒ `to_bits` divergence ⇒ RED
//! at the load-bearing bit-compare. Concretely, in this fixture a REMOVAL
//! that fails to re-visit the `for_each` container's surviving-row edges, or
//! an INSERT whose new row's style is never stamped because the container's
//! subtree was pruned, leaves a surviving row at a stale `y` (or the new row
//! at `Size::ZERO`) — the exact stranded-edge / skipped-re-visit class this
//! gate exists to catch.
//!
//! # AP#18 revert-replay (armed by construction for the optimization)
//!
//! Once T2 lands, reverting the "re-visit a dirty container's whole subtree"
//! clause of the dirty-scoped walk (i.e. re-introducing the stranded-edge
//! mutation above) makes the warm side serve stale row geometry while the
//! cold oracle stays correct ⇒ this seam goes RED. That is the revert-replay
//! signal a coverage seam owes in lieu of a behavioral RED-on-HEAD.
//!
//! # Seam hygiene
//!
//! - Rects via `Runtime::bounds_for_test_support().get(id)` (the canonical
//!   accessor; never `bounds_snapshot_for_test`).
//! - Reactive rebuilds via `Runtime::drive_reactive_rebuilds_for_test_support`
//!   (`flush_signals` + `drain_reactive_rebuilds`, the exact Step-4/5 pair
//!   `tick` runs) then `drain_drop_queue_for_test_support` for removals —
//!   NO paint pass is required, keeping the driver focused on the layout
//!   pipeline the reconcile feeds.
//! - The whole run executes on ONE singleton worker thread (`on_main`): the
//!   `Runtime` + `SignalRuntime` are `!Send` main-thread-affine.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::Dimension;
use openapp_widget::{
    for_each, ForEach, LayoutStyle, PaintCtx, Renderable, Runtime, TaffyStyleContribution, Widget,
    WidgetArena,
};
use proptest::prelude::*;

// ── Singleton main-thread worker (Runtime + SignalRuntime are !Send) ──────────

use openapp_test_worker::on_main;

// ── Bit-pattern equality on all four rect fields (reused from inv_p415) ───────

fn rect_bits_equal(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0].to_bits() == b[0].to_bits()
        && a[1].to_bits() == b[1].to_bits()
        && a[2].to_bits() == b[2].to_bits()
        && a[3].to_bits() == b[3].to_bits()
}

const VIEWPORT: Size = Size {
    width: 320.0,
    height: 900.0,
};

/// The universe of stable row keys. Every key that can appear in the item
/// sequence pre-owns a size `Signal<f32>` in the shared pool, so the ONE
/// `for_each` `view` closure can build a row for ANY key (an INSERT of a
/// previously-absent key finds its signal). Bounded so trees stay small and
/// solves stay cheap.
const KEY_UNIVERSE: &[u32] = &[1, 2, 3, 4, 5, 6];

/// A PINNED key that is always present in the initial list and is never a
/// Remove target — so at least one row always survives the program. This
/// keeps every run exercising the real row-layout path (the non-vacuity
/// floor) instead of degenerating to an empty list. `ResizeSame` /
/// `ResizeChange` may still touch it (a resize of the sole survivor after a
/// mass removal is a legitimate stranded-edge regime for T2).
const PINNED_KEY: u32 = 1;

/// The keys eligible for Insert/Remove (everything except the pinned key).
const EDITABLE_KEYS: &[u32] = &[2, 3, 4, 5, 6];

/// Fixed lower/upper bounds on a row's side length (px). Same-size and
/// size-changing edits both stay inside this band; the band × the row count
/// stays under the viewport height so rows never overflow (which would make
/// warm/cold trivially agree at a clamped extreme).
const SIDE_MIN: f32 = 20.0;
const SIDE_MAX: f32 = 90.0;

// ── A leaf whose intrinsic size tracks a `Signal<f32>` ────────────────────────
//
// The signal is read BOTH in `taffy_style_contribution` (the reconcile-time
// intrinsic source — re-read every pass, so the stamped `IntrinsicLeaf`
// tracks the CURRENT value in both worlds) AND in `Renderable::layout` (the
// measure body), mirroring the P4.15 `WarmColdSignalLeaf`. A `Signal::set`
// on this leaf's side registers the `LayoutAffecting` edge and marks exactly
// this leaf `layout_dirty` on `flush_signals` — the production dirty input a
// dirty-scoped reconcile keys off.

struct SizedRow {
    side: Signal<f32>,
}
impl Renderable for SizedRow {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for SizedRow {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "SizedRow"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        let s = self.side.get();
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: s,
            height: s,
        }))
    }
}

// ── Fixed-size root that hosts the `for_each` list node ────────────────────────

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
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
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
}

// ── Randomized edit sequence ──────────────────────────────────────────────────

/// One edit applied to the WARM runtime (all four T2-relevant classes).
#[derive(Clone, Debug)]
enum Edit {
    /// Set an existing key's side to the SAME value it already holds (the
    /// no-op-geometry edit — still a real `Signal::set` + flush + layout).
    ResizeSame(u32),
    /// Set an existing key's side to a DIFFERENT value (a size-changing edit).
    ResizeChange { key: u32, side: f32 },
    /// Insert `key` at position `pos` in the item sequence (a row insert).
    Insert { key: u32, pos: usize },
    /// Remove `key` from the item sequence (a row removal).
    Remove(u32),
}

fn edit_strategy() -> impl Strategy<Value = Edit> {
    prop_oneof![
        // ResizeSame/Change may touch ANY key (incl. the pinned survivor).
        prop::sample::select(KEY_UNIVERSE).prop_map(Edit::ResizeSame),
        (
            prop::sample::select(KEY_UNIVERSE),
            SIDE_MIN..SIDE_MAX,
            0usize..1000,
        )
            .prop_map(|(key, side, _)| Edit::ResizeChange { key, side }),
        // Insert/Remove target only the EDITABLE keys — the pinned key stays.
        (prop::sample::select(EDITABLE_KEYS), 0usize..8)
            .prop_map(|(key, pos)| Edit::Insert { key, pos }),
        prop::sample::select(EDITABLE_KEYS).prop_map(Edit::Remove),
    ]
}

/// Initial item sequence (a non-trivial multi-row list) + the edit program.
/// The pinned key is ALWAYS prepended, so the deduped starting list — and,
/// since the pinned key is never a Remove target, the FINAL list — always has
/// >= 1 row.
fn program_strategy() -> impl Strategy<Value = (Vec<u32>, Vec<Edit>)> {
    (
        // A 1..=3-key random prefix drawn from the editable keys; the pinned
        // key is prepended in `run_leg` (so the survivor is guaranteed).
        prop::collection::vec(prop::sample::select(EDITABLE_KEYS), 1..=3),
        prop::collection::vec(edit_strategy(), 1..=14),
    )
}

/// Dedup a key sequence keep-first (matches `for_each`'s keep-first dedup so
/// the item Vec we hand it never trips the duplicate-key debug assert).
fn dedup_keep_first(mut keys: Vec<u32>) -> Vec<u32> {
    let mut seen = std::collections::HashSet::new();
    keys.retain(|k| seen.insert(*k));
    keys
}

/// Build a runtime whose root hosts a `for_each` over `items`, keyed by the
/// row's stable `u32` key, with each row's side driven by the shared `pool`
/// signal for that key. Returns `(runtime, node_id)`.
fn build_runtime(
    raw: u64,
    items: Signal<Vec<u32>>,
    pool: Rc<BTreeMap<u32, Signal<f32>>>,
) -> (Runtime, WidgetId) {
    let view_pool = Rc::clone(&pool);
    let node: ForEach<u32> = for_each(
        move || items.get(),
        |k: &u32| *k,
        move |k: &u32| SizedRow {
            side: view_pool
                .get(k)
                .expect("every reachable key pre-owns a pool signal")
                .clone(),
        },
    );

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw).unwrap()));
    let root = Root::new(Box::new(node) as Box<dyn Widget>);
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(root) as Box<dyn Widget>);
    runtime.set_root(root_id);

    let mut kids = Vec::new();
    runtime.arena().get(root_id).unwrap().children(&mut kids);
    let node_id = kids[0];

    let queue = runtime.reactive_rebuild_queue_clone_for_test();
    {
        let arena_ref = runtime.arena();
        let w = arena_ref.get(node_id).expect("node resident");
        let node = (w as &dyn std::any::Any)
            .downcast_ref::<ForEach<u32>>()
            .expect("node is ForEach<u32>");
        node.finalize(queue);
    }
    (runtime, node_id)
}

/// A structural node record: (DFS-position-path, `type_name`, rect) — the
/// runtime-id-INDEPENDENT identity used to correspond warm-final vs cold.
#[derive(Debug, Clone)]
struct Node {
    /// The DFS child-index path from the root (e.g. `[0, 2]` = root's child 0's
    /// child 2). Runtime-id-independent, so warm/cold with divergent arena ids
    /// still correspond.
    path: Vec<usize>,
    type_name: String,
    rect: Option<[f32; 4]>,
}

/// Pre-order structural walk from `root`, recording each node's DFS path,
/// `type_name`, and committed rect. `for_each` rows enumerate in `live_keys`
/// (item-Vec) order, so the same edit program yields the same path→row
/// correspondence in warm-final and cold.
fn walk(runtime: &Runtime, root: WidgetId) -> Vec<Node> {
    let arena = runtime.arena();
    let bounds = runtime.bounds_for_test_support();
    let mut out: Vec<Node> = Vec::new();

    fn recurse(
        arena: &WidgetArena,
        bounds: &openapp_widget::test_support::WidgetBounds,
        id: WidgetId,
        path: Vec<usize>,
        out: &mut Vec<Node>,
    ) {
        let Some(w) = arena.get(id) else { return };
        let rect = bounds
            .get(id)
            .map(|r| [r.origin.x, r.origin.y, r.size.width, r.size.height]);
        out.push(Node {
            path: path.clone(),
            type_name: w.type_name().to_string(),
            rect,
        });
        let mut kids: Vec<WidgetId> = Vec::new();
        w.children(&mut kids);
        for (i, k) in kids.into_iter().enumerate() {
            let mut child_path = path.clone();
            child_path.push(i);
            recurse(arena, bounds, k, child_path, out);
        }
    }

    recurse(&arena, bounds, root, Vec::new(), &mut out);
    out
}

/// Apply the edit program to a WARM runtime, driving each edit through the
/// REAL production reactive path + a real layout pass. Returns the final
/// item sequence, the final per-key sizes (for the cold oracle), and the
/// warm-final structural walk.
struct WarmResult {
    final_items: Vec<u32>,
    final_sides: BTreeMap<u32, f32>,
    walk: Vec<Node>,
}

fn run_warm(
    initial: Vec<u32>,
    program: Vec<Edit>,
    pool: Rc<BTreeMap<u32, Signal<f32>>>,
) -> WarmResult {
    let items = Signal::new(initial.clone());
    let (mut runtime, node_id) = build_runtime(0x7100_1000, items.clone(), Rc::clone(&pool));

    // Pass 1 — first solve.
    runtime.layout(VIEWPORT);

    let mut seq: Vec<u32> = initial;

    for edit in program {
        match edit {
            Edit::ResizeSame(key) => {
                // Re-set the SAME value (a real write; geometry unchanged).
                if let Some(sig) = pool.get(&key) {
                    let cur = sig.peek();
                    sig.set(cur);
                }
            }
            Edit::ResizeChange { key, side } => {
                if let Some(sig) = pool.get(&key) {
                    sig.set(side);
                }
            }
            Edit::Insert { key, pos } => {
                if !seq.contains(&key) {
                    let pos = pos.min(seq.len());
                    seq.insert(pos, key);
                    items.set(seq.clone());
                }
            }
            Edit::Remove(key) => {
                if let Some(idx) = seq.iter().position(|k| *k == key) {
                    seq.remove(idx);
                    items.set(seq.clone());
                }
            }
        }
        // Production Step-4/5: signal flush + keyed `for_each` diff, then the
        // deferred drop of removed rows, then a real layout pass — the exact
        // pipeline the reconcile feeds.
        runtime.drive_reactive_rebuilds_for_test_support();
        runtime.drain_drop_queue_for_test_support();
        runtime.layout(VIEWPORT);
    }
    // One extra drain+layout to fully settle any deferred teardown.
    runtime.drain_drop_queue_for_test_support();
    runtime.layout(VIEWPORT);

    // Read the settled final item order off the live `for_each` node (its
    // `children()` are in `live_keys` order — the cold oracle must be built
    // with the SAME order to correspond structurally).
    // The settled final item order == the deduped surviving `seq` (the
    // `for_each` keep-first dedup mirrors `dedup_keep_first`), which is also
    // the order `for_each::children()` enumerates. The cold oracle is built
    // with THIS order so the two trees correspond structurally.
    let final_items = dedup_keep_first(seq.clone());
    // Sanity: the settled row count equals the deduped seq length.
    {
        let arena_ref = runtime.arena();
        let w = arena_ref.get(node_id).expect("node resident");
        let node = (w as &dyn std::any::Any)
            .downcast_ref::<ForEach<u32>>()
            .expect("node is ForEach<u32>");
        let mut rows = Vec::new();
        node.children(&mut rows);
        assert_eq!(
            rows.len(),
            final_items.len(),
            "warm row count ({}) must equal the deduped final key sequence ({})",
            rows.len(),
            final_items.len()
        );
    }

    let final_sides: BTreeMap<u32, f32> = pool.iter().map(|(k, sig)| (*k, sig.peek())).collect();

    let root = runtime.root().expect("root set");
    let walk = walk(&runtime, root);

    WarmResult {
        final_items,
        final_sides,
        walk,
    }
}

/// Build a COLD fresh runtime directly at `(final_items, final_sides)` and
/// solve ONCE. The fresh runtime has nothing cached / no incremental state,
/// so this is the transparent oracle.
fn run_cold(final_items: Vec<u32>, final_sides: &BTreeMap<u32, f32>) -> Vec<Node> {
    // Fresh signal pool at the final values.
    let pool: Rc<BTreeMap<u32, Signal<f32>>> = Rc::new(
        KEY_UNIVERSE
            .iter()
            .map(|k| {
                let v = *final_sides.get(k).unwrap_or(&SIDE_MIN);
                (*k, Signal::new(v))
            })
            .collect(),
    );
    let items = Signal::new(final_items);
    let (mut runtime, _node_id) = build_runtime(0x7100_2000, items, pool);
    runtime.layout(VIEWPORT);
    let root = runtime.root().expect("root set");
    walk(&runtime, root)
}

/// The load-bearing comparison: warm-final structural walk == cold walk,
/// bit-for-bit, by DFS path + `type_name`.
fn assert_warm_equals_cold(warm: &[Node], cold: &[Node], leg: &str) -> Result<(), String> {
    macro_rules! ensure {
        ($cond:expr, $($msg:tt)+) => {
            if !$cond { return Err(format!($($msg)+)); }
        };
    }

    // ── NON-VACUITY: identical structure (same node count + same DFS
    //    path/type sequence). An id-independent structural skew would let a
    //    zip pass vacuously. ────────────────────────────────────────────
    ensure!(
        warm.len() == cold.len(),
        "[{leg}] STRUCTURAL SKEW: warm walked {} nodes, cold {} — the same edit \
         program must produce structurally identical trees.\n  warm={:?}\n  cold={:?}",
        warm.len(),
        cold.len(),
        warm.iter()
            .map(|n| (&n.path, &n.type_name))
            .collect::<Vec<_>>(),
        cold.iter()
            .map(|n| (&n.path, &n.type_name))
            .collect::<Vec<_>>()
    );

    // ── NON-VACUITY: a populated tree with real rows. Root + `for_each`
    //    node + at least one row ⇒ >= 3 nodes. ─────────────────────────
    ensure!(
        warm.len() >= 3,
        "[{leg}] NON-VACUITY: only {} nodes compared (need >= 3: Root + ForEach + \
         >= 1 row) — the equality law would be near-vacuous.",
        warm.len()
    );

    // ── LOAD-BEARING: bit-equal geometry at every corresponding node. ──
    for (i, (w, c)) in warm.iter().zip(cold.iter()).enumerate() {
        ensure!(
            w.path == c.path && w.type_name == c.type_name,
            "[{leg}] STRUCTURAL CORRESPONDENCE BROKEN at index {i}: warm is \
             `{}`@{:?} but cold is `{}`@{:?}.",
            w.type_name,
            w.path,
            c.type_name,
            c.path
        );
        let wr = w.rect.ok_or_else(|| {
            format!(
                "[{leg}] `{}`@{:?} has NO committed rect after the WARM sequence — a \
                 dirty-scoped reconcile that pruned this subtree's re-visit stranded it \
                 (never committed bounds). The full O(tree) reconcile always commits it.",
                w.type_name, w.path
            )
        })?;
        let cr = c.rect.ok_or_else(|| {
            format!(
                "[{leg}] HARNESS PREMISE BROKEN: cold `{}`@{:?} has no rect.",
                c.type_name, c.path
            )
        })?;
        ensure!(
            wr.iter().all(|v| v.is_finite()) && cr.iter().all(|v| v.is_finite()),
            "[{leg}] non-finite rect at `{}`@{:?}: warm={wr:?} cold={cr:?}.",
            w.type_name,
            w.path
        );
        ensure!(
            rect_bits_equal(wr, cr),
            "[{leg}] T2 WARM/COLD EQUALITY VIOLATION: `{}`@{:?} differs BIT-PATTERN \
             between the WARM edit sequence and the COLD fresh-runtime oracle built at \
             the identical FINAL state.\n  warm = {wr:?}\n  cold = {cr:?}\n\
             A dirty-scoped reconcile stranded a stale style/edge or skipped a needed \
             container-subtree re-visit, serving stale warm geometry while the cold tree \
             computed correctly (ruling-3 (a) failure mode). Fix the dirty-scoped walk — \
             do NOT weaken this to an approximate compare, do NOT replace the cold oracle \
             with a same-runtime re-pass.",
            w.type_name,
            w.path
        );
    }
    Ok(())
}

// ── Deterministic fixed leg (pins a regression without a proptest seed) ──────

/// A hand-built program touching all four edit classes in one run. The
/// initial list is `[1(pinned), 2, 3]` (the pin is prepended by `run_leg`, so
/// the caller passes `[2, 3]`): resize-change 2, insert 4, remove 2,
/// resize-same 3, insert 5, remove 4, resize-change 5. Exercises
/// surviving-row displacement after insert/remove (the stranded-edge class)
/// plus a same-size no-op edit interleaved. Key 1 stays pinned throughout so
/// the pinned row is displaced by every edit above it.
fn fixed_program() -> (Vec<u32>, Vec<Edit>) {
    (
        vec![2, 3],
        vec![
            Edit::ResizeChange { key: 2, side: 75.0 },
            Edit::Insert { key: 4, pos: 1 },
            Edit::Remove(2),
            Edit::ResizeSame(3),
            Edit::Insert { key: 5, pos: 0 },
            Edit::Remove(4),
            Edit::ResizeChange { key: 5, side: 33.0 },
        ],
    )
}

fn run_leg(initial: Vec<u32>, program: Vec<Edit>, leg: &'static str) -> Result<(), String> {
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(move || {
            // Shared pool: one size signal per universe key (seeded across the band).
            let pool: Rc<BTreeMap<u32, Signal<f32>>> = Rc::new(
                KEY_UNIVERSE
                    .iter()
                    .enumerate()
                    .map(|(i, k)| {
                        let seed = SIDE_MIN + (i as f32) * 11.0;
                        (*k, Signal::new(seed))
                    })
                    .collect(),
            );
            // Prepend the pinned survivor so the deduped initial list (and,
            // since the pinned key is never removed, the final list) always
            // has >= 1 row.
            let mut with_pin = vec![PINNED_KEY];
            with_pin.extend(initial);
            let warm = run_warm(dedup_keep_first(with_pin), program, Rc::clone(&pool));
            let cold = run_cold(warm.final_items.clone(), &warm.final_sides);
            assert_warm_equals_cold(&warm.walk, &cold, leg)
        })
    })
}

#[test]
fn warm_mixed_sequence_equals_cold_fixed_program() {
    let (initial, program) = fixed_program();
    if let Err(msg) = run_leg(initial, program, "fixed") {
        panic!("{msg}");
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 40,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// T2 (a) — generative: an arbitrary mixed edit program over a random
    /// starting list; the WARM incremental result must bit-equal the COLD
    /// fresh-runtime oracle at the final state.
    #[test]
    fn warm_mixed_sequence_equals_cold((initial, program) in program_strategy()) {
        if let Err(msg) = run_leg(initial, program, "proptest") {
            return Err(TestCaseError::fail(msg));
        }
    }
}
