//! The editors' ink parts paint: an `EditorInkStyle` selection on every
//! text-family editor, CodeArea's gutter part and RichDocArea's rule and
//! embed-placeholder parts each paint their colour, and an editor without the
//! part never paints it (the stock look stays the theme's).
//!
//! The probe colour is one no theme role produces, so its presence proves the
//! part painted and its absence in the stock run proves the default is the
//! theme's.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use crate::common::on_main;
use openapp_geo::Size;
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_text::{
    EditHistory, GapBuffer, RichDocModel, RichStyle, SharedRichDocModel, StyledString,
};
use openapp_widget::{
    EditorInkStyle, FillStyle, GutterStyle, HairlineStyle, Sizable, Widget, WidgetApp,
};
use openapp_widgets::{
    code_area, rich_doc_area_shared, rich_text_area, rich_text_field, text_area, text_field,
};

const WIN: Size = Size {
    width: 360.0,
    height: 160.0,
};

/// An opaque colour no theme role produces.
const PROBE: Color = Color::rgb(0x13, 0xA7, 0x5D);

fn probe_pixels(h: &mut HeadlessHarness<WidgetApp>) -> usize {
    let px = [PROBE.r(), PROBE.g(), PROBE.b(), 0xFF];
    let mut n = 0;
    for y in 0..WIN.height as u32 {
        for x in 0..WIN.width as u32 {
            if h.pixel_at(x, y) == px {
                n += 1;
            }
        }
    }
    n
}

fn mount(widget: Box<dyn Widget>) -> HeadlessHarness<WidgetApp> {
    openapp_text::install_default_text_model_registry_factory();
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    let mut slot = Some(widget);
    let mut h =
        openapp_widgets_testkit::MountSpec::new(WIN).install(WidgetApp::new_once(move || {
            WidgetApp::root(slot.take().unwrap())
        }));
    h.tick_until_idle();
    h
}

#[derive(Clone, Copy, Debug)]
enum Editor {
    Field,
    Area,
    RichField,
    RichArea,
    Code,
    Doc,
}

const EDITORS: [Editor; 6] = [
    Editor::Field,
    Editor::Area,
    Editor::RichField,
    Editor::RichArea,
    Editor::Code,
    Editor::Doc,
];

const SEED: &str = "hello world hello world";

/// The editor with every character selected, with or without the selection
/// part set to the probe.
fn selected(kind: Editor, part: bool) -> HeadlessHarness<WidgetApp> {
    let ink = if part {
        EditorInkStyle::new().selection(PROBE)
    } else {
        EditorInkStyle::new()
    };
    let len = SEED.len();
    let (widget, select): (Box<dyn Widget>, Box<dyn Fn()>) = match kind {
        Editor::Field => {
            let b = text_field(EditHistory::new(GapBuffer::from(SEED.to_string()))).ink_style(ink);
            let h = b.handle();
            (
                Box::new(b.build().width(340.0)),
                Box::new(move || h.select(0..len)),
            )
        }
        Editor::Area => {
            let b = text_area(EditHistory::new(GapBuffer::from(SEED.to_string()))).ink_style(ink);
            let h = b.handle();
            (
                Box::new(b.build().width(340.0).height(140.0)),
                Box::new(move || h.select(0..len)),
            )
        }
        Editor::RichField => {
            let b =
                rich_text_field(StyledString::with_text(SEED, RichStyle::plain())).ink_style(ink);
            let h = b.handle();
            (
                Box::new(b.build().width(340.0)),
                Box::new(move || h.select(0..len)),
            )
        }
        Editor::RichArea => {
            let b =
                rich_text_area(StyledString::with_text(SEED, RichStyle::plain())).ink_style(ink);
            let h = b.handle();
            (
                Box::new(b.build().width(340.0).height(140.0)),
                Box::new(move || h.select(0..len)),
            )
        }
        Editor::Code => {
            let w = code_area(EditHistory::new(GapBuffer::from(SEED.to_string()))).ink_style(ink);
            let h = w.handle();
            (
                Box::new(w.width(340.0).height(140.0)),
                Box::new(move || h.select(0..len)),
            )
        }
        Editor::Doc => {
            let mut m = RichDocModel::new();
            m.push_paragraph(SEED, RichStyle::plain());
            let w = rich_doc_area_shared(SharedRichDocModel::new(m)).ink_style(ink);
            let h = w.handle();
            (
                Box::new(w.width(340.0).height(140.0)),
                Box::new(move || h.select_all()),
            )
        }
    };
    let mut h = mount(widget);
    // Focus the editor (a click inside it), then select everything.
    h.click_at(openapp_geo::Point::new(20.0, 12.0));
    h.tick_until_idle();
    select();
    h.tick_until_idle();
    h
}

// SEAM-TEST-TAXONOMY: kind=pixel; mechanism=an EditorInkStyle selection paints the probe band in every text-family editor; without the part no probe pixel is painted
#[test]
fn the_selection_ink_part_paints_in_every_text_family_editor() {
    on_main(|| {
        let mut wrong = Vec::new();
        for kind in EDITORS {
            let mut stock = selected(kind, false);
            if probe_pixels(&mut stock) != 0 {
                wrong.push(format!("{kind:?}: the stock look painted the probe colour"));
            }
            let mut styled = selected(kind, true);
            if probe_pixels(&mut styled) == 0 {
                wrong.push(format!("{kind:?}: the selection part did not paint"));
            }
        }
        assert!(
            wrong.is_empty(),
            "editor ink part:\n  {}",
            wrong.join("\n  ")
        );
    });
}

// SEAM-TEST-TAXONOMY: kind=pixel; mechanism=CodeArea's gutter part paints the probe band; the stock gutter does not
#[test]
fn the_code_area_gutter_part_paints() {
    on_main(|| {
        let code = |part: bool| {
            let w = code_area(EditHistory::new(GapBuffer::from(
                "one\ntwo\nthree".to_string(),
            )));
            let w = if part {
                w.gutter_style(GutterStyle::new().background(PROBE))
            } else {
                w
            };
            mount(Box::new(w.width(340.0).height(140.0)))
        };
        assert_eq!(
            probe_pixels(&mut code(false)),
            0,
            "the stock gutter is the theme's"
        );
        assert!(
            probe_pixels(&mut code(true)) > 0,
            "the gutter part paints its background"
        );
    });
}

// SEAM-TEST-TAXONOMY: kind=pixel; mechanism=RichDocArea's rule part and embed-placeholder part each paint the probe colour; the stock document does not
#[test]
fn the_document_rule_and_placeholder_parts_paint() {
    on_main(|| {
        let doc = |rule: bool, placeholder: bool| {
            let mut m = RichDocModel::new();
            m.push_paragraph("above", RichStyle::plain());
            m.push_rule();
            m.push_embed(std::rc::Rc::new(0u8));
            let mut w = rich_doc_area_shared(SharedRichDocModel::new(m));
            if rule {
                w = w.rule_style(HairlineStyle::new().color(PROBE).thickness(4.0));
            }
            if placeholder {
                w = w.embed_placeholder_style(FillStyle::new().background(PROBE));
            }
            mount(Box::new(w.width(340.0).height(150.0)))
        };
        assert_eq!(
            probe_pixels(&mut doc(false, false)),
            0,
            "the stock look is the theme's"
        );
        assert!(
            probe_pixels(&mut doc(true, false)) > 0,
            "the rule part paints its colour"
        );
        assert!(
            probe_pixels(&mut doc(false, true)) > 0,
            "the embed-placeholder part paints its background"
        );
    });
}
