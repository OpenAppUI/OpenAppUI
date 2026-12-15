//! WITNESS BATTERY — **`InlineFilePicker` arena-severance blast radius**
//! (architectural_debt.md Entry 1).
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  THE SEVERANCE (same CLASS as the Dialog / SceneView cases)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! `InlineFilePicker` holds a fixed `tree: Tree<FsPickerModel>` INLINE and paints
//! it via `self.tree.paint(ctx, bounds)` (`inline_file_picker.rs:971`) with the
//! DEFAULT (empty) `children()` + DEFAULT (no-op) `register_children()`
//! (`inline_file_picker.rs:1019-1025` "the picker is a leaf at the arena layer").
//! So the inner `Tree` — a genuine arena-backed widget — is NEVER handed to
//! `WidgetArena::insert_dyn`, and every arena-keyed hook the `Tree` would fire on
//! insert (`arena.rs:1437/1465/1490/1514/1548`) is SEVERED for it.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  WHY THIS SHAPE DIFFERS FROM `Dialog` (no user content-injection)
//!
//! `Dialog<C: Widget, A>` takes ARBITRARY content, so you can hand it a
//! `dynamic` / `TextField` / droppable `Tree` and watch each hook strand.
//! `InlineFilePicker` takes NO content — its body is the FIXED
//! `Tree<FsPickerModel>` (a leaf-painting row stack of PAINTED labels, no
//! editable text, no reactive node, no wired `on_drop`). So the severance blast
//! radius is NARROWER and shape-specific:
//!
//!   * RENDER (hook 1)  — GREEN: the inline `self.tree.paint` fallback renders
//!     the rows; severance is specific, not total.
//!   * ARENA-REACHABILITY (hook 2) — RED: the inner `Tree` is not in the arena.
//!     This is the ROOT severance; every hook below is a consequence of it.
//!   * SELF-REPAINT (hook 4) — GREEN (PRESERVED): the picker deliberately routes
//!     the one self-repaint id it needs (the `live_watch` effect's repaint)
//!     through its OWN `widget_id_sink` → `bound_id` (`inline_file_picker.rs:1052`),
//!     which IS bound because the picker itself is a normally-registered widget.
//!     The picker is a SEVERER of its child, not itself severed. (The inner
//!     Tree's OWN `bound_id` is severed, but nothing in the picker reads it.)
//!   * DROP-TARGET (hook 7) — RED: the `Tree`'s UNCONDITIONAL reorder drop-target
//!     registration (`tree/widget.rs:1558`) never fires because the Tree is not
//!     in the arena — the picker can never host a droppable/reorderable tree.
//!   * REACTIVE-SWAP (hook 3) — N/A: the picker holds NO `Dynamic` node (it is
//!     self-managing by DOCTRINE — `inline_file_picker.rs:21-28` — precisely
//!     because reactive-swap is P0-dead on the prod mount path). No reactive node
//!     ⇒ nothing for the severance to strand. Characterized, not faked.
//!   * TEXT-MODEL (hook 5) / FINDABLE (hook 6) — N/A: the fixed Tree content is
//!     PAINTED labels, carrying no `TextModel` and no `Findable` widget. No such
//!     element ⇒ nothing for the severance to strand. Characterized, not faked.
//!
//! Every RED here is READ OFF THE LIVE ARENA (band-aid-immune) and paired with a
//! bare-mount CONTROL (the SAME child — a `Tree` / `dynamic` / `TextField` —
//! mounted DIRECTLY as the app root) that is GREEN, so a RED in the subject is
//! attributable to the `InlineFilePicker` wrapper, not harness misuse.
//!
//! DO NOT #[ignore], weaken, or "fix" any RED — the reds are the deliverable
//! (they flip GREEN when the inner Tree is arena-migrated, the same fix the
//! Dialog reactive witness gates).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::path::PathBuf;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::WindowId;
use openapp_platform_services::MockFileSystemService;
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_text::EditHistory;
use openapp_widget::{dynamic, Dynamic, Runtime, Widget, WidgetApp, WidgetArena};
use openapp_widgets::tree::Tree;
use openapp_widgets::{
    container, inline_file_picker, text, text_field, DragPayload, InlineFilePicker, TreeDrop,
};

use common::{paint_into_mock, MockPainter};

// ─────────────────────────────────────────────────────────────────────────────
//  `on_main` single-worker serializer (canonical crate template — the runtime is
//  main-thread-pinned via `assert_main_thread`, so every body runs on ONE worker
//  thread to avoid the thread-affinity flake task_7cb0d392). The worker init
//  ALSO installs the default text-model + findable registry factories (mirroring
//  `seam_p3_7_c2_text_area_arena_install_lifecycle.rs:60-61`) so the TEXT-MODEL /
//  FINDABLE registry `count()` observables read a REAL registry, not the no-op.
// ─────────────────────────────────────────────────────────────────────────────

fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_widgets_testkit::on_main(move || {
        static INIT: std::sync::Once = std::sync::Once::new();
        INIT.call_once(|| {
            // The findable index is concrete; install the text-model registry
            // so both hook-5/6 count-delta observables remain meaningful.
            openapp_text::install_default_text_model_registry_factory();
        });
        f()
    })
}

// ─────────────────────────────────────────────────────────────────────────────
//  Live-arena walk helpers (generalize the reference witness `find_dynamic`)
// ─────────────────────────────────────────────────────────────────────────────
fn tree_reachable(rt: &Runtime, id: WidgetId) -> bool {
    rt.find(openapp_platform::query::Query::type_name("Tree").in_subtree(id))
        .first()
        .copied()
        .is_some()
}

/// The `type_name()` of the `Dynamic` node's single child (the swapped leaf).
fn dynamic_child_type(rt: &Runtime, node_id: WidgetId) -> Option<&'static str> {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id)?;
    let mut kids = Vec::new();
    w.children(&mut kids);
    let child = kids.first().copied()?;
    Some(rt.arena().get(child)?.type_name())
}

/// The runtime's mounted capability registry is the authoritative liveness
/// fact.
fn bound_own_id(rt: &Runtime, id: WidgetId) -> Option<WidgetId> {
    rt.arena()
        .mounted_capabilities_handle()
        .is_mounted(id)
        .then_some(id)
}

// ─────────────────────────────────────────────────────────────────────────────
//  A minimal in-memory `BasicTreeModel` (the bare-`Tree` CONTROL child; copied
//  from `behav_s43_tree_on_drop_payload.rs`). root(0) → [a(1), b(2)]; a → [a1(3)].
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone)]
struct RowData {
    label: String,
    expandable: bool,
}

impl RowData {
    fn label(&self) -> &str {
        &self.label
    }
    fn is_expandable(&self) -> bool {
        self.expandable
    }
}

impl std::fmt::Display for RowData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

struct RecordingModel {
    notifier: openapp_model::TreeNotifier,
    nodes: Vec<RowData>,
    moves: Rc<RefCell<Vec<(u32, u32, usize)>>>,
}

impl RecordingModel {
    fn new(moves: Rc<RefCell<Vec<(u32, u32, usize)>>>) -> Self {
        Self {
            notifier: Default::default(),
            nodes: vec![
                RowData {
                    label: "root".into(),
                    expandable: true,
                },
                RowData {
                    label: "a".into(),
                    expandable: true,
                },
                RowData {
                    label: "b".into(),
                    expandable: false,
                },
                RowData {
                    label: "a1".into(),
                    expandable: false,
                },
            ],
            moves,
        }
    }
}

impl openapp_model::TreeNavigation for RecordingModel {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        0
    }
    fn child_slots_untracked(&self, id: Self::NodeId) -> openapp_model::TreeChildren<Self::NodeId> {
        openapp_model::TreeChildren::dense(match id {
            0 => vec![1, 2],
            1 => vec![3],
            _ => vec![],
        })
    }
}

impl openapp_model::ModelPublisher for RecordingModel {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.notifier.clone()
    }
}

impl openapp_model::TreeModel for RecordingModel {
    type Item = RowData;

    fn parent_untracked(&self, id: u32) -> Option<u32> {
        openapp_widgets_testkit::tree_parent_by_search(self, id)
    }

    fn item_untracked(&self, id: u32) -> Option<RowData> {
        let node: &RowData = { &self.nodes[id as usize] };
        Some(node.clone())
    }

    fn is_expandable_untracked(&self, id: u32) -> bool {
        let node: &RowData = { &self.nodes[id as usize] };
        node.is_expandable()
    }
}

impl openapp_model::MovableTreeModel for RecordingModel {
    fn move_node(
        &mut self,
        src: u32,
        dest: u32,
        position: usize,
    ) -> Result<(), openapp_model::MoveRefused> {
        self.moves.borrow_mut().push((src, dest, position));
        Ok(())
    }
}

/// A bare `Tree<RecordingModel>` with the root expanded — the CONTROL "same
/// child" for render / reachability / self-repaint.
fn recording_tree() -> Tree<RecordingModel> {
    let tree = Tree::new(
        RecordingModel::new(Rc::new(RefCell::new(Vec::new()))),
        openapp_widgets::TreeCell::display,
    );
    tree.expand(0);
    tree
}

// ─── Picker geometry + tempdir entries the render witness paints over ────────

const VIEW_W: f32 = 320.0;
const VIEW_H: f32 = 600.0;

fn bounds() -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: VIEW_W,
            height: VIEW_H,
        },
    }
}

/// Count of `DrawParagraph` ops in the painted op stream (the widget's real ink).
fn paragraph_count(mock: &MockPainter) -> usize {
    mock.paragraph_calls().count()
}

// ═════════════════════════════════════════════════════════════════════════════
//  HOOK 1 — RENDER  ·  GREEN (severance is specific, not total)
// ═════════════════════════════════════════════════════════════════════════════

/// EXPECTED GREEN. **RECONCILED at phase7.3 `p7-3-14` (the arena-sole-owner
/// migration), per the INDEX Characterization-GREEN obligations table:** re-homed
/// from a DIRECT `paint_into_mock(&picker, ..)` (which pre-migration exercised the
/// inline `self.tree.paint` severance shortcut) to a RUNTIME-MOUNTED paint —
/// `insert_dyn` + `set_root` + `runtime.layout` + `runtime.paint(&mut
/// MockPainter)` — so the inner `Tree` paints UNDER ITS OWN ARENA ID through the
/// real `paint_subtree` walk. The ≥1-paragraph observable is unchanged, but it now
/// holds through the REAL mounted paint path: a mis-registered / zero-rect Tree
/// re-REDs it, so this baseline is now LOAD-BEARING on the child registration.
///
/// (AP#18 note: while the coexistence dual-mode fallback remains — ADR §10.5,
/// retired at `p7-3-04b`/`p7-3-06a` — a bare `register_children` revert leaves the
/// inner `Tree` in the wrapper's PENDING slot (`tree` stays `Some`), so even on
/// this MOUNTED path the picker's dual-mode `paint` falls back to the INLINE
/// `self.tree.paint` branch and THIS baseline alone stays green on that revert.
/// The HOOK-2 reachability red + the HOOK-7 drop-target red carry the revert's RED
/// signal — matching the DTP `p7-3-13` precedent. The reconciliation still moves
/// the render observable onto the real mounted paint-walk: a mis-registered /
/// zero-rect Tree in the SHIPPED migration re-REDs it.)
#[test]
fn inline_file_picker_leaf_rows_render() {
    let paras = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let tmp = tempfile::tempdir().expect("tempdir");
            let root: PathBuf = tmp.path().to_path_buf();
            std::fs::write(root.join("a.txt"), b"a").expect("write a");
            std::fs::write(root.join("b.txt"), b"b").expect("write b");
            std::fs::create_dir(root.join("subdir")).expect("mkdir");

            let picker: InlineFilePicker =
                inline_file_picker(root).with_file_system(MockFileSystemService::new());
            // Expand the root on the pending value box BEFORE mount — the
            // `expanded_ids` signal rides the Tree into the arena at insert.
            picker.expand_root();

            // phase7.3 `p7-3-14` runtime-mounted paint: `insert_dyn` fires the
            // picker's `register_children` (draining the inner Tree into the
            // arena), `set_root` + `layout` size it, and `runtime.paint` walks
            // the arena, painting the now-registered Tree's rows under its OWN id.
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(9404).unwrap()));
            let (id, _h) = runtime.insert_dyn_scoped(Box::new(picker));
            runtime.set_root(id);
            runtime.layout(bounds().size);
            let mut mock = MockPainter::new();
            runtime.paint(&mut mock);
            paragraph_count(&mock)
        })
    });
    assert!(
        paras >= 1,
        "RENDER baseline (runtime-mounted, phase7.3 p7-3-14): a MOUNTED \
         InlineFilePicker must paint its arena-resident inner Tree's rows through \
         the runtime paint-walk under the Tree's own id — got {paras} DrawParagraph \
         ops. Zero means the inner-Tree registration (register_children) or its \
         layout rect regressed."
    );
}

/// NON-VACUITY CONTROL for RENDER — the SAME child (a bare `Tree`) mounted
/// directly paints its rows. GREEN, proving the harness + Tree paint work.
#[test]
fn inline_file_picker_control_bare_tree_renders() {
    let paras = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let tree = recording_tree();
            let mock = paint_into_mock(&tree, bounds());
            paragraph_count(&mock)
        })
    });
    assert!(
        paras >= 1,
        "CONTROL (GREEN): a bare Tree painted directly must emit >=1 label \
         DrawParagraph — got {paras}. If this reds the harness is at fault, not the \
         picker."
    );
}

// ═════════════════════════════════════════════════════════════════════════════
//  HOOK 2 — ARENA-REACHABILITY  ·  RED (the ROOT severance)
// ═════════════════════════════════════════════════════════════════════════════

/// EXPECTED RED (severed). WHY: the InlineFilePicker's default empty `children()`
/// + no-op `register_children()` mean its inner `Tree<FsPickerModel>` is never
/// handed to `insert_dyn`, so it is UNREACHABLE via the live arena `children()`
/// walk from the picker root. The D1 binding ("everything in the scene is a
/// Widget in the arena") is violated. Greens when the inner Tree is arena-migrated.
#[test]
fn inline_file_picker_inner_tree_reachable_in_arena() {
    let reachable = on_main(|| {
        let picker = || WidgetApp::root(inline_file_picker(std::env::temp_dir()));
        let app = WidgetApp::new(picker);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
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
        };
        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let root_id = rt.root().expect("root mounted");
        tree_reachable(rt, root_id)
    });
    assert!(
        reachable,
        "SEVERANCE (RED at HEAD): the InlineFilePicker's inner Tree is NOT reachable \
         in the live arena. `InlineFilePicker` keeps the default empty children() + \
         no-op register_children() (inline_file_picker.rs:1019-1025) and paints the \
         Tree inline (:971), so the Tree never enters insert_dyn → every arena-keyed \
         hook it would fire is severed. FIX: register the inner Tree into the arena."
    );
}

/// NON-VACUITY CONTROL for ARENA-REACHABILITY — the SAME child (a bare `Tree`)
/// mounted directly IS reachable (it is the arena root). GREEN.
#[test]
fn inline_file_picker_control_bare_tree_reachable_in_arena() {
    let reachable = on_main(|| {
        let tree = || WidgetApp::root(recording_tree());
        let app = WidgetApp::new(tree);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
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
        };
        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let root_id = rt.root().expect("root mounted");
        tree_reachable(rt, root_id)
    });
    assert!(
        reachable,
        "CONTROL (GREEN): a bare Tree mounted directly as the app root must be \
         reachable in the arena (it IS the root). If this reds the harness/walk is at \
         fault, not the picker."
    );
}

// ═════════════════════════════════════════════════════════════════════════════
//  HOOK 4 — SELF-REPAINT  ·  GREEN (PRESERVED via the picker's own widget_id_sink)
// ═════════════════════════════════════════════════════════════════════════════

/// EXPECTED GREEN (works — the ONE hook the picker preserves). WHY: the picker is
/// itself a normally-registered widget, and it exposes its OWN `widget_id_sink` →
/// `bound_id` (inline_file_picker.rs:1052) which the arena binds at insert. That
/// is exactly how the picker's `live_watch` effect schedules its own repaint
/// (`enqueue_pending_widget_dirty(bound_id, PaintOnly)`), so self-repaint is NOT
/// severed at the picker level. (The severance is that the picker's CHILD Tree's
/// own `bound_id` is never bound — but nothing in the picker reads it; the effect
/// routes through the PICKER's id. The picker is a SEVERER, not itself severed.)
#[test]
fn inline_file_picker_self_repaint_own_id_binds() {
    let (root_id, bound) = on_main(|| {
        let picker = || WidgetApp::root(inline_file_picker(std::env::temp_dir()));
        let app = WidgetApp::new(picker);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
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
        };
        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let root_id = rt.root().expect("root mounted");
        (root_id, bound_own_id(rt, root_id))
    });
    assert_eq!(
        bound,
        Some(root_id),
        "SELF-REPAINT (GREEN expected): the picker's own widget_id_sink → bound_id \
         must be bound to its arena id at insert (arena.rs:1514-1522), so its \
         live_watch effect can schedule its own repaint. The picker deliberately \
         routes self-repaint through its OWN registration (the workaround for its \
         child-severance) — unlike a Dialog whose severed child probe stays None."
    );
}

/// NON-VACUITY CONTROL for SELF-REPAINT — the SAME child (a bare `Tree`, which
/// also exposes `widget_id_sink` → its `bound_id`) binds its own id at mount. GREEN.
#[test]
fn inline_file_picker_control_bare_tree_own_id_binds() {
    let (root_id, bound) = on_main(|| {
        let tree = || WidgetApp::root(recording_tree());
        let app = WidgetApp::new(tree);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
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
        };
        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let root_id = rt.root().expect("root mounted");
        (root_id, bound_own_id(rt, root_id))
    });
    assert_eq!(
        bound,
        Some(root_id),
        "CONTROL (GREEN): a bare Tree mounted directly binds its widget_id_sink → \
         bound_id at insert. If this reds the binding path is at fault, not the picker."
    );
}

// ═════════════════════════════════════════════════════════════════════════════
//  HOOK 7 — DROP-TARGET  ·  RED (the Tree's reorder drop-target is severed)
// ═════════════════════════════════════════════════════════════════════════════

/// EXPECTED RED (severed). WHY: `Tree::register_drop_targets` (tree/widget.rs:1558)
/// UNCONDITIONALLY registers a `NodeId` reorder drop-target (+ a `DragPayload`
/// file-drag sidecar when `on_drop` is set) on insert. Inside the picker the Tree
/// is never inserted, so that registration never runs — the picker can never host
/// a droppable / reorderable tree. The band-aid-immune necessary condition is
/// arena-reachability of the Tree (its private `FsNodeId` NodeId type cannot be
/// named from an integration test, so `has_drop_target_erased(tree_id, ..)` is not
/// directly checkable on the subject); an unreachable Tree provably ran no
/// registration. Shares the hook-2 root cause; the CONTROL below gives it teeth by
/// demonstrating the concrete drop-target a directly-mounted Tree DOES register.
#[test]
fn inline_file_picker_inner_tree_drop_target_severed() {
    let reachable = on_main(|| {
        let picker = || WidgetApp::root(inline_file_picker(std::env::temp_dir()));
        let app = WidgetApp::new(picker);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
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
        };
        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let root_id = rt.root().expect("root mounted");
        tree_reachable(rt, root_id)
    });
    assert!(
        reachable,
        "SEVERANCE (RED at HEAD): the picker's inner Tree is not in the arena, so its \
         unconditional register_drop_targets (tree/widget.rs:1558) never ran — no \
         reorder / DragPayload drop-target exists for it. The CONTROL proves a \
         directly-mounted Tree registers + routes a real drop; the picker strands it. \
         FIX: register the inner Tree so its drop-target hook fires."
    );
}

/// NON-VACUITY CONTROL for DROP-TARGET — the SAME child (a bare `Tree`) inserted
/// directly registers its `NodeId` reorder sidecar AND (with `on_drop`) its
/// `DragPayload` sidecar, and an invoked file-drag drop reaches the handler. GREEN.
/// (The behav_s43 idiom — the concrete "what is lost" the subject strands.)
#[test]
fn inline_file_picker_control_bare_tree_registers_reorder_drop_target() {
    on_main(|| {
        // `(row key, dropped paths)` log.
        type DropLog = Rc<RefCell<Vec<(String, Vec<PathBuf>)>>>;
        let dropped: DropLog = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&dropped);
        let tree = Tree::new(
            RecordingModel::new(Rc::new(RefCell::new(Vec::new()))),
            openapp_widgets::TreeCell::display,
        )
        .reorderable();
        let _sub_dropped = tree.dropped().subscribe(move |d: &TreeDrop<u32>| {
            // The payload carries the target's NodeId; resolve it through the
            // model's own table (0 = root).
            let label = ["root", "a", "b", "a1"][d.target as usize].to_string();
            sink.borrow_mut().push((label, d.payload.paths.clone()));
        });
        tree.expand(0);

        let mut arena = WidgetArena::new();
        let (id, _handle) = arena.insert_dyn(Box::new(tree));

        // The unconditional NodeId reorder sidecar + the on_drop DragPayload sidecar
        // both survive the insert registration.
        assert!(
            arena.has_drop_target::<u32>(id),
            "CONTROL (GREEN): a directly-inserted Tree registers its NodeId reorder \
             drop-target."
        );
        assert!(
            arena.has_drop_target::<DragPayload>(id),
            "CONTROL (GREEN): a directly-inserted Tree with on_drop registers its \
             DragPayload file-drag drop-target."
        );

        // An invoked DragPayload drop over the root row routes to the on_drop handler.
        let payload = DragPayload::new(vec![PathBuf::from("notes.md")]);
        assert!(arena.invoke_drop_target::<DragPayload>(
            id,
            payload,
            openapp_geo::space::Point::<openapp_geo::space::Local>::new(4.0, 3.0)
        ));
        SignalRuntime::flush();
        assert_eq!(
            *dropped.borrow(),
            vec![("root".to_string(), vec![PathBuf::from("notes.md")])],
            "CONTROL (GREEN): the invoked DragPayload drop must reach the Tree's \
             on_drop handler — this is exactly the capability the picker's inline \
             Tree is severed from."
        );
    });
}

// ═════════════════════════════════════════════════════════════════════════════
//  HOOK 3 — REACTIVE-SWAP  ·  N/A (characterized, not faked green)
// ═════════════════════════════════════════════════════════════════════════════

/// EXPECTED GREEN — but as an N/A CHARACTERIZATION, not a hook that works despite
/// severance. WHY: the headline Dialog bug (a `dynamic` body that never
/// registers → never mints → never swaps) has NO VICTIM in the picker: the
/// picker takes no injected content and is self-managing BY DOCTRINE
/// (inline_file_picker.rs:21-28) — it holds ZERO `Dynamic` nodes precisely
/// because reactive-swap is P0-dead on the prod mount path. So the correct/desired
/// state is "no severed reactive node reachable from the picker root" → None.
/// (Contrast: `Dialog::new(dynamic(..))` DOES strand a Dynamic —
/// see behav_dialog_reactive_content_severed.rs.)
#[test]
fn inline_file_picker_reactive_swap_not_applicable_fixed_tree() {
    let has_dynamic = on_main(|| {
        let picker = || WidgetApp::root(inline_file_picker(std::env::temp_dir()));
        let app = WidgetApp::new(picker);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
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
        };
        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let root_id = rt.root().expect("root mounted");
        {
            // mounted: registration reachability before layout/teardown is the fixture premise.
            (rt).find(
                openapp_platform::query::Query::of::<Dynamic<i32>>()
                    .in_subtree(root_id)
                    .mounted(),
            )
            .first()
            .copied()
        }
        .is_some()
    });
    assert!(
        !has_dynamic,
        "REACTIVE-SWAP N/A: the InlineFilePicker holds no Dynamic node (self-managing \
         by doctrine — reactive-swap is P0-dead on the mount path), so there is no \
         reactive subtree for the arena-severance to strand. This hook manifests only \
         for content-injecting severers like Dialog."
    );
}

/// NON-VACUITY CONTROL for REACTIVE-SWAP — the reference-blessed anchor: a bare
/// `dynamic` mounted DIRECTLY registers into the arena AND swaps its child
/// leaf type on a signal flip. GREEN, proving reactive-swap WORKS in general (so
/// its absence in the picker is by design, not harness failure).
#[test]
fn inline_file_picker_control_bare_dynamic_swaps() {
    let (found, type_before, type_after) = on_main(|| {
        let key = Signal::new(0i32);
        let node = {
            let key = key.clone();
            move || {
                WidgetApp::root(dynamic(key.clone(), (), |k: &i32, _| -> Box<dyn Widget> {
                    match *k {
                        0 => Box::new(container()),
                        _ => Box::new(text("swapped")),
                    }
                }))
            }
        };
        let app = WidgetApp::new(node);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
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
        };

        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let root_id = rt.root().expect("root mounted");
        let nid = {
            // mounted: registration reachability before layout/teardown is the fixture premise.
            (rt).find(
                openapp_platform::query::Query::of::<Dynamic<i32>>()
                    .in_subtree(root_id)
                    .mounted(),
            )
            .first()
            .copied()
        };
        let found = nid.is_some();
        let (tb, ta) = match nid {
            Some(nid) => {
                let tb = dynamic_child_type(rt, nid);
                key.set(1);
                {
                    let __w606_frame_count: u64 = 5;
                    let _ = harness.now();
                    for _ in 0..__w606_frame_count {
                        let _ = harness.tick();
                    }
                };
                let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
                let ta = dynamic_child_type(rt, nid);
                (tb, ta)
            }
            None => (None, None),
        };
        (found, tb, ta)
    });
    assert!(
        found,
        "CONTROL (GREEN): a bare dynamic must register into the arena"
    );
    assert_eq!(
        type_before,
        Some("Container"),
        "CONTROL: initial arm (key=0)"
    );
    assert_eq!(
        type_after,
        Some("Text"),
        "CONTROL (GREEN): a bare dynamic swaps Container -> Text on a signal flip \
         — reactive-swap works; the picker simply holds no reactive node."
    );
}

// ═════════════════════════════════════════════════════════════════════════════
//  HOOKS 5 + 6 — TEXT-MODEL / FINDABLE  ·  N/A (characterized, not faked green)
// ═════════════════════════════════════════════════════════════════════════════

/// EXPECTED GREEN — N/A CHARACTERIZATION. WHY: a `TextField`/`TextArea` body in a
/// severer strands its `TextModel` (its register_text_model never fires). The
/// picker's fixed Tree content is PAINTED labels with NO editable text widget, so
/// there is no `TextModel` for the severance to strand: inserting the picker grows
/// the window `text_registry` by ZERO. (The CONTROL proves the registration
/// mechanism works — a TextField DOES grow it — so this is a genuine "no such
/// element", not a broken harness.)
#[test]
fn inline_file_picker_text_model_not_applicable() {
    let (before, after) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(9401).unwrap()));
            let before = runtime.arena().text_registry().count();
            let picker = inline_file_picker(std::env::temp_dir());
            let (id, _h) = runtime.insert_dyn_scoped(Box::new(picker));
            runtime.set_root(id);
            runtime.layout(Size {
                width: 320.0,
                height: 200.0,
            });
            let after = runtime.arena().text_registry().count();
            (before, after)
        })
    });
    assert_eq!(
        after, before,
        "TEXT-MODEL N/A: the InlineFilePicker (a painted-label Tree, no editable \
         text) registers ZERO text models — there is no TextModel for the \
         arena-severance to strand. before={before} after={after}. This hook \
         manifests only for a severer holding a TextField/TextArea (e.g. a Dialog)."
    );
}

/// EXPECTED GREEN — N/A CHARACTERIZATION. WHY: a `Findable` body in a severer is
/// invisible to Cmd+F (its register_findable never fires). The picker's fixed Tree
/// content is painted labels with NO `Findable` widget, so inserting the picker
/// grows the window `findable_registry` by ZERO. (The CONTROL proves the mechanism
/// works — a TextField IS findable — so this is a genuine "no such element".)
#[test]
fn inline_file_picker_findable_not_applicable() {
    let (before, after) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(9402).unwrap()));
            let before = runtime.arena().findable_registry().count();
            let picker = inline_file_picker(std::env::temp_dir());
            let (id, _h) = runtime.insert_dyn_scoped(Box::new(picker));
            runtime.set_root(id);
            runtime.layout(Size {
                width: 320.0,
                height: 200.0,
            });
            let after = runtime.arena().findable_registry().count();
            (before, after)
        })
    });
    assert_eq!(
        after, before,
        "FINDABLE N/A: the InlineFilePicker (painted-label Tree, no Findable widget) \
         registers ZERO findables — nothing for the arena-severance to strand from \
         Cmd+F. before={before} after={after}. This hook manifests only for a severer \
         holding a Findable field."
    );
}

/// NON-VACUITY CONTROL for TEXT-MODEL + FINDABLE — the SAME kind of child that
/// WOULD strand in a content-injecting severer: a `TextField` inserted directly
/// grows BOTH the text-model AND the findable registry. GREEN, proving both
/// mechanisms work (so the picker's zero-growth above is "no such element", not a
/// broken registry).
#[test]
fn inline_file_picker_control_text_field_registers_text_model_and_findable() {
    let (tm_grew, fnd_grew) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(9403).unwrap()));
            let tm_before = runtime.arena().text_registry().count();
            let fnd_before = runtime.arena().findable_registry().count();

            let field = text_field(EditHistory::new(openapp_text::GapBuffer::from(
                "hello".to_string(),
            )))
            .build();
            let (id, _h) = runtime.insert_dyn_scoped(Box::new(field));
            runtime.set_root(id);
            runtime.layout(Size {
                width: 320.0,
                height: 200.0,
            });

            let tm_after = runtime.arena().text_registry().count();
            let fnd_after = runtime.arena().findable_registry().count();
            (tm_after > tm_before, fnd_after > fnd_before)
        })
    });
    assert!(
        tm_grew,
        "CONTROL (GREEN): a directly-inserted TextField must grow the text-model \
         registry (register_text_model fires at arena.rs:1465). If this reds the \
         registry factory is not installed, not a picker bug."
    );
    assert!(
        fnd_grew,
        "CONTROL (GREEN): a directly-inserted TextField must grow the findable \
         registry (register_findable fires at arena.rs:1490)."
    );
}
