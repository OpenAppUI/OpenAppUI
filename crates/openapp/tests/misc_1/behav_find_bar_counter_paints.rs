//! **FindBar match-counter repaint-wake witness — a Cmd+G / Cmd+Shift+G
//! nav flip must WAKE the window to re-render the "N of M" counter under
//! engaged partial repaint.**
//!
//! # The bug this pins (confirmed finding, adversarially verified)
//!
//! `FindBar::match_counter_label` (find_bar.rs, called from the overlay
//! `paint` body's `(c) Match counter` block) read the counter's two inputs
//! with NON-tracking reads: `self.matches.peek()` and
//! `self.current_index.peek()`. The overlay paint pass brackets the body
//! with `push_widget_tracking(body_id, PaintOnly)` (runtime.rs) so a
//! tracking `.get()` WOULD subscribe the paint to those signals — but
//! `.peek()` subscribes to nothing.
//!
//! The primary write path is PURE NAVIGATION: `find_next` / `find_previous`
//! (driven by the real Cmd+G / Cmd+Shift+G runtime intercepts, and the
//! NavNext / NavPrev click drain) do `current_index.set(Some(..))` then
//! `highlight_current`, which writes only RefCells on the target document.
//! With no paint subscription on `current_index`, a nav flip marks ZERO
//! widgets dirty and records NO subscribed-signal write for the window —
//! so `App::window_needs_redraw(MAIN)` reports `false`. In the real winit
//! event loop that means the window is NOT woken, NO frame is produced, and
//! the painted counter stays STALE ("1/3" while the index is now 1) until
//! some unrelated event happens to wake a frame.
//!
//! The sibling reactive read is already in the same paint body: the bar
//! reads `self.replace_mode.get()` (a tracking `.get()`) at the top of
//! `paint` so a `toggle_replace_mode` flip wakes the window. The fix reads
//! `current_index` (and `matches`) the same tracking way — restoring the
//! wake edge for the nav path.
//!
//! # Why the observable is the WAKE decision, not a raw pixel diff
//!
//! The find bar is an arena-mounted `Popup<FindBarBody>` painted through
//! the runtime's OVERLAY pass, which restores the per-frame damage
//! multi-clip and paints every overlay UNCLIPPED with `damage_rect = None`
//! (runtime.rs: "overlays always fully repaint, never gated on the
//! per-frame tree damage sliver"). So on ANY frame that is actually
//! produced, the bar re-inks the whole counter regardless of the
//! subscription. The stale-counter defect therefore does NOT manifest as
//! stale pixels on a frame that runs — it manifests as NO FRAME BEING
//! WOKEN: `window_needs_redraw` stays `false` after the nav-only setter, so
//! the real event loop never schedules the repaint. That wake predicate
//! (`App::window_needs_redraw`, the exact gate winit's `Soon` fan-out
//! consults) is the load-bearing, band-aid-immune observable: the ONLY way
//! to flip it `true` after a setter that dirties no widget is a genuine
//! paint subscription on `current_index`. (A headless `tick()` force-paints
//! every call and would mask the pixel symptom — see the corroborating
//! pixel arm below, which stays green both ways and only documents that a
//! woken frame renders "2/3".)
//!
//! # The witness
//!
//! Mount a findable multi-match document (a `TextField` whose content has
//! three `a`s) at the window BOTTOM, surface the bar via the real Cmd+F
//! path, and set a query that resolves 3 matches (counter reads "1/3").
//! Then dispatch the real Cmd+G intercept (find_next → index 1) and assert
//! `App::window_needs_redraw(MAIN)` is `true` — RED at baseline (`false`:
//! the nav flip woke nothing). Then Cmd+Shift+G (find_previous → index 0)
//! and assert the wake fires again. Each nav step's forced-frame pixel
//! snapshot corroborates that the counter text really tracks the index.
//!
//! Pre-fix: the `.peek()` reads subscribe to nothing, the nav flip records
//! no subscribed-signal write, `window_needs_redraw` stays `false`, and the
//! `assert!(needs_redraw ...)` fires.

#![forbid(unsafe_code)]

use std::sync::Once;

use openapp::{column, spacer_of, text_field, EditHistory, WidgetApp, WidgetId, WindowId};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{Key, Modifiers, Point};
use openapp_widget::FindBarRegion;

use openapp_test_worker::on_main;

/// Install the framework default factories (text-model + findable
/// registries) plus an en-US translator over the widgets crate's i18n
/// catalog. WITHOUT the translator the `find-bar-match-counter` Fluent key
/// paints as the raw KEY string in every state, so the corroborating pixel
/// arm would be vacuous; the en-US catalog resolves it to `{ $current }/{
/// $total }` — "1/3" vs "2/3". Mirrors the sibling find_bar test harnesses.
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp::install_default_factories();
        let i18n_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("openapp-widgets")
            .join("i18n");
        openapp_i18n::install_translator(std::rc::Rc::new(
            openapp_i18n::FluentTranslator::from_roots(&[openapp_geo::Locale::EN_US], &[i18n_dir])
                .expect("en-US FluentTranslator over crates/openapp-widgets/i18n"),
        ));
    });
}

/// Snapshot every logical pixel inside `rect` as a flat RGBA vector.
fn region_snapshot(harness: &mut HeadlessHarness<WidgetApp>, rect: openapp::Rect) -> Vec<[u8; 4]> {
    let mut out = Vec::new();
    let x0 = rect.origin.x;
    let y0 = rect.origin.y;
    let x1 = rect.origin.x + rect.size.width;
    let y1 = rect.origin.y + rect.size.height;
    let mut y = y0;
    while y < y1 {
        let mut x = x0;
        while x < x1 {
            out.push(harness.pixel_at_logical(x, y));
            x += 1.0;
        }
        y += 1.0;
    }
    out
}

/// The LIVE absolute rect of the `Counter` region on the surfaced bar,
/// sourced from the bar's own production geometry SSOT
/// (`find_bar_region_rect_for_test`) — band-aid-immune to a re-anchor.
fn counter_rect(harness: &HeadlessHarness<WidgetApp>) -> openapp::Rect {
    harness
        .app()
        .inner()
        .runtime(WindowId::MAIN)
        .and_then(|rt| rt.find_bar_region_rect_for_test(FindBarRegion::Counter, false))
        .expect("surfaced find bar must expose the Counter region from live geometry")
}

/// Read the current match index off the surfaced bar.
fn match_index(harness: &mut HeadlessHarness<WidgetApp>) -> Option<usize> {
    harness
        .app_mut()
        .inner_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("runtime for MAIN")
        .find_bar_view()
        .expect("bar still surfaced")
        .current_match_index_for_test()
}

// SEAM-TEST-TAXONOMY: cell=D8×L8; kind=bug-regression-repaint-wake-witness; mechanism=a Cmd+G/Cmd+Shift+G find_next/find_previous nav flip must WAKE the window (App::window_needs_redraw) so the FindBar match counter re-renders under engaged partial repaint — the paint-body current_index/matches reads must be tracking .get()s so the nav-only setter (which dirties no widget) records a subscribed-signal write; the corroborating pixel arm confirms a woken frame renders the advanced counter
#[test]
fn cmd_g_nav_flip_wakes_the_window_to_repaint_the_counter() {
    on_main(|| {
        install_defaults();

        // A findable document with THREE `a`s → a 3-match query, pushed to
        // the window BOTTOM by a tall leading spacer (a `column` stacks
        // top-down). Placement keeps the document + its find-highlight
        // damage clear of the top-anchored bar (the bar always self-anchors
        // top-right at y∈[12,48]); this is defensive tidiness — the
        // load-bearing observable here is the WAKE predicate, which is
        // independent of the document's on-screen position.
        let doc_model = EditHistory::new(openapp::GapBuffer::from("a a a".to_string()));
        let doc = text_field(doc_model).build();

        let body = || WidgetApp::root(column().child(spacer_of(500.0)).child(doc));
        let app = WidgetApp::new_once(body);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        assert!(
            harness.partial_repaint_engaged(),
            "fixture guard: this witness adjudicates the ENGAGED partial-repaint path"
        );

        // Focus the document field so Cmd+F binds it as the find target.
        // The field sits near the window bottom (after the 500px spacer).
        let _ = harness.click_at(Point::new(20.0, 512.0));
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let doc_target: Option<WidgetId> = harness
            .app()
            .inner()
            .runtime(WindowId::MAIN)
            .and_then(|rt| rt.find_target_id_for_test());
        assert!(
            doc_target.is_some(),
            "fixture guard: clicking the document field must record it as the \
             Cmd+F find target; got None (the field is not focusable / not \
             Findable at this coord)"
        );

        // Surface the bar via the real Cmd+F path, then set a 3-match query
        // through the live view (deterministic count; index lands on 0).
        let _ = harness.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        {
            let rt = harness
                .app_mut()
                .inner_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("runtime for MAIN");
            let mut view = rt.find_bar_view().expect("Cmd+F surfaced a bar");
            view.set_search_query("a");
            assert_eq!(
                view.match_count_for_test(),
                3,
                "fixture guard: the query 'a' must resolve 3 matches in 'a a a'"
            );
            assert_eq!(
                view.current_match_index_for_test(),
                Some(0),
                "fixture guard: set_search_query lands on match index 0 (counter '1/3')"
            );
        }
        // Pump to a clean steady state: this frame consumes the query-change
        // wake and clears the dirty bits, so the NEXT wake we observe is
        // attributable solely to the Cmd+G nav flip below.
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert!(
            !openapp_platform::App::window_needs_redraw(harness.app(), WindowId::MAIN),
            "fixture guard: after the query settles the window must be IDLE (no \
             pending redraw) so the post-Cmd+G wake is attributable to the nav flip"
        );

        let counter = counter_rect(&harness);
        let bg = harness.pixel_at_logical(
            counter.origin.x + counter.size.width * 0.5,
            counter.origin.y - 2.0,
        );
        let counter_one = region_snapshot(&mut harness, counter);
        assert!(
            counter_one.iter().any(|p| *p != bg),
            "fixture guard: the '1/3' counter must ink SOME pixels into the Counter \
             region {counter:?}; got a uniform region (probe misplaced / counter unpainted)"
        );

        // ── Cmd+G: find_next → index 1 ──────────────────────────────────
        // The REAL intercept advances the index. The DISCRIMINATING
        // observable: the nav-only setter must WAKE the window. Pre-fix the
        // `.peek()` read subscribed nothing, so `current_index.set(Some(1))`
        // records no subscribed-signal write, `window_needs_redraw` stays
        // `false`, the real event loop never repaints, and the counter is
        // stuck at "1/3".
        let _ = harness.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("g".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            match_index(&mut harness),
            Some(1),
            "fixture guard: Cmd+G find_next must advance the match index to 1"
        );
        assert!(
            openapp_platform::App::window_needs_redraw(harness.app(), WindowId::MAIN),
            "Cmd+G (find_next) must WAKE the window: the nav flip \
             `current_index.set(Some(1))` must record a redraw for MAIN. If false, \
             the paint body read current_index with a non-tracking .peek() — the \
             nav setter (which dirties no widget) established no reactive edge, so \
             `window_needs_redraw` stays false, the real event loop never repaints, \
             and the '1/3' counter is STALE while the index is 1."
        );
        // Corroboration (green both ways): a woken frame renders "2/3".
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let counter_two = region_snapshot(&mut harness, counter);
        assert_ne!(
            counter_two, counter_one,
            "corroboration: once woken, the repainted counter must read '2/3' — the \
             ink must differ from the '1/3' snapshot"
        );

        // ── Cmd+Shift+G: find_previous → index 0 ────────────────────────
        // Settle first so the next wake is attributable to this nav flip.
        // V2: two ticks — the frame after the woken "2/3" repaint still
        // carries the signals-v2 deferred graveyard drain (last-handle
        // reclaim runs at flush end), so idleness lands one frame later
        // than under v1. The discriminating wake assertions are untouched.
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert!(
            !openapp_platform::App::window_needs_redraw(harness.app(), WindowId::MAIN),
            "fixture guard: window must be idle before the Cmd+Shift+G nav flip"
        );
        let _ = harness.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("g".to_string()),
                modifiers: Modifiers::NONE
                    .with_cmd(true)
                    .with_accelerator(true)
                    .with_shift(true),
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            match_index(&mut harness),
            Some(0),
            "fixture guard: Cmd+Shift+G find_previous must return the index to 0"
        );
        assert!(
            openapp_platform::App::window_needs_redraw(harness.app(), WindowId::MAIN),
            "Cmd+Shift+G (find_previous) must WAKE the window: the reverse nav flip \
             `current_index.set(Some(0))` must also record a redraw for MAIN (the \
             wake edge must fire on EVERY nav flip, not once)."
        );
        // Corroboration: the woken frame restores "1/3".
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let counter_restored = region_snapshot(&mut harness, counter);
        assert_eq!(
            counter_restored, counter_one,
            "corroboration: find_previous back to index 0 must repaint the counter \
             to the original '1/3' ink"
        );
    });
}
