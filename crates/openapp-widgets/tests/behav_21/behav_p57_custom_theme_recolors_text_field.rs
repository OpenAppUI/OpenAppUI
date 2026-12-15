//! Phase 5.7 (Color Wiring) — BEHAVIORAL post-fix verification (p57-06):
//! a custom `Theme.text_field` recolors a default-style `TextField`.
//!
//! # NOT a pre-landed RED registry witness
//!
//! This file is the card-authored **post-fix behavioral verification**
//! for p57-06 (the TextField conversion). It does NOT carry the
//! `//! INTENTIONAL RED` registry banner because it cannot run on `main`
//! in its greenable form: the wiring it exercises —
//! `Runtime::subscribe_theme` re-resolving the incoming theme at the
//! ingestion edge (p57-04) and feeding `ctx.app_theme().text_field` to
//! `TextField::paint` (p57-06) — is absent there. It is landed GREEN with
//! the p57-06 conversion. (The INDEX scopes p57-06 as "no pre-landed RED";
//! the substrate source-presence REDs gate the producer side and the
//! headline behavioral gate lives on the Button side,
//! `behav_p57_custom_theme_recolors_buttons.rs`.)
//!
//! # What it proves (the band-aid-immune observable)
//!
//! A `TextField` built with NO explicit `.style(...)` overrides
//! (`theme_default_styles == true`) is mounted as a `Runtime` root, a
//! custom `Theme::light()` whose `text_field.base.background` is a
//! pure-green sentinel is injected through the EXISTING
//! `Runtime::subscribe_theme(Signal<Theme>)` seam, and a genuine
//! `Runtime::paint(&mut MockPainter)` pass is captured. The observable is
//! the FIRST recorded `FillRrect` carrying a `Paint::Solid` color — the
//! field's own background rounded-rect (`text_field.rs`'s
//! `ctx.painter.fill_rrect(bounds, computed.corner_radius, &bg)`). The
//! window backdrop clear in `Runtime::paint` is recorded as
//! `PaintCall::Other` (it uses `clear_active_clip`, not `fill_rrect`), so
//! the first solid `FillRrect` is unambiguously the field background; the
//! harness panics loudly if no such call appears, so the verification
//! never passes vacuously. The observable is the REAL recorded paint fill
//! — NOT a return value, trace, or `NextWake` proxy (AP#15).
//!
//! # How it greens (greenability — load-bearing)
//!
//! Pre-p57-06, `TextField::paint`'s default-style path selected its
//! palette by a luminance GUESS — `is_dark_cascade(ctx.theme)` →
//! `TextFieldTheme::light()/dark()` — so an injected custom `text_field`
//! sub-theme was invisible (the field painted `NEUTRAL_SURFACE_WHITE`
//! under a light backdrop regardless). p57-04 makes `subscribe_theme`
//! RE-RESOLVE the incoming theme at the INGESTION edge and attach the
//! resolved `Theme` as `PaintCtx.app_theme`; the `text_field` sub-theme is
//! a single palette the resolver passes through unchanged (the substrate
//! cards add `Theme.buttons`; they do not touch `text_field`). p57-06
//! converts the TextField default-style path to read
//! `ctx.app_theme().text_field.base` directly. Because the resolve runs at
//! the ingestion edge (D3/D4), the raw `text_field.base.background`
//! mutation on the injected `Theme` flows through to paint and the
//! captured fill becomes the injected sentinel → the `assert_eq!` is
//! satisfied. A construction-only resolve would leave the raw-mutated
//! sub-theme stale (un-greenable) — this verification injects through the
//! SAME runtime seam the fix populates.
//!
//! # Resolved-sub-theme path TAKEN (stated honestly per the card)
//!
//! The DEFAULT + simplest path: the resolved `Theme` carries `text_field`
//! through UNCHANGED (the existing `Theme.text_field` field is the resolved
//! palette). The custom recolor flows by setting
//! `Theme.text_field.base.background` directly. No resolver change, no
//! role-derivation — D7 + D1 + D5 satisfied without touching the resolver.
//!
//! # AP#18 (revert-replay)
//!
//! Reverting the p57-06 conversion (restoring the
//! `is_dark_cascade(ctx.theme)` guess) OR reverting the p57-04
//! ingestion-edge resolve makes the injected `text_field` invisible
//! again — the captured fill falls back to `NEUTRAL_SURFACE_WHITE` (light
//! backdrop) and the `assert_eq!` vs the green sentinel re-REDs.
//!
//! Runtime `subscribe_theme` + paint driver mirrored from the Button
//! headline witness `behav_p57_custom_theme_recolors_buttons.rs` (verbatim
//! singleton-worker / ambient-scope / cross-test-isolation harness).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::{palette, Theme};
use openapp_text::EditHistory;
use openapp_widget::Runtime;
use openapp_widgets::text_field;

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────
//
// `openapp-signals` pins its runtime to the first thread that touches it
// (process-global `OnceLock<ThreadId>`); `cargo test` runs binaries with
// multiple test threads. Route every body that constructs a `Signal` /
// `Runtime` / `TextField` onto one singleton worker. Verbatim shape from
// `behav_p57_custom_theme_recolors_buttons.rs`.

use openapp_widgets_testkit::on_main;

// A 200×60 viewport — comfortably contains a TextField with padding.
const VIEWPORT: Size = Size {
    width: 200.0,
    height: 60.0,
};

/// Pure-green, distinct from BOTH `NEUTRAL_SURFACE_WHITE` and
/// `NEUTRAL_SURFACE_DARK` on every channel — so a captured fill matching
/// this proves the injected `text_field` palette flowed (not a
/// coincidental palette constant).
const GREEN: Color = Color::rgb(0x00, 0xFF, 0x00);

/// Build a default-style `TextField`, mount it as the `Runtime` root,
/// install `theme` via the EXISTING `Runtime::subscribe_theme(Signal<Theme>)`
/// seam, lay out, run a real `Runtime::paint` pass into a `MockPainter`,
/// and return the FIRST recorded `FillRrect` with a `Paint::Solid` fill —
/// the field's own background rounded-rect.
///
/// The `TextField` is CONSTRUCTED inside the singleton worker (it holds a
/// `Caret` bound to a `TextModelRegistryImpl` + a cached label, so it is
/// NOT `Send` — like `Button`'s `RefCell<CachedLabel>`); only the `Send`
/// ingredient `theme` crosses the thread boundary.
///
/// # Cross-test isolation (load-bearing — mirrors the Button witness)
///
/// 1. The `Signal<Theme>` is created in the AMBIENT (process-global,
///    never-dropped) scope — NOT a nested `SignalScope::new()` — so a later
///    test's teardown re-running the effect cannot hit `Signal::get on a
///    signal whose owning scope was already dropped`.
/// 2. After capturing the fill we `drop(runtime)` then
///    `SignalRuntime::flush()` to settle the effect teardown so the next
///    `#[test]` starts at `effect_count() == 0`.
fn paint_text_field_under_theme(theme: Theme) -> Color {
    on_main(move || {
        // Install the production text-model registry factory. `Runtime`
        // (built on `openapp_widget::WidgetApp`, not the umbrella
        // `openapp::WidgetApp`) does not auto-install it, so a TextField
        // mounted via `arena.insert(...)` — which now runs the SAME
        // insert-time wiring as `insert_dyn`, including `register_text_model`
        // — would otherwise register its `Caret` against the noop registry
        // and panic in `caret.rs`. Idempotent process-global setter; must run
        // on this worker thread before the TextField is constructed. Same
        // idiom as the sibling TextField behavioral tests
        // (e.g. `behav_text_field_bound_two_way.rs`).
        openapp_text::install_default_text_model_registry_factory();

        // Default-style TextField: no `.style(...)` overrides, so
        // `theme_default_styles == true` and the paint body reads the
        // resolved `ctx.app_theme().text_field`.
        let tf = text_field(EditHistory::new(openapp_text::GapBuffer::new())).build();

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(57).unwrap()));

        // Mount the field as the window root.
        let (root_id, _h) = runtime.arena_mut().insert(Box::new(tf));
        runtime.set_root(root_id);

        // Inject the custom theme through the production seam: a
        // `Signal<Theme>` (ambient scope — see the isolation note) feeding
        // `Runtime::subscribe_theme`. The effect's initial fire resolves +
        // writes the theme into the runtime's cells; flush settles the
        // reactive graph.
        let theme_signal: Signal<Theme> = Signal::new(theme);
        runtime.subscribe_theme(theme_signal);
        SignalRuntime::flush();
        assert!(
            runtime.has_theme_subscription(),
            "setup invariant: subscribe_theme installed the effect"
        );

        // Lay out so the root field gets a real, non-zero rect, then run a
        // genuine paint pass into the capturing mock painter.
        runtime.layout(VIEWPORT);

        let mut painter = MockPainter::new();
        runtime.paint(&mut painter as &mut dyn Painter);
        let fill = first_solid_rrect_fill(&painter);

        // Tear down the theme subscription effect + settle the graph so the
        // next `#[test]` on this worker starts clean (isolation note).
        drop(runtime);
        SignalRuntime::flush();

        fill
    })
}

/// First `FillRrect` carrying a `Paint::Solid` color. Panics loudly if the
/// field never painted a solid rounded-rect background (so a paint
/// regression surfaces as a hard failure, never a vacuous pass).
fn first_solid_rrect_fill(painter: &MockPainter) -> Color {
    for call in &painter.calls {
        if let PaintCall::FillRrect {
            paint: Paint::Solid(c),
            ..
        } = call
        {
            return *c;
        }
    }
    panic!(
        "expected at least one FillRrect{{ paint: Paint::Solid(..) }} from \
         the TextField's Runtime::paint pass; recorded calls = {:?}",
        painter.calls
    );
}

// ─────────────────────────────────────────────────────────────────────
// p57-06 — a custom `Theme.text_field.base.background` recolors the
// default-style TextField background fill through the resolved path.
// ─────────────────────────────────────────────────────────────────────

/// A default-style `TextField` painted under a `Theme::light()` whose
/// `text_field.base.background` is set to pure green must fill its
/// background GREEN. Pre-p57-06 the paint body picks
/// `TextFieldTheme::light()` (= `NEUTRAL_SURFACE_WHITE`) via the
/// `is_dark_cascade` luminance guess and NEVER reads the injected
/// `text_field` sub-theme; after p57-06 it reads
/// `ctx.app_theme().text_field.base` (fed by the p57-04 ingestion-edge
/// resolve) → the captured fill becomes the injected sentinel.
///
/// AP#18: reverting the p57-06 conversion OR the p57-04 ingestion-edge
/// resolve re-REDs this (the fill falls back to `NEUTRAL_SURFACE_WHITE`).
#[test]
fn behav_p57_custom_text_field_background_recolors_default_field() {
    // `Theme` is `#[non_exhaustive]`, but its `pub` fields are freely
    // mutable on an OWNED value constructed in this crate. `TextFieldTheme`
    // is a plain struct whose `base: Style` + `Style.background:
    // Option<Paint>` are public.
    // CARD B1: a `Theme` is TOKENS ONLY — the text-field default surface is the
    // `surface` role (`defaults::text_field_slots` reads it), so recoloring the
    // field is now a token move (the surviving capability; the old
    // `theme.text_field.base.background` sub-theme mutation is gone).
    let mut theme = Theme::light();
    theme.surface = GREEN;

    let fill = paint_text_field_under_theme(theme);

    // Anchors: the injected GREEN is genuinely distinct from BOTH the
    // light and dark default surfaces, so the comparison is non-trivial.
    assert_ne!(
        GREEN,
        palette::NEUTRAL_SURFACE_WHITE,
        "test-setup invariant: the injected text_field background must \
         differ from the pre-fix light default surface"
    );
    assert_ne!(
        GREEN,
        palette::NEUTRAL_SURFACE_DARK,
        "test-setup invariant: the injected text_field background must \
         differ from the dark default surface"
    );

    assert_eq!(
        fill,
        GREEN,
        "Phase 5.7 (p57-06): a default-style TextField painted under a \
         Theme::light() with `text_field.base.background` set to {GREEN:?} \
         must fill its background with that custom color. Got {fill:?}. \
         Pre-p57-06 the paint body selects TextFieldTheme::light() \
         (= palette::NEUTRAL_SURFACE_WHITE {:?}) via is_dark_cascade(ctx.theme) \
         and NEVER reads the injected text_field sub-theme. Greens when \
         p57-04 re-resolves the injected theme at the subscribe_theme \
         ingestion edge and p57-06 reads ctx.app_theme().text_field.base. \
         AP#18: reverting that wiring re-REDs this.",
        palette::NEUTRAL_SURFACE_WHITE
    );
}
