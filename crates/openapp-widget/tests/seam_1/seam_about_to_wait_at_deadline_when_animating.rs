//! P3.5 — `WidgetApp::about_to_wait` returns `NextWake::At(deadline)`
//! when any per-window runtime has active animations.
//! Per ARCH §12.4 + INDEX:594-660 Decision 5.

#![forbid(unsafe_code)]

use std::time::{Duration, Instant};

use openapp_platform::{App, NextWake, WindowId};
use openapp_signals::Signal;
use openapp_widget::animation::{animated, set_reduce_motion_for_test, Easing};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

use openapp_test_worker::on_main;

// Minimal placeholder body — every WidgetApp needs a Widget body.
struct PlaceholderBody {
    _signal: Signal<i32>,
}

impl Renderable for PlaceholderBody {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for PlaceholderBody {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

#[test]
fn seam_about_to_wait_returns_idle_or_soon_when_no_animation_active() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let body = || {
            WidgetApp::root(PlaceholderBody {
                _signal: Signal::new(0_i32),
            })
        };
        let mut app = WidgetApp::new(body);
        // With no animation registered, about_to_wait must NOT
        // return `NextWake::At` — it should fall through to the
        // SA39 `Soon` (if some signal write is queued by prior
        // test plumbing on the shared singleton-thread SignalRuntime)
        // or `Idle` (the baseline). The load-bearing assertion is
        // that we don't fabricate a `NextWake::At` deadline when
        // no runtime is animating.
        // `Idle` / `Soon` are OK.
        assert!(
            app.about_to_wait().deadline().is_none(),
            "no active animation: about_to_wait must NOT return \
             NextWake::At — only the animation tick branch \
             produces At() deadlines"
        );
    });
}

#[test]
fn seam_about_to_wait_returns_at_when_runtime_animates() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let body = || {
            WidgetApp::root(PlaceholderBody {
                _signal: Signal::new(0_i32),
            })
        };
        let mut app = WidgetApp::new(body);
        // Install an Animated<f32> in the MAIN runtime's scope and
        // initiate.
        let main_runtime = app
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime registered by WidgetApp::new");
        let _a = main_runtime.scope_run(|| {
            let a = animated::<f32>(0.0, Duration::from_millis(200), Easing::Linear);
            a.animate_to(10.0);
            a
        });

        let t_before = Instant::now();
        let nw = app.about_to_wait();
        let t_after = Instant::now();

        match nw {
            NextWake::At(deadline) => {
                // The deadline should be roughly `now + FRAME_BUDGET`
                // (16_667us). Tolerate ±5ms slop on busy CI.
                let lower_bound = t_before + Duration::from_micros(16_000);
                let upper_bound = t_after + Duration::from_millis(25);
                assert!(deadline >= lower_bound, "deadline must be ≥ now + ~16ms");
                assert!(
                    deadline <= upper_bound,
                    "deadline must be ≤ now + ~25ms (ProMotion slop)"
                );
            }
            other => panic!(
                "expected NextWake::At(deadline) while animation active, got {:?}",
                other
            ),
        }
    });
}

#[test]
fn seam_about_to_wait_returns_idle_when_only_runtime_is_occluded() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let body = || {
            WidgetApp::root(PlaceholderBody {
                _signal: Signal::new(0_i32),
            })
        };
        let mut app = WidgetApp::new(body);
        let main_runtime = app
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime registered");
        let _a = main_runtime.scope_run(|| {
            let a = animated::<f32>(0.0, Duration::from_millis(200), Easing::Linear);
            a.animate_to(10.0);
            a
        });
        main_runtime.set_occluded(true);

        // Even though the runtime has an active Animated, occluded
        // short-circuits advance_animations to false; about_to_wait
        // therefore falls through to Idle (no SA39 pending signals).
        // `Idle` / `Soon` are either OK — Soon would be the SA39 fallback
        // if the signal dirty bit was set by something else.
        assert!(
            app.about_to_wait().deadline().is_none(),
            "occluded runtime must NOT produce NextWake::At — \
             we must not burn CPU on the wake schedule for a hidden window"
        );
    });
}
