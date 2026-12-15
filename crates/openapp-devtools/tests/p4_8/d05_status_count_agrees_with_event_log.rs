//! D-05 — the status bar's event count agrees with the Event Log.
//!
//! The owner's status bar read ~80–90 while the log (and its export) held
//! 241 rows. The count was painted by the shell, and frames that only
//! repainted the log as it absorbed new rows left the old count on screen.
//!
//! This drives the PRODUCTION redraw decision (`about_to_wait` →
//! `window_needs_redraw` → `draw`) with a painter that retains its pixels, so
//! a frame repaints only its damage — the screen keeps whatever count was last
//! painted inside a damaged region. After the ring grows past one absorption
//! batch and the window settles, the count on screen must equal the number of
//! rows the Event Log shows.
use openapp_geo::LayoutDirection;
use openapp_paint::test_support::MockPainter;
use openapp_platform::{App as _, NextWake, WindowId};
use openapp_text::LaidOutParagraph;
use openapp_trace::{FieldValue, Subscriber, Trace, TraceOrigin, TraceOriginScope};

use crate::common::lifecycle::{Inspector, SIZE};

/// The status bar band (window-local), where the count is painted.
const STATUS_BAND_H: f32 = 24.0;

fn seed_signal_sets(n: usize) {
    let _origin = TraceOriginScope::enter(TraceOrigin::from_raw(WindowId::MAIN.raw().get()));
    let handle = openapp_devtools::current_subscriber_handle().expect("installed");
    for i in 0..n {
        handle.lock().expect("ring").on_trace(Trace::Event {
            name: "signal::set",
            parent: None,
            fields: &[("signal", FieldValue::U64(1000 + i as u64))],
            wall_time_ns: 1_000_000 * (i as u64 + 1),
        });
    }
}

/// The count a frame painted in the status bar, if that paint reached the
/// screen (no damage clip, or a damage rect over the status band).
fn painted_count(painter: &MockPainter, max: usize) -> Option<usize> {
    let band_damaged = painter.damage_clips.is_empty()
        || painter
            .damage_clips
            .iter()
            .flatten()
            .any(|r| r.origin.y < STATUS_BAND_H && r.size.height > 0.0 && r.size.width > 0.0);
    if !band_damaged {
        return None;
    }
    let keys: Vec<_> = (0..=max)
        .map(|n| {
            let text = format!("· {n} events");
            let para = LaidOutParagraph::from_simple_string(
                &text,
                12.0,
                openapp_devtools::devtools_palette::TEXT_SECONDARY,
                LayoutDirection::Ltr,
            );
            (n, openapp_paint::Paragraph::cache_key(&para))
        })
        .collect();
    painter.paragraph_records.iter().find_map(|record| {
        keys.iter()
            .find(|(_, key)| key.is_some() && *key == record.cache_key)
            .map(|(n, _)| *n)
    })
}

fn event_log_shown(inspector: &Inspector) -> usize {
    let runtime = inspector
        .app
        .runtime(inspector.window)
        .expect("inspector runtime");
    let arena = runtime.arena();
    let root = runtime.root().expect("root");
    runtime
        .descendants(root)
        .into_iter()
        .find_map(|id| {
            (arena.get(id)? as &dyn std::any::Any).downcast_ref::<openapp_devtools::EventLogPane>()
        })
        .expect("the Input workspace holds an Event Log")
        .visible_rows()
        .len()
}

#[test]
fn the_status_count_on_screen_matches_the_event_log_after_the_ring_grows() {
    crate::common::on_main(|| {
        let mut inspector = Inspector::new();
        inspector.with_root(|root| root.set_active_group(2));
        inspector.paint(SIZE);
        let mut on_screen = None;
        let max = 200;
        // Settle whatever the open produced, then grow the ring past one
        // absorption batch (32) in one burst.
        seed_signal_sets(80);
        for _ in 0..40 {
            let wake = inspector.app.about_to_wait();
            let mut drew = false;
            for window in [WindowId::MAIN, inspector.window] {
                if inspector.app.window_needs_redraw(window) {
                    drew = true;
                    let mut painter = MockPainter::new().retains_content(true);
                    inspector.app.draw(window, &mut painter, SIZE);
                    if window == inspector.window {
                        if let Some(n) = painted_count(&painter, max) {
                            on_screen = Some(n);
                        }
                    }
                }
            }
            if !drew && !matches!(wake, NextWake::Soon) {
                break;
            }
        }
        let shown = event_log_shown(&inspector);
        assert!(
            shown >= 80,
            "the Event Log absorbed the burst (shows {shown})"
        );
        assert_eq!(
            on_screen,
            Some(shown),
            "the status bar must show the same count as the Event Log once the \
             window settles (the owner's bar read ~80–90 while the log held 241)"
        );
    });
}

/// Drive the production redraw decision (the two-window event loop, which no
/// single-window harness door drives) until no window owes a frame; returns
/// the count the DevTools status bar last put on screen.
fn run_event_loop(
    inspector: &mut Inspector,
    mut on_screen: Option<usize>,
    max: usize,
) -> Option<usize> {
    for _ in 0..40 {
        let wake = inspector.app.about_to_wait();
        let mut drew = false;
        for window in [WindowId::MAIN, inspector.window] {
            if inspector.app.window_needs_redraw(window) {
                drew = true;
                let mut painter = MockPainter::new().retains_content(true);
                inspector.app.draw(window, &mut painter, SIZE);
                if window == inspector.window {
                    if let Some(n) = painted_count(&painter, max) {
                        on_screen = Some(n);
                    }
                }
            }
        }
        if !drew && !matches!(wake, NextWake::Soon) {
            break;
        }
    }
    on_screen
}

/// A click on the Event Log header's "Pointer motion" toggle changes what the
/// log shows without growing the ring, so no ring wake repaints the shell: the
/// count on screen must still follow (D-05 + D-11).
#[test]
fn the_status_count_on_screen_follows_the_pointer_motion_toggle() {
    crate::common::on_main(|| {
        let mut inspector = Inspector::new();
        inspector.with_root(|root| root.set_active_group(2));
        {
            let _origin =
                TraceOriginScope::enter(TraceOrigin::from_raw(WindowId::MAIN.raw().get()));
            let handle = openapp_devtools::current_subscriber_handle().expect("installed");
            for (i, kind) in ["mouse_enter", "mouse_down", "mouse_up", "mouse_leave"]
                .into_iter()
                .enumerate()
            {
                handle.lock().expect("ring").on_trace(Trace::Event {
                    name: "runtime::dispatch_event",
                    parent: None,
                    fields: &[
                        ("window_id", FieldValue::U64(WindowId::MAIN.raw().get())),
                        ("event_kind", FieldValue::Str(kind)),
                    ],
                    wall_time_ns: 1_000_000 * (i as u64 + 1),
                });
            }
        }
        inspector.paint(SIZE);
        let max = 200;
        let before = run_event_loop(&mut inspector, None, max);
        let hidden = event_log_shown(&inspector);
        assert_eq!(
            before,
            Some(hidden),
            "settled: the count matches the log (motion hidden)"
        );

        // Click the header toggle in the DevTools window.
        let toggle = {
            let runtime = inspector
                .app
                .runtime(inspector.window)
                .expect("inspector runtime");
            let arena = runtime.arena();
            let root = runtime.root().expect("root");
            let id = runtime
                .descendants(root)
                .into_iter()
                .find(|id| {
                    arena.get(*id).is_some_and(|w| {
                        w.type_name() == "Checkbox"
                            && runtime
                                .native_bounds_for_test(*id)
                                .is_some_and(|b| b.size.width > 0.0)
                    })
                })
                .expect("the Event Log header holds the Pointer motion toggle");
            let b = runtime.native_bounds_for_test(id).expect("placed toggle");
            openapp_geo::Point::new(b.origin.x + 8.0, b.origin.y + b.size.height / 2.0)
        };
        let _ = inspector.app.on_event(
            inspector.window,
            &openapp_platform::input_recipe::MouseDown::new(toggle).build(),
        );
        let _ = inspector.app.on_event(
            inspector.window,
            &openapp_platform::input_recipe::MouseUp::new(toggle).build(),
        );
        let after = run_event_loop(&mut inspector, before, max);
        let shown = event_log_shown(&inspector);
        assert!(
            shown > hidden,
            "the toggle shows the motion rows ({hidden} → {shown})"
        );
        assert_eq!(
            after,
            Some(shown),
            "the count on screen follows the toggle (it read {before:?} with \
             motion hidden; the log now shows {shown})"
        );
    });
}
