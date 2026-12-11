//! hunt712 C3 — **incremental AX tree desync through TRANSPARENT wrappers**:
//! ghost child on remove, orphan node on insert.
//!
//! # Background (the float-through model)
//!
//! `publish_ax` floats publishing LEAVES up through transparent (non-
//! publishing) wrapper widgets: `children_of` (runtime.rs FLOAT-THROUGH
//! walker) expands a transparent child in place into its publishing
//! descendants, and `publish_ax_incremental_with_lookup` stamps
//! `ax_parent_of[leaf] = publishing-ancestor-P` for every floated leaf it
//! pushes. accesskit 0.24 signals child REMOVAL only by the parent
//! re-publishing its children list, and `publish_ax_incremental` walks ONLY
//! `ax_dirty_set`.
//!
//! # The two symmetric defects (pre-fix HEAD)
//!
//! (a) REMOVE GHOST — `Runtime::remove_widget_now` reads
//!     `surviving_ax_parent = ax_parent_of.get(&removed_root)`. When the
//!     removed root is a TRANSPARENT wrapper it has NO `ax_parent_of` entry
//!     (only publishing leaves are stamped) → `None`. The teardown loop
//!     strips each descendant LEAF's `ax_parent_of` entry and pushes its
//!     NodeId into `ax_dropped_this_frame`, but the leaves' stamped parent P
//!     (OUTSIDE the removal set) is never inserted into `ax_dirty_set` — P
//!     keeps listing the freed leaf's NodeId forever: a VoiceOver GHOST.
//!
//! (b) INSERT ORPHAN — nothing on the dynamic-insert path
//!     (`dispatch_rebuild` → `Dynamic`/`ForEach::rebuild` → `insert_dyn`)
//!     inserts EITHER the newly built publishing leaves OR their floated
//!     publishing ancestor P into `ax_dirty_set` (the reactive bodies end
//!     with a bare `mark_layout`, and `ancestor_walk_for_layout` marks
//!     layout only). An already-active AT client therefore never receives
//!     the new leaf's node NOR a refreshed P children list — the leaf is
//!     invisible until some unrelated dirtying, and any later solo emission
//!     of the leaf (e.g. focus) is an ORPHAN (the
//!     `accesskit_consumer` "node not root or child of another node"
//!     hazard class).
//!
//! # What this file pins (Style-A RED witnesses — assert CORRECT behavior)
//!
//! * `remove_transparent_wrapper_row_republishes_surviving_ancestor` — bare
//!   `Runtime`, canonical `remove_widget` + frame-N+1 drain: removing a
//!   transparent wrapper row must dirty the SURVIVING stamped parent P so
//!   the next incremental publish re-emits P WITHOUT the dead leaf (and
//!   still WITH the sibling row's surviving leaf).
//! * `reactive_insert_links_new_leaf_under_published_ancestor` — real
//!   `WidgetApp` + `HeadlessHarness` + recording AX adapter, `for_each` row
//!   pushed after mount: the post-insert incremental updates must emit the
//!   NEW leaf's node AND re-emit P with the new leaf's NodeId in its
//!   children.
//! * `reactive_remove_row_drops_leaf_from_published_ancestor` — same
//!   harness, `for_each` row removed after mount: the post-removal
//!   incremental updates must re-emit P without the dead leaf.
//!
//! # Non-vacuity (the float premise itself)
//!
//! Every arm FIRST proves the leaves genuinely FLOAT: P's published
//! children are the LEAF NodeIds, and the transparent wrapper ids are
//! absent. Without that, a "fix" that stops floating leaves entirely would
//! trivially green the ghost/orphan clauses.
//!
//! DO NOT delete / `#[ignore]` / weaken / invert.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Arc;

use openapp_a11y::AxRole;
use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::adapter_handle::{AdapterBackend, AdapterHandle};
use openapp_widget::register_action_handler;
use openapp_widget::{
    for_each, AccessibilityNode, PaintCtx, Renderable, Runtime, Widget, WidgetApp,
};
use openapp_widgets::{container, group_box, text, Container};

// ── Singleton main-thread worker (SignalRuntime is thread-affine). ──────────

use openapp_widgets_testkit::on_main;

// ── Bare-Runtime fixtures (arm a) ────────────────────────────────────────────

/// A publishing container P. Its `children()` reads a live shared cell
/// (mirrors a real dynamic container whose re-render drops a row).
struct PublishingGroup {
    children: Rc<RefCell<Vec<WidgetId>>>,
}

impl Renderable for PublishingGroup {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for PublishingGroup {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "PublishingGroup"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.children.borrow().iter().copied());
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(AccessibilityNode::new(AxRole::Generic).with_name(Some("row group".to_string())))
    }
}

/// A TRANSPARENT row wrapper — `accessibility() == None`, so it is NOT a
/// node in the AX tree; its publishing leaf floats up to P.
struct TransparentWrapper {
    children: Vec<WidgetId>,
}

impl Renderable for TransparentWrapper {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for TransparentWrapper {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "TransparentWrapper"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.children.iter().copied());
    }
    // accessibility(): default None — transparent by construction.
}

/// A publishing leaf (the row's button).
struct PublishingButton {
    label: &'static str,
}

impl Renderable for PublishingButton {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for PublishingButton {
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

    fn type_name(&self) -> &'static str {
        "PublishingButton"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(AccessibilityNode::new(AxRole::Button).with_name(Some(self.label.to_string())))
    }
}

/// ARM (a) — removing a TRANSPARENT wrapper row must re-publish the
/// surviving stamped ancestor P (with the dead leaf gone AND the sibling
/// row's leaf intact).
#[test]
fn remove_transparent_wrapper_row_republishes_surviving_ancestor() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));

            // Tree: P → [W1 → C1, W2 → C2]; W1/W2 transparent, C1/C2 publish.
            let (c1, _h1) = rt
                .arena_mut()
                .insert(Box::new(PublishingButton { label: "row-1" }));
            let (c2, _h2) = rt
                .arena_mut()
                .insert(Box::new(PublishingButton { label: "row-2" }));
            let (w1, _hw1) = rt
                .arena_mut()
                .insert(Box::new(TransparentWrapper { children: vec![c1] }));
            let (w2, _hw2) = rt
                .arena_mut()
                .insert(Box::new(TransparentWrapper { children: vec![c2] }));
            let parent_children: Rc<RefCell<Vec<WidgetId>>> = Rc::new(RefCell::new(vec![w1, w2]));
            let (parent_id, _hp) = rt.arena_mut().insert(Box::new(PublishingGroup {
                children: Rc::clone(&parent_children),
            }));
            rt.set_root(parent_id);

            let parent_nid = accesskit::NodeId(parent_id.raw().get());
            let c1_nid = accesskit::NodeId(c1.raw().get());
            let c2_nid = accesskit::NodeId(c2.raw().get());
            let w1_nid = accesskit::NodeId(w1.raw().get());
            let w2_nid = accesskit::NodeId(w2.raw().get());

            // ── Frame 1: publish P + the leaves (production first reaches
            //    this via mount/activation dirtying; the wrappers are NOT
            //    seeded — they are not nodes). ──
            rt.layout(Size {
                width: 200.0,
                height: 200.0,
            });
            {
                let mut st = rt.ax_state_for_test();
                st.ax_dirty_set_mut().insert(parent_id);
                st.ax_dirty_set_mut().insert(c1);
                st.ax_dirty_set_mut().insert(c2);
            }
            let first = rt.publish_ax().into_accesskit();

            // NON-VACUITY (float premise): P's published children are the
            // LEAF NodeIds floated THROUGH the wrappers — not the wrappers.
            let first_parent = first
                .nodes
                .iter()
                .find(|(nid, _)| *nid == parent_nid)
                .map(|(_, node)| node)
                .expect("precondition: first publish must emit P");
            assert!(
                first_parent.children().contains(&c1_nid)
                    && first_parent.children().contains(&c2_nid),
                "precondition (float): P must list BOTH floated leaves \
                 {c1_nid:?}+{c2_nid:?}; got {:?}",
                first_parent.children()
            );
            assert!(
                !first_parent.children().contains(&w1_nid)
                    && !first_parent.children().contains(&w2_nid),
                "precondition (float): the transparent wrappers must NOT appear \
                 in P's children; got {:?}",
                first_parent.children()
            );

            // ── Row drop: the re-render loses W1, then the canonical
            //    deferred removal of the WRAPPER root (the exact
            //    `ForEach`-row teardown shape: reactive bodies call
            //    `remove_widget(row_root)` where row_root is the transparent
            //    wrapper). ──
            parent_children.borrow_mut().retain(|id| *id != w1);
            rt.remove_widget(w1);
            rt.drain_drop_queue_for_test_support();
            assert!(
                rt.arena_mut().get(c1).is_none(),
                "sanity: the wrapped leaf C1 must be torn down with its row"
            );

            // ── Post-removal publish: NOTHING seeded — P can only re-appear
            //    if the PRODUCTION removal path dirtied it. ──
            let second = rt.publish_ax().into_accesskit();
            let second_parent = second
                .nodes
                .iter()
                .find(|(nid, _)| *nid == parent_nid)
                .map(|(_, node)| node)
                .expect(
                    "hunt712 C3(a) REMOVE GHOST: removing a TRANSPARENT wrapper row must \
                     re-publish the surviving stamped ancestor P so the AX tree drops the \
                     floated dead leaf — but remove_widget_now only reads \
                     ax_parent_of[removed_root], which is None for a transparent wrapper \
                     (only LEAVES are stamped), so P is never dirtied and keeps listing \
                     the freed leaf's NodeId: a VoiceOver ghost.",
                );
            assert!(
                !second_parent.children().contains(&c1_nid),
                "hunt712 C3(a): the re-published P must NOT list the dead floated leaf \
                 {c1_nid:?}; got {:?}",
                second_parent.children()
            );
            assert!(
                second_parent.children().contains(&c2_nid),
                "hunt712 C3(a) edge: the SIBLING row's surviving leaf {c2_nid:?} must \
                 still be listed under the re-published P; got {:?}",
                second_parent.children()
            );
        });
    });
}

// ── Harness fixtures (arms b + reactive-removal edge) ───────────────────────

/// Records every TreeUpdate the runtime forwards through the per-window
/// adapter — the exact channel an already-ACTIVE AT client consumes.
struct RecordingBackend {
    updates: Rc<RefCell<Vec<accesskit::TreeUpdate>>>,
}

impl openapp_widget::AdapterBackendSeal for RecordingBackend {}
impl AdapterBackend for RecordingBackend {
    fn update_if_active(&self, update: openapp_widget::AxTreeUpdate) {
        let update = update.into_accesskit();
        self.updates.borrow_mut().push(update);
    }
}

fn install_recording_adapter(
    harness: &mut HeadlessHarness<WidgetApp>,
) -> Rc<RefCell<Vec<accesskit::TreeUpdate>>> {
    let updates: Rc<RefCell<Vec<accesskit::TreeUpdate>>> = Rc::new(RefCell::new(Vec::new()));
    let backend = Box::new(RecordingBackend {
        updates: Rc::clone(&updates),
    });
    let router = Arc::new(register_action_handler(|_req| {}));
    harness
        .app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime registered by WidgetApp::new")
        .set_adapter_handle(AdapterHandle::new(backend, router));
    updates
}

fn find_all(harness: &HeadlessHarness<WidgetApp>, name: &str) -> Vec<WidgetId> {
    let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let root_id = rt.root().expect("root mounted");
    let mut out = Vec::new();
    {
        out.extend((rt).find(openapp_platform::query::Query::type_name(name).in_subtree(root_id)));
    };
    out
}

/// The mounted `for_each` fixture: a publishing GroupBox P wrapping a
/// `for_each` whose rows are TRANSPARENT `Container` wrappers around
/// publishing `Text` leaves. Returns (harness, updates, keys).
#[allow(clippy::type_complexity)]
fn mount_group_of_rows(
    initial_keys: Vec<usize>,
) -> (
    HeadlessHarness<WidgetApp>,
    Rc<RefCell<Vec<accesskit::TreeUpdate>>>,
    Signal<Vec<usize>>,
) {
    let keys = Signal::new(initial_keys);
    let keys_for_items = keys.clone();
    let body = move || {
        WidgetApp::root(group_box("rows").body(for_each(
            move || keys_for_items.get(),
            |k: &usize| *k,
            |k: &usize| -> Container { container().body(text(format!("row-{k}"))) },
        )))
    };
    let app = WidgetApp::new_once(body);
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    let updates = install_recording_adapter(&mut harness);
    {
        let __w606_frame_count: u64 = 2;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    (harness, updates, keys)
}

/// Non-vacuity for the harness arms: prove (via the side-effect-free
/// full-tree read) that P's AX children are the floated Text leaf NodeIds,
/// NOT the transparent Container wrappers.
fn assert_leaves_float(harness: &HeadlessHarness<WidgetApp>, p_id: WidgetId) {
    let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let full = rt.publish_full_ax_tree().into_accesskit();
    let p_nid = accesskit::NodeId(p_id.raw().get());
    let p_node = full
        .nodes
        .iter()
        .find(|(nid, _)| *nid == p_nid)
        .map(|(_, node)| node)
        .expect("precondition: full tree must contain the GroupBox P");
    let texts = find_all(harness, "Text");
    let containers = find_all(harness, "Container");
    for t in &texts {
        let t_nid = accesskit::NodeId(t.raw().get());
        assert!(
            p_node.children().contains(&t_nid),
            "precondition (float): Text leaf {t_nid:?} must float up into P's \
             children; got {:?}",
            p_node.children()
        );
    }
    for c in &containers {
        let c_nid = accesskit::NodeId(c.raw().get());
        assert!(
            !p_node.children().contains(&c_nid),
            "precondition (float): transparent Container wrapper {c_nid:?} must \
             NOT appear in P's children; got {:?}",
            p_node.children()
        );
    }
}

/// ARM (b) — a `for_each` row inserted AFTER mount must reach an
/// already-active AT client through the INCREMENTAL channel: the new leaf's
/// node emitted AND P re-emitted listing it.
#[test]
fn reactive_insert_links_new_leaf_under_published_ancestor() {
    on_main(|| {
        let (mut harness, updates, keys) = mount_group_of_rows(vec![0usize, 1usize]);

        let p_id = *find_all(&harness, "GroupBox")
            .first()
            .expect("GroupBox mounted");
        let p_nid = accesskit::NodeId(p_id.raw().get());
        let texts_before = find_all(&harness, "Text");
        assert_eq!(texts_before.len(), 2, "two rows ⇒ two Text leaves at mount");
        assert_leaves_float(&harness, p_id);

        // Baseline: only updates AFTER this index are the insert's deltas.
        let baseline = updates.borrow().len();

        // Push a 3rd row through the real reactive path.
        {
            let mut v = keys.get();
            v.push(2usize);
            keys.set(v);
        }
        {
            let __w606_frame_count: u64 = 5;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // The freshly minted Text leaf.
        let texts_after = find_all(&harness, "Text");
        assert_eq!(texts_after.len(), 3, "3 rows ⇒ 3 Text leaves after insert");
        let new_leaf = *texts_after
            .iter()
            .find(|id| !texts_before.contains(id))
            .expect("the inserted row mints a NEW Text id");
        let new_leaf_nid = accesskit::NodeId(new_leaf.raw().get());

        let post = updates.borrow();
        let post = &post[baseline..];

        // (b1) the new leaf's own node must be emitted incrementally.
        let leaf_emitted = post
            .iter()
            .any(|u| u.nodes.iter().any(|(nid, _)| *nid == new_leaf_nid));
        assert!(
            leaf_emitted,
            "hunt712 C3(b) INSERT ORPHAN: the leaf {new_leaf_nid:?} minted by the \
             for_each insert was NEVER emitted through the incremental adapter \
             channel — nothing on the dynamic-insert path inserts the new \
             publishing widgets into ax_dirty_set, so an already-active AT client \
             never sees the new row."
        );

        // (b2) P must be re-emitted WITH the new leaf linked in its children
        //     (the only thing that makes the new node reachable — an emitted
        //     but never-linked node is the accesskit_consumer orphan hazard).
        let p_links_new_leaf = post.iter().any(|u| {
            u.nodes
                .iter()
                .any(|(nid, node)| *nid == p_nid && node.children().contains(&new_leaf_nid))
        });
        assert!(
            p_links_new_leaf,
            "hunt712 C3(b) INSERT ORPHAN: after the row insert, the publishing \
             ancestor P ({p_nid:?}) must be re-emitted with the new floated leaf \
             {new_leaf_nid:?} in its children — but the insert path never dirties \
             P, so the new node is never linked under any parent (orphan)."
        );

        // (b3) float preserved on the re-emitted P: no transparent Container
        //     wrapper NodeId may appear in its children.
        let containers = find_all(&harness, "Container");
        let wrapper_linked = post.iter().any(|u| {
            u.nodes.iter().any(|(nid, node)| {
                *nid == p_nid
                    && containers
                        .iter()
                        .any(|c| node.children().contains(&accesskit::NodeId(c.raw().get())))
            })
        });
        assert!(
            !wrapper_linked,
            "hunt712 C3(b) non-vacuity: the re-emitted P must keep floating leaves \
             THROUGH the transparent wrappers (no Container NodeId in P.children)"
        );
    });
}

/// Reactive-removal edge — dropping a `for_each` row AFTER mount must
/// re-emit P without the dead leaf on the incremental channel (the
/// end-to-end reactive shape of arm (a)).
#[test]
fn reactive_remove_row_drops_leaf_from_published_ancestor() {
    on_main(|| {
        let (mut harness, updates, keys) = mount_group_of_rows(vec![0usize, 1usize]);

        let p_id = *find_all(&harness, "GroupBox")
            .first()
            .expect("GroupBox mounted");
        let p_nid = accesskit::NodeId(p_id.raw().get());
        let texts_before = find_all(&harness, "Text");
        assert_eq!(texts_before.len(), 2, "two rows ⇒ two Text leaves at mount");
        assert_leaves_float(&harness, p_id);

        let baseline = updates.borrow().len();

        // Drop row key=1 through the real reactive path.
        keys.set(vec![0usize]);
        {
            let __w606_frame_count: u64 = 5;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let texts_after = find_all(&harness, "Text");
        assert_eq!(texts_after.len(), 1, "1 row ⇒ 1 Text leaf after removal");
        let survivor = texts_after[0];
        let survivor_nid = accesskit::NodeId(survivor.raw().get());
        let dead = *texts_before
            .iter()
            .find(|id| **id != survivor)
            .expect("one leaf was removed");
        let dead_nid = accesskit::NodeId(dead.raw().get());

        let post = updates.borrow();
        let post = &post[baseline..];

        // P must be re-emitted with the dead leaf ABSENT and the survivor
        // PRESENT (accesskit 0.24's only removal signal).
        let p_republished_clean = post.iter().any(|u| {
            u.nodes.iter().any(|(nid, node)| {
                *nid == p_nid
                    && !node.children().contains(&dead_nid)
                    && node.children().contains(&survivor_nid)
            })
        });
        assert!(
            p_republished_clean,
            "hunt712 C3(a) reactive edge: after the for_each row-drop, the \
             publishing ancestor P ({p_nid:?}) must be re-emitted on the \
             incremental channel WITHOUT the dead floated leaf {dead_nid:?} and \
             WITH the surviving leaf {survivor_nid:?} — but the removal of a \
             TRANSPARENT wrapper row never dirties P, so the dead leaf ghosts in \
             the AT client's tree."
        );
    });
}
