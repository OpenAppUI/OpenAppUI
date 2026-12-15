//! INTENTIONAL RED — p6-05b behavioral witness for the multi-line
//! `RichTextArea<M, B = NoBlockRenderer>` styled-edit path (phase6 p6-05b card).
//!
//! EXPECTED TO FAIL until the p6-05b `RichTextArea` styled deltas land (the
//! bold/italic/underline shortcut arm, the styled-paste branch, the styled
//! snapshot-undo, the IME run-preservation, AND — the band-aid-immune core of
//! this card — the MULTI-LINE Enter that INSERTS a `\n` at the caret routed
//! through `replace_styled` so the newline carries the boundary style).
//! Authored AT EXECUTION (a behavioral RED cannot pre-compile against the
//! absent `RichTextArea`), so it lands GREEN on the same commit as the
//! production wiring.
//!
//! ## Band-aid immunity (AP#15)
//!
//! Every observable is the model's REAL state — the styled run list (`runs_in`
//! / `style_at`, surfaced through the `RichTextAreaHandle` that shares the
//! widget's `Rc<RefCell<StyledString>>`) and the real model TEXT — driven
//! through the PRODUCTION event path (`Runtime::dispatch_event` of synthetic
//! `UiEvent::KeyDown` / `UiEvent::ImeCommit`). NEVER a return value, a trace,
//! or a `NextWake` proxy — the shortcut / Enter arm returns
//! `EventResult::Handled` regardless, so a return-value green is impossible.
//! The run list + text are read AFTER the production keystroke.
//!
//! The multi-line Enter observable is the CONTRAST with the single-line
//! `RichTextField` (p6-05a, whose witness asserts Enter inserts NO `\n` and
//! fires submit): here Enter MUST insert a `\n` into the real model text, and
//! the inserted newline MUST carry a styled run (it routed through
//! `replace_styled`, not plain `replace`).
//!
//! ## AP#18 revert-replay
//!
//! Reverting the Cmd+B shortcut arm → observable 1 re-REDs (the run list no
//! longer carries `bold`). Reverting the styled-paste branch → observable 2
//! re-REDs (pasted runs lose their style). Reverting the styled snapshot-undo →
//! observable 3 re-REDs (the undo diverges). Reverting the IME path → observable
//! 4 re-REDs. **Reverting the multi-line Enter arm so Enter does NOT insert a
//! `\n` (or routing it through plain `TextModel::replace` so the newline lacks
//! a styled run) → observable 5 re-REDs.** GREEN ⇔ the live `RichTextArea`
//! applies styles + preserves runs through paste / undo / IME, and Enter
//! inserts a styled newline (multi-line).
//!
//! ## DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

use openapp_geo::Size;
use openapp_platform::{Clipboard, Key, Modifiers, UiEvent, WindowId};
use openapp_text::{BytePos, CaretPos, RichStyle, StyledString, StyledTextModel};
use openapp_widget::{Runtime, Widget, WidgetHandle};
use openapp_widgets::{rich_text_area, RichTextAreaHandle};

mod p6_05b_common {

    /// Route `f` onto the singleton worker thread (single-thread-affine signal
    /// runtime — ARCH §4.3). Mirrors the locale-service witness template.
    pub use openapp_widgets_testkit::on_main;
}

use p6_05b_common::on_main;

/// `bold()` RichStyle helper.
fn bold() -> RichStyle {
    RichStyle::default().with_bold(true)
}

/// Build a focused, arena-mounted `RichTextArea` (default `B = NoBlockRenderer`)
/// seeded with `model`, and return the `(Runtime, handle)`. The caret is
/// installed by the production `__register_text_model` hook (fired during
/// `insert_dyn`) because the default text-model registry factory is installed
/// first. Mirrors the p6-05a field mount.
fn mount_area(model: StyledString) -> (Runtime, RichTextAreaHandle<StyledString>) {
    openapp_text::install_default_text_model_registry_factory();

    let mut runtime = Runtime::new(WindowId::MAIN);
    let builder = rich_text_area(model);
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
        height: 120.0,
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
            mount_area(StyledString::with_text("hello", RichStyle::default()));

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
            // Seed the model with a leading BOLD run + a trailing plain run, then
            // paste plain text at the end. The pasted span adopts the
            // insertion-point run style (left-bias boundary insertion). The
            // post-paste run list must carry BOTH the seeded bold run and the
            // pasted plain run (the run LIST, not a return value).
            let mut seed = StyledString::new();
            seed.replace_styled(BytePos(0)..BytePos(0), "AB", bold());
            seed.replace_styled(BytePos(2)..BytePos(2), "cd", RichStyle::default());
            let (mut runtime, handle) = mount_area(seed);

            // Phase 6 hardening: paste now honors the CARET (the edit-point
            // unification fix). Position the caret at the model END so this test's
            // intent — "paste appends at the model end" — holds explicitly; the
            // assertions below are unchanged.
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
            mount_area(StyledString::with_text("hello", RichStyle::default()));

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
        // (inserted via the production IME dispatch) inherits the surrounding
        // bold run and the run list stays one coalesced bold run — the
        // surrounding style is preserved across the commit.
        let (mut runtime, handle) = mount_area(StyledString::with_text("abc", bold()));

        let runs_before = handle.runs_snapshot_for_test();
        assert!(
            runs_before.iter().all(|(_, s)| s.bold),
            "precondition: the whole seed is bold: {runs_before:?}"
        );

        // Drive the PRODUCTION IME commit path. The committed text lands at
        // the caret's current byte position; the load-bearing observable is
        // that the surrounding (bold) runs survive the commit unchanged.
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
// Observable 5 — MULTI-LINE Enter INSERTS a styled `\n` at the caret (the
// band-aid-immune core of p6-05b, CRATES.md:1123; the CONTRAST with the
// single-line RichTextField is in p6-05a's witness).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn enter_inserts_styled_newline_into_model() {
    on_main(|| {
        // Seed an all-BOLD model so the boundary-insertion style at the caret
        // is bold; the inserted `\n` must carry that style (it routed through
        // `replace_styled`, not plain `replace`).
        let (mut runtime, handle) = mount_area(StyledString::with_text("ab", bold()));

        // Place the caret at the model end so Enter inserts there.
        let caret = handle.caret().expect("caret installed at registration");
        let end_usv = {
            // 2 graphemes -> USV position 2.
            CaretPos(2)
        };
        caret.set_position(end_usv);

        let text_before = handle.text().with(str::to_owned);
        assert_eq!(text_before, "ab", "precondition: seed is `ab`");
        assert!(
            !text_before.contains('\n'),
            "precondition: no newline before Enter"
        );

        // Drive the PRODUCTION Enter keystroke (no modifiers).
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Enter,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );

        // The model text gained a `\n` — the multi-line invariant (the
        // CONTRAST with the single-line RichTextField). Read the REAL model
        // text, not a return value.
        let text_after = handle.text().with(str::to_owned);
        assert_eq!(
            text_after, "ab\n",
            "multi-line RichTextArea: Enter must INSERT a `\\n` at the caret \
             (real model text)"
        );
        assert!(
            text_after.contains('\n'),
            "the inserted `\\n` must appear in the model text after Enter"
        );

        // The inserted newline carries a styled run — it routed through
        // `replace_styled` with the boundary-insertion (bold) style, NOT plain
        // `TextModel::replace`. The run covering the `\n` byte (offset 2) is
        // bold; the whole bold span coalesces to one run.
        assert!(
            handle.style_at_for_test(2).bold,
            "the inserted `\\n` (byte 2) must carry the boundary (bold) style: \
             style_at(2) = {:?}",
            handle.style_at_for_test(2)
        );
        let runs = handle.runs_snapshot_for_test();
        assert!(
            runs.iter().all(|(_, s)| s.bold),
            "the styled newline coalesces with the surrounding bold run: {runs:?}"
        );
        assert_eq!(
            runs.len(),
            1,
            "bold `ab` + bold `\\n` coalesce to one run: {runs:?}"
        );
        assert_eq!(
            runs[0].0,
            0..3,
            "the single bold run spans the whole 3-byte document: {runs:?}"
        );
    });
}
