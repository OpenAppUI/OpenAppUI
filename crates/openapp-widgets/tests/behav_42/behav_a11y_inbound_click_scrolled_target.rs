//! a11y-airtight (ledger P1 — inbound-click-coordinate) — an inbound
//! AccessKit `Action::Click` inside a SCROLLED viewport activates the RIGHT
//! control.
//!
//! # What this pins
//!
//! `Runtime::tick` step-1a synthesized the positional press at the target's
//! OFFSET-FREE committed centre (`self.bounds.get(target_id)` centre, no window
//! mapping). The publish side maps AX bounds to window space as
//! `origin − accumulated_scroll_offset` (+ sticky + transform), and the
//! hit-test descends a scroll viewport by ADDING `off` to the pointer — so to
//! HIT a widget whose committed rect is `R` inside a viewport scrolled by
//! `off`, a window-space press must be at `R.centre − off`. The arm used
//! `R.centre`, landing `off` away: VoiceOver navigated to the published
//! window-space box but the synthesized "press" hit a DIFFERENT control (or
//! nothing).
//!
//! The fix routes the press through the shared `ax_window_rect` SSOT (the same
//! mapping the published bounds describe), so the press lands where VoiceOver
//! navigated.
//!
//! ## Method (END-TO-END through the REAL arm)
//!
//! Real `scroll_area` + `TextField` ~120px down; scroll the viewport past half
//! the field's height; install an `AdapterHandle` whose `Arc` router the test
//! also holds; `at_thread_send` an `Action::Click` at the field's published
//! `NodeId`; tick (the real step-1a drain runs the arm); observe focus. Drives
//! the production router → drain → dispatch path, NOT a coordinate proxy.
//!
//! ## Arms
//!
//!   * PREMISE — the field starts UNFOCUSED after a scroll-first sequence (a
//!     proven-unfocused start, per the ship-gate).
//!   * NON-VACUITY — the viewport actually scrolled by a nonzero offset.
//!   * SHIP-GATE — the scrolled inbound Click focuses the field (its own
//!     NodeId, not a neighbour).
//!
//! ## AP#18 revert-replay
//!
//! Restoring the arm to `self.bounds.get(target_id)` centre (the offset-free
//! committed centre) re-REDs the ship-gate: the press lands `off.y` away, the
//! hit-test routes it off the field, and focus never moves onto it. The
//! unscrolled equivalent (`off≈0`) is unaffected — isolating the defect to the
//! missing window mapping.
//!
//! ## DO NOT delete / `#[ignore]` / weaken.
//!
//! Promoted from the Wave-1 hunt probe
//! `_a11yhunt_platform-e2e_inboundscroll1.rs` (which pinned the RED — the
//! scrolled Click MISSED); this asserts the GREEN fixed behaviour.

#![forbid(unsafe_code)]

use std::sync::Arc;

use openapp_geo::{Rect, Size};
use openapp_text::EditHistory;
use openapp_widget::adapter_handle::{AdapterBackend, AdapterHandle};
use openapp_widget::WidgetApp;
use openapp_widget::{register_action_handler, ActionRequestRouter};
use openapp_widgets::{column, scroll_area, spacer_of, text_field, ScrollController};

use openapp_widgets_testkit::on_main;

struct NoopBackend;
impl openapp_widget::AdapterBackendSeal for NoopBackend {}
impl AdapterBackend for NoopBackend {
    fn update_if_active(&self, _update: openapp_widget::AxTreeUpdate) {}
}

const WIN: Size = Size {
    width: 360.0,
    height: 240.0,
};
const FIELD_TOP_SPACER: f32 = 120.0;

fn node_id_for(id: openapp_geo::WidgetId) -> accesskit::NodeId {
    accesskit::NodeId(id.raw().get())
}

#[test]
fn inbound_click_focuses_scrolled_field_through_real_arm() {
    let (scrolled_focus, off_y, field_raw) = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let controller = ScrollController::new();
        let area_controller = controller.clone();

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hello world".to_string(),
        )));
        let handle = builder.handle();
        let field = builder.build();

        let app = WidgetApp::new_once(move || {
            let content = column()
                .child(spacer_of(FIELD_TOP_SPACER))
                .child(field)
                .child(spacer_of(400.0));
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

        let field_id = handle.widget_id().expect("field minted a WidgetId");
        let field_rect: Rect = h
            .widget_bounds(field_id)
            .expect("field must be laid out after warmup");

        // Install adapter handle with a router the test also holds.
        let router: Arc<ActionRequestRouter> = Arc::new(register_action_handler(|_req| {}));
        let router_for_test = Arc::clone(&router);
        let adapter = AdapterHandle::new(Box::new(NoopBackend), router);
        h.app_mut()
            .runtime_mut(openapp_platform::WindowId::MAIN)
            .expect("MAIN runtime registered by WidgetApp::new")
            .set_adapter_handle(adapter);

        // ── Scroll FIRST, before ANY focus (a proven-unfocused start).
        //    Committed bounds are offset-free content-space.
        controller.scroll_to(
            openapp_geo::space::Point::<openapp_geo::space::Content>::new(
                0.0,
                field_rect.origin.y - 12.0,
            ),
        );
        {
            let __w606_frame_count: u64 = 3;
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

        // PREMISE: field is NOT focused before the inbound Click.
        let focus_before = h.focused_widget();
        assert_ne!(
            focus_before.map(|id| id.raw().get()),
            Some(field_id.raw().get()),
            "PREMISE: the field must start unfocused (before any click)"
        );

        // ── SHIP-GATE: scrolled inbound Click through the REAL arm.
        router_for_test.at_thread_send(accesskit::ActionRequest {
            action: accesskit::Action::Click,
            target_tree: accesskit::TreeId::ROOT,
            target_node: node_id_for(field_id),
            data: None,
        });
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let scrolled_focus = h.focused_widget();

        (scrolled_focus, off.y, field_id.raw().get())
    });

    // SHIP-GATE: the inbound Click focuses the FIELD (its own NodeId) even with
    // the viewport scrolled by off_y — the arm now synthesizes the press at the
    // window-mapped point the published AX bounds describe.
    assert_eq!(
        scrolled_focus.map(|id| id.raw().get()),
        Some(field_raw),
        "SHIP-GATE: with the viewport scrolled by {off_y:.1}px, an inbound \
         Action::Click on the field's NodeId MUST focus the field — the press \
         is synthesized at the window-mapped centre (`ax_window_rect`), where \
         VoiceOver navigated. RED (offset-free committed centre): the press \
         lands {off_y:.1}px away and the hit-test routes it off-target, so \
         focus never moves onto the field."
    );
}
