//! **Phase 4.3 TC.0b — `trybuild` future-API RED `pass` case: PER-WINDOW
//! `ThemeIntent` INDEPENDENCE.**
//!
//! INTENTIONAL RED on disk now (compile-RED). This file references the
//! §8.5 target API name `ThemeIntent` (with its three variants
//! `FollowSystem` / `Explicit(Signal<Theme>)` / `Disabled`) — a Rust type
//! that **does NOT yet exist** (it lands in `openapp-widget` at **TC.1a**;
//! ARCHITECTURE.md §8.5 "Window scope — theme intent is PER-WINDOW, not
//! per-process"). Because the type is missing, this `pass` case **fails to
//! compile today**, so `trybuild` reports it as a failure and the harness
//! `#[test]` (`tests/ui_p4_3_tc0b_future_api_red.rs`) is **RED** — the
//! intended state.
//!
//! **It greens ONLY at TC.1a, and ONLY if the behavior is correct.**
//! `trybuild` `pass` cases are compiled AND RUN as isolated subprocesses
//! with their `assert!`s live, so this case does not green merely because
//! the `ThemeIntent` symbol appears — it greens only when TC.1a's
//! per-window intent map makes the two windows resolve **independent**
//! theme intent (the per-window differential below). If TC.1a lands the
//! type but keeps the process-global behavior (both windows themed-or-
//! silenced together), the runtime `assert!` fails and this case stays RED.
//! That is the "red-until-implemented-CORRECTLY" contract (D4).
//!
//! DO NOT make this compile by adding a stub `ThemeIntent` — TC.0b's scope
//! boundary forbids any production type. It MUST stay compile-RED until
//! TC.1a lands the real per-window intent map. DO NOT `#[ignore]` the
//! harness or delete this file: it is a TRACKED intentional RED.
//! Registry: docs/compaction_temp.md § "Intentional RED diagnostics on main".
//!
//! # The behavior this pins (D1 — per-window `ThemeIntent`)
//!
//! §8.5 (TC.0a amendment): "A process's windows carry **independent** theme
//! intent — there is NO process-global 'the app's theme'. … Two windows of
//! the same process may legitimately resolve to different theme states."
//! Today (`app.rs` process-global `theme_signal` / `theme_explicitly_disabled`)
//! this is **impossible to express**: a single `.no_theme()` opt-out is a
//! process-wide kill switch and a single `.theme(sig)` themes every window;
//! there is no `window_id → ThemeIntent` map. The two-window differential
//! below — window A resolves a THEMED intent (a live theme subscription)
//! while window B resolves `ThemeIntent::Disabled` (no subscription, runtime
//! at `root_default`) IN THE SAME PROCESS — can only hold once TC.1a exists.
//!
//! # AP#18 revert-replay arm (armed at TC.1a)
//!
//! Once TC.1a lands the per-window resolution in `window_created`, reverting
//! that read (collapsing back to the process-global field) drives the
//! two-window differential below back to RED: both windows would again share
//! one intent, so either A loses its subscription or B gains one, tripping an
//! `assert!`. The assertion is the **two-window differential**, not a single
//! window's palette proxy (the Entry 2 §D2.5 overclaim antidote).

#![forbid(unsafe_code)]

use openapp_geo::{Size, WidgetId};
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig, WindowId};
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{
    PaintCtx,
    Renderable,
    // FUTURE API (TC.1a) — does NOT exist yet; this import is what makes the
    // case compile-RED today. `ThemeIntent` is the D1 per-window intent enum
    // named in ARCHITECTURE.md §8.5; it lands in `openapp-widget` at TC.1a.
    ThemeIntent,
    Widget,
    WidgetApp,
};

// ── Singleton main-thread worker (P1.1 thread-affinity pattern). ────────
// `WidgetApp::new` constructs a `Runtime` which asserts main-thread; the
// singleton-worker pattern keeps each call on the static-allocating thread.
// Mirrors `seam_no_theme_keeps_runtime_at_root_default.rs`.

use openapp_test_worker::on_main;

// ── Stub widget (canonical no-children, no-signal shape). ────────────────
struct StubWidget;

impl Renderable for StubWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for StubWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.0,
            height: 100.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "StubWidget"
    }
}

/// Card `w5-58`: this was a trybuild compile-PASS fixture (a nested cargo
/// build per loop). It compiles with this family target and runs in-process,
/// so "it compiles and runs" is true by construction.
#[test]
fn p4_3_tc0b_per_window_theme_intent_independence_compiles_and_runs() {
    on_main(|| {
        // ── The FUTURE-API touch that makes this compile-RED today. ──────
        //
        // Name all three `ThemeIntent` variants (the D1 contract, §8.5).
        // Today `ThemeIntent` is not a type, so these lines fail to compile
        // — which is the whole point of the RED. They are NOT dead once the
        // type lands: window A is built to resolve a THEMED intent and
        // window B to resolve `Disabled`, and we assert they resolve
        // INDEPENDENTLY (the per-window differential D1 guarantees).
        // `Explicit` carries a `ReadSignal<Theme>`: the window SUBSCRIBES to
        // the theme, it does not own it. `Signal::read_only()` is the sanctioned
        // narrowing — the caller keeps the write privilege on `themed_signal`.
        let themed_signal: Signal<Theme> = Signal::new(Theme::dark());
        let intent_a: ThemeIntent = ThemeIntent::Explicit(themed_signal.read_only());
        let intent_b: ThemeIntent = ThemeIntent::Disabled;
        // `FollowSystem` is the default intent — name it so the case pins the
        // full three-variant enum shape §8.5 specifies (not just two arms).
        let _intent_default: ThemeIntent = ThemeIntent::FollowSystem;

        // ── ONE app, TWO windows, INDEPENDENT per-window intent. ─────────
        //
        // The whole point of D1 is the `window_id → ThemeIntent` MAP: two
        // windows of the SAME process carry independent intent. So we build
        // a SINGLE `WidgetApp` and assign per-window intent through the
        // future per-window-intent builder `.window_theme_intent(id, intent)`
        // — another TC.1a future API (it does not exist today; it is part of
        // what makes this case compile-RED). Window A gets `Explicit`
        // (themed); window B gets `Disabled` (no-theme) — in ONE app, the
        // shape today's process-global model cannot express.
        let body = || WidgetApp::root(StubWidget);
        let id_a = WindowId::MAIN;
        let id_b = WindowId::from_raw(std::num::NonZeroU64::new(0xB).unwrap());
        let mut app = WidgetApp::new(body)
            .window_theme_intent(id_a, intent_a)
            .window_theme_intent(id_b, intent_b);

        // Create both windows from the ONE app.
        let cfg_a = WindowConfig::default().title("window-a-themed");
        let handle_a = empty_window_handle_for_test_support(id_a);
        app.window_created(id_a, &cfg_a, &handle_a);

        let cfg_b = WindowConfig::default().title("window-b-no-theme");
        let handle_b = empty_window_handle_for_test_support(id_b);
        app.window_created(id_b, &cfg_b, &handle_b);

        // ── Per-window RESOLVED intent is independent (the D1 map). ──────
        //
        // `App::theme_intent(window_id) -> ThemeIntent` (future accessor,
        // TC.1a) reads back each window's resolved intent. A resolves to
        // Explicit, B resolves to Disabled — in the SAME app. This is the
        // direct read of the per-window map; today no such map exists.
        let resolved_a: ThemeIntent = app.theme_intent(id_a);
        let resolved_b: ThemeIntent = app.theme_intent(id_b);
        assert!(
            matches!(resolved_a, ThemeIntent::Explicit(_)),
            "PER-WINDOW INDEPENDENCE: window A's RESOLVED intent must be \
             Explicit — the per-window map (TC.1a) must keep A's intent \
             distinct from B's."
        );
        assert!(
            matches!(resolved_b, ThemeIntent::Disabled),
            "PER-WINDOW INDEPENDENCE: window B's RESOLVED intent must be \
             Disabled — in the SAME app where A is Explicit. RED until TC.1a: \
             today there is no `window_id → ThemeIntent` map, so a window \
             cannot carry Disabled while a sibling in the same app carries \
             Explicit."
        );

        // ── THE OBSERVABLE PER-WINDOW DIFFERENTIAL (D1). ─────────────────
        //
        // The resolved intents must also produce the observable runtime
        // differential: A themed (subscription installed), B not — assertable
        // on the stable `has_theme_subscription()` accessor that survives
        // TC.1a unchanged. This greens at TC.1a ONLY if the per-window map
        // resolves the two windows independently; it stays RED if TC.1a keeps
        // the process-global collapse (both themed or both silenced).
        let rt_a = app
            .runtime(id_a)
            .expect("window A runtime allocated by window_created");
        let rt_b = app
            .runtime(id_b)
            .expect("window B runtime allocated by window_created");
        assert!(
            rt_a.has_theme_subscription(),
            "PER-WINDOW INDEPENDENCE: window A (ThemeIntent::Explicit) MUST \
             resolve to a themed runtime (theme subscription installed)."
        );
        assert!(
            !rt_b.has_theme_subscription(),
            "PER-WINDOW INDEPENDENCE: window B (ThemeIntent::Disabled) MUST \
             resolve to an UN-themed runtime (no theme subscription) — in the \
             SAME app where window A is themed. AP#18 revert-replay: collapse \
             the per-window resolution back to the process-global field → the \
             two intents merge → RED."
        );

        // Defensive: the differential is a REAL difference between two windows
        // of one app (A themed, B not), not a single window's self-comparison
        // or a process-global palette proxy (Entry 2 §D2.5 antidote).
        assert_ne!(
            rt_a.has_theme_subscription(),
            rt_b.has_theme_subscription(),
            "the per-window differential MUST be a real difference between two \
             windows of the SAME app (A themed, B not)."
        );
    });
}
