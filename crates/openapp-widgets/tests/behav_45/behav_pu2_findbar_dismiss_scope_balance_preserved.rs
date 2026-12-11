//! COVERAGE / REGRESSION-GUARD (mutation-resistant GREEN seam) — popup-unification PU-2.
//!
//! ## What this pins (is_red = FALSE — a NON-REGRESSION seam, GREEN today)
//!
//! Entry PU-2 (docs/build/popup-unification/ENTRIES.md) unifies ALL popup
//! dismiss paths — Escape, outside-click, programmatic/`dismiss_when_open`
//! reconcile, and PU-4's anchor-unmount — through ONE canonical teardown
//! `Runtime::dismiss_popup(id, reason)` that pops the popup-stack entry AND
//! pops the focus scope + restores prior focus (exactly once — no double-pop).
//! The find bar is the ONE popup that mounts a **non-trapping** focus scope
//! (`FocusManager::push_scope_non_trapping`, runtime.rs
//! `surface_find_bar` ~:9936) and today pops it in its OWN dedicated teardown
//! (`dismiss_find_bar` ~:10111 → `FocusManager::pop_scope`). PU-2 MUST NOT
//! reroute the find bar through the canonical scope-popping teardown while
//! *also* keeping its own `pop_scope` — that would pop the find-bar scope
//! TWICE, underflowing the scope stack and (crucially) evicting whatever scope
//! sits UNDER the find-bar scope.
//!
//! This seam drives the REAL Cmd+F (surface) / Esc (dismiss) production event
//! path and asserts two genuine `FocusManager` observables that a double-pop
//! (or a lost pop) would break:
//!
//!   1. **Scope-stack balance with a sentinel underneath.** A sentinel outer
//!      focus scope is pushed FIRST. After a full surface→dismiss cycle the
//!      scope-stack depth must return to EXACTLY the sentinel depth (1, not 0),
//!      and the sentinel must still be poppable (`pop_scope(sentinel) == true`).
//!      A double-pop would evict the sentinel too — depth would fall to 0 and
//!      the later `pop_scope(sentinel)` would return `false`. A dropped pop
//!      would leave depth at 2. Only the exactly-once pop passes.
//!
//!   2. **Non-trapping semantics survive the teardown.** A document field
//!      focused WHILE the bar is open (as a real click during find would do)
//!      stays focused across the dismiss — the find-bar scope is non-trapping,
//!      so tearing it down must not blur an out-of-scope focused widget. If
//!      PU-2 accidentally routed the find bar through the *trapping* canonical
//!      teardown (or double-popped into the document's own scope), the document
//!      field would lose focus.
//!
//! ## Why is_red = false (no clean behavioral RED for a currently-correct path)
//!
//! The find-bar path ALREADY balances its scope today (the probe run during
//! authoring confirmed: sentinel→depth 1, Cmd+F→depth 2, Esc→depth 1, sentinel
//! still poppable; and a doc field focused with the bar open survives the
//! dismiss with focus intact). There is no spec-mandated behavior missing here
//! to drive RED — the entry itself flags this as the FindBar NON-REGRESSION
//! guard PU-2 mandates. Per docs/build/WORKFLOW_PLANNING_GUIDE.md "Coverage
//! allowance", a coverage-shaped target ships a mutation-resistant GREEN seam
//! instead of a behavioral RED.
//!
//! ## The mutation that flips this seam RED (mutation-resistance proof)
//!
//! Apply PU-2's canonical teardown to `dismiss_find_bar` WITHOUT deleting the
//! find bar's dedicated `pop_scope`, i.e. make dismiss run BOTH the unified
//! `dismiss_popup`/`dismiss_topmost_popup` scope-pop AND the existing
//! `self.find_bar_focus_scope.take() → self.focus.pop_scope(scope_id)` at
//! runtime.rs ~:10111. The find-bar scope is then popped twice; the second pop
//! (the scope stack now topped by the SENTINEL) pops the sentinel instead.
//! `test_pu2_findbar_dismiss_balances_scope_with_sentinel_underneath` then
//! observes `scope_stack_depth() == 0` after Esc (expected 1) and
//! `pop_scope(sentinel) == false` (expected true) → RED. The band-aid-immune
//! variant `test_pu2_findbar_dismiss_preserves_out_of_scope_document_focus`
//! independently RED-s if PU-2 routes the find bar through the *trapping*
//! canonical teardown (the document field would be blurred). Reverting the
//! stray double-pop (or keeping the find bar off the trapping path) restores
//! GREEN — the seam is load-bearing, not a tautology (it asserts real
//! `FocusManager` scope-stack + focus state, NOT a return value / trace /
//! NextWake proxy).
//!
//! ## Registry / discipline
//!
//!   - EXPECTED TO STAY GREEN across popup-unification PU-2 (it is a coverage /
//!     non-regression seam, not an INTENTIONAL RED). It would RED ONLY if PU-2
//!     wrongly double-popped the find-bar scope or trapped it.
//!   - Gap anchor (the surface it guards): runtime.rs `surface_find_bar` ~:9936
//!     (`push_scope_non_trapping`) ↔ `dismiss_find_bar` ~:10111 (`pop_scope`);
//!     the canonical teardown PU-2 introduces is the sibling of
//!     `dismiss_topmost_popup` (runtime.rs ~:2918) which today pops ONLY the
//!     popup stack, never a focus scope.
//!   - AP#18 revert-replay note: the mutation above (add a second scope-pop on
//!     the find-bar dismiss) flips it RED; reverting it restores GREEN.
//!   - DO-NOT-delete / DO-NOT-`#[ignore]`: this is a load-bearing non-regression
//!     gate for PU-2. Do NOT delete it, `#[ignore]` it, or weaken its
//!     assertions to make a PU-2 double-pop pass — fix the wiring instead.
//!   - Registry pointer: docs/build/popup-unification/INDEX.md (RED-test /
//!     seam registry).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Once;

use openapp_geo::Size;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_text::EditHistory;
use openapp_widget::Runtime;
use openapp_widgets::{text_field, TextField};

// ── `on_main` single-worker serializer ───────────────────────────────────────
// The `openapp-signals` runtime is main-thread-pinned (`assert_main_thread`, a
// `debug_assert_eq` keyed to the FIRST thread that touches it). Running the
// whole body — `Runtime` construction, every `dispatch_event`, and the
// `FocusManager` reads — on ONE dedicated worker thread keeps every signal
// touch single-threaded so the thread-affinity flake (task_7cb0d392, shared
// across this crate's soak witnesses) cannot fire. This is the canonical
// template from `prove_04_findbar_dismiss_leak.rs` /
// `behav_p5_3_for_each_churn_no_leak.rs`.

use openapp_widgets_testkit::on_main;

// ── Harness (mirrors prove_04_findbar_dismiss_leak.rs) ────────────────────────

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// Build a `Runtime` whose root is a focusable document `TextField` — the
/// realistic "a window with text in it" an app presents Cmd+F over. Returns the
/// runtime together with the document field's `WidgetId` + focusable handle so
/// the caller can focus it directly (a stand-in for the click a user makes
/// while the find bar is open).
fn make_runtime_with_text_field(
    window_id: WindowId,
    content: &str,
) -> (Runtime, openapp_widget::WidgetId) {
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

// ─────────────────────────────────────────────────────────────────────────────
// SEAM 1 — scope-stack balance with a SENTINEL scope underneath.
//
// The sentinel is the discriminator that turns a double-pop into an observable
// failure: `FocusManager::pop_scope` is out-of-order/empty-tolerant (a pop of
// an empty stack is a silent no-op), so `scope_stack_depth() == 0` on its own
// would NOT catch a double-pop of a lone find-bar scope. With a sentinel
// underneath, a double-pop evicts the sentinel — depth falls to 0 (expected 1)
// and the sentinel is no longer poppable.
// ─────────────────────────────────────────────────────────────────────────────
#[test]
fn test_pu2_findbar_dismiss_balances_scope_with_sentinel_underneath() {
    on_main(|| {
        let window_id = WindowId::from_raw(NonZeroU64::new(0x00B2_0201).expect("nz"));
        let (mut rt, doc_id) = make_runtime_with_text_field(window_id, "hello world hello");

        // A sentinel outer focus scope stands in for whatever scope may sit
        // beneath the find bar (an app-level scope, an enclosing modal, …). It
        // is the tripwire: a find-bar double-pop pops THROUGH it.
        let sentinel = rt.focus_mut().push_scope(doc_id);
        let depth_with_sentinel = rt.focus().scope_stack_depth();
        assert_eq!(
            depth_with_sentinel, 1,
            "precondition: exactly the sentinel scope is on the stack"
        );

        // Cmd+F surfaces the find bar, which pushes its NON-TRAPPING scope ON
        // TOP of the sentinel.
        let _ = rt.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(
            rt.find_bar_mut().is_some(),
            "Cmd+F must surface the find bar (the realistic trigger)"
        );
        assert_eq!(
            rt.focus().scope_stack_depth(),
            2,
            "surface_find_bar pushes exactly one non-trapping scope on top of the sentinel"
        );

        // Esc dismisses the find bar through the production teardown. It must
        // pop the find-bar scope EXACTLY ONCE — leaving the sentinel intact.
        let _ = rt.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        assert!(
            rt.find_bar_mut().is_none(),
            "Esc must dismiss the find bar (the realistic trigger)"
        );

        // THE GUARD: depth returns to EXACTLY the sentinel depth. A double-pop
        // (PU-2's canonical scope-popping teardown left in place alongside the
        // find bar's own `pop_scope`) drops this to 0; a dropped pop leaves it
        // at 2. Only the exactly-once pop yields 1.
        assert_eq!(
            rt.focus().scope_stack_depth(),
            1,
            "PU-2 GUARD: surface+dismiss must pop the find-bar scope EXACTLY ONCE — \
             the sentinel scope beneath it must survive. depth != 1 means the \
             find-bar teardown popped the wrong number of scopes (a double-pop \
             through the sentinel, or a dropped pop)."
        );

        // AND the surviving scope really IS the sentinel: it is still on top and
        // poppable. A double-pop would have consumed the sentinel already, so
        // this pop would return `false`.
        let sentinel_popped = rt.focus_mut().pop_scope(sentinel);
        assert!(
            sentinel_popped,
            "PU-2 GUARD: the sentinel scope must still be the poppable top after \
             the find bar's surface+dismiss cycle (a double-pop would have \
             evicted it, making this pop return false)."
        );
        assert_eq!(
            rt.focus().scope_stack_depth(),
            0,
            "after popping the sentinel the stack is empty — the surface+dismiss \
             cycle touched ONLY the find-bar scope, never the sentinel."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// SEAM 2 — non-trapping semantics survive the canonical teardown.
//
// The find bar's scope is NON-TRAPPING: a document field focused while the bar
// is open (the real "click into the document mid-find" gesture) must keep its
// focus both across the per-frame tab-ring rebuild AND across the dismiss
// teardown. This is the band-aid-immune observable — it asserts real focused
// widget state, and would RED if PU-2 routed the find bar through the trapping
// canonical teardown (which blurs out-of-scope focus) or double-popped into the
// document's own focus.
// ─────────────────────────────────────────────────────────────────────────────
#[test]
fn test_pu2_findbar_dismiss_preserves_out_of_scope_document_focus() {
    on_main(|| {
        let window_id = WindowId::from_raw(NonZeroU64::new(0x00B2_0202).expect("nz"));
        let (mut rt, doc_id) = make_runtime_with_text_field(window_id, "hello world hello");

        // Surface the find bar (auto-focuses its embedded search field).
        let _ = rt.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(
            rt.find_bar_mut().is_some(),
            "Cmd+F must surface the find bar"
        );
        assert_ne!(
            rt.focus().focused().map(|h| h.id()),
            Some(doc_id),
            "sanity: surface_find_bar auto-focuses the bar's search field, not the document"
        );

        // Click into the document WHILE the bar is open: focus the doc field,
        // then run a real layout pass (the runtime rebuilds the tab ring EVERY
        // frame — a *trapping* scope would evict this out-of-scope focus on the
        // very next rebuild; a non-trapping scope leaves it alone).
        let doc_handle =
            openapp_widget::WidgetHandle::<dyn openapp_widget::Widget>::from_id(doc_id);
        rt.focus_mut().focus(doc_handle);
        rt.layout(Size {
            width: 200.0,
            height: 30.0,
        });
        assert_eq!(
            rt.focus().focused().map(|h| h.id()),
            Some(doc_id),
            "NON-TRAPPING invariant (pre-dismiss): the document field the user \
             clicked while the find bar is open keeps focus across the per-frame \
             tab-ring rebuild — a trapping scope would have evicted it."
        );

        // Dismiss the find bar via the production Esc teardown.
        let _ = rt.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        assert!(rt.find_bar_mut().is_none(), "Esc must dismiss the find bar");

        // THE GUARD: the out-of-scope document focus SURVIVES the dismiss. PU-2's
        // canonical teardown must not blur it (find bar stays non-trapping) and
        // must not double-pop into the document's focus.
        assert_eq!(
            rt.focus().focused().map(|h| h.id()),
            Some(doc_id),
            "PU-2 GUARD: dismissing the find bar must PRESERVE the focus of a \
             document field focused while the bar was open — the find bar's \
             scope is non-trapping, so its teardown must not blur out-of-scope \
             focus. A blurred document here means PU-2 routed the find bar \
             through the trapping canonical teardown (or double-popped scopes)."
        );

        // And the scope stack is clean — the find-bar scope was popped exactly
        // once and nothing else was disturbed.
        assert_eq!(
            rt.focus().scope_stack_depth(),
            0,
            "scope stack empties after the find bar's non-trapping scope is popped exactly once"
        );
    });
}
