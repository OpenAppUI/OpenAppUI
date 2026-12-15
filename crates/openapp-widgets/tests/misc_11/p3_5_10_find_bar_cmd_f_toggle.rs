//! **P3.5.10 follow-on tests — FindBar Cmd+F toggle close.**
//!
//! Per `docs/build/phase3.5/p3-5-10-findbar-cmd-f-toggle-close.md`
//! § Sub-deliverable C. Four `#[test]` functions pin the toggle
//! mechanism (the `is_some()` conditional wrapping the existing Cmd+F
//! intercept arm in `Runtime::dispatch_event` at runtime.rs:1928-1948):
//!
//! 1. `cmd_f_toggle_round_trip_closes_then_reopens` — three presses
//!    cycle open → closed → open. Pins the toggle round-trip.
//!
//! 2. `esc_dismisses_after_cmd_f_open` — Esc still works post-fix;
//!    then Cmd+F re-opens. Pins the Esc-vs-Cmd+F symmetry — neither
//!    accelerator leaves the runtime in a broken state for the other.
//!
//! 3. `cmd_f_toggle_stability_across_n_cycles` — 10 presses; each
//!    press's expected parity is asserted. Pins long-run stability of
//!    the toggle (no signal drift, no state leak).
//!
//! 4. `cmd_opt_f_toggle_close_drops_replace_mode` — Cmd+Opt+F follows
//!    the same toggle as Cmd+F (Sub-deliverable A recommended
//!    semantic (a) — macOS Safari precedent).
//!
//! AP#18 load-bearing: each test pins a distinct branch of the
//! production-fix conditional. A revert of the `is_some()` wrapper
//! (i.e., the arm unconditionally calls `surface_find_bar`) flips
//! tests 1, 3, 4 RED; test 2 still passes (Esc dismissal is
//! independent).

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

// SEAM-TEST-TAXONOMY: cell=D6×L6; kind=mechanism-witness; mechanism=altgr-does-not-toggle-the-window-find-bar
#[test]
fn altgr_f_preserves_find_bar_state_and_normal_find_still_works() {
    on_main(|| {
        let id = WindowId::from_raw(std::num::NonZeroU64::new(5105).unwrap());
        let mut runtime = make_runtime_with_text_field(id, "abc");
        let altgr = openapp_platform::input_recipe::KeyDown {
            key: Key::Character("f".into()),
            modifiers: Modifiers::CTRL | Modifiers::ALT,
            repeat: false,
        }
        .build();
        runtime.dispatch_event(&altgr);
        assert!(
            runtime.find_bar_mut().is_none(),
            "AltGr must not open Find/Replace"
        );

        runtime.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".into()),
                modifiers: Modifiers::ACCELERATOR,
                repeat: false,
            }
            .build(),
        );
        assert!(
            runtime.find_bar_mut().is_some(),
            "the normal Find chord still opens the bar"
        );

        runtime.dispatch_event(&altgr);
        assert!(
            runtime.find_bar_mut().is_some(),
            "AltGr must not close an open find bar"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D6×L6; kind=mechanism-witness; mechanism=cmd-f-toggle-routes-to-dismiss-when-bar-open
#[test]
fn cmd_f_toggle_round_trip_closes_then_reopens() {
    on_main(|| {
        let id = WindowId::from_raw(std::num::NonZeroU64::new(5101).unwrap());
        let mut runtime = make_runtime_with_text_field(id, "abc");

        // 1st press: open.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(runtime.find_bar_mut().is_some(), "1st Cmd+F opens");

        // 2nd press: close (toggle).
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(runtime.find_bar_mut().is_none(), "2nd Cmd+F closes");

        // 3rd press: open.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(runtime.find_bar_mut().is_some(), "3rd Cmd+F re-opens");
    });
}

// SEAM-TEST-TAXONOMY: cell=D6×L6; kind=mechanism-witness; mechanism=esc-dismisses-after-cmd-f-open-symmetry-preserved
#[test]
fn esc_dismisses_after_cmd_f_open() {
    on_main(|| {
        let id = WindowId::from_raw(std::num::NonZeroU64::new(5102).unwrap());
        let mut runtime = make_runtime_with_text_field(id, "abc");

        // Cmd+F opens.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(runtime.find_bar_mut().is_some());

        // Esc dismisses (unchanged from pre-P3.5.10).
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        assert!(
            runtime.find_bar_mut().is_none(),
            "Esc still dismisses post-P3.5.10"
        );

        // Cmd+F re-opens (Esc did NOT leave the runtime in a state
        // that breaks the subsequent Cmd+F open).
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
            "Cmd+F re-opens after Esc — symmetry preserved"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D6×L6; kind=mechanism-witness; mechanism=cmd-f-toggle-routes-to-dismiss-when-bar-open
#[test]
fn cmd_f_toggle_stability_across_n_cycles() {
    on_main(|| {
        let id = WindowId::from_raw(std::num::NonZeroU64::new(5103).unwrap());
        let mut runtime = make_runtime_with_text_field(id, "abc");

        // 10 presses — odd index opens, even index closes.
        for i in 1..=10 {
            let _ = runtime.dispatch_event(&{
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("f".to_string()),
                    modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            let expected_open = i % 2 == 1;
            let actual_open = runtime.find_bar_mut().is_some();
            assert_eq!(
                actual_open, expected_open,
                "after press #{i}: expected bar.is_some() == {expected_open}, got {actual_open}"
            );
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=D6×L6; kind=mechanism-witness; mechanism=cmd-opt-f-toggle-close-follows-cmd-f-semantic
#[test]
fn cmd_opt_f_toggle_close_drops_replace_mode() {
    on_main(|| {
        let id = WindowId::from_raw(std::num::NonZeroU64::new(5104).unwrap());
        let mut runtime = make_runtime_with_text_field(id, "abc");

        // 1st Cmd+Opt+F: open + replace-mode toggled on.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE
                    .with_cmd(true)
                    .with_accelerator(true)
                    .with_alt(true),
                repeat: false,
            }
            .build()
        });
        assert!(
            runtime.find_bar_mut().is_some(),
            "1st Cmd+Opt+F opens (with replace-mode toggle)"
        );

        // 2nd Cmd+Opt+F: closes (same toggle as Cmd+F per
        // Sub-deliverable A recommended semantic (a)).
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE
                    .with_cmd(true)
                    .with_accelerator(true)
                    .with_alt(true),
                repeat: false,
            }
            .build()
        });
        assert!(
            runtime.find_bar_mut().is_none(),
            "2nd Cmd+Opt+F closes — follows Cmd+F toggle (macOS Safari precedent)"
        );
    });
}
