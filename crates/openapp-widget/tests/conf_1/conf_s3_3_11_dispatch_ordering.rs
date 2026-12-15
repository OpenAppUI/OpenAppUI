//! CONFORMANCE (GREEN, mutation-resistant) — ARCHITECTURE.md §3.11
//! dispatch-ordering BINDING (ARCHITECTURE.md L1492):
//!
//!   "`Runtime::dispatch_event` evaluates the popup-stack arm BEFORE the
//!    dialog-stack arm. This is load-bearing for popups mounted on top of
//!    modal dialogs: a popup whose `dismiss_on_outside_click=true` must
//!    intercept the click and dismiss BEFORE the modal scrim swallows it.
//!    Reversing the order breaks the popup-on-modal interaction pattern."
//!
//! Code (CONFORMANT): crates/openapp-widget/src/runtime.rs — the
//!   popup-stack arm (`if !self.popup_stack.borrow().is_empty()`, ~:3369)
//!   runs BEFORE the dialog-stack arm (~:3449) inside
//!   `dispatch_event_inner`.
//!
//! WHY A BEHAVIORAL WITNESS (the §3.3 pixel-readback gold standard, not a
//! source scan): both the popup arm and the dialog arm CONSUME an
//! outside-click `MouseDown` (NSPopover / macOS-Sheet semantics — see
//! L1510 and Pitfall 3). So whichever arm runs FIRST is the one that
//! dismisses on an outside-click; the loser never sees the event. We
//! mount a modal dialog, mount a popup ON TOP of it (both with
//! `dismiss_on_outside_click=true` + disjoint-from-the-click content
//! rects), dispatch ONE outside-click, and read back the two stack
//! depths:
//!   * Conformant order (popup first): the POPUP dismisses (popup depth
//!     → 0) and the dialog is untouched (dialog depth stays 1).
//!   * Reversed order (dialog first): the DIALOG would consume + dismiss
//!     first (dialog depth → 0) and the popup would stay (popup depth
//!     stays 1) — this assertion would then FAIL.
//! This pins the L1492 BINDING by OBSERVABLE EFFECT: swapping the two
//! arms in `dispatch_event_inner` flips the readback and turns this test
//! RED. It cannot be band-aided by a constant or a source-text scan.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Point, Rect, Size};
use openapp_platform::{EventResult, Modifiers, MouseButton, WindowId};
use openapp_widget::{OverlayDismissPolicy, PaintCtx, Popup, Renderable, Runtime, Widget};

// ─── main-thread worker (Runtime is !Send/!Sync; mirror sibling tests) ──

use openapp_test_worker::on_main;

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

// Both the dialog and the popup get this same content rect; the click
// below is well outside it, so it is an "outside-click" for BOTH.
const CONTENT_RECT: Rect = Rect {
    origin: Point::new(100.0, 130.0),
    size: Size {
        width: 200.0,
        height: 100.0,
    },
};

// §3.11 L1492 BINDING: the popup-stack arm runs BEFORE the dialog-stack
// arm, so a popup mounted on top of a modal dialog intercepts an
// outside-click FIRST. Witnessed by stack-depth readback: the popup
// dismisses; the dialog (the lower layer) is untouched. Reversing the
// two dispatch arms would dismiss the dialog instead and leave the popup
// open → this test RED.
#[test]
fn popup_arm_runs_before_dialog_arm_on_outside_click() {
    on_main(|| {
        let mut runtime = fresh_runtime();

        // Arena ids for the dialog root and tree root. The popup widget is
        // inserted by the production `push_popup<W>` wrapper (PU-1) itself.
        let (dialog_widget_id, _) = runtime
            .arena_mut()
            .insert_dyn(Box::new(EmptyLeaf) as Box<dyn Widget>);
        let (root_id, _) = runtime
            .arena_mut()
            .insert_dyn(Box::new(EmptyLeaf) as Box<dyn Widget>);
        runtime.set_root(root_id);

        // ── Mount the modal dialog FIRST (lower layer). It also
        //    dismisses + consumes on an outside-click (Pitfall 3), so it
        //    is a genuine competitor for the click. ──
        let dialog_id = runtime.push_dialog(
            dialog_widget_id,
            OverlayDismissPolicy::new(/* esc */ true, /* outside_click */ true),
            Some(CONTENT_RECT),
            Box::new(|| {}),
        );
        runtime.set_dialog_bounds(dialog_id, CONTENT_RECT);
        assert_eq!(
            runtime.dialog_stack_depth(),
            1,
            "precondition: one modal dialog mounted"
        );

        // ── Mount the popup ON TOP of the dialog (upper layer), also
        //    dismiss-on-outside-click. ──
        let popup: Popup = Popup::new(EmptyLeaf)
            .dismiss_on_outside_click(true)
            .dismiss_on_escape(true);
        // PU-6: mount via the production wrapper (PU-1); seed hit-test bounds.
        let popup_id = runtime.push_popup(popup, openapp_widget::OverlayOrigin::Window);
        runtime.set_popup_bounds(popup_id, CONTENT_RECT);
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "precondition: one popup mounted on top of the dialog"
        );

        // ── ONE outside-click MouseDown (well outside CONTENT_RECT, so
        //    "outside" for BOTH the popup and the dialog). ──
        let result = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: Point::new(5.0, 5.0),
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build(),
        );
        assert_eq!(
            result,
            EventResult::Handled,
            "§3.11 L1510/L1492: the outside-click is consumed by whichever chrome arm \
             runs first"
        );

        // ── The discriminating readback. Conformant order (popup first)
        //    dismisses the POPUP and leaves the dialog. Reversed order
        //    would do the opposite. ──
        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "§3.11 L1492 BINDING: the popup-stack arm runs BEFORE the dialog-stack arm, so \
             a popup mounted on top of a modal dialog intercepts the outside-click FIRST and \
             dismisses (popup depth → 0). If the dispatch arms were reversed, the dialog arm \
             would consume + dismiss first and the popup would stay open (depth 1) — this \
             assertion guards the ordering by observable effect, not a source scan."
        );
        assert_eq!(
            runtime.dialog_stack_depth(),
            1,
            "§3.11 L1492 BINDING: the lower-layer modal dialog is UNTOUCHED — the popup arm \
             consumed the outside-click first, so the dialog never saw it. Reversing the \
             dispatch arms would dismiss the dialog here (depth 0) and fail this assertion."
        );
    });
}
