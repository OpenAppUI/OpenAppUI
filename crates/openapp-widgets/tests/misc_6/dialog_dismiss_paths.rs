//! PLAN §8.4 #19 — `ModalDialog` dismiss paths (Esc, outside-click,
//! action button).
//!
//! Per `docs/build/phase3/p3-12-dialog-formdialog-family.md` §"Test #19".
//!
//! Three sub-cases — one per dismiss path. Each sub-case mounts a
//! fresh modal, drives the dismiss path, and asserts:
//!   - `visible.peek() == false`
//!   - FocusManager scope stack is empty
//!   - Runtime dialog stack is empty
//!   - `visible` fell exactly once (the close notification, owner ruling #1)
//!
//! **Mutation target.** Revert the dialog-stack dispatch arms in
//! [`Runtime::dispatch_event`] (the `dismiss_topmost_dialog` calls);
//! this test MUST fail because none of the three paths would
//! dismiss the dialog.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::{EventResult, PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{modal_dialog, ModalDialog};
use openapp_widgets_testkit::{count_falling_edges, FallingEdges};

// ─── Singleton main-thread worker ──────────────────────────────────────

use openapp_widgets_testkit::on_main;

// ─── Minimal placeholder widget ────────────────────────────────────────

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

/// Build a runtime with a single window root + a modal anchored
/// widget for the dialog's focus-scope/dialog-stack identity. The
/// modal's content rect is set to a fixed bounds for outside-click
/// hit-testing.
struct DismissRig {
    runtime: Runtime,
    modal: ModalDialog,
    modal_widget_id: WidgetId,
    /// Owner ruling #1: the close notification is `visible`'s falling edge.
    dismiss_edges: FallingEdges,
    visible: Signal<bool>,
}

const DIALOG_CONTENT_RECT: Rect = Rect {
    origin: Point::new(100.0, 100.0),
    size: Size {
        width: 200.0,
        height: 150.0,
    },
};

fn build_rig(esc: bool, outside_click: bool) -> DismissRig {
    let mut runtime = fresh_runtime();
    let visible = runtime.scope_run(|| Signal::<bool>::new(true));

    // Insert a root widget + a modal anchor widget.
    let (modal_widget_id, _) = runtime.insert_dyn_scoped(Box::new(EmptyLeaf) as Box<dyn Widget>);
    let (root_id, _) = runtime.insert_dyn_scoped(Box::new(EmptyLeaf) as Box<dyn Widget>);
    runtime.set_root(root_id);

    let dismiss_edges = count_falling_edges(&visible);

    let modal: ModalDialog = runtime.scope_run(|| {
        modal_dialog(visible.clone(), EmptyLeaf)
            .dismiss_on_escape(esc)
            .dismiss_on_outside_click(outside_click)
    });

    // Mount + seed the dialog's content bounds.
    modal.__p3_12_mount(&mut runtime, modal_widget_id);
    modal.__p3_12_set_content_bounds(&runtime, DIALOG_CONTENT_RECT);

    DismissRig {
        runtime,
        modal,
        modal_widget_id,
        dismiss_edges,
        visible,
    }
}

// ─── Sub-case 1: Esc dismisses ─────────────────────────────────────────

fn check_esc_dismiss() {
    let mut rig = build_rig(true, true);

    // Pre-state.
    assert!(rig.visible.peek(), "pre-state: visible == true");
    assert_eq!(
        rig.runtime.focus().scope_stack_depth(),
        1,
        "pre-state: focus scope stack depth == 1"
    );
    assert_eq!(
        rig.runtime.dialog_stack_depth(),
        1,
        "pre-state: dialog stack depth == 1"
    );
    assert_eq!(rig.dismiss_edges.get(), 0, "pre-state: no falling edge yet");

    // Dispatch Esc.
    let esc_event = openapp_platform::input_recipe::KeyDown {
        key: Key::Escape,
        modifiers: Modifiers::default(),
        repeat: false,
    }
    .build();
    let result = rig.runtime.dispatch_event(&esc_event);
    assert_eq!(
        result,
        EventResult::Handled,
        "Esc must be handled by the dialog-stack arm"
    );

    // Post-state: visible flipped to false (ONE falling edge — the close notification);
    // BUT scope stack + dialog stack are still 1 because the
    // visibility-signal observation that drives `__p3_12_unmount`
    // happens via the test calling unmount explicitly (mirrors the
    // production frame-loop observation).
    assert!(
        !rig.visible.peek(),
        "post-Esc: visible == false (callback set it)"
    );
    assert_eq!(
        rig.dismiss_edges.get(),
        1,
        "post-Esc: `visible` fell exactly once"
    );

    // Now unmount (simulates the next-frame observation of the
    // visibility flip).
    rig.modal.__p3_12_unmount(&mut rig.runtime);
    assert_eq!(
        rig.runtime.focus().scope_stack_depth(),
        0,
        "post-unmount: focus scope stack empty"
    );
    assert_eq!(
        rig.runtime.dialog_stack_depth(),
        0,
        "post-unmount: dialog stack empty"
    );

    // No-zombie-widget assertion: the modal anchor widget is still
    // in the arena (we did not call `remove_widget`), but the
    // dialog-stack entry is gone — which is the load-bearing
    // hygiene assertion per the card's "no zombie widgets" rule.
    let _ = rig.modal_widget_id;
}

// ─── Sub-case 2: Outside-click dismisses ───────────────────────────────

fn check_outside_click_dismiss() {
    let mut rig = build_rig(true, true);

    // Click well outside the dialog's content rect.
    let outside_pos = Point::new(10.0, 10.0);
    assert!(
        outside_pos.x < DIALOG_CONTENT_RECT.origin.x
            || outside_pos.y < DIALOG_CONTENT_RECT.origin.y,
        "test setup: outside_pos must be outside the dialog's rect"
    );

    let mouse_event = openapp_platform::input_recipe::MouseDown {
        pos: outside_pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
        click_count: 1,
    }
    .build();
    let result = rig.runtime.dispatch_event(&mouse_event);
    assert_eq!(
        result,
        EventResult::Handled,
        "outside-click must be consumed by the dialog-stack arm"
    );

    assert!(!rig.visible.peek(), "post-outside-click: visible == false");
    assert_eq!(
        rig.dismiss_edges.get(),
        1,
        "post-outside-click: `visible` fell exactly once"
    );

    rig.modal.__p3_12_unmount(&mut rig.runtime);
    assert_eq!(rig.runtime.focus().scope_stack_depth(), 0);
    assert_eq!(rig.runtime.dialog_stack_depth(), 0);
}

// ─── Sub-case 3: Action-button-driven dismissal ────────────────────────

fn check_action_button_dismiss() {
    let mut rig = build_rig(true, true);

    // Simulate the action button's `on_click` writing
    // `visible.set(false)` directly (the canonical caller-driven
    // path — Sub-deliverable 2 from the card lists the visibility
    // signal as the single source of truth).
    rig.visible.set(false);

    assert!(!rig.visible.peek(), "post-action: visible == false");

    // The action-button path does NOT invoke `on_dismiss`
    // automatically — the dismiss callback only fires when the
    // runtime's Esc / outside-click arm drives it. The user code
    // calling `visible.set(false)` from an action button typically
    // chains the `on_dismiss` invocation in the same handler if
    // they want the side-channel notification. This matches the
    // card's Sub-deliverable 2 contract.
    //
    // What MUST happen on the next-frame observation: the modal
    // widget's `Renderable::layout` body picks up the visibility
    // flip and drives the unmount sequence (pop_scope + pop_dialog).
    // In this test we simulate that by calling __p3_12_unmount
    // explicitly.
    rig.modal.__p3_12_unmount(&mut rig.runtime);
    assert_eq!(
        rig.runtime.focus().scope_stack_depth(),
        0,
        "post-unmount: focus scope stack empty"
    );
    assert_eq!(
        rig.runtime.dialog_stack_depth(),
        0,
        "post-unmount: dialog stack empty"
    );
}

// ─── Sub-case 4: Esc with policy OFF is SWALLOWED (modal blocks ────────
//     lower layers — ARCHITECTURE.md §5.5 L1925 Pitfall 3) ──────────────

/// A modal with `dismiss_on_escape(false)` MUST still consume Esc
/// (return `EventResult::Handled`) so the focused widget / FindBar
/// below the modal never sees it — the modal blocks all lower layers
/// regardless of its own dismiss policy. The dialog stays mounted
/// (`visible` true, dialog stack depth 1) because the policy refused
/// to dismiss.
///
/// This pins the runtime Esc arm's policy-OFF branch
/// (`crates/openapp-widget/src/runtime.rs` dialog-stack arm):
/// `dialog_topmost_allows_esc() == false` STILL returns `Handled`.
/// If that branch were changed to fall through (Esc-off leaks to
/// lower layers), `result != Handled` → RED.
fn check_esc_swallowed_when_policy_off() {
    let mut rig = build_rig(false, true);

    assert!(rig.visible.peek(), "pre-state: visible == true");
    assert_eq!(
        rig.runtime.dialog_stack_depth(),
        1,
        "pre-state: dialog stack depth == 1"
    );

    let esc_event = openapp_platform::input_recipe::KeyDown {
        key: Key::Escape,
        modifiers: Modifiers::default(),
        repeat: false,
    }
    .build();
    let result = rig.runtime.dispatch_event(&esc_event);
    assert_eq!(
        result,
        EventResult::Handled,
        "Esc with dismiss_on_escape(false) must STILL be Handled \
         (modal swallows Esc to block the focused widget / FindBar \
         below — Pitfall 3 BINDING); a fall-through here would leak \
         Esc to lower layers"
    );

    // Policy refused dismissal: the modal stays mounted.
    assert!(
        rig.visible.peek(),
        "post-Esc(policy off): visible STILL true (Esc did not dismiss)"
    );
    assert_eq!(
        rig.dismiss_edges.get(),
        0,
        "post-Esc(policy off): `visible` never fell (no dismissal)"
    );
    assert_eq!(
        rig.runtime.dialog_stack_depth(),
        1,
        "post-Esc(policy off): dialog stack STILL depth 1 (still mounted)"
    );
}

// ─── Sub-case 5: Outside-click with policy OFF is CONSUMED ─────────────
//     (modal captures outside-clicks regardless of dismiss policy) ──────

/// A modal with `dismiss_on_outside_click(false)` MUST still consume
/// an outside-click (return `EventResult::Handled`) — modal dialogs
/// do NOT pass outside-clicks through to lower layers, independent of
/// whether the click dismisses (ARCHITECTURE.md §5.5 L1925 Pitfall 3
/// BINDING). The dialog stays mounted (`visible` true).
///
/// If the runtime's outside-click consume were made conditional on
/// the dismiss policy, an outside-click under `outside_click=false`
/// would fall through (`result != Handled`) → RED.
fn check_outside_click_consumed_when_policy_off() {
    let mut rig = build_rig(true, false);

    let outside_pos = Point::new(10.0, 10.0);
    assert!(
        outside_pos.x < DIALOG_CONTENT_RECT.origin.x
            || outside_pos.y < DIALOG_CONTENT_RECT.origin.y,
        "test setup: outside_pos must be outside the dialog's rect"
    );

    let mouse_event = openapp_platform::input_recipe::MouseDown {
        pos: outside_pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
        click_count: 1,
    }
    .build();
    let result = rig.runtime.dispatch_event(&mouse_event);
    assert_eq!(
        result,
        EventResult::Handled,
        "outside-click with dismiss_on_outside_click(false) must STILL \
         be Handled — modal captures ALL outside-clicks regardless of \
         dismiss policy (Pitfall 3 BINDING)"
    );

    // Policy refused dismissal: the modal stays mounted.
    assert!(
        rig.visible.peek(),
        "post-outside-click(policy off): visible STILL true (no dismiss)"
    );
    assert_eq!(
        rig.dismiss_edges.get(),
        0,
        "post-outside-click(policy off): `visible` never fell"
    );
    assert_eq!(
        rig.runtime.dialog_stack_depth(),
        1,
        "post-outside-click(policy off): dialog stack STILL depth 1"
    );
}

// ─── Composite test ────────────────────────────────────────────────────

#[test]
fn seam_modal_dialog_dismiss_paths_esc_outside_click_action_button() {
    on_main(|| {
        check_esc_dismiss();
        check_outside_click_dismiss();
        check_action_button_dismiss();
        check_esc_swallowed_when_policy_off();
        check_outside_click_consumed_when_policy_off();
    });
}
