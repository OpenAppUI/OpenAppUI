//! **a11y-airtight Wave 3 — the scroll-settle PENDING-FLAG lifecycle, live.**
//!
//! `Runtime::has_pending_ax_scroll_settle` folds into `about_to_wait`'s wake
//! predicate so frames keep flowing after the LAST scroll write until the
//! settle countdown (`AX_SCROLL_SETTLE_FRAMES` = 12) fires its one focused-
//! element re-read (`WindowAxState::ax_scroll_settle_frames`). The bare-runtime
//! seam test pins the short-circuit arms (no adapter / unarmed); this pins the
//! REAL arm→countdown→settle transition through a live `scroll_area` viewport,
//! the only path that actually arms the countdown (a PaintOnly write on a
//! `scroll_offset()` viewport, `runtime.rs`).
//!
//! Band-aid-immune: it drives a genuine `ScrollController` offset write, proves
//! the offset actually moved (non-vacuity), and reads the live predicate across
//! the arm and the settle — never a source string.
#![forbid(unsafe_code)]

use std::sync::Arc;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_widget::adapter_handle::{AdapterBackend, AdapterHandle};
use openapp_widget::WidgetApp;
use openapp_widget::{register_action_handler, ActionRequestRouter};
use openapp_widgets::{column, scroll_area, spacer_of, ScrollController};

use openapp_widgets_testkit::on_main;

struct NoopBackend;
impl openapp_widget::AdapterBackendSeal for NoopBackend {}
impl AdapterBackend for NoopBackend {
    fn update_if_active(&self, _update: openapp_widget::AxTreeUpdate) {}
}

const WIN: Size = Size {
    width: 320.0,
    height: 200.0,
};

#[test]
fn scroll_settle_countdown_arms_on_scroll_then_settles_to_false() {
    on_main(|| {
        let controller = ScrollController::new();
        let area_controller = controller.clone();

        let app = WidgetApp::new_once(move || {
            let content = column().child(spacer_of(120.0)).child(spacer_of(600.0));
            WidgetApp::root(scroll_area(content).with_controller(area_controller))
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // Install an adapter handle — the settle predicate is inert without one.
        let router: Arc<ActionRequestRouter> = Arc::new(register_action_handler(|_req| {}));
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime registered by WidgetApp::new")
            .set_adapter_handle(AdapterHandle::new(Box::new(NoopBackend), router));

        // Let the adapter-active branch run a couple of quiescent frames so any
        // warmup churn drains — the settle countdown must be UNARMED at rest.
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            !h.app_mut()
                .runtime_mut(WindowId::MAIN)
                .unwrap()
                .has_pending_ax_scroll_settle(),
            "PREMISE: at rest (no scroll in flight) the settle countdown is unarmed"
        );

        // ── ARM: a real scroll write on the viewport's offset signal. The next
        //    tick's PaintOnly-dirty apply arms the settle countdown.
        controller
            .scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 80.0));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let off = controller.offset_signal().get();
        assert!(
            off.y > 40.0,
            "NON-VACUITY: the viewport must actually scroll (off.y={:.1})",
            off.y
        );
        assert!(
            h.app_mut()
                .runtime_mut(WindowId::MAIN)
                .unwrap()
                .has_pending_ax_scroll_settle(),
            "the settle countdown MUST be ARMED the frame after a scroll write \
             (it keeps frames flowing until the focused-element re-read fires)"
        );

        // ── SETTLE: with no further scroll, the countdown decrements each
        //    adapter-active frame and drops back to false. Tick well past
        //    AX_SCROLL_SETTLE_FRAMES (12) so the transition is observed.
        let mut settled = false;
        for _ in 0..16 {
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            if !h
                .app_mut()
                .runtime_mut(WindowId::MAIN)
                .unwrap()
                .has_pending_ax_scroll_settle()
            {
                settled = true;
                break;
            }
        }
        assert!(
            settled,
            "the settle countdown MUST reach zero (predicate false) after the last \
             scroll write — otherwise a scrolled app would spin frames forever"
        );
    });
}
