//! Signal-owned popup endings by id: buried close, within-parent cascade,
//! simultaneous close and Programmatic reason. All stack and signal
//! assertions drive the real mounted bindings.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Size, WidgetId};
use openapp_paint::{test_support::mock::MockPainter, Painter};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{PaintCtx, Popup, Renderable, Runtime, Widget};

// ─── main-thread worker (signals runtime is main-thread-pinned) ────────────

use openapp_test_worker::on_main;

fn fresh_runtime() -> Runtime {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(0xB1D_0000));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

// ─── inert leaves ───────────────────────────────────────────────────────────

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

const ROOT_SIZE: Size = Size {
    width: 200.0,
    height: 100.0,
};

struct PopupRoot {
    pending: Vec<openapp_widget::PopupWhen>,
    popup_children: crate::popup_children::PopupChildren,
}
impl Renderable for PopupRoot {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for PopupRoot {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        self.popup_children.children(out);
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        for host in self.pending.drain(..) {
            self.popup_children.add(arena, host);
        }
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.popup_children.forget(id);
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.popup_children.contribution()
    }
    fn structural_placement(
        &self,
        _: openapp_geo::LayoutDirection,
        _: &openapp_style::ComputedStyle,
        own: Size,
        _: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        self.popup_children.placement(own)
    }
}
fn mount_runtime(hosts: Vec<openapp_widget::PopupWhen>) -> Runtime {
    let mut runtime = fresh_runtime();
    let (root_id, _) = runtime.insert_dyn_scoped(Box::new(PopupRoot {
        pending: hosts,
        popup_children: Default::default(),
    }));
    runtime.set_root(root_id);
    frame(&mut runtime);
    runtime
}
fn frame(runtime: &mut Runtime) {
    let mut painter = MockPainter::new();
    runtime.tick(&[], ROOT_SIZE, &mut painter as &mut dyn Painter);
}
fn owner(open: Signal<bool>) -> openapp_widget::PopupWhen {
    openapp_widget::PopupWhen::from_popup(open, || Popup::new(EmptyLeaf))
}

// ───────────────────────────────────────────────────────────────────────────
// 1 — a flagged MID-STACK entry dismisses; the unflagged top survives.
// ───────────────────────────────────────────────────────────────────────────

#[test]
fn mid_stack_flagged_entry_dismisses_and_unflagged_top_survives() {
    on_main(|| {
        let open_a = Signal::<bool>::new(true);
        let open_b = Signal::<bool>::new(true);
        let mut runtime = mount_runtime(vec![owner(open_a.clone()), owner(open_b.clone())]);
        assert_eq!(runtime.popup_stack_depth(), 2, "two popups mounted");

        // Flag the BOTTOM (mid-stack relative to the reconcile's old
        // topmost-only view) closed; the top stays open.
        open_a.set(false);
        frame(&mut runtime);

        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "the flagged mid-stack entry is dismissed BY ID even though an \
             unflagged popup sits above it. AP#18: restore the topmost-only \
             `stack.last()` reconcile loop → the buried flagged entry \
             stalls (depth stays 2) → RED."
        );
        // The survivor is the UNFLAGGED top (its signal still reads true,
        // so a further frame must not touch it).
        frame(&mut runtime);
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "the unflagged survivor is untouched by subsequent frames"
        );
    });
}

// ───────────────────────────────────────────────────────────────────────────
// 2 — an on_dismiss cascade (dismissing A flags B) collapses in ONE tick.
// ───────────────────────────────────────────────────────────────────────────

#[test]
fn within_parent_guard_collapses_the_chain_in_one_tick() {
    on_main(|| {
        let open_parent = Signal::<bool>::new(true);
        let open_child = Signal::<bool>::new(true);

        let parent = owner(open_parent.clone());
        let child = owner(open_child.clone()).within(&parent);
        let mut runtime = mount_runtime(vec![parent, child]);
        assert_eq!(runtime.popup_stack_depth(), 2, "parent + child mounted");

        // Flag ONLY the parent; the child's guard reads `false` DURING the
        // reconcile sweep.
        open_parent.set(false);
        frame(&mut runtime);

        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "the reconcile dismisses every entry whose own flag OR any \
             `within` guard reads false, re-sweeping until quiescent: \
             the chain collapses in one frame. AP#18: drop the guard arm from \
             the reconcile filter → the child lingers (depth 1 here) → RED."
        );
        assert!(
            !open_child.peek(),
            "the child's own two-way flag is written false by the relay when the \
             guard dismisses it (the parent's flag stays the caller's)"
        );
    });
}

// ───────────────────────────────────────────────────────────────────────────
// 3 — pre-v0.2 contract preserved: all-flagged stack collapses together.
// ───────────────────────────────────────────────────────────────────────────

#[test]
fn all_flagged_stack_still_collapses_in_one_frame() {
    on_main(|| {
        let open_a = Signal::<bool>::new(true);
        let open_b = Signal::<bool>::new(true);
        let mut runtime = mount_runtime(vec![owner(open_a.clone()), owner(open_b.clone())]);

        // Both flagged in the same frame — the original p63 contract
        // ("a stack of self-managed popups all closed in one frame
        // collapse together") must hold under the by-id sweep.
        open_a.set(false);
        open_b.set(false);
        frame(&mut runtime);

        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "an all-flagged stack collapses together in one frame \
             (pre-v0.2 p63 contract preserved by the by-id sweep)"
        );
    });
}

// ───────────────────────────────────────────────────────────────────────────
// 4 — on_dismiss REASON for the reconcile path stays Programmatic.
// ───────────────────────────────────────────────────────────────────────────

#[test]
fn by_id_reconcile_reports_programmatic_dismiss_reason() {
    on_main(|| {
        let open_a = Signal::<bool>::new(true);
        let open_top = Signal::<bool>::new(true);
        let reason_seen: Rc<Cell<Option<&'static str>>> = Rc::new(Cell::new(None));
        let seen = Rc::clone(&reason_seen);

        let flagged = openapp_widget::PopupWhen::from_popup(open_a.clone(), move || {
            let popup = Popup::new(EmptyLeaf);
            let seen = seen.clone();
            popup
                .dismissed()
                .listen(move |reason| seen.set(Some(reason.as_str())));
            popup
        });
        let mut runtime = mount_runtime(vec![flagged, owner(open_top)]);

        open_a.set(false);
        frame(&mut runtime);

        // W4: `dismissed()` is an Event — delivered at the flush, not inside the dismissal.
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            reason_seen.get(),
            Some("programmatic"),
            "the by-id reconcile dismisses with PopupDismissReason::\
             Programmatic — same reason the pre-v0.2 topmost funnel \
             reported (no reason drift for on_dismiss consumers)"
        );
        assert_eq!(runtime.popup_stack_depth(), 1, "unflagged top survives");
    });
}
