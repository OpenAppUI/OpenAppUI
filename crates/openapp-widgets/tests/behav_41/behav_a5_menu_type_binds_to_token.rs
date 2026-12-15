//! **CARD A5 — the menu family's row type binds to a NAMED TYPE-SCALE TOKEN.**
//!
//! Review flaw #1 against G83 / the sub-theme rule (01e5d3267): the menu row's
//! `13/14` ratio was a widget-INTRINSIC constant — it moved a design decision
//! into widget code, so *the theme could no longer say menu rows are
//! body-sized*. A5 replaces the constant ratio with a read of
//! [`openapp_style::TypeScale::small`] carried on the cascade
//! ([`ComputedStyle::type_scale`]), so an app controls the menu row size by
//! editing a TOKEN — binding `small = body` in its `ThemeSpec` makes menu rows
//! render body-sized.
//!
//! This is the END-TO-END capability witness: it drives a real `Menu` paint
//! through the production `menu_chrome` resolution point and reads the recorded
//! label runs' intrinsic heights. The `MenuBar` band title (which shapes at the
//! cascaded body face, [`menu_chrome::menu_band_font_size`]) is the body-sized
//! REFERENCE the row is measured against — a relationship pin, never an absolute
//! pixel.
//!
//! # Why these arms are band-aid-immune
//!
//! - The `small = body ⇒ row == band` arm is RED against the retired constant
//!   ratio (which resolves the row at `body × 13/14 < body`), so a fix that
//!   forgets to read the token cannot pass it.
//! - The `small = 20 ⇒ row > body` arm proves the binding is CONTINUOUS — the
//!   row tracks the token's value, not a `small == body` special case — so a
//!   band-aid that hard-codes "if small equals body, return body" still fails.
//! - The default `row < band` arm (`13 < 14`) is the historic ramp; it is GREEN
//!   both before and after, so reverting the fix turns exactly the capability
//!   arms RED and leaves the invariant untouched (AP#18).

#![forbid(unsafe_code)]

use crate::common::{on_main, MockPainter, PaintCall};

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_style::{Theme, ThemeSpec, TypeScale};
use openapp_widgets::{Menu, MenuBar};

// ─── Harness ───────────────────────────────────────────────────────────

/// Paint `w` into a `MockPainter` under an explicit cascaded
/// [`ComputedStyle`] — the channel that now carries the resolved
/// [`TypeScale`] the menu row's type binds to. `app_theme` is a plain
/// `Theme::light()` (it governs row INK / fills, not the type size), so the
/// only variable across the arms below is the cascade the theme resolves to.
fn paint_under(
    w: Box<dyn openapp_widget::Widget>,
    bounds: Rect,
    cascade: openapp_widgets_testkit::PaintFixture,
) -> MockPainter {
    let mut painter = MockPainter::new();
    let mut runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
    runtime.subscribe_theme(openapp_signals::Signal::new(cascade.theme().clone()));
    runtime.set_theme(cascade.computed_style().clone());
    let (root, _) = runtime.insert_dyn_scoped(w);
    runtime.set_root(root);
    runtime.layout(bounds.size);
    openapp_widgets_testkit::paint_prepared_fixture(&mut runtime, &mut painter);
    painter
}

/// The tallest recorded paragraph intrinsic height — a single-line label's
/// painted extent, monotonic in the resolved font size.
fn tallest_label(mock: &MockPainter) -> f32 {
    mock.calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::DrawParagraph { intrinsic_size, .. } => Some(intrinsic_size.height),
            _ => None,
        })
        .fold(0.0_f32, f32::max)
}

/// The cascade an app `Theme` resolves to, with its `type_scale.small` set to
/// `small_face` — the exact channel `ThemeSpec::with_type_scale` + the runtime
/// theme→cascade edge (`ComputedStyle::from_theme`) produce in a live app.
fn cascade_with_small(small_face: f32) -> openapp_widgets_testkit::PaintFixture {
    let mut scale = TypeScale::baseline();
    scale.small = small_face;
    let themed = ThemeSpec::light().with_type_scale(scale).resolve();
    openapp_widgets_testkit::PaintFixture::new(&themed)
}

/// The body face the whole ramp is anchored to (`ThemeSpec::light`'s body).
fn body_face() -> f32 {
    Theme::light().type_scale.body
}

fn menu_bounds() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 260.0,
            height: 400.0,
        },
    }
}

fn bar_strip() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 600.0,
            height: 28.0,
        },
    }
}

/// One label-bearing menu row — the surface under test.
fn one_row_menu() -> Menu {
    Menu::new(vec![MenuItem::item("Duplicate Selection", None, "u48.fixture.crates.openapp-widgets.tests.behav_41.behav_a5_menu_type_binds_to_token.rs:112", openapp_signals::Event::new())])
}

/// A menu-bar whose title shapes at the cascaded BODY face — the body-sized
/// reference the row's type is measured against.
fn one_title_bar() -> MenuBar {
    MenuBar::new(MenuDef::new(
        "root",
        vec![MenuItem::submenu(MenuDef::new("File", vec![]))],
    ))
}

/// The menu ROW label height at `small_face`, and the menu-bar BAND title
/// height at the SAME cascade (the body-sized reference).
fn row_and_band(small_face: f32) -> (f32, f32) {
    let cascade = cascade_with_small(small_face);
    let row = tallest_label(&paint_under(
        Box::new(one_row_menu()),
        menu_bounds(),
        cascade.clone(),
    ));
    let band = tallest_label(&paint_under(
        Box::new(one_title_bar()),
        bar_strip(),
        cascade,
    ));
    (row, band)
}

// ─── The capability ────────────────────────────────────────────────────

/// **An app binds `type_scale.small = type_scale.body` and its menu rows
/// render body-sized** — the capability review flaw #1 said the intrinsic ratio
/// had lost.
///
/// RED before A5: the row resolves at `body × 13/14`, strictly SHORTER than the
/// band's body face, so the equality fails.
#[test]
fn binding_small_to_body_makes_menu_rows_body_sized() {
    on_main(|| {
        let body = body_face();
        let (row, band) = row_and_band(body);
        assert!(row > 0.0 && band > 0.0, "the fixtures must paint labels");
        assert_eq!(
            row, band,
            "with type_scale.small == type_scale.body the menu row must render at \
             the SAME body face as the menu-bar band (row {row}, band {band}) — \
             the theme can now say menu rows are body-sized"
        );
    });
}

/// **The default menu row is one ramp step UNDER body** — today's `13 < 14`
/// NSMenu ramp, preserved. GREEN both before and after A5 (the invariant the
/// AP#18 revert must leave standing).
#[test]
fn the_default_menu_row_is_smaller_than_the_body_band() {
    on_main(|| {
        // The default `small` face (`ThemeSpec::light`'s own small step).
        let (row, band) = row_and_band(Theme::light().type_scale.small);
        assert!(
            row < band,
            "the default menu row ({row}) must stay one ramp step under the body \
             band ({band}) — the historic NSMenu ramp"
        );
    });
}

/// **The binding is CONTINUOUS, not a `small == body` special case** — a larger
/// `small` token grows the row past the body band, so a hard-coded
/// "equal-to-body" band-aid cannot satisfy it.
///
/// RED before A5: the row ignores the token entirely and stays at the
/// constant-ratio `13`, so it never exceeds the body band.
#[test]
fn a_larger_small_token_grows_the_row_past_the_body_band() {
    on_main(|| {
        let body = body_face();
        let (row_at_body, band) = row_and_band(body);
        let (row_larger, _) = row_and_band(body + 6.0);
        assert!(
            row_larger > row_at_body,
            "a larger type_scale.small must grow the menu row continuously \
             ({row_at_body} -> {row_larger})"
        );
        assert!(
            row_larger > band,
            "a type_scale.small above body must render the row TALLER than the \
             body band ({row_larger} vs {band}) — the row tracks the token, not \
             a small==body special case"
        );
    });
}
