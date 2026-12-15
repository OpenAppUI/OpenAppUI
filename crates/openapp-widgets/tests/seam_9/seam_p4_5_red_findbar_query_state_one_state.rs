//! **Phase 4.5 (text-input survey group) — FindBar one-state witness.**
//! **GREEN. phase6.7 (p6-7-12) RE-AUTHOR — observable byte-unchanged.**
//!
//! Original premise: a FindBar visual-state change driven through the
//! PRODUCTION `Runtime::dispatch_event` path MUST write through a real
//! `Signal` whose `.set()` enqueues onto the signals runtime's dirty-signals
//! queue, so the framework's OWN dirty-queue
//! (`openapp_signals::SignalRuntime::has_pending()`) — not a side flag — is
//! what schedules the repaint. That one-state contract is UNCHANGED and the
//! two assertions (`current_search_query()` reads the edit AND
//! `has_pending() == true` after the dispatch) are byte-unchanged.
//!
//! **What re-authored (p6-7-12).** The two bespoke global dispatcher arms
//! these originally cited — the `if find_bar.is_some()` TextInput append arm
//! and the Backspace last-char-pop arm — were DELETED. The find bar is now a
//! real arena-mounted `Popup<FindBarBody>` whose embedded search `TextField`
//! (p6-7-20) is AUTO-FOCUSED on ⌘F, so the query edit flows through the
//! FOCUS-DRIVEN path instead:
//!   * `find_bar_text_input_query_append_enqueues_a_signal_write_so_has_pending_is_true`
//!     — a `TextInput` while the auto-focused search field holds focus →
//!     the popup non-spatial dispatch arm → `FindBarBody::handle`
//!     (focus-scope gate, p6-7-13) → the embedded `TextField`'s
//!     `insert_at_caret`, which writes the field's `text_signal()` (the
//!     query SSOT `current_search_query` now reads). The `Signal::set`
//!     enqueues onto `dirty_signals`, so `has_pending() == true`.
//!   * `find_bar_backspace_query_edit_enqueues_a_signal_write_so_has_pending_is_true`
//!     — a `Backspace` KeyDown on the same focused field → its
//!     caret-anchored backspace → the same `text_signal()` write. A
//!     distinct dispatch arm, the same one-state path.
//!     Both edits are paint-affecting (the search text + the match counter
//!     derive from them) and both go through a real `Signal`, so the
//!     one-state contract holds on the focus-driven mechanism.
//!
//! DO NOT delete or #[ignore] this. AP#18 revert-replay arm (re-authored):
//! revert the embedded search field's text model back off a `Signal`
//! (or revert p6-7-20's `text_signal()` query SSOT so the edit lands
//! nowhere reactive) -> post-dispatch `has_pending() == false` -> RED;
//! restore -> GREEN. The deleted bespoke intercept arms are NOT what these
//! pin anymore (the one-state owner moved onto the embedded `TextField` +
//! the focus-scope gate, p6-7-13/20).
//! Registry: docs/build/phase4.5/ (text-input survey group);
//! docs/build/phase6.7-findbar/ (the p6-7-12 re-author).
//!
//! # The one-state contract (post-conversion)
//!
//! A FindBar query edit is paint-affecting — the search text + the match
//! counter derive from it — so it MUST write through a real `Signal` whose
//! `.set()` enqueues onto `dirty_signals` (so `SignalRuntime::has_pending()`,
//! not a side flag, schedules the repaint). Post-p6-7-12/20 the query SSOT is
//! the embedded search `TextField`'s `text_signal()` (a real `Signal<String>`);
//! a focus-driven edit (`insert_at_caret` / caret backspace) writes it, so
//! `has_pending()` flips true after the dispatch. The two sub-tests below
//! exercise that through the production `Runtime::dispatch_event` path on the
//! ⌘F-auto-focused field (TextInput append + Backspace), reading the public
//! surface only (`SignalRuntime::has_pending`/`flush`, `dispatch_event`,
//! `find_bar_mut`).
//!
//! # P4.28 BINDING (compositional-widget-through-runtime test pattern)
//!
//! This is a through-runtime mechanism witness per
//! `docs/build/STAFF_GUIDE.md`. It drives the production
//! `Runtime::dispatch_event` path (surfacing the bar via ⌘F, which
//! auto-focuses the embedded search field) and reads
//! `SignalRuntime::has_pending()` — never a direct `set_search_query(...)`
//! call (the anti-pattern P4.28's doctrine closes).

#![forbid(unsafe_code)]

use std::sync::Once;

use openapp_geo::Size;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_signals::SignalRuntime;
use openapp_text::EditHistory;
use openapp_widget::Runtime;
use openapp_widgets::{text_field, TextField};

use common::on_main;
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// Build a runtime rooted on a single TextField (a registered `Findable`
/// target so Cmd+F surfaces a bar with a live target). Mirrors
/// `tests/p3_5_9_find_bar_text_input_routing.rs::make_runtime_with_text_field`
/// verbatim so the surface path is byte-for-byte the proven one.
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

// SEAM-TEST-TAXONOMY: cell=D7×L6; kind=one-state-witness;
// mechanism=a TextInput event on the ⌘F-auto-focused embedded search TextField
// routes through the popup non-spatial dispatch arm -> FindBarBody::handle
// (focus-scope gate, p6-7-13) -> the field's insert_at_caret, which writes the
// field's text_signal() (the query SSOT current_search_query reads); the
// one-state contract requires that paint-affecting write to go through a real
// Signal so it enqueues onto dirty_signals and SignalRuntime::has_pending()
// reads TRUE. (Pre-p6-7-12 this rode the now-deleted global TextInput intercept
// arm; the one-state owner moved onto the embedded TextField.)
/// **ONE-STATE WITNESS (TextInput query-append axis) — a query change MUST
/// enqueue a signal write so `SignalRuntime::has_pending()` reads TRUE
/// immediately after the dispatch.**
///
/// GREEN: the embedded search field's text model is a real `Signal<String>`
/// (its `text_signal()`, the query SSOT), so a focus-driven insert ->
/// `Signal::set` -> `enqueue_write` -> `dirty_signals.push` flips
/// `has_pending()` true.
#[test]
fn find_bar_text_input_query_append_enqueues_a_signal_write_so_has_pending_is_true() {
    on_main(|| {
        let id = WindowId::from_raw(std::num::NonZeroU64::new(0xF450001).unwrap());
        let mut runtime = make_runtime_with_text_field(id, "alphabet soup alpha");

        // Surface the bar via the production Cmd+F path (which auto-focuses
        // the embedded search field). `surface_find_bar` writes
        // `find_bar_visible.set(true)` — a real Signal write that WOULD pollute
        // the precondition, so we flush AFTER this to drain it.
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
            "[premise] Cmd+F must surface the FindBar + auto-focus its search \
             field. If this fails the bar isn't open / focused, so the TextInput \
             won't land in the field and the one-state assertion below would be \
             meaningless."
        );

        // Clear residual dirty state from the surface (the find_bar_visible
        // signal write + any layout/paint graph touches). After flush the
        // dirty-signals queue is drained — this is the precondition that
        // isolates the query-append's effect.
        SignalRuntime::flush();
        // Mounted EditGate observers also owe receiving-window accessibility
        // invalidations. Deliver that real widget debt before isolating the edit.
        runtime.flush_signals();
        assert!(
            !SignalRuntime::has_pending(),
            "[Phase 4.5 precondition] After the Cmd+F surface + \
             SignalRuntime::flush() + runtime.flush_signals(), the signals runtime's dirty-signals queue \
             MUST be drained so has_pending() == false. If this fails, residual \
             surface dirty state (e.g. find_bar_visible) is masking the \
             query-append's effect and the test premise is invalid — \
             investigate before trusting the post-dispatch assertion."
        );

        // Dispatch the synthetic TextInput through the PRODUCTION runtime
        // path: Runtime::dispatch_event -> the popup non-spatial dispatch arm
        // -> FindBarBody::handle (focus-scope gate) -> the focused embedded
        // search TextField's insert_at_caret -> its text_signal() write.
        let result = runtime.dispatch_event(&{
            let __w606_input_0 = "alpha";
            let text: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: text.to_string(),
            }
            .build()
        });
        assert_eq!(
            result,
            openapp_platform::EventResult::Handled,
            "[premise] the TextInput must be Handled (claimed by the focused \
             search field via the popup dispatch arm). If this fails the event \
             fell through to the document root and never touched the bar's query, \
             so the one-state assertion below would be meaningless. Got {result:?}"
        );
        // Cross-check the mutation actually landed on paint-affecting state.
        {
            let bar = runtime.find_bar_mut().expect("bar present");
            assert_eq!(
                bar.current_search_query(),
                "alpha",
                "[premise] the focus-driven insert must have written the query \
                 the paint body renders; without the mutation there is no \
                 paint-state change to require a signal for."
            );
        }

        // ── ONE-STATE ASSERTION (RED today). ───────────────────────────
        //
        // The focus-driven insert wrote the embedded search field's
        // text_signal() (the query SSOT). That is a real Signal, so Signal::set
        // -> enqueue_write -> dirty_signals.push, making has_pending() == true.
        // If this assertion FIRES, the AP#18 revert happened — the embedded
        // field's text model is no longer a Signal / the text_signal() query
        // SSOT was reverted, so the edit lands nowhere reactive.
        let post_has_pending = SignalRuntime::has_pending();
        assert!(
            post_has_pending,
            "ONE-STATE WITNESS (TextInput query-append axis): after a TextInput \
             event that changed the FindBar query to \"alpha\" via the focused \
             embedded search TextField (popup dispatch -> focus-scope gate -> \
             insert_at_caret -> text_signal()), SignalRuntime::has_pending() \
             MUST be TRUE — the query change is paint-affecting (the search text \
             + the match counter derive from it) so it must enqueue a signal \
             write that schedules the repaint via the framework's OWN \
             dirty-signals queue. If this fails, the AP#18 revert reopened the \
             GAP: the embedded search field's text model is no longer a real \
             Signal (or p6-7-20's text_signal() query SSOT was reverted), so the \
             focus-driven edit touches NEITHER enqueue_write NOR dirty_signals \
             and has_pending() stays FALSE. We assert on has_pending() directly \
             (NOT the NextWake decision), so no side flag can green it. GREEN: \
             keep the embedded TextField's text model on a Signal. Got \
             has_pending()={post_has_pending}."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7×L6; kind=one-state-witness;
// mechanism=a Backspace KeyDown on the ⌘F-auto-focused embedded search
// TextField routes through the popup dispatch arm -> FindBarBody::handle
// (focus-scope gate) -> the field's caret-anchored backspace, which writes its
// text_signal() (the query SSOT); the one-state contract requires that
// paint-affecting write to go through a real Signal so it enqueues onto
// dirty_signals and SignalRuntime::has_pending() reads TRUE. Sibling of the
// TextInput witness above, on the Backspace edit arm (a distinct production
// dispatch path, same one-state path). (Pre-p6-7-12 this rode the now-deleted
// global Backspace intercept arm.)
/// **ONE-STATE WITNESS (Backspace query-edit axis) — popping a char from the
/// FindBar query MUST enqueue a signal write so `SignalRuntime::has_pending()`
/// reads TRUE immediately after the keystroke.**
///
/// GREEN: the Backspace edits the focused embedded search field, whose text
/// model is a real `Signal<String>` (its `text_signal()`, the query SSOT);
/// the `Signal::set` enqueues onto `dirty_signals`. Identical mechanism to the
/// TextInput witness above, exercising the Backspace edit path.
#[test]
fn find_bar_backspace_query_edit_enqueues_a_signal_write_so_has_pending_is_true() {
    on_main(|| {
        let id = WindowId::from_raw(std::num::NonZeroU64::new(0xF450002).unwrap());
        let mut runtime = make_runtime_with_text_field(id, "alphabet soup alpha");

        // Surface the bar (auto-focusing its search field) and prime a
        // multi-char query so Backspace has a trailing char to pop (the query
        // change is the paint-affecting edit).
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
            "[premise] Cmd+F must surface the FindBar + auto-focus its search field."
        );
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "alpha";
            let text: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: text.to_string(),
            }
            .build()
        });
        {
            let bar = runtime.find_bar_mut().expect("bar present");
            assert_eq!(
                bar.current_search_query(),
                "alpha",
                "[premise] the query-prime must have landed so Backspace has a \
                 non-empty query to edit."
            );
        }

        // Clear ALL residual dirty state from the surface + query-prime (the
        // find_bar_visible signal write + the query-append cell writes). After
        // flush the dirty-signals queue is drained — this isolates the
        // Backspace keystroke's effect.
        SignalRuntime::flush();
        // Mounted EditGate observers also owe receiving-window accessibility
        // invalidations. Deliver that real widget debt before isolating the edit.
        runtime.flush_signals();
        assert!(
            !SignalRuntime::has_pending(),
            "[Phase 4.5 precondition] After the Cmd+F surface + query-prime + \
             SignalRuntime::flush() + runtime.flush_signals(), the dirty-signals queue MUST be drained so \
             has_pending() == false. If this fails, residual dirty state is \
             masking the Backspace keystroke's effect and the test premise is \
             invalid."
        );

        // Dispatch the synthetic Backspace through the PRODUCTION runtime path:
        // Runtime::dispatch_event -> the popup dispatch arm -> FindBarBody::handle
        // (focus-scope gate) -> the focused search TextField's caret-anchored
        // backspace -> its text_signal() write ("alpha" -> "alph").
        let result = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Backspace,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            result,
            openapp_platform::EventResult::Handled,
            "[premise] the Backspace must be Handled (claimed by the focused \
             search field via the popup dispatch arm). If this fails the \
             keystroke did not reach the field's backspace and the one-state \
             assertion below would be meaningless. Got {result:?}"
        );
        // Cross-check the query actually shrank (paint-affecting state
        // changed): "alpha" -> "alph".
        {
            let bar = runtime.find_bar_mut().expect("bar present");
            assert_eq!(
                bar.current_search_query(),
                "alph",
                "[premise] Backspace must have popped the trailing char; \
                 without the edit there is no paint-state change to require a \
                 signal for (the bar's search text derives from the query)."
            );
        }

        // GREEN: the Backspace edited the focused embedded search field, whose
        // text model is a real Signal (its text_signal() query SSOT); Signal::set
        // -> enqueue_write -> dirty_signals.push makes has_pending() == true. If
        // this assertion FIRES, the AP#18 revert reopened the GAP (the field's
        // text model is no longer a Signal / the query SSOT was reverted).
        let post_has_pending = SignalRuntime::has_pending();
        assert!(
            post_has_pending,
            "ONE-STATE WITNESS (Backspace query-edit axis): after a Backspace \
             KeyDown that shrank the FindBar query \"alpha\" -> \"alph\" via the \
             focused embedded search TextField (popup dispatch -> focus-scope \
             gate -> caret-anchored backspace -> text_signal()), \
             SignalRuntime::has_pending() MUST be TRUE — the query edit is \
             paint-affecting (the search text + the match counter derive from \
             it) so it must enqueue a signal write that schedules the repaint \
             via the framework's OWN dirty-signals queue. If this fails, the \
             AP#18 revert reopened the GAP: the embedded search field's text \
             model is no longer a real Signal (or p6-7-20's text_signal() query \
             SSOT was reverted), so the focus-driven edit touches NEITHER \
             enqueue_write NOR dirty_signals and has_pending() stays FALSE. We \
             assert on has_pending() directly (NOT the NextWake decision), so no \
             side flag can green it. GREEN: keep the embedded TextField's text \
             model on a Signal. Got has_pending()={post_has_pending}."
        );
    });
}
