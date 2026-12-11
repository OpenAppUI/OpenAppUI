//! **P3.5.9 mechanism-witness — FindBar search-field input wiring.**
//!
//! Original spec:
//! `docs/build/phase3.5/p3-5-9-findbar-textfield-input-keyboard-wiring.md`.
//! Cell sub-axis: **D6 × L6 — event × focus**.
//!
//! # phase6.7 (p6-7-12) RE-AUTHOR — the OBSERVABLE is byte-unchanged
//!
//! The user-facing observable this witness pins — "after ⌘F, typed chars
//! appear in the find bar's search box" — is unchanged. Only the
//! mechanism it pins is re-authored. The original P3.5.9 carrier closed
//! the gap with a global `UiEvent::TextInput` intercept arm in
//! `Runtime::dispatch_event` keyed on `self.find_bar.is_some()` (focus
//! BLIND). p6-7-12 DELETED that arm. The find bar is now a real
//! arena-mounted `Popup` whose embedded search `TextField`
//! (p6-7-20) is AUTO-FOCUSED on ⌘F. A subsequent TextInput therefore
//! flows through the FOCUS-DRIVEN path:
//!   ⌘F → `surface_find_bar` mounts the popup + focuses the embedded
//!         search field;
//!   TextInput → the popup non-spatial dispatch arm →
//!         `FindBarBody::handle` (the focus-scope gate, p6-7-13) → the
//!         focused search `TextField`'s `insert_at_caret`;
//!   `current_search_query()` reads the embedded field's `text_signal()`
//!         (the query SSOT). The bar's query now mirrors the typed chars.
//!
//! **AP#18 load-bearing (re-authored).** A revert of p6-7-20's embed +
//! ⌘F-auto-focus (so ⌘F focuses no search field) leaves the typed chars
//! falling through to whatever widget had focus before ⌘F (the document
//! root) and the bar query stays empty — flipping this test RED. The
//! deleted global TextInput intercept arm is NOT what this pins anymore.

#![forbid(unsafe_code)]

use std::sync::Once;

use openapp_geo::Size;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_text::EditHistory;
use openapp_widget::Runtime;
use openapp_widgets::{text_field, TextField};

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

fn make_runtime_with_text_field(window_id: WindowId, content: &str) -> Runtime {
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
    runtime
}

// SEAM-TEST-TAXONOMY: cell=D6×L6; kind=mechanism-witness; mechanism=cmd-f-auto-focuses-embedded-search-textfield-then-textinput-lands-in-it
#[test]
fn seam_p3_5_9_findbar_typed_chars_appear_in_textfield() {
    let id = WindowId::from_raw(std::num::NonZeroU64::new(509).unwrap());
    let mut runtime = make_runtime_with_text_field(id, "abc abc abc");

    // Surface the FindBar via Cmd+F (which auto-focuses the embedded
    // search field — p6-7-20).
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
        "Cmd+F must surface the FindBar before search-field input can be witnessed"
    );

    // Inject three TextInput events ("a", "b", "c"). With the embedded
    // search field auto-focused, they flow through the focus-driven path
    // (popup dispatch → focus-scope gate → the field's insert_at_caret)
    // and accumulate in the query the bar reads via text_signal().
    let _ = runtime.dispatch_event(&{
        let __w606_input_0 = "a";
        let text: &str = __w606_input_0;
        openapp_platform::input_recipe::TextInput {
            text: text.to_string(),
        }
        .build()
    });
    let _ = runtime.dispatch_event(&{
        let __w606_input_0 = "b";
        let text: &str = __w606_input_0;
        openapp_platform::input_recipe::TextInput {
            text: text.to_string(),
        }
        .build()
    });
    let _ = runtime.dispatch_event(&{
        let __w606_input_0 = "c";
        let text: &str = __w606_input_0;
        openapp_platform::input_recipe::TextInput {
            text: text.to_string(),
        }
        .build()
    });

    // Load-bearing assertion (mechanism witness). Reading via the
    // FindBarOverlay::current_search_query accessor (now the embedded
    // field's text_signal() SSOT) pins the focus-driven editing path — a
    // revert of the p6-7-20 embed + ⌘F-auto-focus leaves the query empty
    // (the chars fall through to the document root) and this fails RED.
    let bar = runtime
        .find_bar_mut()
        .expect("bar still surfaced after TextInput injection");
    assert_eq!(
        bar.current_search_query(),
        "abc",
        "After ⌘F auto-focuses the embedded search field, typed chars accumulate in the bar's query (text_signal SSOT); a revert of the embed/auto-focus flips this RED."
    );
}
