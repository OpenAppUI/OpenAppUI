//! Smoke aid: frame-dump a nested numbered list (bug-pass #1).
#![forbid(unsafe_code)]
use openapp_widget::Styled as _;

use openapp_geo::Size;
use openapp_text::{BytePos, DocCaret, ListStyle, RichDocModel, RichStyle};
use openapp_widget::WidgetApp;
use openapp_widgets::rich_doc_area_shared;

#[test]
fn dump_nested_list() {
    let mut m = RichDocModel::new();
    for t in [
        "First numbered step",
        "A nested sub-step (Tab/⇧Tab re-nest it)",
        "Second step",
        "Third step",
    ] {
        m.push_paragraph(t, RichStyle::plain());
    }
    let at = |b: usize| DocCaret {
        block: b,
        pos: BytePos(0),
    };
    m.toggle_list(at(0), at(3), ListStyle::Numbered);
    m.indent_list(at(1), at(1));
    let model = openapp_text::SharedRichDocModel::new(m);
    let area = rich_doc_area_shared(model).font_size(16.0);
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = Size {
            width: 700.0,
            height: 260.0,
        };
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
    openapp_widgets_testkit::dump(&mut h, "zz_smoke_list_dump/rich_doc_list_dump")
        .expect("scenario dump");
}

/// Headless repro of the LIVE bug report: the demo doc's block layout
/// (12 leading blocks, then the numbered list) with Tab at the first
/// item — mirrors the trace's `block 13, pos 0`.
#[test]
fn tab_indents_in_a_demo_shaped_document() {
    use openapp_platform::Key;
    use openapp_platform::Modifiers;
    let mut m = RichDocModel::new();
    for i in 0..12 {
        m.push_paragraph(&format!("filler {i}"), RichStyle::plain());
    }
    let n0 = m.block_count();
    for t in [
        "Plan the document model",
        "Blocks own identity",
        "Runs stay pure",
        "Wire the cache",
    ] {
        m.push_paragraph(t, RichStyle::plain());
    }
    let last = m.block_count() - 1;
    let at = |b: usize| DocCaret {
        block: b,
        pos: BytePos(0),
    };
    m.toggle_list(at(n0), at(last), ListStyle::Numbered);
    m.indent_list(at(n0 + 1), at(n0 + 2));
    assert_eq!(n0, 12, "demo shape: the list starts at block 12/13-ish");
    let model = openapp_text::SharedRichDocModel::new(m);
    let area = rich_doc_area_shared(model.clone()).font_size(16.0);
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = Size {
            width: 700.0,
            height: 600.0,
        };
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
    // Click the FIRST list item (scrolled area: item n0 sits at
    // y ≈ PAD + 12 fillers * ~32px … just click its computed band via
    // keyboard instead: caret to doc start, then ⌘↓ … simpler: click
    // far down then Home/arrow — use direct caret placement through
    // clicks at a generous y).
    let mut clicked = false;
    // Smoke scaffolding: the probe deliberately runs one iteration only.
    #[allow(clippy::never_loop)]
    for y in (20..580).step_by(8) {
        h.click_at(openapp_geo::Point::new(60.0, y as f32));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        // probe via the model: does the caret sit in block n0?
        // (climb until we land there)

        clicked = true;
        if h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Home,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build(),
        ) == openapp_platform::EventResult::Handled
        {
            // caret now at line start of whatever block; check block:
        }
        break;
    }
    let _ = clicked;
    // Deterministic: place the caret via ⌘↑ then arrow-down n0 times.
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowUp,
                modifiers: Modifiers::NONE.with_cmd(true),
                repeat: false,
            }
            .build(),
        );
        h.tick()
    };
    for _ in 0..12 {
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::ArrowDown,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build(),
            );
            h.tick()
        };
    }
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Home,
                modifiers: Modifiers::default(),
                repeat: false,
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
    // Now Tab — the first list item must gain a level.
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Tab,
                modifiers: Modifiers::default(),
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
        model.borrow().paragraph(12).props().list_level,
        1,
        "Tab at the first demo list item indents it"
    );
}
