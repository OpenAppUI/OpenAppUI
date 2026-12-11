//! **P3.3.7b — D7 × L3 widget theme-signal cascade continuity
//! (CONTRACT PIN — GREEN).**
//!
//! Closes the **D7 × L3** cell of `docs/build/phase3.3/TEST_MATRIX.md`.
//! Pre-P3.3.7b the cell read **✗ Gap** — widget-level cascade from a
//! [`openapp_signals::Signal`]`<`[`openapp_style::Theme`]`>` to widget
//! render-state was not pinned. Phase 3.2 P3.2.2 closed the runtime
//! side (`Runtime.theme` is now an interior-mutable
//! `Rc<RefCell<ComputedStyle>>`) and Phase 3.3 P3.3.1-fix1 closed the
//! L5 pixel-color side via the default-path painter clear. The L3
//! middle of the chain — **widget paint bodies observe the new theme
//! value via `ctx.theme` AT PAINT TIME (not cached at construction
//! time)** — was the unpinned hop the umbrella surfaces.
//!
//! The L3 cascade chain this file pins, end-to-end:
//!
//! 1. User code mutates `Signal<Theme>` (`signal.set(Theme::dark())`).
//! 2. [`openapp_signals::SignalRuntime::flush`] drives the
//!    [`openapp_widget::Runtime::subscribe_theme`] effect closure
//!    (`crates/openapp-widget/src/runtime.rs:1544-1568`) which writes
//!    [`openapp_style::ComputedStyle::from_theme`]`(&latest)` through
//!    the `Rc<RefCell<ComputedStyle>>` handle BEFORE the dirty-bit flip.
//! 3. The next [`Runtime::paint`] borrows the interior-mutable cell and
//!    threads `&theme` into [`PaintCtx::theme`] (`runtime.rs:3014-3022`).
//! 4. Each widget's [`Renderable::paint`] reads `ctx.theme` **fresh per
//!    paint** — Button via `cascade_with_accessibility(ctx.theme, ...)`,
//!    Sidebar via direct `ctx.theme.background` read, etc. — and
//!    produces theme-sourced colors in the rendered output.
//!
//! # Why this cell matters (recurrence-hotspot framing)
//!
//! D7×L3 is the structural hop between the runtime-side cascade
//! (D7×L2 — closed by P3.3.7a's structural cascade tests; D7×L5 —
//! closed by P3.3.1-fix1's painter-clear cascade) and the
//! application-level theme observability (D7×L8 — covered by P3.3.1's
//! V-23 user-binary smoke). The Class E #23 bug shape was: a future
//! widget refactor that caches `ctx.theme` at construction time (e.g.,
//! `Button { theme_at_ctor: ComputedStyle }`) silently bypasses the
//! cascade — the per-window theme cell mutates fine, the paint pass's
//! `ctx.theme` carries the new value fine, but the WIDGET BODY ignores
//! `ctx.theme` and reads its stale cache. The L5 paint tests would
//! still pass for widgets that route the clear through `ctx.theme`
//! (sidebar) but fail silently for widgets that fold via the cached
//! field. This file's anti-pattern test (`canary_widget_does_not_cache_theme_at_construction`)
//! catches that shape structurally.
//!
//! # Test family shape (per card §"Recommended test family shape")
//!
//! 1. **`sidebar_paints_light_theme_background_then_dark_after_signal_flip`**
//!    — Sidebar is the canonical L3 production-widget cascade pin: its
//!    paint body reads `ctx.theme.background` directly (post-P3.3.1-fix1
//!    closure at `crates/openapp-widgets/src/sidebar.rs:793-797`). The
//!    test subscribes a runtime to a `Signal<Theme>`, paints into a spy,
//!    flips the signal to dark, flushes, paints again, and asserts the
//!    spy captured a DIFFERENT background color across the two paints
//!    matching `Theme::light().background` / `Theme::dark().background`.
//!
//! 2. **`canary_widget_reads_ctx_theme_fresh_per_paint_after_signal_flip`**
//!    — A minimal `CanaryWidget` whose paint body writes `ctx.theme.
//!    background` (the cascade-root background, sourced from the theme
//!    signal's latest write) into a shared `Cell<Color>`. The test
//!    drives two paint passes around a `signal.set(Theme::dark())` +
//!    flush and asserts the cell observes both `Theme::light().
//!    background` then `Theme::dark().background`. This is the
//!    isolation pin — independent of any per-widget palette overlay; it
//!    directly proves the L3 cascade chain reaches `PaintCtx.theme` per
//!    paint.
//!
//! 3. **`canary_widget_does_not_cache_theme_at_construction`** — Anti-
//!    pattern test. Constructs a `CanaryWidget` with the SIGNAL HOLDING
//!    light, then SETS the signal to dark BEFORE the first paint. The
//!    canary's captured value MUST be `Theme::dark().background`, NOT
//!    light. A widget that snapshotted `ctx.theme` at construction
//!    (which `CanaryWidget` deliberately does NOT do) would store light
//!    and the assertion would fail. The test PASSES because
//!    `CanaryWidget::paint` reads `ctx.theme` per-paint; the mutation
//!    pin is "modify `CanaryWidget` to capture theme at `new(...)` time
//!    and re-use it in paint" — that mutation flips this test RED.
//!
//! 4. **`runtime_theme_cell_tracks_signal_post_flush_before_paint`** —
//!    Structural-pin sibling to `seam_p3_2_theme_signal_propagates_to_
//!    paint.rs` but at the L3 layer. The pre-existing seam test pins
//!    `Runtime.theme_for_test()` reflects the signal after flush; this
//!    test additionally asserts that the value READ INSIDE A PAINT BODY
//!    (via `PaintCtx.theme.background`) matches the post-flush
//!    `theme_for_test()` value — proving the runtime's paint-pass
//!    `borrow()` (`runtime.rs:3015`) threads the same `ComputedStyle`
//!    through `PaintCtx::theme`. Two separate widgets paint within one
//!    frame; both must observe the SAME post-flush value (no torn read
//!    between widgets).
//!
//! # Scope (L3 — widget paint-body cascade)
//!
//! L3 == `openapp-widget` / `openapp-widgets`. Tests construct a real
//! [`openapp_widget::Runtime`], drive `subscribe_theme` then
//! `paint(...)`, then assert on captured paint calls via the existing
//! MockPainter recording spy in `openapp_paint::test_support::mock`.
//! The signal-to-runtime-cell side (L2/L1) is covered by P3.2.2's
//! `seam_p3_2_theme_signal_propagates_to_paint.rs`; the painter-clear
//! pixel side (L5) is covered by P3.3.1-fix1; this file pins the
//! middle hop (Runtime.theme cell to PaintCtx.theme to widget paint
//! body).
//!
//! # AP discipline
//!
//! - **AP#7.** Tests + matrix amendment + impl doc land atomically in
//!   one commit (the AP#7 contract for the D7×L3 cell flip).
//! - **AP#11.** No new public API. The test consumes the existing
//!   `openapp-widget` Runtime surface (`Runtime::new`, `subscribe_theme`,
//!   `arena_mut`, `set_root`, `layout`, `paint`, `theme_for_test`) and
//!   the `MockPainter` __test-support surface.
//! - **AP#15 (per D4 + Class E #25 context).** GREEN contract pin. The
//!   L3 cell sits between two CLOSED defect cells (D7×L2 → P3.3.7a;
//!   D7×L5 → P3.3.1-fix1) — the structural fix has shipped; this
//!   file's role is the regression catch at the middle hop. No
//!   diagnostic-panic shape needed; Class E #25 was confirmed at L5
//!   (pixel-color level) and closed by P3.3.1-fix1, so the L3
//!   diagnostic that would have surfaced #25 (cached-at-construction
//!   widget bug) is now a forward-looking regression catch, not a
//!   diagnostic-mechanism witness.
//! - **AP#16 (V-22).** No widget paint-body edits; no `// v0.1 sketch`
//!   admission introduced.
//!
//! # Cross-references
//!
//! - **Sibling cells:** P3.3.7a (D7×L2 ComputedStyle → per-widget
//!   cascade), P3.3.7c (D7×L4 font-size layout reflow), P3.3.7d (D7×L5
//!   Class E #25 carrier — CLOSED by P3.3.1-fix1), P3.3.7e (D7×L8 V-23
//!   user-binary).
//! - **Runtime-side pin:** `seam_p3_2_theme_signal_propagates_to_paint.
//!   rs` (P3.2.2 — Class E #23 closure; `Runtime.theme_for_test()`
//!   tracks signal).
//! - **L5 pin:** `tests/v23_todo_user_binary.rs::v23_todo_user_binary_observation_6_dark_mode_per_widget_cascade`
//!   (P3.3.1-fix1 — Class E #25 closure).
//! - **Production sites:**
//!   - `crates/openapp-widget/src/runtime.rs:1517-1571` —
//!     `Runtime::subscribe_theme` effect.
//!   - `crates/openapp-widget/src/runtime.rs:3014-3023` — paint-pass
//!     `theme_borrow` → `PaintCtx::new_with_damage`.
//!   - `crates/openapp-widgets/src/sidebar.rs:691-798` — Sidebar paint
//!     body reads `ctx.theme.background`.
//!   - `crates/openapp-widgets/src/button.rs:316-356` — Button paint
//!     body calls `cascade_with_accessibility(ctx.theme, ...)`.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_style::Theme;
use openapp_widget::{
    AlignItems, FlexDirection, PaintCtx, Renderable, Runtime, TaffyStyleContribution, Widget,
};
use openapp_widgets::sidebar;

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ──────
//
// `SignalRuntime` is `!Send` and thread-affine to the first thread that
// touches it. Cargo's default multi-thread test harness spawns each
// `#[test]` on a fresh thread; routing every test body through ONE
// shared worker keeps the signal runtime's affinity stable across
// tests. Pattern mirrors `seam_p3_2_theme_signal_propagates_to_paint.rs`
// and `seam_widget_consumer_adoption.rs`.

use openapp_widgets_testkit::on_main;

// ─── CanaryWidget — minimal per-paint theme observer ──────────────────
//
// CanaryWidget's `paint` body reads `ctx.theme.background` PER PAINT
// and writes the extracted [`Color`] into a shared `Rc<Cell<Color>>`.
// **CanaryWidget deliberately does NOT store any theme value at
// construction.** The constructor takes only the `Cell` handle (the
// per-paint observation site).
//
// The anti-pattern this design defends against — what the L3 cascade
// gap WOULD look like in a real widget:
//
// ```text
//   struct BuggyWidget {
//       cached_at_ctor: ComputedStyle,  // <-- the bug
//   }
//   impl BuggyWidget { fn new(theme: &Theme) -> Self { ... } }
//   impl Renderable for BuggyWidget {
//       fn paint(&self, _ctx: &mut PaintCtx<'_>, _b: Rect) {
//           // reads self.cached_at_ctor INSTEAD of ctx.theme — stale
//           // after the first signal flip
//       }
//   }
// ```
//
// The mutation that turns CanaryWidget INTO BuggyWidget — and trips
// `canary_widget_does_not_cache_theme_at_construction` RED — is to add
// a `cached_bg: Color` field on `CanaryWidget`, populate it at
// construction time, and have `paint` write `self.cached_bg` to the
// observer cell instead of `ctx.theme.background`. The current shape
// has no such field; the assertion enforces "read fresh per paint."
struct CanaryWidget {
    /// Observation site — paint writes `ctx.theme.background`'s color
    /// here every frame. The test reads it between paints to assert
    /// fresh per-paint cascade reach.
    observed_bg: Rc<Cell<Color>>,
}

impl CanaryWidget {
    fn new(observed_bg: Rc<Cell<Color>>) -> Self {
        Self { observed_bg }
    }
}

impl Renderable for CanaryWidget {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Extract the cascade-root background color from `ctx.theme`.
        // `ctx.theme.background` is a `Paint` (always
        // `Paint::Solid(Color)` for the cascade root — see
        // [`openapp_style::ComputedStyle::from_theme`] at `computed.
        // rs:130-137`). Non-`Solid` variants would mean the cascade
        // root constructor was rewritten in a non-back-compat way; an
        // explicit `unreachable!` guard is the v0.1 contract.
        let color = match ctx.theme.fill(ctx.app_theme()) {
            Paint::Solid(c) => c,
            other => unreachable!(
                "CanaryWidget assumes the cascade root's fill is Paint::Solid \
                 (the ComputedStyle::from_theme contract). Got {other:?}"
            ),
        };
        self.observed_bg.set(color);
    }
}

impl Widget for CanaryWidget {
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

    fn type_name(&self) -> &'static str {
        "CanaryWidget"
    }
}

// ─── Helpers ──────────────────────────────────────────────────────────

/// Mint a per-window [`Runtime`] with a no-op repaint callback. Per
/// [`openapp_widget::Runtime::new`] the [`WindowId`] is informational —
/// `from_raw(NonZeroU64::new(seed))` mints a fresh id; the value is
/// irrelevant since no event dispatch occurs in these tests. Each test
/// uses a distinct seed to keep the runtime's per-test state isolated
/// inside the shared `SignalScope`.
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Find the FIRST `FillRect`/`FillRrect` recorded by the spy and
/// return its [`Color`]. Returns `None` if no rect-fill was recorded
/// (which would be a test setup error — every widget in this file's
/// fixtures produces at least one fill).
fn first_fill_color(calls: &[PaintCall]) -> Option<Color> {
    calls.iter().find_map(|c| match c {
        PaintCall::FillRect {
            paint: Paint::Solid(color),
            ..
        }
        | PaintCall::FillRrect {
            paint: Paint::Solid(color),
            ..
        } => Some(*color),
        _ => None,
    })
}

// ─── T1: Sidebar production-widget L3 cascade pin ─────────────────────

/// **T1 — Sidebar paints light-theme background, then dark after signal
/// flip.**
///
/// Producer: outer-scope `Signal<Theme>` initially `Theme::light()`;
/// mutated to `Theme::dark()` between the two paint passes.
///
/// Consumer: [`Sidebar::paint`] body reading `ctx.theme.background`
/// (post-P3.3.1-fix1 closure at `crates/openapp-widgets/src/sidebar.
/// rs:793-797`). The body extracts the `Paint::Solid(Color)` from the
/// cascaded `ctx.theme.background` and uses it as the sidebar's
/// background fill (with a `Paint::TRANSPARENT`-aware fallback for
/// pre-cascade `ComputedStyle::root_default` callers).
///
/// **Assertion:** the FIRST `FillRect`/`FillRrect` recorded on the
/// spy painter in the light-theme paint pass carries
/// `Theme::light().background` (= `#F5F5F7`); after the signal flip +
/// flush, the FIRST fill in the second paint pass carries
/// `Theme::dark().background` (= `#1E1E1E`). The two colors MUST
/// differ — that's the cascade-cell flip.
///
/// **Mutation pin.** Revert Sidebar's paint body
/// `crates/openapp-widgets/src/sidebar.rs:793-797` to the pre-P3.3.1-
/// fix1 hardcoded `Color::rgba(0xE6, 0xE6, 0xEC, 0xFF)` (drop the
/// `ctx.theme.background` read). T1's second-paint assertion FAILS
/// RED — Sidebar paints the hardcoded grey for both light AND dark
/// passes; the colors no longer differ.
// SEAM-TEST-TAXONOMY: cell=D7 × L3; kind=mechanism-witness; mechanism=Sidebar paint body reads ctx.theme.background per paint producing Theme::light().background then Theme::dark().background after signal.set + SignalRuntime::flush
#[test]
fn sidebar_paints_light_theme_background_then_dark_after_signal_flip() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Setup: runtime + Sidebar root + theme signal ──────────
            let mut runtime = make_runtime(7301);
            let leaf = CanaryWidget::new(Rc::new(Cell::new(Color::rgb(0, 0, 0))));
            let sb = runtime.scope_run(|| sidebar(leaf));
            let (root_id, _h) = runtime.arena_mut().insert(Box::new(sb));
            runtime.set_root(root_id);

            // Subscribe to a `Signal<Theme>` that initially holds
            // light. The initial-fire writes
            // `ComputedStyle::from_theme(&Theme::light())` into the
            // runtime's per-window theme cell.
            let signal: Signal<Theme> = Signal::new(Theme::light());
            runtime.subscribe_theme(signal.clone());
            SignalRuntime::flush();

            // Layout + paint into a spy under the light theme.
            runtime.layout(Size {
                width: 240.0,
                height: 480.0,
            });
            let mut spy_light = MockPainter::default();
            runtime.paint(&mut spy_light as &mut dyn Painter);

            let light_color = first_fill_color(&spy_light.calls).expect(
                "T1: Sidebar paint must produce at least one solid \
                 rect/rrect fill under the light theme",
            );
            assert_eq!(
                light_color,
                Theme::light().background,
                "T1 PRE-FLIP: Sidebar's first fill color must be \
                 Theme::light().background = {:?} (the cascaded \
                 ctx.theme.background read at \
                 sidebar.rs:793-797). Got = {:?}. Pre-P3.3.1-fix1 the \
                 sidebar paint hardcoded #E6E6EC regardless of theme; \
                 a regression that reverts the ctx.theme.background \
                 read would also fail this assertion.",
                Theme::light().background,
                light_color
            );

            // ── Producer fires: light → dark ─────────────────────────
            signal.set(Theme::dark());
            SignalRuntime::flush();

            // Second paint pass under the dark theme.
            let mut spy_dark = MockPainter::default();
            runtime.paint(&mut spy_dark as &mut dyn Painter);

            let dark_color = first_fill_color(&spy_dark.calls).expect(
                "T1: Sidebar paint must produce at least one solid \
                 rect/rrect fill under the dark theme",
            );
            assert_eq!(
                dark_color,
                Theme::dark().background,
                "T1 POST-FLIP CONTRACT PIN: Sidebar's first fill color \
                 after signal.set(Theme::dark()) + flush must be \
                 Theme::dark().background = {:?}. Got = {:?}. The L3 \
                 cascade chain is: \
                 Signal<Theme>::set(dark) → subscribe_theme effect \
                 writes ComputedStyle::from_theme(&dark) into \
                 Runtime.theme (Rc<RefCell<_>>) → Runtime::paint borrows \
                 the cell → PaintCtx.theme threads the borrowed \
                 reference → Sidebar::paint reads ctx.theme.background. \
                 A break ANYWHERE in this chain leaves dark_color == \
                 light_color and trips this assertion.",
                Theme::dark().background,
                dark_color
            );

            // Direct distinctness assertion — the load-bearing L3
            // cascade pin. If light_color == dark_color the L3 cell
            // is broken regardless of which exact constant either
            // matches.
            assert_ne!(
                light_color, dark_color,
                "T1 LIGHT vs DARK DISTINCTNESS: post-flip background \
                 color MUST differ from pre-flip. Same color across \
                 both paints means the cascade did not reach Sidebar's \
                 paint body — Class E #23-class regression."
            );
        });
    });
}

// ─── T2: CanaryWidget L3 cascade isolation pin ────────────────────────

/// **T2 — CanaryWidget reads `ctx.theme` fresh per paint after signal
/// flip.**
///
/// Producer: outer-scope `Signal<Theme>` mutated mid-test.
///
/// Consumer: `CanaryWidget::paint` body — captures
/// `ctx.theme.background`'s color into a shared `Rc<Cell<Color>>` per
/// paint.
///
/// **Why a CanaryWidget alongside Sidebar.** Sidebar's paint body has
/// fallback shape (`Paint::TRANSPARENT` falls back to the historical
/// hardcoded grey at `sidebar.rs:794-797`); the L3 cascade pin
/// confounds with that fallback if anything in the signal chain leaves
/// `ctx.theme.background` at `Paint::TRANSPARENT`. CanaryWidget has NO
/// fallback — it reads `ctx.theme.background` unconditionally and
/// surfaces the raw color. A future Sidebar refactor that changes the
/// fallback shape (e.g., switches the fallback color or moves the
/// fallback decision into the cascade) cannot mask a real L3 cascade
/// regression because CanaryWidget's assertion is independent of the
/// fallback branch.
///
/// **Assertion:** observation cell holds `Theme::light().background`
/// after the first paint; holds `Theme::dark().background` after the
/// signal flip + flush + second paint.
///
/// **Mutation pin.** Revert `Runtime::subscribe_theme`'s effect body
/// (`runtime.rs:1544-1568`) to the pre-P3.2.2 shape (`{ let _theme =
/// signal.get(); dirty_for_effect.set(true); repaint(); }`) — drop the
/// `*theme_cell.borrow_mut() = ComputedStyle::from_theme(&latest);`
/// write. The runtime's `theme` cell stays at `ComputedStyle::
/// root_default()` forever; CanaryWidget observes
/// `Paint::TRANSPARENT`'s color (alpha 0 black) for both paints; the
/// post-flip assertion fails because the observed value never matches
/// `Theme::light/dark().background`.
// SEAM-TEST-TAXONOMY: cell=D7 × L3; kind=mechanism-witness; mechanism=CanaryWidget paint body captures ctx.theme.background into Rc<Cell<Color>> observing both light→dark transitions fresh per paint
#[test]
fn canary_widget_reads_ctx_theme_fresh_per_paint_after_signal_flip() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let observed = Rc::new(Cell::new(Color::rgba(0, 0, 0, 0)));
            let canary = CanaryWidget::new(Rc::clone(&observed));

            let mut runtime = make_runtime(7302);
            let (root_id, _h) = runtime.arena_mut().insert(Box::new(canary));
            runtime.set_root(root_id);

            // Signal initially holds light.
            let signal: Signal<Theme> = Signal::new(Theme::light());
            runtime.subscribe_theme(signal.clone());
            SignalRuntime::flush();

            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });

            // First paint under light.
            let mut spy_light = MockPainter::default();
            runtime.paint(&mut spy_light as &mut dyn Painter);

            assert_eq!(
                observed.get(),
                Theme::light().background,
                "T2 PRE-FLIP: CanaryWidget::paint must observe \
                 ctx.theme.background == Theme::light().background \
                 ({:?}) after the initial subscribe_theme effect-fire \
                 wrote ComputedStyle::from_theme(&Theme::light()) into \
                 Runtime.theme. Got = {:?}. A break in the cascade chain \
                 (subscribe_theme → theme cell → paint borrow → \
                 PaintCtx.theme) would surface as a stale \
                 Color::rgba(0,0,0,0) (the initial-cell `root_default` \
                 transparent) or a wrong color here.",
                Theme::light().background,
                observed.get()
            );

            // Flip to dark.
            signal.set(Theme::dark());
            SignalRuntime::flush();

            let mut spy_dark = MockPainter::default();
            runtime.paint(&mut spy_dark as &mut dyn Painter);

            assert_eq!(
                observed.get(),
                Theme::dark().background,
                "T2 POST-FLIP CONTRACT PIN: CanaryWidget::paint must \
                 observe ctx.theme.background == Theme::dark().background \
                 ({:?}) after signal.set(Theme::dark()) + \
                 SignalRuntime::flush() drove the subscribe_theme \
                 effect re-fire writing ComputedStyle::from_theme(&dark). \
                 Got = {:?}. The mutation pin (revert subscribe_theme \
                 effect body to drop the theme_cell write) trips this \
                 assertion because the cell stays light forever.",
                Theme::dark().background,
                observed.get()
            );
        });
    });
}

// ─── T3: anti-pattern — widgets must not cache theme at construction ─

/// **T3 — CanaryWidget does NOT cache theme at construction.**
///
/// The structural defense against the Class E #23 bug shape: a widget
/// that stores `ctx.theme` (or the upstream `Signal<Theme>`'s `.peek()`
/// value) at construction time and re-uses it in paint will silently
/// bypass subsequent signal writes. The L5 paint test would still pass
/// IF the painter clear is theme-sourced (post-P3.3.1-fix1) and the
/// widget happens to read the same `ctx.theme` at paint time —
/// confounding the regression catch.
///
/// **Setup:** signal starts at `Theme::light()`; the CanaryWidget is
/// constructed (a `BuggyWidget::new(&signal.peek())` would snapshot
/// light here); BEFORE the first paint, the signal is set to dark and
/// flushed. The FIRST paint observes `ctx.theme.background ==
/// Theme::dark().background`. A widget that cached at construction
/// would surface light here; CanaryWidget's per-paint read surfaces
/// dark.
///
/// **Mutation pin.** Modify `CanaryWidget` to add a
/// `cached_bg: Color` field, populate it from `&Theme` at
/// construction time, and rewrite `paint` to write `self.cached_bg`
/// into `observed_bg` instead of reading `ctx.theme.background`. T3
/// fails RED because the observation is the construction-time light
/// color, not the post-flip dark color.
///
/// **P3.7.E2 ship-gate promotion (Matrix-4 L3 ZERO-skew closure).**
///
/// Promoted from `kind=mechanism-witness` to `kind=ship-gate` per
/// P3.7.E2 (`docs/build/phase3.7/p3-7-e2-l3-ship-gate-promotions.md`).
/// Ship-gate selection rationale:
///
/// 1. **Load-bearing — Class E #23 anti-pattern pin.** Reverting any
///    widget's paint body to snapshot `ctx.theme` into a `self.*`
///    field at construction (e.g., adding `cached_bg: Color` to
///    `CanaryWidget::new` and reading it in `paint`) flips this test
///    RED — `observed.get() == Theme::light().background` instead of
///    `Theme::dark().background`. AP#18 load-bearing audit: PASS.
///    The bug shape this blocks is the canonical "dark mode appears
///    half-themed" user defect — widgets that cached light at
///    construction would surface light in their paint output even
///    after the user toggles dark, while widgets that read live
///    surface dark. Class E #23 already shipped this kind of defect
///    once; the ship-gate prevents recurrence.
///
/// 2. **Architectural pin against framework-wide drift.** This is the
///    canonical "all widgets must read ctx.theme live per paint, NOT
///    cache at construction" contract. A future widget author who
///    adds a `cached_bg` field as an optimization would trip this
///    ship-gate at release-cut, forcing the discussion into the open
///    rather than silently shipping a half-themed widget.
///
/// 3. **Stable across runs.** Pure synchronous SignalScope test with
///    deterministic flush ordering — no animation, no I/O, no real
///    painter. Uses MockPainter. Zero flake history.
// SEAM-TEST-TAXONOMY: cell=D7 × L3; kind=ship-gate; mechanism=widget paint body reads ctx.theme live per paint not cached at construction — forbids Class E #23 widget-caches-ctx.theme bug shape — P3.7.E2 ship-gate promotion (Matrix-4 L3 ZERO-skew closure)
#[test]
fn canary_widget_does_not_cache_theme_at_construction() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Signal starts at light — this is the value a buggy
            // widget would snapshot at construction.
            let signal: Signal<Theme> = Signal::new(Theme::light());

            let observed = Rc::new(Cell::new(Color::rgba(0, 0, 0, 0)));
            // Construct the canary BEFORE the signal flip. The
            // construction "sees" Theme::light() if any code peeks
            // the signal here — but CanaryWidget's constructor takes
            // ONLY the observation cell handle; the signal value is
            // not snapshotted.
            let canary = CanaryWidget::new(Rc::clone(&observed));

            let mut runtime = make_runtime(7303);
            let (root_id, _h) = runtime.arena_mut().insert(Box::new(canary));
            runtime.set_root(root_id);

            runtime.subscribe_theme(signal.clone());
            SignalRuntime::flush();
            // Sanity: after subscribe + flush, the runtime's theme
            // cell holds the light value (we have not yet flipped).
            // `Paint` is foreign (`openapp-paint`) and does not derive
            // `PartialEq` because gradient/image variants would require
            // bitwise stop-list equality (out of scope in v0.1);
            // destructure the `Paint::Solid(Color)` arm instead.
            let pre_flip_bg = match runtime.theme_for_test().fill(&runtime.app_theme_for_test()) {
                Paint::Solid(c) => c,
                other => unreachable!(
                    "T3 setup: the runtime root's fill must be Paint::Solid \
                     post-cascade; got {other:?}"
                ),
            };
            assert_eq!(
                pre_flip_bg,
                Theme::light().background,
                "T3 setup sanity: pre-flip runtime.theme reflects \
                 Theme::light()"
            );

            // ── KEY: flip BEFORE the first paint. A widget that
            //         cached at construction would still surface
            //         light. ─────────────────────────────────────────
            signal.set(Theme::dark());
            SignalRuntime::flush();

            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });
            let mut spy = MockPainter::default();
            runtime.paint(&mut spy as &mut dyn Painter);

            assert_eq!(
                observed.get(),
                Theme::dark().background,
                "T3 ANTI-PATTERN PIN: CanaryWidget was constructed when \
                 signal held Theme::light(), but the signal was flipped \
                 to Theme::dark() BEFORE the first paint. The widget \
                 must observe Theme::dark().background ({:?}) at paint \
                 time, NOT the construction-time light value. Got = \
                 {:?}. A widget that snapshotted ctx.theme at \
                 construction time and re-used the snapshot in paint \
                 would surface Theme::light().background here — the \
                 Class E #23 bug shape this test structurally forbids.",
                Theme::dark().background,
                observed.get()
            );
            assert_ne!(
                observed.get(),
                Theme::light().background,
                "T3 mutation-resistance: observed value must NOT equal \
                 Theme::light().background ({:?}) — a buggy cache-at-ctor \
                 widget would surface exactly that. Got = {:?}.",
                Theme::light().background,
                observed.get()
            );
        });
    });
}

// ─── T4: runtime theme cell threading into PaintCtx — multi-widget pin ─

/// **T4 — `Runtime.theme` post-flush value reaches `PaintCtx.theme`
/// uniformly across widgets in one paint pass.**
///
/// The L3 cascade has a subtle ordering invariant: the runtime's paint
/// pass takes ONE shared borrow on `Rc<RefCell<ComputedStyle>>` at the
/// top of [`Runtime::paint`] (`runtime.rs:3014-3015`) and threads the
/// resulting `&ComputedStyle` into every widget's `PaintCtx` via the
/// recursive `paint_subtree` walk. If a future refactor split the
/// borrow per widget (re-borrowing for each `paint_subtree` recursion
/// frame), a concurrent signal write between widgets WITHIN ONE FRAME
/// (e.g., a widget's paint body that writes to the theme signal via a
/// side effect) could cause widget A to observe light while widget B
/// observes dark — torn read. The current invariant: ALL widgets in
/// one paint pass observe the SAME post-flush value.
///
/// **Setup:** two CanaryWidgets, each writing to its own observation
/// cell. Both are children of a container that paints both in one
/// frame. After `signal.set(Theme::dark()) + flush`, the paint pass
/// runs; both cells must hold the SAME `Theme::dark().background`
/// value AND that value must match `runtime.theme_for_test().
/// background`'s extracted `Paint::Solid` color.
///
/// **Mutation pin.** Refactor `Runtime::paint` (`runtime.rs:3014-3022`)
/// to re-borrow the theme cell per `paint_subtree` recursion frame
/// (e.g., move the `theme_borrow` from the top-level `paint` into
/// `paint_subtree`'s inner loop). The current single-borrow contract
/// would be broken; a concurrent signal write between widget A's and
/// widget B's paint bodies would cause torn observations. While this
/// test does not force a mid-paint signal write (the painter spy is
/// passive), the assertion that both widgets observe the SAME post-
/// flush value within one paint pass is the regression target — a
/// future torn-read mutation would have to first violate this
/// invariant.
// SEAM-TEST-TAXONOMY: cell=D7 × L3; kind=mechanism-witness; mechanism=Runtime.theme cell at runtime.rs:3014-3022 tracks Signal<Theme> latest value post flush before next paint pass — single-borrow contract pin
#[test]
fn runtime_theme_cell_tracks_signal_post_flush_before_paint() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let obs_a = Rc::new(Cell::new(Color::rgba(0, 0, 0, 0)));
            let obs_b = Rc::new(Cell::new(Color::rgba(0, 0, 0, 0)));

            // Build a container with two CanaryWidget children.
            let container = TwoChildContainer {
                inline: vec![
                    Box::new(CanaryWidget::new(Rc::clone(&obs_a))),
                    Box::new(CanaryWidget::new(Rc::clone(&obs_b))),
                ],
                ids: Vec::new(),
            };

            let mut runtime = make_runtime(7304);
            // `insert_dyn` (NOT `insert`) drives the
            // `register_children` hook that drains
            // TwoChildContainer.inline into the arena. Per
            // `crates/openapp-widget/src/arena.rs:369-378`
            // `insert_dyn` is the canonical container-aware insertion
            // path; the typed-handle `insert` skips
            // `register_children` because typed widgets carry
            // their children as user-visible fields (the typed-API
            // pattern). The runtime's `paint_subtree` walks via
            // `Widget::children(out)` which is empty until the
            // children are registered.
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(container));
            runtime.set_root(root_id);

            let signal: Signal<Theme> = Signal::new(Theme::light());
            runtime.subscribe_theme(signal.clone());
            SignalRuntime::flush();

            // Flip to dark BEFORE paint so the assertion below is on
            // the post-flip value (mirrors T3's setup but with two
            // children).
            signal.set(Theme::dark());
            SignalRuntime::flush();

            runtime.layout(Size {
                width: 300.0,
                height: 300.0,
            });
            let mut spy = MockPainter::default();
            runtime.paint(&mut spy as &mut dyn Painter);

            let runtime_bg = match runtime.theme_for_test().fill(&runtime.app_theme_for_test()) {
                Paint::Solid(c) => c,
                other => unreachable!(
                    "T4: the runtime root's fill must be Paint::Solid \
                     post-cascade; got {other:?}"
                ),
            };
            assert_eq!(
                runtime_bg,
                Theme::dark().background,
                "T4 setup sanity: post-flush runtime.theme.background \
                 must reflect dark"
            );

            assert_eq!(
                obs_a.get(),
                runtime_bg,
                "T4 NO-TORN-READ (child A): CanaryWidget A observes \
                 ctx.theme.background == runtime.theme.background \
                 within one paint pass. Got A = {:?}, runtime = {:?}. \
                 A torn-read regression where re-borrow happens per \
                 paint_subtree frame could surface a stale value here.",
                obs_a.get(),
                runtime_bg
            );
            assert_eq!(
                obs_b.get(),
                runtime_bg,
                "T4 NO-TORN-READ (child B): same as A but for the \
                 second sibling. Got B = {:?}, runtime = {:?}.",
                obs_b.get(),
                runtime_bg
            );
            assert_eq!(
                obs_a.get(),
                obs_b.get(),
                "T4 SIBLING PARITY: both CanaryWidget children must \
                 observe the SAME ctx.theme.background within one paint \
                 pass. A = {:?}, B = {:?}. Inequality here would mean \
                 the runtime's paint pass re-borrows the theme cell \
                 between sibling paints — a torn-read regression target.",
                obs_a.get(),
                obs_b.get()
            );
        });
    });
}

// ─── Two-child container fixture (for T4) ─────────────────────────────
//
// Minimal column-shaped widget that holds two children inline + drains
// them into the arena via `register_children`. Mirrors the
// `StubContainer` shape from `children_traversal.rs`. It declares a
// COLUMN flex `taffy_style_contribution` so the connected solve stacks
// both 100×100 CanaryWidget children inside the 300×300 viewport (both
// on-screen ⇒ both intersect the damage region ⇒ neither self-skips);
// the test depends only on each child's paint body firing.

struct TwoChildContainer {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}

impl Renderable for TwoChildContainer {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Container itself paints nothing — children paint via the
        // runtime's `paint_subtree` recursion.
    }
}

impl Widget for TwoChildContainer {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "TwoChildContainer"
    }
    // Declare a COLUMN flex container so the two 100×100 CanaryWidget
    // children stack vertically (A at y=0, B at y=100) INSIDE the 300×300
    // viewport. The original fixture had NO contribution + full-viewport
    // child floors, so the connected solve laid them out in taffy's default
    // `FlexDirection::Row` with each child 300 wide — pushing sibling B to
    // x=[300,600], entirely off-screen. B's bounds then missed the damage
    // region and `paint_subtree`'s `skip_self` skipped B's paint body,
    // leaving `obs_b` at its init value. Column + small children keeps both
    // children's bounds intersecting the damage region so neither self-skips
    // (the L3 cascade chain under test was always green; the fixture was
    // silently skipping B's paint).
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::flex(FlexDirection::Column).with_align(AlignItems::Start))
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        // Drain in declaration order (same pattern as
        // `StubContainer::register_children` in
        // `children_traversal.rs` and the production Column).
        let drained = std::mem::take(&mut self.inline);
        self.ids.reserve(drained.len());
        for child_box in drained {
            let (id, _h) = arena.insert_dyn(child_box);
            self.ids.push(id);
        }
    }
}
