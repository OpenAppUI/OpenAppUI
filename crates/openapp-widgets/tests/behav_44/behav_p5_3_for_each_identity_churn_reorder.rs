//! phase5.3 p5-3-10 — **B11 state-preservation · B12 minimal-churn · B13 reorder**
//! — the three keyed-diff IDENTITY/CHURN/REORDER behavioral witnesses for the
//! PUBLIC [`openapp_widget::for_each`] node (`ForEach<K>`, PRESERVE-by-key).
//!
//! These three share ONE `for_each` driver (the keyed diff), so they are grouped
//! into this one file per the witness-fan-out rule — each is its own `#[test]`
//! with its own band-aid-immune observable + its own AP#18 revert-replay anchor.
//!
//! ## Why a BEHAVIORAL witness (not source-presence)
//!
//! `for_each`'s SIGNATURE being present (the p5-3-09 source-presence witness
//! `spec_red_p5_3_for_each_api.rs`) CANNOT distinguish a correct keyed diff from
//! one that rebuilds every surviving row on every change, mints on a reorder, or
//! removes a key it should have kept. Only a behavioral witness that drives the
//! production swap and reads the REAL `WidgetId` set + the REAL editable
//! `TextField` state + the REAL arena `len()` delta + the REAL committed `Runtime`
//! bounds can pin the PRESERVE-by-key + minimal-churn + reorder contract (PLAN
//! §5.1 / §2.4 / §8 #1/#2/#3).
//!
//! ## The three observables (band-aid-immune by construction)
//!
//!   - **B11 state-preservation** (PLAN §8 #1 / §5.1): a surviving keyed row holds
//!     an editable [`openapp_widgets::TextField`]; its bound-model TEXT (read via
//!     the `TextFieldHandle::text()` surface) AND its installed `Caret` position
//!     (read via `Caret::position_signal().get()`) are set to a KNOWN sentinel; after an
//!     insert / remove / reorder of a SIBLING key, the surviving row's `WidgetId`
//!     AND the sentinel text + caret SURVIVE UNCHANGED — a REAL editable-state
//!     read, not "the row still exists". A removed key's `WidgetId` is GONE from
//!     BOTH the node's `children()` AND the arena. A `for_each` that rebuilds the
//!     surviving row on every change mints a NEW `WidgetId` and re-runs `view` —
//!     discarding the captured handle's caret sentinel — so B11 RED.
//!   - **B12 minimal-churn** (PLAN §8 #2, Design-4's sharp signal): inserting ONE
//!     key into a 100-key list grows the arena `len()` by EXACTLY 1 (one
//!     `insert_dyn`) and fires the per-item build spy EXACTLY once (only the added
//!     key's `view` ran), with 0 `remove_widget` (all 100 surviving `WidgetId`s
//!     still present). A diff that rebuilds the whole list mints 101 + removes 100
//!     → both the `len()` delta and the build-spy count diverge → RED.
//!   - **B13 reorder** (PLAN §2.4): permuting `[A,B,C] → [C,A,B]` keeps the SAME
//!     `WidgetId` SET, projects the new ORDER into `children()`, mints 0 (arena
//!     `len()` unchanged, build spy did not fire), removes 0, AND re-runs layout —
//!     the post-reorder committed per-row bounds reflect the NEW order (the C row
//!     now sits at the TOP `y`), proving the permutation did NOT ride the
//!     `n_dirty_subtrees == 0` stale-bounds skip gate (runtime.rs ~:5774). A
//!     band-aid that permutes `child_ids` but lets the skip gate re-publish stale
//!     bounds leaves the rows painting in the OLD order → B13 RED.
//!
//! ## AP#18 revert-replay (armed by construction)
//!
//!   - Revert p5-3-09's `IndexMap`-reuse-untouched diff (so it rebuilds surviving
//!     keys instead of moving the cached `SubtreeEntry`) → B11's surviving
//!     `WidgetId` changes / the caret sentinel resets, and B12's build spy fires
//!     for all 100 surviving keys → both re-RED.
//!   - Revert the step-5 force-layout-dirty in `ForEach::rebuild` → B13's reorder
//!     rides the skip gate; the committed bounds stay in the OLD order → B13 RED.
//!
//! ## Why `on_main` + ≥2 frame pumps
//!
//! The `openapp-signals` runtime is main-thread-pinned (`assert_main_thread`); the
//! `on_main` single-worker serializer runs every body on ONE worker thread so the
//! thread-affinity flake (task_7cb0d392) cannot fire. The trigger effect enqueues
//! the rebuild inside `flush()`; the Step-5 drain runs it; deferred removal lands
//! one frame later (`drop_queue` → next-tick `remove_widget_now`) — so we pump ≥2
//! frames + drain after each collection write before any identity/bounds read
//! (PLAN §8).
//!
//! ## Registry
//! docs/build/phase5.3-ReactiveSubtree/INDEX.md (B11/B12/B13).
//!
//! DO NOT delete this file. DO NOT add `#[ignore]`. DO NOT weaken/invert the
//! assertions. RED until p5-3-09's `ForEach<K>` keyed diff lands; GREEN after.

#![forbid(unsafe_code)]

use openapp_widgets_testkit::EditorProbeExt as _;
use std::cell::{Cell, RefCell};
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::Dimension;
use openapp_text::{Caret, CaretPos, EditHistory, TextModelId};
use openapp_widget::{
    for_each, ForEach, LayoutStyle, PaintCtx, Renderable, Runtime, StructuralChildPlacement,
    StructuralPlacement, TaffyStyleContribution, TextModelToken, Widget, WidgetArena,
};
use openapp_widgets::{text_field, TextFieldHandle};

// ── `on_main` single-worker serializer (canonical template) ──────────────────

use openapp_widgets_testkit::on_main;

// ── Geometry ─────────────────────────────────────────────────────────────────

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 400.0,
};

/// The rect the `ForEach` list node occupies — a tall column so its rows stack
/// top-to-bottom with distinct `y` origins (B13 reads the per-row `y`).
const LIST_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 200.0,
        height: 400.0,
    },
};

const ROW_COLOR: Color = Color::rgba(0x30, 0x60, 0xC0, 0xFF);

// ── A simple solid-fill row leaf (a fixed-height block so the column stacks) ──

struct RowLeaf {
    /// Bumped once per BUILD of this leaf — the per-item build spy (B12/B13).
    build_spy: Rc<Cell<u32>>,
}
impl RowLeaf {
    fn new(build_spy: Rc<Cell<u32>>) -> Self {
        build_spy.set(build_spy.get() + 1);
        Self {
            build_spy: build_spy.clone(),
        }
    }
}
impl Renderable for RowLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(ROW_COLOR));
    }
}
impl Widget for RowLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 200.0,
            height: 40.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        // `build_spy` is read only via the per-instance increment in `new`;
        // keep a reference so the field is genuinely used (not dead).
        let _ = &self.build_spy;
        "RowLeaf"
    }
}

// ForEach accepts boxed widgets; the arena's canonical box erasure mounts the
// real row directly.

// ── Root: places the `ForEach` node at LIST_RECT (the four-state-pixel scaffold) ─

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
        // Place the single `ForEach` child at LIST_RECT (live ids only).
        Some(StructuralPlacement::new(
            self.ids
                .iter()
                .map(|&id| StructuralChildPlacement::new(id, LIST_RECT))
                .collect(),
        ))
    }
}

// ── Shared driving harness ────────────────────────────────────────────────────

/// Mount a `ForEach<K>` keyed on `items` under the Root at LIST_RECT; install the
/// trigger (the production app does this after mounting). `view` builds each row.
/// Returns `(runtime, for_each_node_id)`.
fn build_runtime<T, K, W>(
    raw: u64,
    items: Signal<Vec<T>>,
    key: impl Fn(&T) -> K + 'static,
    view: impl Fn(&T) -> W + 'static,
) -> (Runtime, WidgetId)
where
    T: Clone + 'static,
    K: Eq + std::hash::Hash + Clone + 'static,
    W: Widget + 'static,
{
    let node: ForEach<K> = for_each(move || items.get(), key, view);

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw).unwrap()));
    let root = Root::new(Box::new(node) as Box<dyn Widget>);
    let (root_id, _) = runtime.insert_dyn_scoped(Box::new(root) as Box<dyn Widget>);
    runtime.set_root(root_id);

    // The `ForEach` is the Root's single child.
    let mut kids = Vec::new();
    runtime.arena().get(root_id).unwrap().children(&mut kids);
    let node_id = kids[0];

    // Install the trigger effect (the production app does this after mounting).
    let queue = runtime.reactive_rebuild_queue_clone_for_test();
    {
        let arena_ref = runtime.arena();
        let w = arena_ref.get(node_id).expect("node resident");
        let node = (w as &dyn ::std::any::Any)
            .downcast_ref::<ForEach<K>>()
            .expect("node is ForEach<K>");
        node.finalize(queue);
    }
    (runtime, node_id)
}

/// The ordered row ids the `ForEach` node currently exposes via `children()`.
fn row_ids<K: Eq + std::hash::Hash + Clone + 'static>(
    rt: &Runtime,
    node_id: WidgetId,
) -> Vec<WidgetId> {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id).expect("node resident");
    let node = (w as &dyn ::std::any::Any)
        .downcast_ref::<ForEach<K>>()
        .expect("node is ForEach<K>");
    let mut out = Vec::new();
    node.children(&mut out);
    out
}

fn pump(rt: &mut Runtime, painter: &mut MockPainter, n: usize) {
    for _ in 0..n {
        rt.tick(&[], VIEWPORT, painter);
    }
}

// ══════════════════════════════════════════════════════════════════════
// B11 — STATE-PRESERVATION: a surviving keyed row's WidgetId + editable
//        TextField state survive a SIBLING insert/remove/reorder; a removed
//        key's WidgetId is GONE.
// ══════════════════════════════════════════════════════════════════════

#[test]
fn b11_surviving_row_widgetid_and_textfield_state_survive_sibling_churn() {
    on_main(|| {
        // The real TextField mounts through the arena's `__register_text_model`
        // hook, which allocates a Caret from a registry-minted token — so the
        // text-model registry factory MUST be installed (else the token is 0 and
        // `TextModelId::from_token` panics). Mirrors the runtime+TextField tests.
        openapp_text::install_default_text_model_registry_factory();
        let scope = SignalScope::new();
        scope.run(|| {
            // Items keyed by a stable char key. Row 'B' holds an editable TextField.
            let items = Signal::new(vec!['A', 'B', 'C']);

            // The captured handle of row 'B' (the editable observable) — stored by
            // `view` when it builds the 'B' row, so the harness can read its model
            // text + caret across the churn. Only 'B' installs a caret + handle.
            let b_handle: Rc<
                RefCell<Option<TextFieldHandle<EditHistory<openapp_text::GapBuffer>>>>,
            > = Rc::new(RefCell::new(None));
            let b_handle_for_view = b_handle.clone();

            let view = move |k: &char| -> Box<dyn Widget> {
                if *k == 'B' {
                    // Build a REAL editable TextField, capture its handle, and
                    // install a caret bound to a synthetic model id. PRESERVE-by-key
                    // must keep THIS handle (its underlying Rc<RefCell<M>> + the
                    // shared caret cell) alive across the churn — `view` is NOT
                    // re-run for a surviving key. The SENTINEL text + caret are
                    // seeded by the harness AFTER the initial settle (below) so
                    // they survive any registration-path caret (re)allocation.
                    let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
                    let handle = builder.handle();
                    let widget = builder.build();
                    let caret = Caret::new(TextModelId::from_token(TextModelToken::new(777)));
                    widget.probe().install_caret(caret);
                    *b_handle_for_view.borrow_mut() = Some(handle);
                    Box::new(widget)
                } else {
                    // A trivial leaf for the sibling rows (no editable state — they
                    // exist only to be churned).
                    Box::new(RowLeaf::new(Rc::new(Cell::new(0))))
                }
            };

            let (mut rt, node_id) = build_runtime(1, items.clone(), |k: &char| *k, view);
            let mut painter = MockPainter::new();

            // Settle the initial build; then seed the SENTINEL on row 'B's handle
            // (AFTER settle so it is unaffected by the arena's `__register_text_model`
            // caret allocation, which fires during the insert pass).
            pump(&mut rt, &mut painter, 2);
            let handle = b_handle
                .borrow()
                .clone()
                .expect("row B's TextField handle captured during build");
            handle.set_text("hello-B");
            let caret = handle.caret().expect("row B caret installed");
            caret.set_position(CaretPos(4));

            // Capture row B's WidgetId BEFORE any churn.
            let ids0 = row_ids::<char>(&rt, node_id);
            assert_eq!(ids0.len(), 3, "initial: A,B,C resident");
            let b_id = ids0[1];

            // Helper: assert row B's identity + editable state survived.
            let assert_b_survives = |rt: &Runtime, node_id: WidgetId, label: &str| {
                let ids = row_ids::<char>(rt, node_id);
                assert!(
                    ids.contains(&b_id),
                    "B11 {label}: surviving row B's WidgetId {b_id:?} must still be \
                     present in children() after the sibling churn (a rebuild-on-change \
                     diff mints a NEW id here)"
                );
                assert_eq!(
                    handle.text(),
                    "hello-B",
                    "B11 {label}: surviving row B's bound-model TEXT must be UNCHANGED \
                     (a rebuilt row would re-run `view` and discard this sentinel)"
                );
                let c = handle.caret().expect("row B caret still installed");
                assert_eq!(
                    c.position_signal().get(),
                    CaretPos(4),
                    "B11 {label}: surviving row B's caret position must be UNCHANGED \
                     (a rebuilt row would mint a fresh caret at 0)"
                );
            };

            // (i) INSERT a sibling D: [A,B,C] -> [A,B,C,D].
            items.set(vec!['A', 'B', 'C', 'D']);
            pump(&mut rt, &mut painter, 2);
            rt.drain_drop_queue_for_test_support();
            pump(&mut rt, &mut painter, 2);
            assert_b_survives(&rt, node_id, "after insert sibling D");

            // (ii) REMOVE a sibling A: [A,B,C,D] -> [B,C,D]. Capture A's id first.
            let a_id = row_ids::<char>(&rt, node_id)[0];
            items.set(vec!['B', 'C', 'D']);
            pump(&mut rt, &mut painter, 2);
            rt.drain_drop_queue_for_test_support();
            pump(&mut rt, &mut painter, 2);
            assert_b_survives(&rt, node_id, "after remove sibling A");
            // The removed key's WidgetId is GONE from BOTH children() AND the arena.
            assert!(
                !row_ids::<char>(&rt, node_id).contains(&a_id),
                "B11: removed key A's WidgetId {a_id:?} must be GONE from children()"
            );
            assert!(
                rt.arena().get(a_id).is_none(),
                "B11: removed key A's WidgetId {a_id:?} must be GONE from the arena"
            );

            // (iii) REORDER to [C,B,D]: same set, new order — B still survives.
            items.set(vec!['C', 'B', 'D']);
            pump(&mut rt, &mut painter, 2);
            rt.drain_drop_queue_for_test_support();
            pump(&mut rt, &mut painter, 2);
            assert_b_survives(&rt, node_id, "after reorder to [C,B,D]");
            // B is now the SECOND row in the new order.
            let ids_final = row_ids::<char>(&rt, node_id);
            assert_eq!(
                ids_final.get(1).copied(),
                Some(b_id),
                "B11: after reorder [C,B,D], row B's (preserved) id must sit at index 1"
            );
        });
    });
}

// ══════════════════════════════════════════════════════════════════════
// B12 — MINIMAL-CHURN: insert ONE key into a 100-key list -> EXACTLY 1
//        insert_dyn (arena len +1) + 1 build-spy fire + 0 remove_widget.
// ══════════════════════════════════════════════════════════════════════

#[test]
fn b12_insert_one_into_hundred_churns_exactly_one() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // 100 keys, 0..100.
            let initial: Vec<u32> = (0..100).collect();
            let items = Signal::new(initial);

            // Per-item build spy: bumped once per RowLeaf build. A whole-list
            // rebuild fires it 100 (initial) + 101 (after insert); a minimal diff
            // fires it 100 + 1.
            let build_spy = Rc::new(Cell::new(0u32));
            let spy_for_view = build_spy.clone();
            let view = move |_k: &u32| -> RowLeaf { RowLeaf::new(spy_for_view.clone()) };

            let (mut rt, node_id) = build_runtime(2, items.clone(), |k: &u32| *k, view);
            let mut painter = MockPainter::new();

            // Settle the initial 100-row build.
            pump(&mut rt, &mut painter, 2);
            let arena_before = rt.arena().len();
            let spy_after_initial = build_spy.get();
            let ids_before = row_ids::<u32>(&rt, node_id);
            assert_eq!(ids_before.len(), 100, "initial: 100 rows resident");
            assert_eq!(
                spy_after_initial, 100,
                "initial build must fire the build spy exactly 100 times (one per row)"
            );

            // INSERT one new key (1000) at an arbitrary position (the middle).
            let mut next: Vec<u32> = (0..50).collect();
            next.push(1000);
            next.extend(50..100);
            items.set(next);
            pump(&mut rt, &mut painter, 2);
            rt.drain_drop_queue_for_test_support();
            pump(&mut rt, &mut painter, 2);

            let arena_after = rt.arena().len();
            let ids_after = row_ids::<u32>(&rt, node_id);

            // EXACTLY 1 insert_dyn: the arena grew by exactly 1 slot.
            assert_eq!(
                arena_after,
                arena_before + 1,
                "B12: inserting ONE key must grow the arena by EXACTLY 1 (one \
                 insert_dyn); arena_before={arena_before}, arena_after={arena_after}. \
                 A whole-list rebuild grows it transiently by ~100 + leaves a \
                 different steady-state."
            );
            // The per-item build spy fired EXACTLY once more (only the added key
            // ran `view`).
            assert_eq!(
                build_spy.get(),
                spy_after_initial + 1,
                "B12: only the ONE added key's `view` may run — the build spy must \
                 advance by EXACTLY 1 (got {} total, expected {}). A rebuild-all diff \
                 re-runs `view` for all 101 keys.",
                build_spy.get(),
                spy_after_initial + 1
            );
            // 0 remove_widget: all 100 original surviving WidgetIds are still present.
            assert_eq!(
                ids_after.len(),
                101,
                "B12: 101 rows after the single insert"
            );
            for old in &ids_before {
                assert!(
                    ids_after.contains(old),
                    "B12: every one of the 100 surviving keys' WidgetIds must still be \
                     present (0 remove_widget) — missing {old:?}"
                );
            }
        });
    });
}

// ══════════════════════════════════════════════════════════════════════
// B13 — REORDER: [A,B,C] -> [C,A,B]: same WidgetId SET, new paint order,
//        0 mints, 0 remove_widget, AND layout re-ran (committed bounds
//        reflect the new order — the permutation did NOT skip layout).
// ══════════════════════════════════════════════════════════════════════

#[test]
fn b13_reorder_permutes_with_zero_mints_and_layout_reruns() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let items = Signal::new(vec!['A', 'B', 'C']);

            let build_spy = Rc::new(Cell::new(0u32));
            let spy_for_view = build_spy.clone();
            let view = move |_k: &char| -> RowLeaf { RowLeaf::new(spy_for_view.clone()) };

            let (mut rt, node_id) = build_runtime(3, items.clone(), |k: &char| *k, view);
            let mut painter = MockPainter::new();

            // Settle the initial [A,B,C] build.
            pump(&mut rt, &mut painter, 2);
            let arena_before = rt.arena().len();
            let spy_before = build_spy.get();
            let ids_before = row_ids::<char>(&rt, node_id);
            assert_eq!(ids_before.len(), 3, "initial: A,B,C resident");
            let (a_id, b_id, c_id) = (ids_before[0], ids_before[1], ids_before[2]);

            // Read the initial per-row committed bounds — A above B above C.
            let bounds = rt.bounds_for_test_support();
            let a_y0 = bounds.get(a_id).expect("A bounds").origin.y;
            let b_y0 = bounds.get(b_id).expect("B bounds").origin.y;
            let c_y0 = bounds.get(c_id).expect("C bounds").origin.y;
            assert!(
                a_y0 < b_y0 && b_y0 < c_y0,
                "B13 setup: initial order A<B<C by y (a_y={a_y0}, b_y={b_y0}, c_y={c_y0})"
            );

            // PERMUTE to [C,A,B].
            items.set(vec!['C', 'A', 'B']);
            pump(&mut rt, &mut painter, 2);
            rt.drain_drop_queue_for_test_support();
            pump(&mut rt, &mut painter, 2);

            // Same WidgetId SET (every original id still present, none added).
            let ids_after = row_ids::<char>(&rt, node_id);
            assert_eq!(ids_after.len(), 3, "B13: still 3 rows after reorder");
            for id in [a_id, b_id, c_id] {
                assert!(
                    ids_after.contains(&id),
                    "B13: reorder must KEEP the same WidgetId set — {id:?} vanished"
                );
            }
            // New ORDER in children(): [C,A,B].
            assert_eq!(
                ids_after,
                vec![c_id, a_id, b_id],
                "B13: children() must project the NEW permuted order [C,A,B]"
            );
            // 0 mints: arena unchanged + build spy did not fire.
            assert_eq!(
                rt.arena().len(),
                arena_before,
                "B13: a pure reorder must mint 0 widgets (arena len unchanged)"
            );
            assert_eq!(
                build_spy.get(),
                spy_before,
                "B13: a pure reorder must NOT re-run `view` (build spy unchanged)"
            );

            // LAYOUT RE-RAN: the committed bounds now reflect the NEW order — C is
            // at the TOP (smallest y), then A, then B. This is the band-aid-immune
            // arm: a diff that permutes child_ids but lets the n_dirty_subtrees==0
            // skip gate re-publish stale bounds leaves the OLD order on screen.
            let bounds = rt.bounds_for_test_support();
            let c_y1 = bounds.get(c_id).expect("C bounds after").origin.y;
            let a_y1 = bounds.get(a_id).expect("A bounds after").origin.y;
            let b_y1 = bounds.get(b_id).expect("B bounds after").origin.y;
            assert!(
                c_y1 < a_y1 && a_y1 < b_y1,
                "B13: after [C,A,B] reorder, layout must RE-RUN so committed bounds \
                 follow the new order C<A<B by y (c_y={c_y1}, a_y={a_y1}, b_y={b_y1}). \
                 Stale bounds (the skip gate swallowed the permutation) would keep the \
                 OLD A<B<C order — re-RED on reverting the step-5 force-layout-dirty."
            );
            // And C genuinely MOVED from the bottom to the top.
            assert!(
                c_y1 < c_y0,
                "B13: row C must have MOVED UP (c_y went {c_y0} -> {c_y1})"
            );
        });
    });
}
