//! **w6-05a — the Event Log's scrolled rows stay inside its card.**
//!
//! The pane paints a rounded, bordered card inset from its bounds; its rows
//! are the item host's (w6-05a), and a hovered row paints a band across the
//! row. The rows' region — the ScrollArea that clips them — must lie inside
//! the card's border and clear of its rounded bottom corners, so no band ever
//! crosses the card. Measured on sniff 48e0cc483 + the w6-05a build before
//! this fix: the ScrollArea spanned the pane's full width, 5 px past the card
//! on each side, and a hovered row's band ran over the border.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_devtools::{install_devtools_with, pane_card_for_test, DevToolsConfig, EventLogPane};
use openapp_geo::{Point, Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, Modifiers, WindowConfig, WindowId};
use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::Theme;
use openapp_widget::{WidgetApp, WidgetId};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEWPORT: Size = Size {
    width: 600.0,
    height: 400.0,
};

fn node(h: &HeadlessHarness<WidgetApp>, name: &str) -> (WidgetId, Rect) {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let root = rt.root().expect("root");
    let id = rt
        .descendants(root)
        .into_iter()
        .find(|id| {
            rt.arena().get(*id).is_some_and(|w| {
                w.type_name().rsplit("::").next() == Some(name)
                    || w.type_name().ends_with(&format!("::{name}"))
            })
        })
        .unwrap_or_else(|| panic!("{name} is mounted"));
    (id, h.widget_bounds(id).expect("committed rect"))
}

/// The bounding box (logical, scale 1) of the pixels that differ between two
/// frames by more than an AA tolerance.
fn diff_bbox(a: &[u8], b: &[u8], width: u32) -> Option<Rect> {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0u32, 0u32);
    for (i, (pa, pb)) in a.chunks_exact(4).zip(b.chunks_exact(4)).enumerate() {
        if pa.iter().zip(pb).any(|(p, q)| p.abs_diff(*q) > 8) {
            let (x, y) = (i as u32 % width, i as u32 / width);
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
    }
    (x0 != u32::MAX).then(|| {
        Rect::new(
            x0 as f32,
            y0 as f32,
            (x1 - x0 + 1) as f32,
            (y1 - y0 + 1) as f32,
        )
    })
}

fn inside(inner: Rect, outer: Rect) -> bool {
    inner.origin.x >= outer.origin.x
        && inner.origin.y >= outer.origin.y
        && inner.origin.x + inner.size.width <= outer.origin.x + outer.size.width
        && inner.origin.y + inner.size.height <= outer.origin.y + outer.size.height
}

/// The failures of the card invariant for one host look (see the tests).
fn rows_inside_card_failures(dark: bool) -> Vec<String> {
    let mut failures = Vec::new();
    let _ = install_devtools_with(DevToolsConfig::default());
    let _observer = openapp_trace::DevToolsScopeGuard::new();
    let _theme = force_system_theme_for_test(if dark { Theme::dark() } else { Theme::light() });
    let pane = openapp_widget::build_arena::paint_build(|| {
        let mut pane = EventLogPane::new();
        for i in 0..40 {
            pane.push_row(format!("event {i}"));
        }
        pane
    });
    // w5-117: the pane is mounted the way the tool is — through the door that
    // carries its instrument palette — in a plain window whose theme follows
    // the (light or dark) host. Like DevToolsRoot's band, the window ASSIGNS
    // the pane its box: the pane only fills the box it is given and has no
    // size of its own, so a container that sizes it from its content (a
    // `stack()`) leaves it at whatever its children measured before they
    // were placed — 671 px in this 600 px window on the first frames, and
    // 0 px once a scoped layout pass re-solves it with them placed.
    let mut app = WidgetApp::new_once(move || {
        WidgetApp::root(openapp_devtools::with_instrument_palette(pane))
    });
    let handle = empty_window_handle_for_test_support(WindowId::MAIN);
    app.window_created(
        WindowId::MAIN,
        &WindowConfig::default().title("w605a-card"),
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
    assert_eq!(
        h.app()
            .runtime(WindowId::MAIN)
            .expect("MAIN")
            .app_theme_for_test()
            .is_dark(),
        dark,
        "precondition: the window's theme is the host's (dark host = {dark})"
    );
    let look = if dark { "dark" } else { "light" };
    let (_, pane_rect) = node(&h, "EventLogPane");
    let (area, rows) = node(&h, "ScrollArea");
    // The log has more rows than fit: the scroll viewport's declared content
    // is taller than its viewport. The virtualized list is laid out at its
    // viewport and DECLARES its extent (measured at the reconcile: list 292 =
    // rows 292, and a wheel still moves the area's offset 0 → 300, so the log
    // scrolls).
    let (content, viewport) = {
        let rt = h.app().runtime(WindowId::MAIN).expect("MAIN");
        (
            rt.scroll_viewport_content_for_test(area)
                .expect("the area declares its content"),
            rt.scroll_viewport_viewport_for_test(area)
                .expect("the area declares its viewport"),
        )
    };
    assert!(
        content.height > viewport.height,
        "precondition ({look}): the log has more rows than fit"
    );
    let (card, radius, stroke) = pane_card_for_test(pane_rect);
    let half = stroke * 0.5;
    let clear = Rect::new(
        card.origin.x + half,
        card.origin.y + half,
        card.size.width - stroke,
        card.size.height - radius - half,
    );
    if !inside(rows, clear) {
        failures.push(format!("{look} host: the rows region {rows:?} is not inside the card's clear inner rect {clear:?}"));
    }
    // The pointer rests over a MIDDLE row (the pane's own hover look is the
    // same over any row), then moves onto the first and onto the last visible
    // row: the frames differ by the two rows' bands, and both must lie inside
    // the card.
    let x = rows.origin.x + rows.size.width * 0.5;
    let rest_at = Point::new(x, rows.origin.y + rows.size.height * 0.5);
    for (which, y) in [
        ("first", rows.origin.y + 4.0),
        ("last visible", rows.origin.y + rows.size.height - 3.0),
    ] {
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = rest_at;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        let rest = h.framebuffer_rgba();
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(x, y);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        let lit = h.framebuffer_rgba();
        let (w, _) = h.physical_size();
        let failure = match diff_bbox(&rest, &lit, w) {
            None => Some(format!(
                "{look} host: a hovered Event Log row changed no pixel — the row wash resolves from the host's theme, the card is the instrument palette's"
            )),
            Some(bands) if !inside(bands, clear) => Some(format!(
                "{look} host: the {which} row's and the middle row's hover bands {bands:?} cross the card (clear inner rect {clear:?})"
            )),
            Some(_) => None,
        };
        if let Some(failure) = failure.filter(|f| !failures.contains(f)) {
            failures.push(failure);
        }
    }
    failures
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L8; kind=mechanism-witness; mechanism=in a DARK host the Event Log's rows region (the ScrollArea that clips them) lies inside its card — within the widest border stroke's inner edge on both sides and the corner radius above the card's bottom — and the bands a hover paints on the FIRST and on the LAST visible row lie inside it; precondition: the log has more rows than fit, and each hover changed pixels
#[test]
fn in_a_dark_host_the_event_logs_rows_and_a_hovered_band_stay_inside_its_card() {
    on_main(|| {
        let failures = rows_inside_card_failures(true);
        assert!(
            failures.is_empty(),
            "[w6-05a] the Event Log's rows stay inside its card:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L8; kind=mechanism-witness; mechanism=the same invariant in a LIGHT host; RED today (closer w5-117, registered): DevTools paints its fixed dark instrument palette whatever the host theme, while the row wash resolves from the host's LIGHT theme and vanishes on the dark card
#[test]
fn in_a_light_host_the_event_logs_rows_and_a_hovered_band_stay_inside_its_card() {
    on_main(|| {
        let failures = rows_inside_card_failures(false);
        assert!(
            failures.is_empty(),
            "[w6-05a] the Event Log's rows stay inside its card:\n{}",
            failures.join("\n")
        );
    });
}
