//! **a11y-airtight (overlay-live-region) — the visible tooltip ANNOUNCES.**
//!
//! An ordinary mounted tooltip has WidgetId-backed bounds and relations.
//! Its visible text must still be announced through its Polite live region. The tooltip node previously carried `AxState::default()`
//! (`live_region: None`) — VoiceOver conveyed nothing despite the bubble
//! painting the text. This witness pins that a VISIBLE tooltip node carries
//! `live_region == Some(AxLiveRegion::Polite)` (the same announcement path
//! `ToastQueue` uses), and that it survives translation into the real
//! `accesskit::Node` as `Live::Polite`.
//!
//! AP#18: reverting the ordinary Tooltip bubble's `state` back to
//! `AxState::default()` drops `live_region` to `None` → this re-REDs.

#![forbid(unsafe_code)]

#[path = "../support/mounted_tooltip_fixture.rs"]
mod tooltip_fixture;
use tooltip_fixture::MountedTooltipFixture;

use std::time::{Duration, Instant};

use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_a11y::AxLiveRegion;
use openapp_geo::{Point, Size};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};
const DELAY: Duration = Duration::from_millis(500);
const LONG: Duration = Duration::from_millis(900);

fn target() -> openapp_geo::space::Rect<openapp_geo::space::Local> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(100.0, 100.0),
        size: Size {
            width: 80.0,
            height: 24.0,
        },
    }
}

// MountedTooltipFixture installs these targets at the identity window root.
fn centre(r: openapp_geo::space::Rect<openapp_geo::space::Local>) -> Point {
    Point::new(
        r.origin.x + r.size.width * 0.5,
        r.origin.y + r.size.height * 0.5,
    )
}

/// Drive a hovered target past the dwell delay so the bubble is visible.
fn make_visible(overlay: &mut MountedTooltipFixture) {
    let t0 = Instant::now();
    overlay.advance(t0);
    overlay.hover(Some(centre(target())));
    overlay.advance(t0 + LONG);
}

#[test]
fn visible_tooltip_node_carries_polite_live_region() {
    on_main(|| {
        let mut overlay =
            MountedTooltipFixture::new(VIEWPORT, DELAY, vec![(target(), "Save changes")]);
        make_visible(&mut overlay);

        let nodes = overlay.nodes();
        assert_eq!(nodes.len(), 1, "the visible bubble publishes one a11y node");
        assert_eq!(
            nodes[0].state.live_region,
            Some(AxLiveRegion::Polite),
            "the visible tooltip node MUST carry a Polite live region — it is the \
             announcement route, so \
             without it VoiceOver announces nothing (AP#18: revert to \
             AxState::default() re-REDs)."
        );
    });
}

#[test]
fn tooltip_live_region_survives_translation_as_polite() {
    on_main(|| {
        let mut overlay =
            MountedTooltipFixture::new(VIEWPORT, DELAY, vec![(target(), "Save changes")]);
        make_visible(&mut overlay);
        let node = overlay
            .nodes()
            .into_iter()
            .next()
            .expect("visible bubble → one node");
        let ak = ax_node_to_accesskit(&node);
        assert_eq!(
            ak.live(),
            Some(accesskit::Live::Polite),
            "the tooltip's Polite live region must translate to \
             accesskit::Live::Polite so the macOS adapter announces the text."
        );
    });
}
