//! FB1 — COVERAGE-shaped GREEN seam: typing INTO the surfaced find bar
//! still reaches the bar's query.
//!
//! ## Why `is_red = false` (a GREEN seam, not an INTENTIONAL RED)
//!
//! Phase 6.7 FB1 DELETES the greedy `TextInput` intercept arm in
//! `crates/openapp-widget/src/runtime.rs` (lines 5219-5229,
//! `if let UiEvent::TextInput { text } = event { if self.find_bar.is_some()
//! { ... bar.set_search_query(...); return EventResult::Handled; } }`).
//! That arm is the literal D1 bug: it fires for EVERY `TextInput` while the
//! bar is surfaced, BEFORE the IME pre-dispatch + the generic 3-phase focus
//! walk, so typing never reaches any OTHER focused field — clicking back
//! into the document does not release the bar.
//!
//! Deleting the greedy arm has an obvious failure mode: it could also break
//! typing INTO the bar's OWN search field (the legitimate, desired path).
//! The deleted `p3_5_9` routing tests asserted the greedy arm's behavior
//! directly; this witness RE-POINTS that coverage to the post-fix mechanism
//! so the conversion cannot silently regress searching-into-the-bar.
//!
//! **The observable that must hold across the FB1 conversion:** with the bar
//! surfaced via the real ⌘F path AND the bar's own search field focused,
//! injecting a real `UiEvent::TextInput { text: "abc" }` through
//! `Runtime::dispatch_event` leaves `find_bar_view().current_search_query()
//! == "abc"`. This is the NORMAL focused-`TextField` path post-Stage-2: the
//! body forwards the `TextInput` to whichever of its children is focused
//! (the search field), and the forwarding `current_search_query()` shim
//! reads that field's live text. It is GREEN today (the greedy arm appends
//! the text), and it MUST stay GREEN after the four intercepts are deleted
//! and the bar becomes an arena-mounted `Popup<FindBarBody>` — proving the
//! conversion preserved typing into the bar while shedding the global
//! capture.
//!
//! ## Mutation-resistance (what would flip this seam RED)
//!
//! It asserts the REAL query STRING after a REAL `TextInput` event, not a
//! trace / return-value / `NextWake` proxy. Concretely it flips RED if:
//!   - the production mechanism that delivers `TextInput` to the focused
//!     search field is removed WITHOUT a replacement (i.e. FB1 deletes the
//!     greedy arm but the Stage-2 focus-scoped popup-body claim that
//!     replaces it is missing or mis-wired) — then "abc" never reaches the
//!     bar and `current_search_query()` stays empty;
//!   - the forwarding `current_search_query()` shim is broken so it no
//!     longer reads the live search-field text (returns stale / empty);
//!   - the bar body claims `TextInput` only when the DOCUMENT field is
//!     focused (the inverted claim), so a focused-bar `TextInput` falls
//!     through and is lost.
//! A band-aid that hard-codes the query, or that re-adds an unconditional
//! greedy intercept, would green this seam but is exactly what FB5's
//! focus-scoped witnesses (clicking the document RELEASES the bar) forbid —
//! the two seams together pin the precise focus-scoped behavior.
//!
//! ## AP#18 revert-replay
//!
//! After FB1 lands, reverting the Stage-2 focus-scoped forwarding (so a
//! focused-bar `TextInput` is no longer delivered to the search field) must
//! re-RED this seam: `current_search_query()` would no longer become "abc".
//!
//! ## DO NOT delete / DO NOT `#[ignore]`
//!
//! This is a permanent regression guard for the FB1 conversion. Do not
//! delete it, comment it out, `#[ignore]` it, or weaken its assertion. It is
//! GREEN by design; if execution makes it RED, that is a real regression in
//! searching-into-the-bar, not a test to be "fixed".
//!
//! Registry: docs/build/phase6.7-findbar/INDEX.md (gap FB1).
//! Gap: crates/openapp-widget/src/runtime.rs:5219-5229 (greedy TextInput
//! intercept to be deleted; replaced by the Stage-2 focus-scoped
//! popup-body claim).

use std::sync::Once;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{Key, Modifiers, WindowId};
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

/// Construct a fresh per-window [`Runtime`] containing one [`TextField`] as
/// the root (the document field the bar searches). Returns the runtime + the
/// field's arena id.
fn make_runtime_with_text_field(window_id: WindowId, content: &str) -> (Runtime, WidgetId) {
    install_defaults();
    // Install an en-US translator over this crate's i18n catalog so the
    // find-bar labels resolve to their English source (mirrors the sibling
    // find_bar test harness; keeps the bar's rendered/queried state clean).
    let i18n_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
    openapp_i18n::install_translator(std::rc::Rc::new(
        openapp_i18n::FluentTranslator::from_roots(&[openapp_geo::Locale::EN_US], &[i18n_dir])
            .expect("en-US FluentTranslator over crates/openapp-widgets/i18n"),
    ));
    let model = EditHistory::new(openapp_text::GapBuffer::from(content.to_string()));
    let widget: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(model).build();
    let mut runtime = Runtime::new(window_id);
    runtime.set_find_bar(openapp_widgets::find_bar_surface);
    let (id, _handle) = runtime.insert_dyn_scoped(Box::new(widget));
    runtime.set_root(id);
    // Lay out wide enough that the 360px bar + its inputs are real once the
    // bar is an arena-mounted popup.
    runtime.layout(Size {
        width: 800.0,
        height: 600.0,
    });
    (runtime, id)
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

/// FB1 GREEN seam: ⌘F surfaces the bar (focusing its search field), then a
/// real `TextInput { "abc" }` event dispatched through the runtime lands in
/// the bar's query. Pins that deleting the greedy intercept did NOT break
/// searching INTO the bar — typing reaches the focused search field through
/// the focus-scoped popup-body claim instead.
#[test]
fn query_still_updates_when_search_field_focused() {
    on_main(|| {
        let (mut runtime, id) = make_runtime_with_text_field(wid(167), "hello world");
        // Make the document field the find target (so the bar resolves a
        // live target), but the bar's OWN search field is what holds focus
        // after ⌘F.
        runtime.set_find_target_id_for_test(Some(id));

        // Surface the bar via the REAL ⌘F path (not a test-only setter):
        // post-FB1 this mounts the Popup<FindBarBody> + focuses the search
        // field; pre-FB1 it installs the overlay.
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
            "Cmd+F must surface a find bar"
        );

        // Type 'abc' as a genuine platform TextInput event. With the bar's
        // search field focused, this must reach the bar's query — via the
        // focus-scoped popup-body claim post-FB1 (the greedy intercept is
        // gone), or via the greedy arm pre-FB1.
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = "abc";
            let text: &str = __w606_input_0;
            openapp_platform::input_recipe::TextInput {
                text: text.to_string(),
            }
            .build()
        });

        // Observable: the REAL query string the bar now holds, read through
        // the forwarding view shim — not a trace or a return value.
        let q = runtime
            .find_bar_view()
            .expect("bar still surfaced")
            .current_search_query();
        assert_eq!(
            q, "abc",
            "typing into the surfaced find bar (search field focused) must \
             update the bar's query — deleting the greedy TextInput intercept \
             must NOT break searching INTO the bar"
        );
    });
}
