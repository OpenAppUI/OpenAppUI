//! Hot reload tier 3, the widget side of the `hot-patch` feature's success
//! path: events the patch client posts reach `hot_patch_status()` on the next
//! event-loop turn, and a status line reading the signal sees each new state.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_async::hot_patch::{post, take_events, HotPatchEvent};
use openapp_platform::App;
use openapp_signals::{guarded_effect, SignalRuntime};
use openapp_test_worker::on_main;
use openapp_widget::{hot_patch_status, HotPatchStatus, PaintCtx, Renderable, Widget, WidgetApp};

struct StatusLine;

impl Renderable for StatusLine {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for StatusLine {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

#[test]
fn posted_patch_events_reach_a_status_line_on_the_next_turn() {
    on_main(|| {
        let _ = take_events();
        let mut app = WidgetApp::new(|| WidgetApp::root(StatusLine));
        let status = hot_patch_status();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let _line = guarded_effect({
            let (status, seen) = (status.clone(), Rc::clone(&seen));
            move || seen.borrow_mut().push(status.get())
        });
        let _ = app.about_to_wait();
        assert_eq!(
            seen.borrow().last(),
            Some(&HotPatchStatus::Off),
            "no dev server: the line reads Off"
        );

        post(HotPatchEvent::Connected);
        post(HotPatchEvent::BuildStarted);
        post(HotPatchEvent::PatchApplied);
        let _ = app.about_to_wait();
        assert_eq!(
            status.peek(),
            HotPatchStatus::Ready { patches: 1 },
            "one turn folds every queued event"
        );
        SignalRuntime::flush();
        assert_eq!(
            seen.borrow().last(),
            Some(&HotPatchStatus::Ready { patches: 1 }),
            "the status line sees the folded state"
        );
        assert!(take_events().is_empty(), "the turn took every queued event");
    });
}
