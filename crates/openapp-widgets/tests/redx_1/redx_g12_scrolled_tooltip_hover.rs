//! G12 scrolled Tooltip hover: the actual mounted Button's committed content
//! rect and screen rect differ by the scroll offset. Real runtime hover plus
//! deadline delivery must paint the bubble at the screen point and not at the
//! stale content point. No painter-time registration or direct presenter hook.
#![forbid(unsafe_code)]

use std::time::{Duration, Instant};

use openapp_geo::{Point, Size};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{OverlayOrigin, Runtime, Sizable, WidgetApp};
use openapp_widgets::{
    column, container, scroll_area, Button, Container, Dimension, ScrollController, TooltipOverlay,
};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, MockPainter};

// ── Geometry (the `redx_g12_scrolled_controls.rs` fixture shape). ────────
const VIEWPORT: Size = Size {
    width: 200.0,
    height: 300.0,
};

/// The scroll offset applied in the RED arms — far larger than the button's
/// height, so the on-screen band and the stale content-space band are
/// decisively disjoint.
const SCROLL_Y: f32 = 100.0;

// ── Dwell clock (the `behav_p64_tooltip_shows_after_hover_delay.rs` idiom:
//    deterministic `tick_at` advances well clear of the boundary). ───────
const TOOLTIP_DELAY: Duration = Duration::from_millis(500);
const LONG: Duration = Duration::from_millis(900); // >= delay → shown

fn filler(h: f32) -> Container {
    container()
        .width(Dimension::Px(VIEWPORT.width))
        .height(Dimension::Px(h))
}

// Own the public app while existing geometry assertions borrow its runtime.
struct MountedApp(WidgetApp);
impl std::ops::Deref for MountedApp {
    type Target = Runtime;
    fn deref(&self) -> &Runtime {
        self.0.runtime(WindowId::MAIN).unwrap()
    }
}
impl std::ops::DerefMut for MountedApp {
    fn deref_mut(&mut self) -> &mut Runtime {
        self.0.runtime_mut(WindowId::MAIN).unwrap()
    }
}
/// Geometry only; the first visible Tooltip frame is never warmed away.
fn pump(rt: &mut Runtime) {
    rt.layout(VIEWPORT);
}

/// The button's COMMITTED (offset-free, content-space) rect.
fn button_rect(rt: &Runtime) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    let mut found: Option<openapp_geo::space::Rect<openapp_geo::space::Committed>> = None;
    for (id, r) in rt.bounds_snapshot_for_test() {
        if rt.arena().get(id).map(|w| w.type_name()) == Some("Button") {
            assert!(
                found.is_none(),
                "fixture: expected exactly one Button in the tree; found a second at {r:?}"
            );
            found = Some(r);
        }
    }
    found.expect("fixture: the Button's committed bounds must be present in the snapshot")
}

/// Paint the full real tree. Its only paragraph strings are Button "Save"
/// (4 glyphs) and Tooltip "Save changes" (12 glyphs), so recorded glyph count
/// identifies bubble operations without directly invoking the presenter.
fn tooltip_paragraphs(rt: &mut Runtime) -> usize {
    rt.layout(VIEWPORT); // Settle newly visible geometry before the measured first paint.
    let mut painter = MockPainter::new();
    rt.paint(&mut painter);
    painter
        .paragraph_records
        .iter()
        .filter(|record| {
            record.glyph_count == "Save changes".chars().count() as u32
                && record.intrinsic_size.width > 0.0
                && record.intrinsic_size.height > 0.0
        })
        .count()
}

fn tooltip_fixture(_seed: u64) -> (MountedApp, ScrollController) {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    let controller = ScrollController::new();
    let observer = controller.clone();
    let app = {
        let detached_app = WidgetApp::new_once(move || {
            let content = column()
                .gap(0.0)
                .child(filler(100.0))
                .child(Button::new("Save").tooltip("Save changes"))
                .child(filler(400.0));
            WidgetApp::root(scroll_area(content).with_controller(controller))
        });
        let receiving_window = detached_app.primary_window();
        detached_app.with_detached(receiving_window, OverlayOrigin::Window, || {
            let mut overlay = TooltipOverlay::new();
            overlay.set_delay(TOOLTIP_DELAY);
            overlay
        })
    };
    let mut mounted = MountedApp(app);
    pump(&mut mounted);
    (mounted, observer)
}

fn bubble_after_dwell_at(rt: &mut Runtime, p: Point) -> usize {
    let t0 = Instant::now();
    let _clock = openapp_platform::clock_scope::ClockOwner::new();
    _clock.set(t0);
    rt.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: p,
            modifiers: Default::default(),
        }
        .build(),
    );
    rt.flush_signals();
    _clock.set(t0 + LONG);
    rt.advance_intervals_at(t0 + LONG);
    let n = tooltip_paragraphs(rt);
    rt.dispatch_event(&openapp_platform::UiEvent::MouseLeave);
    n
}

// ─────────────────────────────────────────────────────────────────────────
// CONTROL — GREEN at HEAD (and stays green): UN-scrolled, delta 0, so the
// committed rect the registration stores IS the on-screen rect. Proves the
// registration bridge + dwell machine + bubble observable are all sound, so
// the RED arms below isolate the scroll delta as the sole cause.
// ─────────────────────────────────────────────────────────────────────────
// SEAM-TEST-TAXONOMY: cell=tooltip×G12; kind=positive-control; mechanism=unscrolled-registration-hover-dwell-bubble
#[test]
fn control_unscrolled_hover_at_committed_rect_shows_bubble() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut rt, observer) = tooltip_fixture(0x671_210);
            assert_eq!(
                observer.offset_signal().get(),
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 0.0),
                "control fixture: the ScrollArea must be un-scrolled"
            );

            let br = button_rect(&rt);
            let centre = openapp_geo::space::Point::new(
                br.origin.x + br.size.width * 0.5,
                br.origin.y + br.size.height * 0.5,
            );
            assert!(
                bubble_after_dwell_at(&mut rt, centre) >= 1,
                "CONTROL: hovering the UN-scrolled button's centre past the dwell \
                 delay must paint the tooltip bubble (fixture sanity — if this \
                 fails the RED arms below are meaningless)"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// W8 — RED at HEAD: scrolled by SCROLL_Y, hover at the button's ON-SCREEN
// centre. The registration stored the offset-free committed rect, so the
// on-screen point (committed − SCROLL_Y) misses it and no bubble appears —
// the tooltip is unreachable at the place the user actually sees the button.
// Greens when the registration maps through the window mapping.
// ─────────────────────────────────────────────────────────────────────────
// SEAM-TEST-TAXONOMY: cell=tooltip×G12; kind=redx; mechanism=scrolled-registration-onscreen-hover-shows-bubble
#[test]
fn w8_scrolled_hover_at_onscreen_rect_shows_bubble() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut rt, observer) = tooltip_fixture(0x671_211);
            observer.scroll_to(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, SCROLL_Y),
            );
            let off = observer.offset_signal().get();
            assert!(
                (off.y - SCROLL_Y).abs() < 0.5,
                "W8 vacuity: scroll_to(y={SCROLL_Y}) must land; got {off:?}"
            );
            // Commit the scrolled geometry before resolving the real physical hit.
            pump(&mut rt);

            let br = button_rect(&rt);
            let on_screen = openapp_geo::space::Point::new(
                br.origin.x + br.size.width * 0.5,
                br.origin.y + br.size.height * 0.5 - off.y,
            );
            assert!(
                on_screen.y < br.origin.y,
                "W8 fixture: the on-screen centre ({on_screen:?}) must sit outside \
                 the committed band ({br:?}) so the offset-blind miss is non-vacuous"
            );
            assert!(
                bubble_after_dwell_at(&mut rt, on_screen) >= 1,
                "W8 (G12 tooltip side-channel): hovering the button where it IS ON \
                 SCREEN (committed centre − scroll offset {SCROLL_Y}) past the dwell \
                 delay must paint the tooltip bubble. Offset-blind HEAD registers \
                 the raw committed rect (button.rs ~2175), so the on-screen hover \
                 misses it and the bubble never appears — the fix maps the \
                 registration through PaintCtx::map_rect_to_window."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// W8b — RED at HEAD (the anti-band-aid twin): same scrolled fixture, hover at
// the STALE content-space centre — on screen that spot now shows the filler
// scrolled up into it, NOT the button. The bubble must NOT appear there.
// Offset-blind HEAD stores the committed rect, which CONTAINS this point, so
// the bubble wrongly shows. A fix that unconditionally shows (or never shows)
// the bubble cannot green W8 + W8b + CONTROL simultaneously.
// ─────────────────────────────────────────────────────────────────────────
// SEAM-TEST-TAXONOMY: cell=tooltip×G12; kind=redx; mechanism=scrolled-registration-stale-content-point-stays-hidden
#[test]
fn w8b_scrolled_hover_at_stale_content_point_stays_hidden() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut rt, observer) = tooltip_fixture(0x671_212);
            observer.scroll_to(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, SCROLL_Y),
            );
            let off = observer.offset_signal().get();
            assert!(
                (off.y - SCROLL_Y).abs() < 0.5,
                "W8b vacuity: scroll_to(y={SCROLL_Y}) must land; got {off:?}"
            );
            pump(&mut rt);

            let br = button_rect(&rt);
            let stale = openapp_geo::space::Point::new(
                br.origin.x + br.size.width * 0.5,
                br.origin.y + br.size.height * 0.5,
            );
            // Non-vacuity: the stale point is more than a button-height away
            // from the on-screen band, so window-mapped registration cannot
            // still contain it.
            assert!(
                off.y > br.size.height + 1.0,
                "W8b fixture: the scroll offset ({}) must exceed the button height \
                 ({}) so the stale and on-screen bands are disjoint",
                off.y,
                br.size.height
            );
            assert_eq!(
                bubble_after_dwell_at(&mut rt, stale),
                0,
                "W8b (G12 tooltip side-channel): hovering the button's STALE \
                 content-space centre (on screen: the filler scrolled into that \
                 spot) must NOT paint a tooltip bubble. Offset-blind HEAD's \
                 committed-rect registration contains this point, so the bubble \
                 wrongly appears over unrelated content."
            );
        });
    });
}
