//! **P1.10.4 / SA58 — C2 boundary test:** click during IME composing.
//!
//! **Producer:** [`openapp_platform::UiEvent::ImeComposition`] (preedit
//! arrives at the runtime while TextField A is focused) followed by
//! [`openapp_platform::UiEvent::MouseDown`] at TextField B's centroid
//! BEFORE a corresponding [`openapp_platform::UiEvent::ImeCommit`] is
//! issued by the OS — the canonical "user clicked away mid-compose"
//! shape from macOS-native IME flows.
//!
//! **Consumer:** [`openapp_widget::Runtime::dispatch_event`] — the
//! MouseDown auto-focus arm at `runtime.rs:701-722` moves focus to
//! TextField B; the per-runtime `ImeStateMachine` at
//! `runtime.rs:182` carries the composing state across the focus
//! transition.
//!
//! **Post-condition observable (the contract this test PINS — staff
//! decision 2 in P1.10.4 INDEX).** The preedit MUST be
//! committed-then-focus-shifts: the in-flight preedit text "こん"
//! lands in TextField A's model BEFORE focus moves to TextField B.
//! After the click, TextField A's text content is "こん" (or any
//! initial-prefix + "こん"), and the focused widget is TextField B.
//!
//! # The defect this seam guards against (SA58 / C2 framing)
//!
//! Staff decision 2 (Phase 1.10 INDEX lines 422-427) pins option (a)
//! commit-then-focus as the macOS-native / Qt-parity contract.
//! Option (b) focus-steals-mid-compose silently drops in-flight
//! preedit text whenever a user clicks away — a category of data
//! loss that no existing IME unit test catches because every existing
//! IME test programmatically focuses ONE widget and drives the
//! full Preedit→Commit sequence through it. The post-`phase-1.9-shipped`
//! v0.1 surface MAY exhibit (b) — the per-runtime `ImeStateMachine`
//! does not currently observe MouseDown events as composition-cancel
//! triggers; the MouseDown arm at `runtime.rs:701-722` moves focus
//! without consulting the IME state.
//!
//! **Test-only initial closure (per P1.10.4 INDEX staff decision 2).**
//! This card lands the test asserting (a) as the contract. If v0.1
//! currently diverges (i.e., this test fails), the test is gated
//! `#[ignore]` with a load-bearing rustdoc anticipating a follow-up
//! fixer. Mirrors the pattern P1.9.4 used for the Tab→focus_next
//! seam test (`seam_input_keyboard_tab_cycles_focus.rs` `#[ignore]`'d
//! pending P1.10.0 / SA50).
//!
//! # No-shortcut discipline
//!
//! This test drives ONLY production-path events: MouseDown for the
//! first focus, ImeComposition for the preedit, then MouseDown for
//! the second click. No `Runtime::focus_mut().focus(...)` call. No
//! programmatic `IME state` mutation. The seam under test is the
//! exact production codepath a real user-typing-then-clicking-away
//! flow would traverse.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::{App, ImeState, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_text::EditHistory;
use openapp_widget::WidgetApp;
use openapp_widgets::{row, text_field};

// Note: `Row::child` and `text_field()` are used below — the `Widget`
// trait bound on `Row::child` accepts `TextField<M>` directly without
// boxing because `TextField<M>: Widget + 'static` for any
// `M: TextModel + 'static`.

// ── Singleton-worker harness ────────────────────────────────────────

use openapp_widgets_testkit::on_main;

// ── Null painter ────────────────────────────────────────────────────

use openapp_paint::test_support::mock::MockPainter;
fn widget_centroid(app: &mut WidgetApp, widget_id: openapp_geo::WidgetId) -> Point {
    let runtime = app
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime must exist");
    let rect = runtime
        .bounds_for_test_support()
        .get(widget_id)
        .expect("widget must have post-layout bounds");
    Point::new(
        rect.origin.x + rect.size.width * 0.5,
        rect.origin.y + rect.size.height * 0.5,
    )
}

/// **C2 — click during IME composing pins the commit-then-focus
/// contract.** Click TextField A; begin IME composition; click
/// TextField B without commit. The post-click observable is:
///   1. Field A's model contains the committed preedit ("こん").
///   2. Focus moved to field B.
///
/// **Status (P1.10.4 ship state):** if this test fails on v0.1, it is
/// gated `#[ignore]` per staff decision 2 — the fixer that turns this
/// from RED to GREEN is a follow-up card. The PURPOSE of the test in
/// the v0.1 ship state is to *pin* the macOS-native / Qt-parity
/// contract as the framework intent; a future maker cannot silently
/// keep (b) once this test ships, because the test surface forces a
/// choice (un-`#[ignore]` after fix vs explicit registry-tracked
/// retention of (b) which would be a staff-call).
///
/// The card lines 422-427 lock the test to assertion (a). If a future
/// maker disputes the contract, they must amend the INDEX, STAFF_GUIDE,
/// and this rustdoc — they cannot simply mutate the assertion in this
/// file.
#[test]
fn seam_edge_c2_click_during_ime_composing_commits_then_focuses() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        // Two TextFields side-by-side. Each owns its own EditHistory<openapp_text::GapBuffer>
        // model so post-test we can read field A's text independently.
        let model_a = EditHistory::new(openapp_text::GapBuffer::new());
        let builder_a = text_field(model_a);
        let handle_a = builder_a.handle();
        let field_a = builder_a.build();

        let model_b = EditHistory::new(openapp_text::GapBuffer::new());
        let builder_b = text_field(model_b);
        let handle_b = builder_b.handle();
        let field_b = builder_b.build();

        // Pack them into a Row so they occupy disjoint horizontal regions.
        // phase7.3: the Row (which ADOPTS field_a/field_b as children) must be
        // built INSIDE the `WidgetApp::new` build closure — construction is
        // session-only (ADR §3.1). The two fields are `move`d in; their handles
        // (captured above, pre-build) still resolve the minted WidgetIds.
        let body = move || WidgetApp::root(row().child(field_a).child(field_b));

        let mut app = WidgetApp::new_once(body);
        let viewport = Size {
            width: 640.0,
            height: 80.0,
        };
        let mut painter = MockPainter::default();
        app.draw(WindowId::MAIN, &mut painter, viewport);

        let field_a_id = handle_a
            .widget_id()
            .expect("field A must have a WidgetId after WidgetApp::new");
        let field_b_id = handle_b
            .widget_id()
            .expect("field B must have a WidgetId after WidgetApp::new");

        // Step 1 — Click field A (production-path focus, no programmatic
        // focus call).
        let click_a = widget_centroid(&mut app, field_a_id);
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseDown {
                pos: click_a,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseUp {
                pos: click_a,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );

        // Step 2 — Drive IME preedit "こん" (Japanese hiragana,
        // 6 bytes UTF-8). The state machine transitions Idle→Composing.
        // No corresponding ImeCommit is issued yet.
        let _ = app.on_event(
            WindowId::MAIN,
            &UiEvent::ImeComposition {
                preedit: "こん".into(),
                cursor: Some((0, 6)),
            },
        );

        // Step 3 — Click field B BEFORE the OS commits. This is the
        // canonical "user clicked away mid-compose" shape.
        let click_b = widget_centroid(&mut app, field_b_id);
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseDown {
                pos: click_b,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = app.on_event(
            WindowId::MAIN,
            &openapp_platform::input_recipe::MouseUp {
                pos: click_b,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );

        // Drive a paint pass so any post-event flush completes.
        app.draw(WindowId::MAIN, &mut painter, viewport);

        // LOAD-BEARING (verifier Phase 4/15 fix): the runtime.ime_state() assertion
        // distinguishes option (a) commit-then-focus from option (b) focus-steals-
        // mid-compose. v0.1 exhibits option (b) — the PreeditChanged arm at
        // runtime.rs:819-862 writes preedit via ime_set_composition but the
        // MouseDown arm does NOT reset the IME state machine, so ImeState stays
        // Composing across MouseDown to a different field. Under option (a) — the
        // macOS-native contract this card pins — the MouseDown arm would commit
        // and reset to Idle. This assertion fails under v0.1 (option b), so the
        // #[ignore]'d test will fail-loud if accidentally un-ignored before the
        // production fix lands (Phase 3 IME-reset-on-MouseDown wiring per SA50
        // deferral-closure pattern).
        let runtime = app
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime must exist");
        assert_eq!(
            runtime.ime_state(),
            ImeState::Idle,
            "C2 BINDING: post-click, IME state must be Idle (option (a) commit-then-focus). \
             Under v0.1's option (b), preedit stays Composing across MouseDown to a different field."
        );

        // Post-condition 1: field A contains the committed preedit
        // text. Pre-fixer v0.1 exhibits (b) — the preedit is dropped
        // and field A stays empty.
        assert_eq!(
            handle_a.text(),
            "こん",
            "C2 commit-then-focus contract: field A's model MUST \
             contain the committed preedit (\"こん\") after the user \
             clicks away mid-compose. Staff decision 2 pins this as \
             macOS-native / Qt-parity behavior. Got field A text = \
             {:?}; v0.1 may currently exhibit focus-steals-mid-compose \
             (option b) which drops the in-flight preedit.",
            handle_a.text()
        );

        // Post-condition 2: focus moved to field B (the second click
        // produced a focus transition).
        let runtime = app
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime must exist");
        let focused = runtime.focus().focused().map(|h| h.id());
        assert_eq!(
            focused,
            Some(field_b_id),
            "C2 commit-then-focus contract: focus MUST move to field B \
             after the second click. Got focused = {focused:?}, \
             expected = {field_b_id:?}."
        );

        // Post-condition 3: field B stays empty (the preedit did NOT
        // route to B — only the commit-then-focus contract is asserted,
        // not a commit-routing-to-the-new-focus contract).
        assert_eq!(
            handle_b.text(),
            "",
            "C2: field B must stay empty after the click — only \
             field A receives the committed preedit; the click \
             itself does not type into B. Got field B text = {:?}.",
            handle_b.text()
        );
    });
}
