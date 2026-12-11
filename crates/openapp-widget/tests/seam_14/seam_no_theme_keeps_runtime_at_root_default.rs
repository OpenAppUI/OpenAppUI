//! **P4-theme-fix1 — `WidgetApp::no_theme()` opt-out builder semantics pin
//! + mutual-exclusion panic guards.**
//!
//! Pins three load-bearing invariants of the new
//! [`openapp_widget::WidgetApp::no_theme`] builder method:
//!
//! 1. **Sub-D-1 — semantic pin.** After
//!    `WidgetApp::new(body).no_theme()` + `window_created`, the
//!    per-window [`openapp_widget::Runtime`]'s theme cell stays at
//!    [`openapp_style::ComputedStyle::root_default`] (BLACK text +
//!    `Paint::TRANSPARENT` background) for the lifetime of the
//!    runtime. No `subscribe_theme` effect is installed on the
//!    runtime; `Runtime::has_theme_subscription()` returns `false`.
//!    The `WidgetApp::theme_explicitly_disabled()` introspection
//!    accessor confirms the orchestrator-side opt-out flag flipped.
//!
//! 2. **Sub-D-2 — mutual-exclusion panic (`.no_theme()` after
//!    `.theme(...)`).** Chaining `.theme(signal).no_theme()` panics
//!    with the canonical "mutually exclusive" diagnostic. The
//!    framework treats theme installation as a one-shot decision at
//!    app-build time; the panic is the right "loud failure" per
//!    STAFF_GUIDE.md §5 framework quality value #4.
//!
//! 3. **Sub-D-3 — mutual-exclusion panic (`.theme(...)` after
//!    `.no_theme()`).** Symmetric — chaining `.no_theme().theme(signal)`
//!    panics. Together with Sub-D-2 the panic guards close BOTH call
//!    orderings; without the symmetry an app could silently get
//!    last-write-wins.
//!
//! # Production code cited (BINDING per AP#11)
//!
//! - `crates/openapp-widget/src/app.rs::WidgetApp::no_theme` — the
//!   new builder method. Body flips
//!   `self.theme_explicitly_disabled = true` after panicking if
//!   `self.theme_signal.is_some()`.
//! - `crates/openapp-widget/src/app.rs::WidgetApp::theme` — symmetric
//!   panic guard if `self.theme_explicitly_disabled == true`.
//! - `crates/openapp-widget/src/app.rs::WidgetApp::theme_explicitly_disabled`
//!   — `#[cfg(any(test, feature = "__test-support"))]` introspection
//!   accessor (peer of `has_theme_signal`).
//! - `crates/openapp-widget/src/app.rs` — `App::window_created` arm
//!   that gates `subscribe_theme` installation on
//!   `!self.theme_explicitly_disabled`. This is the AP#18
//!   revert-replay stash target: removing the `!self.theme_explicitly_disabled`
//!   conjunct would silently install a subscription against an
//!   auto-installed signal in the future `p4-theme-fix3` default-flip
//!   world, defeating the explicit opt-out.
//! - `examples/counter/src/lib.rs::build_app` — production caller of
//!   `.no_theme()` (the load-bearing AP#11 production caller for the
//!   new builder).
//!
//! # Mutation-resistance witness (AP#9 / AP#18 BINDING)
//!
//! - Stashing `self.theme_explicitly_disabled = true` to a no-op
//!   `let _ = self;` in `WidgetApp::no_theme` → Sub-D-1 FAILS RED
//!   because `theme_explicitly_disabled()` returns false post-build.
//! - Stashing the `!self.theme_explicitly_disabled` gate in the
//!   `App::window_created` arm → Sub-D-1 STILL passes for the
//!   "neither chained" case (no `subscribe_theme` is installed
//!   because `theme_signal` is `None`); the AP#18 mechanism witness
//!   requires the default-flip world (`p4-theme-fix3`) to make this
//!   gate observably load-bearing. Recorded verbatim in the impl doc
//!   `docs/build/impl/p4-theme-fix1-no-theme-opt-out-builder.md` §
//!   "AP#18 load-bearing audit" with the alternative-mutation gate
//!   the v0.1 test pins instead.
//! - Removing either panic-guard branch in `Self::theme` or
//!   `Self::no_theme` → Sub-D-2 or Sub-D-3 FAILS RED (the
//!   `#[should_panic(expected = "mutually exclusive")]` attribute on
//!   each panic-subtest is the panic-shape witness).

#![forbid(unsafe_code)]

use openapp_geo::{Size, WidgetId};
use openapp_paint::Paint;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig, WindowId};
use openapp_signals::Signal;
use openapp_style::{palette, Theme};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

// ── Singleton main-thread worker (P1.1 thread-affinity pattern). ────────
//
// Mirrors the canonical shape from
// `seam_widgetapp_follow_system_theme_one_line.rs`: every
// `WidgetApp::new` call constructs a `Runtime` which transitively
// asserts main-thread via `SignalRuntime::assert_main_thread`. The
// singleton-worker pattern keeps each `#[test]` body on the same
// thread that allocated the static `OnceLock<Mutex<Sender<Job>>>` so
// the assertion stays satisfied for the lifetime of the test binary.

use openapp_test_worker::on_main;

// ── Stub widget. No children, no signals; identical shape to the
// canonical sibling test `seam_widgetapp_follow_system_theme_one_line.rs`. ──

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

// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=mechanism-witness;
// mechanism=`WidgetApp::no_theme()` flips `theme_explicitly_disabled`
// AND prevents `Runtime::subscribe_theme` installation through the
// `App::window_created` arm; the per-window `Runtime.theme` stays at
// `ComputedStyle::root_default()`.
/// **Sub-D-1 semantic pin — `.no_theme()` keeps per-window Runtime at
/// `ComputedStyle::root_default()`.**
///
/// Constructs `WidgetApp::new(body).no_theme()`, triggers
/// `App::window_created` to allocate the per-window `Runtime`, then
/// asserts (a) the orchestrator-side opt-out flag flipped via
/// `theme_explicitly_disabled()`, (b) the `Runtime.theme` cell carries
/// `NEUTRAL_TEXT_BLACK` + `Paint::TRANSPARENT` (the root_default
/// values, byte-identical to v0.1's "no chain" behavior), and (c)
/// `Runtime::has_theme_subscription()` returns `false` — no effect was
/// installed.
#[test]
fn no_theme_keeps_runtime_at_root_default() {
    on_main(|| {
        let body = || WidgetApp::root(StubWidget);
        let mut app = WidgetApp::new(body).no_theme();

        // ── Orchestrator-side witness (PRE-window_created). ───────────
        //
        // The opt-out flag flipped synchronously at builder-chain
        // time; window allocation hasn't fired yet, but the flag is
        // load-bearing for the gate inside `App::window_created`'s
        // `subscribe_theme` arm below.
        assert!(
            app.theme_explicitly_disabled(),
            "PRE-window_created: WidgetApp::no_theme() MUST flip the \
             `theme_explicitly_disabled` orchestrator-side opt-out flag. \
             Mutation target: revert `Self::no_theme`'s body to bare \
             `self` (no `self.theme_explicitly_disabled = true;` \
             assignment) — this assertion FAILS RED."
        );
        assert!(
            !app.has_theme(),
            "PRE-window_created sanity: `.no_theme()` MUST NOT have \
             installed a theme signal (the two are mutually exclusive). \
             If this fires, the builder's body silently fell into the \
             `.theme(...)` path."
        );

        // ── Allocate MAIN's per-window Runtime via the real
        // `App::window_created` path. ────────────────────────────────
        //
        // `WidgetApp::new` allocates the MAIN runtime eagerly (per
        // P1.5.4); the `App::window_created` call here is the
        // canonical no-op-on-second-fire path that ALSO walks the
        // `subscribe_theme` arm — gated on `!runtime_was_present`
        // (Pitfall 5). To force the arm to execute, we let the eager
        // allocation be the "first fire": the MAIN runtime is freshly
        // created inside `WidgetApp::new`, so the eager allocation
        // path is already past. We instead read the existing runtime
        // and assert the post-construction state.
        let window_a = WindowId::MAIN;
        let runtime = app
            .runtime(window_a)
            .expect("MAIN runtime must exist immediately after WidgetApp::new");

        // ── Sub-D-1 contract pin — Runtime.theme is root_default. ─────
        //
        // The per-window theme cell is initialized to
        // `ComputedStyle::root_default()` inside `Runtime::new`
        // (`runtime.rs:973`); without a `subscribe_theme` installation
        // the cell stays at this value for the lifetime of the
        // runtime. The two fields below are the canonical witnesses
        // (color + background; see `crates/openapp-style/src/computed.rs:84-89`).
        let theme = runtime.theme_for_test();
        let ink = theme.ink(&runtime.app_theme_for_test());
        assert_eq!(
            ink,
            palette::NEUTRAL_TEXT_BLACK,
            "Sub-D-1 contract pin: with `.no_theme()` the per-window \
             Runtime.theme.color MUST equal NEUTRAL_TEXT_BLACK (the \
             `ComputedStyle::root_default` value). Got {:?}. Mutation \
             target: any code path that mutates Runtime.theme.color \
             without first installing a subscription (which `.no_theme()` \
             prevents) — this assertion FAILS RED.",
            ink
        );
        // `Paint` does NOT implement `PartialEq` (it carries
        // gradient + image variants whose equality is non-trivial);
        // assert via the `Paint::Solid` pattern + the `Color::a()`
        // alpha-channel test that `Paint::TRANSPARENT` (defined at
        // `paint.rs:30` as `Paint::Solid(Color::from_rgba_u32(0x00_00_00_00))`)
        // satisfies. The pattern is canonical — mirrors the
        // sibling seam test
        // `seam_p3_2_theme_signal_propagates_to_paint.rs:235-243`.
        match theme.fill(&runtime.app_theme_for_test()) {
            Paint::Solid(ref c) => {
                assert_eq!(
                    c.a(),
                    0,
                    "Sub-D-1 contract pin: with `.no_theme()` the \
                     per-window Runtime.theme.background MUST equal \
                     Paint::TRANSPARENT (the `ComputedStyle::root_default` \
                     value at computed.rs:87 = `Paint::Solid(transparent black)`). \
                     Got Paint::Solid(_, alpha={}). The `Runtime::clear_color` \
                     fallback at runtime.rs:2520-2526 then drives \
                     `LEGACY_LIGHT_BACKGROUND` for the canvas-clear — \
                     preserving v0.1's BLACK-on-light-grey rendering \
                     for apps that opted out of theme tracking.",
                    c.a()
                );
            }
            other => panic!(
                "Sub-D-1 contract pin exhaustiveness guard: with `.no_theme()` \
                 the per-window Runtime.theme.background MUST be \
                 `Paint::Solid(transparent)`. Got {:?}.",
                other
            ),
        }
        assert!(
            !runtime.has_theme_subscription(),
            "Sub-D-1 mechanism witness: with `.no_theme()` no \
             `subscribe_theme` effect MUST be installed on the per-window \
             Runtime (the EffectHandle slot stays None). If this fires, \
             either (a) `App::window_created`'s gate is wrong (the \
             `!self.theme_explicitly_disabled` conjunct was removed — \
             the AP#18 revert-replay stash target), OR (b) `Self::theme` \
             / `Self::follow_system_theme` was somehow called despite \
             the mutual-exclusion panic. AP#18 mechanism-witness pin."
        );

        // ── Future-window arm witness — `window_created` for a fresh
        // window also leaves the new runtime un-subscribed. ──────────
        //
        // This is the load-bearing AP#18 seam for the `p4-theme-fix3`
        // default-flip world: even when the framework later
        // auto-installs a theme signal at `WidgetApp::new` time (and
        // therefore `self.theme_signal.is_some()`), the
        // `!self.theme_explicitly_disabled` conjunct ensures freshly-
        // created windows DO NOT subscribe under explicit opt-out.
        // For v0.1 (no auto-install) we witness the simpler invariant:
        // no subscription anywhere, including the fresh non-MAIN window.
        let fresh_id = WindowId::from_raw(std::num::NonZeroU64::new(123).unwrap());
        let fresh_handle = empty_window_handle_for_test_support(fresh_id);
        let cfg = WindowConfig::default().title("p4-theme-fix1-fresh");
        app.window_created(fresh_id, &cfg, &fresh_handle);

        let fresh_runtime = app
            .runtime(fresh_id)
            .expect("fresh window runtime allocated by window_created");
        assert!(
            !fresh_runtime.has_theme_subscription(),
            "Sub-D-1 fresh-window mechanism witness: even after \
             `App::window_created` fires for a NEW window, with \
             `.no_theme()` the new runtime MUST NOT have a \
             `subscribe_theme` effect installed. The \
             `!self.theme_explicitly_disabled` conjunct in the \
             `subscribe_theme` arm at app.rs is the load-bearing \
             gate; stashing it (AP#18 revert-replay) trips this \
             assertion RED in the default-flip world."
        );
        match fresh_runtime
            .theme_for_test()
            .fill(&fresh_runtime.app_theme_for_test())
        {
            Paint::Solid(ref c) => assert_eq!(
                c.a(),
                0,
                "Sub-D-1 fresh-window contract pin: the fresh window's \
                 Runtime.theme.background carries the `root_default` \
                 `Paint::TRANSPARENT` value (alpha=0; no subscription \
                 wrote a cascaded background). Got alpha={}.",
                c.a()
            ),
            other => panic!(
                "Sub-D-1 fresh-window contract pin exhaustiveness guard: \
                 fresh window's Runtime.theme.background MUST be \
                 `Paint::Solid(transparent)`. Got {:?}.",
                other
            ),
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=panic-shape;
// mechanism=`WidgetApp::no_theme()` panics when `theme_signal.is_some()`
/// **Sub-D-2 — chaining `.theme(signal).no_theme()` panics with the
/// canonical mutually-exclusive diagnostic.**
///
/// Without the panic guard, the second call would silently flip
/// `theme_explicitly_disabled = true` while `theme_signal` remained
/// `Some(_)` — a contradiction the `App::window_created` arm would
/// resolve via the `!theme_explicitly_disabled` short-circuit
/// (silently dropping the subscription the user clearly asked for).
/// The panic is the "loud failure" choice per STAFF_GUIDE.md §5
/// framework quality value #4.
#[test]
#[should_panic(expected = "mutually exclusive")]
fn theme_then_no_theme_panics() {
    on_main(|| {
        let body = || WidgetApp::root(StubWidget);
        let signal: Signal<Theme> = Signal::new(Theme::dark());
        // The panic fires inside `.no_theme()` because
        // `self.theme_signal.is_some()` was set by the preceding
        // `.theme(signal)` call. `#[should_panic(expected = "mutually
        // exclusive")]` matches the canonical diagnostic substring
        // from both panic-guard bodies in `app.rs`.
        let _app = WidgetApp::new(body).theme(signal).no_theme();
    });
}

// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=panic-shape;
// mechanism=`WidgetApp::theme()` panics when `theme_explicitly_disabled == true`
/// **Sub-D-3 — chaining `.no_theme().theme(signal)` panics with the
/// canonical mutually-exclusive diagnostic.**
///
/// Symmetric to Sub-D-2. Without this symmetric guard the panic-
/// shape contract would be order-dependent (panic only when
/// `.theme(...)` lands first), inviting future regressions where a
/// refactor reorders the builder chain. Both orderings panic =
/// order-independence guaranteed.
#[test]
#[should_panic(expected = "mutually exclusive")]
fn no_theme_then_theme_panics() {
    on_main(|| {
        let body = || WidgetApp::root(StubWidget);
        let signal: Signal<Theme> = Signal::new(Theme::dark());
        // The panic fires inside `.theme(signal)` because
        // `self.theme_explicitly_disabled == true` was set by the
        // preceding `.no_theme()` call.
        let _app = WidgetApp::new(body).no_theme().theme(signal);
    });
}
