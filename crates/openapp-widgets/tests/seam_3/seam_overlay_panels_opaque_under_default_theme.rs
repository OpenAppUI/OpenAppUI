//! **Ship-gate — occluding overlay panels are OPAQUE under the default
//! (un-themed) cascade.** Op-stream witnesses for the sibling panels the
//! Menu opacity fix generalizes to.
//!
//! `ComboboxBody` / `DropdownBody` / `PaletteBody` each fill their popup
//! panel backdrop from the cascaded `ctx.app_theme().surface`. Like the Menu
//! dropdown (see `seam_menu_panel_opaque_under_default_theme`), that value
//! is `Paint::TRANSPARENT` (alpha 0) whenever the window's `ComputedStyle`
//! cell is still `root_default()` — the `.no_theme()` / `ThemeIntent::
//! Disabled` opt-out AND any unseeded-cascade context (a bare
//! `HeadlessHarness`, a raw `Runtime`, or a `FollowSystem` window before
//! its theme-signal effect flushes). A panel filled with a transparent
//! surface renders SEE-THROUGH and the content behind bleeds through.
//!
//! Each body now routes its backdrop through the shared
//! `crate::surface_fallback::opaque_surface_or_floor` guard, so under the
//! transparent `root_default` cascade the backdrop falls back to the
//! opaque surface floor (the mode's surface pole — #FFFFFF under the light default; card w3-04). These gates paint each
//! body under `ComputedStyle::root_default()` (via `paint_into_mock`, the
//! exact transparent state) and assert the full-bounds backdrop fill op is
//! an opaque `Paint::Solid`.
//!
//! # AP#18 revert-replay
//!
//! Revert any body's backdrop fill to the bare
//! `&ctx.app_theme().surface` read → the backdrop op is `Paint::Solid(Color(0))`
//! (alpha 0) under `root_default` and that body's assertion fires RED.
//! Restore the `opaque_surface_or_floor` guard → GREEN.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::Paint;
use openapp_signals::{Signal, SignalScope};
use openapp_widgets::{ComboboxBody, CommandPalette, DropdownBody};

use common::{on_main, paint_into_mock};

const BOUNDS: openapp_geo::space::Rect<openapp_geo::space::Committed> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 220.0,
        height: 160.0,
    },
};

/// True when `rect` covers ~the full `BOUNDS` (the panel backdrop fill,
/// distinct from inset rows / hairlines).
fn covers_full_bounds(rect: Rect) -> bool {
    (rect.origin.x - BOUNDS.origin.x).abs() < 1.0
        && (rect.origin.y - BOUNDS.origin.y).abs() < 1.0
        && (rect.size.width - BOUNDS.size.width).abs() < 1.0
        && (rect.size.height - BOUNDS.size.height).abs() < 1.0
}

/// Assert the first full-bounds backdrop fill op recorded by `mock` is an
/// opaque `Paint::Solid`.
fn assert_backdrop_opaque(mock: &MockPainter, name: &str) {
    let backdrop = mock.calls.iter().find_map(|c| match c {
        PaintCall::FillRect { rect, paint } | PaintCall::FillRrect { rect, paint, .. }
            if covers_full_bounds(*rect) =>
        {
            Some(paint.clone())
        }
        _ => None,
    });
    let paint = backdrop.unwrap_or_else(|| {
        panic!(
            "SHIP-GATE [{name}]: expected a full-bounds backdrop fill op ({:?}); \
             recorded calls: {:?}",
            BOUNDS, mock.calls
        )
    });
    match paint {
        Paint::Solid(c) => assert_eq!(
            c.a(),
            0xFF,
            "SHIP-GATE [{name}]: the occluding panel backdrop must be FULLY \
             OPAQUE (alpha 255) under the un-themed `root_default` cascade. \
             Got {c:?} — an alpha-0 fill means the body bare-read a \
             `Paint::TRANSPARENT` `ctx.app_theme().surface` with no \
             `opaque_surface_or_floor` guard (AP#18)."
        ),
        other => panic!(
            "SHIP-GATE [{name}]: the panel backdrop must be a `Paint::Solid` \
             opaque fill; got {other:?}."
        ),
    }
}

#[test]
fn combobox_dropdown_panel_backdrop_is_opaque() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut body =
                ComboboxBody::new_for_test(vec!["Apple".to_string(), "Banana".to_string()], 10);
            let mut owner = common::FixtureGeometry::default();
            owner.prepare(&mut body, BOUNDS);
            let mock = owner.paint_into_mock(&body);
            assert_backdrop_opaque(&mock, "combobox");
        });
    });
}

#[test]
fn dropdown_list_panel_backdrop_is_opaque() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected: Signal<String> = Signal::new("a".to_string());
            let mut body = DropdownBody::new_for_test(
                vec![
                    ("a".to_string(), "Apple".to_string()),
                    ("b".to_string(), "Banana".to_string()),
                ],
                selected,
            );
            let mut owner = common::FixtureGeometry::default();
            owner.prepare(&mut body, BOUNDS);
            let mock = owner.paint_into_mock(&body);
            assert_backdrop_opaque(&mock, "dropdown");
        });
    });
}

#[test]
fn command_palette_panel_backdrop_is_opaque() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // visible=true so PaletteBody::paint does not short-circuit
            // before the backdrop fill.
            let visible: Signal<bool> = Signal::new(true);
            let items: Signal<Vec<String>> = Signal::new(vec!["Apple".to_string()]);
            let palette = CommandPalette::<String>::new(visible).items(items);
            let mock = paint_into_mock(palette.body(), BOUNDS);
            assert_backdrop_opaque(&mock, "command_palette");
        });
    });
}
