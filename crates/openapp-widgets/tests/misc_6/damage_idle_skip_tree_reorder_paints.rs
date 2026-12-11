//! Current contract: the mutable model publishes its committed reorder through
//! ModelReactivity. Tree has no manual repaint compensation. The historical
//! regression narrative below records the original failure and earlier fix.
//!
//! Steady-idle-skip × Tree drag-reorder — the post-drop frame MUST
//! paint (it must NOT be steady-idle-skipped).
//!
//! ════════════════════════════════════════════════════════════════════
//! Why this file exists (council blocker on the idle-skip landing)
//! ════════════════════════════════════════════════════════════════════
//!
//! The Tree drag-reorder is the canonical "model-mutation one-state
//! wake": `move_node` mutates the tree STRUCTURE the paint body walks
//! through an UNSUBSCRIBED `Rc<RefCell<N>>` (no `Signal::set`), and the
//! P4.5.2 one-state migration routed its repaint through
//! `SignalRuntime::mark_pending_paint()` ALONE — which schedules a WAKE
//! but marks NO arena widget paint-dirty. Under the steady-idle skip
//! (ARCH §15.3 `paint::idle_skip`) such a frame has an EMPTY
//! `DamageSet` and an unchanged fingerprint, so pre-fix-up the skip
//! swallowed the reorder frame: the model (and, in file-explorer, the
//! filesystem) updated but the moved row stayed painted in its OLD
//! position until the next genuinely-dirty event.
//!
//! The fix-up makes both `move_node` arms (the erased drop closure in
//! `Widget::register_drop_targets` and the `DropTarget::on_drop`
//! trait body it mirrors) ALSO enqueue a `PaintOnly` pending-dirty
//! entry for the Tree widget itself, so the post-drop frame carries
//! non-empty damage and paints the reordered rows. The existing
//! one-state seam (`seam_p4_5_red_tree_one_state.rs`) pins only the
//! WAKE (`has_pending() == true`); THIS file pins the PAINT.
//!
//! # RED-on-disk-first (AP#15)
//!
//! RED against the idle-skip landing (94ba92be) without the Tree
//! fix-up: the post-drop frame idle-skips (one `paint::idle_skip`, no
//! `frame::complete`, no `widget::paint` span for the Tree). GREEN
//! once the drop arms enqueue the PaintOnly dirty entry.
//!
//! # Band-aid immunity
//!
//! - The pre-drop steady frame MUST still idle-skip (frame 2 sanity) —
//!   a "fix" that blanket-disables the skip for Tree windows (e.g.
//!   `wants_continuous_repaint = true` on Tree) turns that arm RED,
//!   forcing the surgical dirty-marking fix instead.
//! - The post-drop frame must paint the Tree EXACTLY once (span count
//!   1) AND the visible-row walk must show the reordered structure —
//!   ties the repaint to the real mutation, not to a coincidental
//!   full-tree fallback.
//! - The frame AFTER the reorder frame re-arms the skip (frame 5) —
//!   pins that the fix marks dirty once, not persistently.

#![deny(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Mutex;

use common::on_main;
use openapp_geo::{Point, Rect, Size};
use openapp_paint::{Color, Image, Paint, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_platform::WindowId;
use openapp_signals::SignalRuntime;
use openapp_trace::{OwnedFieldValue, TestSubscriber, TraceKind, TraceRecord};
use openapp_widget::drag::DragEvent;
use openapp_widget::Runtime;
use openapp_widgets::Tree;

// ── env critical-section lock (HARD RULE #4) ──────────────────────────

static ENV_LOCK: Mutex<()> = Mutex::new(());

const ENV_FLAG: &str = "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT";

/// RAII guard: ALWAYS removes the env var on drop — partial repaint is
/// opt-OUT, so "restore" means REMOVE (unset IS the engaged default).
struct EnvRestoreGuard;

impl Drop for EnvRestoreGuard {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) };
    }
}

// ── Minimal recording painter (paragraph-counting — Tree rows are
//    label paragraphs, not solid fills) ────────────────────────────────

struct PaintProbe {
    paragraphs: Cell<usize>,
}

impl PaintProbe {
    fn new() -> Self {
        Self {
            paragraphs: Cell::new(0),
        }
    }
}

impl openapp_paint::PainterSealForTest for PaintProbe {}
impl Painter for PaintProbe {
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _: f32, _: f32) {}
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: &Paint) {
    }
    fn fill_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn stroke_rect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn stroke_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn fill_path(&mut self, _: &Path, _: &Paint) {}
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
    fn fill_circle(
        &mut self,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn draw_paragraph(
        &mut self,
        _: &dyn Paragraph,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        self.paragraphs.set(self.paragraphs.get() + 1);
    }
    fn draw_image(
        &mut self,
        _: &Image,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
    fn push_layer(&mut self, _: f32) {}
    fn pop_layer(&mut self) {}
    fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
    fn clear_active_clip(&mut self, _: Color) {}
    fn clip_to_damage_rects(&mut self, _: &[Rect]) {}
}

// ── ReorderModel — the REAL-mutating fixture from the one-state seam ──

#[derive(Clone)]
struct ReorderNode {
    label: String,
    expandable: bool,
}
impl ReorderNode {
    fn label(&self) -> &str {
        &self.label
    }
    fn is_expandable(&self) -> bool {
        self.expandable
    }
}

impl std::fmt::Display for ReorderNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

struct ReorderModel {
    notifier: openapp_model::TreeNotifier,
    nodes: HashMap<u32, ReorderNode>,
    children: HashMap<u32, Vec<u32>>,
}
impl ReorderModel {
    fn new() -> Self {
        let mut nodes = HashMap::new();
        nodes.insert(
            0,
            ReorderNode {
                label: "Root".into(),
                expandable: true,
            },
        );
        nodes.insert(
            1,
            ReorderNode {
                label: "Child A".into(),
                expandable: false,
            },
        );
        nodes.insert(
            2,
            ReorderNode {
                label: "Child B".into(),
                expandable: false,
            },
        );
        let mut children = HashMap::new();
        children.insert(0u32, vec![1u32, 2u32]);
        Self {
            notifier: Default::default(),
            nodes,
            children,
        }
    }
}
impl openapp_model::TreeNavigation for ReorderModel {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        0
    }
    fn child_slots_untracked(&self, id: Self::NodeId) -> openapp_model::TreeChildren<Self::NodeId> {
        openapp_model::TreeChildren::dense(self.children.get(&id).cloned().unwrap_or_default())
    }
}

impl openapp_model::ModelPublisher for ReorderModel {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.notifier.clone()
    }
}

impl openapp_model::TreeModel for ReorderModel {
    type Item = ReorderNode;

    fn parent_untracked(&self, id: u32) -> Option<u32> {
        openapp_widgets_testkit::tree_parent_by_search(self, id)
    }

    fn item_untracked(&self, id: u32) -> Option<ReorderNode> {
        let node: &ReorderNode = {
            self.nodes
                .get(&id)
                .expect("ReorderModel: node lookup must hit (test seeds ids 0,1,2)")
        };
        Some(node.clone())
    }

    fn is_expandable_untracked(&self, id: u32) -> bool {
        let node: &ReorderNode = {
            self.nodes
                .get(&id)
                .expect("ReorderModel: node lookup must hit (test seeds ids 0,1,2)")
        };
        node.is_expandable()
    }
}

impl openapp_model::MovableTreeModel for ReorderModel {
    fn move_node(
        &mut self,
        src: u32,
        dest: u32,
        position: usize,
    ) -> Result<(), openapp_model::MoveRefused> {
        let before = self.children.clone();
        for kids in self.children.values_mut() {
            kids.retain(|&c| c != src);
        }
        let dest_kids = self.children.entry(dest).or_default();
        let pos = position.min(dest_kids.len());
        dest_kids.insert(pos, src);
        if self.children != before {
            self.notifier.notify(&openapp_model::TreeChange::Reset);
        }
        Ok(())
    }
}

fn visible_rows(runtime: &Runtime, tree_id: openapp_geo::WidgetId) -> Vec<u32> {
    let arena_ref = runtime.arena();
    let widget = arena_ref
        .get(tree_id)
        .expect("tree widget present in arena");
    let tree = (widget as &dyn ::std::any::Any)
        .downcast_ref::<Tree<ReorderModel>>()
        .expect("root widget is a Tree<ReorderModel>");
    let mut rows = Vec::new();
    tree.walk_visible(|_depth, id| rows.push(id));
    rows
}

const DROP_CURSOR: Point = Point::new(20.0, 30.0);

// ── Per-frame trace observation ───────────────────────────────────────

struct FrameObs {
    records: Vec<TraceRecord>,
    paragraphs: usize,
}

impl FrameObs {
    fn idle_skips(&self) -> usize {
        self.records
            .iter()
            .filter(|r| r.kind == TraceKind::Event && r.name == "paint::idle_skip")
            .count()
    }
    fn frame_completes(&self) -> usize {
        self.records
            .iter()
            .filter(|r| r.kind == TraceKind::Event && r.name == "frame::complete")
            .count()
    }
    fn tree_paint_spans(&self, tree: u64) -> usize {
        self.records
            .iter()
            .filter(|r| {
                r.kind == TraceKind::SpanEnter
                    && r.name == "widget::paint"
                    && r.fields
                        .iter()
                        .any(|(k, v)| k == "widget" && *v == OwnedFieldValue::U64(tree))
            })
            .count()
    }
}

fn observe_frame(runtime: &mut Runtime) -> FrameObs {
    let installed = TestSubscriber::install();
    let mut probe = PaintProbe::new();
    runtime.paint(&mut probe);
    let records = installed.subscriber().records();
    drop(installed);
    FrameObs {
        records,
        paragraphs: probe.paragraphs.get(),
    }
}

// SEAM-TEST-TAXONOMY: cell=D7×L7; kind=mechanism-witness;
// mechanism=production DragEvent::Drop reorder (the erased move_node
// closure registered by Widget::register_drop_targets) must mark the
// Tree paint-dirty so the post-drop frame carries non-empty damage and
// is NOT steady-idle-skipped — the reordered rows reach pixels on the
// very next frame, not on the next coincidental dirty event.
#[test]
#[allow(unsafe_code)]
fn tree_drop_reorder_frame_paints_and_is_not_idle_skipped() {
    on_main(|| {
        let _env_guard = ENV_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _restore = EnvRestoreGuard;
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) }; // DEFAULT env — opt-out engaged.

        let tree: Tree<ReorderModel> =
            Tree::new(ReorderModel::new(), openapp_widgets::TreeCell::display).reorderable();
        tree.expand(0);

        let window = WindowId::from_raw(std::num::NonZeroU64::new(0xF457012).unwrap());
        let mut runtime = Runtime::new(window);
        let (tree_id, _handle) = runtime.insert_dyn_scoped(Box::new(tree));
        runtime.set_root(tree_id);
        runtime.layout(Size {
            width: 200.0,
            height: 300.0,
        });
        let tree_raw = tree_id.raw().get();

        // ── Frame 1: fresh all-dirty tree → full paint, arms the
        //    fingerprint. ──
        let f1 = observe_frame(&mut runtime);
        assert!(
            f1.paragraphs >= 3,
            "[premise] frame 1 paints all three row labels — got {} paragraphs",
            f1.paragraphs
        );

        // ── Frame 2: steady idle → MUST skip (band-aid immunity: a fix
        //    that blanket-disables the skip for Tree windows, e.g.
        //    `wants_continuous_repaint = true` on Tree, turns THIS arm
        //    red — the surgical fix is dirty-marking the drop). ──
        SignalRuntime::flush();
        let f2 = observe_frame(&mut runtime);
        assert_eq!(
            f2.idle_skips(),
            1,
            "[premise] the pre-drop steady frame must idle-skip — Tree is a \
             reactive widget (expanded_ids/selected Signals; the model walk \
             happens only on damage frames), NOT an immediate-mode \
             continuous-repaint widget"
        );
        assert_eq!(
            visible_rows(&runtime, tree_id),
            vec![0, 1, 2],
            "[premise] pre-drop visible order is [Root, Child A, Child B]"
        );

        // ── The production drag-reorder drop (erased move_node closure
        //    registered via Widget::register_drop_targets). ──
        let source = runtime
            .root()
            .expect("the mounted root is the live drag source");
        assert!(
            runtime.dispatch_drag_event::<u32>(DragEvent::Start {
                source_id: source,
                payload: 2u32, // Child B
                cursor: DROP_CURSOR,
            }),
            "[premise] DragEvent::Start persists the typed payload"
        );
        assert!(
            runtime.dispatch_drag_event::<u32>(DragEvent::Drop {
                cursor: DROP_CURSOR,
            }),
            "[premise] DragEvent::Drop hit-tests to the Tree and fires the \
             registered move_node closure"
        );
        assert_eq!(
            visible_rows(&runtime, tree_id),
            vec![0, 2, 1],
            "[premise] move_node reordered the children the paint body walks"
        );

        // Production per-frame discipline: `Runtime::tick` flushes the
        // signal/pending-dirty queues BEFORE the paint pass (the drop
        // arm's PaintOnly pending entry is applied to the arena dirty
        // bits here). The direct-`paint()` harness mirrors that step
        // explicitly — same as the steady-frame witness does after its
        // signal writes.
        let _ = runtime.flush_signals();

        // ── Frame 3: THE WITNESS — the reorder frame must PAINT. ──
        let f3 = observe_frame(&mut runtime);
        assert_eq!(
            f3.idle_skips(),
            0,
            "the post-drop frame must NOT be steady-idle-skipped: the drop's \
             move_node changed the painted structure, so the drop arm must \
             mark the Tree paint-dirty (PaintOnly pending entry), giving the \
             frame non-empty damage. A skip here means the reordered rows \
             stay stale until the next coincidental dirty event."
        );
        assert_eq!(
            f3.frame_completes(),
            1,
            "the reorder frame is a genuinely PAINTED frame (frame::complete \
             emitted, §15.3 mutual exclusion painted side)"
        );
        assert_eq!(
            f3.tree_paint_spans(tree_raw),
            1,
            "the Tree must run paint() exactly once on the reorder frame"
        );
        assert!(
            f3.paragraphs >= 3,
            "the reorder frame re-paints the row labels (the walk renders the \
             NEW order) — got {} paragraphs",
            f3.paragraphs
        );

        // ── Frame 4: steady again → the skip re-arms (the fix marks
        //    dirty ONCE, not persistently). ──
        let f4 = observe_frame(&mut runtime);
        assert_eq!(
            f4.idle_skips(),
            1,
            "the steady frame after the reorder must idle-skip again — the \
             drop fix marks dirty once, not persistently"
        );
    });
}
