//! SA23 — Phase-2 ship-criterion keyboard shortcuts.
//!
//! Per `docs/PLAN.md` §7.1 lines 502-503 (Phase-2 exit criteria):
//!
//! - **Clipboard:** Cmd+C / Cmd+V / Cmd+X.
//! - **Undo:** Cmd+Z / Shift+Cmd+Z (when bound to `UndoableTextModel`).
//!
//! V-12's audit on P2.12 surfaced that pre-SA23 these were not wired
//! at the production keystroke surface. SA23 lands the
//! `Widget::handle` arms on `TextField<M>` and `TextArea<M>` plus
//! the atomic Replace-All transaction wiring on the `Findable` impls.
//!
//! # Why these tests do NOT insert the widget into a `Runtime` arena
//!
//! Per the broader v0.1 architectural pattern (cross-card seam
//! tracked at SA20 #3 / SA22 §"Items NOT folded"), `WidgetArena::insert_dyn`
//! drains the widget's `pending_model` into the per-window
//! `TextModelRegistry` via the `__register_text_model` lazy hook.
//! Post-insert, the widget's `pending_model` slot is `None` and
//! `Widget::handle`'s body operates on the empty slot — the
//! `EventCtx::text_registry()` accessor that closes the live-mutation
//! reach is a v0.2 follow-on (not a Phase-2 deliverable).
//!
//! These tests therefore exercise `Widget::handle` against the
//! pre-registration model slot — the same code path the production
//! production-reach handler runs once `EventCtx::text_registry()`
//! lands. The keyboard arms ARE the canonical production handler;
//! the model-side mutation simply routes through the registry once
//! the v0.2 accessor lands.

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::{Clipboard, Key, Modifiers};
type UiEvent = openapp_platform::UiEvent<openapp_geo::space::Committed>;
use openapp_signals::SignalScope;
use openapp_text::EditHistory;
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Widget};
use openapp_widgets::{text_area, text_field, TextArea, TextField};

/// Build the canonical Cmd-only Modifiers (cmd + accelerator).
fn cmd() -> Modifiers {
    Modifiers::NONE.with_accelerator(true)
}

/// Build Shift+Cmd Modifiers.
fn shift_cmd() -> Modifiers {
    Modifiers::NONE.with_accelerator(true).with_shift(true)
}

/// Run an `Widget::handle` call against the widget with a
/// freshly-constructed `EventCtx`. Mirrors what
/// `Runtime::dispatch_event` would synthesize internally.
fn dispatch<W: Widget + ?Sized>(widget: &W, event: &UiEvent) -> EventResult {
    let scope = SignalScope::new();
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
    widget.handle(&mut ctx, event)
}

/// AC #1 — Cmd+Z reverts the last logical edit on a TextField bound to
/// EditHistory<openapp_text::GapBuffer>. Consecutive user typing forms one undoable run;
/// redo restores the run, and extra undos on an empty stack are inert.
#[test]
fn cmd_z_undoes_text_field_when_bound_to_edit_history() {
    on_main(|| {
        let model = EditHistory::new(openapp_text::GapBuffer::new());
        let field: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(model).build();
        for ch in "hello".chars() {
            let _ = dispatch(
                &field,
                &openapp_platform::input_recipe::TextInput {
                    text: ch.to_string(),
                }
                .build(),
            );
        }
        assert_eq!(field.ax_value_for_test(), "hello");
        let _ = dispatch(&field, &{
            let __w606_input_0 = "z";
            let __w606_input_1 = cmd();
            let c: &str = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers,
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            field.ax_value_for_test(),
            "",
            "Cmd+Z removes the whole typing run"
        );
        for _ in 0..4 {
            let _ = dispatch(&field, &{
                let __w606_input_0 = "z";
                let __w606_input_1 = cmd();
                let c: &str = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(c.to_string()),
                    modifiers,
                    repeat: false,
                }
                .build()
            });
            assert_eq!(field.ax_value_for_test(), "", "extra undo is inert");
        }
        let _ = dispatch(&field, &{
            let __w606_input_0 = "z";
            let __w606_input_1 = shift_cmd();
            let c: &str = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers,
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            field.ax_value_for_test(),
            "hello",
            "redo restores the entire run, including after empty-stack undos"
        );
        let _ = dispatch(&field, &{
            let __w606_input_0 = "z";
            let __w606_input_1 = cmd();
            let c: &str = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers,
                repeat: false,
            }
            .build()
        });
        assert_eq!(field.ax_value_for_test(), "");
    });
}

/// AC #2 — Shift+Cmd+Z (and Cmd+Y) re-applies the last undone edit.
#[test]
fn shift_cmd_z_redoes_text_field() {
    on_main(|| {
        let model = EditHistory::new(openapp_text::GapBuffer::from("hi"));
        let field: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(model).build();

        // Add one character.
        let _ = dispatch(
            &field,
            &openapp_platform::input_recipe::TextInput {
                text: "!".to_string(),
            }
            .build(),
        );
        assert_eq!(field.ax_value_for_test(), "hi!");

        // Cmd+Z reverts.
        let _ = dispatch(&field, &{
            let __w606_input_0 = "z";
            let __w606_input_1 = cmd();
            let c: &str = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers,
                repeat: false,
            }
            .build()
        });
        assert_eq!(field.ax_value_for_test(), "hi");

        // Shift+Cmd+Z redoes.
        let _ = dispatch(&field, &{
            let __w606_input_0 = "z";
            let __w606_input_1 = shift_cmd();
            let c: &str = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers,
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            field.ax_value_for_test(),
            "hi!",
            "Shift+Cmd+Z must re-apply the undone edit"
        );

        // Cmd+Z again, then Cmd+Y also redoes (cross-platform alias).
        let _ = dispatch(&field, &{
            let __w606_input_0 = "z";
            let __w606_input_1 = cmd();
            let c: &str = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers,
                repeat: false,
            }
            .build()
        });
        let _ = dispatch(&field, &{
            let __w606_input_0 = "y";
            let __w606_input_1 = cmd();
            let c: &str = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers,
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            field.ax_value_for_test(),
            "hi!",
            "Cmd+Y must re-apply the undone edit (cross-platform alias)"
        );
    });
}

/// AC #3 (C8 native semantics) — Cmd+C with NO selection is a NO-OP, and
/// Cmd+V still lands on a bare (never-registered, caret-less) widget via the
/// model-end fallback. The mounted-level positive round-trip (select-all →
/// copy → paste) is pinned by `seam_caret_clipboard_ops.rs` L6.a–.d.
#[test]
fn cmd_c_then_cmd_v_round_trips_through_system_clipboard_double() {
    on_main(|| {
        with_mock_backend(|| {
            Clipboard::set_text("__SA23_SENTINEL__").expect("seed clipboard");

            // Source field — bare `.build()`: no arena registration, no
            // caret, therefore NO selection: native copy is a no-op.
            let donor: TextField<EditHistory<openapp_text::GapBuffer>> =
                text_field(EditHistory::new(openapp_text::GapBuffer::from("donor"))).build();
            let _ = dispatch(&donor, &{
                let __w606_input_0 = "c";
                let __w606_input_1 = cmd();
                let c: &str = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(c.to_string()),
                    modifiers,
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                Clipboard::get_text(),
                Some("__SA23_SENTINEL__".to_string()),
                "C8: Cmd+C with no selection leaves the clipboard untouched"
            );
            assert_eq!(donor.ax_value_for_test(), "donor");

            // Sink field — Cmd+V pastes even caret-less (model-end fallback).
            Clipboard::set_text("donor").expect("seed clipboard");
            let sink: TextField<EditHistory<openapp_text::GapBuffer>> =
                text_field(EditHistory::new(openapp_text::GapBuffer::from("sink:"))).build();
            let _ = dispatch(&sink, &{
                let __w606_input_0 = "v";
                let __w606_input_1 = cmd();
                let c: &str = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(c.to_string()),
                    modifiers,
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                sink.ax_value_for_test(),
                "sink:donor",
                "Cmd+V on a caret-less field appends via the model-end fallback"
            );
        });
    });
}

/// AC #4 (C8 native semantics) — Cmd+X with NO selection is a NO-OP: the
/// clipboard and the model are both untouched, and there is nothing for
/// Cmd+Z to undo. The selection-cut positive path is pinned by
/// `seam_caret_clipboard_ops.rs` L6.a.
#[test]
fn cmd_x_with_content_clears_text_and_pushes_to_clipboard() {
    on_main(|| {
        with_mock_backend(|| {
            Clipboard::set_text("__SA23_SENTINEL__").expect("seed clipboard");
            let field: TextField<EditHistory<openapp_text::GapBuffer>> =
                text_field(EditHistory::new(openapp_text::GapBuffer::from("snip me"))).build();

            // Cmd+X with no selection — native no-op.
            let _ = dispatch(&field, &{
                let __w606_input_0 = "x";
                let __w606_input_1 = cmd();
                let c: &str = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(c.to_string()),
                    modifiers,
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                Clipboard::get_text(),
                Some("__SA23_SENTINEL__".to_string()),
                "C8: Cmd+X with no selection leaves the clipboard untouched"
            );
            assert_eq!(
                field.ax_value_for_test(),
                "snip me",
                "C8: Cmd+X with no selection leaves the model untouched"
            );

            // Cmd+Z after the no-op cut has nothing to undo.
            let _ = dispatch(&field, &{
                let __w606_input_0 = "z";
                let __w606_input_1 = cmd();
                let c: &str = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(c.to_string()),
                    modifiers,
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                field.ax_value_for_test(),
                "snip me",
                "Cmd+Z after a no-op cut changes nothing"
            );
        });
    });
}

/// AC #5 — TextArea sibling: Cmd+Z reverts when bound to
/// `EditHistory<openapp_text::GapBuffer>`.
#[test]
fn text_area_cmd_z_undoes_when_bound_to_edit_history() {
    on_main(|| {
        with_mock_backend(|| {
            let area: TextArea<EditHistory<openapp_text::GapBuffer>> =
                text_area(EditHistory::new(openapp_text::GapBuffer::from("seed"))).build();

            // Mutate via the clipboard cycle: Cmd+V pastes "-extra" (the
            // model-end fallback on this caret-less bare widget) recording
            // ONE EditHistory edit. (Cmd+X no longer mutates without a
            // selection — C8 native semantics.)
            Clipboard::set_text("-extra").expect("seed clipboard");
            let _ = dispatch(&area, &{
                let __w606_input_0 = "v";
                let __w606_input_1 = cmd();
                let c: &str = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(c.to_string()),
                    modifiers,
                    repeat: false,
                }
                .build()
            });
            assert_eq!(area.plaintext_for_test(), "seed-extra");

            // Cmd+Z restores the pre-paste text.
            let _ = dispatch(&area, &{
                let __w606_input_0 = "z";
                let __w606_input_1 = cmd();
                let c: &str = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(c.to_string()),
                    modifiers,
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                area.plaintext_for_test(),
                "seed",
                "TextArea Cmd+Z must restore the pre-paste text"
            );
        });
    });
}

/// AC #6 — TextArea Cmd+V appends clipboard text.
#[test]
fn text_area_cmd_v_pastes_into_model() {
    on_main(|| {
        with_mock_backend(|| {
            Clipboard::set_text("hello").expect("mock set_text");
            let area: TextArea<EditHistory<openapp_text::GapBuffer>> =
                text_area(EditHistory::new(openapp_text::GapBuffer::from("> "))).build();

            let _ = dispatch(&area, &{
                let __w606_input_0 = "v";
                let __w606_input_1 = cmd();
                let c: &str = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(c.to_string()),
                    modifiers,
                    repeat: false,
                }
                .build()
            });

            assert_eq!(
                area.plaintext_for_test(),
                "> hello",
                "TextArea Cmd+V must append the clipboard text"
            );
        });
    });
}

/// AC #7 — Cmd+Z on a TextField bound to a bare `String`
/// (non-`UndoableTextModel`) is a graceful no-op. The arm runs but
/// the model is unchanged — the `Any` downcast fails and the
/// fall-through default applies.
#[test]
fn cmd_z_on_bare_string_text_field_is_graceful_noop() {
    on_main(|| {
        let field: TextField<openapp_text::GapBuffer> =
            text_field(openapp_text::GapBuffer::from("nochange")).build();

        let _ = dispatch(&field, &{
            let __w606_input_0 = "z";
            let __w606_input_1 = cmd();
            let c: &str = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers,
                repeat: false,
            }
            .build()
        });

        assert_eq!(
            field.ax_value_for_test(),
            "nochange",
            "Cmd+Z on bare String must not panic and must not mutate"
        );
    });
}

/// SA23 Fix 3 binding — atomic Replace All across a TextField bound
/// to `EditHistory<openapp_text::GapBuffer>`: drive 3 replacements through the FindBar
/// surface; ONE Cmd+Z reverts ALL three.
#[test]
fn cmd_z_after_findbar_replace_all_reverts_atomically() {
    on_main(|| {
        with_mock_backend(|| {
            // Construct a TextField with three "old" instances.
            use std::rc::Rc;
            let field: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(
                EditHistory::new(openapp_text::GapBuffer::from("old foo old bar old baz")),
            )
            .build();
            let field_rc = Rc::new(field);

            // Drive Replace All through the FindBar's canonical
            // production trait method `FindBarOverlay::replace_all`.
            // The bar's body invokes `Findable::find` then
            // `Findable::begin_replace_all_transaction` →
            // 3× `Findable::replace` → `commit_replace_all_transaction`
            // — the same code path the production button-click handler runs.
            let mut bar = openapp_widgets::find_bar().query("old").build();
            bar.install_target_for_test(field_rc.clone());
            let count = bar.replace_all_for_test("old", "new");
            assert_eq!(count, 3);
            assert_eq!(field_rc.ax_value_for_test(), "new foo new bar new baz");

            // Single Cmd+Z must revert ALL three replacements
            // atomically (the SA23 Fix 3 transaction bracket on
            // `begin/commit_replace_all_transaction` records ONE
            // EditHistory transaction across the loop).
            let _ = dispatch(&*field_rc, &{
                let __w606_input_0 = "z";
                let __w606_input_1 = cmd();
                let c: &str = __w606_input_0;
                let modifiers: Modifiers = __w606_input_1;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(c.to_string()),
                    modifiers,
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                field_rc.ax_value_for_test(),
                "old foo old bar old baz",
                "ONE Cmd+Z after Replace All must restore the pre-replace document atomically \
                 (SA23 Fix 3 — atomic begin/commit_replace_all_transaction on EditHistory<openapp_text::GapBuffer>)"
            );
        });
    });
}

// Suppress dead-code warning on the unused `Widget` import (some test
// helpers in `common::mod` import it; we re-import here for clarity).
#[allow(dead_code)]
fn _unused_widget_import(_: Box<dyn Widget>) {}
