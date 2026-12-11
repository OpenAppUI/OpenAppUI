//! GAPS G82 — behavioral witnesses for `submit_focus` + the
//! `RichDocAreaHandle::widget_id()` companion.
//!
//! # The bug
//!
//! A toolbar font-size spinner is a `TextField`. Pressing Enter in it commits
//! the value but KEEPS the caret blinking in the field with its digits
//! selected — so the next character the user types replaces the size instead
//! of going onto the page. `TextField` pinned Enter-keeps-focus as stable API
//! (the web `<input>` / AppKit `NSTextField` posture) with no override, and no
//! app-reachable seam could release the field's focus.
//!
//! # What is pinned
//!
//! 1. **With the opt-in, Enter RELEASES focus — through the ONE real path.**
//!    `submit_focus(true)`: Enter fires `on_submit` (commit — must
//!    keep working), AND the FocusManager's `focused()` reads `None` (the SSOT
//!    the caret paint gates on — no desync), the `FOCUS` pseudo-state bit is
//!    cleared (caret gone), the selection is collapsed (digits deselected),
//!    and after the queued `FocusLost` drains, `has_focus_signal` reads
//!    `false` and `on_blur` has fired. Band-aid-immune: a naive "write false
//!    into has_focus_signal" would leave `focused()` still pointing at the
//!    field (the desync the GAPS note calls out) — this pins BOTH.
//! 2. **Without the opt-in, nothing changes.** Default field: Enter commits
//!    and KEEPS focus, keeps the selection, keeps the `FOCUS` bit — the
//!    web/AppKit default is preserved exactly.
//! 3. **Escape is unaffected by the opt-in.** With `submit_focus(true)`
//!    Escape is still `Ignored` (so it bubbles) and does NOT release focus —
//!    the release is Enter-specific.
//! 4. **`RichDocAreaHandle::widget_id()` reports the live arena id.** `None`
//!    before mount; the inserted id after — so an app can aim focus back at the
//!    page after a spinner's Enter blurs the field to nowhere.
//! 5. **The single-line sibling `RichTextField` carries the same opt-in.**
//!
//! Witnesses route Enter/Escape through `Runtime::dispatch_event` (the
//! production three-phase focus walk) so the whole release pipeline runs:
//! `EventCtx::release_focus` → the runtime's focus-apply drain →
//! `FocusManager::blur` → the queued `FocusLost` (drained on the next `tick`).

#![forbid(unsafe_code)]

use common::on_main;
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Once;

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::event::MouseButton;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_signals::SignalRuntime;
use openapp_text::{EditHistory, RichStyle, StyledString};
use openapp_widget::{pseudo, Runtime};
use openapp_widgets::{rich_doc_area, rich_text_field, text_field, RichTextField, TextField};

const WIN: Size = Size {
    width: 800.0,
    height: 600.0,
};

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

fn runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed.max(1)).unwrap()))
}

/// Run one frame so queued `FocusLost` events drain to the field.
fn pump(rt: &mut Runtime) {
    let mut painter = MockPainter::default();
    rt.tick(&[], WIN, &mut painter);
}

fn focused_id(rt: &Runtime) -> Option<WidgetId> {
    rt.focus().focused().map(|h| h.id())
}

fn has_focus_bit(rt: &Runtime, id: WidgetId) -> bool {
    (rt.arena().pseudo_state_bits(id) & pseudo::FOCUS) != 0
}

// ─── 1. Opt-in: Enter releases focus through the one real path ────────────

#[test]
fn opt_in_enter_commits_then_releases_focus_coherently() {
    on_main(|| {
        install_defaults();

        let submits: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let blurs: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let submits_c = Rc::clone(&submits);
        let blurs_c = Rc::clone(&blurs);

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()))
            .submit_focus(openapp_widget::SubmitFocus::Release);
        let _sub_builder_blurred = builder
            .blurred()
            .subscribe(move |s| blurs_c.borrow_mut().push(s.to_string()));
        let _sub_builder_submitted = builder
            .submitted()
            .subscribe(move |s| submits_c.borrow_mut().push(s.to_string()));
        let handle = builder.handle();
        let field: TextField<EditHistory<openapp_text::GapBuffer>> = builder.build();

        let mut rt = runtime(0x8201);
        let (fid, _h) = rt.insert_dyn_scoped(Box::new(field));
        rt.set_root(fid);
        rt.layout(WIN);
        {
            let __w606_input_0 = &mut rt;
            let rt: &mut Runtime = __w606_input_0;

            let pos = Point::new(400.0, 300.0);
            rt.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            rt.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        rt.layout(WIN);

        // The user types "13" and it is fully selected (the double-click state
        // the owner hits: the digits are highlighted).
        handle.set_text("13");
        SignalRuntime::flush();
        handle.select_all();
        SignalRuntime::flush();
        assert!(
            handle.selection_signal().peek().is_some(),
            "precondition: the digits are selected before Enter",
        );
        assert!(
            has_focus_bit(&rt, fid),
            "precondition: the field owns the FOCUS pseudo-state before Enter",
        );

        // Press Enter.
        let _ = rt.dispatch_event(&{
            // Owner ruling 2026-09-13: Shift+Enter is the default submit key; a plain
            // Enter is left unhandled by a single-line field.
            openapp_platform::input_recipe::KeyDown {
                key: Key::Enter,
                modifiers: Modifiers::SHIFT,
                repeat: false,
            }
            .build()
        });

        // GREEN half — the commit still fires (the consumer maps on_submit to
        // the document write; it must keep working whatever the focus fix is).
        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(
            submits.borrow().as_slice(),
            &["13".to_string()],
            "Enter still fires on_submit with the committed value",
        );

        // The FocusManager agrees — `focused()` is the caret-paint SSOT, so
        // this is the no-desync pin (a has_focus_signal-only hack REDs here).
        assert_eq!(
            focused_id(&rt),
            None,
            "Enter RELEASED focus in the FocusManager — the caret's SSOT reads \
             unfocused, not just the observation mirror",
        );

        // Caret gone — the FOCUS pseudo bit the caret paint gates on is cleared.
        assert!(
            !has_focus_bit(&rt, fid),
            "the FOCUS pseudo-state is cleared, so the caret stops painting",
        );

        // Selection cleared — the digits are no longer highlighted (the
        // original commit()'s `select_all = false`).
        assert!(
            handle.selection_signal().peek().is_none(),
            "the selection collapsed on release — the digits deselect",
        );

        // Drain the queued FocusLost: the observation mirror + on_blur follow
        // the same real path.
        pump(&mut rt);
        assert!(
            !handle.has_focus_signal().peek(),
            "has_focus_signal flipped false via the real FocusLost, in lockstep \
             with the FocusManager",
        );
        assert_eq!(
            blurs.borrow().as_slice(),
            &["13".to_string()],
            "on_blur fired once from the same FocusLost — coherent, not a hack",
        );
    });
}

// ─── 2. No opt-in: unchanged web/AppKit default ───────────────────────────

#[test]
fn without_opt_in_enter_keeps_focus_and_selection() {
    on_main(|| {
        install_defaults();

        let submits: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let submits_c = Rc::clone(&submits);

        // Default field — no submit_focus call.
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
        let _sub_builder_submitted = builder
            .submitted()
            .subscribe(move |s| submits_c.borrow_mut().push(s.to_string()));
        let handle = builder.handle();
        let field: TextField<EditHistory<openapp_text::GapBuffer>> = builder.build();

        let mut rt = runtime(0x8202);
        let (fid, _h) = rt.insert_dyn_scoped(Box::new(field));
        rt.set_root(fid);
        rt.layout(WIN);
        {
            let __w606_input_0 = &mut rt;
            let rt: &mut Runtime = __w606_input_0;

            let pos = Point::new(400.0, 300.0);
            rt.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            rt.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        rt.layout(WIN);

        handle.set_text("42");
        SignalRuntime::flush();
        handle.select_all();
        SignalRuntime::flush();

        let _ = rt.dispatch_event(&{
            // Owner ruling 2026-09-13: Shift+Enter is the default submit key; a plain
            // Enter is left unhandled by a single-line field.
            openapp_platform::input_recipe::KeyDown {
                key: Key::Enter,
                modifiers: Modifiers::SHIFT,
                repeat: false,
            }
            .build()
        });

        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(
            submits.borrow().as_slice(),
            &["42".to_string()],
            "Enter commits (unchanged)",
        );
        // Enter KEEPS focus — the deliberate default.
        assert_eq!(
            focused_id(&rt),
            Some(fid),
            "without the opt-in, Enter must NOT release focus (web/AppKit default)",
        );
        assert!(
            has_focus_bit(&rt, fid),
            "the FOCUS pseudo-state is preserved — the caret keeps blinking",
        );
        assert!(
            handle.selection_signal().peek().is_some(),
            "the selection is preserved — Enter did not collapse it",
        );
    });
}

// ─── 3. Escape is unaffected by the opt-in ────────────────────────────────

#[test]
fn opt_in_does_not_change_escape() {
    on_main(|| {
        install_defaults();

        let field: TextField<EditHistory<openapp_text::GapBuffer>> =
            text_field(EditHistory::new(openapp_text::GapBuffer::from("hi")))
                .submit_focus(openapp_widget::SubmitFocus::Release)
                .build();

        let mut rt = runtime(0x8203);
        let (fid, _h) = rt.insert_dyn_scoped(Box::new(field));
        rt.set_root(fid);
        rt.layout(WIN);
        {
            let __w606_input_0 = &mut rt;
            let rt: &mut Runtime = __w606_input_0;

            let pos = Point::new(400.0, 300.0);
            rt.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            rt.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        rt.layout(WIN);

        let res = rt.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            res,
            openapp_widget::EventResult::Ignored,
            "Escape is still Ignored under the opt-in (so it bubbles) — the \
             release is Enter-specific",
        );
        assert_eq!(
            focused_id(&rt),
            Some(fid),
            "Escape must NOT release focus — only Enter does",
        );
    });
}

// ─── 4. RichDocAreaHandle::widget_id() reports the live arena id ──────────

#[test]
fn rich_doc_area_handle_reports_widget_id_after_mount() {
    on_main(|| {
        install_defaults();

        let area = rich_doc_area();
        let handle = area.handle();

        // Before mount — no id yet.
        assert_eq!(
            handle.widget_id(),
            None,
            "widget_id() is None until the widget is inserted into an arena",
        );

        let mut rt = runtime(0x8204);
        let (rid, _h) = rt.insert_dyn_scoped(Box::new(area));
        rt.set_root(rid);
        rt.layout(WIN);

        assert_eq!(
            handle.widget_id(),
            Some(rid),
            "after mount, widget_id() is the canonical id the arena minted — the \
             app can aim focus AT the page with it",
        );
        // And it matches the live arena entry.
        assert!(
            rt.arena().get(rid).is_some(),
            "the reported id names a live arena-resident widget",
        );
    });
}

// ─── 5. RichTextField (single-line sibling) carries the same opt-in ───────

#[test]
fn rich_text_field_opt_in_releases_focus_on_enter() {
    on_main(|| {
        install_defaults();

        let submits: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let submits_c = Rc::clone(&submits);

        let builder = rich_text_field(StyledString::with_text("9", RichStyle::plain()))
            .submit_focus(openapp_widget::SubmitFocus::Release);
        let _sub_builder_submitted = builder
            .submitted()
            .subscribe(move |s| submits_c.borrow_mut().push(s.to_string()));
        let handle = builder.handle();
        let field: RichTextField<StyledString> = builder.build();

        let mut rt = runtime(0x8205);
        let (fid, _h) = rt.insert_dyn_scoped(Box::new(field));
        rt.set_root(fid);
        rt.layout(WIN);
        {
            let __w606_input_0 = &mut rt;
            let rt: &mut Runtime = __w606_input_0;

            let pos = Point::new(400.0, 300.0);
            rt.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            rt.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        rt.layout(WIN);

        handle.select_all();
        SignalRuntime::flush();

        let _ = rt.dispatch_event(&{
            // Owner ruling 2026-09-13: Shift+Enter is the default submit key; a plain
            // Enter is left unhandled by a single-line field.
            openapp_platform::input_recipe::KeyDown {
                key: Key::Enter,
                modifiers: Modifiers::SHIFT,
                repeat: false,
            }
            .build()
        });

        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
        assert_eq!(
            submits.borrow().as_slice(),
            &["9".to_string()],
            "RichTextField Enter still commits",
        );
        assert_eq!(
            focused_id(&rt),
            None,
            "RichTextField honors submit_focus — the shared mechanism",
        );
        assert!(
            !has_focus_bit(&rt, fid),
            "the FOCUS pseudo-state clears on the styled field too",
        );
    });
}
