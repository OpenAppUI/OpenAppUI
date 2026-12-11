//! §8.3 #16 — Cmd+F per-window dispatch.
//!
//! Two windows; focus a TextField in window B; synthesize Cmd+F to
//! window B's runtime; assert window B's `Runtime::find_bar_mut()`
//! is `Some(_)` and window A's is `None`. Then assert the recorded
//! `find_target_id` matches the focused TextField's id.
//!
//! Per the P2.10 card AC #36 binding: three test functions live
//! here with verbatim names.

use std::sync::Once;

use openapp_geo::Size;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_text::EditHistory;
use openapp_widget::Runtime;
use openapp_widgets::{text_field, TextField};

use common::on_main;
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

/// Install both registry factories once per test binary.
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// Construct a fresh per-window [`Runtime`] containing one
/// [`TextField`] as the root. Returns the runtime + the field's
/// arena id.
fn make_runtime_with_text_field(
    window_id: WindowId,
    content: &str,
) -> (Runtime, openapp_geo::WidgetId) {
    install_defaults();
    // p5i18n-15: `FindBar::match_counter_label()` resolves "No matches" through
    // `tr!`; install an en-US translator over this crate's i18n catalog so the
    // counter resolves to its English source. (Replaceable thread-local slot on
    // the singleton worker thread; install per-call so this file's tests always
    // see en-US regardless of sibling-test order.)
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
        width: 200.0,
        height: 30.0,
    });
    (runtime, id)
}

/// §8.3 #16 — Cmd+F surfaces the FindBar in the focused window only.
///
/// Two runtimes (one per window). Cmd+F dispatched to runtime B does
/// not surface a bar in runtime A.
#[test]
fn cmd_f_surfaces_find_bar_in_focused_window_only() {
    on_main(|| {
        let (mut runtime_a, _id_a) = make_runtime_with_text_field(
            WindowId::from_raw(std::num::NonZeroU64::new(1).unwrap()),
            "window A content",
        );
        let (mut runtime_b, _id_b) = make_runtime_with_text_field(
            WindowId::from_raw(std::num::NonZeroU64::new(2).unwrap()),
            "window B content",
        );

        // No bar in either window before Cmd+F.
        assert!(runtime_a.find_bar_mut().is_none());
        assert!(runtime_b.find_bar_mut().is_none());

        // Dispatch Cmd+F to window B only.
        let _ = runtime_b.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });

        // Window B has a bar; window A does not.
        assert!(
            runtime_b.find_bar_mut().is_some(),
            "Cmd+F to window B must surface its FindBar"
        );
        assert!(
            runtime_a.find_bar_mut().is_none(),
            "Window A's FindBar must NOT be surfaced — per-window isolation"
        );
    });
}

/// §8.3 #16 — Cmd+F surfaces a fresh FindBar even with no recorded
/// target. The bar appears; the runtime's find_bar slot is non-None.
///
/// **findable-v2 Card C3 RE-DERIVATION (contract-superseded).** Pre-C3 the
/// find bar searched only the single bound target, so a bar surfaced with NO
/// recorded target (`FindBar::new_no_target()`) found NOTHING — even for a
/// query that occurs in the window content — and this test asserted `0` /
/// "0/0". Card C3 makes the FRAMEWORK DEFAULT [`FindScope::Page`]: ⌘F searches
/// every findable widget reachable from the window root, so a bar surfaced with
/// no focused target STILL searches the page (the C3 start-anchor rule: "else
/// the page's first match"). This is the more-native behavior — ⌘F on a
/// document window searches the document even before the user clicks into a
/// field. The oracle is re-derived to the Page contract: the "hello world" root
/// field is walked and its two 'o' are counted (`2`, label "1 of 2"). The
/// dangling-target case below is UNAFFECTED (the removed widget is no longer a
/// root descendant, so the page walk finds nothing → still 0); FocusedTarget
/// scope (opt-in) preserves the old `0` and is pinned by
/// `behav_c3_page_scope_cross_widget_find::focused_target_scope_confines_search_to_bound_target`.
#[test]
fn cmd_f_focus_moves_to_find_bar_search_input() {
    on_main(|| {
        let (mut runtime, _id) = make_runtime_with_text_field(
            WindowId::from_raw(std::num::NonZeroU64::new(3).unwrap()),
            "hello world",
        );

        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });

        // The bar is surfaced.
        assert!(runtime.find_bar_mut().is_some());

        // C3 Page default: no target was recorded, but ⌘F still searches the
        // PAGE. A query "o" over the "hello world" root field finds its two
        // 'o' (page-scoped) — a bar that searched nothing would report 0.
        let mut view = runtime.find_bar_view().unwrap();
        view.set_search_query("o");
        assert_eq!(
            view.match_count_for_test(),
            2,
            "C3 Page-scope FindBar searches the page even with no focused \
             target: two 'o' in the 'hello world' root field"
        );
        // Counter label "1 of 2" — current match anchored to the page's first
        // match (index 0 ⇒ displayed 1), total 2. Derived through the SAME
        // `find-bar-match-counter` Fluent key (not a hardcoded literal) so bidi
        // FSI/PDI isolates + future locale changes track automatically.
        let expected =
            openapp_i18n::tr!("find-bar-match-counter", current = 1u64, total = 2u64).into_owned();
        assert_eq!(
            view.match_counter_label(),
            expected,
            "C3 Page-scope no-target FindBar reports the page counter '1 of 2'"
        );
    });
}

/// §8.3 #16 — Cmd+F records the most-recently-focused Findable
/// widget as the target. The dispatcher reads the recorded
/// `find_target_id` to bind the bar.
///
/// Note: in production, the focus event must be DRAINED via
/// `Runtime::tick`'s focus-event loop for `find_target_id` to
/// auto-update. Here we programmatically install the target via the
/// __test-support hook (the production focus-drain path is exercised
/// end-to-end by Phase-2's ship-gates; this test asserts the
/// dispatcher reads the cell).
#[test]
fn cmd_f_records_previous_findable_widget_as_target() {
    on_main(|| {
        let (mut runtime, id) = make_runtime_with_text_field(
            WindowId::from_raw(std::num::NonZeroU64::new(4).unwrap()),
            "hello world",
        );

        // No target before focus.
        assert!(runtime.find_target_id_for_test().is_none());

        // Programmatic install — the production path drives this
        // via the focus-event drain loop in Runtime::tick when
        // FocusGained dispatches to a Findable widget.
        runtime.set_find_target_id_for_test(Some(id));

        // The recorded target is the TextField's id.
        assert_eq!(runtime.find_target_id_for_test(), Some(id));

        // Cmd+F surfaces a bar bound to the recorded target.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(runtime.find_bar_mut().is_some());

        // Strengthen the positive case so the bind is load-bearing
        // (not just `is_some()`): the bound bar must actually search
        // the live target's "hello world" content. Two 'o' matches
        // ("hellO wOrld").
        let mut view = runtime.find_bar_view().unwrap();
        view.set_search_query("o");
        assert_eq!(
            view.match_count_for_test(),
            2,
            "a bar bound to the live TextField must find both 'o' \
             occurrences in 'hello world'"
        );
    });
}

/// §8.3 #16 — `surface_find_bar` degrades to a no-op
/// `FindBar::new_no_target()` when the recorded target is no longer
/// present in the arena (the `arena.get(target_id).is_none()` guard at
/// find_bar.rs:200-202). The dangling-target witness the
/// always-valid-id positive test omits.
#[test]
fn cmd_f_dangling_target_degrades_to_no_target_bar() {
    on_main(|| {
        let (mut runtime, id) = make_runtime_with_text_field(
            WindowId::from_raw(std::num::NonZeroU64::new(5).unwrap()),
            "hello world",
        );

        // Record the (currently valid) TextField as the find target,
        // then REMOVE it from the arena so the recorded id dangles.
        runtime.set_find_target_id_for_test(Some(id));
        let removed = runtime.arena_mut().remove(id);
        assert!(
            removed.is_some(),
            "the seeded TextField must have been present to remove"
        );

        // Cmd+F with a dangling recorded target: surface_find_bar must
        // degrade to new_no_target rather than binding a live bar to
        // the absent widget.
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
            "Cmd+F still surfaces a (degraded) bar"
        );

        // Discriminating oracle: a degraded no-target bar finds nothing
        // even for a query that occurs in the (now-removed) content; a
        // wrongly-bound bar would report matches.
        let mut view = runtime.find_bar_view().unwrap();
        view.set_search_query("o");
        assert_eq!(
            view.match_count_for_test(),
            0,
            "dangling-target FindBar must find zero matches"
        );
        // phase6.7 (11c5d9a61): the compact "0/0" counter replaced the
        // wide "No matches" string; derive it through the same Fluent key
        // (resolves to "\u{2068}0\u{2069}/\u{2068}0\u{2069}" under en-US).
        let expected_zero =
            openapp_i18n::tr!("find-bar-match-counter", current = 0u64, total = 0u64).into_owned();
        assert_eq!(
            view.match_counter_label(),
            expected_zero,
            "dangling-target FindBar reports the compact 0/0 counter"
        );
    });
}
