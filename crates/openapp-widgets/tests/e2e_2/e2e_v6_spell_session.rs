//! V6: all five text widgets publish engine-session ranges after dispatched
//! IME edits, with multiline parity and no provider work when opted out.
use crate::common;
use openapp_geo::{Locale, Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_signals::Signal;
use openapp_text::{
    EditHistory, MisspelledSpan, RichDocModel, RichStyle, SpellCheckProvider, StyledString,
    WordVerdict,
};
use openapp_widget::WidgetApp;
use openapp_widgets::{
    rich_doc_area_shared, rich_text_area_bound, rich_text_field_bound, text_area_bound,
    text_field_bound, RichDocArea, RichTextArea, RichTextField, TextArea, TextField,
};
use std::any::Any;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

const BEFORE: &str = "first wrld\nmiddle ok\nlast wrld";
const AFTER: &str = "prefix first wrld\nmiddle ok\nlast wrld";

struct Dictionary(Arc<AtomicUsize>);
impl SpellCheckProvider for Dictionary {
    fn check_word(&self, word: &str, _: &Locale) -> WordVerdict {
        self.0.fetch_add(1, Ordering::SeqCst);
        if word == "wrld" {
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
fn app(tier: usize, enabled: bool, count: Arc<AtomicUsize>) -> WidgetApp {
    openapp_text::install_default_text_model_registry_factory();
    let before = if tier >= 3 { "first wrld" } else { BEFORE };
    match tier {
        0 => {
            let area = text_area_bound(Signal::new(before.to_owned()))
                .spellcheck(enabled)
                .build()
                .spell_provider(Dictionary(count));
            WidgetApp::new_once(move || WidgetApp::root(area))
        }
        1 => {
            let area = rich_text_area_bound(Signal::new(before.to_owned()))
                .spellcheck(enabled)
                .build()
                .spell_provider(Dictionary(count));
            WidgetApp::new_once(move || WidgetApp::root(area))
        }
        2 => {
            let mut model = RichDocModel::new();
            for paragraph in before.split('\n') {
                model.push_paragraph(paragraph, RichStyle::plain());
            }
            let area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(model))
                .spellcheck(enabled)
                .spell_provider(Dictionary(count));
            WidgetApp::new_once(move || WidgetApp::root(area))
        }
        3 => {
            let field = rich_text_field_bound(Signal::new(before.to_owned()))
                .spellcheck(enabled)
                .build()
                .spell_provider(Dictionary(count));
            WidgetApp::new_once(move || WidgetApp::root(field))
        }
        4 => {
            let field = text_field_bound(Signal::new(before.to_owned()))
                .spellcheck(enabled)
                .build()
                .spell_provider(Dictionary(count));
            WidgetApp::new_once(move || WidgetApp::root(field))
        }
        _ => unreachable!(),
    }
}
fn spans(h: &HeadlessHarness<WidgetApp>, tier: usize) -> Vec<MisspelledSpan> {
    let rt = h.app().runtime(WindowId::MAIN).expect("main runtime");
    let arena = rt.arena();
    let widget = arena.get(rt.root().expect("root")).expect("mounted root") as &dyn Any;
    match tier {
        0 => widget
            .downcast_ref::<TextArea<EditHistory<openapp_text::GapBuffer>>>()
            .expect("plain area")
            .squiggle_spans_for_test(),
        1 => widget
            .downcast_ref::<RichTextArea<StyledString>>()
            .expect("styled area")
            .squiggle_spans_for_test(),
        2 => widget
            .downcast_ref::<RichDocArea>()
            .expect("document area")
            .squiggle_spans_for_test(),
        3 => widget
            .downcast_ref::<RichTextField<StyledString>>()
            .expect("rich field")
            .squiggle_spans_for_test(),
        4 => widget
            .downcast_ref::<TextField<EditHistory<openapp_text::GapBuffer>>>()
            .expect("plain field")
            .squiggle_spans_for_test(),
        _ => unreachable!(),
    }
}
fn expected(text: &str) -> Vec<MisspelledSpan> {
    text.match_indices("wrld")
        .map(|(start, word)| MisspelledSpan {
            start,
            end: start + word.len(),
        })
        .collect()
}
#[test]
fn multiline_tiers_publish_same_ranges_after_dispatched_edit_and_opt_out() {
    common::on_main(|| {
        openapp_async::install_spawner(openapp_async::noop_spawner());
        for enabled in [true, false] {
            for tier in 0..5 {
                let before = if tier >= 3 { "first wrld" } else { BEFORE };
                let after = if tier >= 3 {
                    "prefix first wrld"
                } else {
                    AFTER
                };
                let count = Arc::new(AtomicUsize::new(0));
                let mut h = HeadlessHarness::new(
                    app(tier, enabled, count.clone()),
                    Size {
                        width: 700.0,
                        height: 300.0,
                    },
                );
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                openapp_async::drain_main_thread_queue();
                assert_eq!(
                    spans(&h, tier),
                    if enabled { expected(before) } else { vec![] },
                    "tier {tier}: initial ranges"
                );
                h.click_at(Point::new(24.0, 24.0));
                let cmd = primary();
                h.raw_key(Key::Character("a".into()), true, cmd, Some("a"));
                h.raw_key(Key::Character("a".into()), false, cmd, None);
                h.commit(after);
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                openapp_async::drain_main_thread_queue();
                {
                    let rt = h.app().runtime(WindowId::MAIN).expect("runtime");
                    let arena = rt.arena();
                    let widget = arena.get(rt.root().expect("root")).expect("root") as &dyn Any;
                    let actual = match tier {
                        0 => widget
                            .downcast_ref::<TextArea<EditHistory<openapp_text::GapBuffer>>>()
                            .expect("plain")
                            .plaintext_for_test(),
                        1 => widget
                            .downcast_ref::<RichTextArea<StyledString>>()
                            .expect("rich")
                            .display_string_for_test(),
                        2 => widget
                            .downcast_ref::<RichDocArea>()
                            .expect("doc")
                            .model_rc_for_test()
                            .borrow()
                            .full_text(),
                        3 => widget
                            .downcast_ref::<RichTextField<StyledString>>()
                            .expect("rich field")
                            .display_string_for_test(),
                        4 => widget
                            .downcast_ref::<TextField<EditHistory<openapp_text::GapBuffer>>>()
                            .expect("plain field")
                            .display_string_for_test(),
                        _ => unreachable!(),
                    };
                    assert_eq!(actual, after, "tier {tier}: event changed actual model");
                }
                assert_eq!(
                    spans(&h, tier),
                    if enabled { expected(after) } else { vec![] },
                    "tier {tier}: post-edit ranges"
                );
                if enabled {
                    assert!(count.load(Ordering::SeqCst) > 0);
                } else {
                    assert_eq!(
                        count.load(Ordering::SeqCst),
                        0,
                        "tier {tier}: disabled provider must do no work"
                    );
                }
            }
        }
    });
}

/// The primary-accelerator chord a real keypress produces on this host: the
/// virtual accelerator bit plus the concrete key, ⌘ on macOS and Ctrl
/// elsewhere (linux-port lplat-09). A bare `cmd: true` is not an accelerator
/// off macOS, so a hand-built ⌘ chord would test nothing there.
fn primary() -> Modifiers {
    Modifiers::ACCELERATOR | Modifiers::accelerator_concrete(openapp_geo::Platform::current())
}
