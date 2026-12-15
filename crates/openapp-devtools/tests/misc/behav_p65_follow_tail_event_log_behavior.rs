//! Behavioral acceptance — phase6.5-devtools-scroll p6-5-02 (follow-tail).
//!
//! The companion source-presence guard
//! (`behav_p65_follow_tail_event_log.rs`) pins the SHAPE of the net-new
//! follow-tail surface (`with_scroll` / `push_row`). THIS file is the
//! BEHAVIORAL acceptance: newest-first ⇒ the newest edge is the TOP
//! (`offset.y == 0`).
//!
//!   (A) AT-EDGE. Parked at the newest edge, new rows leave `offset.y` at 0 —
//!       the newest row keeps showing.
//!   (B) AFTER-SCROLL-AWAY position-preservation. Scrolled OFF the newest edge,
//!       new rows do NOT yank the view — the offset moves by EXACTLY the rows
//!       prepended × `ROW_HEIGHT`, so the user stays on the same old rows.
//!   (+) Each `push_row` inserts exactly one row into the model.
//!
//! w7-15b (D4): the offset legs are the scroll engine's — the pane's
//! ScrollArea declares `anchor_leading` over the buffer's cumulative prepend
//! height, applied at the engine's commit — so they run on a MOUNTED pane
//! fed by the live trace ring (the production path: the pane absorbs new
//! records in its paint).
//!
//! AP#18 revert-replay: dropping the anchor (the declaration's
//! `anchor_leading`, or the buffer's `note_leading_insert`) re-REDs (B);
//! applying it at the top re-REDs (A).
//!
//! Run (the devtools features are required):
//! ```text
//! cargo nextest run -p openapp-devtools --features devtools,widget-body \
//!   -E 'test(behav_p65_follow_tail_event_log_behavior::)'
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use openapp_devtools::{
    current_subscriber_handle, install_devtools_with, DevToolsConfig, EventLogPane,
};
use openapp_geo::Size;
use openapp_model::ListModel;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig, WindowId};
use openapp_signals::SignalScope;
use openapp_trace::{Subscriber as _, Trace};
use openapp_widget::WidgetApp;
use openapp_widgets::ScrollController;

/// Mirror of the pane's private `ROW_HEIGHT` (event_log.rs). The witness
/// recomputes the per-row anchor independently, so a change to one without the
/// other fails the test (the AP#15 structural-duplicate contract).
const ROW_HEIGHT: f32 = 18.0;

// SEAM-TEST-TAXONOMY: cell=panes/p6-5-02; kind=behavioral-acceptance;
//   mechanism=EventLogPane::push_row prepends exactly one model row.
#[test]
fn push_row_inserts_exactly_one_row() {
    on_main(|| {
        let scope = openapp_widget::build_arena::paint_build(SignalScope::new);
        scope.run(|| {
            let mut pane = openapp_widget::build_arena::paint_build(|| {
                EventLogPane::with_scroll(ScrollController::new())
            });
            for label in ["evt-1", "evt-2"] {
                let before = pane.row_model().len();
                pane.push_row(label.to_string());
                assert_eq!(
                    pane.row_model().len(),
                    before + 1,
                    "a push must INCREMENT the row model by exactly 1 (one new \
                     formatted row → one VecModel insert)."
                );
            }
        });
    });
}

const VIEWPORT: Size = Size {
    width: 600.0,
    height: 400.0,
};

/// The mounted pane's row count (the live model).
fn rows(h: &HeadlessHarness<WidgetApp>) -> usize {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let root = rt.root().expect("root");
    let arena = rt.arena();
    rt.descendants(root)
        .into_iter()
        .find_map(|id| {
            arena.get(id).and_then(|w| {
                (w as &dyn std::any::Any)
                    .downcast_ref::<EventLogPane>()
                    .map(|p| p.row_model().len())
            })
        })
        .expect("the EventLogPane is mounted")
}

/// Emit `n` records into the live ring — attributed to the window, as the
/// Event Log shows only an inspected window's activity — and let the pane
/// absorb them.
fn emit(h: &mut HeadlessHarness<WidgetApp>, n: u64) {
    {
        // Through the shared subscriber the pane reads (the
        // `content_height_event_log` recipe), attributed to the window.
        let handle =
            current_subscriber_handle().expect("install_devtools_with wired the shared subscriber");
        let mut guard = handle.lock().expect("shared subscriber mutex poisoned");
        let _origin = openapp_trace::TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(
            WindowId::MAIN.raw().get(),
        ));
        for i in 0..n {
            guard.on_trace(Trace::Event {
                name: "signal::set",
                parent: None,
                fields: &[],
                wall_time_ns: 1_000 + i,
            });
        }
    }
    // The pane absorbs new records in its paint (the DevTools window's wake
    // repaints it live); here the window is marked for a full paint.
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime")
        .mark_window_paint_dirty_for_test();
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

// SEAM-TEST-TAXONOMY: cell=panes/p6-5-02; kind=behavioral-acceptance;
//   mechanism=the pane's ScrollArea anchors its offset to the prepended rows
//   (ScrollViewport::anchor_leading) — at the top it stays at 0; scrolled away
//   it moves by exactly the prepended rows. Observable = the live
//   controller.offset Signal + the model's row count.
#[test]
fn new_rows_keep_the_newest_edge_and_preserve_a_scrolled_away_position() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());
        let _observer = openapp_trace::DevToolsScopeGuard::new();
        let controller = ScrollController::new();
        let c = controller.clone();
        let pane = openapp_widget::build_arena::paint_build(move || {
            let mut pane = EventLogPane::with_scroll(c);
            for i in 0..80 {
                pane.push_row(format!("seed {i}"));
            }
            pane
        });
        let mut app = WidgetApp::new_once(move || {
            WidgetApp::root(
                openapp_widgets::stack().child(openapp_devtools::with_instrument_palette(pane)),
            )
        });
        let handle = empty_window_handle_for_test_support(WindowId::MAIN);
        app.window_created(
            WindowId::MAIN,
            &WindowConfig::default().title("p65-follow-tail"),
            &handle,
        );
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = VIEWPORT;
            let __w606_mount_scale = 1.0;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .scale_factor(__w606_mount_scale)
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

        // ── (A) AT-EDGE ───────────────────────────────────────────────────
        assert_eq!(
            controller.offset_signal().get().y,
            0.0,
            "precondition: the pane parks at the newest edge"
        );
        let before = rows(&h);
        emit(&mut h, 3);
        assert!(
            rows(&h) > before,
            "precondition (A): the ring's records reached the model"
        );
        assert_eq!(
            controller.offset_signal().get().y,
            0.0,
            "[follow-tail (A)] AT the newest edge (offset.y == 0), new rows leave \
             offset.y at 0 (the newest row keeps showing)"
        );

        // ── (B) AFTER-SCROLL-AWAY position-preservation ───────────────────
        let scrolled_to = 120.0_f32;
        controller.scroll_to(
            openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, scrolled_to),
        );
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let (rows_before, offset_before) = (rows(&h), controller.offset_signal().get().y);
        assert!(
            offset_before > 0.0,
            "precondition (B): the reader is scrolled away"
        );
        emit(&mut h, 3);
        let (rows_after, offset_after) = (rows(&h), controller.offset_signal().get().y);
        assert!(
            rows_after > rows_before,
            "precondition (B): new rows arrived"
        );
        let expected = offset_before + (rows_after - rows_before) as f32 * ROW_HEIGHT;
        assert!(
            (offset_after - expected).abs() <= 0.5,
            "[follow-tail (B)] SCROLLED AWAY, new rows must NOT yank the view — the \
             offset moves by EXACTLY the rows prepended × ROW_HEIGHT ({} × \
             {ROW_HEIGHT}) so the user stays on the SAME old rows. Expected \
             {expected}, got {offset_after}.",
            rows_after - rows_before,
        );
    });
}
