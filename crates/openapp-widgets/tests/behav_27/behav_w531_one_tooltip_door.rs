//! **A tooltip has ONE door, and it is live** (card `w5-31`; the source census
//! is conf_8 `conf_w531_one_tooltip_door`).
//!
//! The show path reads one thing: the hovered node's tooltip capability.
//! `MountCtx::tooltip(text)` writes it from `mount`. These legs drive the REAL
//! path for every kind of declarer:
//! - `Button::tooltip`, `Avatar::tooltip` and a plain widget calling the door
//!   directly (so the door is widget-agnostic);
//! - an actual pointer move dispatched into the runtime;
//! - the window's mounted `TooltipOverlay` and its mount-owned deadline.
//!
//! The witness is the overlay's own published node: the bubble's AX node,
//! named by the text it paints, which exists only while the bubble shows.
//!
//! Every time below is the HARNESS clock (`ClockOwner` + `advance_intervals_at`
//! at an exact `Instant`), never the wall clock. The 299 / 300 ms straddle is
//! therefore exact, not a timing race.
//!
//! # DO NOT delete / `#[ignore]` / weaken.
#![forbid(unsafe_code)]

use std::{
    cell::RefCell,
    num::NonZeroU64,
    rc::Rc,
    time::{Duration, Instant},
};

use openapp_geo::{Point, Size};
use openapp_platform::{App, WindowConfig, WindowId};
use openapp_signals::Signal;
use openapp_widget::{
    MaybeSignal, OverlayOrigin, PaintCtx, Renderable, Sizable, Widget, WidgetApp,
};
use openapp_widgets::{Avatar, Button, TooltipOverlay};
use openapp_widgets_testkit::on_main;

const VIEW: Size = Size {
    width: 160.0,
    height: 80.0,
};

/// A plain widget with no tooltip builder of its own: it declares through the
/// door directly.
struct Plain(MaybeSignal<String>);
impl Renderable for Plain {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Plain {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 40.0,
            height: 40.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "W531Plain"
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.tooltip(self.0.clone());
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::LayoutStyle::default()
            .with_width(openapp_widget::Dimension::Px(40.0))
            .with_height(openapp_widget::Dimension::Px(40.0))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Declarer {
    Button,
    Avatar,
    Plain,
}

fn window(seed: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(seed).unwrap())
}

fn frame(app: &mut WidgetApp, window: WindowId) {
    app.draw(
        window,
        &mut openapp_paint::test_support::MockPainter::new(),
        VIEW,
    );
}

/// A real window whose body is ONE declarer with `text`, plus the window's
/// `TooltipOverlay` at `delay`.
fn mounted(
    window: WindowId,
    declarer: Declarer,
    text: MaybeSignal<String>,
    delay: Duration,
) -> WidgetApp {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let mut app = WidgetApp::new(|| WidgetApp::root(Button::new("unused primary")));
    // The declarer sits at the top-left of a window-filling container, so a
    // point past it leaves it.
    app.set_body(window, move || {
        let host = openapp_widgets::container()
            .width(VIEW.width)
            .height(VIEW.height);
        WidgetApp::root(match declarer {
            Declarer::Button => host.body(
                Button::new("Save")
                    .width(40.0)
                    .height(20.0)
                    .tooltip(text.clone()),
            ),
            Declarer::Avatar => {
                host.body(Avatar::new("Ada Lovelace").size(32.0).tooltip(text.clone()))
            }
            Declarer::Plain => host.body(Plain(text.clone())),
        })
    });
    app.window_created(
        window,
        &WindowConfig::default(),
        &openapp_platform::window::empty_window_handle_for_test_support(window),
    );
    frame(&mut app, window);
    let installed = Rc::new(RefCell::new(false));
    let ran = installed.clone();
    app.install_detached(window, OverlayOrigin::Window, move || {
        let mut overlay = TooltipOverlay::new();
        overlay.set_delay(delay);
        *ran.borrow_mut() = true;
        overlay
    });
    frame(&mut app, window);
    assert!(
        *installed.borrow(),
        "the overlay factory ran in the receiving runtime"
    );
    app
}

fn hover(app: &mut WidgetApp, window: WindowId, at: Point) {
    app.runtime_mut(window).unwrap().dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: at,
            modifiers: Default::default(),
        }
        .build(),
    );
    frame(app, window);
}

/// Fire the receiving runtime's timers at exactly `now` (harness clock) and paint.
fn at(
    app: &mut WidgetApp,
    window: WindowId,
    clock: &openapp_platform::clock_scope::ClockOwner,
    now: Instant,
) {
    clock.set(now);
    let _ = app.runtime(window).unwrap().advance_intervals_at(now);
    frame(app, window);
}

/// The shown bubbles' words: the overlay's published live-region node.
fn bubbles(app: &WidgetApp, window: WindowId) -> Vec<String> {
    app.runtime(window)
        .unwrap()
        .ax_hits()
        .into_iter()
        .filter(|hit| {
            hit.node.role == openapp_a11y::AxRole::Generic
                && hit.node.state.live_region == Some(openapp_a11y::AxLiveRegion::Polite)
        })
        .map(|hit| {
            hit.node
                .name
                .expect("a shown bubble carries its target's text")
        })
        .collect()
}

/// Inside every declarer (each sits at the container's top-left, ≥ 20 px).
fn inside() -> Point {
    Point::new(8.0, 8.0)
}
/// Past every declarer, inside the window.
fn outside() -> Point {
    Point::new(150.0, 75.0)
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=behavioural; mechanism=Button::tooltip, Avatar::tooltip and a plain widget's MountCtx::tooltip each feed the real show path: a dispatched MouseMove over the declarer, the window's mounted TooltipOverlay at a 300 ms dwell, timers fired on the HARNESS clock — no bubble at +299 ms, the bubble named by THAT declarer's text at +300 ms
#[test]
fn every_declarer_shows_its_own_text_after_the_overlays_dwell() {
    on_main(|| {
        let mut failures = Vec::new();
        for (seed, declarer, text) in [
            (531, Declarer::Button, "Save the draft"),
            (532, Declarer::Avatar, "Ada Lovelace, online"),
            (533, Declarer::Plain, "plain door"),
        ] {
            let t0 = Instant::now();
            let clock = openapp_platform::clock_scope::ClockOwner::new();
            clock.set(t0);
            let w = window(seed);
            let mut app = mounted(
                w,
                declarer,
                text.to_owned().into(),
                Duration::from_millis(300),
            );
            hover(&mut app, w, inside());
            if !bubbles(&app, w).is_empty() {
                failures.push(format!(
                    "{declarer:?}: a bubble on the hover frame, before the 300 ms dwell: {:?}",
                    bubbles(&app, w)
                ));
            }
            at(&mut app, w, &clock, t0 + Duration::from_millis(299));
            if !bubbles(&app, w).is_empty() {
                failures.push(format!(
                    "{declarer:?}: a bubble at +299 ms (< the 300 ms dwell): {:?}",
                    bubbles(&app, w)
                ));
            }
            at(&mut app, w, &clock, t0 + Duration::from_millis(300));
            let shown = bubbles(&app, w);
            if shown != [text] {
                failures.push(format!(
                    "{declarer:?}: at +300 ms the bubbles are {shown:?}, want [{text:?}]"
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-31] the one door does not reach the show path:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=behavioural; mechanism=the overlay's set_delay IS the one dwell the show path reads: a zero delay shows the declarer's bubble on the hover frame itself (Button and Avatar), with no timer fired
#[test]
fn a_zero_overlay_delay_shows_on_the_hover_frame() {
    on_main(|| {
        let mut failures = Vec::new();
        for (seed, declarer) in [(541, Declarer::Button), (542, Declarer::Avatar)] {
            let w = window(seed);
            let mut app = mounted(w, declarer, "now".to_owned().into(), Duration::ZERO);
            hover(&mut app, w, inside());
            let shown = bubbles(&app, w);
            if shown != ["now"] {
                failures.push(format!("{declarer:?}: with set_delay(0) the hover frame shows {shown:?}, want [\"now\"]"));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-31] the overlay's delay is not the dwell:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=behavioural; mechanism=a Signal-fed text declared through the door is FOLLOWED, not copied at mount: (a) set while the bubble shows → the shown bubble carries the new text; (b) set while no bubble shows → the next show carries the newer text; Button, Avatar and the plain declarer, 300 ms dwell on the harness clock
#[test]
fn a_signal_text_is_followed_not_copied_at_mount() {
    on_main(|| {
        let mut failures = Vec::new();
        for (seed, declarer) in [
            (551, Declarer::Button),
            (552, Declarer::Avatar),
            (553, Declarer::Plain),
        ] {
            let t0 = Instant::now();
            let clock = openapp_platform::clock_scope::ClockOwner::new();
            clock.set(t0);
            let w = window(seed);
            let text = Signal::new("first words".to_owned());
            let mut app = mounted(w, declarer, text.clone().into(), Duration::from_millis(300));
            hover(&mut app, w, inside());
            at(&mut app, w, &clock, t0 + Duration::from_millis(300));
            if bubbles(&app, w) != ["first words"] {
                failures.push(format!(
                    "{declarer:?}: the first show is {:?}",
                    bubbles(&app, w)
                ));
                continue;
            }
            // (a) while shown.
            text.set("second words".to_owned());
            frame(&mut app, w);
            let shown = bubbles(&app, w);
            if shown != ["second words"] {
                failures.push(format!("{declarer:?}: a text set while the bubble shows → {shown:?}, want [\"second words\"]"));
            }
            // (b) while hidden, before the next show.
            hover(&mut app, w, outside());
            if !bubbles(&app, w).is_empty() {
                failures.push(format!(
                    "{declarer:?}: the bubble survives leaving the declarer: {:?}",
                    bubbles(&app, w)
                ));
            }
            text.set("third words".to_owned());
            frame(&mut app, w);
            let t1 = t0 + Duration::from_millis(1000);
            clock.set(t1);
            hover(&mut app, w, inside());
            at(&mut app, w, &clock, t1 + Duration::from_millis(300));
            let shown = bubbles(&app, w);
            if shown != ["third words"] {
                failures.push(format!("{declarer:?}: the next show after a hidden set → {shown:?}, want [\"third words\"]"));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-31] a signal tooltip text is not followed:\n{}",
            failures.join("\n")
        );
    });
}
