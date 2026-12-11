//! INTENTIONAL RED — p6-05a behavioral witness for the single-line
//! `RichTextField` styled-edit path (phase6 p6-05a card).
//!
//! EXPECTED TO FAIL until the p6-05a `RichTextField` styled deltas land (the
//! bold/italic/underline shortcut arm, the styled-paste branch, the styled
//! snapshot-undo, the single-line Enter). Authored AT EXECUTION (a behavioral
//! RED cannot pre-compile against the absent `RichTextField`), so it lands
//! GREEN on the same commit as the production wiring.
//!
//! ## Band-aid immunity (AP#15)
//!
//! Every observable is the model's REAL styled run list (`runs_in` /
//! `style_at`, surfaced through the `RichTextFieldHandle` that shares the
//! widget's `Rc<RefCell<StyledString>>`), driven through the PRODUCTION event
//! path (`Runtime::dispatch_event` of synthetic `UiEvent::KeyDown` /
//! `UiEvent::ImeCommit`). NEVER a return value, a trace, or a `NextWake`
//! proxy — the shortcut returns `EventResult::Handled` regardless, so a
//! return-value green is impossible. The run list is read AFTER the production
//! keystroke.
//!
//! ## AP#18 revert-replay
//!
//! Reverting the Cmd+B shortcut arm → observable 1 re-REDs (the run list no
//! longer carries `bold`). Reverting the styled-paste branch → observable 2/3
//! re-RED (pasted runs lose their style / the undo snapshot diverges).
//! Reverting the single-line Enter guard so Enter inserts `\n` → observable 5
//! re-REDs. GREEN ⇔ the live `RichTextField` applies styles + preserves runs
//! through paste / undo / IME, and Enter never inserts a newline.
//!
//! ## DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_platform::{Clipboard, Key, Modifiers, UiEvent, WindowId};
use openapp_text::{BytePos, CaretPos, RichStyle, StyledString, StyledTextModel};
use openapp_widget::{Runtime, Widget, WidgetHandle};
use openapp_widgets::{rich_text_field, RichTextFieldHandle};

mod p6_05a_common {

    /// Route `f` onto the singleton worker thread (single-thread-affine signal
    /// runtime — ARCH §4.3). Mirrors the locale-service witness template.
    pub use openapp_widgets_testkit::on_main;
}

use p6_05a_common::on_main;

/// `bold()` RichStyle helper.
fn bold() -> RichStyle {
    RichStyle::default().with_bold(true)
}

/// Build a focused, arena-mounted `RichTextField` seeded with `model`, and
/// return the `(Runtime, handle)`. The caret is installed by the production
/// `__register_text_model` hook (fired during `insert_dyn`) because the
/// default text-model registry factory is installed first.
fn mount_field(model: StyledString) -> (Runtime, RichTextFieldHandle<StyledString>) {
    openapp_text::install_default_text_model_registry_factory();

    let mut runtime = Runtime::new(WindowId::MAIN);
    let builder = rich_text_field(model);
    let handle = builder.handle();
    let widget = builder.build();
    let widget_box: Box<dyn Widget> = Box::new(widget);
    let (widget_id, _h) = runtime.insert_dyn_scoped(widget_box);
    runtime.set_root(widget_id);
    runtime
        .focus_mut()
        .focus(WidgetHandle::<dyn Widget>::from_id(widget_id));
    // Layout once so bounds populate (the production frame loop does this).
    runtime.layout(Size {
        width: 400.0,
        height: 40.0,
    });
    (runtime, handle)
}

// ─────────────────────────────────────────────────────────────────────────
// Observable 1 — Cmd+B over a selection applies the `bold` RichStyle attr.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn cmd_b_over_selection_applies_bold_to_run_list() {
    on_main(|| {
        let (mut runtime, handle) =
            mount_field(StyledString::with_text("hello", RichStyle::default()));

        // Select the whole document on the installed production caret. The
        // Caret clone from the handle shares the widget's selection Signal.
        let caret = handle.caret().expect("caret installed at registration");
        caret.set_selection(CaretPos(0)..CaretPos(5));

        // Drive the PRODUCTION Cmd+B keystroke.
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "b";
            let ch: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(ch.to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build()
        });

        // Assert the model's REAL run list now carries `bold` over the
        // selection — NOT a return value.
        assert!(
            handle.style_at_for_test(0).bold,
            "Cmd+B over the selection must set `bold` on the run at byte 0; \
             style_at(0) = {:?}",
            handle.style_at_for_test(0)
        );
        let runs = handle.runs_snapshot_for_test();
        assert_eq!(
            runs.len(),
            1,
            "whole-doc bold collapses to one run: {runs:?}"
        );
        assert_eq!(runs[0].0, 0..5);
        assert!(runs[0].1.bold, "the single run must carry bold: {runs:?}");

        // Toggle OFF — re-applying Cmd+B clears bold (idempotent toggle).
        caret.set_selection(CaretPos(0)..CaretPos(5));
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "b";
            let ch: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(ch.to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(
            !handle.style_at_for_test(0).bold,
            "a second Cmd+B must toggle bold OFF; style_at(0) = {:?}",
            handle.style_at_for_test(0)
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Observable 2 — styled paste preserves runs (a 2-style fragment).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn styled_paste_carries_runs() {
    on_main(|| {
        openapp_platform::clipboard::with_mock_backend(|| {
            // Seed the model with a leading BOLD run, then paste plain text at the
            // end. The pasted span adopts the insertion-point run style (left-bias
            // boundary insertion). The post-paste run list must carry BOTH the
            // seeded bold run and the pasted plain run (the run LIST, not a return
            // value).
            let mut seed = StyledString::new();
            seed.replace_styled(BytePos(0)..BytePos(0), "AB", bold());
            seed.replace_styled(BytePos(2)..BytePos(2), "cd", RichStyle::default());
            // Move the bold/plain boundary so the model has a 2-style partition,
            // and the caret/insertion at end inherits the trailing plain run.
            let (mut runtime, handle) = mount_field(seed);

            // C8 edit-point unification: paste now honors the CARET (the same
            // fix RichTextArea received in Phase 6). Position the caret at the
            // model END so this test's intent — "paste appends at the model
            // end" — holds explicitly; the assertions below are unchanged.
            let caret = handle.caret().expect("caret installed at registration");
            caret.set_position(CaretPos("ABcd".chars().count()));

            // Fail before any write if the thread-local mock guard is absent.
            let _ = openapp_platform::clipboard::take_mock_decode_calls();
            Clipboard::set_text("ef").expect("seed clipboard");
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = "v";
                let ch: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(ch.to_string()),
                    modifiers: Modifiers::ACCELERATOR,
                    repeat: false,
                }
                .build()
            });
            assert!(
                openapp_platform::clipboard::mock_decode_calls() > 0,
                "the production paste must consume the isolated mock clipboard"
            );

            let runs = handle.runs_snapshot_for_test();
            // Text is now "ABcdef": bold "AB" + plain "cdef".
            assert_eq!(
                handle.text().with(str::to_owned),
                "ABcdef",
                "paste appends at the model end"
            );
            let styles: Vec<bool> = runs.iter().map(|(_, s)| s.bold).collect();
            assert!(
                styles.contains(&true) && styles.contains(&false),
                "post-paste run list must carry BOTH a bold run and a plain run: {runs:?}"
            );
            // The first run is the seeded bold "AB".
            assert_eq!(runs[0].0, 0..2);
            assert!(
                runs[0].1.bold,
                "leading run stays bold across the paste: {runs:?}"
            );
        })
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Observable 3 — undo restores the run list byte-identical.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn undo_restores_run_list_byte_identical() {
    on_main(|| {
        let (mut runtime, handle) =
            mount_field(StyledString::with_text("hello", RichStyle::default()));

        // Snapshot the pre-edit run list (text + per-run style + byte ranges).
        let before = handle.runs_snapshot_for_test();
        let before_text = handle.text().with(str::to_owned);

        // A set_style-only edit (Cmd+B over a selection) — the kind a plain
        // EditHistory<openapp_text::GapBuffer> CANNOT revert, but StyledString's snapshot undo
        // does.
        let caret = handle.caret().expect("caret installed");
        caret.set_selection(CaretPos(0)..CaretPos(5));
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "b";
            let ch: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(ch.to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(
            handle.style_at_for_test(0).bold,
            "precondition: Cmd+B applied bold"
        );

        // Cmd+Z — undo restores the run list byte-identical.
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "z";
            let ch: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(ch.to_string()),
                modifiers: Modifiers::NONE.with_accelerator(true),
                repeat: false,
            }
            .build()
        });

        assert_eq!(
            handle.text().with(str::to_owned),
            before_text,
            "undo restores the text"
        );
        assert_eq!(
            handle.runs_snapshot_for_test(),
            before,
            "undo must restore the run list (text + per-run RichStyle + byte \
             ranges) byte-identical to the pre-edit snapshot"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Observable 4 — an IME commit over a styled span preserves surrounding runs.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn ime_commit_preserves_surrounding_runs() {
    on_main(|| {
        // Seed a model whose ENTIRE content is bold, so the IME-committed text
        // (inserted at the model end via the production IME dispatch) inherits
        // the surrounding bold run and the run list stays one coalesced bold
        // run — the surrounding style is preserved across the commit.
        let (mut runtime, handle) = mount_field(StyledString::with_text("abc", bold()));

        let runs_before = handle.runs_snapshot_for_test();
        assert!(
            runs_before.iter().all(|(_, s)| s.bold),
            "precondition: the whole seed is bold: {runs_before:?}"
        );

        // Drive the PRODUCTION IME commit path. The committed text lands at
        // the caret's current byte position (the model-end-vs-caret offset is
        // incidental); the load-bearing observable is that the surrounding
        // (bold) runs survive the commit unchanged.
        let _ = runtime.dispatch_event(&UiEvent::ImeCommit {
            text: "X".to_string(),
        });

        // The committed grapheme entered the document (4 bytes total) without
        // disturbing the styling.
        assert_eq!(
            handle.text().with(str::to_owned).len(),
            4,
            "the committed `X` is in the model"
        );
        assert!(
            handle.text().with(str::to_owned).contains('X'),
            "the committed text is present"
        );
        assert!(
            handle.text().with(str::to_owned).contains("abc"),
            "the seeded text survives"
        );
        let runs_after = handle.runs_snapshot_for_test();
        // Every surrounding run (and the inserted span, which inherited the
        // surrounding bold) stays bold — the commit did not drop the styling.
        assert!(
            runs_after.iter().all(|(_, s)| s.bold),
            "the surrounding (bold) runs must survive the IME commit unchanged: \
             {runs_after:?}"
        );
        // The whole post-commit document is one coalesced bold run (the
        // surrounding style was preserved across the commit, not split).
        assert_eq!(
            runs_after.len(),
            1,
            "surrounding bold + bold insert coalesce to one run: {runs_after:?}"
        );
        assert!(
            handle.style_at_for_test(0).bold && handle.style_at_for_test(3).bold,
            "the bold styling spans the whole post-commit document"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Observable 5 — single-line Enter inserts NO newline (and on_submit fires).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn enter_does_not_insert_newline_and_fires_submit() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let submitted: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&submitted);

        let mut runtime = Runtime::new(WindowId::MAIN);
        let builder = rich_text_field(StyledString::with_text("hello", RichStyle::default()));
        let _sub_builder_submitted = builder
            .submitted()
            .subscribe(move |text| sink.borrow_mut().push(text.to_string()));
        let handle = builder.handle();
        let widget = builder.build();
        let widget_box: Box<dyn Widget> = Box::new(widget);
        let (widget_id, _h) = runtime.insert_dyn_scoped(widget_box);
        runtime.set_root(widget_id);
        runtime
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(widget_id));
        runtime.layout(Size {
            width: 400.0,
            height: 40.0,
        });

        // A plain Enter is not a single-line field's business (owner ruling
        // 2026-09-13: Shift+Enter submits by default): no newline, no
        // submission, and the keystroke is left unhandled.
        let plain = runtime.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Enter,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        assert_eq!(plain, openapp_platform::EventResult::Ignored);
        assert_eq!(
            handle.text().with(str::to_owned),
            "hello",
            "a plain Enter inserts no newline"
        );
        assert!(
            submitted.borrow().is_empty(),
            "a plain Enter does not submit by default"
        );

        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Enter,
                modifiers: Modifiers::SHIFT,
                repeat: false,
            }
            .build(),
        );

        // The model text gained NO newline (single-line invariant).
        assert_eq!(
            handle.text().with(str::to_owned),
            "hello",
            "single-line RichTextField: Shift+Enter must NOT insert a newline"
        );
        assert!(
            !handle.text().with(str::to_owned).contains('\n'),
            "no `\\n` may appear in the model after Enter"
        );
        // on_submit fired exactly once with the current text.
        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(
            *submitted.borrow(),
            vec!["hello".to_string()],
            "Enter must fire on_submit once with the current text"
        );
    });
}
