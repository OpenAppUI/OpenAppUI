use openapp_geo::{Locale, Size};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_text::{
    EditHistory, GapBuffer, RichStyle, SpellCheckProvider, StyledString, WordVerdict,
};
use openapp_widget::{Runtime, Styled as _};
use openapp_widgets::*;
struct Flag;
impl SpellCheckProvider for Flag {
    fn check_word(&self, word: &str, _: &Locale) -> WordVerdict {
        if word == "bad" {
            WordVerdict::MisSpelled
        } else {
            WordVerdict::Correct
        }
    }
    fn suggestions(&self, _: &str, _: &Locale, _: usize) -> Vec<String> {
        vec![]
    }
    fn supports_locale(&self, _: &Locale) -> bool {
        true
    }
}
fn check_transformed_area(rich: bool) {
    openapp_test_worker::on_main(move || {
        openapp_async::install_spawner(openapp_async::noop_spawner());
        openapp_text::install_default_text_model_registry_factory();
        let mut outcomes = Vec::new();
        {
            let mut images = Vec::new();
            let mut text_geometry = Vec::new();
            for source in ["İ bad", "i\u{0307} bad"] {
                let mut rt = Runtime::new(openapp_platform::WindowId::MAIN);
                let widget = rt.scope_run(|| {
                    macro_rules! build {
                        ($builder:expr) => {{
                            let area = $builder
                                .text_transform(openapp_style::TextTransform::Lowercase)
                                .build();
                            area.install_spell_provider(Flag);
                            area.run_spellcheck_pass_for_test(Flag, Locale::EN_US);
                            assert_eq!(area.squiggle_spans_for_test().len(), 1);
                            Box::new(area) as Box<dyn openapp_widget::Widget>
                        }};
                    }
                    if rich {
                        build!(rich_text_area(StyledString::with_text(
                            source,
                            RichStyle::plain()
                        )))
                    } else {
                        build!(text_area(EditHistory::new(GapBuffer::from(source))))
                    }
                });
                let id = rt.insert_dyn_scoped(widget).0;
                rt.set_root(id);
                let mut painter = MockPainter::new();
                rt.tick(
                    &[],
                    Size {
                        width: 400.0,
                        height: 100.0,
                    },
                    &mut painter,
                );
                text_geometry.push(
                    painter
                        .calls
                        .iter()
                        .filter_map(|call| match call {
                            PaintCall::DrawParagraph { intrinsic_size, .. } => {
                                Some(*intrinsic_size)
                            }
                            _ => None,
                        })
                        .collect::<Vec<_>>(),
                );
                let rendered = format!("{:?}", painter.calls);
                let bristles: Vec<_> = painter
                    .calls
                    .into_iter()
                    .filter_map(|call| match call {
                        PaintCall::FillRect { rect, .. }
                            if rect.size.height == 2.0 && rect.size.width <= 2.0 =>
                        {
                            Some((rect.origin.x, rect.origin.y, rect.size.width))
                        }
                        _ => None,
                    })
                    .collect();
                assert!(!bristles.is_empty(),"probe must actually paint spelling bristles; rich={rich} source={source:?} calls={rendered}");
                images.push(bristles);
            }
            assert_eq!(
                text_geometry[0], text_geometry[1],
                "control: displayed text geometry must match"
            );
            outcomes.push((rich, images[0].clone(), images[1].clone()));
        }
        for (rich, transformed, literal) in outcomes {
            assert_eq!(
                transformed, literal,
                "rich={rich}: identical displayed text must underline the same word"
            );
        }
    });
}

#[test]
fn plain_area_spelling_matches_identical_display_text() {
    check_transformed_area(false);
}
#[test]
fn rich_area_spelling_matches_identical_display_text() {
    check_transformed_area(true);
}
