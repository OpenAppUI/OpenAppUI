//! **style-one-storage — a property and `.style(..)` are ONE declaration: the
//! later call wins, in both orders.**
//!
//! `.background(x)` and `.style(Style { background: Some(y), .. })` write the
//! same field of the widget's declared base, so whichever call comes LAST
//! wins (CSS same-layer order). Before the card they lived in two stores, and
//! the `.style(..)` base slot beat the property whatever the call order — for
//! a reset field (the fill) and, the other way round, for an inherited one
//! (the property beat `.style(..)`'s `font_size`).
//!
//! Plus the text-scale guard: a declared `font_size` scales exactly once under
//! the reading scale, whichever of the two paths declared it.
//!
//! TextField carries both axes today, so it is the probe. Pixels for the fill,
//! committed bounds for the font size (the field's height follows its line
//! box).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_layout::AlignItems;
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_style::{AccessibilityPreferences, Style, Styleable, Theme};
use openapp_text::EditHistory;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{column, spacer_of, text_field, Styled, TextFieldBuilder};

use crate::common::on_main;

const PROP: Color = Color::rgb(0xC0, 0x20, 0x20);
const BASE: Color = Color::rgb(0x20, 0xC0, 0x20);

type Field = TextFieldBuilder<EditHistory<openapp_text::GapBuffer>>;

fn field() -> Field {
    text_field(EditHistory::new(openapp_text::GapBuffer::new()))
}

fn prefs(text_scale: f32) -> AccessibilityPreferences {
    let mut prefs = AccessibilityPreferences::default();
    prefs.text_scale = text_scale;
    prefs
}

fn mount(build: fn() -> Box<dyn Widget>, text_scale: f32) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            column()
                .align(AlignItems::Start)
                .child(spacer_of(24.0))
                .child(openapp_widgets::row().child(spacer_of(24.0)).child(build())),
        )
    })
    .theme(Signal::new(Theme::light()))
    .accessibility_preferences(Signal::new(prefs(text_scale)));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 360.0,
            height: 200.0,
        };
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

/// The fill inside the field, clear of the border, the text and the ring.
fn fill(build: fn() -> Box<dyn Widget>) -> [u8; 3] {
    let mut h = mount(build, 1.0);
    let id = h.tab_order()[0];
    let r = h.widget_bounds(id).expect("field bounds");
    let (x, y) = (
        (r.origin.x + r.size.width - 12.0) as usize,
        (r.origin.y + r.size.height * 0.5) as usize,
    );
    let (w, _) = h.physical_size();
    let rgba = h.framebuffer_rgba();
    let o = (y * w as usize + x) * 4;
    [rgba[o], rgba[o + 1], rgba[o + 2]]
}

/// The field's committed height.
fn height(build: fn() -> Box<dyn Widget>, text_scale: f32) -> f32 {
    let h = mount(build, text_scale);
    let id = h.tab_order()[0];
    h.widget_bounds(id).expect("field bounds").size.height
}

fn rgb(c: Color) -> [u8; 3] {
    [c.r(), c.g(), c.b()]
}

fn bg(c: Color) -> Style {
    Style::default().with_background(c)
}

fn fs(size: f32) -> Style {
    Style::default().with_font_size(openapp_style::FontSize::Px(size))
}

fn boxed(f: Field) -> Box<dyn Widget> {
    Box::new(f.build())
}

#[test]
fn background_last_call_wins_in_both_orders() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        assert_eq!(
            fill(|| boxed(field().background(Paint::Solid(PROP)).style(bg(BASE)))),
            rgb(BASE),
            "`.background(p).style(bg(b))`: the later `.style(..)` wins"
        );
        assert_eq!(
            fill(|| boxed(field().style(bg(BASE)).background(Paint::Solid(PROP)))),
            rgb(PROP),
            "`.style(bg(b)).background(p)`: the later `.background(..)` wins — both \
             write the declared base's `background`"
        );
    });
}

#[test]
fn font_size_last_call_wins_in_both_orders() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let small = height(|| boxed(field().font_size(12.0)), 1.0);
        let large = height(|| boxed(field().font_size(30.0)), 1.0);
        assert!(
            large > small + 4.0,
            "harness control: the field's height follows its font size ({small} vs {large})"
        );
        assert_eq!(
            height(|| boxed(field().style(fs(12.0))), 1.0),
            small,
            "`.style(Style {{ font_size }})` and `.font_size(..)` declare the same field"
        );
        assert_eq!(
            height(|| boxed(field().style(fs(12.0)).font_size(30.0)), 1.0),
            large,
            "`.style(fs(12)).font_size(30)`: the later `.font_size(..)` wins"
        );
        assert_eq!(
            height(|| boxed(field().font_size(30.0).style(fs(12.0))), 1.0),
            small,
            "`.font_size(30).style(fs(12))`: the later `.style(..)` wins — both write \
             the declared base's `font_size`"
        );
    });
}

/// Guard for the one resolver: a declared `font_size` is scaled by the reading
/// scale exactly once, whichever path declared it.
#[test]
fn a_declared_font_size_scales_once_under_the_reading_scale() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let at_one = height(|| boxed(field().font_size(20.0)), 1.0);
        let property = height(|| boxed(field().font_size(20.0)), 1.5);
        let slot = height(|| boxed(field().style(fs(20.0))), 1.5);
        let pre_scaled = height(|| boxed(field().font_size(30.0)), 1.0);
        assert!(
            property > at_one + 4.0,
            "harness control: the reading scale grows the field ({at_one} vs {property})"
        );
        assert_eq!(
            property, slot,
            "`.font_size(20)` and `.style(fs(20))` under text_scale 1.5 lay out alike"
        );
        assert_eq!(
            property, pre_scaled,
            "20 px at text_scale 1.5 lays out like 30 px at 1.0 — scaled exactly once"
        );
    });
}
