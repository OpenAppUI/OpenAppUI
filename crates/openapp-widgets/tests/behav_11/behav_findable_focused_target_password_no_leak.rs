//! ===========================================================================
//! findable-v2 follow-up — FocusedTarget-scope password NO-LEAK witness.
//! ===========================================================================
//!
//! Card C4 pinned that a `SecureField` (`TextField::password(true)`) never
//! matches under the default **Page** scope (`behav_c4` arm (b) — the page
//! walk's `FindParticipation::Excluded` filter). This file closes the
//! council-flagged gap on the OTHER scope arm: under **`FindScope::
//! FocusedTarget`** the engine does not walk the page — it searches the single
//! BOUND TARGET (`push_target`) directly — so the Excluded guard on that path
//! is a separate, independently-breakable check. A password field that is
//! itself the focused find target must STILL never match, even when the query
//! equals its content exactly.
//!
//! Arms:
//!   (a) CONTROL (non-vacuity): a PLAIN field as the focused target matches
//!       its own content under `FocusedTarget` scope — proving the harness
//!       exercises the bound-target search path for this exact query;
//!   (b) WITNESS: the identical page with the PASSWORD field as the focused
//!       target yields ZERO matches for the same query — and the password
//!       field is never highlighted.
//!
//! ## Band-aid-immune observables (AP#15)
//!
//! Both arms read real observables through the production ⌘F path
//! (`dispatch_event(cmd_f)` → `find_bar_view()`): the `match_count_for_test()`
//! numeric and the per-field `find_highlight_for_test()` presentation state —
//! never an internal-field proxy.
//!
//! ## AP#18 revert-replay
//!
//! Neutering the `FindParticipation::Excluded` guard on the bound-target
//! (`push_target`) search path re-REDs (b) at its counter numeric (the
//! password content leaks into the count) while (a) stays green — isolating
//! the guard under test from the shared search plumbing.
//!
//! ## DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::sync::Once;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_text::EditHistory;
use openapp_widget::{FindScope, Runtime};
use openapp_widgets::{column, text_field, TextField};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Install both registry factories + an en-US translator once per test binary
/// (mirrors the sibling `behav_c3` / `behav_c4` harnesses).
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
    let i18n_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
    openapp_i18n::install_translator(std::rc::Rc::new(
        openapp_i18n::FluentTranslator::from_roots(&[openapp_geo::Locale::EN_US], &[i18n_dir])
            .expect("en-US FluentTranslator over crates/openapp-widgets/i18n"),
    ));
}

/// Build a two-field page — a PASSWORD field over a PLAIN field, both holding
/// `content` — and seed `find_target_id` to whichever the caller picks.
/// Returns `(runtime, secret_id, plain_id)`.
fn make_page(
    window_id: WindowId,
    content: &str,
    target_secret: bool,
) -> (Runtime, WidgetId, WidgetId) {
    install_defaults();
    let mut runtime = Runtime::new(window_id);
    runtime.set_find_bar(openapp_widgets::find_bar_surface);
    // p7-3-06a: construction is SESSION-ONLY — build the tree inside the
    // target runtime's `scope_run` so the Column's child adoption lands in
    // the REAL arena (ADR §3.1; construct-then-MOUNT idiom).
    let root = runtime.scope_run(|| {
        let secret: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(EditHistory::new(
            openapp_text::GapBuffer::from(content.to_string()),
        ))
        .password(true)
        .build();
        let plain: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(EditHistory::new(
            openapp_text::GapBuffer::from(content.to_string()),
        ))
        .build();
        column().child(secret).child(plain)
    });
    let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root));
    runtime.set_root(root_id);
    runtime.layout(Size {
        width: 400.0,
        height: 200.0,
    });
    let mut kids = Vec::new();
    runtime
        .arena()
        .get(root_id)
        .expect("root Column present in arena")
        .children(&mut kids);
    assert_eq!(kids.len(), 2, "the root Column must mount both TextFields");
    let (secret_id, plain_id) = (kids[0], kids[1]);
    runtime.set_find_target_id_for_test(Some(if target_secret { secret_id } else { plain_id }));
    (runtime, secret_id, plain_id)
}

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

/// Borrow a live document `TextField` back from the arena by `Any`-downcast.
fn live_field(
    runtime: &Runtime,
    id: WidgetId,
) -> std::cell::Ref<'_, TextField<EditHistory<openapp_text::GapBuffer>>> {
    // p7-3-01b: the arena lives behind `Rc<RefCell<…>>` — project the
    // shared guard onto the concrete widget (`Ref::map`); method-call
    // shapes at the call sites are unchanged via auto-deref.
    std::cell::Ref::map(runtime.arena(), |a| {
        let w = a.get(id).expect("widget present in arena");
        let any_ref: &dyn std::any::Any = w as &dyn std::any::Any;
        any_ref
            .downcast_ref::<TextField<EditHistory<openapp_text::GapBuffer>>>()
            .expect("arena widget is the seeded TextField")
    })
}

/// (a) CONTROL — a PLAIN field as the focused target matches its own content
/// under `FocusedTarget` scope (non-vacuity for arm (b): the bound-target
/// search path IS exercised by this harness + query).
#[test]
fn control_plain_focused_target_matches_own_content() {
    on_main(|| {
        let (mut runtime, _secret_id, _plain_id) = make_page(wid(4101), "hunter2", false);
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        let mut view = runtime.find_bar_view().expect("Cmd+F surfaced a bar");
        // Opt into FocusedTarget BEFORE the first query.
        view.set_find_scope_for_test(FindScope::FocusedTarget);
        view.set_search_query("hunter2");
        assert_eq!(
            view.match_count_for_test(),
            1,
            "CONTROL: a plain field as the focused target must match its own \
             content once under FocusedTarget scope — proving this harness \
             drives the bound-target search path"
        );
    });
}

/// (b) WITNESS — the PASSWORD field as the focused target yields ZERO matches
/// for the same query (the `FindParticipation::Excluded` guard holds on the
/// bound-target path, not just the Page walk), and it is never highlighted.
#[test]
fn password_focused_target_never_matches_even_when_query_equals_content() {
    on_main(|| {
        let (mut runtime, secret_id, _plain_id) = make_page(wid(4102), "hunter2", true);
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        let mut view = runtime.find_bar_view().expect("Cmd+F surfaced a bar");
        view.set_find_scope_for_test(FindScope::FocusedTarget);
        view.set_search_query("hunter2");
        assert_eq!(
            view.match_count_for_test(),
            0,
            "a PASSWORD field as the FOCUSED FIND TARGET must yield zero \
             matches under FocusedTarget scope even when the query equals its \
             content — the Excluded guard must hold on the bound-target path, \
             not just the Page walk"
        );
        assert_eq!(
            live_field(&runtime, secret_id).find_highlight_for_test(),
            None,
            "the password field must never be highlighted by find"
        );
    });
}
