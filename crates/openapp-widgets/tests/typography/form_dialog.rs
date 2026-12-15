use openapp_geo::Size;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_widget::Runtime;
use openapp_widgets::{form_dialog, FormError, FormField, FormFieldKind, FormFields};
use openapp_widgets_testkit::on_main;
const HELP: &str = "Help note";
const VIEW: Size = Size {
    width: 900.0,
    height: 700.0,
};
struct Fields {
    value: Signal<bool>,
    grouped: bool,
    help: &'static str,
}
impl FormFields for Fields {
    type Values = ();
    fn fields(&self) -> Vec<FormField> {
        let field = |name| {
            FormField::new(name, FormFieldKind::toggle(self.value.clone()), false)
                .help_text(self.help)
        };
        if self.grouped {
            vec![FormField::row(vec![field("First"), field("Second")])]
        } else {
            vec![field("Enabled")]
        }
    }
    fn values(&self) {}
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}
fn probe(explicit: bool, grouped: bool) {
    on_main(move || {
        let size = Signal::new(15.0);
        let mut rt = Runtime::new(WindowId::MAIN);
        let dialog = rt.scope_run(|| {
            let form = form_dialog(
                Signal::new(true),
                Fields {
                    value: Signal::new(false),
                    grouped,
                    help: HELP,
                },
            );
            if explicit {
                form.help_style(openapp_widget::LabelStyle::new().font_size(size.clone()))
            } else {
                form
            }
        });
        let (root, _) = rt.insert_dyn_scoped(Box::new(dialog));
        rt.set_root(root);
        let theme = Signal::new(Theme::light());
        rt.subscribe_theme(theme.clone());
        for input in [15.0_f32, 28.0, 11.0, f32::NAN, 0.0, f32::INFINITY] {
            if !explicit && (!input.is_finite() || input <= 0.0) {
                continue;
            }
            size.set(input);
            let mut t = Theme::light();
            t.type_scale.caption = if explicit { 17.0 } else { input };
            theme.set(t);
            SignalRuntime::flush();
            let mut painter = MockPainter::default();
            for _ in 0..3 {
                rt.tick(&[], VIEW, &mut painter);
            }
            let records: Vec<_> = painter
                .paragraph_records
                .iter()
                .filter(|r| r.glyph_count == HELP.chars().count() as u32)
                .collect();
            assert!(!records.is_empty(), "help paragraphs must be painted");
            let expected = if input.is_finite() && input > 0.0 {
                input
            } else {
                17.0
            };
            for record in records {
                assert_eq!(record.intrinsic_size.height, crate::line(expected));
            }
        }
    });
}
#[test]
fn help_tracks_live_caption_role() {
    probe(false, false);
}
#[test]
fn help_tracks_explicit_and_invalid_sizes() {
    probe(true, false);
}
#[test]
fn grouped_help_tracks_explicit_size() {
    probe(true, true);
}

#[test]
fn live_help_wrap_remeasures_fitted_card() {
    on_main(|| {
        let size = Signal::new(11.0);
        let mut rt = Runtime::new(WindowId::MAIN);
        let dialog = rt.scope_run(|| form_dialog(Signal::new(true), Fields {
            value: Signal::new(false), grouped: false,
            help: "This helpful description is deliberately long so increasing its font size must wrap it onto several lines within the dialog card. It explains the setting, describes the effect of changing it, and provides enough guidance to force a meaningful layout change. The whole description remains part of the existing help Text leaf while its size changes after mounting.",
        }).help_style(openapp_widget::LabelStyle::new().font_size(size.clone())));
        let (root, _) = rt.insert_dyn_scoped(Box::new(dialog));
        rt.set_root(root);
        let mut heights = Vec::new();
        for value in [11.0, 32.0, 11.0] {
            size.set(value);
            SignalRuntime::flush();
            let mut painter = MockPainter::default();
            for _ in 0..3 {
                rt.tick(
                    &[],
                    Size {
                        width: 400.0,
                        height: 500.0,
                    },
                    &mut painter,
                );
            }
            let card = painter
                .calls
                .iter()
                .find_map(|c| {
                    if let PaintCall::FillRrect { rect, .. } = c {
                        Some(*rect)
                    } else {
                        None
                    }
                })
                .expect("card");
            heights.push(card.size.height);
        }
        assert!(
            heights[1] > heights[0] + 40.0,
            "larger wrapped help must grow the fitted card: {heights:?}"
        );
        assert_eq!(
            heights[2], heights[0],
            "shrinking help must release layout space"
        );
    });
}

#[test]
fn help_accessibility_scale_is_applied_once() {
    on_main(|| {
        let prefs = openapp_style::AccessibilityPreferences::signal();
        let saved = prefs.peek();
        let mut rt = Runtime::new(WindowId::MAIN);
        let form = rt.scope_run(|| {
            form_dialog(
                Signal::new(true),
                Fields {
                    value: Signal::new(false),
                    grouped: false,
                    help: HELP,
                },
            )
            .help_style(openapp_widget::LabelStyle::new().font_size(20.0))
        });
        let (root, _) = rt.insert_dyn_scoped(Box::new(form));
        rt.set_root(root);
        for scale in [1.0, 1.5, 2.0] {
            let mut p = saved;
            p.text_scale = scale;
            openapp_style::AccessibilityPreferences::set_system_for_test(p);
            SignalRuntime::flush();
            let mut painter = MockPainter::default();
            rt.tick(&[], VIEW, &mut painter);
            let help = painter
                .paragraph_records
                .iter()
                .find(|r| r.glyph_count == HELP.len() as u32)
                .unwrap();
            assert_eq!(help.intrinsic_size.height, crate::line(20.0 * scale));
        }
        openapp_style::AccessibilityPreferences::set_system_for_test(saved);
    });
}
