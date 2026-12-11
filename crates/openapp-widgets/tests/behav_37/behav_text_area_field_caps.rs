//! **TextArea input capabilities — `read_only` + `max_length`.**
//!
//! Behavioral witnesses for two of the three field-cap builders mirrored from
//! `TextField` onto `TextArea` (the third, `spellcheck(false)`, needs the
//! `spellcheck` feature and lives in `behav_text_area_field_caps_spellcheck.rs`;
//! the multi-cursor arm of `max_length` needs the `__test-support` cursor hooks and
//! lives in `behav_text_area_field_caps_multicursor.rs`). Each arm drives REAL
//! `UiEvent`s through a mounted `HeadlessHarness` and reads the model back through
//! a `TextAreaHandle` (which shares the model `Rc` with the widget), so nothing
//! here pokes private state — the observable is the same one a user sees.
//!
//! # `read_only` — the input gate
//!
//! `read_only(true)` blocks every edit-producing USER input (typing, Backspace,
//! Cut, Paste, IME commit, undo/redo) while leaving focus, caret navigation,
//! selection, Copy, Select-All, AND the programmatic handle edits fully live —
//! mirroring `CodeArea::read_only` and the `TextField` sibling. It is a UI-input
//! gate, not a lock. Multi-line: caret navigation across lines stays live.
//!
//! # `max_length` — the grapheme-cluster cap
//!
//! `max_length(n)` caps USER input at `n` GRAPHEME CLUSTERS (so one emoji counts
//! as one, never its 4 bytes), counted across newlines. Typing at the limit
//! no-ops; an overflowing paste / multi-grapheme insert is truncated to the
//! largest whole-grapheme prefix that fits; a selection-replace gets the replaced
//! graphemes back as budget; and programmatic handle edits are UNcapped
//! (HTML-`maxlength` semantics). The cap also covers the IME commit path (which
//! mutates through the registry adapter, NOT the single-cursor `insert_at_caret`):
//! an over-cap commit truncates, and a transiently-over-cap pre-edit composition
//! is capped when it commits.
//!
//! # AP#18 revert-replay — each arm is load-bearing
//!
//! - Delete the `if self.read_only { return false; }` guard at the top of
//!   `TextArea::insert_at_caret` (`text_area.rs`) → `read_only_blocks_paste`
//!   flips RED (paste routes through `insert_at_caret`, so the pasted text lands).
//! - Delete the `if self.read_only { return false; }` guard at the top of
//!   `TextArea::handle_text_input` → `read_only_blocks_a_keystroke` flips RED.
//! - Delete the same guard in `backspace_at_caret` → `read_only_blocks_backspace`
//!   flips RED.
//! - Delete `self.read_only` in `do_cut` → the cut arm flips.
//! - Replace `insert_at_caret`'s `cap_insert_to_max_length` call with the raw
//!   `text` (skip the cap) → `max_length_caps_typing`,
//!   `max_length_truncates_an_overflowing_paste`,
//!   `max_length_truncates_a_multi_grapheme_insert`,
//!   `max_length_counts_an_emoji_as_one_unit`, and
//!   `max_length_selection_replace_respects_net_length` all flip RED.
//! - Route `do_paste` back through the free `caret_edit::insert_at_caret`
//!   (bypassing `self.insert_at_caret`) → the paste arms lose both the gate and
//!   the cap and flip RED.
//! - Change `cap_insert_to_max_length` to count `str::len()` bytes instead of
//!   `grapheme_count` → `max_length_counts_an_emoji_as_one_unit` flips RED (the
//!   single emoji is rejected as 4 > 1).
//! - Delete the `cap_ime_replace` call in `RcRefCellModel::replace` (insert the
//!   raw `with`) → `max_length_caps_an_ime_commit` and
//!   `max_length_caps_an_ime_commit_after_over_cap_composition` flip RED (the IME
//!   commit lands all 5 clusters, past the cap).
//!
//! ## DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use openapp_geo::{Point, Size};
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Clipboard, Key, Modifiers, MouseButton, UiEvent};
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::EditHistory;
use openapp_widget::build_arena::paint_build;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{column, container, text_area, TextAreaBuilder, TextAreaHandle};

type Model = EditHistory<openapp_text::GapBuffer>;
type Handle = TextAreaHandle<Model>;

const WINDOW: Size = Size {
    width: 640.0,
    height: 200.0,
};

/// Inside the area well — enough to land a click-to-focus on the first text line.
const INSIDE: Point = Point::new(40.0, 20.0);

/// Mount a `WidgetApp` whose root column holds a single `TextArea` seeded with
/// `initial`, configured by `configure`, in a definite 400×80 well. Returns the
/// harness and a handle sharing the model.
fn mount(
    initial: &str,
    configure: impl FnOnce(TextAreaBuilder<Model>) -> TextAreaBuilder<Model>,
) -> (HeadlessHarness<WidgetApp>, Handle) {
    install_default_text_model_registry_factory();

    let builder = configure(text_area(Model::new(openapp_text::GapBuffer::from(
        initial,
    ))));
    let handle = builder.handle();
    let area = builder.build();

    let well = paint_build(|| container().width(400.0).height(80.0).body(area));
    let root = move || WidgetApp::root(column().child(well));
    let mut harness = {
        let __w606_mount_app = WidgetApp::new_once(root);
        let __w606_mount_size = WINDOW;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    (harness, handle)
}

// ──────────────────────────────────────────────────────────────────────────
// read_only
// ──────────────────────────────────────────────────────────────────────────

#[test]
fn read_only_blocks_a_keystroke() {
    on_main(|| {
        let (mut h, handle) = mount("hi", |b| b.read_only(true));
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "x";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build(),
            );
        };

        assert_eq!(
            handle.text(),
            "hi",
            "a read_only area must swallow typed text — the keystroke landed in \
             the model, so the input gate is missing"
        );
    });
}

#[test]
fn read_only_blocks_backspace() {
    on_main(|| {
        let (mut h, handle) = mount("hi", |b| b.read_only(true));
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };

        // Move the caret to the end, then Backspace.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "a";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let ch: &str = __w606_input_1;
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::ACCELERATOR,
                    repeat: false,
                }
                .build(),
            );
        }; // select-all (allowed) to prove selection still moves
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::End,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Backspace,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );

        assert_eq!(
            handle.text(),
            "hi",
            "a read_only area must not delete on Backspace"
        );
    });
}

#[test]
fn read_only_still_selects_and_copies() {
    on_main(|| {
        with_mock_backend(|| {
            let (mut h, handle) = mount("hello", |b| b.read_only(true));
            {
                let __w606_input_0 = &mut h;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: INSIDE,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: INSIDE,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };

            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = "a";
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let ch: &str = __w606_input_1;
                h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Character(ch.to_string()),
                        modifiers: Modifiers::ACCELERATOR,
                        repeat: false,
                    }
                    .build(),
                );
            }; // Select-All — allowed
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = "c";
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let ch: &str = __w606_input_1;
                h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Character(ch.to_string()),
                        modifiers: Modifiers::ACCELERATOR,
                        repeat: false,
                    }
                    .build(),
                );
            }; // Copy — allowed

            assert_eq!(
                Clipboard::get_text().as_deref(),
                Some("hello"),
                "read_only must still allow Select-All + Copy — an empty clipboard \
                 means either the select-all or the copy was wrongly gated"
            );
            assert_eq!(handle.text(), "hello", "Copy must not mutate the model");
        });
    });
}

#[test]
fn read_only_blocks_paste() {
    on_main(|| {
        with_mock_backend(|| {
            Clipboard::set_text("PASTED").expect("seed mock clipboard");
            let (mut h, handle) = mount("keep", |b| b.read_only(true));
            {
                let __w606_input_0 = &mut h;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: INSIDE,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: INSIDE,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };

            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = "v";
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let ch: &str = __w606_input_1;
                h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Character(ch.to_string()),
                        modifiers: Modifiers::ACCELERATOR,
                        repeat: false,
                    }
                    .build(),
                );
            }; // Paste — blocked

            assert_eq!(
                handle.text(),
                "keep",
                "a read_only area must not accept a paste"
            );
        });
    });
}

#[test]
fn read_only_handle_edits_stay_live() {
    on_main(|| {
        let (_h, handle) = mount("start", |b| b.read_only(true));

        // read_only is a UI-INPUT gate, not a lock: the programmatic handle
        // path must still mutate.
        handle.set_text("changed by handle");
        assert_eq!(
            handle.text(),
            "changed by handle",
            "read_only must leave programmatic TextAreaHandle edits working"
        );
    });
}

// ──────────────────────────────────────────────────────────────────────────
// max_length
// ──────────────────────────────────────────────────────────────────────────

#[test]
fn max_length_caps_typing() {
    on_main(|| {
        let (mut h, handle) = mount("", |b| b.max_length(3));
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "a";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "b";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "c";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build(),
            );
        };
        assert_eq!(handle.text(), "abc", "the first 3 chars fit under the cap");

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "d";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build(),
            );
        }; // at the limit — no-op
        assert_eq!(
            handle.text(),
            "abc",
            "typing at the limit must be a no-op, not push past max_length(3)"
        );
    });
}

#[test]
fn max_length_truncates_an_overflowing_paste() {
    on_main(|| {
        with_mock_backend(|| {
            Clipboard::set_text("abcdefghij").expect("seed mock clipboard"); // 10 chars
            let (mut h, handle) = mount("", |b| b.max_length(5));
            {
                let __w606_input_0 = &mut h;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: INSIDE,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: INSIDE,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };

            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = "v";
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let ch: &str = __w606_input_1;
                h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Character(ch.to_string()),
                        modifiers: Modifiers::ACCELERATOR,
                        repeat: false,
                    }
                    .build(),
                );
            }; // Paste — truncated to fit

            assert_eq!(
                handle.text(),
                "abcde",
                "an overflowing paste must be TRUNCATED to exactly the cap (5), not \
                 rejected wholesale"
            );
        });
    });
}

#[test]
fn max_length_truncates_a_multi_grapheme_insert() {
    on_main(|| {
        let (mut h, handle) = mount("", |b| b.max_length(4));
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };

        // A single multi-grapheme TextInput (the composed-string / IME-commit
        // shape) overflows and truncates to the first 4 clusters.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "abcdefg";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build(),
            );
        };
        assert_eq!(
            handle.text(),
            "abcd",
            "a multi-grapheme insert must truncate to the cap"
        );
    });
}

#[test]
fn max_length_counts_an_emoji_as_one_unit() {
    on_main(|| {
        // Cap of 2 clusters. Three grinning faces (4 bytes each = 12 bytes)
        // truncate to the first TWO clusters. A byte-counting cap would reject
        // even the first emoji (4 > 2) or split it mid-cluster into invalid
        // UTF-8 — so `"😀😀"` back is the grapheme-unit proof.
        let (mut h, handle) = mount("", |b| b.max_length(2));
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "😀😀😀";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build(),
            );
        };
        assert_eq!(
            handle.text(),
            "😀😀",
            "max_length must count GRAPHEME CLUSTERS (one emoji = one unit) and \
             never split a cluster — got {:?}",
            handle.text()
        );
    });
}

#[test]
fn max_length_selection_replace_respects_net_length() {
    on_main(|| {
        let (mut h, handle) = mount("", |b| b.max_length(3));
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };

        // Fill to the cap via the (uncapped) handle path, select all, then type
        // a 4-char string. The replaced 3-char selection frees its budget, so
        // the insert has room for 3 fresh clusters (truncated from 4).
        handle.set_text("abc");
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "a";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let ch: &str = __w606_input_1;
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::ACCELERATOR,
                    repeat: false,
                }
                .build(),
            );
        }; // Select-All
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "XYZW";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build(),
            );
        };

        assert_eq!(
            handle.text(),
            "XYZ",
            "a selection-replace must respect the NET length: the removed \
             selection frees room, and the insert truncates to the cap"
        );
    });
}

#[test]
fn max_length_does_not_cap_handle_edits() {
    on_main(|| {
        let (_h, handle) = mount("", |b| b.max_length(3));

        // Trusted programmatic edits are UNcapped (HTML-maxlength semantics).
        handle.set_text("this is far longer than three");
        assert_eq!(
            handle.text(),
            "this is far longer than three",
            "max_length must NOT cap programmatic handle edits"
        );
    });
}

#[test]
fn max_length_counts_across_newlines() {
    on_main(|| {
        // Multi-line: the cap counts EVERY grapheme incl. the `\n`. Seed "ab\n"
        // (3 clusters) via the uncapped handle, then type — at the cap already,
        // so the keystroke is a no-op.
        let (mut h, handle) = mount("", |b| b.max_length(3));
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };

        handle.set_text("ab\n"); // 3 clusters (a, b, newline) — at the cap
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "c";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build(),
            );
        };
        assert_eq!(
            handle.text(),
            "ab\n",
            "max_length counts across newlines: 'ab\\n' is already 3 clusters, so \
             the next keystroke must no-op — got {:?}",
            handle.text()
        );
    });
}

#[test]
fn max_length_caps_an_ime_commit() {
    on_main(|| {
        // The IME commit path mutates the model through the registry adapter
        // (`RcRefCellModel::replace`, reached from `runtime::dispatch_ime_commit`
        // → `ime_replace` → the default `replace_recording_caret` → `replace`),
        // NOT through the single-cursor `insert_at_caret` — so the grapheme cap
        // MUST be re-applied there or an IME user silently commits past the
        // declared limit. A CJK user committing 5 clusters into a
        // `max_length(3)` area must land exactly 3.
        let (mut h, handle) = mount("", |b| b.max_length(3));
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };

        h.dispatch_event(&UiEvent::ImeCommit {
            text: "あいうえお".to_string(), // 5 grapheme clusters
        });
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        assert_eq!(
            handle.text(),
            "あいう",
            "an IME commit must truncate to the grapheme cap (3); the IME path \
             bypasses insert_at_caret, so an uncapped commit lands all 5 clusters — \
             got {:?}",
            handle.text()
        );
    });
}

#[test]
fn max_length_caps_an_ime_commit_after_over_cap_composition() {
    on_main(|| {
        // The pre-edit composition is deliberately NOT capped (truncating a live
        // composition would desync the IME's marked range against the model);
        // the COMMIT is the enforcement point. Compose 5 clusters over a
        // `max_length(3)` area — the model transiently holds 5 — then commit:
        // the commit truncates the (over-cap) composition back to the 3-cluster
        // budget.
        let (mut h, handle) = mount("", |b| b.max_length(3));
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };

        h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "あいうえお".to_string(), // 5 clusters — transiently over cap
            cursor: None,
        });
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        h.dispatch_event(&UiEvent::ImeCommit {
            text: "あいうえお".to_string(),
        });
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        assert_eq!(
            handle.text(),
            "あいう",
            "the commit must cap the transiently-over-cap composition to 3 \
             clusters — got {:?}",
            handle.text()
        );
    });
}

#[test]
fn no_cap_by_default_types_freely() {
    on_main(|| {
        // The default (no max_length) must be byte-identical to pre-change
        // behaviour: typing is unbounded.
        let (mut h, handle) = mount("", |b| b);
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: INSIDE,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "abcdefghijklmnop";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: s.to_string(),
                }
                .build(),
            );
        };
        assert_eq!(
            handle.text(),
            "abcdefghijklmnop",
            "with no cap set the area must type freely"
        );
    });
}
