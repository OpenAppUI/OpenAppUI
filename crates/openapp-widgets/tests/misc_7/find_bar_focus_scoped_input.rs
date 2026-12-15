//! INTENTIONAL RED — FB1 focus-scoped input (gap D1 / greedy TextInput intercept).
//!
//! EXPECTED TO FAIL until phase6.7-findbar p6-7-11 (+ p6-7-20 focus-scoped
//! claim) greens it. This witness pins the FB1 binding-mandate observable:
//! after ⌘F surfaces the bar, typing while a *document* field is focused must
//! land in the DOCUMENT model and must NOT be swallowed into the bar query —
//! "no global keystroke capture".
//!
//! Two sibling witnesses (both RED for the same root-cause class — global
//! `find_bar.is_some()` intercepts that never gate on focus):
//!   Test 1 — typed character (`UiEvent::TextInput`) must edit the focused
//!     document field, not the bar query.
//!   Test 2 — `Backspace` must delete the focused document field's last char,
//!     not pop the bar query.
//!
//! GAP (re-derived on base c1cdfc0b4):
//!   crates/openapp-widget/src/runtime.rs:5219-5229 — the greedy TextInput
//!   intercept arm: `if let UiEvent::TextInput { text } = event { if
//!   self.find_bar.is_some() { ... bar.set_search_query(...); return
//!   EventResult::Handled } }`. It branches ONLY on `find_bar.is_some()`,
//!   never on which widget is focused, so it swallows EVERY typed character
//!   into the bar query even when a document TextField holds focus, returning
//!   `Handled` before the generic focused-widget three-phase walk
//!   (runtime.rs:6049-6118) can reach the focused field. (The mandate-cited
//!   ~5207 is the comment block; the live intercept code is 5219.)
//!   crates/openapp-widget/src/runtime.rs:5142-5154 — the sibling Backspace
//!   intercept arm (`Key::Backspace if self.find_bar.is_some() && !accel`)
//!   pops the BAR query unconditionally (also never gating on focus), so a
//!   Backspace never reaches the focused document field.
//!
//! WHY RED (the genuine downstream assertion — not a compile/setup/proxy
//! error): we seed a document TextField "hello", surface the bar via the REAL
//! ⌘F dispatcher path, RE-FOCUS the document field via
//! `runtime.focus_mut().focus(WidgetHandle::from_id(doc_id))`, then dispatch
//! `UiEvent::TextInput{"X"}`. TODAY the 5219-5229 intercept eats the "X" into
//! the bar query and returns `Handled`:
//!   (a) the document model stays "hello" (the X never reaches it) — FAILS the
//!       `== "helloX"` assertion; AND
//!   (b) the bar query becomes "X" — FAILS the `== ""` assertion.
//! Both asserts are RED for the SAME root cause (the unconditional intercept).
//!
//! BAND-AID-IMMUNE (AP#15): it asserts TWO real observables — the document
//! field's LIVE model buffer (read via the existing downcast helper
//! `live_text_field(&runtime, doc_id).ax_value_for_test()`, the field's bound
//! `EditHistory<openapp_text::GapBuffer>` text) AND the real bar query string
//! (`runtime.find_bar_view().current_search_query()`). Neither is a
//! return-value / trace / NextWake proxy: a stub that returns `Handled` but
//! mutates nothing cannot satisfy "document text == helloX", and a stub that
//! leaves the query empty without delivering to the doc cannot satisfy it.
//!
//! GREENS ON (production mechanism, MANDATE Stage 1 arena-conversion): delete
//! the runtime.rs:5219-5229 TextInput intercept AND make the popup-body
//! TextInput route (runtime.rs:4837-4841) yield (return `Ignored`) when the
//! focused widget is OUTSIDE the popup's focus scope, so TextInput falls
//! through to the generic focused-widget three-phase walk (runtime.rs:
//! 6049-6118) and reaches the focused document TextField.
//!
//! CRITICAL DESIGN POINT (greenability gate): `TextField::handle` claims
//! `UiEvent::TextInput` UNCONDITIONALLY (Handled at text_field.rs:1654-1659;
//! it does NOT self-gate on focus — it relies on the runtime only delivering
//! TextInput to the FOCUSED chain). `dispatch_to_topmost_popup_body`
//! (runtime.rs:2781-2844) dispatches over the POPUP BODY's chain, NOT the
//! focused widget's chain. So merely embedding a `TextField` in the popup body
//! is NOT sufficient: if the body (or its `TextField`) claims TextInput while
//! a DOCUMENT field is focused, the bar stays greedy even as a popup. The fix
//! MUST make `FindBarBody::handle` return `Ignored` for TextInput / character
//! KeyDown unless the currently-focused widget is its own search field (or a
//! descendant in its scope) — the one behavioral divergence from
//! CommandPalette (which is effectively modal and claims all input while
//! mounted). The observable greens specifically on this focus-scoped gating,
//! not merely on the arena conversion.
//!
//! AP#18 revert-replay: after FB1 greens this, reverting the intercept
//! deletion + the focus-scoped `FindBarBody::handle` gate re-installs the
//! greedy capture and re-RED's BOTH asserts. The witness is load-bearing for
//! that exact mechanism.
//!
//! DO NOT delete this file. DO NOT add `#[ignore]`. It lands un-`#[ignore]`'d
//! RED and STAYS RED until the listed card greens it (then it is a permanent
//! regression guard against re-introducing global keystroke capture).
//!
//! Registry: docs/build/phase6.7-findbar/INDEX.md (card FB1 / p6-7-11).

#![forbid(unsafe_code)]

use std::sync::Once;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_text::EditHistory;
use openapp_widget::{Runtime, Widget, WidgetHandle};
use openapp_widgets::{text_field, TextField};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Install both registry factories once per test binary (mirrors the sibling
/// `find_bar_live_target_search.rs` harness: the text-model factory backs the
/// `TextField` caret + model registration, the findable factory backs the
/// live-search bridge).
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// Build a per-window [`Runtime`] whose root is a single document
/// [`TextField`] seeded with `content`. Returns the runtime + the field id.
fn make_runtime_with_text_field(window_id: WindowId, content: &str) -> (Runtime, WidgetId) {
    install_defaults();
    let model = EditHistory::new(openapp_text::GapBuffer::from(content.to_string()));
    let widget: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(model).build();
    let mut runtime = Runtime::new(window_id);
    runtime.set_find_bar(openapp_widgets::find_bar_surface);
    let (id, _handle) = runtime.insert_dyn_scoped(Box::new(widget));
    runtime.set_root(id);
    runtime.layout(Size {
        width: 200.0,
        height: 30.0,
    });
    (runtime, id)
}

/// Borrow the live document [`TextField`] back from the arena by downcasting
/// the `&dyn Widget` through the `Any` supertrait — the same upcast path the
/// sibling live-target harness uses. `ax_value_for_test()` reads the field's
/// bound `EditHistory<openapp_text::GapBuffer>` model text (a REAL buffer, not a proxy).
fn live_text_field(
    runtime: &Runtime,
    id: WidgetId,
) -> std::cell::Ref<'_, TextField<EditHistory<openapp_text::GapBuffer>>> {
    // p7-3-01b: the arena lives behind `Rc<RefCell<…>>` — project the
    // shared guard onto the concrete widget (`Ref::map`); method-call
    // shapes at the call sites are unchanged via auto-deref.
    std::cell::Ref::map(runtime.arena(), |a| {
        let w = a.get(id).expect("widget present in arena");
        let any_ref: &dyn std::any::Any = w as &dyn std::any::Any;
        any_ref
            .downcast_ref::<TextField<EditHistory<openapp_text::GapBuffer>>>()
            .expect("arena widget is the seeded document TextField")
    })
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

/// FB1 — focus-scoped input: after ⌘F surfaces the bar, RE-FOCUSING the
/// document field and typing must land in the DOCUMENT model, and the bar
/// query must stay empty (no global keystroke capture).
///
/// RED today: the runtime.rs:5219-5229 TextInput intercept swallows the typed
/// "X" into the bar query unconditionally, so the document text stays "hello"
/// (assert a) AND the bar query becomes "X" (assert b).
#[test]
fn typing_into_focused_document_field_after_cmd_f_lands_in_document_not_bar() {
    on_main(|| {
        let (mut runtime, doc_id) = make_runtime_with_text_field(wid(671), "hello");
        // The document field is the live find target (mirrors the real path
        // where ⌘F resolves the focused field), keeping the surfaced bar wired
        // to a real live-search target exactly as production does.
        runtime.set_find_target_id_for_test(Some(doc_id));

        // 1. Surface the bar via the REAL ⌘F dispatcher path.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(
            runtime.find_bar_view().is_some(),
            "⌘F must surface the find bar"
        );

        // 2. RE-FOCUS the document field — the user returning to the document.
        //    After this, typed characters MUST flow to the document, NOT be
        //    captured by the bar. (The ⌘F auto-focus — p6-7-20 — moved focus to
        //    the embedded search field; this explicit re-focus is the user
        //    clicking back into the document.)
        runtime
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(doc_id));

        // 2a. Move the document caret to the END (DRIVING re-author, p6-7-13):
        //     the caret defaults to position 0, so without this the typed "X"
        //     would prepend ("Xhello"). `End` is a focus-scoped nav delivered to
        //     the now-focused document field; it models the user clicking at the
        //     end of the document. The asserted observable ("helloX") is
        //     unchanged — the char still lands in the DOCUMENT, not the bar.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::End,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });

        // 3. Type "X" while the document field is focused.
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "X";
            let text: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: text.to_string(),
            }
            .build()
        });

        // (a) REAL OBSERVABLE #1 — the document field's live model buffer must
        //     have received the "X": "hello" -> "helloX".
        assert_eq!(
            live_text_field(&runtime, doc_id).ax_value_for_test(),
            "helloX",
            "typing into the focused DOCUMENT field after ⌘F must land in the \
             document model (no global keystroke capture) — RED today: the \
             runtime.rs:5219-5229 TextInput intercept swallows it into the bar"
        );

        // (b) REAL OBSERVABLE #2 — the bar query must stay EMPTY (the "X" was
        //     never destined for the bar; the document field was focused).
        let query = runtime
            .find_bar_view()
            .expect("bar still surfaced")
            .current_search_query();
        assert_eq!(
            query, "",
            "the bar query must stay empty when a document field is focused — \
             RED today: the greedy intercept routes the typed 'X' into the bar \
             query unconditionally"
        );
    });
}

/// FB1 — focus-scoped Backspace (sibling of the greedy TextInput intercept).
///
/// After ⌘F surfaces the bar and the document field is re-focused, a plain
/// Backspace must delete the FOCUSED document field's last char ("hello" ->
/// "hell") while the bar query stays UNCHANGED-EMPTY — i.e. Backspace routes
/// to the focused document, not to the bar.
///
/// GAP: crates/openapp-widget/src/runtime.rs:5142-5154 — the sibling Backspace
/// intercept arm (`Key::Backspace if self.find_bar.is_some() && !accel`) pops
/// the BAR query unconditionally (never gating on focus) and returns
/// `Handled`, so the focused document field's caret-anchored Backspace
/// (text_field.rs:1664-1672; no-caret fallback `backspace_at_model_end`
/// deletes the model's last grapheme) is never reached.
///
/// RED today (genuine downstream assertion): the document model stays "hello"
/// (the 5142-5154 intercept consumes the Backspace and pops the empty bar
/// query instead) — FAILS the `== "hell"` assertion. The bar query stays
/// empty in BOTH the buggy and fixed worlds (it is already empty, so popping
/// it is a no-op), so the LOAD-BEARING red observable is the document model:
/// a band-aid that merely keeps the query empty cannot satisfy "document text
/// == hell".
///
/// GREENS ON: delete the runtime.rs:5142-5154 Backspace intercept and route
/// Backspace through the focus-scoped popup dispatch / generic focused-widget
/// three-phase walk (runtime.rs:6049-6118) to the focused document TextField,
/// with `FindBarBody::handle` yielding (return `Ignored`) for Backspace /
/// character KeyDown when the focused widget is OUTSIDE the popup scope (the
/// same gate the TextInput witness above pins).
///
/// AP#18 revert-replay: reverting the intercept deletion + the focus-scoped
/// `FindBarBody::handle` gate re-installs the capture and re-RED's the
/// document-model assertion.
#[test]
fn backspace_into_focused_document_field_after_cmd_f_deletes_document_not_bar_query() {
    on_main(|| {
        let (mut runtime, doc_id) = make_runtime_with_text_field(wid(672), "hello");
        runtime.set_find_target_id_for_test(Some(doc_id));

        // 1. Surface the bar via the REAL ⌘F dispatcher path.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(
            runtime.find_bar_view().is_some(),
            "⌘F must surface the find bar"
        );

        // Pre-condition: the freshly-surfaced bar query is empty.
        assert_eq!(
            runtime
                .find_bar_view()
                .expect("bar surfaced")
                .current_search_query(),
            "",
            "the freshly-surfaced bar query starts empty (pre-condition)"
        );

        // 2. RE-FOCUS the document field — the user returning to the document.
        //    (The ⌘F auto-focus — p6-7-20 — moved focus to the embedded search
        //    field; this explicit re-focus is the user clicking back into the
        //    document.)
        runtime
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(doc_id));

        // 2a. Move the document caret to the END (DRIVING re-author, p6-7-13):
        //     the caret defaults to position 0, where a Backspace deletes
        //     nothing. `End` is a focus-scoped nav to the now-focused document
        //     field (the user clicking at the end of the document). The asserted
        //     observable ("hell") is unchanged — the Backspace deletes the
        //     DOCUMENT's last char, never touching the bar query.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::End,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });

        // 3. Press Backspace while the document field is focused.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Backspace,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });

        // (a) REAL OBSERVABLE (load-bearing) — the document field's live model
        //     buffer must have lost its last char: "hello" -> "hell".
        assert_eq!(
            live_text_field(&runtime, doc_id).ax_value_for_test(),
            "hell",
            "Backspace into the focused DOCUMENT field after ⌘F must delete the \
             document's last char (no global keystroke capture) — RED today: \
             the runtime.rs:5142-5154 Backspace intercept pops the bar query \
             instead, leaving the document untouched"
        );

        // (b) REAL OBSERVABLE — the bar query must stay UNCHANGED-EMPTY:
        //     Backspace did not touch the bar.
        let query = runtime
            .find_bar_view()
            .expect("bar still surfaced")
            .current_search_query();
        assert_eq!(
            query, "",
            "Backspace routed to the focused document must leave the bar query \
             unchanged-empty"
        );
    });
}
