//! ===========================================================================
//! INTENTIONAL RED — Phase 6.7 find-bar gap **FB2** (real focusable inputs + caret)
//! ===========================================================================
//!
//! EXPECTED TO FAIL until phase6.7-findbar **FB2** (embed a real arena-mounted
//! `TextField` search input inside the find bar's `Popup<FindBarBody>`).
//!
//! ## Band-aid-immune observable
//! RIGHT AFTER surfacing the find bar via the real ⌘F path (which AUTO-FOCUSES
//! the embedded search field — `surface_find_bar` focuses it on surface — with
//! NO manual focus step), `Runtime::focus().focused()` must resolve to the
//! embedded **search field** — a focusable `TextField` mounted in the arena
//! UNDER the find bar's popup scope, distinct from the document root. The
//! assertion is `focused().id() == search_field_id` where `search_field_id` is
//! the embedded `TextField` ⌘F auto-focused (NOT the document root). This is
//! the native macOS find-bar behavior the Phase 6.7 mandate requires: the user
//! types into the query immediately, with no Tab/focus_next step.
//!
//! This is band-aid-immune because a non-widget cannot appear in the focus ring:
//! the v0.1 bar's query is a bespoke `Signal<String>` driven by a global
//! dispatcher intercept (`runtime.rs` TextInput-intercept arm), which can NEVER
//! be `focused()` — `focused()` only ever yields an arena-`WidgetId`. A stub
//! that "fakes search focus" by twiddling the query signal cannot make a
//! `Signal` show up as a focused widget. Only a genuinely arena-mounted,
//! `is_focusable()` search `TextField` greens this.
//!
//! ## Why RED today (the gap)
//! The find bar is the odd-one-out: a `Box<dyn FindBarOverlay>` overlay held on
//! `Runtime` (`crates/openapp-widget/src/runtime.rs:633` `find_bar:
//! Option<Box<dyn FindBarOverlay>>`) and painted in a SPECIAL overlay pass
//! OUTSIDE the arena widget tree. There is no arena-mounted search widget at
//! all — the search "input" is a v0.1 append-only `Signal<String>`
//! (`crates/openapp-widgets/src/find_bar.rs:309` `query: Signal<String>`,
//! mutated only by `set_search_query` at `find_bar.rs:818`, fed by the
//! `runtime.rs:5219` TextInput intercept). So after ⌘F there is no
//! arena-mounted search widget to focus, and `surface_find_bar` focuses
//! nothing — the ONLY focusable widget reachable from the (document) root is
//! the document itself, and `focused()` is left unchanged (the document, or
//! `None`). The witness drives the real ⌘F dispatcher and asserts that RIGHT
//! AFTER ⌘F (auto-focus, no manual focus step) the focused widget is a
//! focusable `TextField` distinct from the document root; today no such widget
//! exists / is focused, so the assertion fails at the genuine downstream check
//! (NOT at compile/setup).
//!
//! ## Production mechanism it greens on
//! Stage 2 of the FB2 design embeds the search input as a
//! `TextField<EditHistory<openapp_text::GapBuffer>>` OWNED by the `FindBarBody` widget the
//! find-bar `Popup<FindBarBody>` mounts (`arena.insert_dyn` + `push_popup`).
//! The body drains the field in its `Widget::register_children`
//! (`arena.insert_dyn(child_box)`, the verbatim Column pattern,
//! `column.rs:490-495`), and `Widget::children()` returns the field's id so it
//! joins the popup-scope tab ring (`TextField::is_focusable() == true`,
//! `text_field.rs:1733-1735`). Then `surface_find_bar` AUTO-FOCUSES it on ⌘F —
//! `self.focus_mut().focus(WidgetHandle::from_id(search_field_id))`
//! (`focus.rs:370`, `handle.rs:89`) right after `push_popup` — so the field is
//! focused the moment the bar surfaces, with no manual focus step. (FB2 /
//! p6-7-20 owns this auto-focus wiring.)
//!
//! ## AP#18 revert-replay
//! After FB2 greens this, reverting the Stage-2 wiring — either dropping the
//! `surface_find_bar` auto-focus call (⌘F surfaces the bar but focuses no
//! child, so right after ⌘F `focused()` is the document root / `None`) OR
//! un-mounting the popup body / dropping the focusable search `TextField` from
//! `children()` (no arena-mounted focusable search field to auto-focus) — must
//! turn this RED again: `focused()` cannot resolve to a non-root `TextField`
//! immediately after ⌘F.
//!
//! ## DO NOT delete. DO NOT `#[ignore]`.
//! This witness lands un-`#[ignore]`'d and STAYS RED until FB2 greens it. It is
//! the band-aid-immune gate for "the find bar has a real focusable search field"
//! — half of the Phase 6.7 mandate (caret/editing/IME flow from focus reaching
//! a real `TextField`). Deleting/ignoring it removes the only behavioral proof
//! that the search input is a genuine arena widget and not a faux `Signal`.
//!
//! ## Registry
//! docs/build/phase6.7-findbar/INDEX.md (gap FB2).

use std::sync::Once;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_text::EditHistory;
use openapp_widget::Runtime;
use openapp_widgets::{text_field, TextField};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Install both registry factories once per test binary (mirrors
/// `find_bar_live_target_search.rs`'s `install_defaults`).
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// Construct a fresh per-window [`Runtime`] containing one [`TextField`]
/// (the "document") as the root. Returns the runtime + the document
/// field's arena id. A wide 800x600 viewport so the find bar's
/// top-right-anchored popup has room to lay out.
fn make_runtime_with_document(window_id: WindowId, content: &str) -> (Runtime, WidgetId) {
    install_defaults();
    // Install an en-US translator over this crate's i18n catalog so any
    // bar labels resolve to their English source (mirrors the sibling
    // find_bar test harness).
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
    runtime.layout(Size {
        width: 800.0,
        height: 600.0,
    });
    (runtime, id)
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

/// Returns `true` iff the widget at `id` is an arena-mounted
/// `TextField<EditHistory<openapp_text::GapBuffer>>` (the search field's concrete type),
/// downcast through the `Any` supertrait — the same upcast path the
/// FindableBridge / `live_text_field` helper uses.
fn is_text_field(runtime: &Runtime, id: WidgetId) -> bool {
    let arena_ref = runtime.arena();
    let Some(w) = arena_ref.get(id) else {
        return false;
    };
    let any_ref: &dyn std::any::Any = w as &dyn std::any::Any;
    any_ref
        .downcast_ref::<TextField<EditHistory<openapp_text::GapBuffer>>>()
        .is_some()
}

/// FB2 — ⌘F AUTO-FOCUSES the embedded search field: the moment ⌘F surfaces
/// the find bar (`surface_find_bar` mounts the `Popup<FindBarBody>` and
/// focuses the embedded search `TextField`), focus resolves to that field —
/// a focusable `TextField` mounted in the arena under the find bar's popup
/// scope, distinct from the document root — with NO manual focus step. This
/// is the native macOS find-bar behavior the mandate requires (the user
/// types into the query immediately).
#[test]
fn cmd_f_focuses_embedded_search_field_in_popup_scope() {
    on_main(|| {
        let (mut runtime, doc_root_id) = make_runtime_with_document(wid(201), "hello world");

        // Drive the REAL Cmd+F path — this must mount the find bar's
        // `Popup<FindBarBody>` (arena.insert_dyn + push_popup) AND
        // auto-focus the embedded search field (FB2: `surface_find_bar`
        // focuses the drained search field on surface). There is NO manual
        // tab-ring rebuild / `focus_next` step here — a bar that needed one
        // to start typing would FAIL the mandate.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });

        // Re-lay-out so the freshly-mounted popup body has bounds. (Layout
        // does not change focus — the auto-focus already happened on ⌘F.)
        runtime.layout(Size {
            width: 800.0,
            height: 600.0,
        });

        // RIGHT AFTER ⌘F (auto-focus, no manual focus step), a focusable
        // widget must hold focus — the embedded search field.
        let focused = runtime
            .focus()
            .focused()
            .map(|h| h.id())
            .expect("right after ⌘F (auto-focus), the embedded search field must hold focus");

        // The focused widget must NOT be the document root — it must be the
        // embedded search field mounted under the popup scope.
        assert_ne!(
            focused, doc_root_id,
            "⌘F must AUTO-FOCUS the find bar's embedded search field, NOT leave focus on the \
             document root (FB2: today the bar is a Box<dyn FindBarOverlay> overlay outside \
             the arena, so the only focusable widget is the document and ⌘F focuses nothing)"
        );

        // And the focused widget must be a genuine focusable `TextField`
        // (the search field) — a faux query `Signal` can never appear here.
        assert!(
            is_text_field(&runtime, focused),
            "the auto-focused find-bar search field must be a real arena-mounted TextField \
             (band-aid-immune: a bespoke query Signal<String> can never be `focused()`)"
        );
        let search_field_id = focused;
        assert!(
            runtime
                .arena()
                .get(search_field_id)
                .expect("focused search field present in arena")
                .is_focusable(),
            "the embedded search field must be is_focusable() so it can be the auto-focus target \
             (and join the popup-scope tab ring)"
        );
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(search_field_id),
            "focused().id() must equal the embedded search field id right after ⌘F"
        );
    });
}
