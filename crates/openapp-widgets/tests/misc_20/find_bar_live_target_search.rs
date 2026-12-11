//! Design A — live `Findable` resolution behavioral witnesses.
//!
//! These assert OBSERVABLE results of the real Cmd+F path (surface via
//! `dispatch_event(cmd_f)`, then drive resolving ops via
//! `Runtime::find_bar_view`), NOT internal fields — so a band-aid that
//! re-stubs `LiveFindableTarget::with_findable` cannot green them. The
//! bar must re-resolve the live `&dyn Findable` from the arena on each
//! op; before the fix `with_findable` returned `false` and every count
//! was 0.
//!
//! Headline: a bar surfaced via the real Cmd+F dispatcher path must
//! actually search (and replace into) the focused TextField's live
//! model — including reflecting an edit made between Cmd+F and the next
//! query (proving per-call live re-resolution, not a stale snapshot).

use std::sync::Once;

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_text::EditHistory;
use openapp_widget::{FindBarRegion, Runtime};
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
/// [`TextField`] as the root. Returns the runtime + the field's arena id.
fn make_runtime_with_text_field(window_id: WindowId, content: &str) -> (Runtime, WidgetId) {
    install_defaults();
    // Install an en-US translator over this crate's i18n catalog so the
    // "No matches" counter resolves to its English source (mirrors the
    // sibling find_bar test harness).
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

/// Borrow the live TextField back from the arena by downcasting the
/// `&dyn Widget` through the `Any` supertrait (the same upcast path the
/// FindableBridge uses).
fn live_text_field(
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

/// (a) Cmd+F on a live target finds both 'o's in "hello world".
#[test]
fn cmd_f_live_target_finds_two_o() {
    on_main(|| {
        let (mut runtime, id) = make_runtime_with_text_field(wid(101), "hello world");
        runtime.set_find_target_id_for_test(Some(id));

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
            2,
            "live-target Cmd+F bar must find both 'o' in 'hello world'"
        );
    });
}

/// (b) find_next wraps on the live target: 0 -> 1 -> 0.
#[test]
fn find_next_wraps_on_live_target() {
    on_main(|| {
        let (mut runtime, id) = make_runtime_with_text_field(wid(102), "hello world");
        runtime.set_find_target_id_for_test(Some(id));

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
        // Two matches: set_search_query lands on index 0.
        assert_eq!(view.current_match_index_for_test(), Some(0));
        view.find_next();
        assert_eq!(view.current_match_index_for_test(), Some(1));
        view.find_next();
        assert_eq!(
            view.current_match_index_for_test(),
            Some(0),
            "find_next must wrap from the last match back to the first"
        );
    });
}

/// (c) replace_all on the live target writes the model: returns 2 AND
/// the live widget now reads "hell0 w0rld".
#[test]
fn replace_all_on_live_target_writes_the_model() {
    on_main(|| {
        let (mut runtime, id) = make_runtime_with_text_field(wid(103), "hello world");
        runtime.set_find_target_id_for_test(Some(id));

        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        let n = {
            let mut view = runtime.find_bar_view().expect("Cmd+F surfaced a bar");
            view.replace_all("o", "0")
        };
        assert_eq!(n, 2, "replace_all must replace both 'o' occurrences");
        assert_eq!(
            live_text_field(&runtime, id).ax_value_for_test(),
            "hell0 w0rld",
            "replace_all must write the LIVE TextField model"
        );
    });
}

/// (d) highlight is written to the live widget's find_highlight: a
/// query that matches "world" leaves the live field highlighting 6..11.
#[test]
fn highlight_written_to_live_widget_find_highlight() {
    on_main(|| {
        let (mut runtime, id) = make_runtime_with_text_field(wid(104), "hello world");
        runtime.set_find_target_id_for_test(Some(id));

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
            view.set_search_query("world");
        }
        assert_eq!(
            live_text_field(&runtime, id).find_highlight_for_test(),
            Some(6..11),
            "the current match must be highlighted on the LIVE TextField"
        );
    });
}

/// (e) An edit made between Cmd+F and a re-query is reflected — proving
/// per-call live re-resolution, not a stale snapshot.
#[test]
fn live_edit_between_cmd_f_and_set_query_reflects() {
    on_main(|| {
        let (mut runtime, id) = make_runtime_with_text_field(wid(105), "hello world");
        runtime.set_find_target_id_for_test(Some(id));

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
            assert_eq!(view.match_count_for_test(), 2, "two 'o' before the edit");
        }

        // Mutate the LIVE model AFTER the bar was surfaced + queried.
        live_text_field(&runtime, id).append_for_test(" oo");

        // Re-query: the count must reflect the edit (2 + 2 = 4 'o's).
        let mut view = runtime.find_bar_view().expect("bar still surfaced");
        view.set_search_query("o");
        assert_eq!(
            view.match_count_for_test(),
            4,
            "re-query must re-resolve the LIVE model and see the appended 'oo'"
        );
    });
}

/// (f) A target that dangles AFTER Cmd+F (removed from the arena)
/// degrades to zero matches + "No matches" without panicking.
#[test]
fn dangling_target_after_surface_degrades_to_zero() {
    on_main(|| {
        let (mut runtime, id) = make_runtime_with_text_field(wid(106), "hello world");
        runtime.set_find_target_id_for_test(Some(id));

        // Bind a LIVE target via the real Cmd+F path.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(runtime.find_bar_mut().is_some());

        // Now remove the target widget from the arena.
        let removed = runtime.arena_mut().remove(id);
        assert!(
            removed.is_some(),
            "the seeded TextField must be present to remove"
        );

        // Query after the target dangles: re-resolution returns false, so
        // the count is 0 + the compact zero counter (no panic). RE-ANCHORED
        // 2026-07-04: UI-polish round 6 (7b55a9f34) replaced the wide
        // "No matches" string with the compact "0/0" via the SAME
        // `find-bar-match-counter` Fluent key; the expected string is
        // computed through that key (not hardcoded) so bidi isolates and
        // future locale changes track automatically.
        let mut view = runtime.find_bar_view().expect("bar still surfaced");
        view.set_search_query("o");
        assert_eq!(
            view.match_count_for_test(),
            0,
            "a dangling live target degrades to zero matches"
        );
        let expected_zero =
            openapp_i18n::tr!("find-bar-match-counter", current = 0u64, total = 0u64).into_owned();
        assert_eq!(
            view.match_counter_label(),
            expected_zero,
            "a dangling live target reports the compact 0/0 counter"
        );
    });
}

/// Center of a find-bar control `region` on the SURFACED bar, sourced from the
/// LIVE post-conversion popup geometry via the production SSOT — NOT a re-stated
/// mirror of the crate-private layout constants.
///
/// phase6.7 (find-mode-cluster fix): the legacy index-based
/// `find_bar_button_rect_for_test` 5-slot grid is RETIRED (its dead slots 2/3
/// were the broken void + the invisible destructive Replace-All hit zone). The
/// driving coords read the REAL find-mode control geometry the production layout
/// produced: `Runtime::find_bar_region_rect_for_test(region, replace_mode)` runs
/// the bar's own `compute_region_rect(compute_bar_rect(viewport, replace_mode),
/// region, replace_mode)` SSOT against the LIVE root viewport, and we assert it
/// sits INSIDE the live popup `content_bounds`
/// (`find_bar_content_bounds_for_test`) — the bar's committed painted rect — so
/// the click can only land if the bar is really there. A layout drift (re-anchor
/// / re-order / resize the controls) moves this center in lock-step; a stale
/// constant mirror could not (AP#18 layout-drift replay).
fn region_center(runtime: &Runtime, region: FindBarRegion, replace_mode: bool) -> Point {
    let rect: Rect = runtime
        .find_bar_region_rect_for_test(region, replace_mode)
        .expect("surfaced find bar must expose the control region from the live geometry");
    // The region rect must lie within the bar's LIVE committed content-bounds:
    // this ties the click to the geometry the layout ACTUALLY produced (the
    // popup content_bounds), not a re-derived guess.
    let bar = runtime
        .find_bar_content_bounds_for_test()
        .expect("surfaced find bar must have committed content-bounds");
    assert!(
        rect.origin.x >= bar.origin.x
            && rect.origin.y >= bar.origin.y
            && rect.origin.x + rect.size.width <= bar.origin.x + bar.size.width + 0.5
            && rect.origin.y + rect.size.height <= bar.origin.y + bar.size.height + 0.5,
        "{region:?} rect {rect:?} must sit inside the live bar content-bounds {bar:?}"
    );
    Point::new(
        rect.origin.x + rect.size.width * 0.5,
        rect.origin.y + rect.size.height * 0.5,
    )
}

/// (g) A Replace-All BUTTON click runs replace_all against the LIVE
/// model via the runtime's MouseDown -> hit_test_click ->
/// apply_pending_action(arena) drain — the button path's only unique
/// surface over the keyboard path. replace_text defaults to "", so
/// Replace-All deletes each "o": "hello world" -> "hell wrld".
///
/// phase6.7 (find-mode-cluster fix): Replace-All moved OUT of find mode (the
/// former find-mode slot-3 was the invisible destructive hit zone). The button
/// now lives on row 2, so this drives the real production path: open replace mode
/// by clicking the disclosure region, then click the row-2 `ReplaceAllBtn`
/// region — both sourced from the LIVE region SSOT. The behavioral assertion (the
/// live replace-all still happens) is KEPT; only the control clicked changed.
#[test]
fn replace_all_button_click_writes_live_model() {
    on_main(|| {
        let (mut runtime, id) = make_runtime_with_text_field(wid(107), "hello world");
        runtime.set_find_target_id_for_test(Some(id));
        // The bar anchors to the root viewport; lay out wide enough that
        // the 360px bar + its right-side control cluster are hit-testable.
        runtime.layout(Size {
            width: 800.0,
            height: 600.0,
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
            let mut view = runtime.find_bar_view().expect("Cmd+F surfaced a bar");
            view.set_search_query("o");
            assert_eq!(view.match_count_for_test(), 2, "two 'o' before replace");
        }

        // Open replace mode via the DISCLOSURE region click (find-mode geometry),
        // then run a PAINT pass so the taller two-row bar's content-bounds (the
        // inside-click classification rect) are committed — `set_popup_bounds` is
        // refreshed during paint, not layout — before the row-2 click.
        let disc = region_center(&runtime, FindBarRegion::Disclosure, false);
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = disc.x;
            let __w606_input_1 = disc.y;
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
        {
            let mut painter = openapp_paint::test_support::mock::MockPainter::new();
            runtime.paint(&mut painter);
        }

        // Click the row-2 "Replace all" button — coords from the LIVE replace-mode
        // region SSOT, not a constant mirror.
        let c = region_center(&runtime, FindBarRegion::ReplaceAllBtn, true);
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = c.x;
            let __w606_input_1 = c.y;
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
            live_text_field(&runtime, id).ax_value_for_test(),
            "hell wrld",
            "Replace-All BUTTON click must run replace_all against the LIVE \
             model via apply_pending_action (both 'o' deleted)"
        );
    });
}

/// (h) A Next BUTTON click advances the match index on the live target
/// through the same apply_pending_action drain (find_next path).
#[test]
fn next_button_click_advances_match_index_on_live_target() {
    on_main(|| {
        let (mut runtime, id) = make_runtime_with_text_field(wid(108), "hello world");
        runtime.set_find_target_id_for_test(Some(id));
        runtime.layout(Size {
            width: 800.0,
            height: 600.0,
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
            let mut view = runtime.find_bar_view().expect("Cmd+F surfaced a bar");
            view.set_search_query("o");
            assert_eq!(view.current_match_index_for_test(), Some(0));
        }

        // Click the NavNext (›) glyph — coords sourced from the LIVE find-mode
        // region SSOT, not a constant mirror.
        let c = region_center(&runtime, FindBarRegion::NavNext, false);
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = c.x;
            let __w606_input_1 = c.y;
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
            runtime
                .find_bar_view()
                .unwrap()
                .current_match_index_for_test(),
            Some(1),
            "NavNext click must advance the match index via apply_pending_action"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// FB5 — FORWARDING-SEAM GUARD (coverage-shaped; is_red = false).
//
// Phase 6.7 Stage 1/2 converts the find bar from a Runtime-owned
// `Option<Box<dyn FindBarOverlay>>` (runtime.rs:633) into a real
// arena-mounted `Popup<FindBarBody>` (Stage-2 mandate: the field becomes
// `Option<PopupId>`). The __test-support accessors `find_bar_view()`
// (runtime.rs:9334) and `find_bar_mut()` (runtime.rs:9317) must then be
// re-pointed to FORWARD INTO the mounted popup body (look up the find_bar
// PopupId -> arena.get(widget_id) -> downcast to the body) while keeping
// the IDENTICAL method surface + the per-call live arena re-resolution
// (Design A). This guard is the FB5 conversion-gate's executable
// acceptance: it proves the accessor's forwarding actually reaches a body
// that searches the LIVE arena target, NOT a disconnected / empty-arena
// stand-in.
//
// WHY is_red = false (per WORKFLOW_PLANNING_GUIDE "Coverage allowance"):
// the forwarding behavior is ALREADY correct on base c1cdfc0b4 (the view
// forwards into the boxed bar bound to `self.arena`), so a clean
// behavioral RED is infeasible — the gate is that this stays GREEN through
// the FB1-FB3 arena/popup conversion. The other 8 witnesses above are the
// same kind of regression constraint (already GREEN, must survive).
//
// MUTATION THAT FLIPS THIS RED (the band-aid this guard blocks): if a
// future refactor re-points `find_bar_view()` / `find_bar_mut()` to a
// body that is NOT bound to the runtime's live arena — e.g. forwarding
// into a freshly-constructed disconnected `FindBarBody`, or dropping the
// per-call `&arena` thread so resolution runs against an empty arena —
// then `set_search_query("o")` resolves zero matches and BOTH asserts
// below fail. (Equivalently: revert the Stage-2 re-point that threads the
// real arena and replay — AP#18.) The seam is band-aid-immune because it
// asserts the live-model observable (match_count == 2 against the seeded
// "hello world", and a *post-Cmd+F live edit* re-resolving to 4) rather
// than a "view is Some" return-value proxy: a stub view that returns Some
// but forwards into a dead body cannot satisfy it.
//
// DO NOT delete, #[ignore], or weaken this guard. If the conversion
// legitimately changes the accessor's RETURN TYPE, re-point the DRIVING
// (how the view is obtained) but keep the asserted live-model observable
// byte-identical, and document the new body coordinate source
// (popup-resolved widget id) in this banner.
//
// Registry: docs/build/phase6.7-findbar/INDEX.md (card FB5).
// ─────────────────────────────────────────────────────────────────────────

/// FB5 guard: `find_bar_view()` forwards into a body that re-resolves the
/// LIVE arena target on every call — proven by a query reflecting a live
/// edit made AFTER the bar was surfaced (per-call resolution, not a stale
/// snapshot or a disconnected body), while `find_bar_mut()` reports the
/// same surfaced bar. Geometry-independent: no button coordinates here, so
/// it survives the popup-layout conversion verbatim.
#[test]
fn find_bar_view_forwards_into_live_arena_bound_body() {
    on_main(|| {
        let (mut runtime, id) = make_runtime_with_text_field(wid(109), "hello world");
        runtime.set_find_target_id_for_test(Some(id));

        // Surface the bar via the REAL Cmd+F dispatcher path.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });

        // find_bar_mut() must report the surfaced bar (the mutable
        // accessor that Stage 2 re-points alongside find_bar_view()).
        assert!(
            runtime.find_bar_mut().is_some(),
            "find_bar_mut() must resolve the surfaced bar after Cmd+F"
        );

        // The forwarded view must search the LIVE seeded target.
        {
            let mut view = runtime
                .find_bar_view()
                .expect("find_bar_view() must resolve the surfaced bar after Cmd+F");
            view.set_search_query("o");
            assert_eq!(
                view.match_count_for_test(),
                2,
                "find_bar_view() must forward into a body bound to the LIVE \
                 arena target (two 'o' in 'hello world') — a disconnected / \
                 empty-arena body would report 0"
            );
        }

        // Mutate the LIVE model AFTER surfacing, then re-query through a
        // FRESHLY-obtained view: a per-call arena-bound forward sees the
        // edit (4 'o'); a stale snapshot or dead-body forward would not.
        live_text_field(&runtime, id).append_for_test(" oo");
        let mut view = runtime
            .find_bar_view()
            .expect("bar still surfaced for the re-query");
        view.set_search_query("o");
        assert_eq!(
            view.match_count_for_test(),
            4,
            "a re-obtained find_bar_view() must RE-RESOLVE the live arena \
             body and see the appended 'oo' (per-call resolution survives the \
             popup conversion)"
        );
    });
}
