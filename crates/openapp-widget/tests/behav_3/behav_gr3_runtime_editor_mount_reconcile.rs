//! **GR3 `V02-B1` — the runtime in-cell editor-mount RECONCILE seam.**
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  WHAT THIS GATES (the runtime tier the prior maker found MISSING)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! A grid host (`SheetView`) is a single arena LEAF; the mount driver the
//! `openapp-grid` engine ships (`CellEditorMount::driven_by`) runs its
//! `mount_editor` closure inside a flush-time signal effect with NO ambient
//! build arena, so it cannot insert a real editor into the LIVE runtime arena —
//! and the `Widget` trait exposes no per-frame `&mut WidgetArena` hook a leaf
//! could mount through. This seam is the missing runtime driver: a signal-driven
//! per-frame reconcile ([`Runtime::reconcile_grid_editors`]), the exact analog
//! of `reconcile_modal_dialogs`, that mounts / retargets / unmounts a grid
//! host's single live cell editor into the arena off the host's declared
//! [`GridEditControl`] (returned from `Widget::as_grid_edit_control`).
//!
//! These witnesses drive a REAL `Runtime` at the runtime tier with a test host
//! that declares a `GridEditControl` (a controllable `edit_token` signal + a
//! spy-editor builder + a controllable anchor), and assert the six contracts the
//! card names:
//!
//!   1. `begin_edit` mounts EXACTLY ONE editor subtree (arena-reachable + the
//!      structural build/drop spy balances to one live);
//!   2. edit end (`edit_token → None`) UNMOUNTS + SEVERS (the editor `Drop` runs
//!      once, no zombie scope, focus restored to the host);
//!   3. focus ROUTES to the editor on mount and RESTORES to the host on
//!      teardown (focus-trap discipline at modal parity);
//!   4. scroll-out mid-edit does NOT unmount (the mount keys on `edit_token`,
//!      not window membership — force-pin honored) and the per-frame anchor
//!      tracks the cell rect;
//!   5. rapid begin/begin/cancel races keep EXACTLY-ONE structural (the GR3
//!      controller race grid, now at the runtime tier);
//!   6. a torn-down host (window close mid-edit) SEVERS CLEANLY — no panic, the
//!      orphaned editor + focus scope reclaimed (the zombie-widget hazard).
//!
//! **Band-aid immunity / AP#18.** Every assertion reads REAL runtime state
//! (mount count, arena reachability of the minted editor id, the spy `Drop`
//! counter, `focus().focused()`, committed bounds, `focus().scope_stack_depth()`)
//! — never an internal flag the fix could trivially flip. Reverting the reconcile
//! wiring (the `this.reconcile_grid_editors()` tick call, or the mount/unmount
//! bodies) drops every one of these to its pre-seam value: RED for the right
//! reason (no editor is ever mounted / never torn down / focus never routed).

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_paint::Paint;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{GridEditControl, PaintCtx, Renderable, Runtime, Widget};

// ── Singleton worker (thread-affinity: one SignalRuntime per test process) ──
//
// The reactive graph + focus manager are thread-local; routing every witness
// through ONE worker thread (each `on_main` call blocks to completion, each
// wrapping its own `SignalScope` + dropping its `Runtime`) isolates the graph
// between tests exactly as the V02-A witness harness does.

use openapp_test_worker::on_main;

// ── Noop painter (these witnesses assert runtime state, not pixels) ─────────

use openapp_paint::test_support::mock::MockPainter;
// ── Spy editor: a focusable leaf whose Drop records a teardown ──────────────
//
// The concrete "TextField-tier editor" stand-in for the runtime tier: the
// reconcile treats it opaquely (`Box<dyn Widget>`). `is_focusable() == true` so
// the runtime's focus routing is observable; its `Drop` bumps a shared counter
// so eviction/unmount is proven by a REAL teardown (the zombie-family idiom).

struct SpyEditor {
    drop_count: Rc<Cell<u32>>,
}
impl Renderable for SpyEditor {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(openapp_style::Theme::light().primary));
    }
}
impl Widget for SpyEditor {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 80.0,
            height: 20.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn is_focusable(&self) -> bool {
        true
    }
    fn type_name(&self) -> &'static str {
        "SpyEditor"
    }
}
impl Drop for SpyEditor {
    fn drop(&mut self) {
        self.drop_count.set(self.drop_count.get() + 1);
    }
}

// ── Test host: a focusable leaf declaring a GridEditControl ─────────────────

struct EditHost {
    /// The edit-target token the test flips to drive begin/retarget/cancel.
    token: Signal<Option<u64>>,
    /// The anchor rect the test controls (to simulate scroll).
    anchor: Rc<Cell<Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>>>,
    /// Bumped each time the builder produces an editor (structural build count).
    build_count: Rc<Cell<u32>>,
    /// Shared with every built `SpyEditor` — bumped on each teardown.
    drop_count: Rc<Cell<u32>>,
}
impl Renderable for EditHost {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for EditHost {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn is_focusable(&self) -> bool {
        true
    }
    fn type_name(&self) -> &'static str {
        "EditHost"
    }
    fn as_grid_edit_control(&self) -> Option<GridEditControl> {
        let build_count = Rc::clone(&self.build_count);
        let drop_count = Rc::clone(&self.drop_count);
        let anchor = Rc::clone(&self.anchor);
        Some(GridEditControl::new(
            // The seam is read-only (N2): narrow the test's writable driver
            // handle at the boundary — same cell, read half.
            self.token.read_only(),
            Rc::new(move || {
                build_count.set(build_count.get() + 1);
                Box::new(SpyEditor {
                    drop_count: Rc::clone(&drop_count),
                }) as Box<dyn Widget>
            }),
            Rc::new(move || anchor.get()),
        ))
    }
}

const WINDOW: Size = Size {
    width: 400.0,
    height: 400.0,
};

/// Distinct opaque edit-target tokens (a stable function of a cell identity).
const CELL_A: u64 = 0x0001_0002;
const CELL_B: u64 = 0x0003_0004;

const RECT_A: openapp_geo::space::Rect<openapp_geo::space::Committed> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(10.0, 20.0),
    size: Size {
        width: 80.0,
        height: 20.0,
    },
};
const RECT_SCROLLED: openapp_geo::space::Rect<openapp_geo::space::Committed> =
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(10.0, -400.0), // off the top after a scroll
        size: Size {
            width: 80.0,
            height: 20.0,
        },
    };

/// A mounted test fixture: a `Runtime` with an `EditHost` root, the host id +
/// handle, and the shared token / anchor / counters the test drives.
struct Fixture {
    runtime: Runtime,
    host_id: WidgetId,
    token: Signal<Option<u64>>,
    anchor: Rc<Cell<Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>>>,
    build_count: Rc<Cell<u32>>,
    drop_count: Rc<Cell<u32>>,
}

fn mount_host() -> Fixture {
    let window = WindowId::from_raw(NonZeroU64::new(0xB1).unwrap());
    let token: Signal<Option<u64>> = Signal::new(None);
    let anchor = Rc::new(Cell::new(Some(RECT_A)));
    let build_count = Rc::new(Cell::new(0u32));
    let drop_count = Rc::new(Cell::new(0u32));

    let mut runtime = Runtime::new(window);
    // V2 signals are owning handles (no `Copy`): the `.clone()` is a second
    // handle onto the SAME token cell the fixture keeps to drive the test.
    let (host_id, host_handle) = runtime.arena_mut().insert_dyn(Box::new(EditHost {
        token: token.clone(),
        anchor: Rc::clone(&anchor),
        build_count: Rc::clone(&build_count),
        drop_count: Rc::clone(&drop_count),
    }));
    runtime.set_root(host_id);
    // Establish focus on the host (the pre-edit focus the mount captures + the
    // teardown restores), then run one frame to build the tree + ring.
    runtime.focus_mut().focus(host_handle);
    let mut painter = MockPainter::default();
    runtime.tick(&[], WINDOW, &mut painter);

    Fixture {
        runtime,
        host_id,
        token,
        anchor,
        build_count,
        drop_count,
    }
}

fn tick(f: &mut Fixture) {
    let mut painter = MockPainter::default();
    f.runtime.tick(&[], WINDOW, &mut painter);
}

fn focused_id(f: &Fixture) -> Option<WidgetId> {
    f.runtime.focus().focused().map(|h| h.id())
}

// ════════════════════════════════════════════════════════════════════════════
// WITNESS 1 — begin_edit mounts EXACTLY ONE arena-reachable editor.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn begin_edit_mounts_exactly_one_editor_subtree() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut f = mount_host();
            // Pre-edit: nothing mounted, host focused.
            assert_eq!(f.runtime.grid_editor_mount_count(), 0);
            assert_eq!(focused_id(&f), Some(f.host_id), "host focused pre-edit");

            // Begin editing cell A.
            f.token.set(Some(CELL_A));
            tick(&mut f);

            assert_eq!(
                f.runtime.grid_editor_mount_count(),
                1,
                "begin_edit must mount exactly one editor"
            );
            let editor_id = f
                .runtime
                .grid_editor_id_for_host(f.host_id)
                .expect("mounted editor id");
            assert!(
                f.runtime.arena().get(editor_id).is_some(),
                "the mounted editor subtree must be arena-reachable"
            );
            assert_eq!(f.build_count.get(), 1, "exactly one editor built");
            assert_eq!(f.drop_count.get(), 0, "no editor torn down yet");
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// WITNESS 2 — edit end unmounts + severs (Drop runs once, no zombie scope,
//             focus restored to the host).
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn edit_end_unmounts_severs_and_restores_focus() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut f = mount_host();
            f.token.set(Some(CELL_A));
            tick(&mut f);
            let editor_id = f.runtime.grid_editor_id_for_host(f.host_id).unwrap();
            assert_eq!(focused_id(&f), Some(editor_id), "editor focused while live");
            assert_eq!(
                f.runtime.focus().scope_stack_depth(),
                1,
                "editor focus trap pushed"
            );

            // End the edit (Esc/commit → editing_cell None).
            f.token.set(None);
            tick(&mut f);

            assert_eq!(
                f.runtime.grid_editor_mount_count(),
                0,
                "edit end must unmount the editor"
            );
            assert!(
                f.runtime.arena().get(editor_id).is_none(),
                "the editor subtree must be SEVERED from the arena"
            );
            assert_eq!(f.drop_count.get(), 1, "editor Drop ran exactly once");
            assert_eq!(
                f.runtime.focus().scope_stack_depth(),
                0,
                "focus trap reclaimed — no zombie scope"
            );
            assert_eq!(
                focused_id(&f),
                Some(f.host_id),
                "focus restored to the host on teardown"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// WITNESS 3 — scroll-out mid-edit does NOT unmount; the per-frame anchor tracks
//             the cell rect (force-pin honored — mount keys on token, not
//             visibility).
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn scroll_out_mid_edit_keeps_mount_and_reanchors() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut f = mount_host();
            f.token.set(Some(CELL_A));
            tick(&mut f);
            let editor_id = f.runtime.grid_editor_id_for_host(f.host_id).unwrap();
            assert_eq!(
                f.runtime.bounds_for_test_support().get(editor_id),
                Some(RECT_A),
                "editor anchored to the cell rect while on-window"
            );

            // Simulate scrolling the edited cell off-window: the force-pin keeps
            // the anchor closure returning a (now off-window) rect, and the
            // token is UNCHANGED. The mount must survive; the anchor re-tracks.
            f.anchor.set(Some(RECT_SCROLLED));
            tick(&mut f);

            assert_eq!(
                f.runtime.grid_editor_mount_count(),
                1,
                "scroll-out must NOT tear down the editor (force-pin honored)"
            );
            assert_eq!(
                f.runtime.grid_editor_id_for_host(f.host_id),
                Some(editor_id),
                "same editor instance survives the scroll"
            );
            assert_eq!(f.drop_count.get(), 0, "no teardown across the scroll");
            assert_eq!(
                f.runtime.bounds_for_test_support().get(editor_id),
                Some(RECT_SCROLLED),
                "per-frame anchor re-tracked the scrolled cell rect"
            );
            assert_eq!(
                focused_id(&f),
                Some(editor_id),
                "editor keeps focus across the scroll"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// WITNESS 4 — rapid begin/begin/cancel races keep EXACTLY-ONE structural.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn race_begin_begin_coalesces_to_one_editor() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut f = mount_host();
            // begin(A) then begin(B) with NO tick between → the token coalesces
            // to Some(B); exactly one editor (B's) is mounted, A never built.
            f.token.set(Some(CELL_A));
            f.token.set(Some(CELL_B));
            tick(&mut f);

            assert_eq!(f.runtime.grid_editor_mount_count(), 1, "exactly one mount");
            assert_eq!(f.build_count.get(), 1, "coalesced — only B built");
            assert_eq!(f.drop_count.get(), 0, "nothing evicted (A never mounted)");
        });
    });
}

#[test]
fn race_retarget_evicts_before_mount_exactly_one() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut f = mount_host();
            f.token.set(Some(CELL_A));
            tick(&mut f);
            let editor_a = f.runtime.grid_editor_id_for_host(f.host_id).unwrap();

            // Retarget A → B across a tick: evict A (Drop once) THEN mount B.
            f.token.set(Some(CELL_B));
            tick(&mut f);

            assert_eq!(
                f.runtime.grid_editor_mount_count(),
                1,
                "retarget keeps exactly one editor"
            );
            let editor_b = f.runtime.grid_editor_id_for_host(f.host_id).unwrap();
            assert_ne!(editor_a, editor_b, "a fresh editor was mounted for B");
            assert!(
                f.runtime.arena().get(editor_a).is_none(),
                "A's editor was evicted from the arena"
            );
            assert_eq!(f.build_count.get(), 2, "two builds (A then B)");
            assert_eq!(f.drop_count.get(), 1, "exactly one eviction (A)");
            assert_eq!(
                focused_id(&f),
                Some(editor_b),
                "focus moved to the retargeted editor"
            );
        });
    });
}

#[test]
fn race_cancel_then_rebegin_coalesces_to_retarget() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut f = mount_host();
            f.token.set(Some(CELL_A));
            tick(&mut f);
            let editor_a = f.runtime.grid_editor_id_for_host(f.host_id).unwrap();

            // cancel then begin(B) with NO tick between → coalesces to Some(B),
            // a retarget from A. Still exactly one editor, exactly one eviction.
            f.token.set(None);
            f.token.set(Some(CELL_B));
            tick(&mut f);

            assert_eq!(f.runtime.grid_editor_mount_count(), 1, "exactly one editor");
            assert!(
                f.runtime.arena().get(editor_a).is_none(),
                "A's editor evicted"
            );
            assert_eq!(f.build_count.get(), 2, "A then B built");
            assert_eq!(f.drop_count.get(), 1, "exactly one eviction");
        });
    });
}

#[test]
fn same_token_across_ticks_does_not_remount() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut f = mount_host();
            f.token.set(Some(CELL_A));
            tick(&mut f);
            let editor_a = f.runtime.grid_editor_id_for_host(f.host_id).unwrap();

            // Re-assert the SAME target across two more ticks: the stable token
            // must NOT spuriously evict + rebuild (identity, not epoch).
            f.token.set(Some(CELL_A));
            tick(&mut f);
            tick(&mut f);

            assert_eq!(f.runtime.grid_editor_mount_count(), 1);
            assert_eq!(
                f.runtime.grid_editor_id_for_host(f.host_id),
                Some(editor_a),
                "same editor instance kept across a stable-token frame"
            );
            assert_eq!(f.build_count.get(), 1, "no spurious rebuild");
            assert_eq!(f.drop_count.get(), 0, "no spurious eviction");
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// WITNESS 5 — a host torn down mid-edit (window close) severs cleanly: no panic,
//             the orphaned editor + focus scope reclaimed (zombie hazard).
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn host_severed_mid_edit_severs_editor_without_panic() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut f = mount_host();
            f.token.set(Some(CELL_A));
            tick(&mut f);
            let editor_id = f.runtime.grid_editor_id_for_host(f.host_id).unwrap();
            assert_eq!(f.runtime.grid_editor_mount_count(), 1);

            // Tear the HOST out of the arena while its editor is still mounted
            // (window close mid-edit). `remove_widget` defers to the next tick's
            // top-of-frame drain; the SAME tick's reconcile then finds the host
            // gone from `grid_edit_ids` and the editor orphaned → severance
            // sweep. This must NOT panic (the zombie-widget deferred-removal
            // hazard) and must reclaim the editor + focus scope.
            f.runtime.remove_widget(f.host_id);
            tick(&mut f); // <- would panic here at HEAD-minus-seam if unhandled

            assert_eq!(
                f.runtime.grid_editor_mount_count(),
                0,
                "orphaned editor swept on host severance"
            );
            assert!(
                f.runtime.arena().get(editor_id).is_none(),
                "the orphaned editor subtree was severed"
            );
            assert!(
                f.runtime.arena().get(f.host_id).is_none(),
                "the host was removed"
            );
            assert_eq!(f.drop_count.get(), 1, "editor Drop ran exactly once");
            assert_eq!(
                f.runtime.focus().scope_stack_depth(),
                0,
                "editor focus trap reclaimed — no zombie scope"
            );
        });
    });
}

// U4-16 RED-first: use the genuine removal drain, before another reconcile.
#[test]
fn u4_16_removed_host_ends_editor_and_scope_before_any_reconcile() {
    on_main(|| {
        SignalScope::new().run(|| {
            let mut f = mount_host();
            f.token.set(Some(CELL_A));
            tick(&mut f);
            let editor = f.runtime.grid_editor_id_for_host(f.host_id).unwrap();
            assert_eq!(f.runtime.focus().scope_stack_depth(), 1);
            f.runtime.remove_widget(f.host_id);
            f.runtime.drain_drop_queue_for_test_support();
            assert!(
                f.runtime.arena().get(f.host_id).is_none(),
                "actual host death"
            );
            assert!(
                f.runtime.arena().get(editor).is_none(),
                "editor must be absent before the next grid sweep"
            );
            assert_eq!(f.runtime.grid_editor_mount_count(), 0);
            assert_eq!(
                f.runtime.focus().scope_stack_depth(),
                0,
                "scope goes with editor immediately"
            );
            assert_eq!(f.drop_count.get(), 1);
            f.runtime.remove_widget(f.host_id);
            f.runtime.drain_drop_queue_for_test_support();
            assert_eq!(f.drop_count.get(), 1, "repeat host death is idempotent");
        })
    });
}

struct PeerParent {
    pending: Vec<EditHost>,
    ids: Vec<WidgetId>,
}
impl Renderable for PeerParent {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for PeerParent {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        for host in self.pending.drain(..) {
            self.ids.push(arena.insert_dyn(Box::new(host)).0);
        }
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.ids.retain(|candidate| *candidate != id);
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(
            openapp_widget::TaffyStyleContribution::flex(openapp_widget::FlexDirection::Column)
                .with_align(openapp_widget::AlignItems::Start),
        )
    }
    fn type_name(&self) -> &'static str {
        "U416PeerParent"
    }
}
struct PeerDriver {
    host: WidgetId,
    token: Signal<Option<u64>>,
    drops: Rc<Cell<u32>>,
}
fn peer_hosts() -> (Runtime, Vec<PeerDriver>) {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x416).unwrap()));
    let mut pending = Vec::new();
    let mut drivers = Vec::new();
    for _ in 0..2 {
        let token = Signal::new(None);
        let drops = Rc::new(Cell::new(0));
        pending.push(EditHost {
            token: token.clone(),
            anchor: Rc::new(Cell::new(Some(RECT_A))),
            build_count: Rc::new(Cell::new(0)),
            drop_count: drops.clone(),
        });
        drivers.push((token, drops));
    }
    let (root, _) = runtime.insert_dyn_scoped(Box::new(PeerParent {
        pending,
        ids: Vec::new(),
    }));
    runtime.set_root(root);
    let mut ids = Vec::new();
    runtime.arena().get(root).unwrap().children(&mut ids);
    let drivers = ids
        .into_iter()
        .zip(drivers)
        .map(|(host, (token, drops))| PeerDriver { host, token, drops })
        .collect();
    runtime.tick(&[], WINDOW, &mut MockPainter::default());
    (runtime, drivers)
}
#[test]
fn u4_16_nested_parent_death_ends_every_editor_before_any_reconcile() {
    on_main(|| {
        SignalScope::new().run(|| {
            let (mut rt, peers) = peer_hosts();
            for peer in &peers {
                peer.token.set(Some(CELL_A));
            }
            rt.tick(&[], WINDOW, &mut MockPainter::default());
            let editors: Vec<_> = peers
                .iter()
                .map(|peer| rt.grid_editor_id_for_host(peer.host).unwrap())
                .collect();
            assert_eq!(rt.focus().scope_stack_depth(), 2);
            rt.remove_widget(rt.root().unwrap());
            rt.drain_drop_queue_for_test_support();
            for (peer, editor) in peers.iter().zip(editors) {
                assert!(
                    rt.arena().get(editor).is_none(),
                    "nested removed host cannot retain its editor"
                );
                assert_eq!(peer.drops.get(), 1);
            }
            assert_eq!(rt.grid_editor_mount_count(), 0);
            assert_eq!(rt.focus().scope_stack_depth(), 0);
        })
    });
}
#[test]
fn u4_16_host_death_preserves_a_peer_and_retarget_reverse_lookup() {
    on_main(|| {
        SignalScope::new().run(|| {
            let (mut rt, peers) = peer_hosts();
            for peer in &peers {
                peer.token.set(Some(CELL_A));
            }
            rt.tick(&[], WINDOW, &mut MockPainter::default());
            let removed = rt.grid_editor_id_for_host(peers[0].host).unwrap();
            let old_peer = rt.grid_editor_id_for_host(peers[1].host).unwrap();
            peers[1].token.set(Some(CELL_B));
            rt.tick(&[], WINDOW, &mut MockPainter::default());
            let live_peer = rt.grid_editor_id_for_host(peers[1].host).unwrap();
            assert_ne!(live_peer, old_peer);
            assert!(rt.arena().get(old_peer).is_none());
            rt.remove_widget(peers[0].host);
            rt.drain_drop_queue_for_test_support();
            assert!(
                rt.arena().get(removed).is_none(),
                "removed host editor dies without a reconcile"
            );
            assert!(rt.arena().get(live_peer).is_some(), "peer editor survives");
            assert_eq!(rt.focus().scope_stack_depth(), 1);
            assert_eq!(peers[0].drops.get(), 1);
            rt.remove_widget(live_peer);
            rt.drain_drop_queue_for_test_support();
            assert_eq!(
                rt.grid_editor_mount_count(),
                0,
                "explicit editor removal uses the updated reverse lookup"
            );
            assert_eq!(rt.focus().scope_stack_depth(), 0);
            assert_eq!(peers[1].drops.get(), 2);
        })
    });
}

// Added after the fix: the AP#18 replay must neutralize host ending for this arm.
#[test]
fn u4_16_real_grid_host_before_after_frame_and_immediate_teardown() {
    on_main(|| {
        use openapp_platform::query::Query;
        use openapp_widget::WidgetApp;
        let app = WidgetApp::new(move || {
            let mut pending = Vec::new();
            for x in [10.0, 200.0] {
                let token = Signal::new(Some(CELL_A));
                let drops = Rc::new(Cell::new(0));
                let mut anchor = RECT_A;
                anchor.origin.x = x;
                pending.push(EditHost {
                    token: token.clone(),
                    anchor: Rc::new(Cell::new(Some(anchor))),
                    build_count: Rc::new(Cell::new(0)),
                    drop_count: drops.clone(),
                });
            }
            WidgetApp::root(PeerParent {
                pending,
                ids: Vec::new(),
            })
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(WINDOW)
            .unpainted()
            .install(app);
        for _ in 0..3 {
            h.tick();
        }
        let hosts = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .find(Query::type_name("EditHost"));
        assert_eq!(hosts.len(), 2);
        let before = h.snapshot().rgba().to_vec();
        let directory = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/style-axes-evidence/u4-16");
        openapp_widgets_testkit::dump::dump_with_traces(&mut h, &directory.join("before"), None)
            .unwrap();
        let rt = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
        let removed_editor = rt.grid_editor_id_for_host(hosts[0]).unwrap();
        let peer_editor = rt.grid_editor_id_for_host(hosts[1]).unwrap();
        assert_eq!(rt.focus().scope_stack_depth(), 2);
        let pixel_index = |bounds: openapp_geo::space::Rect<openapp_geo::space::Window>| {
            let x = (bounds.origin.x + bounds.size.width / 2.0) as usize;
            let y = (bounds.origin.y + bounds.size.height / 2.0) as usize;
            (y * WINDOW.width as usize + x) * 4
        };
        let removed_pixel = pixel_index(rt.native_bounds_for_test(removed_editor).unwrap());
        let peer_pixel = pixel_index(rt.native_bounds_for_test(peer_editor).unwrap());
        assert_ne!(
            &before[peer_pixel..peer_pixel + 4],
            &before[..4],
            "peer was painted"
        );
        rt.remove_widget(hosts[0]);
        rt.drain_drop_queue_for_test_support();
        assert!(
            rt.arena().get(removed_editor).is_none(),
            "immediate host ending before capture tick"
        );
        assert!(
            rt.arena().get(peer_editor).is_some(),
            "surviving peer remains"
        );
        assert_eq!(rt.grid_editor_mount_count(), 1);
        assert_eq!(rt.focus().scope_stack_depth(), 1);
        // Capture one whole-surface receiving frame so the visible surviving
        // peer is proven.
        h.faults().force_full_clear_next();
        h.tick();
        let after = h.snapshot().rgba().to_vec();
        assert_ne!(
            &before[removed_pixel..removed_pixel + 4],
            &after[removed_pixel..removed_pixel + 4],
            "dead editor ink disappears"
        );
        assert_eq!(
            &before[peer_pixel..peer_pixel + 4],
            &after[peer_pixel..peer_pixel + 4],
            "peer editor ink remains"
        );
        openapp_widgets_testkit::dump::dump_with_traces(&mut h, &directory.join("after"), None)
            .unwrap();
    });
}
