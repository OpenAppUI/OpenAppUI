//! Ship-gate: **CodeArea over `GapBuffer`** — the widget-seam proof for
//! the gap-buffer `TextModel` backend (`openapp_text::GapBuffer`).
//!
//! `CodeArea<M>` is generic over `TextModel`; these gates mount it over
//! `GapBuffer` / `EditHistory<GapBuffer>` and prove the seam end-to-end
//! through `HeadlessHarness` in the scaffold-shipgate idiom
//! (`code_area_scaffold_shipgate.rs`): painted-pixel probes, click →
//! type → model-text assertions, handle edits. A modest seam proof —
//! the deep behavioral army lives in the scaffold shipgate (String) and
//! the model-level differential proptests
//! (`openapp-text/tests/spec_gap_buffer.rs`).

use openapp_geo::{Point, Size};
use openapp_platform::{Key, Modifiers, UiEvent};
use openapp_text::{EditHistory, GapBuffer};
use openapp_widget::WidgetApp;
use openapp_widgets::code_area_shared;

const WIN: Size = Size {
    width: 900.0,
    height: 600.0,
};
/// The editor ground (`defaults::code_area(..).background`, the
/// `surface` role) — computed from the token, never a literal.
fn editor_bg() -> [u8; 4] {
    rgba_of(openapp_style::defaults::code_area(&openapp_style::Theme::light()).background)
}
/// The gutter band fill (`code_area::GUTTER_BG`) — probing against THIS
/// distinguishes line-number glyphs from the band alone.
fn gutter_bg() -> [u8; 4] {
    rgba_of(openapp_style::defaults::code_area(&openapp_style::Theme::light()).gutter_background)
}
/// The widget's line grid: `font_size 13 × 1.5`.
const LH: f32 = 13.0 * 1.5;

/// `Color` → the harness's `[r, g, b, a]` pixel.
fn rgba_of(c: openapp_paint::Color) -> [u8; 4] {
    [c.r(), c.g(), c.b(), c.a()]
}

/// Line-0-centered y for line `n`.
fn line_y(n: usize) -> f32 {
    (n as f32 + 0.5) * LH
}

fn shift() -> Modifiers {
    Modifiers::NONE.with_shift(true)
}

// w5-198: the local `caret_to_line_start` (click on the line, Home) is gone — callers use the harness's `click_at` + `press_key`.

/// A rust-ish multi-line buffer (starts with the spec's `fn main() {}`).
fn rust_buffer(extra_lines: usize) -> String {
    let mut s = String::from("fn main() {}\n");
    for i in 0..extra_lines {
        s.push_str(&format!("line {i} of the demo buffer\n"));
    }
    s
}

// ── gates ──────────────────────────────────────────────────────────────

#[test]
fn multi_line_gap_buffer_content_paints_text_and_gutter() {
    let model = openapp_text::SharedTextModel::new(GapBuffer::from(rust_buffer(50)));
    let area = code_area_shared(model);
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

    // Glyph pixels in the text band (right of the gutter).
    assert!(
        h.region_has_non_background_pixel(120, 0, 880, 200, editor_bg(), 8),
        "text band must contain glyph pixels over the editor background"
    );
    // Line-number glyph ink INSIDE the gutter (multi-line proof: probed
    // against the gutter grey, several line bands deep).
    assert!(
        h.region_has_non_background_pixel(2, 2, 30, 200, gutter_bg(), 8),
        "gutter must contain line-number glyph pixels, not just the grey band"
    );
    // Content on a deep line band (line 5) — multi-line render proof.
    let y5 = (5.0 * LH) as u32;
    assert!(
        h.region_has_non_background_pixel(32, y5 + 2, 880, y5 + (LH as u32) - 2, editor_bg(), 8),
        "line 5 must paint glyphs (multi-line content renders)"
    );
}

#[test]
fn typing_updates_the_gap_buffer_model() {
    let model = openapp_text::SharedTextModel::new(GapBuffer::from(rust_buffer(3)));
    let area = code_area_shared(model.clone());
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

    // Type at the start of line 2 ("line 1 of the demo buffer").
    let _ = h.click_at(Point::new(60.0, line_y(2)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::Home);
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
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // Multibyte through the same path.
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: "\u{00E9}".into(),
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

    let text = model.borrow().to_string();
    assert_eq!(
        text.lines().nth(2).unwrap(),
        "x\u{00E9}line 1 of the demo buffer",
        "typed characters (incl. multibyte) must land in the GapBuffer model"
    );
}

#[test]
fn click_at_line_end_resolves_the_column_over_a_gap_buffer() {
    let model = openapp_text::SharedTextModel::new(GapBuffer::from(rust_buffer(3)));
    let area = code_area_shared(model.clone());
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

    // Far right of line 1 → caret at the END of "fn main() {}"... no:
    // line 1 is "line 0 of the demo buffer". Type there.
    h.click_at(Point::new(800.0, line_y(1)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "Z".into() }.build(),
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

    let text = model.borrow().to_string();
    assert_eq!(
        text.lines().nth(1).unwrap(),
        "line 0 of the demo bufferZ",
        "the x→byte hit-test must resolve to the end column over a GapBuffer"
    );
}

#[test]
fn selection_typing_and_ime_commit_replace_over_a_gap_buffer() {
    let model = openapp_text::SharedTextModel::new(GapBuffer::from(rust_buffer(3)));
    let area = code_area_shared(model.clone());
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

    // Select "line" on line 1 via shift-arrows, replace by typing.
    let _ = h.click_at(Point::new(60.0, line_y(1)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.press_key(Key::Home);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    for _ in 0..4 {
        {
            let _ = h.dispatch_event(&{
                let __w606_input_0 = Key::ArrowRight;
                let __w606_input_1 = shift();
                let k: Key = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers,
                    repeat: false,
                }
                .build()
            });
            h.tick()
        };
    }
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "Q".into() }.build(),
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
    assert_eq!(
        model.borrow().to_string().lines().nth(1).unwrap(),
        "Q 0 of the demo buffer",
        "shift+→×4 selection must be replaced by typing over a GapBuffer"
    );

    // IME commit inserts at the caret (the CJK/dead-key route).
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Home;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers,
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&UiEvent::ImeCommit {
            text: "\u{5B57}".into(),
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
        model.borrow().to_string().lines().nth(1).unwrap(),
        "\u{5B57}Q 0 of the demo buffer",
        "ImeCommit must insert committed text into the GapBuffer at the caret"
    );
}

#[test]
fn handle_edit_and_set_text_read_and_write_the_gap_buffer() {
    let area = code_area_shared(openapp_text::SharedTextModel::new(GapBuffer::from(
        rust_buffer(3),
    )));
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

    assert!(
        handle
            .text()
            .with(str::to_owned)
            .starts_with("fn main() {}"),
        "handle.text reads the GapBuffer"
    );

    assert!(
        handle.replace(0..2, "FN").is_ok(),
        "in-bounds CodeAreaHandle::replace succeeds"
    );
    assert!(handle
        .text()
        .with(str::to_owned)
        .starts_with("FN main() {}"));
    assert_eq!(handle.caret(), 2, "caret lands at the end of the insertion");
    assert!(
        handle.replace(500_000..600_000, "x").is_err(),
        "out-of-bounds edit is a rejected no-op"
    );

    handle.set_text("replaced everything");
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(handle.text().with(str::to_owned), "replaced everything");
    assert_eq!(handle.caret(), 0, "set_text resets the caret");
}

#[test]
fn cmd_z_on_a_bare_gap_buffer_is_a_quiet_noop() {
    // Mirror of the scaffold's plain-String gate: a history-less model
    // must make ⌘Z a quiet no-op (no panic, no change).
    let model = openapp_text::SharedTextModel::new(GapBuffer::from(rust_buffer(2)));
    let area = code_area_shared(model.clone());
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

    h.click_at(Point::new(800.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "Q".into() }.build(),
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
    let after_type = model.borrow().to_string();
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Character("z".into());
            let __w606_input_1 = primary();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers,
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
        model.borrow().to_string(),
        after_type,
        "⌘Z on a bare GapBuffer must change nothing (and not panic)"
    );
}

/// FOUND GAP — now FIXED (the G16-seam generalization): `CodeArea`'s
/// undo/redo/transaction paths originally downcast to the CONCRETE
/// `EditHistory<openapp_text::GapBuffer>`, making widget ⌘Z a quiet no-op over any other
/// history-bearing model. They now route through the defaulted
/// `TextModel::try_undo`/`try_redo`/`try_{begin,commit}_transaction`
/// funnel (model.rs — history owners override; see `EditHistory`'s
/// overrides), so this gate asserts the same
/// `cmd_z_undoes_and_shift_cmd_z_redoes_over_edit_history` contract the
/// scaffold shipgate pins for `EditHistory<openapp_text::GapBuffer>` — over
/// `EditHistory<GapBuffer>`. Kept as the regression witness for the
/// funnel (a forwarding impl dropping the `try_*` overrides re-breaks
/// exactly this test).
#[test]
fn cmd_z_undoes_over_an_edit_history_gap_buffer() {
    let model = openapp_text::SharedTextModel::new(EditHistory::new(GapBuffer::from("base")));
    let area = code_area_shared(model);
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

    h.click_at(Point::new(800.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "XYZ".into() }.build(),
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
    assert_eq!(handle.text().with(str::to_owned), "baseXYZ");

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Character("z".into());
            let __w606_input_1 = primary();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers,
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
        handle.text().with(str::to_owned),
        "base",
        "⌘Z must undo the insertion"
    );
    assert_eq!(handle.caret(), 4, "⌘Z must restore the pre-edit caret");

    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Character("z".into());
            let __w606_input_1 = primary().with_shift(true);
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers,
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
        handle.text().with(str::to_owned),
        "baseXYZ",
        "⇧⌘Z must redo it"
    );
}

#[test]
fn typing_over_an_edit_history_gap_buffer_edits_and_records_history() {
    // The model-level half of the undo story: the widget's typing path
    // reaches EditHistory<GapBuffer> (recording transactions), proven
    // by draining the history through the shared model directly —
    // independent of the widget ⌘Z binding the gate above covers.

    let model = openapp_text::SharedTextModel::new(EditHistory::new(GapBuffer::from("base")));
    let area = code_area_shared(model.clone());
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

    h.click_at(Point::new(800.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "XYZ".into() }.build(),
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
    assert_eq!(
        handle.text().with(str::to_owned),
        "baseXYZ",
        "typing lands through the wrapper"
    );
    assert_eq!(
        model.borrow().undo_depth(),
        1,
        "the keystroke recorded ONE transaction"
    );

    // Model-level undo works (the wrapper is fully generic); notify the
    // widget so it refreshes its snapshot coherently.
    let restored = openapp_text::TextModel::try_undo(&mut model.borrow_mut());
    assert!(restored.is_some());

    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.text().with(str::to_owned),
        "base",
        "EditHistory<GapBuffer>::undo restores the text"
    );
}

/// The primary-accelerator chord a real keypress produces on this host: the
/// virtual accelerator bit plus the concrete key, ⌘ on macOS and Ctrl
/// elsewhere (linux-port lplat-09). A bare `cmd: true` is not an accelerator
/// off macOS, so a hand-built ⌘ chord would test nothing there.
fn primary() -> Modifiers {
    Modifiers::ACCELERATOR | Modifiers::accelerator_concrete(openapp_geo::Platform::current())
}
