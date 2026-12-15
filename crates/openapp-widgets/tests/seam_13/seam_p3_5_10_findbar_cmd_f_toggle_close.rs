//! **P3.5.10 mechanism-witness — FindBar Cmd+F toggle close.**
//!
//! Maps 1-to-1 to
//! `docs/build/phase3.5/p3-5-10-findbar-cmd-f-toggle-close.md`.
//! Cell sub-axis: **D6 × L6 — event-toggle**.
//!
//! # AP#15 BINDING — flipped RED → GREEN by P3.5.10 carrier
//!
//! Pre-fix (RED): `Runtime::dispatch_event`'s Cmd+F arm at
//! `crates/openapp-widget/src/runtime.rs:1916-1926` UNCONDITIONALLY
//! called `self.surface_find_bar()` — the "idempotent-fresh-bar"
//! shape. Pressing Cmd+F when the bar was OPEN dropped the existing
//! bar and surfaced a fresh one; the bar stayed open. User
//! observation: "Pressing Ctrl + F doesn't close the find bar (it
//! opens it though)." Only Escape dismissed.
//!
//! Post-fix (GREEN): the P3.5.10 carrier wrapped the arm body with
//! `if self.find_bar.is_some() { self.dismiss_find_bar() } else {
//! self.surface_find_bar(); /* + Cmd+Opt+F replace-mode toggle */ }`.
//! Toggle semantics now match macOS Safari / TextEdit / Xcode.
//!
//! **AP#18 load-bearing.** A hypothetical revert of the `is_some()`
//! conditional (i.e., the arm unconditionally calls
//! `surface_find_bar()` again) flips this test RED — after the second
//! Cmd+F press the bar is still `Some(_)` and the
//! `find_bar.is_none()` assertion fails. The mechanism-witness pin
//! holds.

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

// SEAM-TEST-TAXONOMY: cell=D6×L6; kind=mechanism-witness; mechanism=cmd-f-toggle-routes-to-dismiss-when-bar-open
#[test]
fn seam_p3_5_10_findbar_cmd_f_again_closes() {
    let id = WindowId::from_raw(std::num::NonZeroU64::new(510).unwrap());
    let mut runtime = make_runtime_with_text_field(id, "hello world");

    // 1st press: bar opens.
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
        "1st Cmd+F surfaces the FindBar (unchanged from pre-P3.5.10)"
    );

    // 2nd press: bar closes (toggle). Pre-P3.5.10 this re-surfaced a
    // fresh bar and left `find_bar.is_some() == true`.
    let _ = runtime.dispatch_event(&{
        openapp_platform::input_recipe::KeyDown {
            key: Key::Character("f".to_string()),
            modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
            repeat: false,
        }
        .build()
    });
    assert!(
        runtime.find_bar_mut().is_none(),
        "2nd Cmd+F dismisses the FindBar (post-P3.5.10 toggle close); a revert of the is_some() conditional flips this RED."
    );

    // 3rd press: bar opens again (round-trip stability).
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
        "3rd Cmd+F re-opens the FindBar — the toggle conditional reads the post-dismiss state correctly"
    );
}
