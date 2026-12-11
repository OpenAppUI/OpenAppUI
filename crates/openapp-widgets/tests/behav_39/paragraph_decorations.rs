//! Uniform native editor decorations reach the real painter and react without changing layout.
use crate::common::on_main;
use openapp_geo::Size;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Painter, ParagraphDecorations, ParagraphUnderline};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::ComputedStyle;
use openapp_text::{EditHistory, GapBuffer};
use openapp_widget::{Runtime, Sizable, Widget};
use openapp_widgets::{column, text_area, text_field, Styled};
use std::num::NonZeroU64;
const INK: Color = Color::rgb(211, 19, 73);
const VIEWPORT: Size = Size {
    width: 480.,
    height: 320.,
};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
fn mounted(
    multiline: bool,
    empty: bool,
    decorations: Signal<Option<ParagraphDecorations>>,
) -> Runtime {
    openapp_text::install_default_text_model_registry_factory();
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(87531).unwrap()));
    let root: Box<dyn Widget> = runtime.scope_run(|| {
        if multiline {
            Box::new(
                column().child(
                    text_area(EditHistory::new(if empty {
                        GapBuffer::default()
                    } else {
                        "Ledger\nEditor".into()
                    }))
                    .placeholder("Hint")
                    .font_size(18.)
                    .color(INK)
                    .paragraph_decorations(decorations)
                    .build()
                    .width(320.)
                    .height(140.),
                ),
            )
        } else {
            Box::new(
                column().child(
                    text_field(EditHistory::new(if empty {
                        GapBuffer::default()
                    } else {
                        "Ledger".into()
                    }))
                    .placeholder("Hint")
                    .font_size(18.)
                    .color(INK)
                    .paragraph_decorations(decorations)
                    .build()
                    .width(320.),
                ),
            )
        }
    });
    runtime.set_theme(ComputedStyle::root_default());
    let (id, _) = runtime.insert_dyn_scoped(root);
    runtime.set_root(id);
    runtime.layout(VIEWPORT);
    runtime
}
fn frame(
    runtime: &mut Runtime,
) -> (
    Vec<Rect>,
    Size,
    openapp_geo::space::Point<openapp_geo::space::Committed>,
) {
    runtime.layout(VIEWPORT);
    let mut painter = MockPainter::new();
    runtime.paint(&mut painter as &mut dyn Painter);
    let (origin, ink) = painter
        .paragraph_calls()
        .next()
        .expect("editor must draw actual shaped text");
    let lines = painter
        .calls
        .iter()
        .filter_map(|call| match call {
            PaintCall::FillRect {
                rect,
                paint: Paint::Solid(color),
            } if *color == INK => Some(*rect),
            _ => None,
        })
        .collect();
    (lines, ink, origin)
}
#[test]
fn all_modes_paint_independent_strokes_in_both_native_editors() {
    on_main(|| {
        for multiline in [false, true] {
            for (underline, strokes, accounting) in [
                (ParagraphUnderline::None, 0, false),
                (ParagraphUnderline::Single, 1, false),
                (ParagraphUnderline::Double, 2, false),
                (ParagraphUnderline::SingleAccounting, 1, true),
                (ParagraphUnderline::DoubleAccounting, 2, true),
            ] {
                for strikethrough in [false, true] {
                    let source = Signal::new(Some({
                        let mut sync_fixture = ParagraphDecorations::default();
                        sync_fixture.underline = underline;
                        sync_fixture.strikethrough = strikethrough;
                        sync_fixture
                    }));
                    let mut runtime = mounted(multiline, false, source);
                    let (lines, _, _) = frame(&mut runtime);
                    let per_line = strokes + usize::from(strikethrough);
                    assert_eq!(
                        lines.len(),
                        per_line * if multiline { 2 } else { 1 },
                        "{multiline} {underline:?} {strikethrough}"
                    );
                    for line in &lines {
                        assert!(
                            line.size.height > 0.
                                && line.size.width > 0.
                                && line.origin.x >= 0.
                                && line.origin.x + line.size.width <= 320.
                        );
                    }
                    if strokes > 0 {
                        assert_eq!(
                            lines[0].size.width > 250.,
                            accounting,
                            "accounting spans the content width; ordinary underline follows glyphs"
                        );
                    }
                }
            }
        }
    });
}
#[test]
fn live_decoration_changes_repaint_without_changing_glyph_geometry() {
    on_main(|| {
        for multiline in [false, true] {
            let source = Signal::new(None);
            let mut runtime = mounted(multiline, false, source.clone());
            let (none, original, _) = frame(&mut runtime);
            assert!(none.is_empty());
            source.set(Some({
                let mut sync_fixture = ParagraphDecorations::default();
                sync_fixture.underline = ParagraphUnderline::Double;
                sync_fixture.strikethrough = true;
                sync_fixture
            }));
            let (decorated, geometry, _) = frame(&mut runtime);
            assert_eq!(decorated.len(), if multiline { 6 } else { 3 });
            assert_eq!(geometry, original);
            source.set(None);
            let (cleared, geometry, _) = frame(&mut runtime);
            assert!(cleared.is_empty());
            assert_eq!(geometry, original);
        }
    });
}
#[test]
fn placeholder_ink_is_not_decorated() {
    on_main(|| {
        for multiline in [false, true] {
            let source = Signal::new(Some({
                let mut sync_fixture = ParagraphDecorations::default();
                sync_fixture.underline = ParagraphUnderline::DoubleAccounting;
                sync_fixture.strikethrough = true;
                sync_fixture
            }));
            let mut runtime = mounted(multiline, true, source);
            let (lines, _, _) = frame(&mut runtime);
            assert!(
                lines.is_empty(),
                "placeholder strokes in multiline={multiline}: {lines:?}"
            );
        }
    });
}

#[test]
fn deep_scrolling_keeps_visible_decoration_work_bounded_and_present() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(87532).unwrap()));
        let text = (1..=200)
            .map(|row| format!("Decorated line {row}"))
            .collect::<Vec<_>>()
            .join("\n");
        let length = text.len();
        let (root, handle) = runtime.scope_run(|| {
            let builder = text_area(EditHistory::new(GapBuffer::from(text.as_str())))
                .max_rows(Some(5))
                .auto_focus(true)
                .font_size(18.)
                .color(INK)
                .paragraph_decorations(Some({
                    let mut sync_fixture = ParagraphDecorations::default();
                    sync_fixture.underline = ParagraphUnderline::Double;
                    sync_fixture.strikethrough = true;
                    sync_fixture
                }));
            let handle = builder.handle();
            let field = builder.build().width(320.).height(140.);
            let root: Box<dyn Widget> = Box::new(column().child(field));
            (root, handle)
        });
        runtime.set_theme(ComputedStyle::root_default());
        let (id, _) = runtime.insert_dyn_scoped(root);
        runtime.set_root(id);
        runtime.layout(VIEWPORT);
        handle
            .caret()
            .expect("registered production caret")
            .set_position(openapp_text::CaretPos(length));
        let (lines, _, origin) = frame(&mut runtime);
        assert!(
            origin.y < -1000.,
            "fixture must actually scroll past the initial 128 lines: {origin:?}"
        );
        let strokes: Vec<_> = lines.iter().filter(|r| r.size.width > 5.).collect();
        assert!(
            strokes
                .iter()
                .any(|r| r.origin.y < 140. && r.origin.y + r.size.height > 0.),
            "deep-scroll viewport must contain decoration strokes"
        );
        assert!(
            strokes.len() <= 36,
            "paint work follows visible rows, not the 200-line document: {}",
            strokes.len()
        );
    });
}
