//! **a11y-airtight Wave 3 — the ADAPTER LIFECYCLE consumer harness**
//! (rebased onto the LAZY-PUBLISH activation contract, paged-keystroke perf
//! phase 2 — the snapshot-cell lifecycle this file originally pinned was
//! replaced by the accesskit placeholder path).
//!
//! The macOS outbound leg wraps `accesskit_macos::SubclassingAdapter`, a
//! lazily activating state machine with three phases the runtime reads back
//! through [`AdapterBackend::demand`]:
//!
//! - **Inactive** — no assistive-technology (AT) client has attached. The
//!   runtime builds NOTHING per frame (the lazy gate; the pre-gate design
//!   built and dropped a book-scale `TreeUpdate` — twice — per keystroke).
//! - **Placeholder** — an AT client activated;
//!   [`accesskit::ActivationHandler::request_initial_tree`] answered `None`
//!   (and pinged the event loop). The client sees a bare placeholder until
//!   the NEXT frame's publish forwards a SELF-CONTAINED full tree — the
//!   accesskit `update_if_active` contract for leaving this phase. Feeding
//!   an incremental (`tree: None`) here panics `accesskit_consumer`.
//! - **Active** — the tree is live; per-frame incrementals apply. There is
//!   NO deactivation path in `accesskit_macos` — once active, always active.
//!
//! That state machine is UNREACHABLE under `cargo test` (the live
//! `SubclassingAdapter` needs a real `NSView` behind a macOS-main-thread
//! `winit::EventLoop`), so this file drives the REAL production publish
//! pipeline (`Runtime::tick`'s demand-gated publish step, `publish_ax`,
//! `publish_full_ax_tree`) through a [`LifecycleBackend`] — a headless,
//! faithful model of the three phases — and proves the observable contract
//! through a REAL [`ConsumerHarness`] (`accesskit_consumer::Tree`, the same
//! consumer `accesskit_macos` embeds), so a stale/partial/orphaned
//! activation tree surfaces as a caught consumer panic or a field-level
//! mismatch, never a source grep.
//!
//! The behavioral cells:
//!
//! 1. **Activation resync** — state accumulates while the AT is inactive
//!    (NOTHING is forwarded — and per the lazy gate, nothing is even
//!    built); the activation-completing forward is the CURRENT full tree.
//! 2. **Handshake hierarchy** — the activation tree carries the full
//!    published hierarchy (window root + every control), not a bare root.
//! 3. **Window close with a pending update** — dropping the runtime while
//!    updates are in flight neither panics nor corrupts: the forwarded
//!    full tree + incrementals still apply cleanly to a consumer.
//! 4. **Multi-window isolation** — two adapters on two runtimes keep their
//!    trees disjoint and focus per-window coherent.
//! 5. **Placeholder contract** — the FIRST update after activation is a
//!    self-contained full tree even on a QUIESCENT app (nothing dirty),
//!    and subsequent frames resume incrementals that apply cleanly on top.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::cell::{Cell, RefCell};
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Arc;

use common::consumer_apply::ConsumerHarness;
use common::{on_main, MockPainter};

use openapp_geo::Size;
use openapp_paint::Painter;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig, WindowId};
use openapp_widget::adapter_handle::{AdapterBackend, AdapterDemand, AdapterHandle};
use openapp_widget::register_action_handler;
use openapp_widget::{
    AccessibilityNode, AxRole, PaintCtx, Renderable, Runtime, Widget, WidgetApp, WidgetHandle,
    WidgetId,
};

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 300.0,
};

// ─────────────────────────────────────────────────────────────────────────
// LifecycleBackend — a headless, faithful model of the accesskit_macos
// SubclassingAdapter activation state machine (Inactive → Placeholder →
// Active; no deactivation path exists upstream).
// ─────────────────────────────────────────────────────────────────────────

/// The modeled activation phase (mirrors `accesskit_macos::ActivationState`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Inactive,
    Placeholder,
    Active,
}

/// Shared state a [`LifecycleBackend`] holds jointly with the test body: the
/// runtime addresses the WRITE side (through the installed [`AdapterHandle`])
/// while the test drives the AT-side activation and reads what a live client
/// would receive. All cells are `Rc`/`RefCell`/`Cell` — the whole macOS
/// adapter path is main-thread-only and `!Send`.
#[derive(Clone)]
struct AdapterState {
    phase: Rc<Cell<Phase>>,
    /// Every update that reached the (modeled) consumer: the
    /// activation-completing full tree first, incrementals after.
    forwarded: Rc<RefCell<Vec<accesskit::TreeUpdate>>>,
    /// Count of `update_if_active` calls that arrived while INACTIVE. Under
    /// the lazy gate the runtime must not even build then — this staying 0
    /// is the contract (the real adapter would silently drop them, but a
    /// build-and-drop is exactly the cost the gate removes).
    forwarded_while_inactive: Rc<Cell<usize>>,
}

impl Default for AdapterState {
    fn default() -> Self {
        Self {
            phase: Rc::new(Cell::new(Phase::Inactive)),
            forwarded: Rc::new(RefCell::new(Vec::new())),
            forwarded_while_inactive: Rc::new(Cell::new(0)),
        }
    }
}

impl AdapterState {
    /// An AT client activates: the real `request_initial_tree` answers
    /// `None` (the placeholder path) and pings the event loop; headless, the
    /// test's next `tick` stands in for the ping-scheduled frame.
    fn activate(&self) {
        if self.phase.get() == Phase::Inactive {
            self.phase.set(Phase::Placeholder);
        }
    }

    /// Take the updates delivered to the consumer since the last drain.
    fn drain_forwarded(&self) -> Vec<accesskit::TreeUpdate> {
        std::mem::take(&mut *self.forwarded.borrow_mut())
    }

    /// How many forwards arrived while inactive (must stay 0 — see field).
    fn inactive_forwards(&self) -> usize {
        self.forwarded_while_inactive.get()
    }

    /// Wrap this state in an [`AdapterHandle`] ready for
    /// `Runtime::set_adapter_handle`.
    fn into_handle(self) -> AdapterHandle {
        let router = Arc::new(register_action_handler(|_req| {}));
        AdapterHandle::new(Box::new(LifecycleBackend { state: self }), router)
    }
}

/// The [`AdapterBackend`] the runtime forwards to — the phase transitions
/// reproduce `accesskit_macos::Adapter::update_if_active`: a PLACEHOLDER
/// adapter consumes the (full-tree) update and becomes ACTIVE; an ACTIVE
/// adapter applies incrementals; an INACTIVE adapter should never be handed
/// anything under the lazy gate (counted, not dropped silently, so the
/// witness can prove the runtime stopped building).
struct LifecycleBackend {
    state: AdapterState,
}

impl openapp_widget::AdapterBackendSeal for LifecycleBackend {}
impl AdapterBackend for LifecycleBackend {
    fn update_if_active(&self, update: openapp_widget::AxTreeUpdate) {
        let update = update.into_accesskit();
        match self.state.phase.get() {
            Phase::Inactive => {
                self.state
                    .forwarded_while_inactive
                    .set(self.state.forwarded_while_inactive.get() + 1);
            }
            Phase::Placeholder => {
                self.state.forwarded.borrow_mut().push(update);
                self.state.phase.set(Phase::Active);
            }
            Phase::Active => {
                self.state.forwarded.borrow_mut().push(update);
            }
        }
    }

    fn demand(&self) -> AdapterDemand {
        match self.state.phase.get() {
            Phase::Inactive => AdapterDemand::Inactive,
            Phase::Placeholder => AdapterDemand::FullTree,
            Phase::Active => AdapterDemand::Incremental,
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// AxLeaf — a minimal AX-publishing leaf whose name the test mutates directly,
// so the published tree changes deterministically frame-to-frame WITHOUT any
// reactive-dirty plumbing dependency.
// ─────────────────────────────────────────────────────────────────────────

struct AxLeaf {
    /// The current AX name. Mutated by the test; read fresh each publish.
    label: Rc<RefCell<String>>,
    role: AxRole,
}

impl Renderable for AxLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for AxLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 60.0,
            height: 24.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    /// Focusable so it joins the tab ring — otherwise `Runtime::tick`'s
    /// `rebuild_tab_ring` clears any focus set on it, and the per-window
    /// focus coherence assertion could never observe it.
    fn is_focusable(&self) -> bool {
        true
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(AccessibilityNode::new(self.role).with_name(Some(self.label.borrow().clone())))
    }
}

/// Bare-runtime fixture: a single [`AxLeaf`] root in a fresh `Runtime`, with a
/// [`LifecycleBackend`] installed. Returns the runtime, the leaf id, the label
/// handle, and the [`AdapterState`] the test drives.
fn bare_leaf_runtime(
    seed: u64,
    initial_label: &str,
    role: AxRole,
) -> (Runtime, WidgetId, Rc<RefCell<String>>, AdapterState) {
    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    let label = Rc::new(RefCell::new(initial_label.to_string()));
    let leaf = AxLeaf {
        label: Rc::clone(&label),
        role,
    };
    let (leaf_id, _h) = rt.arena_mut().insert(Box::new(leaf));
    rt.set_root(leaf_id);
    let state = AdapterState::default();
    rt.set_adapter_handle(state.clone().into_handle());
    (rt, leaf_id, label, state)
}

/// One full tick of a bare runtime with a fresh painter.
fn tick(rt: &mut Runtime) {
    let mut painter = MockPainter::new();
    rt.tick(&[], VIEWPORT, &mut painter as &mut dyn Painter);
}

/// Mutate a leaf's label, mark it AX-dirty, and tick — the deterministic
/// "an accessibility state changed this frame" driver.
fn mutate_and_tick(rt: &mut Runtime, leaf_id: WidgetId, label: &Rc<RefCell<String>>, new: &str) {
    *label.borrow_mut() = new.to_string();
    rt.ax_state_for_test().ax_dirty_set_mut().insert(leaf_id);
    tick(rt);
}

/// Collect the labels of every node in an update carrying a given role.
fn labels_with_role(update: &accesskit::TreeUpdate, role: accesskit::Role) -> Vec<String> {
    update
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == role)
        .filter_map(|(_, n)| n.label().map(|s| s.to_string()))
        .collect()
}

// ═════════════════════════════════════════════════════════════════════════
// Cell 1 — ACTIVATION RESYNC (nothing forwarded — or built — while
// inactive; the activation forward is CURRENT).
// ═════════════════════════════════════════════════════════════════════════

/// While the AT is inactive the runtime forwards NOTHING (the lazy gate does
/// not even call `update_if_active` — the modeled backend counts violations).
/// On activation, the placeholder-completing forward is the CURRENT full
/// tree — the last mutation, never a stale earlier one.
#[test]
fn activation_after_inactive_updates_resyncs_to_current_full_tree() {
    on_main(|| {
        let (mut rt, leaf_id, label, state) = bare_leaf_runtime(0xA110, "v1", AxRole::Button);

        // Three frames, AT INACTIVE the whole time. Each mutates the label
        // and marks AX dirty. Under the lazy gate none of them may reach the
        // backend at all.
        tick(&mut rt); // frame A
        mutate_and_tick(&mut rt, leaf_id, &label, "v2"); // frame B
        mutate_and_tick(&mut rt, leaf_id, &label, "v3"); // frame C

        assert!(
            state.drain_forwarded().is_empty(),
            "no update may reach the consumer while the AT is inactive"
        );
        assert_eq!(
            state.inactive_forwards(),
            0,
            "LAZY-GATE BINDING: the runtime must not even CALL update_if_active \
             while the adapter reports Inactive (build-and-drop is exactly the \
             per-keystroke cost the demand gate removes)"
        );
        // The inactive frames still drain their bookkeeping (bounded state).
        assert!(
            rt.ax_state_for_test().ax_dirty_set().is_empty(),
            "inactive frames must drain ax_dirty_set (bounded bookkeeping)"
        );

        // The AT activates (placeholder) — the next frame forwards the
        // CURRENT full tree ("v3"), self-contained.
        state.activate();
        tick(&mut rt);
        let forwarded = state.drain_forwarded();
        assert_eq!(
            forwarded.len(),
            1,
            "the activation frame forwards exactly ONE update (the \
             placeholder-completing full tree); got {}",
            forwarded.len()
        );
        let initial = &forwarded[0];
        assert!(
            initial.tree.is_some(),
            "the activation update must be a self-contained full tree \
             (tree: Some) — an incremental here panics accesskit_consumer"
        );

        // Seed a REAL consumer from it (panics if not self-contained).
        let harness = ConsumerHarness::seed(initial.clone());
        assert!(
            harness.has_node(accesskit::NodeId(leaf_id.raw().get())),
            "the activation tree must contain the leaf node the AT navigates to"
        );
        let names = labels_with_role(initial, accesskit::Role::Button);
        assert_eq!(
            names,
            vec!["v3".to_string()],
            "activation must resync to the CURRENT label (v3), never a stale \
             earlier value (v1/v2); got {names:?}"
        );
    });
}

// ═════════════════════════════════════════════════════════════════════════
// Cell 2 — HANDSHAKE HIERARCHY (full hierarchy, not a bare root).
// ═════════════════════════════════════════════════════════════════════════

/// The activation-completing tree carries the full published hierarchy — the
/// synthesized window root PLUS every published control — not a bare root.
/// Uses a REAL `column().child(button).child(button)` widget tree and seeds a
/// REAL consumer to prove coherence.
#[test]
fn first_activation_handshake_carries_full_hierarchy_not_bare_root() {
    on_main(|| {
        let mut app = WidgetApp::new(|| {
            WidgetApp::root(
                openapp_widgets::column()
                    .child(openapp_widgets::button("Alpha"))
                    .child(openapp_widgets::button("Beta")),
            )
        });
        let handle = empty_window_handle_for_test_support(WindowId::MAIN);
        let cfg = WindowConfig::default().title("ax-lifecycle-handshake");
        app.window_created(WindowId::MAIN, &cfg, &handle);

        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = VIEWPORT;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        }; // settle layout so committed bounds populate.

        let state = AdapterState::default();
        harness
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime exists")
            .set_adapter_handle(state.clone().into_handle());
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        }; // an Inactive frame — must forward nothing.
        assert_eq!(state.inactive_forwards(), 0, "no build while inactive");

        // Activation → the next frame's forward IS the handshake tree.
        state.activate();
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let forwarded = state.drain_forwarded();
        assert_eq!(forwarded.len(), 1, "one placeholder-completing forward");
        let initial = forwarded.into_iter().next().unwrap();
        assert!(
            initial.tree.is_some(),
            "the handshake tree must be self-contained (tree: Some)"
        );
        assert!(
            initial.nodes.len() >= 3,
            "the handshake must carry the full hierarchy (window root + group + \
             controls), not a bare root; got {} node(s)",
            initial.nodes.len()
        );
        let buttons = labels_with_role(&initial, accesskit::Role::Button);
        assert!(
            buttons.contains(&"Alpha".to_string()) && buttons.contains(&"Beta".to_string()),
            "the activation must expose BOTH labeled controls to the AT; \
             got button labels {buttons:?}"
        );
        // Seeding a real consumer proves the hierarchy is reachable from the
        // root with no orphan (would panic accesskit_consumer::Tree::new).
        let consumer = ConsumerHarness::seed(initial);
        let _ = consumer;
    });
}

// ═════════════════════════════════════════════════════════════════════════
// Cell 3 — WINDOW CLOSE WITH A PENDING UPDATE.
// ═════════════════════════════════════════════════════════════════════════

/// Closing a window (dropping its `Runtime` + `AdapterHandle`) while updates
/// are in flight must neither panic nor corrupt: the AT-side state (the
/// forwarded activation tree + incrementals) outlives the runtime and still
/// applies cleanly to a consumer.
#[test]
fn window_close_with_pending_update_neither_panics_nor_corrupts() {
    on_main(|| {
        let (mut rt, leaf_id, label, state) = bare_leaf_runtime(0xC105, "live", AxRole::Button);

        // Activate + complete the placeholder handshake, then drive one
        // incremental so a real in-flight update exists.
        state.activate();
        tick(&mut rt);
        let mut forwarded = state.drain_forwarded();
        assert_eq!(forwarded.len(), 1, "fixture: the activation forward");
        let initial = forwarded.remove(0);
        mutate_and_tick(&mut rt, leaf_id, &label, "pending");
        let pending = state.drain_forwarded();
        assert!(
            !pending.is_empty(),
            "fixture: the active frame must have forwarded an incremental \
             (the in-flight update)"
        );

        // ── The window closes: drop the runtime MID-lifecycle. ──
        drop(rt);

        // The AT-side state survives (the test still holds its Rc clones) —
        // the activation tree + the pending incrementals apply cleanly.
        let mut consumer = ConsumerHarness::seed(initial);
        for (i, update) in pending.into_iter().enumerate() {
            consumer.apply(update).unwrap_or_else(|e| {
                panic!("pending update #{i} must apply cleanly after window close: {e}")
            });
        }
        assert!(
            consumer.has_node(accesskit::NodeId(leaf_id.raw().get())),
            "after the close + pending-update drain the consumer still resolves \
             the leaf node (no corruption)"
        );
    });
}

// ═════════════════════════════════════════════════════════════════════════
// Cell 4 — MULTI-WINDOW ISOLATION + PER-WINDOW FOCUS.
// ═════════════════════════════════════════════════════════════════════════

/// Two runtimes, each with its own adapter, keep their activation trees
/// disjoint, and focus stays per-window coherent.
#[test]
fn two_windows_stay_isolated_and_focus_is_per_window_coherent() {
    on_main(|| {
        let (mut rt_a, leaf_a, _label_a, state_a) =
            bare_leaf_runtime(0x4001, "WindowA-Control", AxRole::Button);
        let (mut rt_b, leaf_b, _label_b, state_b) =
            bare_leaf_runtime(0x4002, "WindowB-Control", AxRole::Checkbox);

        // Focus each window's own leaf — cross-window focus must NOT bleed.
        rt_a.focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(leaf_a));
        rt_b.focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(leaf_b));

        rt_a.ax_state_for_test().ax_dirty_set_mut().insert(leaf_a);
        rt_b.ax_state_for_test().ax_dirty_set_mut().insert(leaf_b);

        // Activate both; each next tick forwards that window's full tree.
        state_a.activate();
        state_b.activate();
        tick(&mut rt_a);
        tick(&mut rt_b);
        let tree_a = state_a
            .drain_forwarded()
            .into_iter()
            .next()
            .expect("window A activation forward");
        let tree_b = state_b
            .drain_forwarded()
            .into_iter()
            .next()
            .expect("window B activation forward");

        // ── Tree isolation. ──
        let a_buttons = labels_with_role(&tree_a, accesskit::Role::Button);
        let b_checkboxes = labels_with_role(&tree_b, accesskit::Role::CheckBox);
        assert_eq!(
            a_buttons,
            vec!["WindowA-Control".to_string()],
            "window A's activation tree must carry only A's control; got {a_buttons:?}"
        );
        assert_eq!(
            b_checkboxes,
            vec!["WindowB-Control".to_string()],
            "window B's activation tree must carry only B's control; got {b_checkboxes:?}"
        );
        let a_all: Vec<String> = tree_a
            .nodes
            .iter()
            .filter_map(|(_, n)| n.label().map(|s| s.to_string()))
            .collect();
        let b_all: Vec<String> = tree_b
            .nodes
            .iter()
            .filter_map(|(_, n)| n.label().map(|s| s.to_string()))
            .collect();
        assert!(
            !a_all.iter().any(|l| l.contains("WindowB")),
            "window A must never publish window B's control (got {a_all:?})"
        );
        assert!(
            !b_all.iter().any(|l| l.contains("WindowA")),
            "window B must never publish window A's control (got {b_all:?})"
        );

        // ── Per-window focus coherence (NodeIds are WINDOW-LOCAL — the
        //    isolation comes from the separate adapters). ──
        assert_eq!(
            tree_a.focus,
            accesskit::NodeId(leaf_a.raw().get()),
            "window A's published focus must point to A's focused leaf"
        );
        assert_eq!(
            tree_b.focus,
            accesskit::NodeId(leaf_b.raw().get()),
            "window B's published focus must point to B's focused leaf"
        );
        assert!(
            ConsumerHarness::seed(tree_a).has_node(accesskit::NodeId(leaf_a.raw().get())),
            "window A's focused node must be present in window A's own tree"
        );
        assert!(
            ConsumerHarness::seed(tree_b).has_node(accesskit::NodeId(leaf_b.raw().get())),
            "window B's focused node must be present in window B's own tree"
        );
    });
}

// ═════════════════════════════════════════════════════════════════════════
// Cell 5 — THE PLACEHOLDER CONTRACT (quiescent activation + incremental
// resumption).
// ═════════════════════════════════════════════════════════════════════════

/// Activation on a QUIESCENT app (nothing a11y-dirty for many frames) must
/// still forward the full tree on the very next frame — the demand gate, not
/// the dirty set, drives the activation forward. Afterwards the pipeline
/// resumes incrementals that apply cleanly on top of the activation tree in
/// a real consumer.
#[test]
fn quiescent_activation_forwards_full_tree_then_resumes_incrementals() {
    on_main(|| {
        let (mut rt, leaf_id, label, state) = bare_leaf_runtime(0x5001, "s1", AxRole::Button);

        // Several QUIESCENT inactive frames — nothing dirty, nothing built.
        tick(&mut rt);
        tick(&mut rt);
        tick(&mut rt);
        assert_eq!(state.inactive_forwards(), 0, "no build while inactive");
        assert!(state.drain_forwarded().is_empty());

        // Activation on the quiescent app: the NEXT frame must forward the
        // full tree even though ax_dirty_set is empty (the FullTree demand
        // arm is unconditional — a dirty-gated arm would leave the AT on the
        // placeholder forever).
        state.activate();
        tick(&mut rt);
        let forwarded = state.drain_forwarded();
        assert_eq!(
            forwarded.len(),
            1,
            "PLACEHOLDER CONTRACT BINDING: a quiescent app must still forward \
             the activation full tree on the first post-activation frame \
             (got {} forwards)",
            forwarded.len()
        );
        let initial = forwarded.into_iter().next().unwrap();
        assert!(
            initial.tree.is_some(),
            "the activation forward must be self-contained (tree: Some)"
        );
        assert_eq!(
            labels_with_role(&initial, accesskit::Role::Button),
            vec!["s1".to_string()],
            "the quiescent activation tree carries the current state"
        );
        let mut consumer = ConsumerHarness::seed(initial);

        // Post-activation frames resume INCREMENTALS (tree: None) that apply
        // cleanly on top — the steady active pipeline.
        mutate_and_tick(&mut rt, leaf_id, &label, "s2");
        let incrementals = state.drain_forwarded();
        assert!(
            !incrementals.is_empty(),
            "an active adapter receives the post-activation incrementals"
        );
        for (i, update) in incrementals.into_iter().enumerate() {
            consumer.apply(update).unwrap_or_else(|e| {
                panic!("post-activation incremental #{i} must apply cleanly: {e}")
            });
        }
        assert!(
            consumer.has_node(accesskit::NodeId(leaf_id.raw().get())),
            "the consumer still resolves the leaf after the incremental"
        );
    });
}
