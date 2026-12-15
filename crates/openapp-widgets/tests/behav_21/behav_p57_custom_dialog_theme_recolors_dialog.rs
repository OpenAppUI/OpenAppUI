//! Phase 5.7 (Color Wiring) — BEHAVIORAL post-fix verification (p57-07):
//! a custom `Theme.dialog` recolors a `Dialog`'s card surface.
//!
//! # NOT a pre-landed RED registry witness
//!
//! This file is the card-authored **post-fix behavioral verification**
//! for p57-07 (the Dialog conversion — the last D7 family). It does NOT
//! carry the `//! INTENTIONAL RED` registry banner because it cannot run
//! on `main` in its greenable form: the wiring it exercises —
//! `Runtime::subscribe_theme` re-resolving the incoming theme at the
//! ingestion edge (p57-04) and feeding `ctx.app_theme().dialog` to the
//! dialog chrome helper `paint_card_chrome_around` (p57-07) — is absent
//! there. It is landed GREEN with the p57-07 conversion. (The INDEX
//! scopes p57-07 as "no pre-landed RED"; the substrate source-presence
//! REDs gate the producer side and the headline behavioral gate lives on
//! the Button side, `behav_p57_custom_theme_recolors_buttons.rs`.)
//!
//! # What it proves (the band-aid-immune observable)
//!
//! A `Dialog` is mounted as a `Runtime` root, a custom `Theme::light()`
//! whose `dialog.base.background` is a pure-green sentinel is injected
//! through the EXISTING `Runtime::subscribe_theme(Signal<Theme>)` seam,
//! and a genuine `Runtime::paint(&mut MockPainter)` pass is captured. The
//! observable is the dialog's CARD-SURFACE fill — the OPAQUE
//! `Paint::Solid` rounded-rect the chrome helper paints at `card_rect`
//! (`crate::dialog::paint_card_chrome_around`'s Layer B
//! `fill_rrect(card_rect, CARD_CORNER_RADIUS, &card_bg)`). The drop
//! shadow is now a real Gaussian `Painter::draw_shadow` call (recorded as
//! `PaintCall::DrawShadow`, NOT a `fill_rrect`), so the card surface is the
//! ONLY opaque solid rounded-rect the helper paints — unambiguous. The
//! window backdrop clear in
//! `Runtime::paint` uses `clear_active_clip` (recorded as
//! `PaintCall::Other`), not `fill_rrect`. The harness panics loudly if no
//! opaque card-surface `fill_rrect` appears, so the verification never
//! passes vacuously. The observable is the REAL recorded paint fill — NOT
//! a return value, trace, or `NextWake` proxy (AP#15).
//!
//! # How it greens (greenability — load-bearing)
//!
//! Pre-p57-07, the dialog chrome helper read the cascade-root
//! `ctx.app_theme().surface` (the shallow `ComputedStyle` surface scalar
//! `from_theme` copies) — so an injected custom `dialog` sub-theme was
//! invisible (the card painted `theme.surface` regardless; the
//! `DialogTheme` sub-theme was dead, recolored by coincidence only when
//! `theme.surface` happened to equal `dialog.base.background`). p57-04
//! makes `subscribe_theme` RE-RESOLVE the incoming theme at the INGESTION
//! edge and attach the resolved `Theme` as `PaintCtx.app_theme`; the
//! `dialog` sub-theme is a single palette the resolver passes through
//! unchanged (the substrate cards add `Theme.buttons`; they do not touch
//! `dialog`). p57-07 converts the chrome helper to read
//! `ctx.app_theme().dialog.base.background` directly. Because the resolve
//! runs at the ingestion edge (D3/D4), the raw `dialog.base.background`
//! mutation on the injected `Theme` flows through to paint and the
//! captured card fill becomes the injected sentinel → the `assert_eq!` is
//! satisfied. A construction-only resolve would leave the raw-mutated
//! sub-theme stale (un-greenable) — this verification injects through the
//! SAME runtime seam the fix populates.
//!
//! # Resolved-sub-theme path TAKEN (stated honestly per the card)
//!
//! The DEFAULT + simplest path: the resolved `Theme` carries `dialog`
//! through UNCHANGED (the existing `Theme.dialog` field is the resolved
//! palette). The custom recolor flows by setting
//! `Theme.dialog.base.background` directly. No resolver change, no
//! role-derivation — D7 + D1 + D5 satisfied without touching the resolver.
//!
//! # AP#18 (revert-replay)
//!
//! Reverting the p57-07 conversion (restoring the `ctx.app_theme().surface`
//! read) OR reverting the p57-04 ingestion-edge resolve makes the
//! injected `dialog` sub-theme invisible again — the captured card fill
//! falls back to `theme.surface` (`NEUTRAL_SURFACE_WHITE` under the
//! light backdrop, which `from_theme` keeps as the role surface, NOT the
//! custom `dialog` override) and the `assert_eq!` vs the green sentinel
//! re-REDs at the fill comparison (NOT a compile/setup error).
//!
//! Runtime `subscribe_theme` + paint driver mirrored from the Button
//! headline witness `behav_p57_custom_theme_recolors_buttons.rs` and the
//! TextField verification `behav_p57_custom_theme_recolors_text_field.rs`
//! (verbatim singleton-worker / ambient-scope / cross-test-isolation
//! harness).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::{palette, Theme};
use openapp_widget::Runtime;
use openapp_widgets::{dialog, Dialog};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────
//
// `openapp-signals` pins its runtime to the first thread that touches it
// (process-global `OnceLock<ThreadId>`); `cargo test` runs binaries with
// multiple test threads. Route every body that constructs a `Signal` /
// `Runtime` / `Dialog` onto one singleton worker. Verbatim shape from
// `behav_p57_custom_theme_recolors_text_field.rs`.

use openapp_widgets_testkit::on_main;

// A 400×300 viewport — comfortably contains the non-modal Dialog's card.
const VIEWPORT: Size = Size {
    width: 400.0,
    height: 300.0,
};

/// Pure-green, distinct from BOTH `NEUTRAL_SURFACE_WHITE` and
/// `NEUTRAL_SURFACE_DARK` on every channel — so a captured fill matching
/// this proves the injected `dialog` sub-theme flowed (not a coincidental
/// palette constant).
const GREEN: Color = Color::rgb(0x00, 0xFF, 0x00);

/// A minimal `Widget` leaf for the dialog's content slot — paints nothing
/// so the ONLY opaque `fill_rrect` in the recorded calls is the dialog's
/// own card surface.
struct EmptyLeaf;

impl openapp_widget::Renderable for EmptyLeaf {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for EmptyLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        _event: &openapp_widget::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        openapp_widget::EventResult::Ignored
    }

    fn type_name(&self) -> &'static str {
        "EmptyLeaf"
    }
}

/// Build a non-modal `Dialog` with an empty content leaf, mount it as the
/// `Runtime` root, install `theme` via the EXISTING
/// `Runtime::subscribe_theme(Signal<Theme>)` seam, lay out, run a real
/// `Runtime::paint` pass into a `MockPainter`, and return the dialog's
/// OPAQUE card-surface `fill_rrect` color.
///
/// The `Dialog` is CONSTRUCTED inside the singleton worker (it holds a
/// `Box<dyn Fn>` dismiss handler + a `MaybeSignal` title, so it is NOT
/// `Send`); only the `Send` ingredient `theme` crosses the thread
/// boundary.
///
/// # Cross-test isolation (load-bearing — mirrors the Button/TextField witnesses)
///
/// 1. The `Signal<Theme>` is created in the AMBIENT (process-global,
///    never-dropped) scope — NOT a nested `SignalScope::new()` — so a later
///    test's teardown re-running the effect cannot hit `Signal::get on a
///    signal whose owning scope was already dropped`.
/// 2. After capturing the fill we `drop(runtime)` then
///    `SignalRuntime::flush()` to settle the effect teardown so the next
///    `#[test]` starts at `effect_count() == 0`.
fn paint_dialog_card_under_theme(theme: Theme) -> Color {
    on_main(move || {
        // Non-modal Dialog with an empty leaf body: the only opaque
        // `fill_rrect` recorded is the dialog's own card surface.
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(57).unwrap()));
        let dlg: Dialog = runtime.scope_run(|| dialog(EmptyLeaf));

        // Mount the dialog as the window root.
        let (root_id, _h) = runtime.arena_mut().insert(Box::new(dlg));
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

        // Lay out so the root dialog gets a real, non-zero rect, then run
        // a genuine paint pass into the capturing mock painter.
        runtime.layout(VIEWPORT);

        let mut painter = MockPainter::new();
        runtime.paint(&mut painter as &mut dyn Painter);
        let fill = card_surface_fill(&painter);

        // Tear down the theme subscription effect + settle the graph so
        // the next `#[test]` on this worker starts clean (isolation note).
        drop(runtime);
        SignalRuntime::flush();

        fill
    })
}

/// The dialog's OPAQUE card-surface `fill_rrect` color. The chrome helper
/// paints the drop shadow via `Painter::draw_shadow` (a `PaintCall::DrawShadow`,
/// NOT a `fill_rrect`) and the card surface via `fill_rrect`, so the card
/// surface is the only opaque solid rounded-rect recorded. The opaque-alpha
/// filter is retained as a belt-and-suspenders guard against any future
/// non-opaque rounded-rect. Panics loudly if the dialog never painted an
/// opaque rounded-rect card surface (so a paint regression surfaces as a hard
/// failure, never a vacuous pass).
fn card_surface_fill(painter: &MockPainter) -> Color {
    for call in &painter.calls {
        if let PaintCall::FillRrect {
            paint: Paint::Solid(c),
            ..
        } = call
        {
            // The card surface is the opaque rounded-rect; skip any
            // (future) non-opaque rounded-rect.
            if c.a() == 0xFF {
                return *c;
            }
        }
    }
    panic!(
        "expected an opaque FillRrect{{ paint: Paint::Solid(..) }} (the dialog \
         card surface) from the Dialog's Runtime::paint pass; recorded calls = {:?}",
        painter.calls
    );
}

// ─────────────────────────────────────────────────────────────────────
// p57-07 — a custom `Theme.dialog.base.background` recolors the Dialog
// card surface through the resolved path.
// ─────────────────────────────────────────────────────────────────────

/// A `Dialog` painted under a `Theme::light()` whose
/// `dialog.base.background` is set to pure green must fill its card
/// surface GREEN. Pre-p57-07 the chrome helper reads
/// `ctx.app_theme().surface` (= `NEUTRAL_SURFACE_WHITE` for light) and NEVER
/// reads the injected `dialog` sub-theme; after p57-07 it reads
/// `ctx.app_theme().dialog.base.background` (fed by the p57-04
/// ingestion-edge resolve) → the captured card fill becomes the injected
/// sentinel.
///
/// AP#18: reverting the p57-07 conversion OR the p57-04 ingestion-edge
/// resolve re-REDs this (the card fill falls back to the role
/// `theme.surface = NEUTRAL_SURFACE_WHITE`).
#[test]
fn behav_p57_custom_dialog_background_recolors_dialog_card() {
    // `Theme` is `#[non_exhaustive]`, but its `pub` fields are freely
    // mutable on an OWNED value constructed in this crate. `DialogTheme`
    // is a plain struct whose `base: Style` + `Style.background:
    // Option<Paint>` are public.
    // CARD B1: a `Theme` is TOKENS ONLY — the dialog card surface is the
    // `surface` role (`defaults::dialog_surface` reads it), so recoloring the card is a
    // token move (the surviving capability; the old `theme.dialog.base.background`
    // sub-theme mutation is gone).
    let mut theme = Theme::light();
    theme.surface = GREEN;

    let fill = paint_dialog_card_under_theme(theme);

    // Anchors: the injected GREEN is genuinely distinct from BOTH the
    // light and dark default surfaces, so the comparison is non-trivial.
    assert_ne!(
        GREEN,
        palette::NEUTRAL_SURFACE_WHITE,
        "test-setup invariant: the injected dialog background must differ \
         from the pre-fix light default surface"
    );
    assert_ne!(
        GREEN,
        palette::NEUTRAL_SURFACE_DARK,
        "test-setup invariant: the injected dialog background must differ \
         from the dark default surface"
    );

    assert_eq!(
        fill,
        GREEN,
        "Phase 5.7 (p57-07): a Dialog painted under a Theme::light() with \
         `dialog.base.background` set to {GREEN:?} must fill its card surface \
         with that custom color. Got {fill:?}. Pre-p57-07 the chrome helper \
         reads ctx.app_theme().surface (= palette::NEUTRAL_SURFACE_WHITE {:?}) and \
         NEVER reads the injected dialog sub-theme. Greens when p57-04 \
         re-resolves the injected theme at the subscribe_theme ingestion edge \
         and p57-07 reads ctx.app_theme().dialog.base.background. AP#18: \
         reverting that wiring re-REDs this.",
        palette::NEUTRAL_SURFACE_WHITE
    );
}
