//! V5 transfer parity through real focus, Select All and Copy dispatch.
//! Clipboard readback is independent of the transfer encoder: stale HTML must
//! be cleared for plain editors and rich editors must agree byte-for-byte.
use crate::common;
use openapp_geo::{Point, Size};
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Clipboard, Key, Modifiers};
use openapp_signals::Signal;
use openapp_text::{RichDocModel, RichStyle};
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{
    column, container, rich_doc_area_shared, rich_text_area_bound, rich_text_field_bound,
    text_area_bound, text_field_bound,
};

const TEXT: &str = "A<& café";

fn app(tier: usize) -> WidgetApp {
    openapp_text::install_default_text_model_registry_factory();
    macro_rules! text_app {
        ($builder:expr) => {{
            let field = $builder.build();
            let well = openapp_widget::build_arena::paint_build(|| {
                container().width(400.0).height(120.0).body(field)
            });
            WidgetApp::new_once(move || WidgetApp::root(column().child(well)))
        }};
    }
    match tier {
        0 => text_app!(text_field_bound(Signal::new(TEXT.to_owned()))),
        1 => text_app!(text_area_bound(Signal::new(TEXT.to_owned()))),
        2 => text_app!(rich_text_field_bound(Signal::new(TEXT.to_owned()))),
        3 => text_app!(rich_text_area_bound(Signal::new(TEXT.to_owned()))),
        4 => {
            let mut doc = RichDocModel::new();
            doc.push_paragraph(TEXT, RichStyle::plain());
            let area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(doc));
            WidgetApp::new_once(move || WidgetApp::root(area))
        }
        _ => unreachable!(),
    }
}

fn command(h: &mut HeadlessHarness<WidgetApp>, key: &str) {
    let modifiers = Modifiers::ACCELERATOR;
    h.raw_key(Key::Character(key.to_owned()), true, modifiers, Some(key));
    h.raw_key(Key::Character(key.to_owned()), false, modifiers, None);
}

#[test]
fn copy_dispatch_preserves_plain_and_canonical_rich_payload_across_five_tiers() {
    common::on_main(|| {
        with_mock_backend(|| {
            let mut rich_payload = None;
            for tier in 0..5 {
                Clipboard::set_text("sentinel").expect("seed plain");
                Clipboard::set_html("<b>stale</b>").expect("seed HTML");
                let mut h = HeadlessHarness::new(
                    app(tier),
                    Size {
                        width: 500.0,
                        height: 240.0,
                    },
                );
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                h.click_at(Point::new(24.0, 24.0));
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                command(&mut h, "a");
                command(&mut h, "c");
                assert_eq!(
                    Clipboard::get_text().as_deref(),
                    Some(TEXT),
                    "tier {tier}: copy selection"
                );
                let html = Clipboard::get_html();
                if tier < 2 {
                    assert_eq!(html, None, "plain tier {tier} must clear previous HTML");
                } else {
                    let html = html.expect("rich editor publishes HTML");
                    assert_ne!(html, "<b>stale</b>");
                    let parsed = openapp_text::normalize_html(&html);
                    assert_eq!(
                        parsed.as_str(),
                        TEXT,
                        "tier {tier}: HTML preserves escaped Unicode text"
                    );
                    if let Some(expected) = &rich_payload {
                        assert_eq!(
                            &html, expected,
                            "tier {tier}: same rich selection has canonical HTML"
                        );
                    } else {
                        rich_payload = Some(html);
                    }
                }
            }
        })
    });
}

#[test]
fn external_html_paste_reaches_rich_document_and_preserves_style_on_copy() {
    common::on_main(|| {
        with_mock_backend(|| {
            for tier in 0..5 {
                Clipboard::write_transfer("plain fallback", Some("<b>Bold café</b>"))
                    .expect("seed external dual-format payload");
                let mut h = HeadlessHarness::new(
                    app(tier),
                    Size {
                        width: 500.0,
                        height: 240.0,
                    },
                );
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                h.click_at(Point::new(24.0, 24.0));
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                command(&mut h, "a");
                command(&mut h, "v");
                command(&mut h, "a");
                command(&mut h, "c");
                let expected = if tier < 2 {
                    "plain fallback"
                } else {
                    "Bold café"
                };
                assert_eq!(
                    Clipboard::get_text().as_deref(),
                    Some(expected),
                    "tier {tier}: pasted model text"
                );
                if tier >= 2 {
                    use openapp_text::{BytePos, StyledTextModel, TextModel};
                    let html = Clipboard::get_html().expect("rich model emits imported styling");
                    let styled = openapp_text::normalize_html(&html);
                    assert_eq!(styled.as_str(), expected);
                    let runs: Vec<_> = styled
                        .runs_in(BytePos(0)..TextModel::len(&styled))
                        .collect();
                    assert!(!runs.is_empty(), "tier {tier}: nonempty pasted content");
                    assert!(
                        runs.iter().all(|(_, style)| style.bold),
                        "tier {tier}: imported bold survives live paste then copy"
                    );
                }
            }
        })
    });
}

#[test]
fn context_html_paste_reads_unsettled_handle_selection_and_restores_undo_caret() {
    common::on_main(|| {
        with_mock_backend(|| {
            use openapp_text::{Caret, CaretPos};
            struct Access {
                select: Box<dyn Fn(std::ops::Range<usize>)>,
                caret: Box<dyn Fn() -> Option<Caret>>,
                text: Box<dyn Fn() -> String>,
            }
            macro_rules! fixture {
                ($builder:expr) => {{
                    let builder = $builder;
                    let select = builder.handle();
                    let caret = select.clone();
                    let text = select.clone();
                    let field = builder.build();
                    let well = openapp_widget::build_arena::paint_build(|| {
                        container().width(400.0).height(120.0).body(field)
                    });
                    (
                        WidgetApp::new_once(move || WidgetApp::root(column().child(well))),
                        Access {
                            select: Box::new(move |range| select.select(range)),
                            caret: Box::new(move || caret.caret()),
                            text: Box::new(move || text.text().with(str::to_owned)),
                        },
                    )
                }};
            }
            for multiline in [false, true] {
                for selected in [2..2, 3..5] {
                    openapp_text::install_default_text_model_registry_factory();
                    let value = Signal::new("aébcdef".to_owned());
                    let (app, access) = if multiline {
                        fixture!(rich_text_area_bound(value))
                    } else {
                        fixture!(rich_text_field_bound(value))
                    };
                    let mut h = HeadlessHarness::new(
                        app,
                        Size {
                            width: 500.0,
                            height: 240.0,
                        },
                    );
                    {
                        let __w606_frame_count: u64 = 3;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                    h.click_at(Point::new(24.0, 24.0));
                    Clipboard::write_transfer("fallback", Some("<b>XY</b>")).unwrap();
                    h.right_click_at(Point::new(24.0, 24.0));
                    assert!(h.has_open_popup(), "real context menu is the paste route");
                    let caret = (access.caret)().expect("mounted rich editor caret");
                    (access.select)(0..0);
                    {
                        let __w606_frame_count: u64 = 1;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                    (access.select)(selected.clone());
                    assert_eq!(caret.peek_position(), CaretPos(selected.end));
                    assert_eq!(
                        caret.position_signal().peek(),
                        CaretPos(0),
                        "precondition: projection has not settled"
                    );
                    // No frame settles the handle write before the menu accelerator.
                    h.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key: Key::Character("v".into()),
                            modifiers: if cfg!(target_os = "macos") {
                                Modifiers::CMD
                            } else {
                                Modifiers::CTRL
                            },
                            repeat: false,
                        }
                        .build(),
                    );
                    assert_eq!(
                        (access.text)(),
                        "aébcdef",
                        "typed row activation waits for its delivery flush"
                    );
                    h.tick();
                    let expected = if selected.start == selected.end {
                        "aéXYbcdef"
                    } else {
                        "aébXYef"
                    };
                    assert_eq!(
                        (access.text)(),
                        expected,
                        "HTML paste uses the current canonical selection"
                    );
                    {
                        let __w606_frame_count: u64 = 1;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                    assert!(!h.has_open_popup(), "context menu consumed Paste");
                    command(&mut h, "z");
                    assert_eq!(
                        (access.text)(),
                        "aébcdef",
                        "one undo restores pre-paste content"
                    );
                    assert_eq!(
                        caret.peek_position(),
                        CaretPos(selected.end),
                        "undo restores exact pre-paste caret"
                    );
                }
            }
        });
    });
}
