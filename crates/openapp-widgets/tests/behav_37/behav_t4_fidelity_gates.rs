//! **T4 word-processor parity — RichDocArea fidelity gates.**
//!
//! * an in-process styled COPY/PASTE round-trips a run carrying ALL the new
//!   axes (color + highlight + superscript + family + run-size + link) verbatim:
//!   the pasted run's `RichStyle` `PartialEq`-equals the copied one, proving the
//!   clipboard carrier (`slice_in_range` → in-process carrier → `insert_slice`)
//!   preserves every field. (Undo/redo of each RUN-level HANDLE op is already
//!   pinned exhaustively by `behav_t3_run_style_ops.rs`; this file does not
//!   duplicate it.)
//! * applying a style op over a range changes NEITHER the find-match set
//!   (byte ranges over the flattened doc) — a style op mutates run attributes,
//!   never text, so the ⌘F match set is invariant.
//!
//! # DO NOT
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.

#![forbid(unsafe_code)]

use openapp_widget::Styled as _;
use std::cell::RefCell;

use openapp_geo::{Size, WidgetId};
use openapp_paint::Color;
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::{Clipboard, Key, Modifiers, WindowId};
use openapp_text::{BytePos, DocCaret, RichDocModel, RichStyle, RunFormat, StyledTextModel};
use openapp_widget::{FindOptions, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocAreaHandle};

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};

fn at(block: usize, pos: usize) -> DocCaret {
    DocCaret {
        block,
        pos: BytePos(pos),
    }
}

/// Mount `model`, focus it (caret into the leading paragraph), return harness +
/// handle + root id.
fn mount(
    model: openapp_text::SharedRichDocModel,
) -> (
    openapp_platform::headless::HeadlessHarness<WidgetApp>,
    RichDocAreaHandle,
    WidgetId,
) {
    let area = rich_doc_area_shared(model).font_size(16.0);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new({
            let cell = RefCell::new(Some(area));
            move || WidgetApp::root(cell.borrow_mut().take().expect("built once"))
        });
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
    h.click_at(openapp_geo::Point::new(17.0, 24.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let root = h.app().runtime(WindowId::MAIN).unwrap().root().unwrap();
    (h, handle, root)
}

/// The stored run style at `(block, byte)`.
fn style_at(model: &openapp_text::SharedRichDocModel, block: usize, byte: usize) -> RichStyle {
    model
        .borrow()
        .paragraph(block)
        .text()
        .style_at(BytePos(byte))
        .clone()
}

/// Byte ranges of every ⌘F match for `q`.
fn find_ranges(
    h: &openapp_platform::headless::HeadlessHarness<WidgetApp>,
    root: WidgetId,
    q: &str,
) -> Vec<core::ops::Range<usize>> {
    let runtime = h.app().runtime(WindowId::MAIN).unwrap();
    let arena = runtime.arena();
    let w = arena.get(root).unwrap();
    let fnd = w.as_findable().expect("RichDocArea is findable");
    fnd.find(q, FindOptions::default())
        .into_iter()
        .map(|m| m.byte_range().unwrap())
        .collect()
}

// ── styled copy/paste round-trips every new axis ─────────────────────────

#[test]
fn styled_copy_paste_round_trips_all_new_axes() {
    with_mock_backend(|| {
        Clipboard::set_text("").expect("clear clipboard");

        // para0 = "STYLED" carrying color+highlight+super+family+size+link;
        // para1 = "tail" plain. Build the rich run via the T2 model ops.
        let model = {
            let mut m = RichDocModel::new();
            m.push_paragraph("STYLED", RichStyle::plain());
            m.push_paragraph("tail", RichStyle::plain());
            let (a, b) = (at(0, 0), at(0, 6));
            m.set_run_color(a, b, Some(Color::rgb(0xC0, 0x10, 0x20)));
            m.set_run_highlight(a, b, Some(Color::rgb(0xFF, 0xE0, 0x40)));
            m.set_run_font_family(a, b, Some("Menlo".to_string()));
            m.set_run_font_size(a, b, Some(22.0));
            m.set_run_link(a, b, Some("https://example.test/x".to_string()));
            m.toggle_run_format(a, b, RunFormat::Superscript);
            openapp_text::SharedRichDocModel::new(m)
        };
        let original = style_at(&model, 0, 0);
        // Sanity: the run really carries every axis before we copy it.
        assert!(original.color.is_some() && original.highlight.is_some());
        assert!(original.superscript && !original.subscript);
        assert_eq!(original.font_family.as_deref(), Some("Menlo"));
        assert_eq!(original.font_size, Some(22.0));
        assert!(original.link.is_some());

        let (mut h, handle, _root) = mount(model.clone());

        // Select para0's "STYLED" (Home, then Shift+End) and copy it.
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
                let __w606_input_0 = Key::End;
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
        assert_eq!(
            handle.selected_text().map(|t| t.to_string()).as_deref(),
            Some("STYLED"),
            "the whole styled run is selected before copy"
        );
        assert!(handle.copy(), "copy of the styled selection succeeds");

        // Move the caret to the END of para1 and paste there.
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
        }; // collapse to para0 end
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
        }; // into para1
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
        }; // para1 end
        assert!(handle.paste(), "paste succeeds");

        // para1 is now "tailSTYLED"; the pasted run occupies bytes 4..10.
        assert_eq!(
            model.borrow().paragraph(1).text().as_str(),
            "tailSTYLED",
            "the styled run pasted at the end of para1"
        );
        let pasted = style_at(&model, 1, 4);
        assert_eq!(
            pasted, original,
            "the pasted run must carry EVERY style axis verbatim (PartialEq)"
        );
        // Belt-and-braces per-field (so a failure names the dropped axis).
        assert_eq!(pasted.color, original.color, "color survived paste");
        assert_eq!(
            pasted.highlight, original.highlight,
            "highlight survived paste"
        );
        assert_eq!(
            pasted.superscript, original.superscript,
            "superscript survived"
        );
        assert_eq!(pasted.font_family, original.font_family, "family survived");
        assert_eq!(pasted.font_size, original.font_size, "run size survived");
        assert_eq!(pasted.link, original.link, "link survived paste");
        // The plain "tail" prefix stayed plain.
        assert_eq!(
            style_at(&model, 1, 0),
            RichStyle::plain(),
            "tail prefix stays plain"
        );
    });
}

// ── a style op leaves the find-match set unchanged ───────────────────────

#[test]
fn find_matches_unchanged_by_style_ops() {
    let model = {
        let mut m = RichDocModel::new();
        m.push_paragraph("target alpha target", RichStyle::plain());
        m.push_paragraph("beta target", RichStyle::plain());
        openapp_text::SharedRichDocModel::new(m)
    };
    let (mut h, handle, root) = mount(model.clone());

    let before = find_ranges(&h, root, "target");
    assert_eq!(
        before.len(),
        3,
        "three 'target' matches across two paragraphs"
    );

    // Apply EACH new style axis over a selection, then re-check the matches.
    handle.select_all();
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    handle.set_color(Some(Color::rgb(0x10, 0x80, 0x30)));
    handle.set_highlight(Some(Color::rgb(0xFF, 0xF0, 0x80)));
    handle.set_font_family(Some("Menlo".to_string()));
    handle.set_run_font_size(Some(19.0));
    handle.set_link(Some("https://example.test".to_string()));
    handle.toggle_format(RunFormat::Superscript);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let after = find_ranges(&h, root, "target");
    assert_eq!(
        after, before,
        "style-only edits must not change the ⌘F match set (text is unchanged)"
    );
    // And the style actually landed (guards against a no-op masking the point).
    assert_eq!(style_at(&model, 0, 0).font_family.as_deref(), Some("Menlo"));
}
