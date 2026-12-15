//! Behavioral gates for **card T3** — the [`RichDocAreaHandle`] run-level
//! valued ops, the generalized pending-style patch, sup/sub exclusivity through
//! the handle, and the extended [`CaretFormat`] read-back.
//!
//! Same CodeArea-shipgate idiom as `rich_doc_area_scaffold_shipgate.rs`: drive
//! the PRODUCTION widget/handle through `HeadlessHarness`, observe the effect
//! through the shared `RichDocModel` (per-run styles read straight off the
//! styled string — band-aid-immune, independent of the read-back under test)
//! and through `caret_format()` where the read-back itself is the subject.
//!
//! AP#15: every assertion is on OBSERVABLE output (a run's stored color/size,
//! the typed char's style, the tri-state read-back), never on an internal a
//! trivial hack could satisfy. The pending witnesses type text and inspect the
//! RESULTING run so a no-op pending implementation fails; the exclusivity
//! witnesses assert BOTH scripts' states so a "set one, leave the other"
//! implementation fails.

use openapp_widget::Styled as _;

use openapp_geo::{Point, Size};
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers};
use openapp_text::{BytePos, RichDocModel, RichStyle, RunFormat, StyledTextModel};
use openapp_widget::WidgetApp;
use openapp_widgets::{rich_doc_area_shared, RichDocAreaHandle};

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};
/// rich_doc_area::PAD (content inset) — a click just inside it focuses the
/// widget and lands the caret in the leading paragraph.
const PAD: f32 = 16.0;

const RED: Color = Color::from_rgba_u32(0xFF_FF_00_00);
const BLUE: Color = Color::from_rgba_u32(0xFF_00_00_FF);
const YELLOW: Color = Color::from_rgba_u32(0xFF_FF_FF_00);

fn model_of(text: &str) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    if !text.is_empty() {
        m.push_paragraph(text, RichStyle::plain());
    } else {
        m.push_paragraph("", RichStyle::plain());
    }
    openapp_text::SharedRichDocModel::new(m)
}

/// Mount `model` and return the harness plus a handle sharing its state. The
/// handle is grabbed BEFORE the builder moves into the app closure (the
/// documented "call `handle()` before mounting" contract).
fn mount(
    model: openapp_text::SharedRichDocModel,
) -> (HeadlessHarness<WidgetApp>, RichDocAreaHandle) {
    let area = rich_doc_area_shared(model).font_size(16.0);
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
    // Focus the widget (keyboard/text events route only to the focused widget);
    // the click also lands the caret in the leading paragraph.
    h.click_at(Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    (h, handle)
}

/// The stored run style of the char at byte `i` in block 0 — read straight off
/// the model, independent of the read-back under test.
fn style_at(model: &openapp_text::SharedRichDocModel, i: usize) -> RichStyle {
    let m = model.borrow();
    m.paragraph(0).text().style_at(BytePos(i)).clone()
}

fn para_text(model: &openapp_text::SharedRichDocModel) -> String {
    model.borrow().paragraph(0).text().as_str().to_string()
}

fn select_all(h: &mut HeadlessHarness<WidgetApp>, handle: &RichDocAreaHandle) {
    handle.select_all();
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

// ── valued run ops over a selection: apply → read-back → undo → redo ─────────

#[test]
fn set_color_over_selection_applies_reads_back_and_undo_redo_round_trip() {
    let model = model_of("HELLO");
    let (mut h, handle) = mount(model.clone());
    select_all(&mut h, &handle);

    // Precondition: uncolored.
    assert_eq!(style_at(&model, 0).color, None);
    assert_eq!(handle.caret_format().color, None);

    handle.set_color(Some(RED));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    for i in 0..5 {
        assert_eq!(style_at(&model, i).color, Some(RED), "char {i} colored");
    }
    assert_eq!(
        handle.caret_format().color,
        Some(RED),
        "read-back reflects the op"
    );

    assert!(handle.undo(), "undo the color op");
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    for i in 0..5 {
        assert_eq!(style_at(&model, i).color, None, "undo restores char {i}");
    }
    assert_eq!(handle.caret_format().color, None);

    assert!(handle.redo(), "redo re-applies");
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(style_at(&model, 2).color, Some(RED), "redo re-colors");
    assert_eq!(handle.caret_format().color, Some(RED));
}

#[test]
fn set_highlight_over_selection_applies_reads_back_and_undo() {
    let model = model_of("HELLO");
    let (mut h, handle) = mount(model.clone());
    select_all(&mut h, &handle);

    handle.set_highlight(Some(YELLOW));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(style_at(&model, 0).highlight, Some(YELLOW));
    assert_eq!(handle.caret_format().highlight, Some(YELLOW));

    assert!(handle.undo());
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(style_at(&model, 0).highlight, None, "undo clears the wash");
    assert_eq!(handle.caret_format().highlight, None);
}

#[test]
fn set_link_over_selection_applies_reads_back_and_undo() {
    let model = model_of("HELLO");
    let (mut h, handle) = mount(model.clone());
    select_all(&mut h, &handle);

    handle.set_link(Some("https://example.com".into()));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        style_at(&model, 0).link.as_deref(),
        Some("https://example.com")
    );
    assert_eq!(
        handle.caret_format().link.as_deref(),
        Some("https://example.com")
    );

    assert!(handle.undo());
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(style_at(&model, 0).link, None, "undo clears the link");
    assert_eq!(handle.caret_format().link, None);
}

#[test]
fn set_font_family_over_selection_applies_reads_back_and_undo() {
    let model = model_of("HELLO");
    let (mut h, handle) = mount(model.clone());
    select_all(&mut h, &handle);

    handle.set_font_family(Some("Menlo".into()));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(style_at(&model, 0).font_family.as_deref(), Some("Menlo"));
    assert_eq!(handle.caret_format().font_family.as_deref(), Some("Menlo"));

    assert!(handle.undo());
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(style_at(&model, 0).font_family, None);
    assert_eq!(handle.caret_format().font_family, None);
}

#[test]
fn set_run_font_size_over_selection_applies_reads_back_and_undo() {
    let model = model_of("HELLO");
    let (mut h, handle) = mount(model.clone());
    select_all(&mut h, &handle);

    handle.set_run_font_size(Some(11.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        style_at(&model, 0).font_size,
        Some(11.0),
        "run override stored"
    );
    let fmt = handle.caret_format();
    assert_eq!(fmt.run_font_size, Some(11.0), "run-level read-back");
    // The PARAGRAPH-level effective size is unchanged (still the widget base):
    // the run override does not move the paragraph base.
    assert_eq!(
        fmt.paragraph_font_size,
        Some(16.0),
        "paragraph base unchanged by a run op"
    );

    assert!(handle.undo());
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        style_at(&model, 0).font_size,
        None,
        "undo clears the run override"
    );
    assert_eq!(handle.caret_format().run_font_size, None);
}

// ── hardening: garbage run font sizes are rejected at the door ───────────────

#[test]
fn set_run_font_size_rejects_garbage_over_selection_and_at_caret() {
    let model = model_of("HELLO");
    let (mut h, handle) = mount(model.clone());
    select_all(&mut h, &handle);
    let v0 = model.borrow().version();

    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -5.0, 0.0] {
        handle.set_run_font_size(Some(bad));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            style_at(&model, 0).font_size,
            None,
            "garbage size {bad} must not be stored"
        );
        assert_eq!(
            model.borrow().version(),
            v0,
            "garbage size {bad} must not bump the model version (no empty edit)"
        );
    }

    // A finite positive still lands (proves the guard is not just refusing
    // everything).
    handle.set_run_font_size(Some(13.5));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(style_at(&model, 0).font_size, Some(13.5));

    // At a COLLAPSED caret, garbage arms no pending assignment: the read-back
    // stays at the base and the next keystroke is unstyled.
    let model2 = model_of("");
    let (mut h2, handle2) = mount(model2.clone());
    handle2.set_run_font_size(Some(f32::NAN));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h2.now();
        for _ in 0..__w606_frame_count {
            let _ = h2.tick();
        }
    };
    assert_eq!(
        handle2.caret_format().run_font_size,
        None,
        "garbage pending size must not reflect"
    );
    {
        let __w606_input_0 = &mut h2;
        let __w606_input_1 = "A";
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let s: &str = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: s.into() }.build(),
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
    assert_eq!(
        style_at(&model2, 0).font_size,
        None,
        "garbage pending never lands"
    );
}

// ── pending valued style at a collapsed caret ───────────────────────────────

#[test]
fn pending_color_styles_the_next_insertion_but_not_text_typed_elsewhere() {
    let model = model_of("XY");
    let (mut h, handle) = mount(model.clone());
    // Caret at document start (before X): left-neighbor is nothing → plain.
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
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    handle.set_color(Some(RED));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // Read-back at the armed caret reflects the pending color BEFORE typing.
    assert_eq!(handle.caret_format().color, Some(RED), "pending reflects");

    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "A";
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let s: &str = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: s.into() }.build(),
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
    }; // "AXY"
    assert_eq!(para_text(&model), "AXY");
    assert_eq!(
        style_at(&model, 0).color,
        Some(RED),
        "the armed char is colored"
    );

    // Move the caret to the END (left-neighbor Y is plain) and type: the
    // pending was consumed by the first insertion, so this char is uncolored.
    {
        let __w606_input_0 = &mut h;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;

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
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "B";
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let s: &str = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: s.into() }.build(),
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
    }; // "AXYB"
    assert_eq!(para_text(&model), "AXYB");
    let b = para_text(&model).find('B').unwrap();
    assert_eq!(
        style_at(&model, b).color,
        None,
        "text typed elsewhere is uncolored"
    );
}

#[test]
fn pending_empty_link_never_sneaks_an_empty_href_into_a_typed_char() {
    let model = model_of("XY");
    let (mut h, handle) = mount(model.clone());
    // Caret at document start (before X): left-neighbor is nothing → plain.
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
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // Arm a pending Some("") link at the collapsed caret. The empty href must be
    // normalized to "no link" — the model tier (`set_run_link`) drops it — so
    // the char typed next carries `link: None`, byte-identical to arming nothing.
    handle.set_link(Some(String::new()));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "A";
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let s: &str = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: s.into() }.build(),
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
    }; // "AXY"
    assert_eq!(para_text(&model), "AXY");
    assert_eq!(
        style_at(&model, 0).link,
        None,
        "empty pending href never lands on the typed char"
    );
}

#[test]
fn pending_valued_reanchor_drops_the_stale_patch() {
    let model = model_of("AB");
    let (mut h, handle) = mount(model.clone());
    // Caret at start, arm a pending color there.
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
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    handle.set_color(Some(RED));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // Move the caret RIGHT (past 'A') — the pending anchor (pos 0) is now stale.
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
    assert_eq!(
        handle.caret_format().color,
        None,
        "stale pending no longer reflects"
    );

    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "Z";
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let s: &str = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: s.into() }.build(),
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
    }; // "AZB"
    assert_eq!(para_text(&model), "AZB");
    let z = para_text(&model).find('Z').unwrap();
    assert_eq!(
        style_at(&model, z).color,
        None,
        "insertion at the moved caret is unaffected by the stale pending"
    );
}

#[test]
fn pending_valued_second_set_replaces_the_value() {
    let model = model_of("");
    let (mut h, handle) = mount(model.clone());
    handle.set_color(Some(RED));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    handle.set_color(Some(BLUE)); // same collapsed caret → REPLACE
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.caret_format().color,
        Some(BLUE),
        "second set wins in read-back"
    );

    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "A";
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let s: &str = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: s.into() }.build(),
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
    assert_eq!(
        style_at(&model, 0).color,
        Some(BLUE),
        "the replaced value is applied"
    );
}

#[test]
fn pending_color_clear_overrides_boundary_inheritance() {
    let model = model_of("");
    let (mut h, handle) = mount(model.clone());
    // Arm red, type "A" → red. Caret now sits after the red 'A'.
    handle.set_color(Some(RED));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "A";
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let s: &str = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: s.into() }.build(),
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
    assert_eq!(style_at(&model, 0).color, Some(RED));

    // Pend a CLEAR at the collapsed caret (Some(None)), then type: without the
    // pending clear, 'B' would inherit A's red (D1 boundary inheritance). The
    // pending clear must override that.
    handle.set_color(None);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.caret_format().color,
        None,
        "pending clear reflects as None"
    );
    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "B";
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let s: &str = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: s.into() }.build(),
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
    assert_eq!(
        style_at(&model, 0).color,
        Some(RED),
        "the earlier char stays red"
    );
    assert_eq!(
        style_at(&model, 1).color,
        None,
        "pending clear overrides boundary inheritance"
    );
}

// ── sup/sub exclusivity through the handle ──────────────────────────────────

#[test]
fn superscript_then_subscript_over_selection_is_mutually_exclusive() {
    let model = model_of("HELLO");
    let (mut h, handle) = mount(model.clone());
    select_all(&mut h, &handle);

    handle.toggle_format(RunFormat::Superscript);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    for i in 0..5 {
        assert!(style_at(&model, i).superscript, "char {i} superscript");
        assert!(!style_at(&model, i).subscript, "char {i} not subscript");
    }
    let fmt = handle.caret_format();
    assert!(fmt.superscript.is_on(), "read-back: superscript on");
    assert!(!fmt.subscript.is_on(), "read-back: subscript off");

    // Toggling subscript over the (now-superscript) selection sets subscript
    // and CLEARS superscript (decision 3 — through the model op).
    handle.toggle_format(RunFormat::Subscript);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    for i in 0..5 {
        assert!(style_at(&model, i).subscript, "char {i} subscript");
        assert!(
            !style_at(&model, i).superscript,
            "char {i} superscript cleared"
        );
    }
    let fmt = handle.caret_format();
    assert!(fmt.subscript.is_on(), "read-back: subscript on");
    assert!(!fmt.superscript.is_on(), "read-back: superscript cleared");
}

#[test]
fn pending_superscript_then_subscript_at_caret_yields_subscript_only() {
    let model = model_of("");
    let (mut h, handle) = mount(model.clone());

    // Arm BOTH scripts at the same collapsed caret (super then sub).
    handle.toggle_format(RunFormat::Superscript);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    handle.toggle_format(RunFormat::Subscript);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // The read-back must reflect the EXCLUSIVE outcome the insertion will
    // apply (subscript wins, superscript cleared) — never both On. This is the
    // band-aid-immune reflection: a naive independent-toggle would show both On.
    let fmt = handle.caret_format();
    assert!(fmt.subscript.is_on(), "pending read-back: subscript on");
    assert!(
        !fmt.superscript.is_on(),
        "pending read-back: superscript cleared"
    );

    {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = "A";
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let s: &str = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: s.into() }.build(),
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
    assert!(style_at(&model, 0).subscript, "typed char is subscript");
    assert!(
        !style_at(&model, 0).superscript,
        "typed char is NOT superscript"
    );
}

// ── item 5: paragraph base vs run override composition ──────────────────────

#[test]
fn paragraph_size_is_the_base_a_run_size_override_overrides() {
    let model = model_of("AB");
    let (mut h, handle) = mount(model.clone());

    // Paragraph-level size 20 (the block base).
    select_all(&mut h, &handle);
    handle.set_paragraph_font_size(Some(20.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // No run override yet: the run shapes at the paragraph base (20).
    let fmt = handle.caret_format();
    assert_eq!(fmt.paragraph_font_size, Some(20.0), "paragraph base = 20");
    assert_eq!(
        fmt.run_font_size, None,
        "no run override → run uses the base"
    );
    assert_eq!(
        style_at(&model, 0).font_size,
        None,
        "no per-run size stored"
    );
    assert_eq!(
        model.borrow().paragraph(0).props().font_size,
        Some(20.0),
        "the paragraph carries the base size the run layers on"
    );

    // Run-level override 10 over the same selection: the run now shapes at 10
    // WHILE the paragraph base stays 20 (the pair is distinct + independently
    // readable — the pixel-level scaling composition is proven at the text tier
    // by spec_richstyle_run_overrides.rs).
    select_all(&mut h, &handle);
    handle.set_run_font_size(Some(10.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let fmt = handle.caret_format();
    assert_eq!(
        fmt.paragraph_font_size,
        Some(20.0),
        "paragraph base still 20"
    );
    assert_eq!(fmt.run_font_size, Some(10.0), "run override = 10");
    assert_eq!(
        style_at(&model, 0).font_size,
        Some(10.0),
        "per-run size stored = 10"
    );
    assert_eq!(
        model.borrow().paragraph(0).props().font_size,
        Some(20.0),
        "run override does NOT move the paragraph base"
    );
}
