//! **Card CN-cancel-restores-precomp-no-undo (P1) — cancelling an IME
//! composition must restore the pre-composition text (incl. a replaced
//! selection) and record NO undoable edit.**
//!
//! Two confirmed defects in the runtime's composition-CANCEL path
//! (`crates/openapp-widget/src/runtime.rs` — the empty-preedit `Disabled`
//! arm of `dispatch_ime_composition` + the shared
//! `revert_ime_composition_for_widget`):
//!
//! **#15 (P1, DATA LOSS).** Composition-start over an ACTIVE SELECTION
//! replaces the selected text with the preedit (`set_composition` over
//! selection `0..5` → `か`). The old cancel does `ime_replace(comp_range, "")`
//! which deletes the preedit — but the original selected text is ALREADY
//! gone, so the field reverts to EMPTY, not the pre-composition text.
//! Cancelling must restore the pre-composition buffer.
//!
//! **#9 (P2, SPURIOUS UNDO).** `set_composition` pushes nothing to the undo
//! stack, but the old cancel's `ime_replace(range, "")` routes through
//! `replace_recording_caret` and RECORDS an undoable delete of the preedit;
//! the next Cmd+Z resurrects the discarded preedit as committed text. The
//! cancel/revert must NOT record an undoable edit — it is a composition
//! abort, not a user edit.
//!
//! **Band-aid-immune.** Every arm drives real `UiEvent`s through the
//! production dispatch path (`Runtime::dispatch_event`) and asserts
//! USER-OBSERVABLE outcomes read back through the public
//! `TextFieldHandle::text()` / `TextFieldHandle::caret()` — never source
//! strings. The empty preedit (`ImeComposition { preedit: "" }` while
//! composing) is the OS "candidates cleared / Escape" cancel signal, which
//! the state machine maps to `ImeTransition::Disabled`.
//!
//! **AP#18 revert-replay.** Neutering the `EditHistory::abort_composition`
//! override (the load-bearing fix) re-REDs `cancel_over_selection_*` (model
//! reads `""`) and `cancel_records_no_undoable_edit_*` (Cmd+Z resurrects the
//! discarded preedit). The `commit_after_compose_stays_undoable` CONTROL
//! stays GREEN before AND after — the fix must not touch the commit path.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::test_support::MockPainter;
use openapp_platform::{Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::SignalScope;
use openapp_text::{CaretPos, EditHistory};
use openapp_widget::{Runtime, WidgetId};
use openapp_widgets::{text_field, TextFieldHandle};

// ── `on_main` single-worker serializer (canonical template — task_7cb0d392) ──

use openapp_widgets_testkit::on_main;

// ── Shared fixture pieces ─────────────────────────────────────────────────────

const VIEWPORT: Size = Size {
    width: 320.0,
    height: 200.0,
};

fn pump(rt: &mut Runtime, painter: &mut MockPainter, n: usize) {
    for _ in 0..n {
        rt.tick(&[], VIEWPORT, painter);
    }
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).expect("nz"))
}

/// A non-empty IME pre-edit (in-progress composition), caret at its end.
fn ime_composition(preedit: &str) -> UiEvent {
    UiEvent::ImeComposition {
        preedit: preedit.to_string(),
        cursor: Some((preedit.len(), preedit.len())),
    }
}

/// The empty-preedit CANCEL signal: the OS cleared the candidate window
/// (Escape) — the state machine maps this to `ImeTransition::Disabled`,
/// hitting the runtime's composition-cancel arm.
fn ime_cancel() -> UiEvent {
    UiEvent::ImeComposition {
        preedit: String::new(),
        cursor: None,
    }
}

fn ime_commit(text: &str) -> UiEvent {
    UiEvent::ImeCommit {
        text: text.to_string(),
    }
}

// This standalone root is untransformed; its canonical center is the native click oracle.

/// Mount a single root TextField with `content`; return the runtime + the
/// field's arena id + a live handle sharing the model.
fn single_field_runtime(
    window: u64,
    content: &str,
    painter: &mut MockPainter,
) -> (
    Runtime,
    WidgetId,
    TextFieldHandle<EditHistory<openapp_text::GapBuffer>>,
) {
    openapp_text::install_default_text_model_registry_factory();
    let mut rt = Runtime::new(wid(window));
    let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
        content.to_string(),
    )));
    let handle = builder.handle();
    let (id, _h) = rt.insert_dyn_scoped(Box::new(builder.build()));
    rt.set_root(id);
    pump(&mut rt, painter, 2);
    (rt, id, handle)
}

// ══════════════════════════════════════════════════════════════════════════════
// #15 — DATA LOSS: cancel over a selection-replaced composition restores the
// pre-composition text (NOT empty).
// ══════════════════════════════════════════════════════════════════════════════

/// **#15 — compose over select-all, then CANCEL restores the whole content.**
///
/// "hello" + select-all + ImeComposition("か") (replaces selection) + CANCEL
/// (empty preedit) ⇒ exactly "hello". RED at pre-fix HEAD: the cancel deletes
/// the preedit `か` but the original selected "hello" is already gone —
/// final content "" (silent total data loss).
#[test]
fn cancel_over_select_all_restores_precomposition_text() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut painter = MockPainter::new();
            let (mut rt, id, handle) = single_field_runtime(9151, "hello", &mut painter);
            {
                let __w606_input_0 = &mut rt;
                let __w606_input_1 = &mut painter;
                let __w606_input_2 = id;
                let rt: &mut Runtime = __w606_input_0;
                let painter: &mut MockPainter = __w606_input_1;
                let id: WidgetId = __w606_input_2;
                {
                    let __w606_closure = &mut (|| -> () {
                        let r = rt
                            .bounds_for_test_support()
                            .get(id)
                            .expect("widget must have post-layout bounds");
                        for ev in {
                            let c = openapp_geo::space::Point::new(
                                r.origin.x + r.size.width * 0.5,
                                r.origin.y + r.size.height * 0.5,
                            );
                            [
                                openapp_platform::input_recipe::MouseDown {
                                    pos: c,
                                    button: MouseButton::Left,
                                    modifiers: Modifiers::NONE,
                                    click_count: 1,
                                }
                                .build(),
                                openapp_platform::input_recipe::MouseUp {
                                    pos: c,
                                    button: MouseButton::Left,
                                    modifiers: Modifiers::NONE,
                                }
                                .build(),
                            ]
                        } {
                            let _ = rt.dispatch_event(&ev);
                        }
                        pump(rt, painter, 1);
                        assert_eq!(
                            rt.focus().focused().map(|h| h.id()),
                            Some(id),
                            "setup: the TextField must be focused before driving IME events"
                        );
                    });
                    __w606_closure()
                }
            };

            // Select the whole field (USV 0..5) through the public Caret API.
            handle
                .caret()
                .expect("caret installed post-registration")
                .set_selection(CaretPos(0)..CaretPos(5));

            // Composition-start REPLACES the selection with the preedit.
            let _ = rt.dispatch_event(&ime_composition("か"));
            pump(&mut rt, &mut painter, 1);
            assert_eq!(
                handle.text(),
                "か",
                "setup: composing over the selection must have replaced 'hello' \
                 with the preedit 'か'"
            );

            // CANCEL — the OS clears the candidate window (empty preedit).
            let _ = rt.dispatch_event(&ime_cancel());
            pump(&mut rt, &mut painter, 1);

            assert_eq!(
                handle.text(),
                "hello",
                "#15 DATA LOSS: cancelling a composition that replaced a \
                 selection MUST restore the pre-composition text ('hello'), not \
                 leave the field EMPTY. Empty means the cancel deleted the \
                 preedit without restoring the selection the preedit overwrote."
            );
        });
    });
}

/// **#15 EDGE — astral emoji (surrogate-pair) preedit over a PARTIAL
/// selection.** "hello" with USV selection 3..5 ("lo") replaced by a 4-byte
/// astral preedit, then cancelled ⇒ "hello". Guards the byte-vs-USV
/// arithmetic on the restore path against a multi-byte replacement.
#[test]
fn cancel_over_partial_selection_astral_preedit_restores() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut painter = MockPainter::new();
            let (mut rt, id, handle) = single_field_runtime(9152, "hello", &mut painter);
            {
                let __w606_input_0 = &mut rt;
                let __w606_input_1 = &mut painter;
                let __w606_input_2 = id;
                let rt: &mut Runtime = __w606_input_0;
                let painter: &mut MockPainter = __w606_input_1;
                let id: WidgetId = __w606_input_2;

                let r = rt
                    .bounds_for_test_support()
                    .get(id)
                    .expect("widget must have post-layout bounds");
                for ev in {
                    {
                        let __w606_closure = &mut (|| -> [UiEvent; 2] {
                            let c = openapp_geo::space::Point::new(
                                r.origin.x + r.size.width * 0.5,
                                r.origin.y + r.size.height * 0.5,
                            );
                            [
                                openapp_platform::input_recipe::MouseDown {
                                    pos: c,
                                    button: MouseButton::Left,
                                    modifiers: Modifiers::NONE,
                                    click_count: 1,
                                }
                                .build(),
                                openapp_platform::input_recipe::MouseUp {
                                    pos: c,
                                    button: MouseButton::Left,
                                    modifiers: Modifiers::NONE,
                                }
                                .build(),
                            ]
                        });
                        __w606_closure()
                    }
                } {
                    let _ = rt.dispatch_event(&ev);
                }
                pump(rt, painter, 1);
                assert_eq!(
                    rt.focus().focused().map(|h| h.id()),
                    Some(id),
                    "setup: the TextField must be focused before driving IME events"
                );
            };

            handle
                .caret()
                .expect("caret installed")
                .set_selection(CaretPos(3)..CaretPos(5));

            // Astral (surrogate-pair) preedit replaces the selected "lo".
            let _ = rt.dispatch_event(&ime_composition("😀"));
            pump(&mut rt, &mut painter, 1);
            assert_eq!(
                handle.text(),
                "hel😀",
                "setup: the astral preedit must have replaced the selected 'lo'"
            );

            let _ = rt.dispatch_event(&ime_cancel());
            pump(&mut rt, &mut painter, 1);

            assert_eq!(
                handle.text(),
                "hello",
                "#15 EDGE: cancel after an astral-preedit selection-replace must \
                 restore the full pre-composition 'hello'"
            );
        });
    });
}

// ══════════════════════════════════════════════════════════════════════════════
// #9 — SPURIOUS UNDO: cancel records no undoable edit; a subsequent Cmd+Z does
// NOT resurrect the discarded preedit.
// ══════════════════════════════════════════════════════════════════════════════

/// **#9 — cancel at end-of-field records nothing undoable.**
///
/// "hello" + compose CJK "こんにちは" at the end + CANCEL ⇒ "hello", and a
/// following Cmd+Z must be a NO-OP (the undo stack was empty; the cancel is
/// not a user edit). RED at pre-fix HEAD: the cancel's `ime_replace(range, "")`
/// records an undoable delete of the preedit, so Cmd+Z RESURRECTS the
/// discarded "こんにちは" as committed text.
#[test]
fn cancel_records_no_undoable_edit_no_resurrection() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut painter = MockPainter::new();
            let (mut rt, id, handle) = single_field_runtime(9191, "hello", &mut painter);
            {
                let __w606_input_0 = &mut rt;
                let __w606_input_1 = &mut painter;
                let __w606_input_2 = id;
                let rt: &mut Runtime = __w606_input_0;
                let painter: &mut MockPainter = __w606_input_1;
                let id: WidgetId = __w606_input_2;

                let r = rt
                    .bounds_for_test_support()
                    .get(id)
                    .expect("widget must have post-layout bounds");
                for ev in {
                    {
                        let __w606_closure = &mut (|| -> [UiEvent; 2] {
                            let c = openapp_geo::space::Point::new(
                                r.origin.x + r.size.width * 0.5,
                                r.origin.y + r.size.height * 0.5,
                            );
                            [
                                openapp_platform::input_recipe::MouseDown {
                                    pos: c,
                                    button: MouseButton::Left,
                                    modifiers: Modifiers::NONE,
                                    click_count: 1,
                                }
                                .build(),
                                openapp_platform::input_recipe::MouseUp {
                                    pos: c,
                                    button: MouseButton::Left,
                                    modifiers: Modifiers::NONE,
                                }
                                .build(),
                            ]
                        });
                        __w606_closure()
                    }
                } {
                    let _ = rt.dispatch_event(&ev);
                }
                pump(rt, painter, 1);
                assert_eq!(
                    rt.focus().focused().map(|h| h.id()),
                    Some(id),
                    "setup: the TextField must be focused before driving IME events"
                );
            };

            // Collapse the caret at the end (USV 5) so the preedit appends.
            handle
                .caret()
                .expect("caret installed")
                .set_selection(CaretPos(5)..CaretPos(5));

            let _ = rt.dispatch_event(&ime_composition("こんにちは"));
            pump(&mut rt, &mut painter, 1);
            assert_eq!(
                handle.text(),
                "helloこんにちは",
                "setup: the preedit must append at the end of 'hello'"
            );

            let _ = rt.dispatch_event(&ime_cancel());
            pump(&mut rt, &mut painter, 1);
            assert_eq!(
                handle.text(),
                "hello",
                "cancel must revert to the pre-composition text"
            );

            // The undo stack was empty at the start (EditHistory::new seeds
            // content without an edit) and a CANCEL is not a user edit, so
            // Cmd+Z must be inert. If the cancel recorded a spurious delete of
            // the preedit, this Cmd+Z RESURRECTS it.
            let _ = rt.dispatch_event(&{
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("z".to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            pump(&mut rt, &mut painter, 1);

            assert_eq!(
                handle.text(),
                "hello",
                "#9 SPURIOUS UNDO: a Cmd+Z after a composition CANCEL must be a \
                 no-op — 'helloこんにちは' means the cancel recorded an undoable \
                 delete of the preedit that undo then resurrected as committed \
                 text"
            );
        });
    });
}

// ══════════════════════════════════════════════════════════════════════════════
// POSITIVE CONTROL — the commit path is unchanged: a normal compose→COMMIT
// still inserts and is undoable.
// ══════════════════════════════════════════════════════════════════════════════

/// **CONTROL — compose→commit still inserts committed text that undoes.**
///
/// "hello" + compose "ni" at end + commit "你" ⇒ "hello你"; Cmd+Z ⇒ "hello".
/// GREEN before AND after the fix — the cancel fix must not touch the commit
/// path (which legitimately records ONE undoable edit).
///
/// NOTE on the undo target: one IME session is ONE edit. The commit path
/// records the whole session (pre-composition "hello" → committed "hello你"),
/// so Cmd+Z restores the pre-composition text, never the provisional preedit
/// "helloni" (the edit history's `replacement_undo_text` rule). That
/// granularity is ORTHOGONAL to this card's CANCEL fix; the control's job
/// is only to prove the commit path still (a) inserts and (b) records a live
/// undoable edit — i.e. the cancel fix left it untouched.
#[test]
fn commit_after_compose_stays_undoable() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut painter = MockPainter::new();
            let (mut rt, id, handle) = single_field_runtime(9199, "hello", &mut painter);
            {
                let __w606_input_0 = &mut rt;
                let __w606_input_1 = &mut painter;
                let __w606_input_2 = id;
                let rt: &mut Runtime = __w606_input_0;
                let painter: &mut MockPainter = __w606_input_1;
                let id: WidgetId = __w606_input_2;

                let r = rt
                    .bounds_for_test_support()
                    .get(id)
                    .expect("widget must have post-layout bounds");
                for ev in {
                    {
                        let __w606_closure = &mut (|| -> [UiEvent; 2] {
                            let c = openapp_geo::space::Point::new(
                                r.origin.x + r.size.width * 0.5,
                                r.origin.y + r.size.height * 0.5,
                            );
                            [
                                openapp_platform::input_recipe::MouseDown {
                                    pos: c,
                                    button: MouseButton::Left,
                                    modifiers: Modifiers::NONE,
                                    click_count: 1,
                                }
                                .build(),
                                openapp_platform::input_recipe::MouseUp {
                                    pos: c,
                                    button: MouseButton::Left,
                                    modifiers: Modifiers::NONE,
                                }
                                .build(),
                            ]
                        });
                        __w606_closure()
                    }
                } {
                    let _ = rt.dispatch_event(&ev);
                }
                pump(rt, painter, 1);
                assert_eq!(
                    rt.focus().focused().map(|h| h.id()),
                    Some(id),
                    "setup: the TextField must be focused before driving IME events"
                );
            };

            handle
                .caret()
                .expect("caret installed")
                .set_selection(CaretPos(5)..CaretPos(5));

            let _ = rt.dispatch_event(&ime_composition("ni"));
            let _ = rt.dispatch_event(&ime_commit("你"));
            pump(&mut rt, &mut painter, 1);
            assert_eq!(
                handle.text(),
                "hello你",
                "control: a compose→commit at end must insert the committed text"
            );

            // A committed IME edit IS a user edit — Cmd+Z undoes it. One IME
            // session is one edit: the undo restores the pre-composition text,
            // never the provisional preedit (the commit path records one live
            // undoable edit, unchanged by the cancel fix).
            let _ = rt.dispatch_event(&{
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("z".to_string()),
                    modifiers: Modifiers::NONE.with_accelerator(true),
                    repeat: false,
                }
                .build()
            });
            pump(&mut rt, &mut painter, 1);
            assert_eq!(
                handle.text(),
                "hello",
                "control: Cmd+Z must undo the whole IME session (compose + commit) — \
                 proving the commit path still records one live undoable edit that \
                 the cancel fix left untouched"
            );
        });
    });
}
