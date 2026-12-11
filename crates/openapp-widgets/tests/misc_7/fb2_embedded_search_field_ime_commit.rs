//! INTENTIONAL RED — Phase 6.7 find-bar gap **FB2** (real focusable
//! search field + caret + ordinary editing/selection/IME).
//!
//! EXPECTED TO FAIL until phase6.7-findbar card **FB2** (embed a real
//! `TextField<EditHistory<openapp_text::GapBuffer>>` as the find bar's search input —
//! Stage 2 of the MANDATE design). DO-NOT delete this file, DO-NOT add
//! `#[ignore]`, DO-NOT weaken/invert the assertion. Its RED status is the
//! executable acceptance gate for FB2; CI tolerates the project's
//! known-RED backlog. Registry: `docs/build/phase6.7-findbar/INDEX.md`.
//!
//! ── What it pins (band-aid-immune observable) ──────────────────────────
//! After Cmd+F surfaces the bar, this witness drives a REAL IME sequence
//! through `Runtime::dispatch_event`:
//!   `UiEvent::ImeComposition { preedit: "あ", .. }`  then
//!   `UiEvent::ImeCommit  { text: "あ" }`
//! and then asserts the bar's bound search-query model now CONTAINS the
//! committed "あ" (read via the `FindBarView::current_search_query()`
//! observable — the same query the live-search ops read). That is the
//! genuine spec-mandated downstream effect: the IME state machine
//! committed into the focused embedded search field's bound model. It is
//! NOT a return-value / trace / NextWake proxy — it reads the model text
//! the field would search against.
//!
//! ── Why it is RED today (gap) ──────────────────────────────────────────
//! The IME pre-dispatch arm in `crates/openapp-widget/src/runtime.rs`
//! (the `match event { UiEvent::ImeComposition .. / ImeCommit .. }` block
//! at runtime.rs:5246-5276 → `dispatch_ime_composition` /
//! `dispatch_ime_commit` at runtime.rs:6565 / 6809) resolves the
//! **focused widget's** `__ime_text_model_token`
//! (runtime.rs:6613-6614 / 6814-6815) and mutates only THAT model.
//!
//! Today the find bar's search "input" is a bespoke append-only
//! `Signal<String>` (`crates/openapp-widgets/src/find_bar.rs` `query`
//! field, mutated only via `set_search_query` → `Signal::set`). It is
//! NOT a `Widget`, owns NO `TextModelToken`, and is never focused — so the
//! IME arm finds no token for it and never mutates it. Separately, the
//! runtime's TextInput intercept (runtime.rs:5219-5228, active while
//! `self.find_bar.is_some()`) only folds `UiEvent::TextInput` into the
//! query by raw `format!` append — IME is a SEPARATE event the intercept
//! does not touch, so a composed/committed "あ" never reaches the query.
//! Result: `current_search_query()` is still empty after the IME commit →
//! the assertion fails RED for the right reason.
//!
//! ── How FB2 greens it (production mechanism) ───────────────────────────
//! Stage 2 embeds a real `TextField<EditHistory<openapp_text::GapBuffer>>` as the search
//! input, OWNED + drained (`arena.insert_dyn`) by the popup body that
//! Stage 1 mounts. `insert_dyn` fires `register_text_model`
//! (text_field.rs:2742) which allocates the production `Caret` from the
//! minted `TextModelToken` (text_field.rs:2758-2759) and makes
//! `__ime_text_model_token()` return `Some` (text_field.rs:2823-2830).
//! The field is `is_focusable()` (text_field.rs:1733) and becomes the
//! focused widget inside the popup scope; the bespoke `query` retires to
//! the field's `text_signal()`. THEN the IME arm resolves the focused
//! embedded field's token and `dispatch_ime_commit` calls
//! `__ime_caret_set_position` (text_field.rs:2842) after `ime_replace`,
//! so the committed "あ" lands in the field's `EditHistory<openapp_text::GapBuffer>` at the
//! caret — and `current_search_query()` (now reading `text_signal()`)
//! observes it. GREEN.
//!
//! ── AP#18 revert-replay ────────────────────────────────────────────────
//! Reverting the FB2 wiring (deleting the embedded `TextField` /
//! re-instating the bespoke `query` Signal) re-RED's this witness: with
//! no focusable token-owning search field, the IME arm again finds no
//! token and the query stays empty.

#![forbid(unsafe_code)]

use std::sync::Once;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{Key, Modifiers, UiEvent, WindowId};
use openapp_text::EditHistory;
use openapp_widget::Runtime;
use openapp_widgets::{text_field, TextField};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Install both registry factories once per test binary (mirrors the
/// sibling `find_bar_live_target_search.rs` harness).
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// Construct a fresh per-window [`Runtime`] with one [`TextField`] as the
/// root document field. Returns the runtime + the field's arena id. The
/// root field is the SEARCH TARGET (a separate widget from the bar's own
/// search input) — its presence proves Cmd+F has something to bind and
/// makes the "IME must reach the BAR's field, not the document field"
/// distinction load-bearing.
fn make_runtime_with_text_field(window_id: WindowId, content: &str) -> (Runtime, WidgetId) {
    install_defaults();
    // Install an en-US translator over this crate's i18n catalog so the
    // bar's labels/counters resolve to English source (mirrors the
    // sibling find_bar test harness).
    let i18n_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
    openapp_i18n::install_translator(std::rc::Rc::new(
        openapp_i18n::FluentTranslator::from_roots(&[openapp_geo::Locale::EN_US], &[i18n_dir])
            .expect("en-US FluentTranslator over crates/openapp-widgets/i18n"),
    ));
    let model = EditHistory::new(openapp_text::GapBuffer::from(content.to_string()));
    let widget: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(model).build();
    let mut runtime = Runtime::new(window_id);
    runtime.set_find_bar(openapp_widgets::find_bar_surface);
    let (id, _handle) = runtime.insert_dyn_scoped(Box::new(widget));
    runtime.set_root(id);
    runtime.layout(Size {
        width: 360.0,
        height: 200.0,
    });
    (runtime, id)
}

/// An IME pre-edit (in-progress composition) of `preedit`.
fn ime_composition(preedit: &str) -> UiEvent {
    UiEvent::ImeComposition {
        preedit: preedit.to_string(),
        // Caret at the end of the preedit (byte range).
        cursor: Some((preedit.len(), preedit.len())),
    }
}

/// An IME commit of `text`.
fn ime_commit(text: &str) -> UiEvent {
    UiEvent::ImeCommit {
        text: text.to_string(),
    }
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

/// FB2: an IME composition + commit driven through the real
/// `dispatch_event` pre-dispatch arm AFTER Cmd+F surfaces the bar must
/// land the committed "あ" in the bar's bound search-query model.
///
/// RED today: the bespoke query `Signal<String>` is not a focusable,
/// token-owning widget, so the IME arm resolves no token for it and the
/// query stays empty. GREEN after FB2 embeds a real focusable
/// `TextField` whose `text_signal()` IS the query.
#[test]
fn ime_commit_lands_in_embedded_search_field_query() {
    on_main(|| {
        let (mut runtime, id) = make_runtime_with_text_field(wid(671), "hello world");
        // Bind a live target so Cmd+F surfaces a fully-wired bar (mirrors
        // the live-target witnesses).
        runtime.set_find_target_id_for_test(Some(id));

        // Surface the bar via the real Cmd+F dispatcher path.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(
            runtime.find_bar_mut().is_some(),
            "Cmd+F must surface a find bar"
        );

        // Drive a real IME sequence: compose then commit "あ". These flow
        // through the runtime IME pre-dispatch arm (runtime.rs:5246-5276),
        // which resolves the FOCUSED widget's `__ime_text_model_token`.
        let _ = runtime.dispatch_event(&ime_composition("あ"));
        let _ = runtime.dispatch_event(&ime_commit("あ"));

        // The genuine downstream effect: the bar's bound search-query
        // model now contains the committed "あ".
        let view = runtime
            .find_bar_view()
            .expect("bar still surfaced after IME");
        assert_eq!(
            view.current_search_query(),
            "あ",
            "an IME commit driven through dispatch_event must land in the \
             bar's embedded search field (its bound query model) — proving \
             a real focusable, token-owning search input received focus + IME"
        );
    });
}

/// FB2 (mid-string caret evidence): after committing "あ" into the empty
/// search field, a SECOND IME commit of "い" appends — so the query reads
/// "あい". A bespoke append-only `Signal<String>` driven by the
/// TextInput-only intercept never sees EITHER IME commit, so this stays
/// empty RED today. Greens when the embedded `TextField`'s caret advances
/// past the first commit and the second commit inserts AT the caret.
#[test]
fn two_ime_commits_accumulate_at_caret_in_search_field() {
    on_main(|| {
        let (mut runtime, id) = make_runtime_with_text_field(wid(672), "hello world");
        runtime.set_find_target_id_for_test(Some(id));

        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(runtime.find_bar_mut().is_some(), "Cmd+F must surface a bar");

        // First IME-composed character.
        let _ = runtime.dispatch_event(&ime_composition("あ"));
        let _ = runtime.dispatch_event(&ime_commit("あ"));
        // Second IME-composed character — must insert AFTER the first
        // (caret advanced past "あ"), giving "あい".
        let _ = runtime.dispatch_event(&ime_composition("い"));
        let _ = runtime.dispatch_event(&ime_commit("い"));

        let view = runtime
            .find_bar_view()
            .expect("bar still surfaced after two IME commits");
        assert_eq!(
            view.current_search_query(),
            "あい",
            "two IME commits must accumulate at the embedded search field's \
             advancing caret — proving a real caret, not a no-op stub"
        );
    });
}
