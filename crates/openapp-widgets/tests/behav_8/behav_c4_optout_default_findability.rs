//! ===========================================================================
//! findable-v2 **Card C4** — OPT-OUT default findability behavioral witnesses.
//! ===========================================================================
//!
//! Card C4 flips ⌘F page-scope find to **opt-out**: every VISIBLE widget is
//! findable by default. A widget with a precise `Widget::as_findable` view
//! (`TextField` / `Text` / …) keeps its exact byte-range path (Card C3); a
//! widget WITHOUT one (a labeled `Button`) still participates via a DEFAULT
//! findable view the ENGINE synthesizes from the widget's ACCESSIBLE text (the
//! `Widget::accessibility()` node name/value — the exact source the a11y
//! publisher reads), and the engine indicates the current fallback match itself
//! (a `fallback_highlight_id()` ring target — the fallback-path analogue of a
//! precise `TextField`'s `find_highlight_for_test()`).
//!
//! This file pins the five load-bearing C4 behaviors:
//!
//!   (a) a labeled `Button` (no `as_findable` view) is findable by default —
//!       the page counter counts its accessible-name match AND the engine ring
//!       (`fallback_highlight_id()`) targets it;
//!   (b) a `SecureField` (`TextField::password(true)`) NEVER matches — even when
//!       the query equals its content (it is `FindParticipation::Excluded` by
//!       default), and it is never highlighted;
//!   (c) `.find_exclude()` removes a widget from the page count;
//!   (d) an INVISIBLE (zero committed-bounds) fallback widget does not match
//!       (the committed-bounds visibility filter);
//!   (e) a `TextField` keeps its PRECISE byte-range path — its per-occurrence
//!       matches are counted (2 for "go go"), NOT collapsed to one whole-widget
//!       fallback match, and it uses its own highlight (no engine ring).
//!
//! ## Band-aid-immune observables (AP#15)
//!
//! Every assertion reads a REAL observable through the production ⌘F path
//! (`dispatch_event(cmd_f)` → `find_bar_view()`): the page-wide
//! `match_count_for_test()` counter numeric, the fallback-widget engine ring
//! target `fallback_highlight_id_for_test()`, and the precise per-`TextField`
//! `find_highlight_for_test()` presentation state — never an internal-field
//! proxy.
//!
//! ## Why RED before Card C4
//!
//! On the pre-C4 walk (precise `as_findable` widgets only, no accessible-text
//! fallback, no participation filter, no visibility filter):
//!   * (a) a labeled Button is not `as_findable` ⇒ never searched ⇒ counter 0,
//!     ring `None`;
//!   * (b) a `password` field IS `as_findable` ⇒ searched ⇒ its content leaks
//!     into the counter;
//!   * (c) both buttons are non-findable ⇒ counter 0 regardless of
//!     `.find_exclude()`;
//!   * (d) both buttons are non-findable ⇒ counter 0 regardless of visibility.
//! These fail at their asserted numerics/targets. (e) is a REGRESSION guard
//! (precise counts 2 pre- and post-C4); it re-REDs if the fallback ever hijacks
//! a precise widget's path.
//!
//! ## AP#18 revert-replay
//!
//! Neutering `WidgetArena::find_participants_in_document_order` back to the
//! precise-only pre-C4 walk (or reverting the `enumerate_matches` fallback arm)
//! re-REDs (a)/(c)/(d) at their counter numerics + (a)'s ring, and (b) leaks
//! the password content back into the counter.
//!
//! ## DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::sync::Once;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_text::EditHistory;
use openapp_widget::{Runtime, Sizable, Widget};
use openapp_widgets::{button, column, text_field, TextField};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Install both registry factories + an en-US translator once per test binary
/// (mirrors the sibling `behav_c3_page_scope_cross_widget_find.rs` harness).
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

/// Mount `root` as the window root of a fresh `Runtime`, lay it out at
/// 400×400, and return `(runtime, root_id, child_ids)` — the root's mounted
/// children in declaration order.
fn mount<W: Widget + 'static>(
    window_id: WindowId,
    build: impl FnOnce() -> W,
) -> (Runtime, WidgetId, Vec<WidgetId>) {
    install_defaults();
    let mut runtime = Runtime::new(window_id);
    runtime.set_find_bar(openapp_widgets::find_bar_surface);
    // p7-3-06a: construction is SESSION-ONLY — build the tree inside the
    // target runtime's `scope_run` so child adoption lands in the REAL
    // arena (ADR §3.1; construct-then-MOUNT idiom).
    let root = runtime.scope_run(build);
    let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root));
    runtime.set_root(root_id);
    runtime.layout(Size {
        width: 400.0,
        height: 400.0,
    });
    let mut kids = Vec::new();
    runtime
        .arena()
        .get(root_id)
        .expect("root present in arena")
        .children(&mut kids);
    (runtime, root_id, kids)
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

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

/// (a) A labeled `Button` (no precise `as_findable` view) is findable by
/// default, and the ENGINE ring targets it.
#[test]
fn labeled_button_is_findable_by_default_and_engine_ring_targets_it() {
    on_main(|| {
        let (mut runtime, _root, kids) = mount(wid(4001), || column().child(button("Save")));
        let btn_id = kids[0];
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        let mut view = runtime.find_bar_view().expect("Cmd+F surfaced a bar");
        view.set_search_query("Save");
        assert_eq!(
            view.match_count_for_test(),
            1,
            "a labeled Button must be findable by default (opt-out flip): the \
             engine synthesizes one match from its accessible name 'Save'"
        );
        assert_eq!(
            view.fallback_highlight_id_for_test(),
            Some(btn_id),
            "the engine must indicate the current fallback match itself — the \
             ring target is the labeled button's arena id"
        );
    });
}

/// (b) A `SecureField` (`password(true)`) NEVER matches — even when the query
/// equals its content — and is never highlighted.
#[test]
fn secure_password_field_never_matches_even_when_query_equals_content() {
    on_main(|| {
        let (mut runtime, _root, kids) = mount(wid(4002), || {
            let secret: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(
                EditHistory::new(openapp_text::GapBuffer::from("hunter2".to_string())),
            )
            .password(true)
            .build();
            let plain: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(
                EditHistory::new(openapp_text::GapBuffer::from("hunter2".to_string())),
            )
            .build();
            column().child(secret).child(plain)
        });
        let (secret_id, _plain_id) = (kids[0], kids[1]);
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        let mut view = runtime.find_bar_view().expect("Cmd+F surfaced a bar");
        view.set_search_query("hunter2");
        assert_eq!(
            view.match_count_for_test(),
            1,
            "the SECURE (password) field must be EXCLUDED from find even when the \
             query equals its content — only the plain field's single 'hunter2' \
             counts (a walk that searched the password field would report 2)"
        );
        assert_eq!(
            live_field(&runtime, secret_id).find_highlight_for_test(),
            None,
            "the password field must never be highlighted by find"
        );
    });
}

/// (c) `.find_exclude()` removes a widget from the page count.
#[test]
fn find_exclude_removes_a_widget_from_the_page_count() {
    on_main(|| {
        // Control: two identical labeled buttons, neither excluded ⇒ count 2.
        let (mut runtime, _root, _kids) = mount(wid(4003), || {
            column().child(button("apple")).child(button("apple"))
        });
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        {
            let mut view = runtime.find_bar_view().expect("bar");
            view.set_search_query("apple");
            assert_eq!(
                view.match_count_for_test(),
                2,
                "control: two labeled buttons both count (opt-out default)"
            );
        }

        // One of the two buttons opts out via `.find_exclude()` ⇒ count 1.
        let (mut runtime2, _root2, _kids2) = mount(wid(4004), || {
            column()
                .child(button("apple"))
                .child(button("apple").find_exclude())
        });
        let _ = runtime2.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        let mut view2 = runtime2.find_bar_view().expect("bar");
        view2.set_search_query("apple");
        assert_eq!(
            view2.match_count_for_test(),
            1,
            "`.find_exclude()` must remove that button from the page count — only \
             the non-excluded button's 'apple' remains"
        );
    });
}

/// (d) An INVISIBLE (zero committed-bounds) fallback widget does not match —
/// the committed-bounds visibility filter.
#[test]
fn zero_size_fallback_widget_is_skipped_by_committed_bounds() {
    on_main(|| {
        // A normally-sized labeled button (visible) + a zero-size labeled button
        // (invisible: its committed layout rect has zero area).
        let (mut runtime, _root, _kids) = mount(wid(4005), || {
            let visible = button("banana");
            let invisible = button("banana").width(0.0).height(0.0);
            column().child(visible).child(invisible)
        });
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        let mut view = runtime.find_bar_view().expect("bar");
        view.set_search_query("banana");
        assert_eq!(
            view.match_count_for_test(),
            1,
            "the zero-size (invisible) button must be skipped by the committed- \
             bounds visibility filter — only the visible button's 'banana' counts"
        );
    });
}

/// (e) A `TextField` keeps its PRECISE byte-range path — per-occurrence matches
/// counted, NOT collapsed to one whole-widget fallback match; no engine ring.
#[test]
fn text_field_uses_precise_byte_range_path_not_whole_widget_fallback() {
    on_main(|| {
        let (mut runtime, _root, _kids) = mount(wid(4006), || {
            let field: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(
                EditHistory::new(openapp_text::GapBuffer::from("go go".to_string())),
            )
            .build();
            column().child(field)
        });
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        let mut view = runtime.find_bar_view().expect("bar");
        view.set_search_query("go");
        assert_eq!(
            view.match_count_for_test(),
            2,
            "a TextField must use its PRECISE byte-range path: 'go' occurs TWICE \
             in 'go go' (2 matches), NOT collapsed to one whole-widget fallback"
        );
        assert_eq!(
            view.fallback_highlight_id_for_test(),
            None,
            "a precise widget paints its OWN highlight — the engine fallback ring \
             must NOT be engaged for a TextField match"
        );
    });
}
