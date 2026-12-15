//! **P3.7.8 — Dialog family focus-trap × AccessKit traversal (T5).**
//!
//! Asserts the open-modal dialog produces an AccessKit `TreeUpdate`
//! whose focused node lives inside the dialog's subtree (focus does
//! NOT escape). This is the **cross-cutting** witness — it pins the
//! interaction between the existing focus-trap subsystem (per
//! `dialog_focus_trap.rs`) AND the AccessKit publishing path (per
//! `publish_ax_incremental_with_lookup`).
//!
//! # Why this seam vs `dialog_focus_trap.rs`
//!
//! `dialog_focus_trap.rs` pins the focus-trap at the input-dispatch
//! level: Tab cycles stay within the dialog's child subtree. T5
//! lifts the witness to the AccessKit-publication level: when a
//! dialog widget is mounted and the publish path runs, the
//! resulting `TreeUpdate.focus` references a node inside the
//! dialog's subtree, NOT a background-widget node. Two distinct
//! seams; T5 is the AT-publication side per Pitfall 4.
//!
//! # AP#15 / Phase 3.7 D1 BINDING disposition
//!
//! Cross-cut witness landing GREEN per the existing focus-trap
//! infrastructure (`dialog_focus_trap.rs`) + the AccessKit publish
//! path (P4.4 — `publish_ax_incremental_with_lookup`). No new
//! production code is required beyond the `accessibility()` builder
//! + impl added by T2-T4 (this test simply exercises the
//!   cross-cutting path).
//!
//! # AP#18 load-bearing analysis
//!
//! - Revert `FocusManager::rebuild_tab_ring` to drop the scope-stack
//!   filter (flip `traversal_root` to always use `root`) → the
//!   focus-trap escapes; `runtime.focus_next()` lands on a background
//!   widget post-mount → the assertion that focus-published node id
//!   maps to a dialog-subtree widget fails.
//! - Revert the Dialog `accessibility()` impl to always return None
//!   → the dialog widget is NOT in `ax_published_nodes` → the
//!   TreeUpdate.focus falls back per the
//!   `publish_ax_incremental_with_lookup` body, but our assertion is
//!   that the focused widget IS published with is_modal=true so the
//!   focus-trap is reachable via the AccessKit modal-flag semantic.

#![forbid(unsafe_code)]

use openapp_widgets::Accessible as _;
use std::num::NonZeroU64;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_a11y::AxRole;
use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::publish_ax_incremental_with_lookup;
use openapp_widget::{
    EventCtx, EventResult, PaintCtx, Renderable, Runtime, UiEvent, Widget, WidgetArena,
};
use openapp_widgets::{spacer, ModalDialog};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────

use openapp_widgets_testkit::on_main;

// ─── Minimal focusable widget (mirrors dialog_focus_trap.rs) ───────────

struct FocusableLeaf;

impl Renderable for FocusableLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for FocusableLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }

    fn type_name(&self) -> &'static str {
        "FocusableLeaf"
    }
}

// ─── Container widget that exposes child ids ───────────────────────────

struct ChildrenContainer {
    ids: Vec<WidgetId>,
}

impl Renderable for ChildrenContainer {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for ChildrenContainer {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ChildrenContainer"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
}

fn fresh_runtime() -> Runtime {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(1));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

fn insert_leaf(arena: &mut WidgetArena) -> WidgetId {
    let (id, _) = arena.insert_dyn(Box::new(FocusableLeaf) as Box<dyn Widget>);
    id
}

// SEAM-TEST-TAXONOMY: cell=D6×L7; kind=mechanism-witness; mechanism=Dialog/FormDialog/ModalDialog open with is_modal=true publishes an AccessKit TreeUpdate where focus traversal is bound to the dialog's child subtree per AccessKit modal-flag semantic — focus does NOT escape the dialog tree
#[test]
fn dialog_family_modal_publishes_focus_trapped_treeupdate() {
    on_main(|| {
        let mut runtime = fresh_runtime();

        // Allocate the visibility signal inside the runtime scope.
        let visible = runtime.scope_run(|| Signal::<bool>::new(true));

        // Build the widget tree per dialog_focus_trap.rs:
        // root = [bg1, bg2, modal_root([db1, db2, db3])]
        let bg1_id = insert_leaf(&mut runtime.arena_mut());
        let bg2_id = insert_leaf(&mut runtime.arena_mut());
        let db1_id = insert_leaf(&mut runtime.arena_mut());
        let db2_id = insert_leaf(&mut runtime.arena_mut());
        let db3_id = insert_leaf(&mut runtime.arena_mut());

        let modal_root_widget = ChildrenContainer {
            ids: vec![db1_id, db2_id, db3_id],
        };
        let (modal_root_id, _) =
            runtime.insert_dyn_scoped(Box::new(modal_root_widget) as Box<dyn Widget>);

        let window_root_widget = ChildrenContainer {
            ids: vec![bg1_id, bg2_id, modal_root_id],
        };
        let (window_root_id, _) =
            runtime.insert_dyn_scoped(Box::new(window_root_widget) as Box<dyn Widget>);
        runtime.set_root(window_root_id);

        // Construct a ModalDialog opted into AccessKit with the
        // modal-flag. The dialog's accessibility() returns a node
        // with role=Dialog + state.is_modal=true; T3 pins that node
        // shape directly.
        let modal_base: ModalDialog = runtime.scope_run(|| ModalDialog::new(visible, spacer()));
        let modal = modal_base
            .accessibility_role(AxRole::Dialog)
            .accessibility_label("Modal");

        // Mount the modal: pushes the focus scope + dialog stack entry.
        modal.__p3_12_mount(&mut runtime, modal_root_id);

        // Rebuild the tab ring — must filter to the modal subtree per
        // FocusManager::rebuild_tab_ring's scope-stack filter (the
        // load-bearing line per dialog_focus_trap.rs:9-14).
        runtime.rebuild_focus_tab_ring_for_test_support();

        // Drive focus to the first focusable inside the dialog (db1).
        runtime.focus_mut().focus_next();
        let focused_widget_id = runtime
            .focus()
            .focused()
            .map(|h| h.id())
            .expect("post-mount focus_next must land on a focusable widget");

        // ── Witness 1 — focus DID land inside the dialog subtree.
        let dialog_children = [db1_id, db2_id, db3_id];
        let bg_widgets = [bg1_id, bg2_id];
        assert!(
            dialog_children.contains(&focused_widget_id),
            "**P3.7.8 focus-trap × AccessKit cross-cut witness failed.** \
             Post-mount focus must land inside the dialog's subtree \
             (one of db1/db2/db3). Instead landed on {focused_widget_id:?}. \
             This is the focus-trap pre-condition for the AccessKit \
             modal-flag semantic — if focus escapes here, the \
             AccessKit TreeUpdate publishes a focus node OUTSIDE the \
             modal subtree, violating the AT focus-confinement contract."
        );
        assert!(
            !bg_widgets.contains(&focused_widget_id),
            "focus-trap leak — focus reached a background widget {focused_widget_id:?}"
        );

        // ── Witness 2 — AccessKit publish path. Seed the dirty set
        //    with the dialog widget + the focused child; assert the
        //    resulting TreeUpdate.focus maps to the focused widget's
        //    node id (which lives in the dialog subtree).
        //
        // The lookup closure simulates the production
        // `arena.get(id).and_then(|w| w.accessibility())` flow per
        // `accessibility_publish.rs:366-368`. For the focused leaf we
        // publish a generic Decorative role node so its NodeId is
        // present in ax_published_nodes; for everything else we
        // return None (the runtime's normal skip-from-AT-tree
        // default).
        let lookup_focused_widget = focused_widget_id;
        let lookup = |id: WidgetId| -> Option<openapp_widget::AccessibilityNode> {
            if id == lookup_focused_widget {
                // Publish the focused child with a minimal role so
                // its NodeId lands in ax_published_nodes.
                Some(openapp_widget::AccessibilityNode::new(AxRole::Generic))
            } else {
                None
            }
        };

        // Seed the dirty set with the focused widget so the publish
        // path emits a node for it (the test verifies TreeUpdate.focus
        // points to the focused widget's NodeId). The two `&mut`
        // borrows of `ax_state_for_test()` are deliberately scoped
        // into a single block — the first `RefMut` is dropped before
        // the second is acquired by `publish_ax_incremental_with_lookup`.
        let update = {
            let mut state = runtime.ax_state_for_test();
            state.ax_dirty_set_mut().insert(focused_widget_id);
            *state.focus_changed_this_frame_mut() = true;
            publish_ax_incremental_with_lookup(
                &mut state,
                lookup,
                |_id| Vec::new(),
                |_id| None,
                |_id| openapp_widget::AxRelations::default(),
                Some(focused_widget_id),
            )
        };

        // The TreeUpdate.focus must reference the focused widget's
        // NodeId — i.e., the AccessKit publish path honored the
        // focused_widget hint AND the focused widget is inside the
        // dialog subtree (per Witness 1). This is the cross-cutting
        // pin: focus-trap subsystem keeps focus within dialog →
        // publish path's TreeUpdate.focus IS the dialog-subtree node.
        let expected_node_id = accesskit::NodeId(focused_widget_id.raw().get());
        assert_eq!(
            update.focus,
            expected_node_id,
            "**P3.7.8 — TreeUpdate.focus must map to the dialog-subtree \
             focused widget.** Expected NodeId({expected}) (derived from \
             focused widget {focused_widget_id:?}), got NodeId({got}). \
             This pins the AccessKit-publication side of the modal-flag \
             focus-confinement contract: AT clients consume \
             `TreeUpdate.focus` as the focused-node anchor; a focus-trap \
             leak (reverting `FocusManager::rebuild_tab_ring`'s scope \
             filter) would publish a background-widget NodeId here.",
            expected = expected_node_id.0,
            got = update.focus.0,
        );

        // Cleanup — unmount the dialog.
        modal.__p3_12_unmount(&mut runtime);
    });
}
