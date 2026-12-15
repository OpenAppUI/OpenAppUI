//! The unified dynamic contract: branch-local state resets, explicit state
//! survives key changes, seeding has a reactive-flush boundary, and teardown
//! releases node-owned state. Computed sources must preserve equal-key branches
//! and track dependency changes without subscribing to reads in the builder.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::{derived, ReadSignal, Signal, SignalRuntime, SignalScope};
use openapp_widget::{dynamic, Dynamic, PaintCtx, Renderable, Runtime, Widget, WidgetId};

// ── `on_main` single-worker serializer (canonical template) ──────────────────

use openapp_test_worker::on_main;

// ── Fixture ──────────────────────────────────────────────────────────────────

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 200.0,
};

/// A leaf that records what the build closure OBSERVED the state to be at build
/// time. That is the load-bearing observable: it proves the value the FRESHLY
/// BUILT widgets see, not merely what an outside handle reads afterwards.
struct ObservingLeaf {
    observed_at_build: i32,
}
impl Renderable for ObservingLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ObservingLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 10.0,
            height: 10.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ObservingLeaf"
    }
}

/// A leaf that paints nothing and holds nothing — the "other arm" of a parent
/// switch (arm 4's teardown driver).
struct EmptyLeaf;
impl Renderable for EmptyLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for EmptyLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "EmptyLeaf"
    }
}

/// The caller-defined node-lifetime controller — the typical `S`: a small
/// struct of `Signal`s.
struct Ctl {
    value: Signal<i32>,
}

/// Arm 3b's controller: the seeded signal PLUS a NODE-LIFETIME `derived` over
/// it — the realistic "controller with a projection" shape (`value` is the
/// buffer, `doubled` is what a `text(..)` in the view would render).
struct SeedCtl {
    value: Signal<i32>,
    doubled: ReadSignal<i32>,
}

/// Arm 3b's leaf. Records when the frame's layout pass consults its size door
/// — the moment the frame actually consults the widget (heat 3 / U5-1: was
/// `Renderable::layout`) — what a freshly built widget reads through each of
/// the three routes to the seeded value.
struct FreshnessLeaf {
    /// The seeded [`Signal`] itself.
    direct: Signal<i32>,
    /// A `derived` minted OUTSIDE `build` and carried on the node-lifetime
    /// state — the shape the doc's freshness clause is about.
    node_derived: ReadSignal<i32>,
    /// A `derived` minted INSIDE `build` — a fresh registration, computed
    /// eagerly. The documented escape hatch.
    build_derived: ReadSignal<i32>,
    /// `(direct, node_derived, build_derived)` per size-door call.
    log: Rc<RefCell<Vec<(i32, i32, i32)>>>,
}
impl Renderable for FreshnessLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FreshnessLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FreshnessLeaf"
    }

    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        self.log.borrow_mut().push((
            self.direct.get(),
            self.node_derived.get(),
            self.build_derived.get(),
        ));
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 10.0,
            height: 10.0,
        }))
    }
}

fn pump(rt: &mut Runtime, painter: &mut MockPainter, n: usize) {
    for _ in 0..n {
        rt.tick(&[], VIEWPORT, painter);
    }
}

/// Drain first so sibling-test residue never skews a count delta (the
/// `v2_ownership_witnesses` idiom).
fn settled_count() -> usize {
    SignalRuntime::drain_graveyard();
    SignalRuntime::signal_count()
}

/// Mount `node` as the window root and install its reactive trigger.
fn mount_root(rt: &mut Runtime, node: Dynamic<i32>) -> WidgetId {
    let (node_id, _h) = rt.arena_mut().insert_dyn(Box::new(node));
    rt.set_root(node_id);
    let queue = rt.reactive_rebuild_queue_clone_for_test();
    {
        let arena_ref = rt.arena();
        let w = arena_ref.get(node_id).expect("node resident");
        (w as &dyn ::std::any::Any)
            .downcast_ref::<Dynamic<i32>>()
            .expect("node is Dynamic<i32>")
            .finalize(queue);
    }
    node_id
}

/// The single child id of a `Dynamic<i32>` resident at `node_id`.
fn dynamic_child_id(rt: &Runtime, node_id: WidgetId) -> Option<WidgetId> {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id)?;
    let node = (w as &dyn ::std::any::Any).downcast_ref::<Dynamic<i32>>()?;
    let mut kids = Vec::new();
    node.children(&mut kids);
    kids.first().copied()
}

/// What the currently-mounted child observed at ITS build time.
fn child_observed(rt: &Runtime, node_id: WidgetId) -> Option<i32> {
    let child_id = dynamic_child_id(rt, node_id)?;
    let arena_ref = rt.arena();
    let cw = arena_ref.get(child_id)?;
    (cw as &dyn ::std::any::Any)
        .downcast_ref::<ObservingLeaf>()
        .map(|l| l.observed_at_build)
}

// ═════════════════════════════════════════════════════════════════════════════
// ARM 1 — CONTRAST: plain `dynamic`, state minted INSIDE `build`, RESETS.
// ═════════════════════════════════════════════════════════════════════════════

/// The footgun `dynamic` exists to avoid, pinned as a CONTRACT: a `Signal`
/// minted inside a `dynamic` build closure is a FRESH cell on every rebuild, so
/// an edit made through the previously-minted handle is silently discarded.
///
/// This is also the RED-shaped baseline for arm 2: identical driver, identical
/// frame pumping, opposite outcome. A band-aid that "fixed" arm 2 by weakening
/// the driver would flip this arm too.
#[test]
fn b1_contrast_state_minted_inside_dynamic_build_is_reset_on_rebuild() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xB101).expect("nz")));
            let mut painter = MockPainter::new();

            let key = Signal::new(0_i32);
            // The handle of whatever cell the MOST RECENT build minted. This is
            // how app code would hold onto build-minted state (a text field's
            // buffer handed to the widget) — and it is exactly what silently
            // becomes a different cell each rebuild.
            let latest: Rc<RefCell<Option<Signal<i32>>>> = Rc::new(RefCell::new(None));

            let node: Dynamic<i32> = dynamic(key.clone(), (), {
                let latest = Rc::clone(&latest);
                move |_k: &i32, _| {
                    // THE FOOTGUN: minted INSIDE `build`.
                    let s = Signal::new(0_i32);
                    *latest.borrow_mut() = Some(s.clone());
                    ObservingLeaf {
                        observed_at_build: s.get(),
                    }
                }
            });
            let node_id = mount_root(&mut rt, node);
            pump(&mut rt, &mut painter, 2);

            // EDIT — as a text field / toggle would.
            let handle_before = latest.borrow().clone().expect("initial build ran");
            handle_before.set(999);
            pump(&mut rt, &mut painter, 2);
            assert_eq!(
                handle_before.get(),
                999,
                "CONTRAST setup: the edit lands while the key is unchanged"
            );

            // FLIP the key — the subtree rebuilds.
            key.set(1);
            pump(&mut rt, &mut painter, 2);

            let handle_after = latest.borrow().clone().expect("rebuild ran");
            assert_eq!(
                handle_after.get(),
                0,
                "CONTRAST (LOAD-BEARING): a `Signal` minted INSIDE a `dynamic` build \
                 closure is RE-MINTED on every rebuild — the edit (999) is silently \
                 discarded and the fresh cell reads its initial 0. This is the reset \
                 `dynamic` exists to avoid; if this ever reads 999, `dynamic` \
                 grew per-node state and the whole B1 premise needs re-deriving."
            );
            assert_eq!(
                child_observed(&rt, node_id),
                Some(0),
                "CONTRAST: the freshly built widget likewise observes the reset value"
            );
            // The OLD handle still reads its own edit — proving these are two
            // DIFFERENT cells, not one cell that got reset. (V2: the cell rides
            // the handle, so the old one is still alive and still holds 999.)
            assert_eq!(
                handle_before.get(),
                999,
                "CONTRAST: the pre-flip handle still reads 999 — the rebuild minted a \
                 SECOND cell rather than resetting the first. That is precisely why \
                 nothing panics and nothing warns."
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════════
// ARM 2 — PERSISTENCE: `dynamic` state survives key flips.
// ═════════════════════════════════════════════════════════════════════════════

/// `dynamic` state is edited, the key is flipped AWAY and BACK, and the
/// state survives BOTH rebuilds — read through the caller's handle AND through
/// what the freshly built widgets observe.
#[test]
fn b1_dynamic_with_state_survives_key_flip_away_and_back() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xB102).expect("nz")));
            let mut painter = MockPainter::new();

            let key = Signal::new(0_i32);
            // Node-lifetime state — minted ONCE, moved into the node.
            let value = Signal::new(0_i32);
            let builds = Rc::new(Cell::new(0_usize));

            let node: Dynamic<i32> = dynamic(
                key.clone(),
                Ctl {
                    value: value.clone(),
                },
                {
                    let builds = Rc::clone(&builds);
                    move |_k: &i32, s: &Ctl| {
                        builds.set(builds.get() + 1);
                        // NO seed here — this arm is pure persistence.
                        ObservingLeaf {
                            observed_at_build: s.value.get(),
                        }
                    }
                },
            );
            let node_id = mount_root(&mut rt, node);
            pump(&mut rt, &mut painter, 2);

            assert_eq!(
                child_observed(&rt, node_id),
                Some(0),
                "PERSISTENCE setup: the initial build observes the initial state"
            );

            // EDIT.
            value.set(999);
            pump(&mut rt, &mut painter, 2);

            // FLIP AWAY (0 → 1) — rebuild #1.
            key.set(1);
            pump(&mut rt, &mut painter, 2);
            assert_eq!(
                value.get(),
                999,
                "PERSISTENCE (LOAD-BEARING): moved-in state must SURVIVE the first \
                 rebuild. A 0 here means the state was re-minted — i.e. `dynamic` \
                 stopped threading the caller's `S` into the node-owned build closure."
            );
            assert_eq!(
                child_observed(&rt, node_id),
                Some(999),
                "PERSISTENCE: the widgets built by rebuild #1 must OBSERVE the surviving \
                 edit (not merely leave an outside handle intact)"
            );

            // FLIP BACK (1 → 0) — rebuild #2, the key REVISIT.
            key.set(0);
            pump(&mut rt, &mut painter, 2);
            assert_eq!(
                value.get(),
                999,
                "PERSISTENCE (LOAD-BEARING): the state must survive the flip BACK too — \
                 a key revisit is still a full RESET of the subtree, and the state must \
                 be the one thing that does not reset."
            );
            assert_eq!(
                child_observed(&rt, node_id),
                Some(999),
                "PERSISTENCE: rebuild #2's widgets observe the surviving edit"
            );

            assert_eq!(
                builds.get(),
                3,
                "PERSISTENCE control: exactly THREE builds ran (initial + 2 flips) — the \
                 subtree really was rebuilt twice, so the survival above is not the \
                 vacuous 'nothing happened' false-green. builds={}",
                builds.get()
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════════
// ARM 3 — SEED: the sanctioned idiom, measured.
// ═════════════════════════════════════════════════════════════════════════════

/// Seeding at the top of `build` (`s.value.set(k * 10)`) is what the freshly
/// built widgets observe, across 12 repeated key flips — and it costs exactly
/// one `build` per key change with no cycle-cap trip.
///
/// The two halves this pins:
///
/// * `Signal::set` writes the cell IMMEDIATELY (only subscriber notification is
///   deferred), so the `s.value.get()` later in the SAME `build` — and the
///   widget that read holds — sees the seeded value, never the previous one.
/// * the Step-5 drain that runs `build` sits AFTER `flush_signals`, so the seed
///   is an ordinary write: no re-entrancy, no cap, no rebuild thrash.
#[test]
fn b1_seed_in_build_is_observed_by_the_freshly_built_widgets() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xB103).expect("nz")));
            let mut painter = MockPainter::new();

            let key = Signal::new(0_i32);
            let value = Signal::new(-1_i32);
            let builds = Rc::new(Cell::new(0_usize));

            // `dynamic` — the Signal-keyed sugar; exercising it here
            // keeps BOTH new constructors on a behavioral path.
            let node: Dynamic<i32> = dynamic(
                key.clone(),
                Ctl {
                    value: value.clone(),
                },
                {
                    let builds = Rc::clone(&builds);
                    move |k: &i32, s: &Ctl| {
                        builds.set(builds.get() + 1);
                        // THE SANCTIONED IDIOM — seed per key change.
                        s.value.set(*k * 10);
                        ObservingLeaf {
                            // Read BACK in the same build: the load-bearing
                            // "immediately visible" observable.
                            observed_at_build: s.value.get(),
                        }
                    }
                },
            );
            let node_id = mount_root(&mut rt, node);
            pump(&mut rt, &mut painter, 2);

            assert_eq!(
                child_observed(&rt, node_id),
                Some(0),
                "SEED: the INITIAL build's seed (0 * 10) is already visible to the child \
                 it built — the initial build runs through `register_children`, not the \
                 Step-5 drain, and both must behave the same"
            );

            // 12 repeated flips — well past any plausible cycle cap, and enough
            // that a thrash (rebuild-per-seed feedback) would blow `builds`.
            for k in 1..=12_i32 {
                key.set(k);
                pump(&mut rt, &mut painter, 2);
                assert_eq!(
                    child_observed(&rt, node_id),
                    Some(k * 10),
                    "SEED (LOAD-BEARING): the value seeded at the top of `build` MUST be \
                     what the widgets built in that SAME rebuild pass observe (k={k}, \
                     expected {}). A stale read here means `Signal::set` deferred the \
                     VALUE and not merely the notification — which would make the \
                     documented idiom subtly broken.",
                    k * 10
                );
                assert_eq!(
                    value.get(),
                    k * 10,
                    "SEED: the caller's own handle agrees with what the subtree observed \
                     (k={k})"
                );
            }

            assert_eq!(
                builds.get(),
                13,
                "SEED (LOAD-BEARING): exactly ONE build per key change (1 initial + 12 \
                 flips). More would mean the seed write fed back into the rebuild trigger \
                 — the thrash / cycle-cap hazard this arm exists to rule out. builds={}",
                builds.get()
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════════
// ARM 3b — SEED FRESHNESS BOUNDARY: direct reads fresh, the GRAPH one frame
//          behind. The arm that BOUNDS the sanctioned idiom.
// ═════════════════════════════════════════════════════════════════════════════

/// Arm 3 pins one half of the seed contract — a DIRECT read of the seeded
/// signal is fresh inside the rebuild. This arm pins the OTHER half, which is
/// the half that bounds the hazard: anything that reaches the seeded value
/// through the reactive GRAPH is **one frame behind**.
///
/// The seed write lands AFTER that frame's `flush_signals` has returned (the
/// Step-5 `drain_reactive_rebuilds` placement arm 3 relies on for safety), so
/// the dependent recompute is SCHEDULED, not run. A node-lifetime `derived`
/// over the seeded signal therefore still yields the PREVIOUS key's value on
/// the rebuild frame — including when read at LAYOUT time by a widget the
/// rebuild just built, which is why a `text(derived)` in the rebuilt subtree
/// renders the previous key's value for exactly one frame.
///
/// Why this arm exists: `dynamic`'s rustdoc originally claimed "`derived`
/// reads are fresh on the first frame", in the very section that bounds the
/// sanctioned idiom. It was false, and nothing caught it — arm 3 only measures
/// the direct read-back. This arm is the missing boundary pin: the documented
/// freshness TABLE and this arm's expectations are the same three routes, so
/// the doc cannot drift away from the measurement again without going RED.
///
/// Measured, and asserted, for the key flip `0 → 5` (seed `k * 10`, derived
/// `value * 2`):
///
/// | read                                | rebuild frame | next frame |
/// |-------------------------------------|---------------|------------|
/// | seeded `Signal` direct              | `50` fresh    | `50`       |
/// | node-lifetime `derived`             | `0` STALE     | `100`      |
/// | `derived` minted INSIDE `build`     | `100` fresh   | `100`      |
///
/// Non-vacuity: the stale value (`0`) and the fresh value (`100`) are DIFFERENT
/// and both are asserted, so neither half can pass by coincidence — and the
/// arm is explicit that the staleness lasts EXACTLY one frame (it corrects on
/// the very next layout and then settles), so it is a boundary, not a claim
/// that `derived` is broken.
#[test]
fn b1_seed_build_boundary_settles_before_the_first_frame_paints() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xB105).expect("nz")));
            let mut painter = MockPainter::new();

            let key = Signal::new(0_i32);
            let value = Signal::new(0_i32);
            // NODE-LIFETIME derived — minted ONCE, outside `build`, and carried
            // on the moved-in state. This is the shape the doc clause is about.
            let doubled = derived({
                let value = value.clone();
                move || value.get() * 2
            });

            // What the freshly built widget reads at LAYOUT time, per frame.
            let at_layout: Rc<RefCell<Vec<(i32, i32, i32)>>> = Rc::new(RefCell::new(Vec::new()));
            // What `build` itself reads, right after issuing the seed.
            let in_build: Rc<RefCell<Vec<(i32, i32, i32)>>> = Rc::new(RefCell::new(Vec::new()));

            let node: Dynamic<i32> = dynamic(
                key.clone(),
                SeedCtl {
                    value: value.clone(),
                    doubled: doubled.clone(),
                },
                {
                    let at_layout = Rc::clone(&at_layout);
                    let in_build = Rc::clone(&in_build);
                    move |k: &i32, s: &SeedCtl| {
                        // THE SANCTIONED IDIOM — seed per key change.
                        s.value.set(*k * 10);
                        // The escape hatch: a derived minted INSIDE `build`.
                        // A fresh registration computes eagerly, so this one
                        // sees the seed.
                        let build_derived = derived({
                            let v = s.value.clone();
                            move || v.get() * 2
                        });
                        in_build.borrow_mut().push((
                            s.value.get(),
                            s.doubled.get(),
                            build_derived.get(),
                        ));
                        FreshnessLeaf {
                            direct: s.value.clone(),
                            node_derived: s.doubled.clone(),
                            build_derived,
                            log: Rc::clone(&at_layout),
                        }
                    }
                },
            );
            let _node_id = mount_root(&mut rt, node);
            pump(&mut rt, &mut painter, 2);

            // Drop the mount observations: at k=0 the seed is 0 and the derived
            // is already 0, so stale and fresh COINCIDE there and nothing can be
            // distinguished. The 0 → 5 flip below is the discriminating one.
            at_layout.borrow_mut().clear();
            in_build.borrow_mut().clear();

            // ── FLIP 0 → 5. Seed = 50; the derived's fresh value would be 100,
            //    its stale value is the previous key's 0. ───────────────────────
            key.set(5);

            // FRAME 1 — the rebuild frame.
            pump(&mut rt, &mut painter, 1);

            assert_eq!(
                in_build.borrow().as_slice(),
                &[(50, 0, 100)][..],
                "BOUNDARY (LOAD-BEARING, in `build`): the seeded `Signal` reads FRESH \
                 (50) immediately — that is arm 3's contract — but the NODE-LIFETIME \
                 `derived` over it still reads the PREVIOUS key's 0, because the seed \
                 landed after this frame's `flush_signals` returned and the recompute is \
                 only SCHEDULED. A `derived` minted INSIDE `build` (100) is fresh, since \
                 registration computes eagerly. If the middle value ever reads 100 here, \
                 the graph became eager and `dynamic`'s freshness table must be \
                 re-derived."
            );
            // The build boundary above is lazy, but the bounded pre-paint
            // round settles that work in this frame.
            // Heat 3 / U5-1: the leaf records at its size door, which the pass may
            // consult more than once per node (memo checks, the outgoing key-0
            // node at reconcile) — so the arm reads the distinct observations of
            // THIS node (its build-time derived is the fresh 100), not a call count.
            let observed = |log: &[(i32, i32, i32)]| {
                let mut seen: Vec<(i32, i32, i32)> = log.iter().copied().filter(|o| o.2 == 100).collect();
                seen.dedup();
                seen
            };
            let first_frame = at_layout.borrow().len();
            assert_eq!(observed(&at_layout.borrow()), [(50, 0, 100), (50, 100, 100)],
                "the first frame observes the lazy build boundary, then commits the fresh derived before paint");
            pump(&mut rt, &mut painter, 1);
            assert_eq!(at_layout.borrow().len(), first_frame,
                "the next frame adds no correction or layout work");
            assert_eq!(
                in_build.borrow().len(),
                1,
                "BOUNDARY control: the recompute did NOT re-run `build` — settling the \
                 derived is a graph recompute, not a rebuild. More than one entry here \
                 would mean the seed fed back into the rebuild trigger (the thrash \
                 hazard arm 3's `builds` count rules out)."
            );

            // FRAME 3 — nothing further; the boundary is one frame, not a churn.
            pump(&mut rt, &mut painter, 1);
            assert_eq!(
                at_layout.borrow().len(),
                first_frame,
                "BOUNDARY control: the subtree SETTLES after the recompute frame — no \
                 further layout is provoked. A growing count would mean the seed and the \
                 derived recompute chase each other every frame."
            );

            // And the caller's own handles agree once settled.
            assert_eq!(
                (value.get(), doubled.get()),
                (50, 100),
                "BOUNDARY: after settle, both routes report the seeded key's values"
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════════
// ARM 4 — RECLAIM: moved-in state does not leak.
// ═════════════════════════════════════════════════════════════════════════════

/// A PARENT rebuild tears the `dynamic` node down; after settle + graveyard
/// drain the settled signal count returns to baseline. Moving state into the
/// node-owned closure gives it the NODE's lifetime — not an immortal one.
#[test]
fn b1_moved_in_state_is_reclaimed_when_the_node_is_torn_down() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xB104).expect("nz")));
            let mut painter = MockPainter::new();

            // The PARENT switch. `show == 0` ⇒ an empty leaf; `show == 1` ⇒ a
            // nested `dynamic` whose state is minted right there and moved
            // in, so the inner node's closure is its ONLY owner.
            let show = Signal::new(0_i32);
            let inner_key = Signal::new(0_i32);

            let parent: Dynamic<i32> = dynamic(show.clone(), (), {
                let inner_key = inner_key.clone();
                move |on: &i32, _| -> Box<dyn Widget> {
                    if *on == 1 {
                        Box::new(dynamic(
                            inner_key.clone(),
                            Ctl {
                                // Minted here, moved into the inner node —
                                // no handle survives outside it.
                                value: Signal::new(7_i32),
                            },
                            |_k: &i32, s: &Ctl| ObservingLeaf {
                                observed_at_build: s.value.get(),
                            },
                        ))
                    } else {
                        Box::new(EmptyLeaf)
                    }
                }
            });
            let parent_id = mount_root(&mut rt, parent);
            pump(&mut rt, &mut painter, 3);

            // Baseline with the inner node ABSENT.
            let baseline = settled_count();

            // Mount the inner node (parent rebuild 0 → 1).
            show.set(1);
            pump(&mut rt, &mut painter, 3);
            let with_inner = settled_count();
            assert!(
                with_inner > baseline,
                "RECLAIM setup: mounting the inner `dynamic` must ADD at least \
                 the moved-in state cell (baseline={baseline} with_inner={with_inner}) — \
                 otherwise the reclaim assert below is vacuous"
            );

            // Tear it down (parent rebuild 1 → 0). Deferred removal lands on a
            // later tick, so pump + drain the drop queue explicitly.
            show.set(0);
            pump(&mut rt, &mut painter, 3);
            rt.drain_drop_queue_for_test_support();
            pump(&mut rt, &mut painter, 3);

            let after = settled_count();
            assert_eq!(
                after, baseline,
                "RECLAIM (LOAD-BEARING): after the parent rebuild removes the \
                 `dynamic` node, its build closure — and therefore the moved-in \
                 state — must drop, and the cell must retire on the graveyard drain. \
                 baseline={baseline} with_inner={with_inner} after={after}. A residue \
                 here means moving state into the closure leaks it, which would make \
                 `dynamic` a memory footgun in place of a reset footgun."
            );

            // Keep the parent alive to the end so nothing above is measuring a
            // teardown that already happened.
            assert!(rt.arena().get(parent_id).is_some(), "parent still resident");
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════════
// ARM 5 — SELF-EDGE: seeding a signal `track` READS rebuilds off its own write.
// ═════════════════════════════════════════════════════════════════════════════

/// The ONE shape `dynamic`'s rustdoc tells callers to avoid: seeding a
/// signal that `track` itself reads. This arm measures it instead of asserting
/// it — the doc's other hazard claims all have arms, and this one now does too.
///
/// Mechanism: the seed write marks the keying cell dirty, so the next frame's
/// flush re-fires the rebuild trigger, which projects a NEW key, which rebuilds,
/// which seeds again. One extra build per frame, off ZERO user input.
///
/// Measured: mounting at `k = 0` with the seed `k + 1` (clamped at
/// `SELF_EDGE_FIXPOINT`) builds for the key sequence `[0, 1, 2, 3]` — four
/// builds from a single mount and no external write — and then stops. It stops
/// ONLY because the seeded projection has a fixpoint: once the seed re-writes
/// the same `3`, the trigger still re-fires (`Signal::set` has no equality-skip)
/// but `Dynamic`'s `last_key` change-guard sees an equal key and skips the
/// rebuild. A projection WITHOUT a fixpoint (`k + 1` unclamped) has nothing to
/// terminate it and would rebuild every frame for the life of the node.
///
/// Non-vacuity / band-aid immunity: the CONTROL half runs the identical driver,
/// the identical frame count and the identical seed statement with the keying
/// signal and the seeded signal DISJOINT — the sanctioned shape — and builds
/// exactly ONCE. So the cascade is attributable to the self-edge and to nothing
/// in the fixture, and a change that suppressed the cascade by suppressing
/// rebuilds generally would flip the control's key-follows-writes assert too.
#[test]
fn b1_seeding_the_keying_signal_is_a_self_edge_that_rebuilds_off_its_own_write() {
    /// Where the self-edge's seed projection converges, so the cascade is
    /// bounded and this test terminates.
    const SELF_EDGE_FIXPOINT: i32 = 3;

    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xB106).expect("nz")));
            let mut painter = MockPainter::new();

            // ── SELF-EDGE: `link` is BOTH the key and the seeded state. ───────
            let link = Signal::new(0_i32);
            let self_keys: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));

            let node: Dynamic<i32> = dynamic(link.clone(), Ctl { value: link }, {
                let self_keys = Rc::clone(&self_keys);
                move |k: &i32, s: &Ctl| {
                    self_keys.borrow_mut().push(*k);
                    // The forbidden seed: it writes the very cell `track`
                    // reads. Clamped so the cascade has a fixpoint.
                    s.value.set((*k + 1).min(SELF_EDGE_FIXPOINT));
                    ObservingLeaf {
                        observed_at_build: *k,
                    }
                }
            });
            let _node_id = mount_root(&mut rt, node);

            // NOT ONE external write below this line — every rebuild the node
            // performs is provoked by its own seed.
            pump(&mut rt, &mut painter, 8);

            assert_eq!(
                self_keys.borrow().as_slice(),
                &[0, 1, 2, SELF_EDGE_FIXPOINT][..],
                "SELF-EDGE (LOAD-BEARING): seeding the signal `track` reads makes the node \
                 rebuild off its OWN write — the seed dirties the keying cell, the next \
                 frame's flush re-fires the trigger, it projects a new key, and `build` \
                 runs and seeds again. Four builds, zero user input. If this reads just \
                 `[0]`, the self-edge described on `dynamic` does not exist and that \
                 hazard paragraph must be re-derived."
            );

            let cascaded = self_keys.borrow().len();
            // Four more frames: the cascade must be DONE, not merely slow.
            pump(&mut rt, &mut painter, 4);
            assert_eq!(
                self_keys.borrow().len(),
                cascaded,
                "SELF-EDGE: the cascade halts at the seed's FIXPOINT — the equal re-write \
                 still re-fires the trigger (`Signal::set` has no equality-skip), but \
                 `last_key` short-circuits the rebuild. This is the only brake; a seed \
                 projection with no fixpoint would rebuild once per frame forever, which \
                 is why the doc says keep the keying signal and the seeded state disjoint."
            );

            // ── CONTROL: identical driver + identical seed, DISJOINT cells. ───
            let key = Signal::new(0_i32);
            let value = Signal::new(-1_i32);
            let ctl_keys: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));

            let mut rt2 = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xB107).expect("nz")));
            let control: Dynamic<i32> = dynamic(key.clone(), Ctl { value }, {
                let ctl_keys = Rc::clone(&ctl_keys);
                move |k: &i32, s: &Ctl| {
                    ctl_keys.borrow_mut().push(*k);
                    s.value.set((*k + 1).min(SELF_EDGE_FIXPOINT));
                    ObservingLeaf {
                        observed_at_build: *k,
                    }
                }
            });
            let control_id = mount_root(&mut rt2, control);
            pump(&mut rt2, &mut painter, 12);

            assert_eq!(
                ctl_keys.borrow().as_slice(),
                &[0][..],
                "SELF-EDGE CONTROL (non-vacuity): the SAME seed statement, over the SAME \
                 frame budget, seeding a cell the key does NOT read, builds exactly once. \
                 The cascade above is the self-edge and nothing else in this fixture."
            );

            // …and the control still rebuilds when the KEY actually moves, so
            // the flat count above is a quiet node, not a dead one.
            key.set(1);
            pump(&mut rt2, &mut painter, 2);
            assert_eq!(
                ctl_keys.borrow().as_slice(),
                &[0, 1][..],
                "SELF-EDGE CONTROL (liveness): the disjoint node is quiet, not broken — a \
                 real key change still rebuilds it exactly once"
            );
            assert_eq!(
                child_observed(&rt2, control_id),
                Some(1),
                "SELF-EDGE CONTROL: the rebuilt child is the one the new key built"
            );
        });
    });
}

#[test]
fn computed_source_tracks_only_its_active_dependencies_and_preserves_equal_keys() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xB107).unwrap()));
            let mut painter = MockPainter::new();
            let use_left = Signal::new(true);
            let left = Signal::new(1_i32);
            let right = Signal::new(1_i32);
            let unrelated = Signal::new(0_i32);
            let builds = Rc::new(Cell::new(0));
            let source = derived({
                let use_left = use_left.clone();
                let left = left.clone();
                let right = right.clone();
                move || {
                    if use_left.get() {
                        left.get()
                    } else {
                        right.get()
                    }
                }
            });
            let node = dynamic(
                source,
                Ctl {
                    value: Signal::new(7_i32),
                },
                {
                    let builds = builds.clone();
                    let unrelated = unrelated.clone();
                    move |key, state| {
                        builds.set(builds.get() + 1);
                        let _ = unrelated.get();
                        ObservingLeaf {
                            observed_at_build: *key + state.value.get(),
                        }
                    }
                },
            );
            let id = mount_root(&mut rt, node);
            pump(&mut rt, &mut painter, 3);
            let initial_child = dynamic_child_id(&rt, id);
            assert_eq!(builds.get(), 1);
            unrelated.set(9);
            use_left.set(false); // Different dependency, equal key.
            pump(&mut rt, &mut painter, 3);
            assert_eq!(dynamic_child_id(&rt, id), initial_child);
            assert_eq!(builds.get(), 1);
            left.set(4); // The old dependency no longer drives this branch.
            pump(&mut rt, &mut painter, 3);
            assert_eq!(builds.get(), 1);
            right.set(2);
            pump(&mut rt, &mut painter, 3);
            assert_eq!(builds.get(), 2);
            assert_ne!(dynamic_child_id(&rt, id), initial_child);
            assert_eq!(child_observed(&rt, id), Some(9));
        });
    });
}
