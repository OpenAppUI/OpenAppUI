//! Tooltip coverage through ordinary mounted widgets: exact dwell-gated
//! paint operations, anchor/clamp geometry, runtime node AX and close cleanup.
#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

#[path = "../support/mounted_tooltip_fixture.rs"]
mod tooltip_fixture;
use tooltip_fixture::MountedTooltipFixture;

use std::time::{Duration, Instant};

use openapp_geo::{Point, Rect, Size};
use openapp_platform::{App, WindowId};
use openapp_widget::{AxRole, OverlayOrigin, WidgetApp};
use openapp_widgets::{Button, TooltipOverlay};

use common::{on_main, PaintCall};

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};
const DELAY: Duration = Duration::from_millis(500);
const SHORT: Duration = Duration::from_millis(100); // < delay
const LONG: Duration = Duration::from_millis(900); //  >= delay

fn viewport_rect() -> Rect {
    Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: VIEWPORT,
    }
}

fn target_a() -> openapp_geo::space::Rect<openapp_geo::space::Local> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(100.0, 80.0),
        size: Size {
            width: 120.0,
            height: 32.0,
        },
    }
}

fn target_b() -> openapp_geo::space::Rect<openapp_geo::space::Local> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(400.0, 300.0),
        size: Size {
            width: 90.0,
            height: 28.0,
        },
    }
}

// Targets are mounted directly under the identity native root.
fn centre(r: openapp_geo::space::Rect<openapp_geo::space::Local>) -> Point {
    Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

/// The scene's target widgets paint nothing, so these are actual bubble ops
/// from the ordinary mounted tree, with no direct presenter paint invocation.
fn paint_ops(fixture: &mut MountedTooltipFixture) -> Vec<PaintCall> {
    fixture.paint_ops()
}

fn paragraph_count(ops: &[PaintCall]) -> usize {
    ops.iter()
        .filter(|c| matches!(c, PaintCall::DrawParagraph { .. }))
        .count()
}

fn fillrrect_count(ops: &[PaintCall]) -> usize {
    ops.iter()
        .filter(|c| matches!(c, PaintCall::FillRrect { .. }))
        .count()
}

/// Drive a hovered target past the delay so the bubble is visible.
fn make_visible(
    overlay: &mut MountedTooltipFixture,
    target: openapp_geo::space::Rect<openapp_geo::space::Local>,
) {
    let t0 = Instant::now();
    overlay.advance(t0);
    overlay.hover(Some(centre(target)));
    overlay.advance(t0 + LONG);
}

// MockPainter records pre-matrix arguments. This fixture's presenter mapping
// is a translation, so preserve the actual paragraph-to-background offset and
// use the ordinary live AX rectangle for assertions stated in window space.
fn visible_window_bubble(overlay: &MountedTooltipFixture) -> Rect {
    let runtime = overlay.app.runtime(overlay.app.primary_window()).unwrap();
    let mut hits = runtime.ax_hits().into_iter().filter(|hit| {
        hit.node.role == openapp_widget::AxRole::Generic
            && hit.node.state.live_region == Some(openapp_a11y::AxLiveRegion::Polite)
    });
    let hit = hits.next().expect("one real visible bubble");
    assert!(hits.next().is_none(), "the fixture owns exactly one bubble");
    assert!(
        hit.widget_id().is_some(),
        "the bubble uses an actual mounted WidgetId"
    );
    hit.bounds.expect("actual mapped window bounds")
}

// ─────────────────────────────────────────────────────────────────────
// REGION 1 — accessibility_nodes(): visible arm + hidden arm.
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=button-extras×L4; kind=behavioral; mechanism=tooltip-overlay-a11y-node-visible-vs-hidden
#[test]
fn a11y_node_published_only_while_bubble_visible_with_text() {
    on_main(|| {
        let mut overlay =
            MountedTooltipFixture::new(VIEWPORT, DELAY, vec![(target_a(), "Save changes")]);

        let t0 = Instant::now();
        overlay.advance(t0);
        overlay.hover(Some(centre(target_a())));

        // PRE-DELAY: dwell not elapsed → NO a11y node (the hidden arm).
        overlay.advance(t0 + SHORT);
        assert!(
            overlay.nodes().is_empty(),
            "before the dwell delay elapses the overlay must publish NO \
             accessibility node — a getter-free read of the same visibility \
             gate the paint body uses.",
        );

        // POST-DELAY: dwell elapsed → exactly ONE Generic node carrying
        // the tooltip text as its name.
        overlay.advance(t0 + LONG);
        let nodes = overlay.nodes();
        assert_eq!(
            nodes.len(),
            1,
            "once the bubble is visible the overlay must publish exactly one \
             transient a11y node (got {}).",
            nodes.len(),
        );
        let node = &nodes[0];
        assert_eq!(
            node.role,
            AxRole::Generic,
            "the tooltip a11y node uses the Generic role (no new AxRole variant).",
        );
        assert_eq!(
            node.name.as_deref(),
            Some("Save changes"),
            "the a11y node must carry the REGISTERED tooltip text as its name — \
             so VoiceOver announces the same text the bubble paints.",
        );
        assert_eq!(node.value, None, "the tooltip node has no value payload.");

        // HOVER-AWAY: the node disappears again (hidden arm, post-visible).
        overlay.hover(None);
        overlay.advance(t0 + LONG + LONG);
        assert!(
            overlay.nodes().is_empty(),
            "after the hover leaves, the transient a11y node must be retracted.",
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// REGION 2 — the bubble BACKGROUND fill + the text anchor geometry.
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=button-extras×L4; kind=behavioral; mechanism=tooltip-overlay-background-fill-and-text-anchor-geometry
#[test]
fn visible_bubble_paints_background_rrect_and_anchors_text_below_target() {
    on_main(|| {
        let mut overlay =
            MountedTooltipFixture::new(VIEWPORT, DELAY, vec![(target_a(), "Save changes")]);
        make_visible(&mut overlay, target_a());

        let ops = paint_ops(&mut overlay);
        assert!(
            fillrrect_count(&ops) >= 1,
            "a visible tooltip must paint its rounded-rect BACKGROUND chrome \
             (FillRrect) under the text — none was recorded.",
        );
        assert_eq!(
            paragraph_count(&ops),
            1,
            "a single registered visible tooltip paints exactly one text \
             paragraph.",
        );

        // The painted paragraph must sit BELOW the target in window space.
        // Preserve the actual text's offset within its painted background;
        // MockPainter itself does not apply the runtime's mapping matrix.
        let raw_para = ops
            .iter()
            .find_map(|c| c.paragraph_origin())
            .expect("a DrawParagraph op must be present");
        let raw_bg = ops
            .iter()
            .find_map(|c| c.rect())
            .expect("a FillRrect op must carry a rect");
        let bg = visible_window_bubble(&overlay);
        assert_eq!(
            bg.size, raw_bg.size,
            "this fixture's mapping is translation-only"
        );
        let para_origin = Point::new(
            bg.origin.x + (raw_para.x - raw_bg.origin.x),
            bg.origin.y + (raw_para.y - raw_bg.origin.y),
        );
        let target = target_a();
        let target_bottom = target.origin.y + target.size.height;
        assert!(
            para_origin.y >= target_bottom,
            "the tooltip text must be anchored BELOW the target's bottom edge \
             ({target_bottom}); got y = {}.",
            para_origin.y,
        );
        assert!(
            para_origin.x >= target.origin.x,
            "the tooltip text x ({}) must be at/after the target's left edge \
             ({}).",
            para_origin.x,
            target.origin.x,
        );

        // The background rrect must enclose the text origin (the bubble box
        // wraps the padded text).
        assert!(
            para_origin.x >= bg.origin.x
                && para_origin.y >= bg.origin.y
                && para_origin.x <= bg.origin.x + bg.size.width
                && para_origin.y <= bg.origin.y + bg.size.height,
            "the text origin {:?} must fall inside the bubble background rect {:?}.",
            para_origin,
            bg,
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// REGION 3 — re-hover to a DIFFERENT target RESETS the dwell.
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=button-extras×L4; kind=behavioral; mechanism=tooltip-overlay-switching-target-restarts-dwell-timer
#[test]
fn switching_to_a_different_target_restarts_the_dwell() {
    on_main(|| {
        let mut overlay = MountedTooltipFixture::new(
            VIEWPORT,
            DELAY,
            vec![(target_a(), "Tip A"), (target_b(), "Tip B")],
        );

        let t0 = Instant::now();
        overlay.advance(t0);

        // Dwell on A almost to the threshold (but NOT past it).
        overlay.hover(Some(centre(target_a())));
        overlay.advance(t0 + SHORT);

        // Move the hover to B. Because B is a DIFFERENT target, the dwell
        // must RESTART anchored to this instant — NOT inherit A's elapsed
        // SHORT. So an immediate paint shows nothing.
        overlay.hover(Some(centre(target_b())));
        let ops0 = paint_ops(&mut overlay);
        assert_eq!(
            paragraph_count(&ops0),
            0,
            "switching from target A to target B must RESTART the dwell — B's \
             timer has just started, so no bubble may paint yet (a stale \
             carry-over of A's elapsed time would wrongly show one).",
        );

        // Advancing only SHORT more from the switch is still < delay on B.
        overlay.advance(t0 + SHORT + SHORT);
        assert_eq!(
            paragraph_count(&paint_ops(&mut overlay)),
            0,
            "B's dwell ({SHORT:?} since the switch) is still below the delay.",
        );

        // Now advance B past its own full delay → B's bubble appears.
        overlay.advance(t0 + SHORT + LONG);
        let ops_b = paint_ops(&mut overlay);
        assert_eq!(
            paragraph_count(&ops_b),
            1,
            "once B's OWN dwell clears the delay, B's tooltip paints.",
        );
        // And the published a11y node now carries B's text, not A's.
        assert_eq!(
            overlay.nodes()[0].name.as_deref(),
            Some("Tip B"),
            "the visible tooltip after the switch is target B's.",
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// REGION 4 — re-hover the SAME target after an interruption does NOT
// inherit the prior dwell.
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=button-extras×L4; kind=behavioral; mechanism=tooltip-overlay-rehover-after-leave-rearms-from-scratch
#[test]
fn rehovering_same_target_after_leaving_rearms_from_scratch() {
    on_main(|| {
        let mut overlay = MountedTooltipFixture::new(VIEWPORT, DELAY, vec![(target_a(), "Tip A")]);

        let t0 = Instant::now();
        overlay.advance(t0);

        // Dwell partway, then LEAVE (resets the timer to None).
        overlay.hover(Some(centre(target_a())));
        overlay.advance(t0 + SHORT);
        overlay.hover(None);

        // Re-enter the SAME target. The dwell must re-arm from THIS instant,
        // not resume the partial dwell from before the leave.
        overlay.hover(Some(centre(target_a())));
        // Only SHORT has elapsed since re-entry → still hidden.
        overlay.advance(t0 + SHORT + SHORT);
        assert_eq!(
            paragraph_count(&paint_ops(&mut overlay)),
            0,
            "after leaving and re-entering, the dwell restarts — {SHORT:?} since \
             re-entry is below the delay, so no bubble (a resumed partial dwell \
             would wrongly show one).",
        );

        // A full fresh delay from re-entry shows it.
        overlay.advance(t0 + SHORT + LONG);
        assert_eq!(
            paragraph_count(&paint_ops(&mut overlay)),
            1,
            "a full fresh dwell after re-entry shows the bubble.",
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// REGION 5 — viewport clamp: a corner target clamps the bubble inside.
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=button-extras×L4; kind=behavioral; mechanism=tooltip-overlay-bubble-clamped-inside-viewport
#[test]
fn bubble_is_clamped_fully_inside_the_viewport() {
    on_main(|| {
        // A target jammed into the bottom-right corner: the natural anchor
        // (below + right of the target) would put the bubble off-screen, so
        // the clamp branches (`max_x` / `max_y`) must pull it back inside.
        let corner = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(VIEWPORT.width - 30.0, VIEWPORT.height - 20.0),
            size: Size {
                width: 30.0,
                height: 20.0,
            },
        };
        let mut overlay = MountedTooltipFixture::new(
            VIEWPORT,
            DELAY,
            vec![(corner, "A fairly long tooltip label")],
        );
        make_visible(&mut overlay, corner);

        let ops = paint_ops(&mut overlay);
        assert_eq!(paragraph_count(&ops), 1, "the corner tooltip is visible");

        let raw_bg = ops
            .iter()
            .find_map(|c| c.rect())
            .expect("a FillRrect bubble background");
        let bg = visible_window_bubble(&overlay);
        assert_eq!(
            bg.size, raw_bg.size,
            "real painted surface size is preserved by this translation"
        );
        let vp = viewport_rect();
        assert!(
            bg.origin.x >= vp.origin.x
                && bg.origin.y >= vp.origin.y
                && bg.origin.x + bg.size.width <= vp.origin.x + vp.size.width + 0.01
                && bg.origin.y + bg.size.height <= vp.origin.y + vp.size.height + 0.01,
            "the clamped bubble {:?} must lie ENTIRELY inside the viewport {:?} \
             (the max_x/max_y clamp branches).",
            bg,
            vp,
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// REGION 6 — empty registered text paints NOTHING even when visible.
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=button-extras×L4; kind=behavioral; mechanism=tooltip-overlay-empty-text-early-return
#[test]
fn empty_text_target_paints_no_bubble_even_when_dwell_elapsed() {
    on_main(|| {
        let mut overlay = MountedTooltipFixture::new(VIEWPORT, DELAY, vec![(target_a(), "")]); // empty text
        make_visible(&mut overlay, target_a());

        let ops = paint_ops(&mut overlay);
        assert_eq!(
            paragraph_count(&ops),
            0,
            "an empty-text tooltip must paint NO paragraph even after the dwell \
             elapses (the `text.is_empty()` early return).",
        );
        assert_eq!(
            fillrrect_count(&ops),
            0,
            "an empty-text tooltip must paint NO background chrome either — the \
             early return precedes the fill.",
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// REGION 7 — delay() getter + Default::default().
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=button-extras×L4; kind=behavioral; mechanism=tooltip-overlay-delay-getter-and-default-ctor
#[test]
fn delay_getter_reflects_set_delay_and_default_is_500ms() {
    on_main(|| {
        // Default::default() == new(): default delay is the conventional 500ms.
        let def = TooltipOverlay::default();
        assert_eq!(
            def.delay(),
            Duration::from_millis(500),
            "a default overlay's delay() must report the conventional 500ms.",
        );

        // set_delay round-trips through the getter.
        let mut overlay = MountedTooltipFixture::new(VIEWPORT, DELAY, vec![(target_a(), "Tip")]);
        let custom = Duration::from_millis(750);
        overlay.handle.set_delay(custom);
        assert_eq!(
            overlay.handle.delay(),
            custom,
            "delay() must report the value set via set_delay().",
        );

        // And the getter value is the gate the paint body actually honors:
        // with a 750ms delay, a 600ms dwell stays hidden.
        let t0 = Instant::now();
        overlay.advance(t0);
        overlay.hover(Some(centre(target_a())));
        overlay.advance(t0 + Duration::from_millis(600));
        assert_eq!(
            paragraph_count(&paint_ops(&mut overlay)),
            0,
            "a 600ms dwell against a 750ms delay must stay hidden (the getter's \
             value is the real gate).",
        );
        overlay.advance(t0 + Duration::from_millis(800));
        assert_eq!(
            paragraph_count(&paint_ops(&mut overlay)),
            1,
            "an 800ms dwell against a 750ms delay shows the bubble.",
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// REGION 8 — the install + register_with_thread_local TLS bridge, driven
// through the REAL Button::tooltip paint path (button.rs:1832).
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=button-extras×L4; kind=behavioral; mechanism=tooltip-overlay-install-tls-register-via-button-paint
#[test]
fn button_publishes_to_its_runtime_before_paint() {
    on_main(|| {
        let mut app = {
            let detached_app =
                WidgetApp::new(|| WidgetApp::root(Button::new("Hello").tooltip("Click me")));
            let receiving_window = detached_app.primary_window();
            detached_app.with_detached(receiving_window, OverlayOrigin::Window, || {
                let mut tooltip = TooltipOverlay::new();
                tooltip.set_delay(Duration::ZERO);
                tooltip
            })
        };
        let rt = app.runtime_mut(WindowId::MAIN).unwrap();
        rt.layout(Size {
            width: 160.,
            height: 80.,
        });
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(5., 5.),
                modifiers: Default::default(),
            }
            .build(),
        );
        rt.flush_signals();
        rt.layout(Size {
            width: 160.,
            height: 80.,
        });
        let nodes: Vec<_> = rt
            .ax_hits()
            .into_iter()
            .map(|hit| hit.node)
            .filter(|node| node.state.live_region == Some(openapp_a11y::AxLiveRegion::Polite))
            .collect();
        assert_eq!(nodes[0].name.as_deref(), Some("Click me"));
        assert!(app.on_window_close(WindowId::MAIN));
        assert!(app.ax_hits(WindowId::MAIN).unwrap_or_default().is_empty());
    });
}

// ─────────────────────────────────────────────────────────────────────
// REGION 7b — the one tooltip dwell is `TooltipOverlay::set_delay` (behav_27
// `behav_w531_one_tooltip_door`).
// ─────────────────────────────────────────────────────────────────────
