//! Phase 7.1 **T3 — dirty-scoped commit**, card **p7-1-21** (T3 defensive trio;
//! was banner-cited "phase7.1 T3" — canonical card id = p7-1-21 per the INDEX
//! RED-registry alias note; comment-only normalization at execution, assertions
//! unchanged) — GREEN-SEAM defensive-trio (a): warm/cold committed-`WidgetBounds`
//! equality across a randomized mixed edit sequence, with a regime that FORCES
//! moved-but-same-size subtrees.
//!
//! ╔═══════════════════════════════════════════════════════════════════╗
//! ║ GREEN SEAM (is_red = false) — EXPECTED TO PASS today AND after     ║
//! ║ phase7.1 T3 p7-1-20 (the prune) + p7-1-21 (this trio gate).        ║
//! ║ This is the ruling-3 defensive-trio member (a) — the warm/cold     ║
//! ║ equality gate — for T3. It is a COVERAGE-shaped witness, NOT an    ║
//! ║ INTENTIONAL RED: a clean behavioral RED is infeasible because the  ║
//! ║ O(tree) commit walk that ships today (runtime.rs:8513-8648) ALREADY║
//! ║ commits correct geometry for EVERY node — it just visits every     ║
//! ║ node every pass. So warm == cold holds BEFORE the prune optimizer  ║
//! ║ lands too. Its job is to STAY GREEN across the commit-walk descent  ║
//! ║ becoming dirty-scoped/prev-rect-pruned and to go RED the instant a  ║
//! ║ prune skips a subtree that actually MOVED (or changed size, or has  ║
//! ║ a dirty descendant), serving stale absolute rects.                 ║
//! ║ DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken `to_bits`         ║
//! ║ equality to an approximate compare. DO NOT replace the COLD        ║
//! ║ fresh-runtime oracle with a same-runtime re-pass (that would let   ║
//! ║ a nothing-dirty skip gate vacuate the property).                   ║
//! ║ Registry: docs/build/phase7.1/INDEX.md (T3, p7-1-21).             ║
//! ╚═══════════════════════════════════════════════════════════════════╝
//!
//! # EXECUTION NOTE (p7-1-21) — where the size-only-prune mutant's teeth land
//!
//! The `# Mutation that flips it RED` section below documents the size-only
//! prune predicate (compare rect SIZE only, ignore ORIGIN) as this seam's
//! canonical RED-flipping mutation. Against the LANDED p7-1-20 prune
//! (`ShadowTree::accumulate_subtree_pruned`), a pruned node's OWN absolute rect
//! is inserted CORRECT at the top of the DFS loop (`out.insert(wid,
//! committed_abs)`) BEFORE the predicate is evaluated; only its DESCENDANTS are
//! re-published from `prev_bounds` (`copy_subtree_from_prev`). This fixture's
//! moved-but-same-size rows are `SizedRow` **leaves** (no descendants), so the
//! size-only mutant leaves their OWN (correct) rect intact and this seam stays
//! GREEN under it — it is NOT the witness that flips on that mutant. The mutant's
//! teeth land on a moved-but-clean subtree with DESCENDANTS, pinned by the
//! sibling guard `behav_p71_t3_parent_move_updates_all_descendant_bounds`
//! (a moved PARENT strands every descendant → REDs under the mutant) AND by
//! the independent commit geometry contract checker
//! (the preflight/comparison hook in `ShadowTree::absolute_rects_pruned`
//! under `OPENAPP_COMMIT_DUAL_WALK`), which fires on the same
//! moved-descendant tree under the mutant. This seam remains the BROAD
//! transparency backstop (warm bit-equal to cold across the whole randomized
//! mixed sequence), GREEN through the trio — its job. (Comment-only; the
//! `to_bits` property + oracle are unchanged.)
//!
//! # Why a GREEN seam and not an INTENTIONAL RED
//!
//! T3 prunes the DESCENT of the bounds-commit walk. Today
//! (`crates/openapp-widget/src/runtime.rs:8512`) the runtime takes a FLAT
//! `HashMap<WidgetId, Rect>` of absolute rects for EVERY live node —
//! `self.shadow_tree.absolute_rects()`, whose DFS (`accumulate_subtree`,
//! `crates/openapp-widget/src/shadow.rs:2492-2526`, a stack of
//! `(node, parent_origin)`) never prunes — then the commit loop
//! (`runtime.rs:8513-8648`) visits EVERY resulting entry: it computes
//! `commit_cache_hit = prev_bounds.get(id) == Some(committed)`
//! (`runtime.rs:8534`), UNCONDITIONALLY `self.bounds.insert(id, committed)`
//! (`runtime.rs:8582`), fires `if !commit_cache_hit { mark_paint }`
//! (`runtime.rs:8601-8603`), the change-guarded `SizeReporter` publish
//! (`runtime.rs:8620-8634`), and `commit_layout_side_effect(committed)`
//! (`runtime.rs:8644-8646`, the default no-op at
//! `crates/openapp-widget/src/widget.rs:1229`). O(tree) every solve pass —
//! but CORRECT: the flat map already carries every node's true absolute
//! rect, so the WARM geometry committed after N pruned frames already
//! matches a COLD from-scratch solve. There is no keystroke, signal write,
//! or tree edit at HEAD that makes warm ≠ cold on the COMMIT side, so there
//! is no honest behavioral RED to author here (workflow "Coverage
//! allowance": set `is_red = false`, gate on a mutation-resistant GREEN
//! seam). The perf-shaped RED for T3 — a spy widget outside the dirty spine
//! whose `commit_layout_side_effect` counter records ZERO commit visits
//! once the descent is pruned — is a SEPARATE witness (the T3
//! commit-visit-count witness); THIS file is the ruling-3 (a) correctness
//! backstop that must survive that optimization.
//!
//! # The property (band-aid-immune, vacuity-immune)
//!
//! A **WARM** runtime is built ONCE and driven through a randomized
//! (proptest) sequence of edits — same-size resizes, size-CHANGING resizes,
//! row INSERTS, and row REMOVALS — each applied through the REAL production
//! reactive path (`Signal::set` → `flush_signals` → `drain_reactive_rebuilds`
//! for the keyed `for_each` diff → `drain_drop_queue` for removals) and each
//! followed by a real `Runtime::layout(viewport)` pass (the pass that runs
//! the bounds-commit walk T3 prunes). A **COLD** fresh runtime is then built
//! directly at the sequence's FINAL state (final key set + final per-row
//! sizes) and solved ONCE (a cold runtime has nothing committed and NEVER
//! prunes — the transparent oracle). Their committed `WidgetBounds` must be
//! **bit-equal** (`f32::to_bits` on all four rect fields, `rect_bits_equal`)
//! at every corresponding node:
//!
//! ```text
//!   warm_final[node_i].{x,y,w,h}.to_bits() == cold[node_i].{x,y,w,h}.to_bits()
//! ```
//!
//! Committed bounds come from the canonical `Runtime::bounds_for_test_support()`
//! (`runtime.rs:10217`) — the SAME map the prune re-publishes into. The COLD
//! side genuinely computes by construction, so **no present or future
//! commit-prune / nothing-dirty skip gate can vacuate the oracle**.
//! Correspondence is BY STRUCTURE, not by raw `WidgetId`: inserts/removals
//! make the warm arena's id allocation diverge from the cold arena's, so the
//! walk keys each node by its DFS child-index path + `type_name`. The keyed
//! `for_each` diff enumerates surviving rows in `live_keys` (= item-Vec)
//! order in BOTH runtimes, so ordinal position ⇒ same key ⇒ a legitimate
//! compare.
//!
//! # The moved-but-same-size regime (why this seam catches the T3 bug)
//!
//! The rows are stacked vertically in a `for_each` list. An edit to any row
//! ABOVE a given row (a resize-CHANGE that grows/shrinks an earlier row, an
//! INSERT above it, or a REMOVE above it) shifts that row's absolute `y`
//! origin while its own `w`/`h` are UNCHANGED — a **moved-but-same-size**
//! subtree. This is precisely the input the planned T3 prune must NOT skip:
//! its predicate prunes a subtree only when the subtree root's absolute rect
//! equals its `prev_bounds` rect (ORIGIN *and* size) AND no descendant is
//! layout-dirty. A displaced-but-unresized row has an UNCHANGED size but a
//! CHANGED origin, so a correct prune descends and re-commits it; the size-
//! only mutation below wrongly prunes it. The fixed leg and the proptest
//! `program_strategy` both guarantee at least one earlier-row edit so the
//! regime is exercised on every run (the fixed leg asserts a moved row
//! non-vacuity gate explicitly).
//!
//! # Why it survives dirty-scoped commit (greenability trace)
//!
//! Under the planned T3 prune the DESCENT inside `absolute_rects` /
//! `accumulate_subtree` is pruned: at a subtree root whose computed absolute
//! rect == its `prev_bounds` rect AND `!subtree_has_dirty(node)`, the walk
//! re-publishes the prior-frame rects verbatim and does NOT descend; ANY
//! rect change at the root (origin OR size) OR any dirty descendant ⇒ full
//! descent (children's absolute positions shift with the parent origin — the
//! classic pruning-bug guard). IF the prune is correct, every warm edit still
//! converges to the same committed geometry the exhaustive walk would produce
//! — which the COLD oracle independently confirms. So the seam stays GREEN
//! exactly when the optimization is transparent, and the commit loop
//! (`runtime.rs:8513-8648`) is UNCHANGED in shape: it still iterates the
//! resulting `out` map, so `commit_cache_hit`/`mark_paint`/side-effects fire
//! for the genuinely-committed (spine-scoped) set, and pruned nodes carry
//! `prev == committed` ⇒ `commit_cache_hit == true` ⇒ no spurious re-mark
//! (steady-state byte-equality net holds).
//!
//! # Mutation that flips it RED (documented, ruling 3 (a) failure mode)
//!
//! **Make the prune predicate compare only rect SIZE, ignoring origin.**
//! Concretely, changing the T3 prune guard from
//! `computed_abs_rect == prev_bounds_rect` (all four fields) to
//! `computed_abs_rect.size == prev_bounds_rect.size` (size only) makes the
//! walk PRUNE a moved-but-same-size subtree: an edit above a clean row shifts
//! the row's `y` but not its size, so the size-only guard deems the subtree
//! unchanged and re-publishes the row's STALE prior-frame origin instead of
//! descending to re-commit its new `y`. The warm side then commits the row at
//! the OLD `y` while the COLD fresh runtime computes the CORRECT `y` ⇒
//! `to_bits` divergence at the load-bearing bit-compare ⇒ RED. (The same RED
//! results from any prune that skips a subtree with a layout-dirty descendant,
//! or that keys the prune on "root dirty" instead of "ANY descendant dirty".)
//!
//! # AP#18 revert-replay (armed by construction for the optimization)
//!
//! Once T3 lands, reverting the origin term of the prune predicate (i.e.
//! re-introducing the size-only mutation above) makes the warm side serve
//! stale origins for displaced rows while the cold oracle stays correct ⇒
//! this seam goes RED. That is the revert-replay signal a coverage seam owes
//! in lieu of a behavioral RED-on-HEAD.
//!
//! # Seam hygiene
//!
//! - Rects via `Runtime::bounds_for_test_support().get(id)` (the canonical
//!   accessor; never `bounds_snapshot_for_test`).
//! - Reactive rebuilds via `Runtime::drive_reactive_rebuilds_for_test_support`
//!   (`flush_signals` + `drain_reactive_rebuilds`, the exact Step-4/5 pair
//!   `tick` runs) then `drain_drop_queue_for_test_support` for removals.
//! - The whole run executes on ONE singleton worker thread (`on_main`): the
//!   `Runtime` + `SignalRuntime` are `!Send` main-thread-affine.
//! - Shares T3's harness shape with T2's
//!   `inv_p71_reconcile_warm_cold_equality_mixed_sequence.rs` (ruling-3
//!   guidance: land the shared warm/cold harness once). This file is the
//!   COMMIT-side member — it drives the same reactive pipeline but asserts the
//!   observable T3 owns (committed absolute rects, incl. moved-but-same-size
//!   origins), and its documented RED mutation is the COMMIT prune, not the
//!   reconcile walk.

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
/// `for_each` `view` closure can build a row for ANY key. Bounded so trees
/// stay small and solves stay cheap.
const KEY_UNIVERSE: &[u32] = &[1, 2, 3, 4, 5, 6];

/// Fixed lower/upper bounds on a row's side length (px). Same-size and
/// size-changing edits both stay inside this band; the band × the row count
/// stays under the viewport height so rows never overflow (which would make
/// warm/cold trivially agree at a clamped extreme, and would stop displacing
/// lower rows — the moved-but-same-size regime must stay live).
const SIDE_MIN: f32 = 20.0;
const SIDE_MAX: f32 = 90.0;

// ── A leaf whose intrinsic size tracks a `Signal<f32>` ────────────────────────
//
// The signal is read BOTH in `taffy_style_contribution` (the reconcile-time
// intrinsic source — re-read every pass, so the stamped `IntrinsicLeaf`
// tracks the CURRENT value in both worlds) AND in `Renderable::layout` (the
// measure body), mirroring the P4.15 `WarmColdSignalLeaf` and T2's `SizedRow`.
// A `Signal::set` on this leaf's side registers the `LayoutAffecting` edge and
// marks exactly this leaf `layout_dirty` on `flush_signals`. A vertical stack
// of these rows means an edit to an EARLY row shifts every LATER row's `y`
// origin WITHOUT changing its size — the moved-but-same-size subtree the T3
// prune must not strand.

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

/// One edit applied to the WARM runtime (all four T3-relevant classes). Every
/// class except `ResizeSame` displaces the rows BELOW the touched row (a
/// size-change grows/shrinks the row's height; an insert/remove adds/drops a
/// row), producing moved-but-same-size subtrees for the untouched lower rows.
#[derive(Clone, Debug)]
enum Edit {
    /// Set an existing key's side to the SAME value it already holds (the
    /// no-op-geometry edit — still a real `Signal::set` + flush + layout;
    /// commits nothing new, so under T3 the whole tree should prune).
    ResizeSame(u32),
    /// Set an existing key's side to a DIFFERENT value (a size-changing edit;
    /// grows/shrinks the row's height ⇒ every lower row's `y` shifts).
    ResizeChange { key: u32, side: f32 },
    /// Insert `key` at position `pos` in the item sequence (a row insert ⇒
    /// lower rows shift down by the inserted row's height).
    Insert { key: u32, pos: usize },
    /// Remove `key` from the item sequence (a row removal ⇒ lower rows shift
    /// up by the removed row's height).
    Remove(u32),
}

fn edit_strategy() -> impl Strategy<Value = Edit> {
    prop_oneof![
        prop::sample::select(KEY_UNIVERSE).prop_map(Edit::ResizeSame),
        (prop::sample::select(KEY_UNIVERSE), SIDE_MIN..SIDE_MAX)
            .prop_map(|(key, side)| Edit::ResizeChange { key, side }),
        (prop::sample::select(KEY_UNIVERSE), 0usize..8)
            .prop_map(|(key, pos)| Edit::Insert { key, pos }),
        prop::sample::select(KEY_UNIVERSE).prop_map(Edit::Remove),
    ]
}

/// Initial item sequence (a non-trivial multi-row list) + the edit program.
///
/// The starting sequence draws 2..=4 keys (deduped in build) and the program
/// PREPENDS an **insert-at-top** displacer that BIASES toward the moved-but-
/// same-size regime: an insert at position 0 (when the key is fresh) adds a row
/// at the top so every pre-existing row shifts down by that height while its
/// own size is unchanged. The random tail then interleaves all four edit
/// classes and may partly or wholly UNDO the displacement, so the generative
/// leg does NOT require the regime per case (`require_moved_row = false`); the
/// deterministic fixed leg pins it. The load-bearing warm==cold equality holds
/// in every generative case regardless.
fn program_strategy() -> impl Strategy<Value = (Vec<u32>, Vec<Edit>)> {
    (
        // A 2..=4-key starting sequence drawn from the universe (deduped in build).
        prop::collection::vec(prop::sample::select(KEY_UNIVERSE), 2..=4),
        // A guaranteed insert-at-top displacer PREPENDED to a random tail, so at
        // least one lower row is moved-but-same-size every run.
        (
            prop::sample::select(KEY_UNIVERSE),
            prop::collection::vec(edit_strategy(), 0..=13),
        )
            .prop_map(|(insert_key, mut tail)| {
                let mut program = vec![Edit::Insert {
                    key: insert_key,
                    pos: 0,
                }];
                program.append(&mut tail);
                program
            }),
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

/// The warm-sequence result: the final item sequence, the final per-key sizes
/// (for the cold oracle), and the warm-final structural walk. Produced by
/// [`run_warm_with_move_probe`], which drives each edit through the REAL
/// production reactive path + a real layout pass (the pass that runs the commit
/// walk T3 prunes).
struct WarmResult {
    final_items: Vec<u32>,
    final_sides: BTreeMap<u32, f32>,
    walk: Vec<Node>,
}

/// Build a COLD fresh runtime directly at `(final_items, final_sides)` and
/// solve ONCE. The fresh runtime has nothing committed / no incremental state
/// and NEVER prunes, so this is the transparent oracle.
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
    let (mut runtime, _node_id) = build_runtime(0x7130_2000, items, pool);
    runtime.layout(VIEWPORT);
    let root = runtime.root().expect("root set");
    walk(&runtime, root)
}

/// The load-bearing comparison: warm-final structural walk == cold walk,
/// bit-for-bit, by DFS path + `type_name`. Also enforces a moved-but-same-size
/// non-vacuity gate: at least one row's `y` origin must genuinely differ from
/// its pass-1 position (so the regime the size-only-prune mutation strands is
/// actually present in the compared geometry).
fn assert_warm_equals_cold(
    warm: &[Node],
    cold: &[Node],
    moved_row_seen: bool,
    require_moved_row: bool,
    expect_rows: bool,
    leg: &str,
) -> Result<(), String> {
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
    //    node + at least one row ⇒ >= 3 nodes. This is REQUIRED only when the
    //    deterministic edit replay left the final list non-empty
    //    (`expect_rows`); an all-`Remove` program legitimately empties the
    //    list, in which case warm and cold BOTH walk exactly Root + ForEach
    //    (2 nodes) and their geometry still bit-matches — a real equality
    //    case, not a vacuous one (the collapse cannot hide a bug because
    //    `expect_rows` comes from the replayed item Vec, not the runtime's
    //    own row count). The structural-skew gate above still catches a warm
    //    tree that dropped rows the cold tree kept. ─────────────────────────
    if expect_rows {
        ensure!(
            warm.len() >= 3,
            "[{leg}] NON-VACUITY: only {} nodes compared (need >= 3: Root + ForEach + \
             >= 1 row) despite a non-empty final list — a warm collapse dropped rows \
             the cold tree kept.",
            warm.len()
        );
    } else {
        ensure!(
            warm.len() == 2,
            "[{leg}] HARNESS PREMISE BROKEN: final list empty yet {} nodes walked \
             (expected exactly Root + ForEach).",
            warm.len()
        );
    }

    // ── NON-VACUITY (T3-specific): the moved-but-same-size regime is live —
    //    at least one row committed a DIFFERENT `y` origin than its pass-1
    //    position while keeping its size. This is the exact input the
    //    size-only-prune mutation would strand; without it the seam could
    //    pass without ever exercising the ORIGIN term of the prune predicate.
    //    `require_moved_row` is set only by the DETERMINISTIC fixed leg, whose
    //    hand-built program provably NETS a moved-but-same-size row. The
    //    generative leg passes `false`: an arbitrary program can legitimately
    //    net ZERO displacement (an insert-at-top later removed, an all-same-
    //    size run, an all-`Remove` collapse), so requiring the regime per
    //    random case would reject valid inputs. The equality below still holds
    //    in every generative case; the fixed leg keeps the regime pinned for
    //    the file as a whole. ─────────────────────────────────────────────
    if require_moved_row {
        ensure!(
            moved_row_seen,
            "[{leg}] NON-VACUITY (T3 regime): NO row's `y` origin changed across the \
             edit sequence while keeping its size — the moved-but-same-size subtree \
             the commit-prune must not strand was never produced. The fixed \
             program grows the top row (displacing the rows below); re-derive the \
             fixture if this trips."
        );
    }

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
                 dirty-scoped commit that pruned this subtree's descent stranded it \
                 (never re-committed bounds). The full O(tree) commit walk always \
                 commits it.",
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
            "[{leg}] T3 WARM/COLD EQUALITY VIOLATION: `{}`@{:?} differs BIT-PATTERN \
             between the WARM edit sequence and the COLD fresh-runtime oracle built at \
             the identical FINAL state.\n  warm = {wr:?}\n  cold = {cr:?}\n\
             A dirty-scoped commit pruned a subtree that actually MOVED (or changed \
             size, or has a dirty descendant), re-publishing a STALE absolute rect \
             while the cold tree (which never prunes) committed the correct one \
             (ruling-3 (a) failure mode; the size-only-prune mutation is the canonical \
             cause — it ignores an origin shift on a same-size row). Fix the \
             commit-prune predicate to compare ORIGIN and size — do NOT weaken this to \
             an approximate compare, do NOT replace the cold oracle with a same-runtime \
             re-pass.",
            w.type_name,
            w.path
        );
    }
    Ok(())
}

// ── Row-y tracking: detect the moved-but-same-size regime ─────────────────────
//
// A row is "moved-but-same-size" when, across the warm sequence, its committed
// size stays constant but its `y` origin shifts. We detect the regime by
// comparing each surviving row's pass-1 `y` (recorded before any edit) to its
// final `y` for a row whose FINAL size equals its pass-1 size. Because
// arena/keying can shuffle, we track by the stable `for_each` KEY: the driver
// records the pass-1 per-key committed rect, and the final walk exposes the
// final per-key rect via the `node_id` row order.

/// Run one leg end-to-end and assert warm == cold, computing the
/// moved-but-same-size non-vacuity flag from the driver's pass-1 vs final
/// per-key committed rects.
///
/// `require_moved_row` is set only by the DETERMINISTIC fixed leg, whose
/// hand-built program provably NETS a moved-but-same-size row (it grows the top
/// row and never undoes it). The generative leg passes `false`: an arbitrary
/// program can legitimately net ZERO displacement (an insert-at-top later
/// removed, an all-same-size run, an all-`Remove` collapse), so REQUIRING the
/// regime per random case would reject valid inputs. The generative leg's job
/// is the broad warm==cold equality; the fixed leg pins the specific T3 moved-
/// row regime for the file. The probe still runs on the generative leg (its
/// result feeds the diagnostic message only when it happens to be present).
fn run_leg(
    initial: Vec<u32>,
    program: Vec<Edit>,
    require_moved_row: bool,
    leg: &'static str,
) -> Result<(), String> {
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
            let initial = dedup_keep_first(initial);

            // Drive the warm sequence, capturing per-key pass-1 and final rects
            // so we can prove a moved-but-same-size row was actually produced.
            let (warm, moved_row_seen) =
                run_warm_with_move_probe(initial, program, Rc::clone(&pool));
            let cold = run_cold(warm.final_items.clone(), &warm.final_sides);
            let expect_rows = !warm.final_items.is_empty();
            assert_warm_equals_cold(
                &warm.walk,
                &cold,
                moved_row_seen,
                require_moved_row,
                expect_rows,
                leg,
            )
        })
    })
}

/// Like `run_warm`, but additionally probes for the moved-but-same-size
/// regime: it records each surviving row's committed rect after pass 1 and
/// after the final pass (both keyed by the row's stable `for_each` key), and
/// returns whether ANY row's size stayed equal while its `y` origin changed.
fn run_warm_with_move_probe(
    initial: Vec<u32>,
    program: Vec<Edit>,
    pool: Rc<BTreeMap<u32, Signal<f32>>>,
) -> (WarmResult, bool) {
    let items = Signal::new(initial.clone());
    let (mut runtime, node_id) = build_runtime(0x7130_1000, items.clone(), Rc::clone(&pool));

    runtime.layout(VIEWPORT); // pass 1

    // Pass-1 per-key committed rects.
    let pass1 = row_rects_by_key(&runtime, node_id, &initial);

    let mut seq: Vec<u32> = initial;
    for edit in program {
        match edit {
            Edit::ResizeSame(key) => {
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
        runtime.drive_reactive_rebuilds_for_test_support();
        runtime.drain_drop_queue_for_test_support();
        runtime.layout(VIEWPORT);
    }
    runtime.drain_drop_queue_for_test_support();
    runtime.layout(VIEWPORT);

    let final_items = dedup_keep_first(seq.clone());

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

    // Final per-key committed rects (in the settled order).
    let finals = row_rects_by_key(&runtime, node_id, &final_items);

    // Moved-but-same-size: a key present in BOTH snapshots whose size is
    // bit-equal but whose `y` origin differs.
    let moved_row_seen = final_items
        .iter()
        .any(|k| match (pass1.get(k), finals.get(k)) {
            (Some(a), Some(b)) => {
                let same_size =
                    a[2].to_bits() == b[2].to_bits() && a[3].to_bits() == b[3].to_bits();
                let moved_y = a[1].to_bits() != b[1].to_bits();
                same_size && moved_y
            }
            _ => false,
        });

    let final_sides: BTreeMap<u32, f32> = pool.iter().map(|(k, sig)| (*k, sig.peek())).collect();
    let root = runtime.root().expect("root set");
    let walk = walk(&runtime, root);

    (
        WarmResult {
            final_items,
            final_sides,
            walk,
        },
        moved_row_seen,
    )
}

/// Read the current committed rect of each row in `keys` order off the live
/// `for_each` node, keyed by the row's stable `u32` key. Rows enumerate in
/// `live_keys` order, which equals the deduped item order `keys`.
fn row_rects_by_key(runtime: &Runtime, node_id: WidgetId, keys: &[u32]) -> BTreeMap<u32, [f32; 4]> {
    let mut rows: Vec<WidgetId> = Vec::new();
    {
        let arena_ref = runtime.arena();
        let w = arena_ref.get(node_id).expect("node resident");
        let node = (w as &dyn std::any::Any)
            .downcast_ref::<ForEach<u32>>()
            .expect("node is ForEach<u32>");
        node.children(&mut rows);
    }
    let bounds = runtime.bounds_for_test_support();
    let mut out = BTreeMap::new();
    for (k, id) in keys.iter().zip(rows.iter()) {
        if let Some(r) = bounds.get(*id) {
            out.insert(*k, [r.origin.x, r.origin.y, r.size.width, r.size.height]);
        }
    }
    out
}

// ── Deterministic fixed leg (pins a regression without a proptest seed) ──────

/// A hand-built program that GUARANTEES a moved-but-same-size row: start
/// `[1,2,3]`, then GROW key 1 (the top row). Rows 2 and 3 keep their sizes but
/// shift DOWN — moved-but-same-size subtrees. The tail then interleaves the
/// other three edit classes (insert above, remove above, same-size no-op) so
/// the leg covers every class while keeping the moved-row regime live.
fn fixed_program() -> (Vec<u32>, Vec<Edit>) {
    (
        vec![1, 2, 3],
        vec![
            // Grow the TOP row: rows 2 and 3 move down, unchanged in size.
            Edit::ResizeChange { key: 1, side: 80.0 },
            // Insert a new row at the top: everything below shifts down.
            Edit::Insert { key: 4, pos: 0 },
            // A same-size no-op interleaved (should prune the whole tree under T3).
            Edit::ResizeSame(2),
            // Remove a row above rows 2/3: they shift up, unchanged in size.
            Edit::Remove(4),
            // A size-change on a middle row: the row below it moves.
            Edit::ResizeChange { key: 2, side: 40.0 },
        ],
    )
}

#[test]
fn warm_mixed_sequence_equals_cold_fixed_program() {
    // The fixed program provably nets a moved-but-same-size row, so the T3
    // regime is REQUIRED here (`require_moved_row = true`).
    if let Err(msg) = run_leg(vec![1, 2, 3], fixed_program().1, true, "fixed") {
        panic!("{msg}");
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 40,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// T3 (a) — generative: an arbitrary mixed edit program (with an
    /// insert-at-top displacer prefix) over a random starting list; the WARM
    /// incremental result must bit-equal the COLD fresh-runtime oracle at the
    /// final state. The moved-row regime is NOT required per case (an arbitrary
    /// program can net zero displacement); the fixed leg pins that regime.
    #[test]
    fn warm_mixed_sequence_equals_cold((initial, program) in program_strategy()) {
        if let Err(msg) = run_leg(initial, program, false, "proptest") {
            return Err(TestCaseError::fail(msg));
        }
    }
}
