//! **Card Y9 — partial-repaint invariant witness for the wave-2 runtime
//! rewrites (audit 2026-09 council follow-up X1 / X2 / X10).**
//!
//! Wave 2 rewrote the paint / dirty / wake dispatch in `runtime.rs` — the
//! owner-scoped cross-window attribution (X1: `owner_has_pending_widget_dirty`
//! + the `WidgetApp::draw` collision-immune peek-apply gate), the pseudo-state
//! choke point (X2: `Runtime::mark_paint_dirty` → per-window
//! `mark_pending_paint_for`, reached by HOVER / wheel-hover / FOCUS), and the
//! keyed deferred-popup queue (X10) — with **no card-level witness on the one
//! property all three must preserve: a repaint touches ONLY the widgets whose
//! inputs actually changed, and ONLY the window that owns them.**
//!
//! This is that witness. It drives the REAL platform [`App`] frame order
//! (`on_event` → `clear_color` → `draw` → `about_to_wait`) over a TWO-window
//! app of `N` disjoint leaves per window, plays a scripted stream of
//! **signal writes / hover moves / wheel scrolls / focus moves**, and — after
//! every frame — runs three auditors against the **`widget::paint` trace
//! span** (`§15.3`: emitted once per widget that RUNS `paint()`, gated by the
//! damage `skip_self` decision; carries the `widget` = raw-id field) plus the
//! `WidgetApp::about_to_wait` wake decision:
//!
//!  1. **Per-widget precision** — exactly the leaves whose input (a subscribed
//!     signal) or pseudo-state (HOVER / FOCUS) changed emit a `widget::paint`
//!     span; every unchanged leaf emits NONE.
//!  2. **Idle frame is silent** — a frame with no changed input emits ZERO
//!     `widget::paint` spans (the steady-idle skip) AND `about_to_wait()`
//!     returns [`NextWake::Idle`].
//!  3. **Cross-window attribution** — a write to a signal only window A
//!     subscribes repaints ONLY A; window B emits zero `widget::paint` spans,
//!     and the owner-attributed wake predicate the platform's per-window
//!     `Soon` fan-out reads (`SignalRuntime::owner_has_pending_widget_dirty` /
//!     `owner_has_pending_paint`) is TRUE for A's owner and FALSE for B's.
//!
//! # Observable — the trace ring, not derived geometry
//!
//! Like `phase1_counter_e2e` / `damage_skip_emits_no_paint_trace_records`, the
//! observable is the `widget::paint` SpanEnter record set captured by a
//! [`TestSubscriber`] installed around each per-window `draw`. Draws are
//! per-window with a subscriber drain between them, so a span is attributed to
//! the window whose `draw` emitted it — the two arenas mint colliding
//! `WidgetId(1..)`, so the id alone cannot separate windows; the emitting draw
//! does. No pixel geometry, no color values, no `is_ok()` are pinned — only
//! the §15.3 "records mean real work" contract and the public wake predicates.
//!
//! # Band-aid immunity (the two sabotages the card names)
//!
//! * **`mark_paint_dirty` marks the whole window** → the HOVER / FOCUS / wheel
//!   arms' auditor 1 goes RED: every leaf in the window would emit a
//!   `widget::paint` span instead of only the pseudo-state-changed pair. The
//!   in-frame control (the OTHER unchanged leaves) makes the assertion
//!   non-vacuous.
//! * **Drop the owner attribution** (a bare, unscoped `mark_pending_paint` /
//!   `enqueue` in place of the per-window `*_for` form) → auditor 3 goes RED:
//!   `owner_has_pending_widget_dirty(b_owner)` / `owner_has_pending_paint`
//!   flips TRUE for the non-owning window (the unattributable entry is owed to
//!   EVERY owner), and window B's `draw` stops idle-skipping — B emits
//!   `widget::paint` spans on A's private write.
//!
//! # AP#18 sabotage-replay (recorded on the pre-commit tree)
//!
//! * Adding `self.whole_window_paint_dirty.set(true)` to
//!   `Runtime::mark_paint_dirty` (the card's "mark the whole window" sabotage)
//!   turns `hover_move…` / `focus_move…` auditor 1 RED — a single hover on
//!   leaf 0 painted the whole window `{1,2,3,4,5}` vs the expected `{1,5}`.
//! * Replacing `owner_has_pending_widget_dirty`'s per-owner intersection with a
//!   bare `!PENDING_SIGNAL_KEYS.is_empty()` (the card's "drop the owner
//!   attribution" sabotage — the pre-flameflood-fix shape) turns `signal_write…`
//!   auditor 3 RED at `!owner_has_pending_widget_dirty(b_owner)` — B's owner
//!   falsely owes a frame on A's private write.
//!
//! Every scripted count scales by `OPENAPP_STRESS_DIVISOR` (structural `N`
//! stays fixed — precision needs ≥2 leaves regardless of the divisor).

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Local>;
use openapp_platform::window::{
    drain_deferred_queue_for_test_support, empty_window_handle_for_test_support,
    install_production_dispatcher_for_test_support,
};
use openapp_platform::{
    App, Modifiers, NextWake, ScrollPhase, UiEvent, WindowConfig, WindowHandle, WindowId,
};
use openapp_signals::{Signal, SignalRuntime};
use openapp_trace::{OwnedFieldValue, TestSubscriber, TraceKind, TraceRecord};
use openapp_widget::{
    PaintCtx, Renderable, StructuralChildPlacement, StructuralPlacement, TaffyStyleContribution,
    Widget, WidgetApp, WidgetArena,
};

use crate::harness::{make_painter, on_main, scaled, VIEWPORT};

// ════════════════════════════════════════════════════════════════════════
//  Fixture — a root that places `N` disjoint leaves at fixed parent-local
//  rects, each leaf reading ONE `Signal<u32>` in `paint()` (a PaintOnly
//  reactive edge, auto-attributed to the painting window's owner scope) and
//  recording its arena id into a sink on first paint. Focusable so the FOCUS
//  choke point can target it; hit-testable so a MouseMove / Scroll can resolve
//  hover onto it.
// ════════════════════════════════════════════════════════════════════════

type IdSink = Rc<Cell<Option<WidgetId>>>;

struct GridLeaf {
    signal: Signal<u32>,
    size: Size,
    id_sink: IdSink,
}

impl Renderable for GridLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // A real reactive read: `get()` in paint records the widget→signal
        // PaintOnly edge under the painting window's `push_subscription_owner`
        // scope (`Runtime::paint`), so a later write attributes to this
        // window's owner despite cross-arena WidgetId collisions.
        let _ = self.signal.get();
        self.id_sink.set(Some(ctx.widget_id()));
    }
}

impl Widget for GridLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(self.size))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Y9GridLeaf"
    }
    fn is_focusable(&self) -> bool {
        true
    }
}

struct GridRoot {
    pending: Vec<(Box<dyn Widget>, Rect)>,
    placed: Vec<(WidgetId, Rect)>,
    id_sink: IdSink,
}

impl GridRoot {
    fn new(children: Vec<(Box<dyn Widget>, Rect)>, id_sink: IdSink) -> Self {
        Self {
            pending: children,
            placed: Vec::new(),
            id_sink,
        }
    }
}

impl Renderable for GridRoot {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // The container's bounds span the whole viewport, so it INTERSECTS
        // every leaf's damage rect and is therefore never damage-skipped — it
        // emits a `widget::paint` span on any frame that repaints any leaf.
        // Record its id so the auditors' expected set can include it (the
        // partial-repaint contract skips spatially-DISJOINT siblings, not the
        // common ancestor).
        self.id_sink.set(Some(ctx.widget_id()));
    }
}

impl Widget for GridRoot {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Y9GridRoot"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        for (id, _rect) in &self.placed {
            out.push(*id);
        }
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let pending = std::mem::take(&mut self.pending);
        for (child, rect) in pending {
            let (id, _h) = arena.insert_dyn(child);
            self.placed.push((id, rect));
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
        _own: Size,
        _solved: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        Some(StructuralPlacement::new(
            self.placed
                .iter()
                .map(|&(id, rect)| StructuralChildPlacement::new(id, rect))
                .collect(),
        ))
    }
}

// ════════════════════════════════════════════════════════════════════════
//  Geometry — N disjoint leaves in a single horizontal ROW inside the 320×240
//  viewport, gaps between them.
//
//  The damage region a repaint clips to is the bounding box of the CHANGED
//  leaves' rects (a one-leaf change ⇒ that leaf's rect; a two-leaf change ⇒
//  their union bbox). A ROW layout keeps the model tight: an ADJACENT pair's
//  bbox spans only the two rects and the gap between them — it never reaches a
//  farther leaf, so the far leaves stay damage-skipped (the teeth: a
//  whole-window mark would paint them). Pseudo-state (hover / focus)
//  transitions are therefore driven ADJACENT-only; a diagonal / skipping pair
//  would legitimately widen the bbox over an intermediate leaf and is outside
//  this witness's precision claim.
// ════════════════════════════════════════════════════════════════════════

const N_LEAVES: usize = 4;

fn leaf_rects() -> [Rect; N_LEAVES] {
    [
        openapp_geo::space::Rect::new(10.0, 100.0, 40.0, 40.0),
        openapp_geo::space::Rect::new(80.0, 100.0, 40.0, 40.0),
        openapp_geo::space::Rect::new(150.0, 100.0, 40.0, 40.0),
        openapp_geo::space::Rect::new(220.0, 100.0, 40.0, 40.0),
    ]
}

/// An adjacent-only ping-pong walk over the leaf indices, `passes` cycles of
/// `0,1,…,N-1,N-2,…,1`. Every consecutive pair (including across a cycle
/// boundary, `1 → 0`) differs by exactly one index and NEVER repeats an index,
/// so each hover / focus step is a genuine two-adjacent-leaf transition (no
/// same-target re-issue — `set_focus` to the already-focused leaf re-marks it,
/// which the explicit steady-hover no-op check below covers deliberately).
fn adjacent_walk(passes: usize) -> Vec<usize> {
    let mut order = Vec::new();
    for _ in 0..passes.max(1) {
        order.extend(0..N_LEAVES);
        order.extend((1..N_LEAVES - 1).rev());
    }
    order
}

// This fixture places its root at window zero with no transform or scroll.
// Build the independent native event probe from that explicit identity setup.
fn center(r: Rect) -> Point {
    openapp_geo::space::Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

// A window's built state: its per-leaf signals + resolved arena ids (in
// placement order) + the container-root id (always in the painted set on a
// non-idle frame — it geometrically contains every leaf's damage).
struct Win {
    id: WindowId,
    signals: Vec<Signal<u32>>,
    leaves: Vec<WidgetId>,
    root: WidgetId,
    rects: Vec<Rect>,
}

impl Win {
    /// The expected `widget::paint` id set for a frame whose changed leaves are
    /// `changed`: `{root} ∪ changed` when non-empty (the ancestor repaints with
    /// its disjoint dirtied descendants), else empty (idle skip — nothing,
    /// root included, paints).
    fn expect<I: IntoIterator<Item = usize>>(&self, changed: I) -> HashSet<u64> {
        let mut set: HashSet<u64> = changed
            .into_iter()
            .map(|k| self.leaves[k].raw().get())
            .collect();
        if !set.is_empty() {
            set.insert(self.root.raw().get());
        }
        set
    }
}

struct Fixture {
    app: WidgetApp,
    a: Win,
    b: Win,
}

fn build_grid_root(
    signals: &[Signal<u32>],
    rects: &[Rect],
    sinks: &[IdSink],
    root_sink: &IdSink,
) -> GridRoot {
    let children: Vec<(Box<dyn Widget>, Rect)> = signals
        .iter()
        .zip(rects.iter())
        .zip(sinks.iter())
        .map(|((sig, rect), sink)| {
            let leaf = GridLeaf {
                signal: sig.clone(),
                size: rect.size,
                id_sink: sink.clone(),
            };
            (Box::new(leaf) as Box<dyn Widget>, *rect)
        })
        .collect();
    GridRoot::new(children, root_sink.clone())
}

/// Build a two-window production app (MAIN = A, one created window = B), each
/// rooted at an `N`-leaf `GridRoot`. Warm up per-window paints so every leaf
/// mounts, subscribes its PaintOnly edge under its window's owner scope, and
/// records its arena id.
fn build_fixture() -> Fixture {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_platform::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform::window::deferred_creation"])
            .expect("reset after fixture teardown")
    };
    let _dispatcher = install_production_dispatcher_for_test_support();

    let rects: Vec<Rect> = leaf_rects().to_vec();

    // Distinct signals per (window, leaf) — a write to A's leaf-k is subscribed
    // by A's leaf-k ONLY (the cross-window-attribution precondition).
    let a_signals: Vec<Signal<u32>> = (0..N_LEAVES).map(|_| Signal::new(0u32)).collect();
    let b_signals: Vec<Signal<u32>> = (0..N_LEAVES).map(|_| Signal::new(0u32)).collect();
    let a_sinks: Vec<IdSink> = (0..N_LEAVES).map(|_| Rc::new(Cell::new(None))).collect();
    let b_sinks: Vec<IdSink> = (0..N_LEAVES).map(|_| Rc::new(Cell::new(None))).collect();
    let a_root_sink: IdSink = Rc::new(Cell::new(None));
    let b_root_sink: IdSink = Rc::new(Cell::new(None));

    let a_sig_main = a_signals.clone();
    let a_rects_main = rects.clone();
    let a_sinks_main = a_sinks.clone();
    let a_root_main = a_root_sink.clone();

    let b_sig = b_signals.clone();
    let b_rects = rects.clone();
    let b_sinks_c = b_sinks.clone();
    let b_root_c = b_root_sink.clone();

    let mut app = WidgetApp::new(move || {
        WidgetApp::root(build_grid_root(
            &a_sig_main,
            &a_rects_main,
            &a_sinks_main,
            &a_root_main,
        ))
    })
    .with_per_window_body(move |_id: WindowId| -> Box<dyn Widget> {
        Box::new(build_grid_root(&b_sig, &b_rects, &b_sinks_c, &b_root_c))
    });

    let handle_b = WindowHandle::open(WindowConfig::default().title("y9-win-b")).expect("open B");
    let pending = drain_deferred_queue_for_test_support();
    assert_eq!(
        pending.len(),
        1,
        "[setup] exactly one pending non-MAIN window"
    );
    for (id, config) in &pending {
        let h = empty_window_handle_for_test_support(*id);
        app.window_created(*id, config, &h);
    }

    let a = WindowId::MAIN;
    let b = handle_b.id();
    assert_ne!(a, b, "[setup] A and B distinct windows");

    // Warm-up: paint each window so leaves mount + subscribe + record ids.
    let mut p = make_painter();
    app.draw(a, &mut p, VIEWPORT);
    app.draw(b, &mut p, VIEWPORT);

    let a_leaves: Vec<WidgetId> = a_sinks
        .iter()
        .enumerate()
        .map(|(i, s)| {
            s.get()
                .unwrap_or_else(|| panic!("[setup] A leaf {i} never painted"))
        })
        .collect();
    let b_leaves: Vec<WidgetId> = b_sinks
        .iter()
        .enumerate()
        .map(|(i, s)| {
            s.get()
                .unwrap_or_else(|| panic!("[setup] B leaf {i} never painted"))
        })
        .collect();

    let a_root = a_root_sink.get().expect("[setup] A root never painted");
    let b_root = b_root_sink.get().expect("[setup] B root never painted");

    Fixture {
        app,
        a: Win {
            id: a,
            signals: a_signals,
            leaves: a_leaves,
            root: a_root,
            rects: rects.clone(),
        },
        b: Win {
            id: b,
            signals: b_signals,
            leaves: b_leaves,
            root: b_root,
            rects,
        },
    }
}

// ════════════════════════════════════════════════════════════════════════
//  Observables.
// ════════════════════════════════════════════════════════════════════════

/// Raw `WidgetId`s that emitted a `widget::paint` SpanEnter in `records` (the
/// §15.3 "ran `paint()`" set — damage-skipped widgets are absent).
fn painted_ids(records: &[TraceRecord]) -> HashSet<u64> {
    records
        .iter()
        .filter(|r| r.kind == TraceKind::SpanEnter && r.name == "widget::paint")
        .filter_map(|r| {
            r.fields.iter().find_map(|(k, v)| match (k.as_str(), v) {
                ("widget", OwnedFieldValue::U64(id)) => Some(*id),
                _ => None,
            })
        })
        .collect()
}

/// Draw ONE window through a fresh painter with a `TestSubscriber` installed
/// around only that `draw`; return the raw `WidgetId` set that emitted a
/// `widget::paint` span (empty on a steady-idle skip).
fn draw_one(app: &mut WidgetApp, w: WindowId) -> HashSet<u64> {
    let installed = TestSubscriber::install();
    let mut p = make_painter();
    let _ = app.clear_color(w);
    app.draw(w, &mut p, VIEWPORT);
    let recs = installed.subscriber().records();
    drop(installed);
    painted_ids(&recs)
}

/// Draw a frame as the platform's `Soon` fan-out does: the **owing** window
/// (`acting`) first — its per-window `tick` flush drains the process-shared
/// pending-signal queue — then the `other` window, which now sees an empty
/// queue and steady-idle-skips (no cross-window colliding-WidgetId apply). This
/// ORDER is load-bearing: drawing a clean window while another window's signal
/// entry still sits in the bare-`WidgetId`-keyed shared queue would mis-apply
/// that entry to the clean window's CO-OWNED colliding id (the A1-03 shared-
/// queue collision — a SEPARATE finding; the platform never does this because a
/// window is only ever drawn for its OWN `SignalKey`-precise wake). Returns
/// `(acting_painted, other_painted)`.
fn draw_frame_acting(
    app: &mut WidgetApp,
    acting: WindowId,
    other: WindowId,
) -> (HashSet<u64>, HashSet<u64>) {
    let pa = draw_one(app, acting);
    let po = draw_one(app, other);
    (pa, po)
}

/// The public per-owner wake predicate the platform's `Soon` fan-out
/// (`WidgetApp::window_needs_redraw` arm 1) reads: does `owner` owe a paint via
/// a written-this-frame subscribed signal OR an attributed pseudo-state mark?
fn owner_owes(owner: WindowId) -> bool {
    let o = owner.raw().get();
    SignalRuntime::owner_has_pending_widget_dirty(o) || SignalRuntime::owner_has_pending_paint(o)
}

/// Settle the app to a quiescent frame: draw both windows until
/// `about_to_wait()` reports `Idle` (bounded). Returns the final wake decision.
fn settle(app: &mut WidgetApp, a: WindowId, b: WindowId) -> NextWake {
    let mut last = NextWake::Soon;
    for _ in 0..8 {
        let _ = draw_frame_acting(app, a, b);
        last = app.about_to_wait();
        if matches!(last, NextWake::Idle) {
            return last;
        }
    }
    last
}

fn modifiers() -> Modifiers {
    Modifiers::default()
}

// ════════════════════════════════════════════════════════════════════════
//  AUDITOR 2 — a no-change frame emits ZERO widget::paint spans in EITHER
//  window and `about_to_wait()` is Idle.
// ════════════════════════════════════════════════════════════════════════

fn assert_idle_frame(app: &mut WidgetApp, a: WindowId, b: WindowId, at: &str) {
    // Nothing is pending, so draw order is irrelevant; both windows must
    // steady-idle-skip.
    let (pa, pb) = draw_frame_acting(app, a, b);
    assert!(
        pa.is_empty() && pb.is_empty(),
        "[{at}] AUDITOR 2 (idle frame is silent): a frame with NO changed input must \
         emit ZERO widget::paint spans (the §15.3 steady-idle skip). Got A={pa:?} B={pb:?}. \
         A non-empty set means a clean widget re-ran paint() — the partial-repaint / \
         idle-skip contract is broken."
    );
    let wake = app.about_to_wait();
    assert!(
        matches!(wake, NextWake::Idle),
        "[{at}] AUDITOR 2 (idle wake): after a no-change frame `about_to_wait()` must return \
         NextWake::Idle (no owed paint, no armed timer, no animation). Got {wake:?} — a \
         settled two-leaf app must park the event loop, not busy-spin Soon/Poll."
    );
}

// ════════════════════════════════════════════════════════════════════════
//  Auditor 1 + 3 folded into one post-step check: after applying a step whose
//  ONLY changed widgets are `expected_a` in window A and `expected_b` in
//  window B, the drawn frame paints EXACTLY those and nothing else.
// ════════════════════════════════════════════════════════════════════════

/// Audit a step that changed only the `acting` window: draw acting-first (the
/// production fan-out order), then `other`. `expected_acting` must paint
/// exactly (auditor 1); `other` must be silent (auditor 3).
fn audit_step(
    app: &mut WidgetApp,
    acting: WindowId,
    other: WindowId,
    expected_acting: &HashSet<u64>,
    at: &str,
) {
    let (pa, po) = draw_frame_acting(app, acting, other);
    assert_eq!(
        &pa, expected_acting,
        "[{at}] AUDITOR 1 (per-widget precision, acting window {acting:?}): exactly the leaves \
         whose input / pseudo-state changed (plus the container root that geometrically \
         contains them) must emit a widget::paint span — expected {expected_acting:?}, got \
         {pa:?}. Extra ids ⇒ a clean, spatially-disjoint sibling leaf repainted \
         (mark_paint_dirty marked too wide / the damage set over-covers); missing ids ⇒ a \
         changed leaf was wrongly skipped."
    );
    assert!(
        po.is_empty(),
        "[{at}] AUDITOR 3 (cross-window attribution, other window {other:?}): the non-acting \
         window must steady-idle-skip — ZERO widget::paint spans — on a change private to \
         {acting:?}. Got {po:?}: the owner attribution leaked across windows (the other \
         window's draw stopped idle-skipping)."
    );
}

// ════════════════════════════════════════════════════════════════════════
//  TEST 1 — SIGNAL WRITES: per-widget precision (auditor 1) + cross-window
//  attribution (auditor 3) + the public owner-owes predicate + idle frames.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn signal_write_repaints_only_the_owning_leaf_in_the_owning_window() {
    on_main(|| {
        let mut fx = build_fixture();
        let (a, b) = (fx.a.id, fx.b.id);
        assert!(
            matches!(settle(&mut fx.app, a, b), NextWake::Idle),
            "premise: the warmed two-window app must settle to Idle before the script"
        );

        let passes = scaled(10);
        for pass in 0..passes {
            for k in 0..N_LEAVES {
                let a_owner = a.raw().get();
                let b_owner = b.raw().get();

                // ── Write A's leaf-k signal (before any flush). ──
                fx.a.signals[k].set((pass * N_LEAVES + k + 1) as u32);

                // Cross-window owner attribution — the exact predicate the
                // per-window `Soon` fan-out reads. A owes, B does not.
                assert!(
                    SignalRuntime::owner_has_pending_widget_dirty(a_owner),
                    "[sig pass {pass} leaf {k}] owner attribution: A's owner MUST owe a \
                     widget-dirty frame after writing a signal A subscribes"
                );
                assert!(
                    !SignalRuntime::owner_has_pending_widget_dirty(b_owner),
                    "[sig pass {pass} leaf {k}] AUDITOR 3 (owner attribution, band-aid-immune): \
                     B's owner must NOT owe a frame for A's PRIVATE signal write — a TRUE here \
                     means the write was attributed to every owner (owner scoping dropped), \
                     exactly the cross-window spurious-wake the flameflood fix closed."
                );

                // End-to-end: only A's leaf-k (and A's container root) paints;
                // B is silent.
                let expected_a = fx.a.expect([k]);
                audit_step(
                    &mut fx.app,
                    a,
                    b,
                    &expected_a,
                    &format!("sig A p{pass} l{k}"),
                );

                // The write is consumed — the next frame is idle.
                assert_idle_frame(&mut fx.app, a, b, &format!("sig A p{pass} l{k} settle"));

                // ── Symmetric write on window B's leaf-k → only B repaints. ──
                fx.b.signals[k].set((pass * N_LEAVES + k + 1) as u32);
                assert!(
                    owner_owes(b) && !owner_owes(a),
                    "[sig pass {pass} leaf {k}] owner attribution (B-side): only B's owner may \
                     owe a frame for B's private write"
                );
                let expected_b = fx.b.expect([k]);
                audit_step(
                    &mut fx.app,
                    b,
                    a,
                    &expected_b,
                    &format!("sig B p{pass} l{k}"),
                );
                assert_idle_frame(&mut fx.app, a, b, &format!("sig B p{pass} l{k} settle"));
            }
        }
    });
}

// ════════════════════════════════════════════════════════════════════════
//  TEST 3 — HOVER pseudo-state (X2): a MouseMove resolves `:hover` onto the
//  leaf under the pointer and `mark_paint_dirty`s ONLY the pair whose HOVER
//  bit changed (old leaf off, new leaf on). The whole-window sabotage of
//  `mark_paint_dirty` makes this RED (all N leaves paint).
// ════════════════════════════════════════════════════════════════════════

#[test]
fn hover_move_repaints_only_the_hover_changed_pair() {
    on_main(|| {
        let mut fx = build_fixture();
        let (a, b) = (fx.a.id, fx.b.id);
        assert!(
            matches!(settle(&mut fx.app, a, b), NextWake::Idle),
            "premise: settle Idle"
        );

        let mut hovered: Option<usize> = None;

        // Walk the pointer across the row, adjacent-only (so a hover pair's
        // damage bbox never covers a far leaf).
        let order = adjacent_walk(scaled(6));

        for &k in &order {
            let ev = openapp_platform::input_recipe::MouseMove {
                pos: center(fx.a.rects[k]),
                modifiers: modifiers(),
            }
            .build();
            let _ = fx.app.on_event(a, &ev);

            // Expected repaint = leaves whose HOVER bit flipped: prev off + new
            // on (plus the container root). A steady re-hover of the SAME leaf
            // flips nothing.
            let changed: Vec<usize> = if hovered != Some(k) {
                hovered.into_iter().chain(std::iter::once(k)).collect()
            } else {
                Vec::new()
            };
            let expected = fx.a.expect(changed);

            // Only the hovering window (A) is touched; B stays silent (auditor 3
            // for the pseudo-state channel — a HOVER mark attributes to A's
            // owner via `mark_pending_paint_for(A)`).
            audit_step(&mut fx.app, a, b, &expected, &format!("hover A l{k}"));
            hovered = Some(k);
            assert_idle_frame(&mut fx.app, a, b, &format!("hover A l{k} settle"));

            // Steady re-hover of the SAME leaf flips no HOVER bit (the
            // `prev != new_hover` guard) → ZERO repaint. This pins the
            // no-spurious-repaint half of the invariant on the pseudo-state
            // channel.
            let _ = fx.app.on_event(a, &ev);
            audit_step(
                &mut fx.app,
                a,
                b,
                &HashSet::new(),
                &format!("hover A l{k} steady"),
            );
            assert_idle_frame(&mut fx.app, a, b, &format!("hover A l{k} steady settle"));
        }

        // Pointer leaves the window → the last hovered leaf clears its bit and
        // repaints alone (with the root).
        let _ = fx.app.on_event(a, &UiEvent::MouseLeave);
        let expected = fx.a.expect(hovered);
        audit_step(&mut fx.app, a, b, &expected, "hover A leave");
        assert_idle_frame(&mut fx.app, a, b, "hover A leave settle");
    });
}

// ════════════════════════════════════════════════════════════════════════
//  TEST 4 — WHEEL over non-scroll-consuming content is INERT (X2 / A1-13
//  discipline): a `Scroll` the runtime does not consume (`EventResult::Ignored`
//  — there is no viewport under the pointer) repaints NOTHING and does NOT
//  perturb the `:hover` pseudo-state. The A1-13 hover-on-scroll re-resolution
//  is gated on `result == Handled`; a regression dropping that gate would
//  re-resolve hover on every wheel tick, spuriously moving `:hover` off the
//  hovered leaf onto the leaf under the wheel → a repaint where HEAD is idle.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn wheel_over_inert_content_is_idle_and_does_not_move_hover() {
    on_main(|| {
        let mut fx = build_fixture();
        let (a, b) = (fx.a.id, fx.b.id);
        assert!(
            matches!(settle(&mut fx.app, a, b), NextWake::Idle),
            "premise: settle Idle"
        );

        let scroll_at = |pos: Point| UiEvent::Scroll {
            pos,
            delta_x: 0.0,
            delta_y: 12.0,
            modifiers: modifiers(),
            phase: ScrollPhase::Moved,
        };

        // Establish a hover baseline on leaf 0 (repaints leaf 0 + root).
        let _ = fx.app.on_event(
            a,
            &openapp_platform::input_recipe::MouseMove {
                pos: center(fx.a.rects[0]),
                modifiers: modifiers(),
            }
            .build(),
        );
        let e0 = fx.a.expect([0]);
        audit_step(&mut fx.app, a, b, &e0, "wheel: hover baseline l0");
        assert_idle_frame(&mut fx.app, a, b, "wheel: baseline settle");

        // Wheel at the SAME spot → Ignored (no scroll consumer) → nothing.
        let r_same = fx.app.on_event(a, &scroll_at(center(fx.a.rects[0])));
        assert_eq!(
            r_same,
            openapp_platform::EventResult::Ignored,
            "premise: a wheel over inert (non-scrollable) content must be Ignored — the A1-13 \
             hover re-resolution is gated on Handled, so this precondition makes the idle \
             assertion below non-vacuous"
        );
        assert_idle_frame(&mut fx.app, a, b, "wheel same-spot inert");

        // Wheel at a FAR leaf (leaf 3) → still Ignored → hover MUST stay on
        // leaf 0 → zero repaint. (A regression that re-resolved hover on an
        // unconsumed wheel would move :hover 0→3 and repaint here.)
        let _ = fx.app.on_event(a, &scroll_at(center(fx.a.rects[3])));
        assert_idle_frame(&mut fx.app, a, b, "wheel far-leaf inert");

        // A real MouseMove to the adjacent leaf 1 STILL moves hover (proving
        // hover is live, and the wheel above was the only inert input) →
        // exactly {leaf 0, leaf 1, root} repaint.
        let _ = fx.app.on_event(
            a,
            &openapp_platform::input_recipe::MouseMove {
                pos: center(fx.a.rects[1]),
                modifiers: modifiers(),
            }
            .build(),
        );
        let pair = fx.a.expect([0, 1]);
        audit_step(
            &mut fx.app,
            a,
            b,
            &pair,
            "wheel: mousemove l0->l1 still live",
        );
        assert_idle_frame(&mut fx.app, a, b, "wheel: final settle");
    });
}

// ════════════════════════════════════════════════════════════════════════
//  TEST 5 — FOCUS choke point (X2): `Runtime::set_focus` routes the transition
//  through `apply_focus_transition_pseudo_state`, flipping `:focus` on the
//  blurred + newly-focused leaf and `mark_paint_dirty`-ing ONLY that pair. The
//  whole-window sabotage of `mark_paint_dirty` makes this RED.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn focus_move_repaints_only_the_focus_changed_pair() {
    on_main(|| {
        let mut fx = build_fixture();
        let (a, b) = (fx.a.id, fx.b.id);
        assert!(
            matches!(settle(&mut fx.app, a, b), NextWake::Idle),
            "premise: settle Idle"
        );

        let mut focused: Option<usize> = None;

        // Adjacent-only focus walk (same damage-bbox tightness as hover).
        let order = adjacent_walk(scaled(6));

        for &k in &order {
            let target = fx.a.leaves[k];
            fx.app
                .runtime_mut(a)
                .expect("window A runtime")
                .set_focus(Some(target));

            let changed: Vec<usize> = if focused != Some(k) {
                focused.into_iter().chain(std::iter::once(k)).collect()
            } else {
                Vec::new()
            };
            let expected = fx.a.expect(changed);
            audit_step(&mut fx.app, a, b, &expected, &format!("focus A l{k}"));
            focused = Some(k);
            assert_idle_frame(&mut fx.app, a, b, &format!("focus A l{k} settle"));
        }

        // Blur → the focused leaf clears its bit and repaints alone (with root).
        fx.app.runtime_mut(a).expect("window A runtime").blur();
        let expected = fx.a.expect(focused);
        audit_step(&mut fx.app, a, b, &expected, "focus A blur");
        assert_idle_frame(&mut fx.app, a, b, "focus A blur settle");
    });
}
