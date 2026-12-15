//! Exercise the real about_to_wait deadline and paint gate with no new input.
use super::pointer_presentation_async_readiness::on_main;
use openapp::{Button, OverlayOrigin, TooltipOverlay, WidgetApp};
use openapp_geo::Point;
use openapp_platform::{
    headless::{HeadlessHarness, DEFAULT_SIZE},
    UiEvent,
};
use std::time::Duration;

fn fixture() -> HeadlessHarness<WidgetApp> {
    let app = {
        let detached_app =
            WidgetApp::new_once(|| WidgetApp::root(Button::new("Save").tooltip("Save changes")));
        let receiving_window = detached_app.primary_window();
        detached_app.with_detached(receiving_window, OverlayOrigin::Window, || {
            let mut tooltip = TooltipOverlay::new();
            tooltip.set_delay(Duration::from_millis(500));
            tooltip
        })
    };
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    harness.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: Point::new(10., 10.),
            modifiers: Default::default(),
        }
        .build(),
    );
    harness.advance_live(Duration::from_millis(1));
    harness
}
fn tooltip_nodes(harness: &HeadlessHarness<WidgetApp>) -> Vec<openapp_platform::AxHit> {
    harness
        .ax_hits()
        .into_iter()
        .filter(|hit| {
            hit.node.role == openapp_a11y::AxRole::Generic
                && hit.node.state.live_region == Some(openapp_a11y::AxLiveRegion::Polite)
        })
        .collect()
}
#[test]
fn stationary_tooltip_deadline_paints_once_then_returns_to_idle() {
    on_main(|| {
        let mut harness = fixture();
        wake_diagnostic(&harness, "before dwell", None);
        let before = harness.advance_live(Duration::from_millis(300));
        wake_diagnostic(&harness, "300ms", Some(&before));
        assert!(!before.painted);
        assert!(tooltip_nodes(&harness).is_empty());
        let due = harness.advance_live(Duration::from_millis(201));
        wake_diagnostic(&harness, "501ms", Some(&due));
        assert!(due.painted, "dwell deadline must wake this window");
        assert_eq!(
            tooltip_nodes(&harness)[0].node.name.as_deref(),
            Some("Save changes")
        );
        assert!(
            !harness.advance_live(Duration::from_millis(100)).painted,
            "visible tooltip must not poll"
        );
    });
}
#[test]
fn leaving_before_deadline_cancels_the_scheduled_tooltip() {
    on_main(|| {
        let mut harness = fixture();
        wake_diagnostic(&harness, "leave-before", None);
        harness.dispatch_event(&UiEvent::MouseLeave);
        wake_diagnostic(&harness, "leave-dispatched", None);
        let first = harness.advance_live(Duration::from_millis(1));
        wake_diagnostic(&harness, "leave-plus1", Some(&first));
        let late = harness.advance_live(Duration::from_millis(600));
        wake_diagnostic(&harness, "leave-plus601", Some(&late));
        if openapp_env::env_flag("OPENAPP_W407_WAKE_DIAGNOSTIC", openapp_env::Default::Off) {
            eprintln!("LEAVE_TOOLTIP_AX {:?}", tooltip_nodes(&harness));
        }
        assert!(!late.painted);
        assert!(tooltip_nodes(&harness).is_empty());
    });
}
#[test]
fn occlusion_clears_dwell_and_does_not_schedule_hidden_tooltips() {
    on_main(|| {
        let mut harness = fixture();
        harness.env().set_occluded(true);
        assert!(!harness.advance_live(Duration::from_millis(600)).painted);
        assert!(tooltip_nodes(&harness).is_empty());
    });
}

#[test]
fn stationary_signal_removal_hides_a_visible_tooltip() {
    on_main(|| {
        let visible = openapp::Signal::new(true);
        let tracked = visible.clone();
        let app = {
            let detached_app = WidgetApp::new_once(move || {
                WidgetApp::root(openapp::show(
                    move || tracked.get(),
                    || Button::new("Save").tooltip("Save changes"),
                ))
            });
            let receiving_window = detached_app.primary_window();
            detached_app.with_detached(receiving_window, OverlayOrigin::Window, || {
                let mut tooltip = TooltipOverlay::new();
                tooltip.set_delay(Duration::ZERO);
                tooltip
            })
        };
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        harness.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(10., 10.),
                modifiers: Default::default(),
            }
            .build(),
        );
        harness.advance_live(Duration::from_millis(1));
        assert_eq!(tooltip_nodes(&harness).len(), 1);
        visible.set(false);
        for _ in 0..3 {
            harness.advance_live(Duration::from_millis(1));
        }
        assert!(tooltip_nodes(&harness).is_empty());
        assert!(!harness.advance_live(Duration::from_millis(600)).painted);
    });
}

// Opt-in read-only diagnostics; never advance, flush, lay out or paint.
fn wake_diagnostic(
    h: &HeadlessHarness<WidgetApp>,
    phase: &str,
    frame: Option<&openapp_platform::headless::LiveFrame>,
) {
    if !openapp_env::env_flag("OPENAPP_W407_WAKE_DIAGNOSTIC", openapp_env::Default::Off) {
        return;
    }
    let rt = h
        .app()
        .inner()
        .runtime(openapp_platform::WindowId::MAIN)
        .unwrap();
    let owner = openapp_platform::WindowId::MAIN.raw().get();
    let arena = rt.arena();
    let nodes: Vec<_> = rt
        .bounds_snapshot_for_test()
        .into_iter()
        .map(|(id, rect)| {
            (
                id,
                arena.get(id).map(|w| w.type_name()),
                rect,
                openapp_signals::SignalRuntime::widget_subscription_count_for(Some(owner), id),
            )
        })
        .collect();
    let queued: Vec<_> = openapp_signals::SignalRuntime::peek_pending_widget_dirty()
        .into_iter()
        .map(|(id, tag)| {
            (
                id,
                tag,
                arena.get(id).map(|w| w.type_name()),
                arena
                    .dirty_bits_for(id)
                    .map(|bits| (bits.layout_dirty(), bits.paint_dirty())),
                arena
                    .visibility(id)
                    .eq(&openapp_widget::Visibility::HiddenSubtree),
            )
        })
        .collect();
    eprintln!("WAKE_PENDING {phase}: {queued:?}");
    eprintln!("WAKE_DIAG {phase}: now={:?} wake={:?} painted={:?} runtime_dirty={} owner_dirty={} pending={} timers={} armed={} nodes={nodes:?}",
        h.now(), frame.map(|f| f.wake), frame.map(|f| f.painted), rt.needs_redraw(),
        openapp_signals::SignalRuntime::owner_has_pending_widget_dirty(owner),
        openapp_signals::SignalRuntime::has_pending(), rt.interval_registry_len_for_test(),
        rt.interval_registry_has_armed_for_test());
}
