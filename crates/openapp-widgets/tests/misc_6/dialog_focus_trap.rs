//! PLAN §8.4 #18 — `ModalDialog` focus-traps Tab cycling.
//!
//! Per `docs/build/phase3/p3-12-dialog-formdialog-family.md` §"Test #18".
//!
//! Setup: 2 focusable background widgets + a `ModalDialog` containing
//! 3 focusable dialog widgets. After mount, Tab cycles ONLY within
//! the dialog's 3 widgets — never leaks to the background widgets.
//!
//! **Mutation target.** Revert the scope-stack filter in
//! `FocusManager::rebuild_tab_ring` (the `traversal_root =
//! self.top_scope_root().unwrap_or(root)` line — flip to always use
//! `root`); this test MUST fail because the rebuilt ring would
//! include both background widgets and Tab would advance past
//! `DialogButton3` to `BackgroundButton1`.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{
    EventCtx, EventResult, PaintCtx, Renderable, Runtime, UiEvent, Widget, WidgetArena,
};
use openapp_widgets::{modal_dialog, ModalDialog};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────

use openapp_widgets_testkit::on_main;

// ─── Minimal focusable widget ──────────────────────────────────────────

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

// Insert a leaf into the arena and return its id.
fn insert_leaf(arena: &mut WidgetArena) -> WidgetId {
    let (id, _) = arena.insert_dyn(Box::new(FocusableLeaf) as Box<dyn Widget>);
    id
}

// ─── Test #18 — focus-trap Tab cycling ─────────────────────────────────

#[test]
fn seam_modal_dialog_focus_traps_tab_cycling_three_elements() {
    on_main(|| {
        let mut runtime = fresh_runtime();

        // Step 1 — allocate the visibility signal inside the runtime
        // scope (so it binds to this runtime's SignalScope).
        let visible = runtime.scope_run(|| Signal::<bool>::new(true));

        // Step 2 — insert widget leaves directly into the arena.
        // Layout: window root has [bg1, bg2, modal_root] where
        // modal_root is the focus-scope anchor whose subtree is
        // [db1, db2, db3].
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

        // Step 3 — build the modal widget (its inner content is just
        // a placeholder; the focus-scope anchor is `modal_root_id`).
        let modal: ModalDialog = runtime.scope_run(|| modal_dialog(visible, FocusableLeaf));

        // ─── Pre-mount: full window tab ring, bg widget focused ──────
        runtime.rebuild_focus_tab_ring_for_test_support();

        // Initial focus: bg1 (first focusable widget). focus_next
        // from None grabs the head of the ring.
        runtime.focus_mut().focus_next();
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(bg1_id),
            "pre-mount: focus_next from empty must land on the first focusable widget (bg1)"
        );

        // ─── Mount: push focus scope + dialog stack entry ────────────
        modal.__p3_12_mount(&mut runtime, modal_root_id);

        // Rebuild the tab ring — must now filter to the modal subtree.
        runtime.rebuild_focus_tab_ring_for_test_support();

        // Sub-assertion 1: the rebuild filtered out bg1 (which was
        // focused), so the focus auto-cleared (FocusLost queued).
        // focus_next now lands on db1 (first focusable in the
        // scope-filtered ring).
        runtime.focus_mut().focus_next();
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(db1_id),
            "post-mount: focus_next must land on the FIRST dialog widget (db1), not a bg widget"
        );

        // Tab #1 advances to db2.
        runtime.focus_mut().focus_next();
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(db2_id),
            "Tab #1: focus must advance to db2"
        );

        // Tab #2 advances to db3.
        runtime.focus_mut().focus_next();
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(db3_id),
            "Tab #2: focus must advance to db3"
        );

        // Tab #3 cycles back to db1 (NOT bg widgets).
        runtime.focus_mut().focus_next();
        let f3 = runtime.focus().focused().map(|h| h.id());
        assert_eq!(
            f3,
            Some(db1_id),
            "Tab #3: focus must cycle to db1 — NOT a background widget (focus-trap leak)"
        );
        assert_ne!(
            f3,
            Some(bg1_id),
            "Tab #3: focus-trap leak — focus reached bg1"
        );
        assert_ne!(
            f3,
            Some(bg2_id),
            "Tab #3: focus-trap leak — focus reached bg2"
        );

        // Tab #4 advances to db2.
        runtime.focus_mut().focus_next();
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(db2_id),
            "Tab #4: focus must advance to db2"
        );

        // Tab #5 advances to db3.
        runtime.focus_mut().focus_next();
        let f5 = runtime.focus().focused().map(|h| h.id());
        assert_eq!(
            f5,
            Some(db3_id),
            "Tab #5: focus must advance to db3 (not a bg widget)"
        );
        assert_ne!(f5, Some(bg1_id), "Tab #5: focus-trap leak — bg1");
        assert_ne!(f5, Some(bg2_id), "Tab #5: focus-trap leak — bg2");

        // Verify the scope stack has exactly 1 entry during the trap.
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            1,
            "during trap: scope stack must have depth 1"
        );

        // ─── Unmount: scope pops, full ring rebuilds ──────────────────
        modal.__p3_12_unmount(&mut runtime);
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            0,
            "post-unmount: scope stack must be empty"
        );

        // Post-unmount: rebuild ring; bg widgets are tab-reachable
        // again.
        runtime.rebuild_focus_tab_ring_for_test_support();
        // Force focus to bg1 to confirm the ring is no longer
        // scope-constrained.
        runtime
            .focus_mut()
            .focus(openapp_widget::WidgetHandle::<dyn Widget>::from_id(bg1_id));
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(bg1_id),
            "post-unmount: bg1 is reachable as a focus target (scope filter released)"
        );
    });
}
