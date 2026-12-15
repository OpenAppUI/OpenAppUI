//! **G74 / Card P2 — the Inactive per-keystroke dirty walk builds NO
//! `AccessibilityNode`.**
//!
//! ## What this pins
//!
//! GAPS G74 (`CoWriterOA/docs/GAPS.md`): with an AccessKit adapter installed
//! and reporting the `Inactive` demand phase (the shipped VoiceOver-off steady
//! state), `Runtime::apply_pending_signal_dirty` — the per-keystroke dirty walk
//! — historically probed `Widget::accessibility().is_some()` on every dirtied
//! widget purely to decide whether to seed `ax_dirty_set`. `has_published_ax`
//! is always `false` while Inactive (the publish step never populates
//! `ax_published_nodes`), so the `||` fallback BUILT the widget's whole
//! `AccessibilityNode` on every keystroke just to read a boolean. For
//! `RichDocArea` that node carries the entire document (a consumer measured
//! ~0.17 ms + two 600 KB allocations per character at 299 pages) — and nothing
//! consumes `ax_dirty_set` while Inactive, so the work is dead.
//!
//! The fix gates the whole AX-dirty propagation in `apply_pending_signal_dirty`
//! on `!ax_demand_inactive()`.
//!
//! ## Band-aid-immune observable
//!
//! The fixture widgets flip / bump a shared counter INSIDE their own
//! `accessibility()` — an honest per-construction observable (each call
//! constructs exactly one node), not a timing. The ONLY caller of
//! `accessibility()` on the dirty walk is the `is_some()` probe under test, so
//! the counter can only stay `0` if that probe genuinely does not run. A
//! band-aid cannot cheat: to learn `is_some()` it must call `accessibility()`.
//!
//! The arms cross-check that the keystroke really dirtied the widget (the
//! signal write flipped `paint_dirty` / `layout_dirty`), so "no build" is
//! "built nothing", not "nothing happened". The Incremental arms assert the
//! pre-gate behavior verbatim — `accessibility()` IS built and `ax_dirty_set`
//! IS seeded — so the gate cannot regress the publishing path.
//!
//! ## AP#18 load-bearing
//!
//! Reverting the four `!ax_inactive` guards in `apply_pending_signal_dirty`
//! reds `inactive_paint_only_*` and `inactive_layout_affecting_*`
//! (`accessibility()` is built again / `ax_dirty_set` is seeded again while
//! Inactive).
//!
//! ## DO NOT WEAKEN
//!
//! Do not drop the "field actually changed" cross-checks (they make the
//! zero-build assertion honest), do not relax the Inactive count to `>= 0`, and
//! do not delete the Incremental "still builds + still seeds" arms (they are
//! the byte-identical guarantee).

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::Mutex;

use openapp_a11y::AxRole;
use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::adapter_handle::{AdapterBackend, AdapterDemand, AdapterHandle};
use openapp_widget::register_action_handler;
use openapp_widget::{AccessibilityNode, PaintCtx, Renderable, Runtime, Widget};

// ── Singleton main-thread worker (the SignalRuntime is thread-affine). ──

use openapp_test_worker::on_main;

// ── Demand-controlled backend (the genuine production sink). ──
struct GateBackend {
    demand: Arc<Mutex<AdapterDemand>>,
}

impl openapp_widget::AdapterBackendSeal for GateBackend {}
impl AdapterBackend for GateBackend {
    fn update_if_active(&self, _update: openapp_widget::AxTreeUpdate) {}
    fn demand(&self) -> AdapterDemand {
        *self.demand.lock().expect("demand mutex poisoned")
    }
}

fn install_adapter(runtime: &mut Runtime, demand: AdapterDemand) {
    let backend = Box::new(GateBackend {
        demand: Arc::new(Mutex::new(demand)),
    });
    let router = Arc::new(register_action_handler(|_req| {}));
    runtime.set_adapter_handle(AdapterHandle::new(backend, router));
}

// ── Fixtures: AX-publishing leaves whose `accessibility()` bumps a
//    shared construction counter — the band-aid-immune "did the dirty
//    walk build a node?" observable. ──

/// Reads its content signal from `paint()` ONLY, so a signal write takes the
/// `FieldTag::PaintOnly` dirty-walk arm (the `RichDocArea` keystroke shape:
/// content changes that the paged tier keeps paint-only).
struct PaintOnlyAxLeaf {
    content: Signal<u32>,
    builds: Rc<Cell<usize>>,
}

impl Renderable for PaintOnlyAxLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Registers the `(id, content, PaintOnly)` subscription edge.
        let _ = self.content.get();
    }
}

impl Widget for PaintOnlyAxLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 40.0,
            height: 20.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        // The G74 cost: every call constructs a node. Count it.
        self.builds.set(self.builds.get() + 1);
        Some(
            AccessibilityNode::new(AxRole::Paragraph)
                .with_name(Some("paint-only ax leaf".to_string())),
        )
    }
}

/// Reads its content signal from `layout()`, so a signal write takes the
/// `FieldTag::LayoutAffecting` dirty-walk arm (whose `ax_dirty_set` insert is
/// UNCONDITIONAL — no `is_some()` probe — so this fixture pins that the gate
/// covers that arm too, not only the `is_some()`-probing arms).
struct LayoutAxLeaf {
    content: Signal<u32>,
    builds: Rc<Cell<usize>>,
}

impl Renderable for LayoutAxLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for LayoutAxLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    // The connected reconcile pass registers layout-feeding edges through this
    // hook (not the `layout()` body — the `LayoutReader` BT-6 precedent). Read
    // `content` here under the reconcile's `LayoutAffecting` guard so a write
    // takes the LayoutAffecting dirty-walk arm; the size DEPENDS on the signal
    // so the T1 same-size downgrade misses and the full arm runs.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        let extra = (self.content.get() % 7) as f32;
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 40.0 + extra,
            height: 20.0,
        }))
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        self.builds.set(self.builds.get() + 1);
        Some(
            AccessibilityNode::new(AxRole::Paragraph).with_name(Some("layout ax leaf".to_string())),
        )
    }
}

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 120.0,
};

/// Build a runtime rooted at a `PaintOnlyAxLeaf`, drive one layout+paint to
/// register the subscription edge + clear the birth dirty bits, then RESET the
/// build counter. Returns `(runtime, leaf_id, content_signal, builds)`.
fn setup_paint_only() -> (Runtime, WidgetId, Signal<u32>, Rc<Cell<usize>>) {
    let content = Signal::new(0u32);
    let builds = Rc::new(Cell::new(0usize));
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
    let leaf = PaintOnlyAxLeaf {
        content: content.clone(),
        builds: Rc::clone(&builds),
    };
    let (leaf_id, _h) = runtime.arena_mut().insert(Box::new(leaf));
    runtime.set_root(leaf_id);
    runtime.layout(VIEWPORT);
    let mut spy = openapp_paint::test_support::MockPainter::default();
    runtime.paint(&mut spy);
    // Any builds during setup are not what we are measuring.
    builds.set(0);
    (runtime, leaf_id, content, builds)
}

fn setup_layout() -> (Runtime, WidgetId, Signal<u32>, Rc<Cell<usize>>) {
    let content = Signal::new(0u32);
    let builds = Rc::new(Cell::new(0usize));
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(2).unwrap()));
    let leaf = LayoutAxLeaf {
        content: content.clone(),
        builds: Rc::clone(&builds),
    };
    let (leaf_id, _h) = runtime.arena_mut().insert(Box::new(leaf));
    runtime.set_root(leaf_id);
    runtime.layout(VIEWPORT);
    let mut spy = openapp_paint::test_support::MockPainter::default();
    runtime.paint(&mut spy);
    builds.set(0);
    (runtime, leaf_id, content, builds)
}

// ════════════════════════════════════════════════════════════════════════

/// **CORE (G74): an INACTIVE-adapter keystroke BURST builds ZERO AX nodes.**
/// The dirty walk never consults `accessibility()`, and `ax_dirty_set` stays
/// empty (the dead bookkeeping is skipped) — even though every write really
/// flipped `paint_dirty`.
#[test]
fn inactive_paint_only_dirty_walk_builds_no_ax_node_across_burst() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut runtime, leaf_id, content, builds) = setup_paint_only();
            install_adapter(&mut runtime, AdapterDemand::Inactive);

            // A burst of keystrokes: write, drain the dirty walk (via the
            // real per-frame `flush_signals`, which calls
            // `drain_pending_signal_dirty` → `apply_pending_signal_dirty` and
            // does NOT publish), repeat.
            for k in 1..=6u32 {
                content.set(k);
                let _ = runtime.flush_signals();

                // The write really landed as a PaintOnly dirty.
                let bits = runtime
                    .arena()
                    .dirty_bits_for(leaf_id)
                    .expect("leaf has a dirty-bits sidecar");
                assert!(
                    bits.paint_dirty(),
                    "precondition: keystroke #{k} must flip paint_dirty, so a \
                     zero build is 'built nothing', not 'nothing happened'"
                );
            }

            assert_eq!(
                builds.get(),
                0,
                "G74 CORE: an Inactive dirty walk must build NO AccessibilityNode \
                 across a keystroke burst — the book-scale per-keystroke build \
                 this card removes; got {} builds",
                builds.get()
            );
            assert!(
                runtime.ax_state_for_test().ax_dirty_set().is_empty(),
                "G74: while Inactive the dirty walk must seed nothing into \
                 ax_dirty_set (nothing consumes it until VoiceOver activates, \
                 and the activation FullTree rebuilds the whole arena)"
            );
        });
    });
}

/// **Byte-identical Incremental: the SAME keystroke DOES build + DOES seed.**
/// Proves the gate did not blind the publishing path — with an active client
/// the `is_some()` probe runs (node built) and `ax_dirty_set` gains the leaf,
/// exactly as before the gate.
#[test]
fn incremental_paint_only_dirty_walk_still_builds_and_seeds() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut runtime, leaf_id, content, builds) = setup_paint_only();
            install_adapter(&mut runtime, AdapterDemand::Incremental);

            content.set(1);
            let _ = runtime.flush_signals();

            let bits = runtime
                .arena()
                .dirty_bits_for(leaf_id)
                .expect("leaf has a dirty-bits sidecar");
            assert!(
                bits.paint_dirty(),
                "precondition: the write flipped paint_dirty"
            );

            assert!(
                builds.get() >= 1,
                "Incremental parity: the dirty walk must build the node via the \
                 is_some() probe (has_published_ax is empty pre-publish), exactly \
                 as the pre-gate pipeline did; got {} builds",
                builds.get()
            );
            assert!(
                runtime
                    .ax_state_for_test()
                    .ax_dirty_set()
                    .contains(&leaf_id),
                "Incremental parity: the dirty walk must seed the leaf into \
                 ax_dirty_set so the tick's step-10 publish re-emits it"
            );
        });
    });
}

/// **No-adapter (missing handle) == Incremental — the headless-gate parity
/// (G75).** A `None` handle must keep the pre-gate behavior byte-identical: the
/// node is built and seeded.
#[test]
fn no_adapter_dirty_walk_builds_and_seeds_like_incremental() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut runtime, leaf_id, content, builds) = setup_paint_only();
            // No install_adapter call — adapter_handle stays None.

            content.set(1);
            let _ = runtime.flush_signals();

            assert!(
                builds.get() >= 1,
                "G75 parity: a missing handle is treated as Incremental — the \
                 dirty walk must still build the node (byte-identical to the \
                 pre-gate no-adapter path); got {} builds",
                builds.get()
            );
            assert!(
                runtime
                    .ax_state_for_test()
                    .ax_dirty_set()
                    .contains(&leaf_id),
                "G75 parity: a missing handle must still seed ax_dirty_set"
            );
        });
    });
}

/// **The LayoutAffecting arm's UNCONDITIONAL `ax_dirty_set` insert is also
/// gated.** While Inactive a layout-affecting keystroke seeds NOTHING (and,
/// because that arm has no `is_some()` probe, this specifically pins the
/// separate `if !ax_inactive` guard on that insert).
#[test]
fn inactive_layout_affecting_dirty_walk_seeds_nothing() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut runtime, leaf_id, content, _builds) = setup_layout();
            install_adapter(&mut runtime, AdapterDemand::Inactive);

            // A distinct value forces a re-measure (T1 same-size downgrade
            // misses), so the full LayoutAffecting arm runs.
            content.set(3);
            let _ = runtime.flush_signals();

            let bits = runtime
                .arena()
                .dirty_bits_for(leaf_id)
                .expect("leaf has a dirty-bits sidecar");
            assert!(
                bits.layout_dirty(),
                "precondition: the layout-read write must flip layout_dirty, so \
                 a zero seed is 'skipped', not 'the arm never ran'"
            );
            assert!(
                runtime.ax_state_for_test().ax_dirty_set().is_empty(),
                "G74: the LayoutAffecting arm's unconditional ax_dirty_set insert \
                 must be skipped while Inactive"
            );
        });
    });
}

/// **Byte-identical Incremental for the LayoutAffecting arm: it DOES seed.**
#[test]
fn incremental_layout_affecting_dirty_walk_seeds_leaf() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut runtime, leaf_id, content, _builds) = setup_layout();
            install_adapter(&mut runtime, AdapterDemand::Incremental);

            content.set(3);
            let _ = runtime.flush_signals();

            assert!(
                runtime
                    .ax_state_for_test()
                    .ax_dirty_set()
                    .contains(&leaf_id),
                "Incremental parity: the LayoutAffecting arm must still seed the \
                 leaf into ax_dirty_set (byte-identical to the pre-gate pipeline)"
            );
        });
    });
}
