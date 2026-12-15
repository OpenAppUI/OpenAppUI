//! ===========================================================================
//! **An unsized `icon(..)` takes the resource's intrinsic size.**
//! ===========================================================================
//!
//! Card `icon-intent` (item A). Without a declared size the Icon widget measured
//! `(proposed width, 0)` and laid out at whatever the parent offered, so in a
//! `row()` it collapsed to nothing — `examples/reorder-sidebar` shipped a
//! sidebar with no visible icons. An unsized icon now measures at the SVG's
//! intrinsic size (its `width`/`height`, else its viewBox, in logical px) and
//! paints that box, fitted and centred when the layout hands it a different
//! one (a stretched cell, an explicit `Sizable` box) — never distorted.
//!
//! Observed through real pixels (`WidgetApp` → `HeadlessHarness`): the glyph
//! is a full-bleed 24×24 square in a sentinel ink, so its painted area in
//! logical px² is the observable.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::{Color, Icon as IconResource};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Sizable, Styled, Widget, WidgetApp};
use openapp_widgets::{column, container, icon, row, text};

use crate::common::on_main;

const WIN: Size = Size {
    width: 240.0,
    height: 160.0,
};

/// Sentinel ink the glyph inherits from its parent.
const X: Color = Color::rgb(0x12, 0xB4, 0x5A);

/// A monochrome 24×24 glyph that fills its whole box.
const GLYPH_24: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">
  <rect x="0" y="0" width="24" height="24" fill="currentColor"/>
</svg>"##;

fn glyph() -> IconResource {
    IconResource::template(GLYPH_24).expect("parse glyph fixture")
}

fn mount(build: impl FnOnce() -> Box<dyn Widget> + 'static) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new_once(move || WidgetApp::root(container().color(X).body(build())))
        .theme(Signal::new(Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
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
    h
}

/// Painted glyph area in LOGICAL px² (device pixels of the sentinel ink ÷ sf²).
fn ink_area(h: &mut HeadlessHarness<WidgetApp>) -> f32 {
    let sf = h.physical_size().0 as f32 / WIN.width;
    let n = h
        .framebuffer_rgba()
        .chunks_exact(4)
        .filter(|p| {
            p[0].abs_diff(X.r()) <= 2 && p[1].abs_diff(X.g()) <= 2 && p[2].abs_diff(X.b()) <= 2
        })
        .count();
    n as f32 / (sf * sf)
}

fn assert_area(h: &mut HeadlessHarness<WidgetApp>, side: f32, what: &str) {
    let area = ink_area(h);
    let want = side * side;
    assert!(
        (area - want).abs() <= want * 0.15,
        "{what}: expected a {side}×{side} glyph (~{want} px²), painted {area} px²"
    );
}

/// The reorder-sidebar shape: glyph + label in a row, no `.size`.
#[test]
fn unsized_icon_in_a_row_paints_at_intrinsic_size() {
    on_main(|| {
        // The label gets its own ink so only the glyph paints the sentinel.
        let label = || text("Home").color(Color::rgb(0x40, 0x40, 0x40));
        let mut h = mount(move || Box::new(row().child(icon(glyph())).child(label())));
        assert_area(&mut h, 24.0, "unsized icon in a row");
    });
}

/// A column stretches its children across its width; the glyph must not be
/// stretched with it.
#[test]
fn unsized_icon_in_a_stretched_cell_keeps_its_aspect() {
    on_main(|| {
        let mut h = mount(|| Box::new(column().width(200.0).child(icon(glyph()))));
        assert_area(&mut h, 24.0, "unsized icon in a 200-wide column");
    });
}

/// An explicit layout box (`Sizable`) scales the intrinsic glyph to fit it.
#[test]
fn unsized_icon_fits_an_explicit_layout_box() {
    on_main(|| {
        let mut h = mount(|| Box::new(row().child(icon(glyph()).width(48.0).height(48.0))));
        assert_area(&mut h, 48.0, "unsized icon given a 48×48 layout box");
    });
}

/// A declared size still wins over the intrinsic size. (Re-pointed by card
/// `icon-aspect-size`: `Icon::size(w, h)` is deleted — `Sizable` is the one
/// size API, and a single declared axis derives the other.)
#[test]
fn explicit_size_still_wins() {
    on_main(|| {
        let mut h = mount(|| Box::new(row().child(icon(glyph()).width(16.0))));
        assert_area(&mut h, 16.0, "icon with .width(16)");
    });
}
