//! **Card api-tuning-consts — the stock toolbar band is its row pitch.**
//!
//! `DEFAULT_TOOLBAR_HEIGHT` (a published 44 px constant) is gone. An undeclared
//! toolbar lays out at the row pitch of the cascade's `heading` step — the one
//! row rule of card `w3-24`, `round(heading × density.row)`: 24 × 1.8 → 43 px at
//! the stock ramps (one pixel under the retired literal), 24 × 2.0 → 48 px under
//! a comfortable density. A declared `bar_height` still wins. Each case is
//! dumped as a headless frame (`OPENAPP_DUMP_DIR/atc-toolbar-band/`).

#![forbid(unsafe_code)]

use crate::common;
use common::on_main;

use openapp_geo::{Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_style::{Density, ThemeSpec};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{button, column, toolbar, Toolbar};

const WINDOW: Size = Size {
    width: 480.0,
    height: 160.0,
};

fn bar() -> Toolbar {
    toolbar().child(button("Bold")).child(button("Italic"))
}

/// The one mounted toolbar's committed box.
fn toolbar_box(h: &HeadlessHarness<WidgetApp>) -> Rect {
    let rt = h
        .app()
        .runtime(h.window_id())
        .expect("the window's runtime");
    let ids = rt.find(openapp_platform::query::Query::type_name("Toolbar"));
    assert_eq!(ids.len(), 1, "one toolbar is mounted");
    rt.native_bounds_for_test(ids[0])
        .expect("the toolbar is laid out")
}

fn measured(tag: &str, root: impl FnOnce() -> Box<dyn Widget> + 'static) -> f32 {
    let mut h = common::mount(WINDOW, move || column().child(root()));
    let _ = h.tick();
    let height = toolbar_box(&h).size.height;
    common::dump::dump(&mut h, &format!("atc-toolbar-band/{tag}")).expect("frame evidence");
    height
}

#[test]
fn the_stock_toolbar_band_is_the_heading_row_pitch() {
    on_main(|| {
        let stock = measured("1-stock", || Box::new(bar()));
        assert_eq!(
            stock, 43.0,
            "round(24 × 1.8): the stock band (the retired constant was 44)"
        );
        assert_eq!(
            stock,
            Toolbar::stock_bar_height_for_test(),
            "the __test-support door reads the same rule"
        );

        let comfortable = measured("2-comfortable", || {
            Box::new(openapp_widgets::with_theme(
                ThemeSpec::light().with_density(Density::comfortable()),
                bar(),
            ))
        });
        assert_eq!(
            comfortable, 48.0,
            "round(24 × 2.0): the density moves the band"
        );

        let declared = measured("3-declared-56", || Box::new(bar().bar_height(56.0)));
        assert_eq!(
            declared, 56.0,
            "a declared bar_height wins over the row pitch"
        );
    });
}

/// Every committed rect of a widget whose type name is `child_type`.
fn rects_of(h: &HeadlessHarness<WidgetApp>, child_type: &str) -> Vec<Rect> {
    let rt = h
        .app()
        .runtime(h.window_id())
        .expect("the window's runtime");
    rt.find(openapp_platform::query::Query::type_name(child_type))
        .into_iter()
        .filter_map(|id| rt.native_bounds_for_test(id))
        .collect()
}

/// The band and the children of `child_type` it should contain, mounted alone.
fn band_and_children(
    root: impl FnOnce() -> Box<dyn Widget> + 'static,
    child_type: &str,
) -> (Rect, Vec<Rect>) {
    let mut h = common::mount(WINDOW, move || column().child(root()));
    let _ = h.tick();
    (toolbar_box(&h), rects_of(&h, child_type))
}

/// The height `child_type` lays out at OUTSIDE a toolbar (its natural height)
/// under the same theme wrapper.
fn natural_height(root: impl FnOnce() -> Box<dyn Widget> + 'static, child_type: &str) -> f32 {
    let mut h = common::mount(WINDOW, move || column().child(root()));
    let _ = h.tick();
    rects_of(&h, child_type)[0].size.height
}

fn assert_contained(case: &str, band: Rect, children: &[Rect], natural: f32) {
    assert!(!children.is_empty(), "{case}: the children are laid out");
    for child in children {
        assert!(
            (child.size.height - natural).abs() <= 0.5,
            "{case}: a child is {}px tall in the {}px band but {natural}px on its own — the band squashed it",
            child.size.height,
            band.size.height
        );
    }
    for child in children {
        let top = child.origin.y;
        let bottom = child.origin.y + child.size.height;
        assert!(
            top >= band.origin.y - 0.5 && bottom <= band.origin.y + band.size.height + 0.5,
            "{case}: a child {child:?} does not fit the {}px band {band:?} — default content must fit",
            band.size.height
        );
    }
}

/// **The default band fits its content.** The heading row pitch is a FLOOR: an
/// undeclared toolbar is at least as tall as its tallest child at that child's
/// natural height. A stock row (43 px band, 29 px buttons), a 60 px child, a
/// theme whose heading step is smaller than its body (the controls' type
/// outgrows the pitch), and a declared band shorter than its content all keep
/// every child at its natural height.
#[test]
fn the_default_band_fits_its_content() {
    on_main(|| {
        let natural = natural_height(|| Box::new(button("Bold")), "Button");
        let (band, kids) = band_and_children(|| Box::new(bar()), "Button");
        assert_contained("stock", band, &kids, natural);
        assert_eq!(
            band.size.height, 43.0,
            "the stock band is still the heading row pitch"
        );

        let (band, kids) = band_and_children(
            || {
                use openapp_widget::Sizable;
                Box::new(toolbar().child(openapp_widgets::container().width(40.0).height(60.0)))
            },
            "Container",
        );
        assert_contained("a 60px child", band, &kids, 60.0);

        fn small_heading() -> ThemeSpec {
            let base = openapp_style::TypeScale::baseline();
            ThemeSpec::light().with_type_scale(base.with_body(22.0).with_heading(14.0))
        }
        let natural = natural_height(
            || Box::new(openapp_widgets::with_theme(small_heading(), button("Bold"))),
            "Button",
        );
        let (band, kids) = band_and_children(
            || Box::new(openapp_widgets::with_theme(small_heading(), bar())),
            "Button",
        );
        assert!(
            natural > 25.0,
            "discriminator: the body-22 button ({natural}px) outgrows the heading-14 pitch (25px)"
        );
        assert_contained("heading 14 under body 22", band, &kids, natural);
        // Frame evidence for the grown band (looked at, not compared).
        let height = measured("4-small-heading-grows", || {
            Box::new(openapp_widgets::with_theme(small_heading(), bar()))
        });
        assert_eq!(
            height, band.size.height,
            "the dumped band is the measured one"
        );

        // A declared band shorter than its content still fits the content: the
        // toolbar's existing content floor (`Toolbar::content_floor`) holds for a
        // declared `bar_height` too, so no written size squashes a child.
        let natural = natural_height(|| Box::new(button("Bold")), "Button");
        let (band, kids) = band_and_children(|| Box::new(bar().bar_height(20.0)), "Button");
        assert!(
            band.size.height >= natural,
            "a 20px declared band still fits its {natural}px buttons"
        );
        assert_contained("declared 20 px", band, &kids, natural);
    });
}
