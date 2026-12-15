//! **G40 — RichDocArea auto-list input-rule witnesses.**
//!
//! The one feature the CoWriter flip lost with no successor: typing a list
//! trigger prefix then a space at the start of a plain paragraph converts it
//! into a list and swallows the prefix (the original's `maybe_auto_list`,
//! app_state.rs:1771). Now BUILT-IN on the document tier, default-on, with a
//! `.auto_list(false)` builder opt-out. The consumer behavioral spec is the
//! port's retired `editing_shipgate::typing_a_trigger_then_space_auto_creates_a_list`.
//!
//! # Band-aid immunity (AP#15)
//!
//! Observables are REAL model reads after REAL dispatched `TextInput`
//! events: the paragraph's `props().list` / `props().number_style`, its
//! text (the trigger must be SWALLOWED, not just styled over), the caret
//! signal (re-seeded at the paragraph start), and the handle's `undo()`
//! (the conversion joins the same Text undo run as the typing — one undo
//! restores the pre-typing state). Negative arms pin the non-fire cases:
//! trigger mid-text, non-space insert, an already-list paragraph, the
//! builder opt-out, and typing inside a live table-cell edit.
//!
//! # AP#18 revert-replay
//!
//! Reverting the `maybe_auto_list` call in the `TextInput` arm re-REDs every
//! positive arm (the prefix stays as text); reverting the trigger-table
//! match re-REDs the per-glyph arms; reverting the `delete_range` re-REDs
//! the swallow assertions; reverting the `auto_list` field gate re-REDs the
//! opt-out arm (the rule would fire anyway); adding a history snapshot
//! inside the conversion re-REDs the undo arm (undo would restore `"- "`
//! instead of the pre-typing state).
//!
//! # DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

#![forbid(unsafe_code)]

use openapp_widget::Styled as _;
use openapp_widgets_testkit::EditorProbeExt as _;
use std::any::Any;

use openapp_geo::{Point, Size, WidgetId};
use openapp_model::CellAddr;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_text::{BytePos, DocCaret, ListStyle, NumberStyle, RichDocModel};
use openapp_widget::WidgetApp;
use openapp_widgets::{rich_doc_area_shared, RichDocArea};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};

fn empty_model() -> openapp_text::SharedRichDocModel {
    openapp_text::SharedRichDocModel::new(RichDocModel::new())
}

fn harness(
    model: openapp_text::SharedRichDocModel,
    auto_list: Option<bool>,
) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let app = WidgetApp::new(move || {
        let mut area = rich_doc_area_shared(model.clone()).font_size(16.0);
        if let Some(on) = auto_list {
            area = area.auto_list(on);
        }
        WidgetApp::root(area)
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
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
    let root = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .root()
        .expect("root set");
    (h, root)
}

fn with_area<R>(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    f: impl FnOnce(&RichDocArea) -> R,
) -> R {
    let runtime = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena = runtime.arena();
    let area = (arena.get(root).expect("root present") as &dyn Any)
        .downcast_ref::<RichDocArea>()
        .expect("root is a RichDocArea");
    f(area)
}

/// `(list, number_style, text)` of paragraph block 0.
fn para0(model: &openapp_text::SharedRichDocModel) -> (ListStyle, NumberStyle, String) {
    let m = model.borrow();
    let p = m.paragraph(0);
    (
        p.props().list,
        p.props().number_style,
        p.text().as_str().to_string(),
    )
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 1 — the port's retired spec, per trigger glyph: prefix + space
// converts, the trigger is swallowed, the caret re-seeds at the start.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn typing_a_trigger_then_space_auto_creates_a_list() {
    on_main(|| {
        let cases: &[(&str, ListStyle, Option<NumberStyle>)] = &[
            ("-", ListStyle::Bullet, None),
            ("*", ListStyle::Bullet, None),
            ("\u{2022}", ListStyle::Bullet, None),
            ("1.", ListStyle::Numbered, Some(NumberStyle::Decimal)),
            ("a.", ListStyle::Numbered, Some(NumberStyle::LowerAlpha)),
            ("A.", ListStyle::Numbered, Some(NumberStyle::UpperAlpha)),
            ("i.", ListStyle::Numbered, Some(NumberStyle::LowerRoman)),
        ];
        for (trigger, want_list, want_number) in cases {
            let model = empty_model();
            let (mut h, root) = harness(model.clone(), None);
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = root;
                let __w606_input_2 = 0;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let root: WidgetId = __w606_input_1;
                let block: usize = __w606_input_2;

                let id = with_area(h, root, |a| {
                    a.model_rc_for_test().borrow().block(block).id()
                });
                let rects = with_area(h, root, |a| a.handle().block_rects(id));
                let band = rects.first().expect("block places a fragment").rect;
                let pos = Point::new(
                    band.origin.x + band.size.width * 0.5,
                    band.origin.y + band.size.height * 0.5,
                );
                {
                    let _ = h.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos,
                            button: MouseButton::Left,
                            modifiers: Modifiers::default(),
                            click_count: 1,
                        }
                        .build(),
                    );
                    h.tick()
                };
                {
                    let _ = h.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos,
                            button: MouseButton::Left,
                            modifiers: Modifiers::default(),
                        }
                        .build(),
                    );
                    h.tick()
                };
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = trigger;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let text: &str = __w606_input_1;

                {
                    let _ = h.dispatch_event(
                        &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
                    );
                    h.tick()
                };
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = " ";
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let text: &str = __w606_input_1;

                {
                    let _ = h.dispatch_event(
                        &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
                    );
                    h.tick()
                };
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            let (list, number, text) = para0(&model);
            assert_eq!(list, *want_list, "{trigger:?} + space sets the list style");
            if let Some(want) = want_number {
                assert_eq!(number, *want, "{trigger:?} sets the matching glyph");
            }
            assert_eq!(text, "", "{trigger:?}: the trigger text is swallowed");
            assert_eq!(
                with_area(&h, root, |a| a.probe().doc_caret()),
                DocCaret {
                    block: 0,
                    pos: BytePos(0)
                },
                "{trigger:?}: the caret re-seeds at the paragraph start"
            );
        }
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 2 — non-fire cases: trigger mid-text, non-space insert.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn mid_text_trigger_or_non_space_insert_does_not_fire() {
    on_main(|| {
        // "x-" + space: the trimmed paragraph is "x-", not a trigger.
        let model = empty_model();
        let (mut h, root) = harness(model.clone(), None);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = root;
            let __w606_input_2 = 0;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let root: WidgetId = __w606_input_1;
            let block: usize = __w606_input_2;

            let id = with_area(h, root, |a| {
                a.model_rc_for_test().borrow().block(block).id()
            });
            let rects = with_area(h, root, |a| a.handle().block_rects(id));
            let band = rects.first().expect("block places a fragment").rect;
            let pos = Point::new(
                band.origin.x + band.size.width * 0.5,
                band.origin.y + band.size.height * 0.5,
            );
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "x-";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let text: &str = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = " ";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let text: &str = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        let (list, _, text) = para0(&model);
        assert_eq!(list, ListStyle::None, "a mid-text trigger never fires");
        assert_eq!(text, "x- ", "the typed text stays verbatim");

        // "-" + "x": armed only by a single typed space.
        let model2 = empty_model();
        let (mut h2, root2) = harness(model2.clone(), None);
        {
            let __w606_input_0 = &mut h2;
            let __w606_input_1 = root2;
            let __w606_input_2 = 0;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let root: WidgetId = __w606_input_1;
            let block: usize = __w606_input_2;

            let id = with_area(h, root, |a| {
                a.model_rc_for_test().borrow().block(block).id()
            });
            let rects = with_area(h, root, |a| a.handle().block_rects(id));
            let band = rects.first().expect("block places a fragment").rect;
            let pos = Point::new(
                band.origin.x + band.size.width * 0.5,
                band.origin.y + band.size.height * 0.5,
            );
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        {
            let __w606_input_0 = &mut h2;
            let __w606_input_1 = "-";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let text: &str = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        {
            let __w606_input_0 = &mut h2;
            let __w606_input_1 = "x";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let text: &str = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        let (list2, _, text2) = para0(&model2);
        assert_eq!(list2, ListStyle::None, "a non-space insert never fires");
        assert_eq!(text2, "-x");
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 3 — an already-list paragraph never re-fires (typing "- " in a
// bullet item is literal text).
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn an_existing_list_paragraph_does_not_refire() {
    on_main(|| {
        let model = empty_model();
        let seed = DocCaret {
            block: 0,
            pos: BytePos(0),
        };
        model
            .borrow_mut()
            .toggle_list(seed, seed, ListStyle::Bullet);
        let (mut h, root) = harness(model.clone(), None);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = root;
            let __w606_input_2 = 0;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let root: WidgetId = __w606_input_1;
            let block: usize = __w606_input_2;

            let id = with_area(h, root, |a| {
                a.model_rc_for_test().borrow().block(block).id()
            });
            let rects = with_area(h, root, |a| a.handle().block_rects(id));
            let band = rects.first().expect("block places a fragment").rect;
            let pos = Point::new(
                band.origin.x + band.size.width * 0.5,
                band.origin.y + band.size.height * 0.5,
            );
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "-";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let text: &str = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = " ";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let text: &str = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        let (list, _, text) = para0(&model);
        assert_eq!(list, ListStyle::Bullet, "the paragraph stays a bullet item");
        assert_eq!(text, "- ", "inside a list the prefix is literal text");
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 4 — the builder opt-out disables the rule.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn the_auto_list_opt_out_disables_the_rule() {
    on_main(|| {
        let model = empty_model();
        let (mut h, root) = harness(model.clone(), Some(false));
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = root;
            let __w606_input_2 = 0;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let root: WidgetId = __w606_input_1;
            let block: usize = __w606_input_2;

            let id = with_area(h, root, |a| {
                a.model_rc_for_test().borrow().block(block).id()
            });
            let rects = with_area(h, root, |a| a.handle().block_rects(id));
            let band = rects.first().expect("block places a fragment").rect;
            let pos = Point::new(
                band.origin.x + band.size.width * 0.5,
                band.origin.y + band.size.height * 0.5,
            );
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "-";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let text: &str = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = " ";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let text: &str = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        let (list, _, text) = para0(&model);
        assert_eq!(list, ListStyle::None, "opted out: the rule never fires");
        assert_eq!(text, "- ", "the typed prefix stays as text");
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 5 — one undo restores the pre-typing state (the conversion
// joins the typing's own Text undo run; no extra history entry).
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn undo_after_a_conversion_restores_the_pre_typing_state() {
    on_main(|| {
        let model = empty_model();
        let (mut h, root) = harness(model.clone(), None);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = root;
            let __w606_input_2 = 0;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let root: WidgetId = __w606_input_1;
            let block: usize = __w606_input_2;

            let id = with_area(h, root, |a| {
                a.model_rc_for_test().borrow().block(block).id()
            });
            let rects = with_area(h, root, |a| a.handle().block_rects(id));
            let band = rects.first().expect("block places a fragment").rect;
            let pos = Point::new(
                band.origin.x + band.size.width * 0.5,
                band.origin.y + band.size.height * 0.5,
            );
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "-";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let text: &str = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = " ";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let text: &str = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        assert_eq!(para0(&model).0, ListStyle::Bullet, "precondition: fired");
        let handle = with_area(&h, root, |a| a.handle());
        assert!(handle.undo(), "the typing run undoes");
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let (list, _, text) = para0(&model);
        assert_eq!(
            list,
            ListStyle::None,
            "undo restores the pre-typing state (no list)"
        );
        assert_eq!(text, "", "undo restores the empty paragraph");
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 6 — typing a trigger inside a live table-cell edit routes into
// the CELL (FT-7) and never converts anything.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn cell_edit_typing_converts_only_the_addressed_story_with_native_history() {
    on_main(|| {
        let model = empty_model();
        model
            .borrow_mut()
            .insert_table_block(DocCaret::start(), 2, 2);
        let (mut h, root) = harness(model.clone(), None);
        // Click cell (0,0) of the table at block 1 (seed paragraph 0).
        let rect = with_area(&h, root, |a| a.table_cell_rect_for_test(1, 0, 0))
            .expect("cell rect published");
        let pos = Point::new(
            rect.origin.x + rect.size.width * 0.5,
            rect.origin.y + rect.size.height * 0.5,
        );
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let editing = with_area(&h, root, |a| a.editing_cell_for_test().peek());
        assert_eq!(
            editing,
            Some(CellAddr::new(0, 0)),
            "precondition: a live cell edit"
        );
        let handle = with_area(&h, root, |a| a.handle());
        let identities = || {
            let m = model.borrow_untracked();
            let table = m.block(1).as_table().unwrap();
            (
                m.block(1).id(),
                table.row_id(0).unwrap(),
                table.col_id(0).unwrap(),
            )
        };
        let ids = identities();
        let body = model
            .borrow_untracked()
            .paragraph(0)
            .text()
            .as_str()
            .to_owned();
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "-";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let text: &str = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = " ";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let text: &str = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        let cell = || {
            model
                .borrow_untracked()
                .block(1)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
        };
        assert_eq!(
            cell().flat_text(),
            "",
            "the native cell list rule consumes its own trigger"
        );
        assert_eq!(cell().paras[0].props.list, ListStyle::Bullet);
        assert_eq!(
            identities(),
            ids,
            "format conversion preserves stable cell identity"
        );
        assert_eq!(
            with_area(&h, root, |a| a.editing_cell_for_test().peek()),
            editing
        );
        assert_eq!(model.borrow_untracked().paragraph(0).text().as_str(), body);
        assert_eq!(
            model.borrow_untracked().paragraph(0).props().list,
            ListStyle::None,
            "the body paragraph stays unchanged"
        );
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(cell().flat_text(), "");
        assert_eq!(
            cell().paras[0].props.list,
            ListStyle::None,
            "conversion shares the complete triggering Text history run"
        );
        assert_eq!(identities(), ids);
        assert_eq!(
            with_area(&h, root, |a| a.editing_cell_for_test().peek()),
            editing
        );
        assert!(handle.redo());
        h.tick_until_idle();
        assert_eq!(cell().flat_text(), "");
        assert_eq!(cell().paras[0].props.list, ListStyle::Bullet);
        assert_eq!(identities(), ids);
        assert_eq!(model.borrow_untracked().paragraph(0).text().as_str(), body);
    });
}
