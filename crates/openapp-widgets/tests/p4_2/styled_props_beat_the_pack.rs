//! **One precedence for every declared property, inherited half included:
//! stock pack < declared base < live state overlay.**
//!
//! The ladder of the ONE resolver (`openapp_style::resolve_style_slots`,
//! card `style-one-storage`) is *cascade (only where nothing declares) < stock
//! pack < declared base (properties and `.style`, last call wins) < live state
//! overlays*. This arm pins the rung that used to be missing: a widget's own
//! INHERITED declaration (`color`, the typography) is part of the DECLARED
//! BASE, so it beats its pack — it does not sit in the cascade BELOW the pack.
//! The text family's pack sets `color: on_background` in its base, so while
//! the inherited half stayed in the cascade a field's own `.color(..)` never
//! reached its text (badge-chip-styled Q1, which folded it into the pack; this
//! card made the declaration ONE slot, so nothing needs folding).
//!
//! Real mounts (a `Runtime`, real layout, real paint) of the four text
//! editors: the ink read off a real Skia raster, the typography off the text's
//! paragraph key.
//!
//! AP#18: resolving the inherited half BELOW the pack again re-REDs the
//! `.color` rows.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::{TextTransform, Theme};
use openapp_widget::{Runtime, Styled as _, Widget};
use openapp_widgets::{
    column, rich_text_area_bound, rich_text_field_bound, text_area_bound, text_field_bound,
};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEW: Size = Size {
    width: 480.0,
    height: 240.0,
};
const MARK: Color = Color::rgb(0x12, 0x9A, 0x3C);
const TEXT: &str = "hello";

/// `(text, family, size_centipx, rgba)` of every paragraph the mount paints.
fn painted(build: &dyn Fn() -> Box<dyn Widget>) -> Vec<(String, String, u32, u32)> {
    openapp_text::install_default_text_model_registry_factory();
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    let mut rt = Runtime::new(WindowId::MAIN);
    rt.subscribe_theme(Signal::new(Theme::light()));
    let root = rt.scope_run(|| -> Box<dyn Widget> { Box::new(column().child(build())) });
    let (id, _) = rt.insert_dyn_scoped(root);
    rt.set_root(id);
    let mut out = Vec::new();
    for _ in 0..3 {
        SignalRuntime::flush();
        let mut p = MockPainter::new();
        rt.tick(&[], VIEW, &mut p as &mut dyn Painter);
        for r in &p.paragraph_records {
            if let Some(key) = r.cache_key.as_ref() {
                let (text, family, size, rgba) = key.paragraph_inputs_for_test();
                out.push((text.to_string(), family.to_string(), size, rgba));
            }
        }
    }
    out
}

type Editor = (&'static str, fn(Signal<String>) -> Box<dyn Widget>);

fn editors() -> Vec<Editor> {
    vec![
        ("TextField", |v| {
            Box::new(text_field_bound(v).color(MARK).build())
        }),
        ("TextArea", |v| {
            Box::new(text_area_bound(v).color(MARK).build())
        }),
        ("RichTextField", |v| {
            Box::new(rich_text_field_bound(v).color(MARK).build())
        }),
        ("RichTextArea", |v| {
            Box::new(rich_text_area_bound(v).color(MARK).build())
        }),
    ]
}

/// How many pixels of the mount's first frame (a real Skia raster) carry
/// `MARK`'s green — the text inked with it, anti-aliased or solid — and how
/// many are ink at all (clearly darker than the white page / field).
fn marked_pixels(build: &dyn Fn() -> Box<dyn Widget>) -> (usize, usize) {
    openapp_text::install_default_text_model_registry_factory();
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    let mut rt = Runtime::new(WindowId::MAIN);
    rt.subscribe_theme(Signal::new(Theme::light()));
    let root = rt.scope_run(|| -> Box<dyn Widget> { Box::new(column().child(build())) });
    let (id, _) = rt.insert_dyn_scoped(root);
    rt.set_root(id);
    SignalRuntime::flush();
    let (w, h) = (VIEW.width as i32, VIEW.height as i32);
    let info = skia_safe::ImageInfo::new_n32_premul((w, h), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    surface.canvas().clear(skia_safe::Color::WHITE);
    let mut painter = build_test_painter(surface);
    rt.tick(&[], VIEW, &mut painter as &mut dyn Painter);
    let mut surface = drain_test_painter(painter).expect("test-mode painter yields surface");
    let mut px = vec![0u8; (w * h * 4) as usize];
    assert!(surface.read_pixels(&info, &mut px, (w * 4) as usize, (0, 0)));
    let marked = px
        .chunks(4)
        .filter(|p| {
            let (r, g, b) = (i32::from(p[0]), i32::from(p[1]), i32::from(p[2]));
            g > r + 40 && g > b + 30
        })
        .count();
    let ink = px
        .chunks(4)
        .filter(|p| p[0].min(p[1]).min(p[2]) < 160)
        .count();
    (marked, ink)
}

/// A text editor's own `.color(..)` beats its pack's `on_background` ink.
#[test]
fn an_editors_own_color_beats_its_pack_ink() {
    on_main(|| {
        let mut offenders = Vec::new();
        for (name, build) in editors() {
            let (marked, ink) = marked_pixels(&|| build(Signal::new(TEXT.to_string())));
            if ink == 0 {
                offenders.push(format!("{name}: harness — nothing was painted"));
            } else if marked == 0 {
                offenders.push(format!(
                    "{name}: `.color({MARK:?})` did not reach its text — no pixel of it \
                     painted (the pack's base ink wins)"
                ));
            }
        }
        assert!(
            offenders.is_empty(),
            "stock pack < declared base < state overlay — a widget's own \
             inherited declaration must beat its pack's base:\n  {}",
            offenders.join("\n  ")
        );
    });
}

/// The other inherited properties reach the text by the same rule — read off
/// the paragraph key where the editor stamps one (the rich editors shape
/// their runs without a cache key; the stock packs set no typography in their
/// base, so nothing but the cascade competes there).
#[test]
fn an_editors_own_typography_reaches_its_text() {
    on_main(|| {
        let mut offenders = Vec::new();
        type Typo = (&'static str, fn(Signal<String>) -> Box<dyn Widget>);
        let cases: Vec<Typo> = vec![
            ("TextField", |v| {
                Box::new(
                    text_field_bound(v)
                        .font_size(21.0)
                        .font_family("Courier")
                        .text_transform(TextTransform::Uppercase)
                        .build(),
                )
            }),
            ("TextArea", |v| {
                Box::new(
                    text_area_bound(v)
                        .font_size(21.0)
                        .font_family("Courier")
                        .text_transform(TextTransform::Uppercase)
                        .build(),
                )
            }),
        ];
        for (name, build) in cases {
            let paints = painted(&|| build(Signal::new(TEXT.to_string())));
            let upper = TEXT.to_uppercase();
            match paints.iter().find(|(t, ..)| *t == upper) {
                None => offenders.push(format!(
                    "{name}: no {upper:?} painted (text_transform lost); painted {:?}",
                    paints.iter().map(|p| &p.0).collect::<Vec<_>>()
                )),
                Some((_, family, size, _)) => {
                    if family != "Courier" {
                        offenders.push(format!("{name}: font family {family:?}, not Courier"));
                    }
                    if *size != 2100 {
                        offenders.push(format!("{name}: font size {size} centipx, not 2100"));
                    }
                }
            }
        }
        assert!(
            offenders.is_empty(),
            "an editor's own typography must reach its text:\n  {}",
            offenders.join("\n  ")
        );
    });
}
