//! INTENTIONAL RED — Phase 6.7 find-bar **FB1** focus-scope-trap regression.
//!
//! EXPECTED TO FAIL at HEAD until the fix lands ("p6-7: find bar is non-modal
//! — drop the focus-scope trap so a clicked document field keeps focus across
//! relayout"). DO NOT add `#[ignore]`, DO NOT delete this file, DO NOT comment
//! it out, DO NOT weaken/invert the assertions.
//!
//! ## The live bug this pins (the missing leg the sibling FB1 witnesses lack)
//!
//! The sibling FB1 witnesses
//! (`behav_fb1_outside_click_moves_focus_to_document.rs`,
//! `behav_fb1_typing_into_other_field_after_cmd_f.rs`) surface the bar, click
//! the document, and type — and they PASS at HEAD, because they never run the
//! per-frame `Runtime::layout(viewport)` the live app runs between an event and
//! the next keystroke. This witness adds exactly that missing leg: a real
//! relayout pass after the outside-click. THAT is what reproduces the live
//! "the find bar steals the document's focus" defect users hit.
//!
//! ## Root cause (file:line — re-derived on this tree)
//!
//! The non-modal find bar is mounted with a MODAL focus-trap scope:
//! `crates/openapp-widget/src/runtime.rs` `surface_find_bar` calls
//! `self.focus.push_scope(body_id)` (the same trap `ModalDialog` /
//! `CommandPalette` use). `FocusManager::rebuild_tab_ring`
//! (`crates/openapp-widget/src/focus.rs`) anchors traversal at
//! `top_scope_root()` (= the `FindBarBody`), and its drop-focus clause clears
//! `focused() == None` + queues `FocusLost` for any focused widget NOT in that
//! scope subtree. `Runtime::layout()` calls `rebuild_tab_ring` EVERY frame.
//!
//! So: ⌘F surfaces the bar + pushes the scope + auto-focuses the search field;
//! an outside-click correctly focuses the document field (the bar opts out of
//! click-consume + yields editing keys, so routing is by `focused()`); but the
//! NEXT frame's `rebuild_tab_ring` EVICTS the document (it is outside the
//! find-bar scope), so `focused()` becomes `None`. The next keystroke then has
//! an empty target and never reaches the document model. (Only closing the bar
//! — which pops the scope — restores it, which is the user-observed "it only
//! works after the bar closes".)
//!
//! The document field here is the window root: it is OUTSIDE the find-bar scope
//! subtree (whose root is the `FindBarBody`), so the drop-focus clause evicts
//! it on the per-frame rebuild exactly as a deeper-nested field would.
//!
//! ## Band-aid-immune observables (AP#15)
//!
//! After ⌘F → outside MouseDown on the document field → a real
//! `Runtime::layout(viewport)` (the per-frame pass) → a sentinel `TextInput`,
//! this asserts THREE genuine states — no return-value / trace / `NextWake`
//! proxy:
//!   (a) the sentinel char landed in the DOCUMENT field's LIVE model (a real
//!       buffer mutation), AND
//!   (b) `focus().focused()` is still the document field AFTER the frame (the
//!       relayout did NOT blur it), AND
//!   (c) the bar is still surfaced (`find_bar_view().is_some()`).
//!
//! A band-aid cannot green this: it asserts the live document model changed,
//! the focus pointer survived the frame, and the bar stayed open.
//!
//! ## Production mechanism it greens on (the fix)
//!
//! The non-modal find bar must NOT push a focus scope. Remove the
//! `self.focus.push_scope(body_id)` in `surface_find_bar` (+ its matching pop
//! in `dismiss_find_bar` + the now-dead `find_bar_focus_scope` bookkeeping).
//! With no scope, `rebuild_tab_ring` anchors at the FULL window root, the
//! document field stays in the ring, and the per-frame relayout no longer blurs
//! it — so the sentinel reaches the document model. The search / replace fields
//! stay in the full-window ring via `FindBarBody::children()` forwarding
//! `overlay_children()`, so the bar's own typing + ⌘F auto-focus still work.
//!
//! ## AP#18 revert-replay
//!
//! After the fix lands, re-adding the `push_scope` (+ its pop) in
//! `surface_find_bar` re-REDs this witness: the per-frame `rebuild_tab_ring`
//! again evicts the out-of-scope document field, `focused()` goes to `None`,
//! and the sentinel is lost.
//!
//! ## Control variant (proves the relayout is the trigger)
//!
//! `outside_click_then_text_input_lands_in_document_without_relayout` runs the
//! identical surface→click→type sequence with NO relayout leg and asserts the
//! sentinel lands — it PASSES at HEAD, isolating the bug to the
//! relayout + scope-filter interaction.
//!
//! Registry: docs/build/phase6.7-findbar/INDEX.md (gap FB1).

#![forbid(unsafe_code)]

use std::sync::Once;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_text::EditHistory;
use openapp_widget::Runtime;
use openapp_widgets::{text_field, TextField};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Install both registry factories once per test binary (mirrors the
/// sibling `behav_fb1_*` harnesses).
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// A `Runtime` whose root is a single document [`TextField`] filling the
/// viewport (the proven sibling-FB1 harness). The find bar overlays only the
/// top strip (y ∈ [12, 44]); a click far below lands on the document field and
/// is unambiguously OUTSIDE the bar. The document field is the window root and
/// therefore OUTSIDE the find-bar scope subtree (root = the `FindBarBody`).
fn make_runtime_with_document_field(window_id: WindowId, content: &str) -> (Runtime, WidgetId) {
    install_defaults();
    let model = EditHistory::new(openapp_text::GapBuffer::from(content.to_string()));
    let widget: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(model).build();
    let mut runtime = Runtime::new(window_id);
    runtime.set_find_bar(openapp_widgets::find_bar_surface);
    let (id, _handle) = runtime.insert_dyn_scoped(Box::new(widget));
    runtime.set_root(id);
    runtime.layout(VIEWPORT);
    (runtime, id)
}

/// Borrow the live document [`TextField`] back from the arena (the same
/// `Any` upcast path the sibling FB1 witnesses use).
fn live_document_field(
    runtime: &Runtime,
    id: WidgetId,
) -> std::cell::Ref<'_, TextField<EditHistory<openapp_text::GapBuffer>>> {
    // p7-3-01b: the arena lives behind `Rc<RefCell<…>>` — project the
    // shared guard onto the concrete widget (`Ref::map`); method-call
    // shapes at the call sites are unchanged via auto-deref.
    std::cell::Ref::map(runtime.arena(), |a| {
        let w = a.get(id).expect("document field in arena");
        let any_ref: &dyn std::any::Any = w as &dyn std::any::Any;
        any_ref
            .downcast_ref::<TextField<EditHistory<openapp_text::GapBuffer>>>()
            .expect("arena widget is the seeded document TextField")
    })
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

/// FB1 RELAYOUT regression: after ⌘F, an outside MouseDown on the document
/// field, AND a real per-frame `Runtime::layout(viewport)`, a sentinel
/// `TextInput` must STILL land in the document model — the relayout must not
/// blur the clicked document field.
///
/// RED at HEAD: `surface_find_bar` pushes a modal focus-trap scope, so the
/// per-frame `rebuild_tab_ring` evicts the out-of-scope document field
/// (`focused() == None`) and the sentinel is lost. GREEN once the find bar
/// stops pushing a scope.
#[test]
fn relayout_after_outside_click_keeps_document_focus_and_input() {
    on_main(|| {
        // Sentinel char that does NOT appear in the seed, so a `contains`
        // check is unambiguous regardless of where the caret landed.
        const SENTINEL: &str = "Z";
        let (mut runtime, doc_id) = make_runtime_with_document_field(wid(6701), "document body");

        // 1) Surface the bar via the real Cmd+F dispatcher path (auto-focuses
        //    the bar's search field).
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(
            runtime.find_bar_view().is_some(),
            "precondition: Cmd+F surfaces a find bar"
        );
        assert!(
            !live_document_field(&runtime, doc_id)
                .ax_value_for_test()
                .contains(SENTINEL),
            "precondition: document model must not already contain the sentinel"
        );

        // 2) Real MouseDown OUTSIDE the bar (top strip is y ∈ [12, 44]; click
        //    at y=300 lands on the document field). The bar opted out of
        //    click-consume, so the generic 3-phase walk focuses the document.
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = 100.0;
            let __w606_input_1 = 300.0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos: Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(doc_id),
            "after the outside-click the document field is focused \
             (before any relayout)"
        );

        // 3) THE MISSING LEG: run a real per-frame layout pass — exactly what
        //    the live app runs between an event and the next keystroke. At HEAD
        //    this calls `rebuild_tab_ring`, which anchors at the find-bar scope
        //    root and BLURS the out-of-scope document field.
        runtime.layout(VIEWPORT);

        // 4) Real TextInput. With focus retained on the document field this
        //    inserts the sentinel into the DOCUMENT model. At HEAD the relayout
        //    above already cleared `focused()` → the sentinel has no target →
        //    the document model never gains it → RED.
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = SENTINEL;
            let text: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: text.to_string(),
            }
            .build()
        });

        // Observable (a): the document field's LIVE model gained the sentinel —
        // focus survived the relayout and routing reached it.
        assert!(
            live_document_field(&runtime, doc_id)
                .ax_value_for_test()
                .contains(SENTINEL),
            "after ⌘F + outside-click + a per-frame relayout + TextInput, the \
             typed char must land in the DOCUMENT field's live model — the \
             relayout must NOT blur the clicked document field. got {:?}",
            live_document_field(&runtime, doc_id).ax_value_for_test()
        );

        // Observable (b): focus is STILL the document field after the frame —
        // the per-frame `rebuild_tab_ring` did not evict it.
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(doc_id),
            "the document field must remain focused across the per-frame \
             relayout (the non-modal find bar must not trap focus to its scope)"
        );

        // Observable (c): the bar did NOT close — it releases focus to the
        // document but stays surfaced.
        assert!(
            runtime.find_bar_view().is_some(),
            "the find bar must remain surfaced after an outside-click + relayout"
        );
    });
}

/// CONTROL variant (no relayout leg): the SAME surface→click→type sequence
/// WITHOUT a per-frame `Runtime::layout` already lands the sentinel at HEAD.
/// This isolates the bug to the relayout + scope-filter interaction: it PASSES
/// at HEAD and continues to pass after the fix.
#[test]
fn outside_click_then_text_input_lands_in_document_without_relayout() {
    on_main(|| {
        const SENTINEL: &str = "Z";
        let (mut runtime, doc_id) = make_runtime_with_document_field(wid(6702), "document body");

        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(
            runtime.find_bar_view().is_some(),
            "precondition: Cmd+F surfaces a find bar"
        );

        // Outside-click focuses the document field.
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = 100.0;
            let __w606_input_1 = 300.0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos: Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });

        // NO relayout here — type immediately.
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = SENTINEL;
            let text: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: text.to_string(),
            }
            .build()
        });

        assert!(
            live_document_field(&runtime, doc_id)
                .ax_value_for_test()
                .contains(SENTINEL),
            "control: without the relayout leg, an outside-click + TextInput \
             already lands the sentinel in the document model at HEAD — got {:?}",
            live_document_field(&runtime, doc_id).ax_value_for_test()
        );
        assert!(
            runtime.find_bar_view().is_some(),
            "control: the find bar stays surfaced after an outside-click"
        );
    });
}
