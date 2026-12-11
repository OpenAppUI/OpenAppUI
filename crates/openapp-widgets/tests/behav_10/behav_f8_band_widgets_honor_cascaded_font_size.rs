//! **Card F8 — three band widgets must honor the cascaded `font_size` (and
//! `ColorWell` its declared width) instead of a private hardcoded constant.**
//!
//! `MenuButton`, `Combobox` and `ColorWell` each shaped their one text run at a
//! PRIVATE `const … = 14.0` (`menu_button.rs` `TRIGGER_FONT_SIZE`, `combobox.rs`
//! `INPUT_FONT_SIZE`, `color_picker.rs` `GLYPH_FONT_SIZE`), documented in so
//! many words as "never `computed.font_size`". A header band that sets its type
//! size to 16 (CoWriter's `BAND_FONT`) — whether through a `with_theme` scope
//! (which reaches `ctx.theme.font_size`) or a per-widget `.style(Style {
//! font_size: Some(16.0), .. })` slot (the shape the band actually uses) — was
//! simply discarded, so the four in-header menu titles and the font-name well
//! sat 2px under everything beside them. `ColorWell` additionally hardcoded its
//! BOX at `const SWATCH_WIDTH = 40.0`, OVERRIDING the caller's declared
//! `.width(28)`.
//!
//! The witnesses assert the USER-VISIBLE observables, mirroring the consumer's
//! ink-WIDTH oracle (`toolbar_controls_shipgate::menu_titles_shape_at_the_bands_own_type_size`):
//!
//! * the SHAPED text run (its recorded `Paragraph::intrinsic_size().width`)
//!   grows when the cascade type size grows — through BOTH the scope channel
//!   and the per-widget-slot channel;
//! * `MenuButton`'s intrinsic trigger BOX widens with the type size (it hugs its
//!   label), through both channels — so `band_box` (the AX bounds) is wide
//!   enough to contain the grown ink;
//! * `ColorWell` honors its declared `.width(28)` (yielding 28), with
//!   `SWATCH_WIDTH` demoted to the no-declared-width DEFAULT (still 40);
//! * the DEFAULT context (no scope, no slot, no declared width) is
//!   pixel-unchanged — the 14px shaping and the 40px swatch stay put.
//!
//! # AP#18 revert-replay
//!
//! Reverting each widget's `computed.font_size` thread back to the private
//! constant re-REDs the matching `grows_*` arm; reverting `ColorWell::layout`'s
//! declared-width read back to the bare `SWATCH_WIDTH` re-REDs
//! `color_well_honors_declared_width`.
//!
//! Run (single named target only):
//! ```text
//! cargo nextest run -p openapp-widgets --features __test-support \
//!   -E 'test(behav_f8_band_widgets_honor_cascaded_font_size)'
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{BoxConstraints, Size, WidgetId};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Painter, Paragraph};
use openapp_signals::{Signal, SignalScope};
use openapp_style::{Style, Styleable};
use openapp_text::LaidOutParagraph;
use openapp_widget::{Sizable, WidgetArena};
use openapp_widgets::{color_well, menu_button, Combobox};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ── Fixtures ──────────────────────────────────────────────────────────────

const DEFAULT_FONT: f32 = 14.0;
const BAND_FONT: f32 = 16.0;

fn menu_def(label: &str) -> openapp_platform_services::MenuDef {
    use openapp_platform_services::{MenuDef, MenuItem};
    MenuDef::new(label, vec![MenuItem::item("New", None, "u48.fixture.crates.openapp-widgets.tests.behav_10.behav_f8_band_widgets_honor_cascaded_font_size.rs:66", openapp_signals::Event::new())])
}

/// A `ComputedStyle` root with a specific cascaded `font_size` — the shape a
/// `with_theme` scope hands the widget's layout/paint (`ctx.theme`).
fn theme_at(font_size: f32) -> openapp_widgets_testkit::PaintFixture {
    openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light())
        .inherited(|t| t.font_size = font_size)
}

/// A `Style` slot carrying only a `font_size` override — the per-widget channel
/// (CoWriter's `header_menu_styles` base slot).
fn font_slot(font_size: f32) -> Style {
    Style::default().with_font_size(openapp_style::FontSize::Px(font_size))
}

/// The reference intrinsic ink width of `text` shaped at `font_size` — the SAME
/// `LaidOutParagraph` the widgets shape with, so the byte-identity arms can pin
/// the default context to the retired 14px constant exactly.
fn ref_ink_width(text: &str, font_size: f32) -> f32 {
    LaidOutParagraph::from_simple_string(
        text,
        font_size,
        Color::rgba(0, 0, 0, 255),
        openapp_geo::LayoutDirection::Ltr,
    )
    .intrinsic_size()
    .width
}

/// Lay `w` out under a loose constraint against `theme`, returning the box size.
fn layout_box<W: openapp_widget::Widget + 'static>(
    w: impl FnOnce() -> W,
    theme: &openapp_widgets_testkit::PaintFixture,
) -> Size {
    openapp_widgets_testkit::Solve::new(BoxConstraints {
        min: Size {
            width: 0.0,
            height: 0.0,
        },
        max: Size {
            width: 1000.0,
            height: 1000.0,
        },
    })
    .theme(theme.computed_style())
    .size(w)
}

/// Paint `w` through its REAL `Renderable::paint` against `theme` into a
/// recording `MockPainter`, and return the WIDEST recorded paragraph ink width
/// (the shaped text run — the label / input text / glyph).
fn widest_paragraph_ink(
    w: &dyn openapp_widget::Widget,
    theme: &openapp_widgets_testkit::PaintFixture,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> f32 {
    let mut painter = MockPainter::new();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    {
        let mut ctx = theme.clone().scale_factor(1.0).context(
            &mut painter as &mut dyn Painter,
            widget_id,
            &arena,
        );
        openapp_widgets_testkit::paint_node(&mut ctx, w, bounds);
    }
    painter
        .calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::DrawParagraph { intrinsic_size, .. } => Some(intrinsic_size.width),
            _ => None,
        })
        .fold(0.0_f32, f32::max)
}

/// Card `w3-33` — the Combobox's text is its trigger's own `TextField`, a
/// child the combobox's paint body does not draw: MOUNT `build` under a parent
/// declaring the cascaded `font` (the scope channel), paint the WHOLE tree and
/// return the widest recorded paragraph ink.
fn mounted_widest_paragraph_ink(
    font: f32,
    build: impl FnOnce() -> Box<dyn openapp_widget::Widget> + 'static,
) -> f32 {
    openapp_text::install_default_text_model_registry_factory();
    let mut rt = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
    rt.subscribe_theme(Signal::new(openapp_style::Theme::light()));
    let root = rt.scope_run(|| -> Box<dyn openapp_widget::Widget> {
        Box::new(
            openapp_widgets::container()
                .style(font_slot(font))
                .body(build()),
        )
    });
    let (id, _) = rt.insert_dyn_scoped(root);
    rt.set_root(id);
    rt.layout(Size {
        width: 400.0,
        height: 200.0,
    });
    let mut painter = MockPainter::new();
    rt.paint(&mut painter);
    painter
        .calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::DrawParagraph { intrinsic_size, .. } => Some(intrinsic_size.width),
            _ => None,
        })
        .fold(0.0_f32, f32::max)
}

fn bounds(w: f32, h: f32) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: w,
            height: h,
        },
    }
}

// ══ MenuButton ══════════════════════════════════════════════════════════════

/// A `with_theme` scope (font 16) widens the trigger's intrinsic BOX — it hugs
/// its label, so `band_box` grows to contain the 16px ink.
#[test]
fn menu_button_box_grows_with_scope_font_size() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mb = || menu_button(menu_def("Format"));
            let default = layout_box(mb, &theme_at(DEFAULT_FONT)).width;
            let scoped = layout_box(mb, &theme_at(BAND_FONT)).width;
            assert!(
                scoped > default + 1.0,
                "a font-16 scope must widen the trigger box past the font-14 \
                 default (scoped={scoped}, default={default})",
            );
        });
    });
}

/// A per-widget `.style(font_size: 16)` slot (the band's actual channel) widens
/// the intrinsic BOX even when the cascade root stays at 14 — the layout path
/// must resolve the slot, not just read `ctx.theme`.
#[test]
fn menu_button_box_grows_with_per_widget_slot() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let plain = || menu_button(menu_def("Format"));
            let styled = || menu_button(menu_def("Format")).style(font_slot(BAND_FONT));
            let default = layout_box(plain, &theme_at(DEFAULT_FONT)).width;
            let grown = layout_box(styled, &theme_at(DEFAULT_FONT)).width;
            assert!(
                grown > default + 1.0,
                "a per-widget `.style(font_size: 16)` slot must widen the box \
                 with the cascade root at 14 (styled={grown}, default={default})",
            );
        });
    });
}

/// The painted label run shapes at the cascaded size (scope channel).
#[test]
fn menu_button_label_ink_grows_with_scope_font_size() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mb = menu_button(menu_def("Format"));
            let b = bounds(200.0, 28.0);
            let at14 = widest_paragraph_ink(&mb, &theme_at(DEFAULT_FONT), b);
            let at16 = widest_paragraph_ink(&mb, &theme_at(BAND_FONT), b);
            assert!(
                at16 > at14 + 1.0,
                "the trigger label must shape at the scoped 16px face \
                 (at16={at16}, at14={at14})",
            );
        });
    });
}

/// The painted label run shapes at a per-widget slot size (slot channel).
#[test]
fn menu_button_label_ink_grows_with_per_widget_slot() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mb = menu_button(menu_def("Format")).style(font_slot(BAND_FONT));
            let plain = menu_button(menu_def("Format"));
            let b = bounds(200.0, 28.0);
            let styled = widest_paragraph_ink(&mb, &theme_at(DEFAULT_FONT), b);
            let default = widest_paragraph_ink(&plain, &theme_at(DEFAULT_FONT), b);
            assert!(
                styled > default + 1.0,
                "a per-widget `.style(font_size: 16)` slot must shape the label \
                 at 16 (styled={styled}, default={default})",
            );
        });
    });
}

/// DEFAULT context (no scope, no slot): box + label are the retired 14px
/// constant, byte-for-byte.
#[test]
fn menu_button_default_context_is_font_14() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mb_build = || menu_button(menu_def("Format"));
            let mb = mb_build();
            // The label ink equals a fresh font-14 shaping of "Format".
            let ink = widest_paragraph_ink(&mb, &theme_at(DEFAULT_FONT), bounds(200.0, 28.0));
            let want = ref_ink_width("Format", DEFAULT_FONT);
            assert!(
                (ink - want).abs() < 0.5,
                "default label ink {ink} must equal font-14 shaping {want}",
            );
            // The box hugs that same ink plus the fixed 8px horizontal padding
            // pair (16px). No leading icon → the box is `ink + 16`.
            let box_w = layout_box(mb_build, &theme_at(DEFAULT_FONT)).width;
            assert!(
                (box_w - (want + 16.0)).abs() < 0.5,
                "default box width {box_w} must be font-14 ink {want} + 16px pad",
            );
        });
    });
}

// ══ Combobox ════════════════════════════════════════════════════════════════

/// The input text run shapes at the cascaded size (scope channel — the built-in
/// chrome path).
#[test]
fn combobox_input_ink_grows_with_scope_font_size() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // w3-33: mounted — the text is the trigger field's paint.
            let cb = || -> Box<dyn openapp_widget::Widget> {
                Box::new(Combobox::<String>::new(Signal::new(
                    "Helvetica".to_string(),
                )))
            };
            let at14 = mounted_widest_paragraph_ink(DEFAULT_FONT, cb);
            let at16 = mounted_widest_paragraph_ink(BAND_FONT, cb);
            assert!(
                at16 > at14 + 1.0,
                "the input text must shape at the scoped 16px face \
                 (at16={at16}, at14={at14})",
            );
        });
    });
}

/// The input text run shapes at a per-widget slot size (styled-chrome path).
#[test]
fn combobox_input_ink_grows_with_per_widget_slot() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // w3-33: mounted — the slot's size reaches the trigger's field.
            let grown = mounted_widest_paragraph_ink(DEFAULT_FONT, || {
                Box::new(
                    Combobox::<String>::new(Signal::new("Helvetica".to_string()))
                        .style(font_slot(BAND_FONT)),
                )
            });
            let default = mounted_widest_paragraph_ink(DEFAULT_FONT, || {
                Box::new(Combobox::<String>::new(Signal::new(
                    "Helvetica".to_string(),
                )))
            });
            assert!(
                grown > default + 1.0,
                "a per-widget `.style(font_size: 16)` slot must shape the input \
                 text at 16 (styled={grown}, default={default})",
            );
        });
    });
}

/// DEFAULT context: the input text is the retired 14px constant.
#[test]
fn combobox_default_context_is_font_14() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // w3-33: mounted — the text is the trigger field's paint.
            let ink = mounted_widest_paragraph_ink(DEFAULT_FONT, || {
                Box::new(Combobox::<String>::new(Signal::new(
                    "Helvetica".to_string(),
                )))
            });
            let want = ref_ink_width("Helvetica", DEFAULT_FONT);
            assert!(
                (ink - want).abs() < 0.5,
                "default input ink {ink} must equal font-14 shaping {want}",
            );
        });
    });
}

// ══ ColorWell ═══════════════════════════════════════════════════════════════

/// The glyph run shapes at the cascaded size (ColorWell reads `ctx.theme`).
#[test]
fn color_well_glyph_ink_grows_with_scope_font_size() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let cw = color_well(Signal::new(Some(Color::rgba(0x33, 0x66, 0x99, 0xFF)))).glyph("A");
            let b = bounds(28.0, 28.0);
            let at14 = widest_paragraph_ink(&cw, &theme_at(DEFAULT_FONT), b);
            let at16 = widest_paragraph_ink(&cw, &theme_at(BAND_FONT), b);
            assert!(
                at16 > at14 + 0.5,
                "the well glyph must shape at the scoped 16px face \
                 (at16={at16}, at14={at14})",
            );
        });
    });
}

/// DEFAULT context: the glyph is the retired 14px constant.
#[test]
fn color_well_glyph_default_context_is_font_14() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let cw = color_well(Signal::new(Some(Color::rgba(0x33, 0x66, 0x99, 0xFF)))).glyph("A");
            let ink = widest_paragraph_ink(&cw, &theme_at(DEFAULT_FONT), bounds(28.0, 28.0));
            let want = ref_ink_width("A", DEFAULT_FONT);
            assert!(
                (ink - want).abs() < 0.5,
                "default glyph ink {ink} must equal font-14 shaping {want}",
            );
        });
    });
}

/// The declared `.width(28)` wins — `SWATCH_WIDTH` no longer overrides it.
#[test]
fn color_well_honors_declared_width() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let cw = || {
                color_well(Signal::new(Some(Color::rgba(0, 0, 0, 0xFF))))
                    .glyph("A")
                    .width(28.0)
            };
            let w = layout_box(cw, &theme_at(DEFAULT_FONT)).width;
            assert_eq!(
                w, 28.0,
                "a `.width(28)` ColorWell must lay out 28px wide, not the private \
                 SWATCH_WIDTH (got {w})",
            );
        });
    });
}

/// DEFAULT context: no declared width → the 40px `SWATCH_WIDTH` default holds.
#[test]
fn color_well_default_width_is_swatch_width() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let cw = || color_well(Signal::new(Some(Color::rgba(0, 0, 0, 0xFF)))).glyph("A");
            let w = layout_box(cw, &theme_at(DEFAULT_FONT)).width;
            assert_eq!(
                w, 40.0,
                "an un-sized ColorWell must keep the 40px SWATCH_WIDTH default (got {w})",
            );
        });
    });
}
