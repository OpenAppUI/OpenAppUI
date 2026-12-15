//! INTENTIONAL RED — band-aid-immune witness for find-bar gap **FB1**
//! (D1: GREEDY input).
//!
//! EXPECTED TO FAIL until phase6.7-findbar **FB1** (arena-widget
//! conversion + focus-scoped input). DO NOT add `#[ignore]`, DO NOT
//! delete this file, DO NOT comment it out, DO NOT weaken/invert the
//! assertions.
//!
//! Registry: `docs/build/phase6.7-findbar/INDEX.md`.
//!
//! ## The gap (file:line)
//!
//! While the find bar is surfaced, the dispatcher's GREEDY `TextInput`
//! intercept arm —
//! `crates/openapp-widget/src/runtime.rs:5219-5229`
//! (`if let UiEvent::TextInput { text } = event { if self.find_bar.is_some()
//! { ... bar.set_search_query(...); return EventResult::Handled; } }`) —
//! fires for **every** `TextInput` while the bar is open, BEFORE the IME
//! pre-dispatch + the generic 3-phase focus walk. So a keystroke aimed at
//! a *different* focused field is swallowed by the bar's query and never
//! reaches the document the user is editing. The bar captures input
//! globally; only Esc releases it. That is the literal D1 bug.
//!
//! ## Band-aid-immune observable (AP#15)
//!
//! This drives the REAL `Runtime::dispatch_event` path and asserts TWO
//! genuine model states — no return-value / trace / NextWake proxy:
//!
//!   - **(a)** the EXTERNAL document field's LIVE model gained the typed
//!     `'z'` (read back via the same `live_text_field` accessor +
//!     `ax_value_for_test` the 8 landed live-target witnesses use), AND
//!   - **(b)** the bar's query stayed EMPTY (read via
//!     `Runtime::find_bar_view().current_search_query()`).
//!
//! A band-aid that merely flips a return value or re-stubs a helper cannot
//! green this: it asserts the document model actually changed AND the bar
//! model actually did not. Both are the real spec-mandated effect of
//! focus-scoped input.
//!
//! ## Production mechanism it greens on
//!
//! Delete the greedy `TextInput` intercept (runtime.rs:5219-5229) and
//! mount the bar as a real arena `Popup<FindBarBody>` (the CommandPalette
//! precedent) whose body YIELDS (`Ignored`) editing keys so they fall
//! through to whichever `TextField` holds focus (focus-scoped, not global,
//! capture). ⌘F auto-focuses the embedded search field (p6-7-20); the user
//! clicking back into the document RE-FOCUSES it, after which the generic
//! 3-phase walk delivers the keystroke to the focused document field's
//! `TextField::handle` (`text_field.rs:1654` → `insert_at_caret`), while
//! the bar body yields (it claims no editing key) so its query stays empty.
//!
//! ## AP#18 revert-replay
//!
//! Once FB1 lands, RE-ADDING the greedy `if let UiEvent::TextInput { ...
//! find_bar.is_some() ... return Handled }` arm at runtime.rs:5219 re-REDs
//! this file: the document field stops receiving `'z'` AND the bar query
//! reabsorbs it. Conversely, deleting that arm WITHOUT the focus-scoped
//! body claim would let the keystroke reach the document — but the plan's
//! Stage-1/Stage-2 design (focus-scoped `FindBarBody`) is what keeps the
//! bar's OWN field editable; this witness pins only the document-leak half.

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

/// Install both registry factories once per test binary (mirrors the
/// sibling `find_bar_live_target_search.rs` harness).
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// Construct a fresh per-window [`Runtime`] containing one [`TextField`]
/// as the root — the EXTERNAL document field the user is editing.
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

/// Borrow the live document [`TextField`] back from the arena — the same
/// `Any`-downcast accessor the 8 landed live-target witnesses use.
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
            .expect("arena widget is the seeded TextField")
    })
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

/// FB1: after Cmd+F surfaces the bar, typing into the FOCUSED document
/// field must reach THAT field — not be swallowed by the bar's query.
///
/// RED today because the greedy `TextInput` intercept
/// (runtime.rs:5219-5229) consumes every keystroke into the bar's query
/// before the focus walk runs: the document never sees `'z'` AND the bar
/// query becomes `"z"`. GREEN once the intercept is deleted and the bar
/// is a focus-scoped arena popup.
#[test]
fn typing_into_focused_document_field_after_cmd_f_reaches_document_not_bar() {
    on_main(|| {
        let (mut runtime, doc_id) = make_runtime_with_text_field(wid(670), "hello world");

        // Focus the EXTERNAL document field (the field the user is
        // editing). The generic 3-phase walk targets `focus().focused()`,
        // so this is the widget a non-intercepted `TextInput` must reach.
        runtime
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(doc_id));
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(doc_id),
            "pre: the document field is the focused widget",
        );

        // Surface the find bar via the REAL Cmd+F dispatcher path.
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
            "pre: Cmd+F surfaced the find bar",
        );

        // RE-FOCUS the document field — the user clicking back into the
        // document. (⌘F auto-focuses the embedded search field — p6-7-20 — so
        // this explicit re-focus is what models "returning to the document";
        // typed chars must then flow to the document, NOT be captured by the
        // bar.) DRIVING re-author (p6-7-13): the witness asserts the OBSERVABLE
        // "a keystroke aimed at the focused document field reaches it, the bar
        // query stays empty" — preserved byte-identical below.
        runtime
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(doc_id));
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(doc_id),
            "pre: the document field is re-focused after ⌘F",
        );
        // Move the document caret to the END so the sentinel APPENDS (the caret
        // defaults to position 0; `End` is a focus-scoped nav to the focused
        // document field — the user clicking at the end of the line).
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::End,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });

        // Type a sentinel character. With focus-scoped input this lands in
        // the focused document field; with the greedy intercept it is
        // swallowed by the bar's query.
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "z";
            let text: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: text.to_string(),
            }
            .build()
        });

        // (a) REAL observable #1: the document model gained 'z'.
        assert_eq!(
            live_text_field(&runtime, doc_id).ax_value_for_test(),
            "hello worldz",
            "FB1: a keystroke aimed at the focused document field must reach \
             that field's LIVE model — not be swallowed by the find bar's query",
        );

        // (b) REAL observable #2: the bar's query stayed EMPTY.
        let query = runtime
            .find_bar_view()
            .expect("bar still surfaced")
            .current_search_query();
        assert_eq!(
            query, "",
            "FB1: the find bar must NOT absorb input aimed at another focused \
             field — its query stays empty (focus-scoped, not global, capture)",
        );
    });
}
