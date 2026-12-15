//! **P3.5.9 follow-on tests — FindBar search-field input + Backspace.**
//!
//! Original spec:
//! `docs/build/phase3.5/p3-5-9-findbar-textfield-input-keyboard-wiring.md`
//! § Sub-deliverable C. **phase6.7 (p6-7-12) RE-AUTHOR:** the OBSERVABLE
//! these three `#[test]` functions pin — "typing after ⌘F lands in the
//! search box (multi-char accumulate + Backspace-pop)" — is BYTE-UNCHANGED,
//! but the underlying mechanism is re-authored. The bespoke global
//! dispatcher intercept arms these originally pinned (the focus-blind
//! `if find_bar.is_some() { append }` TextInput arm + the Backspace
//! last-char-pop arm) were DELETED in p6-7-12. The find bar is now a real
//! arena-mounted `Popup<FindBarBody>` whose embedded search `TextField`
//! (p6-7-20) is AUTO-FOCUSED on ⌘F, so a subsequent TextInput / Backspace
//! flows through the FOCUS-DRIVEN path — the popup dispatch arm →
//! `FindBarBody::handle` (the focus-scope gate, p6-7-13) → the focused
//! search `TextField`'s `insert_at_caret` / caret-anchored backspace —
//! and the query SSOT (`current_search_query`) reads the embedded field's
//! `text_signal()`. The asserts (search query `"x"` / `"abc"` / `"ab"`)
//! are unchanged because the user-facing behavior is unchanged.
//!
//! 1. `find_bar_textfield_has_focus_after_cmd_f` — surfaces the bar via
//!    ⌘F (which auto-focuses the embedded search field), injects a
//!    sentinel `"x"` TextInput, asserts the bar's query now reads `"x"`.
//!    Pins "the auto-focused search field receives typed text".
//!
//! 2. `find_bar_textinput_routing_multi_char` — multi-char append shape:
//!    surfaces the bar, injects "a"/"b"/"c" as three separate TextInput
//!    events, asserts `current_search_query() == "abc"`. Pins the
//!    multi-char accumulate (not just one character).
//!
//! 3. `find_bar_backspace_pops_last_char` — types "abc", injects a
//!    Backspace KeyDown, asserts query == "ab". Pins the Backspace edit
//!    landing in the focused search field.
//!
//! AP#18 load-bearing (re-authored): a revert of p6-7-20's embed +
//! ⌘F-auto-focus (so ⌘F focuses no search field) leaves the typed text
//! falling through to the document root, and the bar query stays empty —
//! flipping tests 1+2 RED; the same revert flips test 3 RED (the
//! Backspace edits the document, not the bar query). The deleted bespoke
//! intercept arms are NOT what these pin anymore.

#![forbid(unsafe_code)]

use std::sync::Once;

use openapp_geo::Size;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_text::EditHistory;
use openapp_widget::Runtime;
use openapp_widgets::{text_field, TextField};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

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
fn find_bar_textfield_has_focus_after_cmd_f() {
    on_main(|| {
        let id = WindowId::from_raw(std::num::NonZeroU64::new(591).unwrap());
        let mut runtime = make_runtime_with_text_field(id, "x y z");

        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(runtime.find_bar_mut().is_some(), "Cmd+F surfaces bar");

        // ⌘F auto-focuses the embedded search field (p6-7-20), so a
        // sentinel TextInput flows through the focus-driven path and
        // lands in the bar's query. Without the embed + auto-focus the
        // query would stay empty (the event falls through to the root
        // document TextField).
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "x";
            let text: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: text.to_string(),
            }
            .build()
        });
        let bar = runtime.find_bar_mut().expect("bar present");
        assert_eq!(
            bar.current_search_query(),
            "x",
            "TextInput on the ⌘F-auto-focused search field updates the query"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D6×L6; kind=mechanism-witness; mechanism=cmd-f-auto-focuses-embedded-search-textfield-then-textinput-lands-in-it
#[test]
fn find_bar_textinput_routing_multi_char() {
    on_main(|| {
        let id = WindowId::from_raw(std::num::NonZeroU64::new(592).unwrap());
        let mut runtime = make_runtime_with_text_field(id, "alphabet soup");

        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });

        // Three separate TextInput events on the ⌘F-auto-focused search
        // field — pins multi-char accumulate (each insert advances the
        // embedded field's caret + text_signal SSOT the query reads).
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

        let bar = runtime.find_bar_mut().expect("bar present");
        assert_eq!(
            bar.current_search_query(),
            "abc",
            "multi-char append accumulates correctly"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D6×L6; kind=mechanism-witness; mechanism=backspace-on-focused-embedded-search-textfield-pops-its-query
#[test]
fn find_bar_backspace_pops_last_char() {
    on_main(|| {
        let id = WindowId::from_raw(std::num::NonZeroU64::new(593).unwrap());
        let mut runtime = make_runtime_with_text_field(id, "abc");

        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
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

        // Pre-Backspace: query == "abc"
        {
            let bar = runtime.find_bar_mut().expect("bar present");
            assert_eq!(bar.current_search_query(), "abc");
        }

        // Inject Backspace — the focused embedded search field's
        // caret-anchored backspace pops the trailing "c" from its query.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Backspace,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });

        let bar = runtime.find_bar_mut().expect("bar present");
        assert_eq!(
            bar.current_search_query(),
            "ab",
            "Backspace on the focused search field pops the last query char"
        );
    });
}
