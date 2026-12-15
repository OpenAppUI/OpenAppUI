//! ===========================================================================
//! findable-v2 **Card C3** — PAGE-SCOPE find engine behavioral witnesses.
//! ===========================================================================
//!
//! The find bar's default scope is now [`openapp_widget::FindScope::Page`]:
//! ⌘F searches EVERY findable widget reachable from the window root — not just
//! the single focused target — aggregating a page-wide match counter and
//! navigating ACROSS widget boundaries. This file pins the five load-bearing
//! Page-scope behaviors against a page of TWO document `TextField`s stacked in
//! a `Column`:
//!
//!   (a) the counter aggregates across both fields ("o" ×2 in A + ×1 in B ⇒ 3);
//!   (b) `find_next` walks A→A→B→wrap and the single-current-match highlight
//!       MOVES between widgets (A highlighted, then B highlighted, A cleared);
//!   (c) editing field B's content BETWEEN queries updates the aggregate
//!       (live per-recompute re-resolution — no stale per-widget snapshot);
//!   (d) unmounting field B mid-search re-enumerates + clamps without panic;
//!   (e) the bar's OWN embedded search field content never matches (exclusion
//!       by construction — the FindBarBody popup is not a window-root
//!       descendant; re-derives the FB4 exclusion to the Page walk).
//!
//! ## Band-aid-immune observables (AP#15)
//!
//! Every assertion reads a REAL model observable through the production ⌘F
//! path (`dispatch_event(cmd_f)` → `find_bar_view()`): the page-wide
//! `match_count_for_test()` / `current_match_index_for_test()` counter numerics
//! and the LIVE per-`TextField` `find_highlight_for_test()` presentation state
//! (the same accessors the 9 landed live-target witnesses use) — never a
//! return-value / trace / internal-field proxy. A band-aid that only searches
//! the focused field cannot satisfy (a)/(c) (they demand field B's matches be
//! counted) nor (b) (it demands the highlight cross to B).
//!
//! ## Why RED before Card C3
//!
//! On the pre-C3 tree the bar resolves ONE target (`find_target_id`'s widget,
//! here field A) and searches only it, so:
//!   * (a) reports 2, not 3 (field B is never searched);
//!   * (b) `find_next` wraps within A's two matches (0→1→0) and never reaches
//!     index 2 / field B — the highlight never leaves A;
//!   * (c) re-query still reports A's count only — field B's edit is invisible.
//! These fail at their asserted numerics/highlights (the surface — Page is the
//! default — already exists; the ENGINE does not yet enumerate the page).
//!
//! ## AP#18 revert-replay
//!
//! Reverting the Page default to `FocusedTarget` (or neutering the
//! `FindScope::Page` arm of `FindBar::enumerate_matches` back to the single
//! bound target) re-REDs (a)/(b)/(c): the aggregate collapses to field A's
//! count and the highlight can no longer cross to B.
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

/// Install both registry factories once per test binary (mirrors the sibling
/// `find_bar_live_target_search.rs` / `behav_fb4_*` harnesses).
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
    // Install an en-US translator so the match-counter labels resolve to their
    // English source (mirrors the sibling find_bar harnesses).
    let i18n_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
    openapp_i18n::install_translator(std::rc::Rc::new(
        openapp_i18n::FluentTranslator::from_roots(&[openapp_geo::Locale::EN_US], &[i18n_dir])
            .expect("en-US FluentTranslator over crates/openapp-widgets/i18n"),
    ));
}

/// Build a `Runtime` whose root is a `Column` stacking document field A over
/// document field B — BOTH ordinary Findable `TextField`s. `find_target_id` is
/// seeded to field A (so the Page start anchor is A's first match). Returns
/// `(runtime, a_id, b_id)` — the child ids are read back from the mounted
/// `Column` in declaration order.
fn make_two_field_page(
    window_id: WindowId,
    a_content: &str,
    b_content: &str,
) -> (Runtime, WidgetId, WidgetId) {
    install_defaults();
    let mut runtime = Runtime::new(window_id);
    runtime.set_find_bar(openapp_widgets::find_bar_surface);
    // p7-3-06a: construction is SESSION-ONLY — build the tree inside the
    // target runtime's `scope_run` so the Column's child adoption lands in
    // the REAL arena (ADR §3.1; construct-then-MOUNT idiom).
    let root = runtime.scope_run(|| {
        let field_a: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(
            EditHistory::new(openapp_text::GapBuffer::from(a_content.to_string())),
        )
        .build();
        let field_b: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(
            EditHistory::new(openapp_text::GapBuffer::from(b_content.to_string())),
        )
        .build();
        column().child(field_a).child(field_b)
    });
    let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root));
    runtime.set_root(root_id);
    runtime.layout(Size {
        width: 400.0,
        height: 200.0,
    });

    let mut child_ids = Vec::new();
    runtime
        .arena()
        .get(root_id)
        .expect("root Column present in arena")
        .children(&mut child_ids);
    assert_eq!(
        child_ids.len(),
        2,
        "the root Column must have mounted exactly two TextField children"
    );
    let (a_id, b_id) = (child_ids[0], child_ids[1]);
    // Anchor ⌘F on field A (the top document field).
    runtime.set_find_target_id_for_test(Some(a_id));
    (runtime, a_id, b_id)
}

/// Borrow a live document `TextField` back from the arena by `Any`-downcast —
/// the same accessor the landed live-target witnesses use.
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

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

/// (a) Page scope aggregates the counter across BOTH fields.
/// A = "hello world" (o ×2), B = "orbit" (o ×1) ⇒ page counter 3.
#[test]
fn page_scope_counter_aggregates_across_two_fields() {
    on_main(|| {
        let (mut runtime, _a, _b) = make_two_field_page(wid(3001), "hello world", "orbit");
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        let mut view = runtime.find_bar_view().expect("Cmd+F surfaced a bar");
        view.set_search_query("o");
        assert_eq!(
            view.match_count_for_test(),
            3,
            "Page scope must count 'o' across BOTH fields (2 in 'hello world' + \
             1 in 'orbit' = 3), not just the focused field's 2"
        );
    });
}

/// (b) `find_next` walks A→A→B→wrap and the highlight MOVES between widgets.
#[test]
fn find_next_crosses_widget_boundary_and_moves_highlight() {
    on_main(|| {
        let (mut runtime, a_id, b_id) = make_two_field_page(wid(3002), "hello world", "orbit");
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        {
            let mut view = runtime.find_bar_view().expect("Cmd+F surfaced a bar");
            view.set_search_query("o");
            // Start anchor: field A's first 'o' (byte 4).
            assert_eq!(view.current_match_index_for_test(), Some(0));
        }
        // A's first 'o' highlighted; B clear.
        assert_eq!(
            live_field(&runtime, a_id).find_highlight_for_test(),
            Some(4..5)
        );
        assert_eq!(live_field(&runtime, b_id).find_highlight_for_test(), None);

        // find_next → A's second 'o' (byte 7), still within A.
        runtime.find_bar_view().unwrap().find_next();
        assert_eq!(
            runtime
                .find_bar_view()
                .unwrap()
                .current_match_index_for_test(),
            Some(1)
        );
        assert_eq!(
            live_field(&runtime, a_id).find_highlight_for_test(),
            Some(7..8)
        );
        assert_eq!(live_field(&runtime, b_id).find_highlight_for_test(), None);

        // find_next → CROSSES into field B (flat index 2, B's 'o' at byte 0).
        runtime.find_bar_view().unwrap().find_next();
        assert_eq!(
            runtime
                .find_bar_view()
                .unwrap()
                .current_match_index_for_test(),
            Some(2),
            "find_next must cross the widget boundary into field B (flat index 2)"
        );
        assert_eq!(
            live_field(&runtime, a_id).find_highlight_for_test(),
            None,
            "crossing to field B must CLEAR field A's highlight (single current \
             match page-wide)"
        );
        assert_eq!(
            live_field(&runtime, b_id).find_highlight_for_test(),
            Some(0..1),
            "the current match's highlight must now be painted on field B"
        );

        // find_next → WRAPS back to field A's first match.
        runtime.find_bar_view().unwrap().find_next();
        assert_eq!(
            runtime
                .find_bar_view()
                .unwrap()
                .current_match_index_for_test(),
            Some(0),
            "find_next must wrap from the last page match back to the first"
        );
        assert_eq!(
            live_field(&runtime, a_id).find_highlight_for_test(),
            Some(4..5)
        );
        assert_eq!(live_field(&runtime, b_id).find_highlight_for_test(), None);
    });
}

/// (c) Editing field B between queries updates the aggregate (live
/// re-resolution — the page is re-enumerated + re-searched each recompute).
#[test]
fn editing_second_field_updates_aggregate_on_requery() {
    on_main(|| {
        let (mut runtime, _a, b_id) = make_two_field_page(wid(3003), "hello world", "orbit");
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        {
            let mut view = runtime.find_bar_view().expect("Cmd+F surfaced a bar");
            view.set_search_query("o");
            assert_eq!(view.match_count_for_test(), 3, "3 'o' before the edit");
        }
        // Append another 'o' to field B ("orbit" -> "orbito"): B now has 2 'o'.
        assert!(live_field(&runtime, b_id).append_for_test("o"));

        // Re-query the SAME needle (set_search_query forces a recompute) — the
        // aggregate must reflect field B's edit: 2 (A) + 2 (B) = 4.
        let mut view = runtime.find_bar_view().expect("bar still surfaced");
        view.set_search_query("o");
        assert_eq!(
            view.match_count_for_test(),
            4,
            "re-query must re-enumerate + re-search the page and see field B's \
             appended 'o' (2 in A + 2 in B = 4)"
        );
    });
}

/// (d) Unmounting field B mid-search re-enumerates + clamps without panic.
#[test]
fn unmounting_second_field_clamps_without_panic() {
    on_main(|| {
        let (mut runtime, a_id, b_id) = make_two_field_page(wid(3004), "hello world", "orbit");
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        {
            let mut view = runtime.find_bar_view().expect("Cmd+F surfaced a bar");
            view.set_search_query("o");
            assert_eq!(view.match_count_for_test(), 3);
            // Navigate onto field B's match (flat index 2) so the current match
            // lives in the widget we are about to remove.
            view.find_next();
            view.find_next();
        }
        assert_eq!(
            runtime
                .find_bar_view()
                .unwrap()
                .current_match_index_for_test(),
            Some(2),
            "precondition: current match is field B's (index 2) before unmount"
        );

        // Unmount field B from the arena mid-search.
        let removed = runtime.arena_mut().remove(b_id);
        assert!(removed.is_some(), "field B must be present to remove");

        // Re-query (forces recompute): the page re-enumeration drops B's match,
        // the total clamps to field A's 2, and the current index clamps into
        // range — no panic, no out-of-bounds.
        let mut view = runtime.find_bar_view().expect("bar still surfaced");
        view.set_search_query("o");
        assert_eq!(
            view.match_count_for_test(),
            2,
            "after unmounting field B the page aggregate clamps to field A's 2"
        );
        let idx = view.current_match_index_for_test();
        assert!(
            matches!(idx, Some(i) if i < 2),
            "the current index must clamp into the surviving match range (got {idx:?})"
        );
        // Field A still highlights a valid match; field B is gone.
        assert!(live_field(&runtime, a_id)
            .find_highlight_for_test()
            .is_some());
    });
}

/// (f) `FindScope::FocusedTarget` (the opt-in) preserves the pre-C3 semantics
/// EXACTLY: the search is confined to the single bound target (field A), so the
/// SAME two-field page reports 2, not the Page-scoped 3.
#[test]
fn focused_target_scope_confines_search_to_bound_target() {
    on_main(|| {
        let (mut runtime, _a, _b) = make_two_field_page(wid(3006), "hello world", "orbit");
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
        view.set_search_query("o");
        assert_eq!(
            view.match_count_for_test(),
            2,
            "FocusedTarget scope must confine ⌘F to the bound target (field A's \
             two 'o'), NOT aggregate field B — the pre-C3 semantics preserved"
        );
    });
}

/// (e) The bar's OWN embedded search field content never matches — the Page
/// walk excludes the FindBarBody popup subtree by construction. A = "cat"; the
/// query "cat" also fills the embedded search field, but the page count is 1
/// (field A only), NOT 2 (which it would be if the search field were walked).
#[test]
fn embedded_search_field_content_is_excluded_from_page_walk() {
    on_main(|| {
        let (mut runtime, _a, _b) = make_two_field_page(wid(3005), "cat", "dog");
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        let mut view = runtime.find_bar_view().expect("Cmd+F surfaced a bar");
        view.set_search_query("cat");
        assert_eq!(
            view.match_count_for_test(),
            1,
            "the bar's own embedded search field (now holding the query 'cat') \
             must be EXCLUDED from the Page walk — only field A's single 'cat' \
             counts (a walk that reached the FindBarBody subtree would report 2)"
        );
    });
}
