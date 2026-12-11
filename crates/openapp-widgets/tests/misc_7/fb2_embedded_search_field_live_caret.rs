//! FB2 — the find bar's search input is a REAL focusable
//! `TextField<EditHistory<openapp_text::GapBuffer>>` with a caret and mid-string editing (gap D2
//! of the Phase 6.7 mandate). This witness was written RED-first and GREENED
//! when phase6.7-findbar FB2 landed; the history below is kept as the
//! band-aid-immunity argument (why a re-stubbed append-only query cannot
//! satisfy it). Main-green (2026-09-12): the caret-byte read settles the derived
//! projection first — under option D nothing settles inside a dispatch.
//!
//! HISTORICAL GAP the witness was written against (file:line, base origin/main
//! c1cdfc0b4):
//!   - crates/openapp-widgets/src/find_bar.rs:309 — the search "input" is
//!     a bespoke append-only `query: Signal<String>` with NO caret.
//!   - crates/openapp-widgets/src/find_bar.rs:818 — `set_search_query`
//!     `Signal::set`s the WHOLE string (the only query mutation path).
//!   - crates/openapp-widget/src/runtime.rs:5219 — the TextInput intercept
//!     arm does `format!("{}{}", current, text)` while `find_bar.is_some()`
//!     and returns `Handled` — a pure APPEND that swallows TextInput before
//!     any focused widget can see it (so there is no in-field cursor).
//!   - crates/openapp-widget/src/runtime.rs:5142 — the Backspace arm pops
//!     the LAST char only; there is NO Arrow / Home / End / selection
//!     handling for the query at all.
//!
//! WHY RED today (two independent failures, both downstream observables):
//!   (1) TEXT — typing `a` `b` `c`, then `ArrowLeft`, then `X` through the
//!       REAL dispatcher must yield a MID-STRING insert "abXc". The current
//!       append-only intercept ignores ArrowLeft entirely and appends `X`,
//!       so `current_search_query()` reads "abcX". (The query becomes the
//!       embedded search field's `text_signal()` in Stage 2 — same read,
//!       real model behind it.)
//!   (2) CARET — after the insert the focused widget's caret must sit at
//!       byte 3 (between "ab" and "Xc"). Today the search "input" is not a
//!       widget at all, so NOTHING in the arena is focused after Cmd+F and
//!       there is no caret to read — `focused()` is `None` (or, if some
//!       unrelated widget is focused, it is not the search field and its
//!       caret is meaningless). Either way the byte-3 assertion fails.
//!
//! BAND-AID-IMMUNE (AP#15): the observables are the SEARCH FIELD'S OWN
//! bound model (read via the live arena re-resolution path through
//! `Runtime::find_bar_view().current_search_query()`, which Stage 2 wires
//! to the field's `text_signal()`) and the FOCUSED widget's live caret byte
//! position (read via `Runtime::focus().focused()` → `arena().get(id)` →
//! `Widget::__ime_caret_get_position()`, USV==byte for ASCII). A re-stub of
//! ANY query `Signal` cannot (a) produce a mid-string insert from an
//! append-only setter, nor (b) put a real focusable `TextField` (with a
//! `register_text_model`-allocated `Caret`) into the arena + tab ring such
//! that ArrowLeft moves a cursor. Only the genuine Stage-2 wiring — embed
//! the `TextField` as a popup-body child drained via `insert_dyn`
//! (register_text_model allocates the Caret), expose it in `children()` so
//! it joins the popup scope tab-ring + self-focuses, and DELETE the
//! runtime intercept arms so TextInput/ArrowLeft reach the focused field —
//! flips both assertions GREEN.
//!
//! GREENS ON (production mechanism): Stage-2 wiring of the chosen design.
//! dispatch_event(TextInput "a"/"b"/"c") → focused embedded TextField →
//! handle_text_input inserts at the caret; dispatch_event(KeyDown
//! ArrowLeft) → nav_caret(NavDir::Left) (text_field.rs:1693-1722) moves the
//! caret to byte 2; dispatch_event(TextInput "X") inserts at byte 2 →
//! "abXc", caret advances to byte 3.
//!
//! AP#18 REVERT-REPLAY: after FB2 greens this, reverting the Stage-2 wiring
//! (re-introduce the append-only `query` Signal + the runtime TextInput /
//! Backspace intercept arms; drop the embedded TextField from the body's
//! `children()`) MUST re-RED both assertions — text reverts to "abcX" and
//! the focused-caret read reverts to `None`.
//!
//! DO NOT delete this test. DO NOT add `#[ignore]`. DO NOT weaken/invert
//! the assertions. A RED here is the executable acceptance gate for FB2 —
//! see docs/build/WORKFLOW_PLANNING_GUIDE.md "RED tests on main are the
//! point". Registry: docs/build/phase6.7-findbar/INDEX.md (gap FB2).

use std::sync::Once;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_text::EditHistory;
use openapp_widget::Runtime;
use openapp_widgets::{text_field, TextField};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Install both registry factories once per test binary — matches the
/// sibling `find_bar_live_target_search.rs` harness so the embedded
/// search field's `register_text_model` (caret allocation) and any
/// `register_findable` resolution have their factories live.
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// Construct a fresh per-window [`Runtime`] containing one external
/// [`TextField`] as the root (the "document" the find bar searches), laid
/// out wide enough for the right-anchored bar. Returns the runtime + the
/// document field's arena id.
fn make_runtime(window_id: WindowId, content: &str) -> (Runtime, WidgetId) {
    install_defaults();
    // Install an en-US translator over this crate's i18n catalog so the
    // find-bar labels resolve to their English source (mirrors the sibling
    // find_bar test harness — keeps any label-resolving paint path clean).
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
        width: 800.0,
        height: 600.0,
    });
    (runtime, id)
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

/// Read the live caret byte position of whatever widget the per-window
/// [`FocusManager`] currently reports as focused. Returns `None` when
/// nothing is focused or the focused widget exposes no caret.
///
/// The focused field's caret position is resolved off the arena's
/// `caret_position_signal` registry — the caret PLACEMENT each caret-owning
/// widget self-registers (lane-A closer; was the `position_usv` `Signal`); its
/// `usv` field is a USV count
/// (Phase 3.1 D1); for the ASCII content this test uses, USV == byte, so the
/// value is the caret BYTE position directly.
fn focused_caret_byte(runtime: &Runtime) -> Option<usize> {
    let focused_id = runtime.focus().focused().map(|h| h.id())?;
    runtime
        .arena()
        .caret_position_signal(focused_id)
        .map(|s| s.peek().usv)
}

/// FB2 — typing `abc`, ArrowLeft, `X` into the surfaced find bar via the
/// REAL dispatcher must perform a MID-STRING insert ("abXc") with the
/// search field's caret landing at byte 3, NOT an append ("abcX").
///
/// RED today (gap find_bar.rs:309 / runtime.rs:5219): the TextInput
/// intercept appends unconditionally and ignores ArrowLeft, so the query
/// reads "abcX"; and the search "input" is not a focusable widget, so
/// there is no caret to read after the edit.
#[test]
fn embedded_search_field_mid_string_insert_and_caret() {
    on_main(|| {
        // Empty document — we only care about the SEARCH field's own model
        // + caret here; FB5 covers searching the live target.
        let (mut runtime, doc_id) = make_runtime(wid(670), "");
        runtime.set_find_target_id_for_test(Some(doc_id));

        // Surface the bar via the real Cmd+F dispatcher path. Stage 2
        // mounts the popup body whose embedded search TextField self-focuses
        // (or is the popup scope's first focusable in the tab ring), so the
        // subsequent TextInput/ArrowLeft reach it through the generic
        // focus-driven non-spatial dispatch.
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

        // Type 'a', 'b', 'c' → search field reads "abc", caret at byte 3.
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "a";
            let s: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: s.to_string(),
            }
            .build()
        });
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "b";
            let s: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: s.to_string(),
            }
            .build()
        });
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "c";
            let s: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: s.to_string(),
            }
            .build()
        });

        // Move the caret one grapheme LEFT (between "ab" and "c").
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowLeft,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });

        // Type 'X' AT the caret → a mid-string insert: "abXc".
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "X";
            let s: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: s.to_string(),
            }
            .build()
        });

        // OBSERVABLE 1 — the search field's bound text. `current_search_query`
        // forwards the bar's query, which Stage 2 wires to the embedded
        // field's `text_signal()` (the real model). An append-only intercept
        // can only ever produce "abcX".
        let query = runtime
            .find_bar_view()
            .expect("bar still surfaced")
            .current_search_query();
        assert_eq!(
            query, "abXc",
            "ArrowLeft + type must MID-STRING insert into the search field's \
             bound model (got {query:?}; an append-only query yields \"abcX\")"
        );

        // OBSERVABLE 2 — the focused widget's live caret byte position. After
        // inserting 'X' at byte 2 the caret advances to byte 3. Today the
        // search input is not a focusable widget, so there is no focused
        // caret to read (None != Some(3)).
        // `caret_position_signal` is the arena's READ-ONLY caret projection; it
        // reflects the canonical `CursorState` after derived settlement
        // (docs/selection-text-inventory.md, "Settlement and command
        // semantics": a captured read-only projection is read "after normal
        // derived settlement"). Under option D (main-green D1, ARCH §4.3
        // "Event boundary") nothing settles INSIDE a dispatch, so settle here
        // exactly as the next event boundary / frame would before reading.
        openapp_signals::SignalRuntime::settle_derived();
        let caret_byte = focused_caret_byte(&runtime);
        assert_eq!(
            caret_byte,
            Some(3),
            "the embedded search field's caret must sit at byte 3 after the \
             mid-string insert (got {caret_byte:?}); RED today because the \
             search input is a bespoke append-only Signal with no caret and \
             no focusable widget in the arena"
        );
    });
}
