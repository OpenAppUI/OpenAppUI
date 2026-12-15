//! INTENTIONAL RED — Phase 6.7 find-bar gap **FB1** (focus-scoped input).
//!
//! EXPECTED TO FAIL until phase6.7-findbar **FB1** (the arena-conversion
//! card that deletes the global input intercepts + mounts the bar as a
//! real `Popup<FindBarBody>`).
//!
//! ## What this asserts (band-aid-immune observable)
//! After ⌘F surfaces the find bar, a **real `MouseDown` OUTSIDE the bar
//! bounds** onto a document `TextField` followed by a **real `TextInput`**
//! must:
//!   1. move input focus to the document field, so the typed character
//!      lands in the **document field's live model** (the model is the
//!      observable — a real buffer mutation after a real
//!      `MouseDown`+`TextInput` sequence, NOT a return value / trace /
//!      `NextWake` proxy); AND
//!   2. leave the bar **still surfaced** (`find_bar_view().is_some()`),
//!      because a native find bar does NOT close on an outside-click — it
//!      only **releases input focus** to the document.
//!
//! ## Why it is RED on main (gap file:line — re-derived on this tree)
//! `crates/openapp-widget/src/runtime.rs` lines **5219-5229** carry the D1
//! greedy `TextInput` intercept:
//! ```ignore
//! if let UiEvent::TextInput { text } = event {
//!     if self.find_bar.is_some() {
//!         // ... bar.set_search_query(arena, &new_query);
//!         return EventResult::Handled;
//!     }
//! }
//! ```
//! This fires for **every** `TextInput` while the bar is surfaced — BEFORE
//! the IME pre-dispatch + the generic 3-phase focus walk — so the typed
//! character is swallowed into the bar's query and NEVER reaches the
//! document field. The document model therefore never gains the sentinel
//! char and the assertion fails at the genuine downstream observable.
//!
//! (The companion `MouseDown` hit-test intercept at runtime.rs **4929-4958**
//! already returns `false` for an outside-bar click — `find_bar.rs`
//! `hit_test_click` returns `false` when `!rect_contains(bar_rect, pos)` —
//! so the click itself already falls through to the generic walk and
//! focuses the document field on main. The ONLY thing blocking the
//! observable is the `TextInput` intercept; once FB1 lands the bar as an
//! arena popup and deletes that arm, the `TextInput` reaches the focused
//! document field's `Widget::handle` → `insert_at_caret`.)
//!
//! ## Production mechanism it greens on (planned wiring — FB1)
//! Delete the `MouseDown` hit-test intercept (runtime.rs 4929-4958), the
//! `TextInput` intercept (5219-5229), and the sibling `Backspace` fold
//! (5142-5154); mount the bar via `arena.insert_dyn` + `push_popup` (the
//! `command_palette.rs` precedent) so a non-Esc `TextInput` hits the
//! EXISTING popup-stack arm (runtime.rs ~4837-4841) and, when the document
//! field is the focused widget (not the bar's own input), falls through to
//! the generic 3-phase walk that delivers it to the document `TextField`.
//!
//! ## AP#18 revert-replay
//! Once FB1 greens this, reverting the intercept deletions (re-adding the
//! `TextInput` intercept arm) MUST flip this RED again — the swallowed
//! `TextInput` would never reach the document model. The assertion is on
//! the live document model, so it cannot be band-aided by a return value.
//!
//! ## DO NOT delete / DO NOT #[ignore]
//! This witness is committed UN-`#[ignore]`'d and STAYS RED until FB1 lands
//! the real wiring. Do not delete it, comment it out, add `#[ignore]`, or
//! weaken/invert the assertions. Its RED status is the executable
//! acceptance gate, not a CI failure to "fix" by editing the test. Green it
//! ONLY by landing the FB1 production wiring.
//!
//! ## Registry
//! docs/build/phase6.7-findbar/INDEX.md (gap FB1).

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
/// sibling `find_bar_live_target_search.rs` harness).
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// A `Runtime` whose root is a single document [`TextField`] filling the
/// viewport. The find bar overlays only the top strip (MARGIN=12,
/// BAR_HEIGHT=32 → y ∈ [12, 44]); a click far below that strip lands on
/// the document field and is unambiguously OUTSIDE the bar.
fn make_runtime_with_document_field(window_id: WindowId, content: &str) -> (Runtime, WidgetId) {
    install_defaults();
    let model = EditHistory::new(openapp_text::GapBuffer::from(content.to_string()));
    let widget: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(model).build();
    let mut runtime = Runtime::new(window_id);
    runtime.set_find_bar(openapp_widgets::find_bar_surface);
    let (id, _handle) = runtime.insert_dyn_scoped(Box::new(widget));
    runtime.set_root(id);
    // Lay out tall + wide so the bar's top strip and the document body are
    // both hit-testable and clearly disjoint.
    runtime.layout(Size {
        width: 800.0,
        height: 600.0,
    });
    (runtime, id)
}

/// Borrow the live document [`TextField`] back from the arena (the same
/// `Any` upcast path the FindableBridge uses).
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

/// FB1: after ⌘F, a MouseDown OUTSIDE the bar + a TextInput releases focus
/// to the document field (the char lands in the document model) while the
/// bar stays surfaced.
#[test]
fn outside_click_then_text_input_lands_in_document_model_and_bar_stays_open() {
    on_main(|| {
        // Sentinel char that does NOT appear in the seed, so a `contains`
        // check is unambiguous regardless of where the caret landed.
        const SENTINEL: &str = "Z";
        let (mut runtime, doc_id) = make_runtime_with_document_field(wid(701), "document body");

        // 1) Surface the bar via the real Cmd+F dispatcher path.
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

        // Sanity: the document model does not contain the sentinel yet.
        assert!(
            !live_document_field(&runtime, doc_id)
                .ax_value_for_test()
                .contains(SENTINEL),
            "precondition: document model must not already contain the sentinel"
        );

        // 2) Real MouseDown OUTSIDE the bar (top strip is y ∈ [12, 44];
        //    click at y=300 lands on the document field). This routes
        //    through the runtime's MouseDown handling: the find-bar
        //    hit-test intercept returns `false` for an outside click, so
        //    the generic 3-phase walk focuses the document field.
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

        // 3) Real TextInput. With focus on the document field this must
        //    insert the sentinel into the DOCUMENT model. On main the D1
        //    greedy TextInput intercept (runtime.rs 5219-5229) swallows it
        //    into the bar's query, so the document model never gains it →
        //    RED at the assertion below.
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = SENTINEL;
            let text: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: text.to_string(),
            }
            .build()
        });

        // Observable A (band-aid-immune): the document field's LIVE model
        // gained the sentinel char — focus really released to the document.
        assert!(
            live_document_field(&runtime, doc_id)
                .ax_value_for_test()
                .contains(SENTINEL),
            "after an outside-click + TextInput, the typed char must land in \
             the DOCUMENT field's live model (focus released to the document) \
             — got {:?}",
            live_document_field(&runtime, doc_id).ax_value_for_test()
        );

        // Observable B: the bar did NOT close on the outside-click — a
        // native find bar releases focus but stays surfaced.
        assert!(
            runtime.find_bar_view().is_some(),
            "the find bar must remain surfaced after an outside-click (it \
             releases input focus to the document but does NOT close)"
        );
    });
}
