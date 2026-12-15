//! Ship-gate for the **RichDocArea scaffold** (document tier of the
//! text-surface family — see `openapp_widgets::rich_doc_area` module
//! docs).
//!
//! Behavioral gates over the production widget through `HeadlessHarness`
//! in the CodeArea-shipgate idiom: shared-model seam + painted-pixel
//! observation, no isolated-widget frame dumps. Slice-1 coverage: paint
//! (glyph ink over the document background, caret bar), click→caret
//! placement observed THROUGH the model (typing lands where clicked),
//! Enter split / Backspace merge (block count + text), arrow
//! cross-block navigation, wheel scroll (frame changes + restores).

// Home/End gestures are declared off macOS; the boundary assertions stay.
#[path = "../support/boundary_input.rs"]
mod boundary_input;

use openapp_widgets::Styled;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Clipboard, Key, Modifiers, MouseButton, UiEvent};
use openapp_text::{RichDocModel, RichStyle};
use openapp_widget::WidgetApp;
use openapp_widgets::rich_doc_area_shared;

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};
/// The scaffold's document background (rich_doc_area paint, white).
const DOC_BG: [u8; 4] = [0xFF, 0xFF, 0xFF, 0xFF];
/// Content padding (rich_doc_area::PAD).
const PAD: f32 = 16.0;

/// The light theme's selected-block outline ink, as device RGBA.
///
/// **GAPS G88.** `defaults::rich_doc_area(..).block_outline` now DERIVES from
/// the theme's `primary` role (it was a hardcoded `0x3B82D6` blue). These gates
/// pin the ROLE — the resolved value the widget actually paints — never a
/// literal RGB, so a future palette re-pick keeps them green and a regression
/// off the `primary` derivation REDs them.
fn light_block_outline() -> [u8; 4] {
    let c = openapp_style::defaults::rich_doc_area(&openapp_style::Theme::light()).block_outline;
    [c.r(), c.g(), c.b(), c.a()]
}

/// The light document's rule as it lands on screen: the translucent
/// `defaults::rule` (card w3-04) composited over the document surface —
/// computed from the palette, never a literal grey.
fn light_rule_ink() -> [u8; 4] {
    let p = openapp_style::defaults::rich_doc_area(&openapp_style::Theme::light());
    let a = p.rule.a() as f32 / 255.0;
    let mix = |t: u8, u: u8| (t as f32 * a + u as f32 * (1.0 - a)).round() as u8;
    [
        mix(p.rule.r(), p.background.r()),
        mix(p.rule.g(), p.background.g()),
        mix(p.rule.b(), p.background.b()),
        0xFF,
    ]
}

/// The light document's no-renderer embed placeholder (`neutral_fill`).
fn light_embed_placeholder() -> [u8; 4] {
    let c =
        openapp_style::defaults::rich_doc_area(&openapp_style::Theme::light()).embed_placeholder;
    [c.r(), c.g(), c.b(), c.a()]
}

fn seeded_model(paragraphs: &[&str]) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    for p in paragraphs {
        m.push_paragraph(p, RichStyle::plain());
    }
    openapp_text::SharedRichDocModel::new(m)
}

fn harness_over(model: openapp_text::SharedRichDocModel) -> HeadlessHarness<WidgetApp> {
    let area = rich_doc_area_shared(model).font_size(16.0);
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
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
    h
}

/// Row of physical pixels at `y`, for frame-difference assertions.
/// Stops short of the right-edge scrollbar band (slice 14): the
/// overlay thumb is ACTIVITY state, not content — a scroll-and-restore
/// round trip legitimately differs there.
fn strip(h: &mut HeadlessHarness<WidgetApp>, y: u32) -> Vec<[u8; 4]> {
    (0..(WIN.width as u32 - 14))
        .step_by(8)
        .map(|x| h.pixel_at(x, y))
        .collect()
}

#[test]
fn paints_paragraph_glyphs_over_document_background() {
    let model = seeded_model(&["alpha paragraph one", "beta paragraph two"]);
    let mut h = harness_over(model);
    assert!(
        h.region_has_non_background_pixel(
            PAD as u32,
            PAD as u32,
            (WIN.width - PAD) as u32,
            200,
            DOC_BG,
            8
        ),
        "document band must contain glyph pixels over the white background"
    );
}

#[test]
fn click_places_caret_where_typing_lands() {
    let model = seeded_model(&["aaaa", "bbbb", "cccc"]);
    let mut h = harness_over(model.clone());

    // Click the START of the second paragraph: x at the text origin, y
    // one paragraph + gap down. Rather than hardcoding the block y,
    // click far below the first paragraph's line but inside the second's
    // band: derive it from an observable — type after clicking and check
    // WHICH paragraph changed.
    // The first paragraph occupies one 16px line (+8 gap) below PAD; the
    // second's line center is comfortably within [PAD+20, PAD+60].
    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 32.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "X".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let text = model.borrow().full_text();
    assert_eq!(
        text, "aaaa\nXbbbb\ncccc",
        "typing after the click must land at the START of paragraph 2"
    );
}

#[test]
fn enter_splits_and_backspace_merges_blocks() {
    let model = seeded_model(&["hello world"]);
    let mut h = harness_over(model.clone());

    // Caret to document start, then arrow-right 5 (after "hello").
    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    for _ in 0..5 {
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::ArrowRight;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };
    }
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Enter;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let m = model.borrow();
        assert_eq!(m.block_count(), 2, "Enter must split the paragraph");
        assert_eq!(m.paragraph(0).text().as_str(), "hello");
        assert_eq!(m.paragraph(1).text().as_str(), " world");
    }

    // Backspace at the (post-split) start of block 2 merges back.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Backspace;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let m = model.borrow();
        assert_eq!(m.block_count(), 1, "Backspace at block start must merge");
        assert_eq!(m.paragraph(0).text().as_str(), "hello world");
    }
}

#[test]
fn arrows_cross_block_boundaries() {
    let model = seeded_model(&["ab", "cd"]);
    let mut h = harness_over(model.clone());

    // Caret to start, then walk right across the block boundary:
    // a|b, ab|, then the boundary step lands at the START of "cd".
    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    for _ in 0..3 {
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::ArrowRight;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };
    }
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "X".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().full_text(),
        "ab\nXcd",
        "third ArrowRight must cross into block 2 start"
    );

    // ArrowLeft from behind the X: back across the boundary to block 1
    // end (two lefts: X| -> |X -> ab| ), then type to prove it.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowLeft;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowLeft;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "Y".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().full_text(),
        "abY\nXcd",
        "ArrowLeft across the boundary must land at block 1 END"
    );
}

#[test]
fn arrow_down_moves_caret_into_next_block() {
    let model = seeded_model(&["top", "bottom"]);
    let mut h = harness_over(model.clone());

    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowDown;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "X".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let text = model.borrow().full_text();
    assert!(
        text.starts_with("top\n") && text.contains('X') && text != "Xtop\nbottom",
        "ArrowDown must move the caret into the second paragraph (got {text:?})"
    );
}

/// The document band, sampled every 4th row and 8th column.
fn document_band(h: &mut HeadlessHarness<WidgetApp>) -> Vec<[u8; 4]> {
    (PAD as u32..(WIN.height - PAD) as u32)
        .step_by(4)
        .flat_map(|y| (0..(WIN.width as u32 - 14)).step_by(8).map(move |x| (x, y)))
        .map(|(x, y)| h.pixel_at(x, y))
        .collect()
}

#[test]
fn wheel_scroll_changes_and_restores_the_frame() {
    // Enough paragraphs to overflow the 500px viewport.
    let paras: Vec<String> = (0..60)
        .map(|i| format!("paragraph number {i} with some words"))
        .collect();
    let refs: Vec<&str> = paras.iter().map(|s| s.as_str()).collect();
    let model = seeded_model(&refs);
    let mut h = harness_over(model);

    let before = document_band(&mut h);
    {
        let _ = h.dispatch_event(&UiEvent::Scroll {
            phase: openapp_platform::ScrollPhase::Moved,
            pos: openapp_geo::space::Point::new(WIN.width / 2.0, WIN.height / 2.0),
            delta_x: 0.0,
            delta_y: 300.0,
            modifiers: Modifiers::default(),
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let scrolled = document_band(&mut h);
    assert_ne!(
        before, scrolled,
        "a 300px wheel scroll must change the frame"
    );

    {
        let _ = h.dispatch_event(&UiEvent::Scroll {
            phase: openapp_platform::ScrollPhase::Moved,
            pos: openapp_geo::space::Point::new(WIN.width / 2.0, WIN.height / 2.0),
            delta_x: 0.0,
            delta_y: -1000.0,
            modifiers: Modifiers::default(),
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let restored = document_band(&mut h);
    assert_eq!(
        before, restored,
        "scrolling back past the top must restore the frame"
    );
}

#[test]
fn shift_arrows_select_and_typing_replaces() {
    let model = seeded_model(&["hello"]);
    let mut h = harness_over(model.clone());

    // Caret to start, shift-→ ×3 selects "hel"; typing replaces it.
    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    for _ in 0..3 {
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::ArrowRight;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE.with_shift(true),
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };
    }
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "J".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().full_text(),
        "Jlo",
        "typing must replace the selection"
    );
}

#[test]
fn selection_paints_a_highlight_band() {
    let model = seeded_model(&["hello world wide"]);
    let mut h = harness_over(model.clone());

    let before = strip(&mut h, (PAD + 10.0) as u32);
    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    for _ in 0..11 {
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::ArrowRight;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE.with_shift(true),
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };
    }
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let with_selection = strip(&mut h, (PAD + 10.0) as u32);
    assert_ne!(
        before, with_selection,
        "an 11-char selection must paint a visible highlight band"
    );
}

#[test]
fn drag_selects_across_blocks_and_backspace_merges_remainder() {
    let model = seeded_model(&["alpha", "beta", "gamma"]);
    let mut h = harness_over(model.clone());

    // Press inside block 0's line, drag to block 1's line, release —
    // then Backspace deletes the selection and joins the remainders.
    let start = openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0);
    let end = openapp_geo::space::Point::new(PAD + 1.0, PAD + 32.0);
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = start;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = end;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseMove {
                pos,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = end;
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Backspace;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let m = model.borrow();
    assert_eq!(
        m.block_count(),
        2,
        "cross-block drag + Backspace must join the two touched blocks"
    );
    assert_eq!(m.full_text(), "beta\ngamma");
}

#[test]
fn cmd_c_copies_and_cmd_v_pastes_multiline_splitting_blocks() {
    with_mock_backend(|| {
        let model = seeded_model(&["one", "two"]);
        let mut h = harness_over(model.clone());

        // Focus the widget first (keyboard routes to the focused widget),
        // then ⌘A ⌘C: whole document to the clipboard.
        h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = "a";
                let c: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(c.into()),
                    modifiers: primary(),
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = "c";
                let c: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(c.into()),
                    modifiers: primary(),
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };
        assert_eq!(
            Clipboard::get_text().as_deref(),
            Some("one\ntwo"),
            "⌘A⌘C must copy the whole document with a paragraph newline"
        );

        // Fresh caret at document end, ⌘V: the two-line clip pastes as
        // a paragraph split (⌘A left the selection live, so paste also
        // REPLACES — expected: doc becomes exactly the clip).
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = "v";
                let c: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(c.into()),
                    modifiers: primary(),
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let m = model.borrow();
        assert_eq!(
            m.block_count(),
            2,
            "multiline paste must split into paragraphs"
        );
        assert_eq!(m.full_text(), "one\ntwo");
    });
}

#[test]
fn cmd_x_cuts_selection() {
    with_mock_backend(|| {
        let model = seeded_model(&["cut me now"]);
        let mut h = harness_over(model.clone());

        h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        for _ in 0..3 {
            {
                let _ = h.dispatch_event(&{
                    let __w606_input_0 = Key::ArrowRight;
                    let k: Key = __w606_input_0;
                    openapp_platform::input_recipe::KeyDown {
                        key: k,
                        modifiers: Modifiers::NONE.with_shift(true),
                        repeat: false,
                    }
                    .build()
                });
                h.tick()
            };
        }
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = "x";
                let c: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(c.into()),
                    modifiers: primary(),
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(Clipboard::get_text().as_deref(), Some("cut"));
        assert_eq!(model.borrow().full_text(), " me now");
    });
}

#[test]
fn plain_arrow_collapses_selection_to_edge() {
    let model = seeded_model(&["abcdef"]);
    let mut h = harness_over(model.clone());

    // Select "abc", then plain ← collapses to the selection START —
    // typing lands before 'a'.
    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    for _ in 0..3 {
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::ArrowRight;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE.with_shift(true),
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };
    }
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowLeft;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "X".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().full_text(),
        "Xabcdef",
        "plain ArrowLeft must collapse the selection to its start (nothing deleted)"
    );
}

#[test]
fn cmd_z_undoes_a_whole_typing_run_and_shift_cmd_z_redoes() {
    let model = seeded_model(&["base"]);
    let mut h = harness_over(model.clone());

    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    for c in ["x", "y", "z"] {
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: c.into() }.build(),
            );
            h.tick()
        };
    }
    assert_eq!(model.borrow().full_text(), "xyzbase");

    // One ⌘Z removes the WHOLE typing run (coalesced).
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = "z";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.into()),
                modifiers: primary(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().full_text(),
        "base",
        "one undo removes the typing run"
    );

    // ⇧⌘Z brings it back.
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Character("z".into()),
                modifiers: primary().with_shift(true),
                repeat: false,
            }
            .build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().full_text(),
        "xyzbase",
        "redo restores the run"
    );
}

#[test]
fn caret_move_breaks_the_typing_run() {
    let model = seeded_model(&["ab"]);
    let mut h = harness_over(model.clone());

    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "1".into() }.build(),
        );
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowRight;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "2".into() }.build(),
        );
        h.tick()
    };
    assert_eq!(model.borrow().full_text(), "1a2b");

    // The arrow split the run: first ⌘Z removes only "2".
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = "z";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.into()),
                modifiers: primary(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().full_text(),
        "1ab",
        "arrow breaks coalescence"
    );
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = "z";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.into()),
                modifiers: primary(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(model.borrow().full_text(), "ab");
}

#[test]
fn undo_restores_a_split_and_a_cross_block_selection_delete() {
    let model = seeded_model(&["hello world", "second"]);
    let mut h = harness_over(model.clone());

    // Split "hello world" after "hello".
    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    for _ in 0..5 {
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::ArrowRight;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };
    }
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Enter;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(model.borrow().block_count(), 3);

    // Cross-block selection (shift-↓) + Backspace, then unwind BOTH
    // steps: the selection delete, then the split.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowDown;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::NONE.with_shift(true),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Backspace;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = "z";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.into()),
                modifiers: primary(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().full_text(),
        "hello\n world\nsecond",
        "undo restores the selection delete"
    );
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = "z";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.into()),
                modifiers: primary(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().full_text(),
        "hello world\nsecond",
        "second undo restores the split"
    );
}

/// `[para "aaa"] [rule] [para "bbb"]`
fn model_with_rule() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph("aaa", RichStyle::plain());
    m.push_rule();
    m.push_paragraph("bbb", RichStyle::plain());
    openapp_text::SharedRichDocModel::new(m)
}

/// Any pixel in the rect within `tol` per channel of `target`.
fn region_has_pixel_like(
    h: &mut HeadlessHarness<WidgetApp>,
    (x0, y0): (u32, u32),
    (x1, y1): (u32, u32),
    target: [u8; 4],
    tol: u8,
) -> bool {
    for y in y0..y1 {
        for x in x0..x1 {
            let p = h.pixel_at(x, y);
            if p.iter()
                .zip(target.iter())
                .all(|(a, b)| a.abs_diff(*b) <= tol)
            {
                return true;
            }
        }
    }
    false
}

#[test]
fn rule_block_paints_a_grey_line() {
    let model = model_with_rule();
    let mut h = harness_over(model);
    // The rule row sits between the two paragraphs, somewhere in the
    // first ~100px; probe for the rule ink across a wide
    // x band so the exact row metrics stay untested here.
    assert!(
        region_has_pixel_like(
            &mut h,
            (PAD as u32 + 10, PAD as u32),
            (PAD as u32 + 200, 120),
            light_rule_ink(),
            6
        ),
        "the horizontal rule must paint its grey line"
    );
}

#[test]
fn click_on_rule_lands_caret_in_the_next_paragraph() {
    let model = model_with_rule();
    let mut h = harness_over(model.clone());
    // The rule row: below paragraph 0 (~24px tall at font 16) + 8 gap;
    // click in the middle of that band.
    let rule_y = PAD + 24.0 + 8.0 + 9.0;
    h.click_at(openapp_geo::space::Point::new(PAD + 40.0, rule_y));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "X".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let text = model.borrow().full_text();
    assert!(
        text == "aaa\n\nXbbb" || text == "aaaX\n\nbbb",
        "a rule click must land the caret in an adjacent paragraph, got {text:?}"
    );
}

#[test]
fn backspace_after_rule_deletes_it_and_arrows_skip_it() {
    let model = model_with_rule();
    let mut h = harness_over(model.clone());

    // Caret to "bbb" start via clicking its line, then Home-ish: click
    // left edge of the third block's row.
    let bbb_y = PAD + 24.0 + 8.0 + 18.0 + 8.0 + 9.0;
    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, bbb_y));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // ArrowLeft from "bbb" start skips the rule to "aaa" END.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowLeft;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "Y".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().full_text(),
        "aaaY\n\nbbb",
        "ArrowLeft from after the rule must land at the END of the paragraph above"
    );

    // ArrowRight from "aaaY" end skips the rule to "bbb" start; then
    // Backspace deletes the RULE (not a merge).
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowRight;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Backspace;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let m = model.borrow();
    assert_eq!(
        m.block_count(),
        2,
        "Backspace after a rule deletes the rule"
    );
    assert_eq!(m.full_text(), "aaaY\nbbb", "both paragraphs intact");
}

/// App-side embed fixture: magenta band, fixed 40px height.
struct TestEmbed;
struct TestEmbedRenderer;
impl openapp_text::DocEmbedRenderer for TestEmbedRenderer {
    fn measure(&self, _payload: &dyn std::any::Any, _wrap: f32) -> f32 {
        40.0
    }
    fn paint(
        &self,
        _payload: &dyn std::any::Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        ctx.painter.fill_rect(
            bounds,
            &openapp_paint::Paint::Solid(openapp_paint::Color::rgb(0xFF, 0x00, 0xFF)),
        );
    }
}

#[test]
fn embed_paints_via_the_app_renderer_and_deletes_atomically() {
    let model = {
        let mut m = RichDocModel::new();
        m.push_paragraph("aaa", RichStyle::plain());
        m.push_paragraph("bbb", RichStyle::plain());
        m.insert_embed_after(
            openapp_text::DocCaret {
                block: 0,
                pos: openapp_text::BytePos(0),
            },
            Rc::new(TestEmbed),
        );
        openapp_text::SharedRichDocModel::new(m)
    };
    let area = rich_doc_area_shared(model.clone())
        .font_size(16.0)
        .embed_renderer(TestEmbedRenderer);
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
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

    // The magenta band paints somewhere in the first 140px.
    assert!(
        region_has_pixel_like(
            &mut h,
            (PAD as u32 + 4, PAD as u32),
            (PAD as u32 + 200, 140),
            [0xFF, 0x00, 0xFF, 0xFF],
            4
        ),
        "the app renderer must paint the embed row"
    );

    // Click the embed band: since slice 10 this SELECTS the block;
    // Backspace then removes it whole (the same net outcome the
    // caret-boundary path produced before).
    let embed_y = PAD + 24.0 + 8.0 + 20.0;
    h.click_at(openapp_geo::space::Point::new(PAD + 30.0, embed_y));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Backspace;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let m = model.borrow();
    assert_eq!(
        m.block_count(),
        2,
        "Backspace after the embed deletes it whole"
    );
    assert_eq!(m.full_text(), "aaa\nbbb", "both paragraphs intact");
}

#[test]
fn embed_without_renderer_paints_fallback_placeholder() {
    let model = {
        let mut m = RichDocModel::new();
        m.push_paragraph("aaa", RichStyle::plain());
        m.push_paragraph("bbb", RichStyle::plain());
        m.insert_embed_after(
            openapp_text::DocCaret {
                block: 0,
                pos: openapp_text::BytePos(0),
            },
            Rc::new(TestEmbed),
        );
        openapp_text::SharedRichDocModel::new(m)
    };
    let mut h = harness_over(model);
    assert!(
        region_has_pixel_like(
            &mut h,
            (PAD as u32 + 4, PAD as u32),
            (PAD as u32 + 200, 140),
            light_embed_placeholder(),
            4
        ),
        "an embed with no renderer must paint the grey placeholder, not vanish"
    );
}

#[test]
fn cmd_shift_8_toggles_a_bullet_and_enter_on_empty_item_exits() {
    let model = seeded_model(&["item text"]);
    let mut h = harness_over(model.clone());

    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // ⌘⇧8 → bullet.
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Character("8".into()),
                modifiers: primary().with_shift(true),
                repeat: false,
            }
            .build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().paragraph(0).props().list,
        openapp_text::ListStyle::Bullet,
        "⌘⇧8 must set the bullet list style"
    );

    // Marker ink appears in the indent gutter (left of the text).
    assert!(
        h.region_has_non_background_pixel(PAD as u32, PAD as u32, PAD as u32 + 24, 60, DOC_BG, 8),
        "the bullet marker must paint in the gutter"
    );

    // Enter at the item's end continues the list; the NEW empty item +
    // Enter exits it.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowDown;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    }; // caret to end-ish
    for _ in 0..9 {
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::ArrowRight;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };
    }
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Enter;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let m = model.borrow();
        assert_eq!(m.block_count(), 2);
        assert_eq!(
            m.paragraph(1).props().list,
            openapp_text::ListStyle::Bullet,
            "Enter continues the list"
        );
    }
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Enter;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let m = model.borrow();
        assert_eq!(m.block_count(), 2, "exit-Enter does NOT split");
        assert_eq!(
            m.paragraph(1).props().list,
            openapp_text::ListStyle::None,
            "Enter on the empty item exits the list"
        );
    }
}

#[test]
fn ime_commit_inserts_and_empty_commit_is_clean() {
    let model = seeded_model(&["base"]);
    let mut h = harness_over(model.clone());

    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // Dead-key style commit (⌥e, e → é).
    {
        let _ = h.dispatch_event(&UiEvent::ImeCommit { text: "é".into() });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().full_text(),
        "ébase",
        "IME commit must insert"
    );

    // Cancelled composition: empty commit, no edit.
    {
        let _ = h.dispatch_event(&UiEvent::ImeCommit {
            text: String::new(),
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().full_text(),
        "ébase",
        "empty commit must not edit"
    );
}

#[test]
fn ime_composition_renders_inline_without_touching_the_model() {
    let model = seeded_model(&["hello"]);
    let mut h = harness_over(model.clone());

    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let base = strip(&mut h, (PAD + 10.0) as u32);

    {
        let _ = h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "にほん".into(),
            cursor: Some((0, 0)),
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let composing = strip(&mut h, (PAD + 10.0) as u32);
    assert_ne!(base, composing, "the preedit must render inline");
    assert_eq!(
        model.borrow().full_text(),
        "hello",
        "composition must not touch the model"
    );

    // Commit replaces the preedit with real text.
    {
        let _ = h.dispatch_event(&UiEvent::ImeCommit {
            text: "日本".into(),
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(model.borrow().full_text(), "日本hello");

    // And the preedit pixels are gone (frame differs from composing).
    let committed = strip(&mut h, (PAD + 10.0) as u32);
    assert_ne!(
        composing, committed,
        "committed frame must drop the preedit rendering"
    );
}

#[test]
fn ime_commit_replaces_an_active_selection() {
    let model = seeded_model(&["abcdef"]);
    let mut h = harness_over(model.clone());

    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    for _ in 0..3 {
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::ArrowRight;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE.with_shift(true),
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };
    }
    {
        let _ = h.dispatch_event(&UiEvent::ImeCommit { text: "X".into() });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().full_text(),
        "Xdef",
        "an IME commit must replace the live selection"
    );
}

#[test]
fn typing_reshapes_only_the_edited_block() {
    // Engine-level property surfaced at the widget seam: edit one
    // paragraph, other blocks' shaped paragraphs are Rc-reused. The
    // widget path is exercised end-to-end (click + type through the
    // harness); the reuse itself is asserted on the model+index pair the
    // widget drives (`DocLayoutIndex` unit gates own the pure-engine
    // half; this gate pins the WIDGET wiring: version mirroring +
    // relayout on commit).
    let model = seeded_model(&["aaaa", "bbbb", "cccc"]);
    let mut h = harness_over(model.clone());

    let v0 = model.borrow().paragraph(0).version();
    let v2 = model.borrow().paragraph(2).version();
    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 32.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "x".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let m = model.borrow();
    assert_eq!(
        m.paragraph(0).version(),
        v0,
        "block 0 untouched by a block-1 edit"
    );
    assert_eq!(
        m.paragraph(2).version(),
        v2,
        "block 2 untouched by a block-1 edit"
    );
    assert!(m.full_text().contains('x'), "the edit landed");
}

// ── slice 10: atomic-block selection (the E1 convention) ────────────

/// The block-selection outline ink, anywhere around the rule row.
fn outline_visible(h: &mut HeadlessHarness<WidgetApp>) -> bool {
    region_has_pixel_like(
        h,
        (PAD as u32 - 6, 30),
        (PAD as u32 + 320, 110),
        light_block_outline(),
        8,
    )
}

#[test]
fn fresh_area_has_no_atomic_block_selection() {
    let area = rich_doc_area_shared(model_with_rule()).font_size(16.0);
    assert!(
        area.selected_block_for_test().is_none(),
        "a fresh area has no atomic-block selection until a click lands one"
    );
}

#[test]
fn click_on_rule_selects_the_block_and_delete_removes_it_whole() {
    let model = model_with_rule();
    let mut h = harness_over(model.clone());
    let rule_y = PAD + 24.0 + 8.0 + 9.0;
    h.click_at(openapp_geo::space::Point::new(PAD + 40.0, rule_y));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        outline_visible(&mut h),
        "selecting a rule must paint the block outline"
    );

    // Delete removes the BLOCK — the discriminator from the pre-slice
    // behavior, where this keypress (caret parked at "bbb" start)
    // would have eaten the first 'b' instead.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Delete;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let m = model.borrow();
        assert_eq!(
            m.block_count(),
            2,
            "Delete on a selected rule removes the block"
        );
        assert_eq!(m.full_text(), "aaa\nbbb", "no paragraph text was touched");
    }

    // The removal is ONE undoable step, and it restores the rule.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = "z";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.into()),
                modifiers: primary(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let m = model.borrow();
    assert_eq!(m.block_count(), 3, "undo restores the removed rule");
    assert!(m.block(1).is_rule());
}

#[test]
fn escape_and_typing_drop_a_block_selection() {
    let model = model_with_rule();
    let mut h = harness_over(model.clone());
    let rule_y = PAD + 24.0 + 8.0 + 9.0;

    // Escape drops the selection; the next Delete is a TEXT delete
    // again (caret parked at "bbb" start eats the first 'b').
    h.click_at(openapp_geo::space::Point::new(PAD + 40.0, rule_y));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(outline_visible(&mut h), "click must select the rule");
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Escape;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        !outline_visible(&mut h),
        "Escape must drop the selection outline"
    );
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Delete;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let m = model.borrow();
        assert_eq!(
            m.block_count(),
            3,
            "post-Escape Delete edits text, not blocks"
        );
        assert_eq!(m.full_text(), "aaa\n\nbb", "the 'b' went, the rule stayed");
    }

    // Typing while selected deselects and inserts at the parked caret.
    h.click_at(openapp_geo::space::Point::new(PAD + 40.0, rule_y));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(outline_visible(&mut h), "re-click must re-select the rule");
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "X".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        !outline_visible(&mut h),
        "typing must drop the selection outline"
    );
    assert_eq!(
        model.borrow().full_text(),
        "aaa\n\nXbb",
        "the keystroke landed at the parked caret, not on the block"
    );
}

#[test]
fn backspace_at_list_item_start_unmarks_before_merging() {
    // Live-smoke ergonomic gap (2026-07-19): Backspace on an empty
    // numbered item retreated a line instead of dropping the marker.
    // Convention: at ITEM START the first Backspace unmarks (text +
    // caret stay, items below renumber); only the next one merges.
    let model = seeded_model(&["one", "two", ""]);
    {
        let mut m = model.borrow_mut();
        m.toggle_list(
            openapp_text::DocCaret {
                block: 0,
                pos: openapp_text::BytePos(0),
            },
            openapp_text::DocCaret {
                block: 2,
                pos: openapp_text::BytePos(0),
            },
            openapp_text::ListStyle::Numbered,
        );
    }
    let mut h = harness_over(model.clone());
    // Deterministic caret: click the FIRST item's gutter-adjacent start,
    // then walk down to the empty third item.
    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowDown;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowDown;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };

    // First Backspace: UNMARK, not merge.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Backspace;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let m = model.borrow();
        assert_eq!(m.block_count(), 3, "first Backspace must not merge lines");
        assert_eq!(m.full_text(), "one\ntwo\n", "no text was deleted");
        assert_eq!(
            m.paragraph(2).props().list,
            openapp_text::ListStyle::None,
            "the item lost its marker"
        );
        assert_eq!(
            m.paragraph(1).props().list,
            openapp_text::ListStyle::Numbered,
            "items above keep theirs"
        );
    }
    // The caret stayed on the (now plain) line: typing lands there.
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "X".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(model.borrow().full_text(), "one\ntwo\nX");

    // From a PLAIN line start, Backspace merges as always. (ArrowLeft
    // to line start first — the X insert moved the caret.)
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowLeft;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Backspace;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let m = model.borrow();
    assert_eq!(m.block_count(), 2, "plain-line Backspace merges");
    assert_eq!(m.full_text(), "one\ntwoX");
}

// ── slice 11: embed event hook ──────────────────────────────────────

/// Interactive fixture: body clicks toggle `tall` (Changed → the row
/// re-measures 40 ↔ 80); clicks in the first 10px are "chrome"
/// (Ignored → the editor's block selection applies).
struct ToggleEmbed {
    tall: std::cell::Cell<bool>,
    clicks: std::cell::Cell<usize>,
}
struct ToggleRenderer;
impl openapp_text::DocEmbedRenderer for ToggleRenderer {
    fn measure(&self, payload: &dyn std::any::Any, _wrap: f32) -> f32 {
        payload
            .downcast_ref::<ToggleEmbed>()
            .map_or(24.0, |t| if t.tall.get() { 80.0 } else { 40.0 })
    }
    fn paint(
        &self,
        _payload: &dyn std::any::Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        ctx.painter.fill_rect(
            bounds,
            &openapp_paint::Paint::Solid(openapp_paint::Color::rgb(0x00, 0x80, 0xFF)),
        );
    }
    fn handle(
        &self,
        payload: &dyn std::any::Any,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        event: &openapp_widget::UiEvent<openapp_geo::space::Committed>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) -> openapp_text::DocEmbedEvent {
        let Some(t) = payload.downcast_ref::<ToggleEmbed>() else {
            return openapp_text::DocEmbedEvent::Ignored;
        };
        if let UiEvent::MouseDown { pos, .. } = event {
            if pos.x >= bounds.origin.x + 10.0 {
                t.clicks.set(t.clicks.get() + 1);
                t.tall.set(!t.tall.get());
                return openapp_text::DocEmbedEvent::Changed;
            }
        }
        openapp_text::DocEmbedEvent::Ignored
    }
}

#[test]
fn embed_body_click_reaches_the_hook_and_resizes_chrome_click_selects() {
    let payload = Rc::new(ToggleEmbed {
        tall: std::cell::Cell::new(false),
        clicks: std::cell::Cell::new(0),
    });
    let model = {
        let mut m = RichDocModel::new();
        m.push_paragraph("aaa", RichStyle::plain());
        m.push_paragraph("bbb", RichStyle::plain());
        m.insert_embed_after(
            openapp_text::DocCaret {
                block: 0,
                pos: openapp_text::BytePos(0),
            },
            payload.clone() as Rc<dyn std::any::Any>,
        );
        openapp_text::SharedRichDocModel::new(m)
    };
    let area = rich_doc_area_shared(model.clone())
        .font_size(16.0)
        .embed_renderer(ToggleRenderer);
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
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

    // BODY click (well right of the 10px chrome): the hook toggles the
    // payload and the row re-measures 40 → 80 (blue ink reaches deeper).
    let embed_y = PAD + 24.0 + 8.0 + 20.0;
    let deep_probe_y = (PAD + 24.0 + 8.0 + 65.0) as u32;
    assert!(
        !region_has_pixel_like(
            &mut h,
            (PAD as u32 + 4, deep_probe_y),
            (PAD as u32 + 200, deep_probe_y + 6),
            [0x00, 0x80, 0xFF, 0xFF],
            4
        ),
        "short row: no blue ink 65px into the band yet"
    );
    h.click_at(openapp_geo::space::Point::new(PAD + 120.0, embed_y));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(payload.clicks.get(), 1, "the body click reached the hook");
    assert!(payload.tall.get(), "the payload toggled");
    assert!(
        region_has_pixel_like(
            &mut h,
            (PAD as u32 + 4, deep_probe_y),
            (PAD as u32 + 200, deep_probe_y + 6),
            [0x00, 0x80, 0xFF, 0xFF],
            4
        ),
        "Changed must re-measure: the tall row's blue ink reaches 65px deep"
    );
    // No block selection happened (the hook consumed the click).
    assert!(
        !region_has_pixel_like(
            &mut h,
            (PAD as u32 - 6, 30),
            (PAD as u32 + 320, 160),
            light_block_outline(),
            8
        ),
        "a consumed click must not also select the block"
    );

    // CHROME click (inside the left 10px): Ignored → slice-10 selection.
    h.click_at(openapp_geo::space::Point::new(PAD + 4.0, embed_y));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        payload.clicks.get(),
        1,
        "chrome clicks bypass the hook body arm"
    );
    assert!(
        region_has_pixel_like(
            &mut h,
            (PAD as u32 - 6, 30),
            (PAD as u32 + 320, 160),
            light_block_outline(),
            8
        ),
        "an Ignored click falls through to block selection (outline)"
    );
}

// ── slice 12: embed resize handles ──────────────────────────────────

/// Resizable fixture: height in the payload, app-clamped to ≥24. The
/// default `handle` (Ignored) keeps clicks selecting the block.
struct SizedEmbed {
    height: std::cell::Cell<f32>,
}
struct SizedRenderer;
impl openapp_text::DocEmbedRenderer for SizedRenderer {
    fn measure(&self, payload: &dyn std::any::Any, _wrap: f32) -> f32 {
        payload
            .downcast_ref::<SizedEmbed>()
            .map_or(24.0, |s| s.height.get())
    }
    fn paint(
        &self,
        _payload: &dyn std::any::Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        ctx.painter.fill_rect(
            bounds,
            &openapp_paint::Paint::Solid(openapp_paint::Color::rgb(0xFF, 0xA5, 0x00)),
        );
    }
    fn offers_resize_handles(&self, _payload: &dyn std::any::Any) -> bool {
        true
    }
    /// Card R5 pure clamp: store NOTHING — the editor writes the accepted
    /// box into the model. Floor the height at 24, clamp width to wrap.
    fn resize(
        &self,
        payload: &dyn std::any::Any,
        requested: openapp_geo::Size,
        wrap_width: f32,
    ) -> Option<openapp_geo::Size> {
        let _ = payload.downcast_ref::<SizedEmbed>()?;
        Some(openapp_geo::Size {
            width: requested.width.min(wrap_width),
            height: requested.height.max(24.0),
        })
    }
}

/// Matching pixel ys in one column — geometry derivation for the
/// resize gates (row heights are font facts the test must not assume).
fn col_scan(
    h: &mut HeadlessHarness<WidgetApp>,
    x: u32,
    (y0, y1): (u32, u32),
    target: [u8; 4],
    tol: u8,
) -> Vec<u32> {
    (y0..y1)
        .filter(|&y| {
            let p = h.pixel_at(x, y);
            p.iter()
                .zip(target.iter())
                .all(|(a, b)| a.abs_diff(*b) <= tol)
        })
        .collect()
}

#[test]
fn selected_resizable_embed_offers_a_handle_and_drag_resizes() {
    let payload = Rc::new(SizedEmbed {
        height: std::cell::Cell::new(40.0),
    });
    let model = {
        let mut m = RichDocModel::new();
        m.push_paragraph("aaa", RichStyle::plain());
        m.push_paragraph("bbb", RichStyle::plain());
        m.insert_embed_after(
            openapp_text::DocCaret {
                block: 0,
                pos: openapp_text::BytePos(0),
            },
            payload.clone() as Rc<dyn std::any::Any>,
        );
        openapp_text::SharedRichDocModel::new(m)
    };
    let area = rich_doc_area_shared(model.clone())
        .font_size(16.0)
        .embed_renderer(SizedRenderer);
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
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

    // Derive the embed row's bounds from its own orange ink (left of
    // the center handle) — row heights are font facts, not constants.
    const ORANGE: [u8; 4] = [0xFF, 0xA5, 0x00, 0xFF];
    let probe_x = PAD as u32 + 30;
    let orange = col_scan(&mut h, probe_x, (0, 300), ORANGE, 6);
    assert!(!orange.is_empty(), "the embed row must paint");
    let (row_top, row_bottom) = (orange[0] as f32, (*orange.last().unwrap() + 1) as f32);

    // Select the embed (default hook ignores -> slice-10 selection).
    h.click_at(openapp_geo::space::Point::new(
        PAD + 60.0,
        (row_top + row_bottom) / 2.0,
    ));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // The bottom-right handle square straddles the box's bottom-right
    // corner (w5-177; was the bottom-centre square): blue ink strictly
    // INSIDE the row just left of the corner (the outline stroke sits
    // outside). A display-less embed's box spans the whole wrap.
    let corner_x = PAD + (WIN.width - 2.0 * PAD);
    let in_row = col_scan(
        &mut h,
        corner_x as u32 - 2,
        (row_bottom as u32 - 3, row_bottom as u32 - 1),
        light_block_outline(),
        8,
    );
    assert!(
        !in_row.is_empty(),
        "a selected resizable embed must paint its bottom-right corner handle"
    );
    let center_x = corner_x - 1.0;

    // A window resize moves the selected embed handle away from the
    // stationary pointer. Presentation must follow prepared geometry alone.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(center_x, row_bottom - 1.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseMove {
                pos,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    let current_cursor = |h: &HeadlessHarness<WidgetApp>| {
        h.app()
            .runtime(openapp_platform::WindowId::MAIN)
            .unwrap()
            .last_resolved_cursor()
    };
    assert_eq!(current_cursor(&h), openapp_platform::CursorIcon::NwseResize);
    h.resize(Size {
        width: WIN.width + 160.0,
        height: WIN.height,
    });
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(current_cursor(&h), openapp_platform::CursorIcon::IBeam);
    h.resize(WIN);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(current_cursor(&h), openapp_platform::CursorIcon::NwseResize);

    // Grab the handle at the row bottom and drag 30px down: per-move
    // resize through the app (40 -> ~70), re-measured live.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(center_x, row_bottom - 1.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(center_x, row_bottom - 1.0 + 30.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseMove {
                pos,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(center_x, row_bottom - 1.0 + 30.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // Card R5: the accepted box lands in the MODEL display, not the payload.
    let embed_h = |m: &openapp_text::SharedRichDocModel| -> f32 {
        m.borrow()
            .block(1)
            .as_embed()
            .unwrap()
            .display()
            .unwrap()
            .height
    };
    let final_h = embed_h(&model);
    assert!(
        (final_h - 70.0).abs() < 1.5,
        "drag +30 must resize 40 -> ~70, got {final_h}"
    );
    // The row really re-measured: orange ink ~20px below the old bottom.
    let deeper = col_scan(
        &mut h,
        probe_x,
        (row_bottom as u32 + 15, row_bottom as u32 + 25),
        ORANGE,
        6,
    );
    assert!(
        !deeper.is_empty(),
        "the resized row must paint its new height"
    );

    // The app's clamp holds: grab the MOVED handle, drag far upward ->
    // floor at 24.
    let new_bottom = row_top + embed_h(&model);
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(center_x, new_bottom - 1.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(center_x, row_top - 300.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseMove {
                pos,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(center_x, row_top - 300.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(embed_h(&model), 24.0, "the app's min clamp bounds the drag");
}

#[test]
fn non_resizable_embed_gets_no_handle() {
    let model = {
        let mut m = RichDocModel::new();
        m.push_paragraph("aaa", RichStyle::plain());
        m.push_paragraph("bbb", RichStyle::plain());
        m.insert_embed_after(
            openapp_text::DocCaret {
                block: 0,
                pos: openapp_text::BytePos(0),
            },
            Rc::new(TestEmbed),
        );
        openapp_text::SharedRichDocModel::new(m)
    };
    let area = rich_doc_area_shared(model.clone())
        .font_size(16.0)
        .embed_renderer(TestEmbedRenderer);
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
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
    // Derive the (magenta) embed row's bounds, select it, and assert
    // NO handle ink strictly inside the row at center.
    const MAGENTA: [u8; 4] = [0xFF, 0x00, 0xFF, 0xFF];
    let probe_x = PAD as u32 + 30;
    let magenta = col_scan(&mut h, probe_x, (0, 300), MAGENTA, 4);
    assert!(!magenta.is_empty(), "the embed row must paint");
    let (row_top, row_bottom) = (magenta[0], *magenta.last().unwrap() + 1);
    h.click_at(openapp_geo::space::Point::new(
        PAD + 60.0,
        (row_top + row_bottom) as f32 / 2.0,
    ));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let wrap_right = (PAD + (WIN.width - 2.0 * PAD)) as u32;
    for x in [PAD as u32 + 2, wrap_right - 2] {
        let in_row = col_scan(
            &mut h,
            x,
            (row_bottom - 3, row_bottom - 1),
            light_block_outline(),
            8,
        );
        assert!(
            in_row.is_empty(),
            "a non-resizable embed must not paint a handle (blue at x={x}, {in_row:?})"
        );
    }
}

// ── slice 14: overlay scrollbar + scroll-to-caret ───────────────────

/// 60 paragraphs — comfortably overflows the 500px viewport.
fn long_model() -> openapp_text::SharedRichDocModel {
    let paras: Vec<String> = (0..60)
        .map(|i| format!("paragraph number {i} with words"))
        .collect();
    let refs: Vec<&str> = paras.iter().map(|s| s.as_str()).collect();
    seeded_model(&refs)
}

/// The runtime's stock thumb (w5-14c: the `scroll_thumb` role over the
/// white surface ≈ grey 127; measured) anywhere in the right-edge band. The
/// pre-w5-14c 0x66-alpha thumb was grey 153 — w5-81 found this helper still
/// matching it only on an anti-aliased thumb edge, which a thumb at offset 0
/// does not have.
fn thumb_visible(h: &mut HeadlessHarness<WidgetApp>) -> bool {
    region_has_pixel_like(
        h,
        (WIN.width as u32 - 9, 2),
        (WIN.width as u32 - 3, WIN.height as u32 - 2),
        [127, 127, 127, 255],
        10,
    )
}

#[test]
fn wheel_scroll_shows_the_thumb_and_drag_scrolls() {
    let model = long_model();
    let mut h = harness_over(model);
    // w5-81 — the overflowing document's bar flashes on appearance, then
    // hides with no activity.
    assert!(thumb_visible(&mut h), "the bar flashes on appearance");
    let _ = h.advance(std::time::Duration::from_secs(3));
    assert!(
        !thumb_visible(&mut h),
        "the bar is hidden after the appearance window (no activity)"
    );

    // Wheel activity shows the overlay thumb at the top.
    {
        let _ = h.dispatch_event(&UiEvent::Scroll {
            pos: openapp_geo::space::Point::new(300.0, 200.0),
            delta_x: 0.0,
            delta_y: 40.0,
            modifiers: Modifiers::default(),
            phase: openapp_platform::ScrollPhase::Moved,
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(thumb_visible(&mut h), "scroll activity must show the thumb");

    // Grab the thumb near the top and drag far down: the view scrolls
    // (the top strip's pixels change).
    let before = strip(&mut h, 40);
    let x = WIN.width - 6.0;
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(x, 30.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(x, 300.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseMove {
                pos,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(x, 300.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let after = strip(&mut h, 40);
    assert_ne!(before, after, "a thumb drag must scroll the view");
}

#[test]
fn caret_motion_pulls_the_view_scroll_to_caret() {
    openapp_text::test_font::install_test_font(); // dev-05b: bundled faces, host-independent
    let model = long_model();
    let mut h = harness_over(model.clone());

    // Caret to the document start, then walk DOWN well past the
    // viewport: each ArrowDown that would leave the viewport pulls the
    // view along, so the frame ends scrolled.
    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let before = strip(&mut h, 40);
    for _ in 0..30 {
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::ArrowDown;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };
    }
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let after = strip(&mut h, 40);
    assert_ne!(
        before, after,
        "walking the caret below the viewport must scroll the view"
    );

    // And typing lands where the caret is — i.e. the caret is REAL and
    // on-screen after the pull (paragraph 30 gains the X).
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "X".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let text = model.borrow().full_text();
    assert!(
        text.contains("Xparagraph number 30") || text.contains("paragraph number 30 with wordsX"),
        "the keystroke must land in paragraph 30, got …{:?}…",
        text.lines().nth(30)
    );
}

// ── slice 15: shortcuts ─────────────────────────────────────────────

#[allow(unused_imports)]
use openapp_text::StyledTextModel as _;

#[test]
fn cmd_b_toggles_bold_over_the_selection_toolbar_convention() {
    let model = seeded_model(&["hello world"]);
    let mut h = harness_over(model.clone());
    // Select "hello" (click start, ⇧→ ×5).
    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    for _ in 0..5 {
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::ArrowRight;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE.with_shift(true),
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };
    }
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = "b";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.into()),
                modifiers: primary(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let m = model.borrow();
        let t = m.paragraph(0).text();
        let (_, s) = t
            .runs_in(openapp_text::BytePos(0)..openapp_text::BytePos(5))
            .next()
            .unwrap();
        assert!(s.bold, "⌘B must bold the selection");
        let (_, tail) = t
            .runs_in(openapp_text::BytePos(6)..openapp_text::BytePos(11))
            .next()
            .unwrap();
        assert!(!tail.bold, "outside the selection stays plain");
    }
    // Second ⌘B (all-set) clears; one ⌘Z brings it back.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = "b";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.into()),
                modifiers: primary(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let m = model.borrow();
        let t = m.paragraph(0).text();
        let (_, s) = t
            .runs_in(openapp_text::BytePos(0)..openapp_text::BytePos(5))
            .next()
            .unwrap();
        assert!(!s.bold, "all-set ⌘B clears");
    }
    // Collapsed caret: ⌘B is a version-silent no-op (pending style is
    // the recorded follow-on).
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowRight;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    let v = model.borrow().version();
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = "b";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.into()),
                modifiers: primary(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(model.borrow().version(), v, "collapsed ⌘B must be a no-op");
}

#[test]
fn alignment_and_font_size_shortcuts_hit_the_caret_paragraph() {
    let model = seeded_model(&["first", "second"]);
    let mut h = harness_over(model.clone());
    // Caret into paragraph 2.
    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 32.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = "e";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.into()),
                modifiers: primary().with_shift(true),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().paragraph(1).props().align,
        openapp_style::TextAlign::Center,
        "⌘⇧E centers the caret's paragraph"
    );
    assert_eq!(
        model.borrow().paragraph(0).props().align,
        openapp_style::TextAlign::Start,
        "the other paragraph is untouched"
    );
    // Font-size step: base 16 → 17 → back to 16.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = ".";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.into()),
                modifiers: primary().with_shift(true),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().paragraph(1).props().font_size,
        Some(17.0),
        "⌘⇧. steps up"
    );
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = ",";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.into()),
                modifiers: primary().with_shift(true),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().paragraph(1).props().font_size,
        Some(16.0),
        "⌘⇧, steps down"
    );
}

#[test]
fn cmd_arrows_home_end_and_page_jumps_navigate() {
    let model = seeded_model(&["alpha beta", "gamma delta", "closing"]);
    let mut h = harness_over(model.clone());
    // Caret mid-paragraph-2 (click its start, → ×3).
    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 32.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    for _ in 0..3 {
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::ArrowRight;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };
    }
    // ⌘→ = paragraph end (typing appends to "gamma delta").
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowRight;
            let k: Key = __w606_input_0;
            boundary_input::boundary_event(k, Modifiers::ACCELERATOR)
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "1".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(model.borrow().paragraph(1).text().as_str(), "gamma delta1");
    // Home = paragraph start.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Home;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "2".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(model.borrow().paragraph(1).text().as_str(), "2gamma delta1");
    // ⌘↓ = document end; ⌘↑ = document start.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowDown;
            let k: Key = __w606_input_0;
            boundary_input::boundary_event(k, Modifiers::ACCELERATOR)
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "3".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(model.borrow().paragraph(2).text().as_str(), "closing3");
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowUp;
            let k: Key = __w606_input_0;
            boundary_input::boundary_event(k, Modifiers::ACCELERATOR)
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "4".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(model.borrow().paragraph(0).text().as_str(), "4alpha beta");

    // PageDown on a LONG doc: the caret jumps far from the top (the
    // keystroke lands well past paragraph 5) and the view followed.
    let long = long_model();
    let mut h2 = harness_over(long.clone());
    h2.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h2.now();
        for _ in 0..__w606_frame_count {
            let _ = h2.tick();
        }
    };
    {
        let _ = h2.dispatch_event(&{
            let __w606_input_0 = Key::PageDown;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h2.tick()
    };
    {
        let _ = h2.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "X".into() }.build(),
        );
        h2.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h2.now();
        for _ in 0..__w606_frame_count {
            let _ = h2.tick();
        }
    };
    let text = long.borrow().full_text();
    let hit = text.lines().position(|l| l.contains('X')).unwrap();
    assert!(
        hit > 5,
        "PageDown must jump about a viewport, landed in line {hit}"
    );
}

// ── slice 16: format command API (RichDocAreaHandle) ────────────────

#[test]
fn handle_drives_formats_and_reads_caret_state_back() {
    let model = seeded_model(&["hello world"]);
    let area = rich_doc_area_shared(model.clone()).font_size(16.0);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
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

    // Programmatic select-all + bold: the model mutates AND the frame
    // repaints through the shared signals (no widget event involved).
    let before = strip(&mut h, PAD as u32 + 8);
    handle.select_all();
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    handle.toggle_format(openapp_text::RunFormat::Bold);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let m = model.borrow();
        let t = m.paragraph(0).text();
        let (_, s) = t
            .runs_in(openapp_text::BytePos(0)..openapp_text::BytePos(11))
            .next()
            .unwrap();
        assert!(s.bold, "handle.toggle_format must bold the selection");
    }
    let after = strip(&mut h, PAD as u32 + 8);
    assert_ne!(
        before, after,
        "the handle edit must repaint through the signals"
    );
    assert!(
        handle.caret_format().bold.is_on(),
        "read-back reflects the toggle"
    );

    // Paragraph ops + read-back.
    handle.set_alignment(openapp_style::TextAlign::Center);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.caret_format().align,
        Some(openapp_style::TextAlign::Center)
    );
    handle.step_paragraph_font_size(2.0);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.caret_format().paragraph_font_size,
        Some(18.0),
        "16 (base) + 2"
    );
    handle.toggle_list(openapp_text::ListStyle::Bullet);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.caret_format().list,
        Some(openapp_text::ListStyle::Bullet)
    );

    // The handle's undo unwinds ITS OWN ops one step at a time — the
    // same history the keyboard uses.
    assert!(handle.undo(), "undo the list toggle");
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.caret_format().list,
        Some(openapp_text::ListStyle::None)
    );
    assert!(handle.undo(), "undo the font-size step");
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(handle.caret_format().paragraph_font_size, Some(16.0));
    assert!(handle.redo(), "redo re-applies");
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(handle.caret_format().paragraph_font_size, Some(18.0));
}

#[test]
fn caret_format_probes_the_char_before_the_caret() {
    let model = seeded_model(&["plain BOLD tail"]);
    model.borrow_mut().toggle_run_format(
        openapp_text::DocCaret {
            block: 0,
            pos: openapp_text::BytePos(6),
        },
        openapp_text::DocCaret {
            block: 0,
            pos: openapp_text::BytePos(10),
        },
        openapp_text::RunFormat::Bold,
    );
    let area = rich_doc_area_shared(model.clone()).font_size(16.0);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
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

    // Caret at the document start: nothing before it → plain.
    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        !handle.caret_format().bold.is_on(),
        "start-of-doc probes the first char"
    );

    // Walk INTO the bold run (after 'B', byte 7): the char before the
    // caret is bold.
    for _ in 0..7 {
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::ArrowRight;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };
    }
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        handle.caret_format().bold.is_on(),
        "mid-run caret probes its left neighbor"
    );
}

#[test]
fn caret_format_selection_reads_mixed_tri_state() {
    use openapp_text::{BytePos, DocCaret, FormatState, ListStyle, RunFormat};

    // "plain BOLD tail" with bold over [6..10); a second paragraph
    // that disagrees on BOTH paragraph props (centered + bulleted).
    let model = seeded_model(&["plain BOLD tail", "second para"]);
    {
        let mut m = model.borrow_mut();
        m.toggle_run_format(
            DocCaret {
                block: 0,
                pos: BytePos(6),
            },
            DocCaret {
                block: 0,
                pos: BytePos(10),
            },
            RunFormat::Bold,
        );
        let p1 = DocCaret {
            block: 1,
            pos: BytePos(0),
        };
        m.set_alignment(p1, p1, openapp_style::TextAlign::Center);
        m.toggle_list(p1, p1, ListStyle::Bullet);
    }
    let area = rich_doc_area_shared(model.clone()).font_size(16.0);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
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

    // Extend from the document start across "plain " INTO the bold
    // run: the span mixes plain and bold characters.
    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    for _ in 0..8 {
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::ArrowRight;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE.with_shift(true),
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };
    }
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let fmt = handle.caret_format();
    assert_eq!(
        fmt.bold,
        FormatState::Mixed,
        "span crosses plain + bold runs"
    );
    assert_eq!(
        fmt.italic,
        FormatState::Off,
        "no italic anywhere in the span"
    );
    assert_eq!(
        fmt.align,
        Some(openapp_style::TextAlign::Start),
        "one spanned paragraph → its (default) alignment"
    );
    assert_eq!(
        fmt.list,
        Some(ListStyle::None),
        "one spanned paragraph → its list state"
    );

    // Entirely INSIDE the bold run ([6..10)): uniformly On, and the
    // single spanned paragraph's props read back concrete.
    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    for _ in 0..6 {
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::ArrowRight;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };
    }
    for _ in 0..4 {
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::ArrowRight;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE.with_shift(true),
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };
    }
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let fmt = handle.caret_format();
    assert_eq!(
        fmt.bold,
        FormatState::On,
        "span entirely inside the bold run"
    );
    assert_eq!(fmt.strikethrough, FormatState::Off);
    assert_eq!(
        fmt.paragraph_font_size,
        Some(16.0),
        "uniform effective size (widget base)"
    );

    // Select-all: the two paragraphs disagree on alignment AND list →
    // the paragraph props read MIXED (None); bold spans mixed runs.
    handle.select_all();
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let fmt = handle.caret_format();
    assert_eq!(fmt.bold, FormatState::Mixed);
    assert_eq!(
        fmt.align, None,
        "Start vs Center across the selection reads mixed"
    );
    assert_eq!(
        fmt.list, None,
        "None vs Bullet across the selection reads mixed"
    );
    assert_eq!(
        fmt.paragraph_font_size,
        Some(16.0),
        "both paragraphs ride the same base size"
    );

    // Collapsed caret: never Mixed — the char-before-caret convention
    // still produces concrete states.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowRight;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let fmt = handle.caret_format();
    assert_ne!(
        fmt.bold,
        FormatState::Mixed,
        "collapsed carets are never mixed"
    );
    assert!(fmt.align.is_some() && fmt.list.is_some() && fmt.paragraph_font_size.is_some());
}

// ── slice 18: nested list levels ────────────────────────────────────

#[test]
fn tab_nests_shift_tab_unnests_and_backspace_outdents_first() {
    let model = seeded_model(&["one", "sub", "two"]);
    {
        let mut m = model.borrow_mut();
        m.toggle_list(
            openapp_text::DocCaret {
                block: 0,
                pos: openapp_text::BytePos(0),
            },
            openapp_text::DocCaret {
                block: 2,
                pos: openapp_text::BytePos(0),
            },
            openapp_text::ListStyle::Numbered,
        );
    }
    let mut h = harness_over(model.clone());

    // Caret into "sub" (item 2), Tab: it nests one level and the
    // numbering re-derives (1. / 1. / 2. — the parent count survives).
    h.click_at(openapp_geo::space::Point::new(PAD + 30.0, PAD + 32.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Tab;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().paragraph(1).props().list_level,
        1,
        "Tab nests"
    );
    assert_eq!(
        model.borrow().paragraph(2).props().list_level,
        0,
        "only the caret item nested"
    );

    // ⇧Tab un-nests back to level 0.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Tab;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::NONE.with_shift(true),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().paragraph(1).props().list_level,
        0,
        "⇧Tab un-nests"
    );

    // Backspace at the item's start: nest again, then Home + Backspace
    // outdents (level 1 → 0, still a list); a second Backspace at
    // level 0 unmarks; a third merges.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Tab;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Home;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Backspace;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let m = model.borrow();
        assert_eq!(
            m.paragraph(1).props().list_level,
            0,
            "Backspace outdents first"
        );
        assert_eq!(
            m.paragraph(1).props().list,
            openapp_text::ListStyle::Numbered
        );
    }
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Backspace;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().paragraph(1).props().list,
        openapp_text::ListStyle::None,
        "level-0 Backspace unmarks"
    );
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Backspace;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().block_count(),
        2,
        "the third Backspace merges"
    );

    // A non-list caret's Tab INSERTS a tab character (bug-pass 3
    // convention; the dedicated gate covers it in detail) — ⇧Tab stays
    // Ignored so reverse focus traversal survives.
    let plain = seeded_model(&["plain"]);
    let mut h2 = harness_over(plain.clone());
    h2.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h2.now();
        for _ in 0..__w606_frame_count {
            let _ = h2.tick();
        }
    };
    {
        let _ = h2.dispatch_event(&{
            let __w606_input_0 = Key::Tab;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h2.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h2.now();
        for _ in 0..__w606_frame_count {
            let _ = h2.tick();
        }
    };
    assert!(
        plain.borrow().paragraph(0).text().as_str().contains('\t'),
        "non-list Tab inserts a tab"
    );
    let v = plain.borrow().version();
    {
        let _ = h2.dispatch_event(&{
            let __w606_input_0 = Key::Tab;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::NONE.with_shift(true),
                repeat: false,
            }
            .build()
        });
        h2.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h2.now();
        for _ in 0..__w606_frame_count {
            let _ = h2.tick();
        }
    };
    assert_eq!(plain.borrow().version(), v, "non-list ⇧Tab must not edit");
}

// ── slice 19: pending-style-at-caret ────────────────────────────────

#[test]
fn collapsed_cmd_b_arms_pending_style_for_the_next_keystroke() {
    let model = seeded_model(&["hello"]);
    let area = rich_doc_area_shared(model.clone()).font_size(16.0);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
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

    // Caret to the paragraph end; collapsed ⌘B arms — the read-back
    // flips BEFORE any text exists.
    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::End;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    assert!(!handle.caret_format().bold.is_on());
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = "b";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.into()),
                modifiers: primary(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        handle.caret_format().bold.is_on(),
        "pending flips the read-back"
    );

    // The next keystrokes come out bold (D1 carries it through the
    // second char); the earlier text stays plain.
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "X".into() }.build(),
        );
        h.tick()
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "Y".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let m = model.borrow();
        let t = m.paragraph(0).text();
        assert_eq!(t.as_str(), "helloXY");
        let (_, plain) = t
            .runs_in(openapp_text::BytePos(0)..openapp_text::BytePos(5))
            .next()
            .unwrap();
        assert!(!plain.bold, "existing text stays plain");
        let (_, bold) = t
            .runs_in(openapp_text::BytePos(5)..openapp_text::BytePos(7))
            .next()
            .unwrap();
        assert!(
            bold.bold,
            "the armed style styles the insertion (and D1 carries on)"
        );
    }
    // ONE undo removes the styled insertion whole.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = "z";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.into()),
                modifiers: primary(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(model.borrow().paragraph(0).text().as_str(), "hello");

    // Arm + disarm (⌘B ⌘B) → the next keystroke is plain; arm + MOVE
    // (stale anchor) → also plain.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::End;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = "b";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.into()),
                modifiers: primary(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = "b";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.into()),
                modifiers: primary(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "p".into() }.build(),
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
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = "b";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.into()),
                modifiers: primary(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowLeft;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowRight;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "q".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let m = model.borrow();
    let len = m.paragraph(0).len();
    let t = m.paragraph(0).text();
    let (_, tail) = t
        .runs_in(openapp_text::BytePos(len.0 - 2)..len)
        .next()
        .unwrap();
    assert!(
        !tail.bold,
        "disarmed and stale-anchored pendings must both leave typing plain"
    );
}

// ── bug-pass 2 (post-smoke): multi-click, caret-vs-selection,
//    Backspace justification reset ───────────────────────────────────

#[test]
fn double_click_selects_word_triple_selects_paragraph() {
    let model = seeded_model(&["alpha beta gamma"]);
    let mut h = harness_over(model.clone());
    // Land inside "beta" (chars ~6-9): double-click, then type over it.
    let in_beta = openapp_geo::space::Point::new(PAD + 58.0, PAD + 8.0);
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = in_beta;
            let __w606_input_1 = 1;
            let pos: Point = __w606_input_0;
            let count: u8 = __w606_input_1;
            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: count,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: in_beta,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build(),
        );
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = in_beta;
            let __w606_input_1 = 2;
            let pos: Point = __w606_input_0;
            let count: u8 = __w606_input_1;
            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: count,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "X".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().paragraph(0).text().as_str(),
        "alpha X gamma",
        "double-click selected exactly the word under the press"
    );

    // Triple-click takes the whole paragraph.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = in_beta;
            let __w606_input_1 = 3;
            let pos: Point = __w606_input_0;
            let count: u8 = __w606_input_1;
            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: count,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: "fresh".into(),
            }
            .build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().paragraph(0).text().as_str(),
        "fresh",
        "triple-click selected the whole paragraph"
    );
}

#[test]
fn a_live_selection_hides_the_caret_bar() {
    let model = seeded_model(&["hello world"]);
    let mut h = harness_over(model);
    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let rt_caret = |h: &HeadlessHarness<WidgetApp>| {
        h.app()
            .runtime(openapp_platform::WindowId::MAIN)
            .expect("MAIN runtime")
            .focused_caret_window_rect_for_test()
    };
    assert!(rt_caret(&h).is_some(), "collapsed caret publishes its bar");
    // Extend a selection: the bar (and its CaretView cell) must null.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowRight;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::NONE.with_shift(true),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        rt_caret(&h).is_none(),
        "a live selection hides the caret bar"
    );
    // Collapse: the bar returns.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::ArrowRight;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        rt_caret(&h).is_some(),
        "collapsing the selection restores the bar"
    );
}

#[test]
fn backspace_at_start_of_aligned_paragraph_resets_justification_first() {
    let model = seeded_model(&["title line", "body"]);
    {
        let mut m = model.borrow_mut();
        let c = openapp_text::DocCaret {
            block: 0,
            pos: openapp_text::BytePos(0),
        };
        m.set_alignment(c, c, openapp_text::TextAlign::Center);
    }
    let mut h = harness_over(model.clone());
    h.click_at(openapp_geo::space::Point::new(PAD + 200.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Home;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Backspace;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let m = model.borrow();
        assert_eq!(
            m.paragraph(0).props().align,
            openapp_text::TextAlign::Start,
            "Backspace at the start of a centered paragraph un-centers it"
        );
        assert_eq!(
            m.paragraph(0).text().as_str(),
            "title line",
            "text untouched"
        );
        assert_eq!(m.block_count(), 2, "no merge on the reset press");
    }
    // The block is already at Start now — the doc-start Backspace no-ops.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Backspace;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().block_count(),
        2,
        "doc-start Backspace still no-ops"
    );
}

#[test]
fn shifted_shortcuts_match_the_windowed_uppercase_delivery() {
    // The real macOS window delivers ⌘⇧E as Character("E") — uppercase.
    // (The earlier gates typed lowercase, which is why ⌘⇧E/L/R worked
    // headless but not in the app.)
    let model = seeded_model(&["align me"]);
    let mut h = harness_over(model.clone());
    h.click_at(openapp_geo::space::Point::new(PAD + 10.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let upper = |c: &str| {
        openapp_platform::input_recipe::KeyDown {
            key: Key::Character(c.into()),
            modifiers: primary().with_shift(true),
            repeat: false,
        }
        .build()
    };
    {
        let _ = h.dispatch_event(&upper("E"));
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().paragraph(0).props().align,
        openapp_text::TextAlign::Center,
        "uppercase ⌘⇧E centers"
    );
    {
        let _ = h.dispatch_event(&upper("R"));
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().paragraph(0).props().align,
        openapp_text::TextAlign::End
    );
    {
        let _ = h.dispatch_event(&upper("L"));
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().paragraph(0).props().align,
        openapp_text::TextAlign::Start
    );
    // ⇧⌘Z redo and ⌘⇧X strikethrough ride the same normalization: type,
    // undo, then UPPERCASE-Z redo must restore.
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "!".into() }.build(),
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
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = "z";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.into()),
                modifiers: primary(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(model.borrow().paragraph(0).text().as_str(), "align me");
    {
        let _ = h.dispatch_event(&upper("Z"));
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        model.borrow().paragraph(0).text().as_str().contains('!'),
        "uppercase ⇧⌘Z redoes"
    );
}

// ── bug-pass 3: tab insertion, caret cache after alignment, and
//    granularity-stable multi-click drags ──────────────────────────

#[test]
fn tab_outside_a_list_inserts_a_tab_character() {
    let model = seeded_model(&["hello world"]);
    let mut h = harness_over(model.clone());
    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::End;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Tab;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().paragraph(0).text().as_str(),
        "hello world\t",
        "non-list Tab inserts a literal tab"
    );
    // Mid-paragraph too, and undo removes it.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Home;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Tab;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().paragraph(0).text().as_str(),
        "\thello world\t"
    );
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = "z";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.into()),
                modifiers: primary(),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

#[test]
fn alignment_shortcut_moves_the_caret_bar_immediately() {
    let model = seeded_model(&["short line"]);
    let mut h = harness_over(model);
    h.click_at(openapp_geo::space::Point::new(PAD + 30.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let rt_caret = |h: &HeadlessHarness<WidgetApp>| {
        h.app()
            .runtime(openapp_platform::WindowId::MAIN)
            .expect("MAIN runtime")
            .focused_caret_window_rect_for_test()
            .expect("caret published")
    };
    let before = rt_caret(&h);
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = "e";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.into()),
                modifiers: primary().with_shift(true),
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let after = rt_caret(&h);
    assert!(
        (after.origin.x - before.origin.x).abs() > 10.0,
        "centering must move the published caret bar in the SAME frame \
         (was {} → {})",
        before.origin.x,
        after.origin.x
    );
}

#[test]
fn word_drag_keeps_word_granularity_and_micro_movement_keeps_the_word() {
    let model = seeded_model(&["alpha beta gamma"]);
    let mut h = harness_over(model.clone());
    let in_beta = openapp_geo::space::Point::new(PAD + 58.0, PAD + 8.0);
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = in_beta;
            let __w606_input_1 = 2;
            let pos: Point = __w606_input_0;
            let count: u8 = __w606_input_1;
            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: count,
            }
            .build()
        });
        h.tick()
    };
    // Micro-movement BEFORE MouseUp (the flicker repro): 2px right.
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::space::Point::new(in_beta.x + 2.0, in_beta.y),
                modifiers: Modifiers::default(),
            }
            .build(),
        );
        h.tick()
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: openapp_geo::space::Point::new(in_beta.x + 2.0, in_beta.y),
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
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "X".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        model.borrow().paragraph(0).text().as_str(),
        "alpha X gamma",
        "the micro-moved double-click still replaces the WHOLE word"
    );

    // A REAL word-drag: double-click "alpha"-area then drag into
    // "gamma" — the selection must snap to whole words.
    let model2 = seeded_model(&["alpha beta gamma"]);
    let mut h2 = harness_over(model2.clone());
    let in_alpha = openapp_geo::space::Point::new(PAD + 15.0, PAD + 8.0);
    let in_gamma = openapp_geo::space::Point::new(PAD + 120.0, PAD + 8.0);
    {
        let _ = h2.dispatch_event(&{
            let __w606_input_0 = in_alpha;
            let __w606_input_1 = 2;
            let pos: Point = __w606_input_0;
            let count: u8 = __w606_input_1;
            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: count,
            }
            .build()
        });
        h2.tick()
    };
    {
        let _ = h2.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: in_gamma,
                modifiers: Modifiers::default(),
            }
            .build(),
        );
        h2.tick()
    };
    {
        let _ = h2.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: in_gamma,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build(),
        );
        h2.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h2.now();
        for _ in 0..__w606_frame_count {
            let _ = h2.tick();
        }
    };
    {
        let _ = h2.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "Y".into() }.build(),
        );
        h2.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h2.now();
        for _ in 0..__w606_frame_count {
            let _ = h2.tick();
        }
    };
    assert_eq!(
        model2.borrow().paragraph(0).text().as_str(),
        "Y",
        "a word-granularity drag to the last word swallows all three words"
    );
}

// ── Card EN (IME default-DENY) at the document tier ────────────────

#[test]
fn rich_doc_area_declares_accepts_text_input() {
    // `Widget::accepts_text_input` defaults to FALSE (Card EN
    // default-DENY): a focused editor that fails to declare `-> true`
    // gets `set_ime_allowed(false)` — no CJK/JP/KR composition. The
    // document tier is a G18 custom editor (own model, own
    // ImeCommit/ImeComposition arms), so it MUST opt in, exactly like
    // CodeArea.
    use openapp_widget::Widget;
    let area = openapp_widgets::rich_doc_area();
    assert!(
        area.accepts_text_input(),
        "RichDocArea is an always-editable document editor — it must \
         declare accepts_text_input so the OS IME stays enabled while \
         it is focused"
    );
}

// ── bug-pass 4: scrolled content stays clipped to the editor's box ──

/// The demo's toolbar sits ABOVE the editor in a column; scrolled
/// document text must never paint over it. REDs if the paint-wide
/// save/clip_rect(bounds) pair is dropped.
#[test]
fn scrolled_text_never_bleeds_over_a_sibling_above() {
    use openapp_widget::Sizable;
    use openapp_widgets::{column, container};
    let mut m = openapp_text::RichDocModel::new();
    for i in 0..40 {
        m.push_paragraph(
            &format!("line {i} filling the scroll range"),
            openapp_text::RichStyle::plain(),
        );
    }
    let model = openapp_text::SharedRichDocModel::new(m);
    let area = rich_doc_area_shared(model).font_size(16.0);
    // A pure-white 40px header band above the editor (the editor's
    // default backdrop is white too, but its TEXT is near-black — any
    // bleed darkens header pixels).
    let header = container()
        .width(690.0)
        .height(40.0)
        .background(openapp_paint::Paint::Solid(openapp_paint::Color::rgb(
            0xFF, 0xFF, 0xFF,
        )));
    let mut h = {
        let __w606_mount_app =
            WidgetApp::new_once(move || WidgetApp::root(column().child(header).child(area)));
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
    // Scroll DEEP so text would (unclipped) straddle the header.
    for _ in 0..12 {
        {
            let _ = h.dispatch_event(&UiEvent::Scroll {
                phase: openapp_platform::ScrollPhase::Moved,
                pos: openapp_geo::space::Point::new(200.0, 300.0),
                delta_x: 0.0,
                delta_y: -60.0,
                modifiers: Modifiers::default(),
            });
            h.tick()
        };
    }
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // Every sampled pixel in the header band (rows 4..36) must stay
    // pure white — text ink there means the clip is gone.
    let mut dark = 0usize;
    for y in (4..36).step_by(4) {
        for x in (4..600).step_by(6) {
            let px = h.pixel_at(x, y);
            if px[0] < 200 || px[1] < 200 || px[2] < 200 {
                dark += 1;
            }
        }
    }
    assert_eq!(
        dark, 0,
        "scrolled document ink bled into the header band ({dark} px)"
    );
}

/// The primary-accelerator chord a real keypress produces on this host: the
/// virtual accelerator bit plus the concrete key, ⌘ on macOS and Ctrl
/// elsewhere (linux-port lplat-09). A bare `accelerator: true` is not an accelerator
/// off macOS, so a hand-built ⌘ chord would test nothing there.
fn primary() -> Modifiers {
    Modifiers::ACCELERATOR | Modifiers::accelerator_concrete(openapp_geo::Platform::current())
}
