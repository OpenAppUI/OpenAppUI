//! w4-05 supplemental placement readers: growing the check gutter moves only
//! the leading column, and a reused Menu resolves the current theme each paint.
//! Canonical image/alpha-mask coverage lives in conf_w405_glyph_artwork.
use crate::w405_glyph_capture::GlyphCapture;
use openapp_geo::{LayoutDirection, Size};
use openapp_platform::{Key, Modifiers, Shortcut};
use openapp_platform_services::{register_action, unregister_action, ActionDef, MenuItem};
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::Sizable;
use openapp_widgets::Menu;
use openapp_widgets_testkit::{on_main, paint_prepared_fixture, PaintFixture};

const BOUNDS: openapp_geo::space::Rect<openapp_geo::space::Committed> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(40.0, 32.0),
    size: Size {
        width: 480.0,
        height: 128.0,
    },
};
const COMMANDS: [&str; 2] = ["w405.gutter.checked", "w405.gutter.unchecked"];
#[derive(Clone, Copy, Debug)]
enum Route {
    Action,
    Command,
}
fn shortcut(key: &str) -> Shortcut {
    Shortcut::new(Modifiers::NONE, Key::Character(key.into()))
}
fn build(route: Route) -> Menu {
    let checked = Signal::new(true);
    let rows = match route {
        Route::Action => vec![
            MenuItem::item("Label", Some(shortcut("K")), "u48.fixture.crates.openapp-widgets.tests.conf_3.conf_w405_menu_gutter_placement.rs:23", openapp_signals::Event::new()).checked(checked),
            MenuItem::item("Label", Some(shortcut("L")), "u48.fixture.crates.openapp-widgets.tests.conf_3.conf_w405_menu_gutter_placement.rs:24", openapp_signals::Event::new()),
        ],
        Route::Command => {
            register_action(ActionDef::new(COMMANDS[0], "Label").shortcut(shortcut("K")).checked_when(checked));
            register_action(ActionDef::new(COMMANDS[1], "Label").shortcut(shortcut("L")));
            vec![MenuItem::command(COMMANDS[0]), MenuItem::command(COMMANDS[1])]
        }
    };
    Menu::new(rows).width(BOUNDS.size.width)
}
#[derive(Debug)]
struct Placement {
    labels: [f32; 2],
    shortcuts: [f32; 2],
    check_center: f32,
    font_centipx: [u32; 4],
}
fn paint(widget: &Menu, theme: &Theme, direction: LayoutDirection) -> Placement {
    let mut capture = GlyphCapture::new();
    paint_prepared_fixture(
        (
            widget,
            BOUNDS,
            &PaintFixture::new(theme).direction(direction),
        ),
        &mut capture,
    );
    let runs = capture.paragraph_records();
    assert_eq!(
        runs.len(),
        4,
        "two labels and their real shortcuts must paint"
    );
    let mut fonts = [0; 4];
    for (i, (run, expected)) in runs.iter().zip(["Label", "K", "Label", "L"]).enumerate() {
        let (text, _, font, _) = run
            .cache_key
            .as_ref()
            .expect("real paragraph identity")
            .paragraph_inputs_for_test();
        assert_eq!(
            text, expected,
            "Action and registered Command must reach the same row readers"
        );
        fonts[i] = font;
    }
    // The stroked tick supplies its actual path geometry; all gutter/shortcut
    // pins remain.
    assert!(capture.images.is_empty());
    let marks: Vec<_> = capture
        .calls
        .iter()
        .filter_map(|op| match op {
            openapp_paint::test_support::mock::PaintCall::StrokePath { path, .. } => path.bounds(),
            _ => None,
        })
        .collect();
    assert_eq!(marks.len(), 1, "only the checked row owns a check");
    let leading = |i: usize| match direction {
        LayoutDirection::Auto | LayoutDirection::Ltr => runs[i].origin.x - BOUNDS.origin.x,
        LayoutDirection::Rtl => {
            BOUNDS.origin.x + BOUNDS.size.width - runs[i].origin.x - runs[i].intrinsic_size.width
        }
    };
    let trailing = |i: usize| match direction {
        LayoutDirection::Auto | LayoutDirection::Ltr => {
            BOUNDS.origin.x + BOUNDS.size.width - runs[i].origin.x - runs[i].intrinsic_size.width
        }
        LayoutDirection::Rtl => runs[i].origin.x - BOUNDS.origin.x,
    };
    let mark = marks[0];
    let center = mark.origin.x + mark.size.width * 0.5;
    Placement {
        labels: [leading(0), leading(2)],
        shortcuts: [trailing(1), trailing(3)],
        check_center: if direction == LayoutDirection::Ltr {
            center - BOUNDS.origin.x
        } else {
            BOUNDS.origin.x + BOUNDS.size.width - center
        },
        font_centipx: fonts,
    }
}
fn close(actual: f32, expected: f32, label: &str) {
    assert!(
        (actual - expected).abs() < 0.01,
        "{label}: actual={actual}, expected={expected}"
    );
}

#[test]
fn menu_gutter_placement_reads_the_live_row_type_and_preserves_the_shortcut_edge() {
    on_main(|| {
        openapp_text::test_font::install_test_font();
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let _ = openapp_style::AccessibilityPreferences::signal();
        let stock = Theme::light();
        let mut large = stock.clone();
        for step in [
            &mut large.type_scale.caption,
            &mut large.type_scale.small,
            &mut large.type_scale.body,
            &mut large.type_scale.title,
            &mut large.type_scale.heading,
        ] {
            *step *= 1.5;
        }
        for route in [Route::Action, Route::Command] {
            // Reuse the exact widget across stock -> large -> stock; rebuilding
            // it would hide a stale resolved-gutter or row-type snapshot.
            let widget = build(route);
            let mut observations = Vec::new();
            for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
                observations.push((
                    direction,
                    paint(&widget, &stock, direction),
                    paint(&widget, &large, direction),
                    paint(&widget, &stock, direction),
                ));
            }
            if matches!(route, Route::Command) {
                for id in COMMANDS {
                    unregister_action(&id.into());
                }
            }
            for (direction, before, grown, restored) in observations {
                let label = format!("{route:?}/{direction:?}");
                assert_eq!(before.font_centipx, [1300; 4], "{label}: stock row type");
                assert_eq!(
                    grown.font_centipx, [1950; 4],
                    "{label}: current theme must reach labels and shortcuts"
                );
                assert_eq!(
                    restored.font_centipx, before.font_centipx,
                    "{label}: row type must restore"
                );
                let stock_padding = openapp_style::stock_literals::MENU_PANEL_BORDER_WIDTH + 12.0;
                close(before.labels[0], stock_padding + 14.0, "stock label column");
                close(
                    before.check_center,
                    stock_padding + 7.0,
                    "stock check center",
                );
                for frame in [&before, &grown, &restored] {
                    close(
                        frame.labels[0],
                        frame.labels[1],
                        "checked/unchecked share one label column",
                    );
                    assert!(
                        frame.check_center < frame.labels[0],
                        "{label}: check must stay in the leading gutter"
                    );
                    for edge in frame.shortcuts {
                        close(edge, stock_padding, "shortcut trailing padding");
                    }
                }
                let shift = grown.labels[0] - before.labels[0];
                assert!(
                    shift > 0.0,
                    "{label}: larger type must reserve more leading space"
                );
                close(
                    grown.check_center - before.check_center,
                    shift * 0.5,
                    "check remains centered in the growing gutter",
                );
                assert!(
                    grown.labels[0] - grown.check_center > before.labels[0] - before.check_center,
                    "{label}: larger type must increase check-to-label placement separation"
                );
                for i in 0..2 {
                    close(
                        restored.labels[i],
                        before.labels[i],
                        "stock label geometry restores on same widget",
                    );
                    close(
                        grown.shortcuts[i],
                        before.shortcuts[i],
                        "gutter growth does not move shortcut edge",
                    );
                }
                close(
                    restored.check_center,
                    before.check_center,
                    "stock check center restores on same widget",
                );
            }
        }
    });
}
