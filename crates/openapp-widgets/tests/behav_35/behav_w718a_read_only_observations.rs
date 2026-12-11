//! w7-18a: writer doors and caller-owned bindings keep published observations live.
use crate::common::on_main;
use openapp_geo::Size;
use openapp_platform_services::ActionDef;
use openapp_signals::{ReadSignal, Signal};
use openapp_widget::{ModalControl, Popup, PopupAnchor};
use openapp_widgets::{column, ScrollController, Toast, ToastQueue};

#[test]
fn scroll_reports_and_activity_observe_the_same_cells_after_hardening() {
    on_main(|| {
        let controller = ScrollController::new();
        let content: ReadSignal<Size> = controller.content_size_signal();
        let viewport: ReadSignal<Size> = controller.viewport_size_signal();
        let user = controller.user_scroll_signal();
        let activity = controller.scroll_activity_signal();
        controller.set_content_size_for_test(Size {
            width: 500.0,
            height: 1000.0,
        });
        controller.set_viewport_size_for_test(Size {
            width: 100.0,
            height: 200.0,
        });
        assert_eq!(content.peek().height, 1000.0);
        assert_eq!(viewport.peek().height, 200.0);
        controller.note_scroll_activity();
        assert_eq!((user.peek(), activity.peek()), (0, 1));
        controller.note_user_scroll();
        assert_eq!((user.peek(), activity.peek()), (1, 2));
    });
}

#[test]
fn action_gates_observe_the_callers_binding() {
    on_main(|| {
        let enabled = Signal::new(false);
        let checked = Signal::new(false);
        let action = ActionDef::new("w718a", "Owned observation")
            .enabled_when(enabled.clone())
            .checked_when(checked.clone());
        assert!(!action.is_enabled() && !action.is_checked());
        enabled.set(true);
        checked.set(true);
        assert!(action.is_enabled() && action.is_checked());
    });
}

#[test]
fn modal_visibility_observes_the_callers_binding() {
    on_main(|| {
        let visible = Signal::new(false);
        let modal = ModalControl::new(visible.clone());
        let observed: ReadSignal<bool> = modal.visible_signal();
        visible.set(true);
        assert!(observed.peek());
    });
}

#[test]
fn popup_anchor_observes_the_callers_binding() {
    on_main(|| {
        let anchor = Signal::new(PopupAnchor::below());
        let popup = Popup::new(column()).anchor(anchor.clone());
        let observed = popup.anchor_source();
        anchor.set(PopupAnchor::window_center());
        assert_eq!(observed.peek(), PopupAnchor::window_center());
    });
}

#[test]
fn toast_visibility_observes_queue_promotion_and_dismissal() {
    on_main(|| {
        let shown = Signal::new(false);
        let toast = Toast::info("Published visibility").visible(shown.clone());
        let observed: ReadSignal<bool> = toast.visible_signal().expect("bound");
        let queue = ToastQueue::new();
        queue.push(toast);
        assert!(
            observed.peek(),
            "promotion writes the caller's visibility cell"
        );
        queue.dismiss(0);
        assert!(!observed.peek(), "dismissal writes the same cell");
    });
}
