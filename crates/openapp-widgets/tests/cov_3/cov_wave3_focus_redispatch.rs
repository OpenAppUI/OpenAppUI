//! **Wave-3 coverage — the shared `redispatch_focus_event` helper's two
//! refactor-relocated call sites/branches (authored by Card C commit
//! `b95a77bde`, which EXTRACTED the shared per-event body).**
//!
//! This is COVERAGE, not a bug fix — it drives production lines the IME +
//! adjacent suite happened not to reach, with NO production change. It GREENs
//! on the current committed HEAD.
//!
//! # The two production lines this pins
//!
//! Both live in `crates/openapp-widget/src/runtime.rs`:
//!
//! * **`runtime.rs:16747`** — the loop body
//!   `self.redispatch_focus_event(handle, focus_event);` inside
//!   [`Runtime::drain_and_redispatch_focus_events`], the POST-LAYOUT focus
//!   drain that `WidgetApp::draw` runs AFTER `Runtime::tick`. The queue is
//!   normally emptied by the PRE-layout drain inside `tick`, so this loop
//!   body only runs when THIS frame's `rebuild_tab_ring` (inside the layout
//!   pass) enqueues a fresh `FocusLost` — AFTER the pre-layout drain already
//!   ran. The IME/focus tests reach `redispatch_focus_event` only through the
//!   sibling in-`tick` drain, leaving this call site unmeasured.
//!
//! * **`runtime.rs:16845-16846`** — the find-bar find-target branch
//!   `{ self.find_target_id.set(Some(handle.id())); }`, taken only when a
//!   drained **`FocusGained`** is for a widget the `FindableRegistry` reports
//!   findable. No IME test focuses a findable widget through the drain (they
//!   either omit the Findable registry factory, or use a deliberately
//!   NON-findable field, e.g. `behav_fb4_excluded_field_not_in_findable_registry`).
//!
//! # How ONE test covers BOTH (band-aid-immune observables)
//!
//! A trapping-scope drop is the exact mechanism the landed
//! `seam_p4_8_red_focus_events_redispatched_in_production_frame` witness uses
//! to reach the post-layout drain; it is the canonical production scenario the
//! second drain exists to serve (ARCH §5.3 INV9/INV10), NOT a contrivance.
//!
//! Tree (all inserted via the real production `WidgetArena::insert_dyn` path,
//! which fires `register_findable` + `register_text_model`):
//!   `Column [ text_field_F (findable), spy (non-findable), scope_root ]`
//!
//! 1. **Findable branch (16845-16846)** — programmatically focus the findable
//!    `text_field_F`. Its queued `FocusGained` is drained by the in-`tick`
//!    drain and, because `is_widget_findable(F)` is `true`, sets
//!    `find_target_id`. Observable: `find_target_id_for_test() == Some(F)` —
//!    the REAL per-window cell the runtime's drain writes, read via its
//!    getter, NOT a source string / return value / trace.
//!
//! 2. **Post-layout drain call site (16747)** — move focus to the
//!    non-findable `spy` (a `FocusGained` on a non-findable widget must NOT
//!    clobber `find_target_id` — Pitfall 9 — asserted as a bonus), then push a
//!    TRAPPING focus scope rooted at `scope_root`. The spy is outside that
//!    scope, so THIS frame's `rebuild_tab_ring` (inside the layout pass)
//!    enqueues `FocusLost(spy)` AFTER the pre-layout drain already ran — the
//!    ONLY drain that can re-dispatch it is the post-layout
//!    `drain_and_redispatch_focus_events`, whose loop body IS
//!    `runtime.rs:16747`. Observable: the spy's `Widget::handle` flips a shared
//!    `Cell<bool>` on `FocusLost` — a downstream sink that only trips when the
//!    post-layout drain genuinely re-dispatched the event within the frame
//!    (`focused() == None` is the fixture-sanity guard that the FocusLost was
//!    produced, NOT the gate — it flips inside `rebuild_tab_ring` regardless).
//!
//! Run (named target only — the full `--tests` build is intentionally broken):
//!
//! ```text
//! cargo nextest run -p openapp-widget --test cov_wave3_focus_redispatch
//! ```

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{App, EventResult, UiEvent, WindowId};
use openapp_text::EditHistory;
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetApp, WidgetHandle};
use openapp_widgets::{column, text_field};

// ───────────────────────────────────────────────────────────────────
// Singleton-worker harness — `openapp_signals` is main-thread-affine
// (constructing a `Runtime` calls `assert_main_thread`), so every test
// body routes through ONE dedicated worker thread to keep `cargo test`'s
// parallelism from tripping the assertion. Mirrors the established
// pattern in the sibling focus-pipeline witnesses.
// ───────────────────────────────────────────────────────────────────

use openapp_widgets_testkit::on_main;

// ── MockPainter — `WidgetApp::draw` needs a Painter to run the frame's
//    flush/layout/paint steps. ─────────────────────────────────────

use openapp_paint::test_support::mock::MockPainter;
// ── `Spy` — a focusable NON-findable leaf that records whether its
//    `Widget::handle` was invoked with `FocusLost`. This is the exact
//    downstream sink the post-layout drain must reach when the spy leaves
//    the focus ring during the frame's layout pass. ─────────────────

struct Spy {
    lost: Rc<Cell<bool>>,
}

impl Renderable for Spy {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for Spy {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(
            Size {
                width: 120.0,
                height: 24.0,
            }
            .into(),
        )
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if matches!(event, UiEvent::FocusLost) {
            self.lost.set(true);
            return EventResult::Handled;
        }
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }
}

// ── `ScopeRoot` — a focusable container we push a TRAPPING focus scope
//    onto. Its (empty) subtree becomes the whole tab ring, filtering the
//    focused `spy` out → the layout-produced `FocusLost(spy)`. ────────

struct ScopeRoot;

impl Renderable for ScopeRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for ScopeRoot {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(
            Size {
                width: 120.0,
                height: 24.0,
            }
            .into(),
        )
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }
}

fn find_target(app: &WidgetApp) -> Option<WidgetId> {
    app.runtime(WindowId::MAIN)
        .expect("MAIN runtime must exist")
        .find_target_id_for_test()
}

fn focused_id(app: &WidgetApp) -> Option<WidgetId> {
    app.runtime(WindowId::MAIN)
        .expect("MAIN runtime must exist")
        .focus()
        .focused()
        .map(|h| h.id())
}

/// **Wave-3 coverage: `redispatch_focus_event`'s find-target branch
/// (`runtime.rs:16845-16846`) via a findable `FocusGained`, AND the
/// post-layout drain loop body (`runtime.rs:16747`) via a trapping-scope
/// `FocusLost` — both on the production `WidgetApp::draw` frame path.**
#[test]
fn cov_wave3_findable_focus_gained_sets_target_and_post_layout_drain_redispatches() {
    on_main(|| {
        // Both registry factories: the text-model factory so the inserted
        // `text_field` resolves its model at `register_text_model` time, and
        // the Findable factory so `is_widget_findable(F)` is genuinely `true`
        // (WITHOUT it, the find-target branch is never taken — the reason the
        // IME suite misses 16845-16846).
        openapp_text::install_default_text_model_registry_factory();

        let spy_lost = Rc::new(Cell::new(false));

        let spy_lost_build = Rc::clone(&spy_lost);
        let mut app = WidgetApp::new_once(|| {
            WidgetApp::root(
                column()
                    .child(
                        text_field(EditHistory::new(openapp_text::GapBuffer::from(
                            "hello".to_string(),
                        )))
                        .build(),
                    )
                    .child(Spy {
                        lost: spy_lost_build,
                    })
                    .child(ScopeRoot),
            )
        });

        // Capture the actual registered recipients from the real container's
        // children. Its production layout/ownership path prepares the field;
        // no later mutation of a bare arena-ID list fabricates membership.
        let (id_field, id_spy, id_scope) = {
            let runtime = app.runtime(WindowId::MAIN).expect("MAIN runtime");
            let arena = runtime.arena();
            let mut children = Vec::new();
            arena
                .get(runtime.root().expect("actual column root"))
                .unwrap()
                .children(&mut children);
            assert_eq!(
                children.len(),
                3,
                "field, spy, and trapping scope must all be registered"
            );
            (children[0], children[1], children[2])
        };

        let viewport = Size {
            width: 320.0,
            height: 120.0,
        };
        let mut painter = MockPainter::default();

        // Warm-up frame: populate layout bounds + the tab ring (F, spy,
        // scope_root). No focus events queued yet.
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // Pre-condition: nothing findable has been focused → cell is None.
        assert_eq!(
            find_target(&app),
            None,
            "pre: find_target_id starts None (no findable widget focused yet)"
        );

        // ── (1) FINDABLE BRANCH (runtime.rs:16845-16846) ──────────────────
        // Focus the findable text_field. Its queued FocusGained is drained by
        // the in-`tick` drain; because `is_widget_findable(F)` is true, the
        // find-target branch sets `find_target_id`.
        {
            let runtime = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist");
            runtime
                .focus_mut()
                .focus(WidgetHandle::<dyn Widget>::from_id(id_field));
        }
        app.draw(WindowId::MAIN, &mut painter, viewport);

        assert_eq!(
            focused_id(&app),
            Some(id_field),
            "fixture: the findable text_field holds focus after focusing it"
        );
        assert_eq!(
            find_target(&app),
            Some(id_field),
            "find-target branch (runtime.rs:16845-16846): a FocusGained on a \
             FINDABLE widget, drained + re-dispatched, must set find_target_id \
             to that widget's id"
        );

        // ── (2a) Pitfall-9 bonus: a FocusGained on a NON-findable widget must
        //         NOT clobber find_target_id (the false arm of the same `if`).
        //         Move focus to the spy so the upcoming scope push drops IT.
        {
            let runtime = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist");
            runtime
                .focus_mut()
                .focus(WidgetHandle::<dyn Widget>::from_id(id_spy));
        }
        app.draw(WindowId::MAIN, &mut painter, viewport);

        assert_eq!(
            focused_id(&app),
            Some(id_spy),
            "fixture: the spy holds focus after focusing it"
        );
        assert_eq!(
            find_target(&app),
            Some(id_field),
            "Pitfall 9: a FocusGained on a NON-findable widget must NOT change \
             find_target_id — it stays on the last findable target (the field)"
        );
        assert!(
            !spy_lost.get(),
            "fixture: the spy has not received FocusLost yet"
        );

        // ── (2b) POST-LAYOUT DRAIN CALL SITE (runtime.rs:16747) ───────────
        // Push a TRAPPING focus scope rooted at `scope_root`. `push_scope`
        // enqueues nothing itself; the FocusLost(spy) is produced ONLY when
        // THIS frame's `rebuild_tab_ring` (inside the layout pass) finds the
        // spy outside the now-restricted ring — AFTER the pre-layout drain
        // already ran. So the loop body at runtime.rs:16747 (the post-layout
        // drain) is the only thing that can re-dispatch it this frame.
        {
            let runtime = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime must exist");
            let _scope = runtime.focus_mut().push_scope(id_scope);
        }
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // Fixture sanity (NOT the gate): the layout pass dropped the spy's
        // focus bookkeeping — proof a real FocusLost(spy) was produced inside
        // this frame's layout. This flips synchronously in rebuild_tab_ring
        // regardless of the drain wiring.
        assert_eq!(
            focused_id(&app),
            None,
            "fixture: this frame's rebuild_tab_ring dropped the spy (the \
             trapping scope filtered it out of the ring)"
        );

        // THE gate for 16747: the spy's FocusLost handler ran, which happens
        // only if the post-layout drain (drain_and_redispatch_focus_events →
        // the loop body at runtime.rs:16747) re-dispatched the layout-produced
        // FocusLost within this same frame.
        assert!(
            spy_lost.get(),
            "post-layout drain (runtime.rs:16747): the FocusLost that THIS \
             frame's layout enqueued (spy dropped from the ring by the trapping \
             scope) must be re-dispatched to the spy within the same \
             WidgetApp::draw frame — the spy's Widget::handle sink proves the \
             loop body ran"
        );
    });
}
