//! bug #3 (CASCADE-TEXTSCALE) — accessibility `text_scale` must reach a
//! text-rendering widget applied EXACTLY ONCE, regardless of how many
//! `Container`s wrap it.
//!
//! # The defect (production path)
//!
//! `paint_subtree` (runtime.rs) resolves a per-node style cascade by calling
//! `cascade_with_accessibility(parent_computed, local, prefs)` at every node
//! whose `Widget::style()` is `Some`. `Container::style()` (container.rs)
//! returned `Some(&self.style)` UNCONDITIONALLY, so EVERY `Container` was a
//! `text_scale` application site — even a plain layout `Container` carrying no
//! real style. `cascade_with_accessibility` resolves the cascade and then does
//! `out.font_size *= prefs.text_scale`; because `font_size` is an INHERITED
//! field, each `Container` re-multiplied the already-scaled inherited value.
//!
//! On top of that, the real text-rendering widgets (Button `button.rs:952`,
//! Checkbox `checkbox.rs:399`) SELF-APPLY `cascade_with_accessibility(&ctx.theme,
//! &base, prefs)` in their own paint body — a SECOND application. So the per-node
//! `Container` scale and the widget's self-scale COMPOUND:
//!
//! ```text
//!   one Container  + self-scale:  base * text_scale^2   ← WRONG (already at depth 1)
//!   two Containers + self-scale:  base * text_scale^3   ← WRONG, grows with depth
//! ```
//!
//! With `text_scale = 1.5` and `base = 16`, a Button under ONE plain `Container`
//! resolves to `16 * 1.5^2 = 36` and under TWO to `16 * 1.5^3 = 54` — instead of
//! the correct `16 * 1.5 = 24` at any depth. Latent because the default
//! `text_scale = 1.0` makes every multiply a no-op.
//!
//! # The fix
//!
//! The accessibility `text_scale` is the responsibility of the TEXT-RENDERING
//! WIDGET's OWN self-cascade — `Button`/`Checkbox`/`TextField`/… each call
//! `cascade_with_accessibility(&ctx.theme, &base, prefs)` in their paint body,
//! scaling the inherited root `font_size` EXACTLY ONCE. The runtime's per-node
//! STRUCTURAL cascade in `paint_subtree` (the resolver every `Some`-style node
//! runs to propagate the inherited `ComputedStyle` + opacity channel down the
//! tree) is NOT a text-rendering site, so it must be scale-NEUTRAL: it uses bare
//! `cascade(parent, local)`, carrying the parent's `font_size` through unchanged
//! rather than re-multiplying it. With the structural cascade no longer scaling,
//! an `.opacity()` group panel (which returns `Some` for the opacity channel) no
//! longer inflates the inherited font, and the wrapped text widget applies the
//! single, correct `text_scale` — `base * text_scale` at ANY nesting depth, plain
//! OR opacity.
//!
//! A complementary, already-committed optimization makes a PLAIN layout
//! `Container` (no `.opacity()`) return `None` from `Widget::style()` so it skips
//! the per-node cascade + signal read entirely; with the structural-cascade fix
//! above this is no longer load-bearing for the text_scale bug (bare `cascade`
//! would not have compounded anyway), but it remains a valid no-op-skip.
//!
//! # The invariant (band-aid-immune observable)
//!
//! This drives the PRODUCTION `Runtime::layout` + `Runtime::paint` walk with a
//! spy leaf that MIRRORS Button/Checkbox: its paint body resolves its size via
//! `cascade_with_accessibility(&ctx.theme, &Style::default(), prefs)` (no local
//! font_size → inherits `ctx.theme`) and records the FINAL resolved
//! `font_size`. With `prefs.text_scale = 1.5` the recorded size MUST equal
//! `base * 1.5 = 24` whether the leaf is under ONE `Container` or TWO nested
//! ones — `text_scale` is applied EXACTLY ONCE and is depth-INVARIANT. The
//! observable is the real resolved render size on the production paint path —
//! not a return value, trace span, or `NextWake` proxy.
//!
//! Band-aid immunity: pre-fix the value is ALREADY wrong at depth 1 (`36`, not
//! `24`) and grows with depth (`54` at depth 2); the assertions pin BOTH the
//! exact once-applied value (`24`) AND depth-invariance, so neither a
//! depth-1-only patch nor a "stop scaling entirely" patch (which would read the
//! unscaled `16`) can green it.
//!
//! # AP#18 revert-replay
//!
//! Reverting the production fix (restoring the `paint_subtree` per-node resolver
//! to `cascade_with_accessibility`, which re-multiplies the inherited font_size
//! by `text_scale`) re-introduces the redundant per-node `Container` scale, so
//! the recorded size reverts to `16 * 1.5^2 = 36` (depth 1) / `16 * 1.5^3 = 54`
//! (depth 2) for the `.opacity()`-Container arms and the assertions fail again.
//! (The plain-Container arms are additionally guarded by the committed
//! `Container::style()` → `None` skip, so they stay green under that partial
//! revert — see the AP#18 note in the fix commit.)

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::{Paint, Painter};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::{cascade_with_accessibility, AccessibilityPreferences, ComputedStyle, Style};
use openapp_widget::{PaintCtx, Renderable, Runtime, Styled, UiEvent, Widget};
use openapp_widgets::Container;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// The UNSCALED base font-size seeded into the per-window cascade root. With
/// `text_scale = 1.5` the leaf must read `BASE_FONT * 1.5` at ANY depth.
const BASE_FONT: f32 = 16.0;
const SCALE: f32 = 1.5;

/// A LEAF spy widget that mirrors the PRODUCTION text-rendering widgets
/// (Button `button.rs:952`, Checkbox `checkbox.rs:399`): its `paint()` body
/// resolves its own appearance through
/// `cascade_with_accessibility(&ctx.theme, &base, prefs)` — i.e. it SELF-APPLIES
/// the accessibility `text_scale` to the cascaded `ctx.theme`, exactly as those
/// widgets do. The `base` overlay carries NO `font_size` (mirrors
/// `ButtonTheme::primary_light().base`, which sets background/color/corner only),
/// so the rendered size INHERITS `ctx.theme.font_size` and is scaled once here.
///
/// It records the FINAL resolved `font_size` it would render at. This is the
/// real value a user sees: the scale a widget self-applies, composed with
/// whatever scaling the per-node `Container` cascade already baked into
/// `ctx.theme`. If a `Container` hop ALSO scaled `ctx.theme.font_size`, the two
/// applications COMPOUND — the exact bug.
struct FontSizeSpy {
    observed: Rc<Cell<Option<f32>>>,
    w: f32,
    h: f32,
}

impl Renderable for FontSizeSpy {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // ── THE OBSERVABLE (production widget pattern). ──────────────────────
        // Resolve this leaf's appearance exactly like Button/Checkbox: read the
        // live accessibility prefs and run `cascade_with_accessibility` over the
        // per-node-cascaded `ctx.theme` with a font-size-less base overlay.
        let prefs = AccessibilityPreferences::signal().get();
        let base = Style::default(); // no local font_size → inherits ctx.theme
        let resolved = cascade_with_accessibility(&ctx.theme, &base, prefs);
        self.observed.set(Some(resolved.font_size));
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(resolved.ink(ctx.app_theme())));
    }
}

impl Widget for FontSizeSpy {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        openapp_widget::EventResult::Ignored
    }

    fn type_name(&self) -> &'static str {
        "FontSizeSpy"
    }

    /// Intrinsic-leaf measure context so the connected tree assigns this leaf a
    /// fixed size under the FILL `Container`s — real non-zero bounds, body runs.
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let (w, h) = (self.w, self.h);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed = input.width;
            let size = {
                Size {
                    width: w,
                    height: h,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

/// Seed a per-window cascade root whose `font_size` is the UNSCALED `BASE_FONT`.
/// A fresh `Runtime` does not subscribe to a theme signal, so `set_theme`
/// persists across the paint frame.
fn root_with_base_font() -> ComputedStyle {
    let mut cs = ComputedStyle::root_default();
    cs.font_size = BASE_FONT;
    cs
}

/// Whether the wrapping `Container`s are PLAIN layout containers (return `None`
/// from `Widget::style()`) or declare a group `.opacity()` (return
/// `Some(&self.style)` — a REAL cascade application site).
///
/// The opacity arm is the BLOCKER case: a Container with `.opacity()` declared
/// still runs `cascade_with_accessibility`, and because that Container's local
/// `Style` carries NO `font_size`, the inherited (already-scaled) font_size gets
/// re-multiplied — compounding the accessibility `text_scale` across every
/// opacity hop, exactly like the unconditional-`Some` plain-Container bug. Only
/// the `cascade.rs` source fix (re-multiply font_size by `text_scale` ONLY when
/// the LOCAL overlay declares a `font_size`) closes this case.
#[derive(Clone, Copy)]
enum Wrap {
    /// `Container::new()` — no real style override (`style()` → `None`).
    Plain,
    /// `Container::new().opacity(0.5)` — declares a group opacity, so
    /// `style()` → `Some`, making it a live cascade application site.
    Opacity,
}

/// Build a `Runtime` rooted at `depth` nested `Container`s wrapping a
/// `FontSizeSpy`, and return the `ctx.theme.font_size` the spy observed after a
/// production layout+paint pass. `depth == 1` is one Container; `depth == 2` is
/// two nested Containers. `wrap` selects plain vs `.opacity()` Containers.
fn observed_font_size_at_depth(seed: u64, depth: usize, wrap: Wrap) -> f32 {
    assert!(depth >= 1, "depth must be >= 1");
    let observed: Rc<Cell<Option<f32>>> = Rc::new(Cell::new(None));
    let spy = FontSizeSpy {
        observed: Rc::clone(&observed),
        w: 40.0,
        h: 24.0,
    };

    // Wrap the spy in `depth` nested Containers (the named culprit).
    // `Box<dyn Widget>` itself implements `Widget` (the blanket forward impl),
    // so each `Container::child(..)` accepts the boxed inner node.
    let mut node: Box<dyn Widget> = Box::new(spy);
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    for _ in 0..depth {
        let container = match wrap {
            Wrap::Plain => Container::new(),
            // A normal Phase-5.8 pattern: wrap a subtree in a dimmed /
            // group-opacity panel (a `Styled::opacity` group layer).
            Wrap::Opacity => Container::new().opacity(0.5),
        };
        node = runtime.scope_run(|| Box::new(container.body(node)));
    }

    runtime.set_theme(root_with_base_font());
    let (root_id, _h) = runtime.insert_dyn_scoped(node);
    runtime.set_root(root_id);

    runtime.layout(Size {
        width: 200.0,
        height: 120.0,
    });
    let mut painter = MockPainter::new();
    runtime.paint(&mut painter as &mut dyn Painter);

    observed.get().unwrap_or_else(|| {
        panic!(
            "FontSizeSpy paint() did not run at depth {depth} — the runtime did \
             not reach the leaf (layout/placement broke, NOT the cascade)."
        )
    })
}

/// PRIMARY witness — `text_scale` reaches the leaf applied ONCE regardless of
/// `Container` nesting depth.
#[test]
fn text_scale_is_depth_invariant_through_nested_containers() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let mut prefs = AccessibilityPreferences::default();
            prefs.text_scale = SCALE;
            AccessibilityPreferences::set_system_for_test(prefs);

            let depth1 = observed_font_size_at_depth(0x5801, 1, Wrap::Plain);
            let depth2 = observed_font_size_at_depth(0x5802, 2, Wrap::Plain);

            // Reset so sibling tests on the shared worker don't inherit 1.5.
            AccessibilityPreferences::set_system_for_test(AccessibilityPreferences::default());

            let expected = BASE_FONT * SCALE; // applied EXACTLY once = 24.0

            eprintln!(
                "[CASCADE-TEXTSCALE] depth1 font_size = {depth1}; \
                 depth2 font_size = {depth2}; expected (once) = {expected}"
            );

            // Pre-fix BOTH are wrong: depth-1 = 36 (Container scale × self-scale),
            // depth-2 = 54 (× another Container hop). The fix yields 24 at both —
            // scale applied EXACTLY ONCE (the widget's self-scale), depth-invariant.
            assert!(
                (depth1 - expected).abs() < 0.001,
                "depth-1: a leaf under ONE plain Container at text_scale={SCALE} \
                 must resolve font_size = {BASE_FONT} * {SCALE} = {expected} \
                 (scale applied ONCE, by the widget's self-cascade); got {depth1}. \
                 A value of 36 means the plain Container ALSO scaled ctx.theme, so \
                 the widget's self-scale double-applied.",
            );
            assert!(
                (depth2 - expected).abs() < 0.001,
                "depth-2: a leaf under TWO nested Containers at text_scale={SCALE} \
                 must read the SAME font_size = {expected} (text_scale applied \
                 ONCE); got {depth2} (pre-fix = {BASE_FONT} * {SCALE}^3 = both \
                 Container hops AND the widget self-scale compounded). The plain \
                 Containers must NOT re-multiply the accessibility text_scale, so \
                 font-size must not grow with nesting depth.",
            );
            assert!(
                (depth1 - depth2).abs() < 0.001,
                "text_scale must be depth-INVARIANT: a leaf reads the same \
                 cascaded font_size under one Container ({depth1}) and under two \
                 nested Containers ({depth2}). They differ — the scale compounds \
                 per Container hop.",
            );
        });
    });
}

/// BLOCKER witness — a Container that declares a group `.opacity()` returns
/// `Some(&self.style)` from `Widget::style()`, so it IS a live cascade
/// application site (the plain-Container `None` fix does NOT cover it). Its
/// local `Style` carries an `opacity` override but NO `font_size`, so the
/// inherited (already-scaled) `font_size` must NOT be re-multiplied by
/// `text_scale`. Pre-(cascade.rs)-fix the opacity Container re-scales the
/// inherited font_size and the leaf's self-cascade re-scales AGAIN, compounding
/// to `16 * 1.5^2 = 36` at depth 1 and `16 * 1.5^3 = 54` at depth 2 — exactly
/// the bug the `Container::style()` patch left live for opacity Containers.
///
/// The source fix (cascade.rs: multiply by `text_scale` ONLY when the LOCAL
/// overlay declares a `font_size`) makes the scale apply EXACTLY ONCE. With it,
/// the opacity Container — whose local overlay carries an `opacity` but NO
/// `font_size` — inherits the parent's font_size UNCHANGED rather than re-
/// scaling it. The leaf widget's own self-cascade then applies the single
/// `text_scale`, reading the live prefs. The result is `16 * 1.5 = 24` at ANY
/// opacity-Container depth.
#[test]
fn text_scale_is_depth_invariant_through_nested_opacity_containers() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let mut prefs = AccessibilityPreferences::default();
            prefs.text_scale = SCALE;
            AccessibilityPreferences::set_system_for_test(prefs);

            let depth1 = observed_font_size_at_depth(0x5806, 1, Wrap::Opacity);
            let depth2 = observed_font_size_at_depth(0x5807, 2, Wrap::Opacity);

            // Reset so sibling tests on the shared worker don't inherit 1.5.
            AccessibilityPreferences::set_system_for_test(AccessibilityPreferences::default());

            let expected = BASE_FONT * SCALE; // applied EXACTLY once = 24.0

            eprintln!(
                "[CASCADE-TEXTSCALE/opacity] depth1 font_size = {depth1}; \
                 depth2 font_size = {depth2}; expected (once) = {expected}"
            );

            assert!(
                (depth1 - expected).abs() < 0.001,
                "depth-1 (opacity Container): a leaf under ONE .opacity() \
                 Container at text_scale={SCALE} must resolve font_size = \
                 {BASE_FONT} * {SCALE} = {expected} (scale applied ONCE, by the \
                 widget's self-cascade); got {depth1}. A value of 36 means the \
                 opacity Container ALSO re-scaled the inherited (already-scaled) \
                 ctx.theme.font_size — the cascade.rs fix (multiply by text_scale \
                 ONLY when the LOCAL overlay declares a font_size) was not applied.",
            );
            assert!(
                (depth2 - expected).abs() < 0.001,
                "depth-2 (opacity Containers): a leaf under TWO nested .opacity() \
                 Containers at text_scale={SCALE} must read the SAME font_size = \
                 {expected} (text_scale applied ONCE); got {depth2} (pre-fix = \
                 {BASE_FONT} * {SCALE}^3 — both opacity-Container hops AND the \
                 widget self-scale compounded). text_scale must not grow with \
                 opacity-Container nesting depth.",
            );
            assert!(
                (depth1 - depth2).abs() < 0.001,
                "text_scale must be depth-INVARIANT across opacity Containers: a \
                 leaf reads the same cascaded font_size under one .opacity() \
                 Container ({depth1}) and under two nested ones ({depth2}). They \
                 differ — the scale compounds per opacity-Container hop.",
            );
        });
    });
}

/// BLOCKER mutation-resistance pin at scale 2.0 (depth 2) for the OPACITY-
/// Container path: `16.0 * 2.0 = 32.0` correct vs the pre-fix
/// `16.0 * 2.0^3 = 128.0` (two opacity-Container hops + the widget self-scale).
#[test]
fn text_scale_2x_two_opacity_containers_deep_is_2x_not_8x_runtime() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let mut prefs = AccessibilityPreferences::default();
            prefs.text_scale = 2.0;
            AccessibilityPreferences::set_system_for_test(prefs);

            let depth2 = observed_font_size_at_depth(0x5808, 2, Wrap::Opacity);

            AccessibilityPreferences::set_system_for_test(AccessibilityPreferences::default());

            assert!(
                (depth2 - 32.0).abs() < 0.001,
                "two .opacity() Containers deep at text_scale=2.0 must read \
                 font_size 32.0 ({BASE_FONT} applied ONCE at 2.0×); got {depth2}. \
                 The pre-fix value 128.0 means the two opacity-Container hops AND \
                 the widget self-scale all compounded.",
            );
        });
    });
}

/// Mutation-resistance pin at scale 2.0 (depth 2), where the compounding is
/// dramatic: `16.0 * 2.0 = 32.0` correct vs the pre-fix `16.0 * 2.0^3 = 128.0`
/// (two Container hops + the widget self-scale).
#[test]
fn text_scale_2x_two_containers_deep_is_2x_not_4x_runtime() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let mut prefs = AccessibilityPreferences::default();
            prefs.text_scale = 2.0;
            AccessibilityPreferences::set_system_for_test(prefs);

            let depth2 = observed_font_size_at_depth(0x5803, 2, Wrap::Plain);

            AccessibilityPreferences::set_system_for_test(AccessibilityPreferences::default());

            assert!(
                (depth2 - 32.0).abs() < 0.001,
                "two Containers deep at text_scale=2.0 must read font_size 32.0 \
                 ({BASE_FONT} applied ONCE at 2.0×); got {depth2}. The pre-fix \
                 value 128.0 means the two plain Container hops AND the widget \
                 self-scale all compounded.",
            );
        });
    });
}

/// Negative control — at default `text_scale = 1.0` the per-hop chain is
/// already a no-op at every depth (this is WHY the defect is latent). Guards a
/// fix that accidentally stops scaling entirely (depth-1 must still equal base).
#[test]
fn text_scale_1x_is_noop_at_every_depth_runtime() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            AccessibilityPreferences::set_system_for_test(AccessibilityPreferences::default()); // text_scale = 1.0

            let depth1 = observed_font_size_at_depth(0x5804, 1, Wrap::Plain);
            let depth2 = observed_font_size_at_depth(0x5805, 2, Wrap::Plain);

            assert!(
                (depth1 - BASE_FONT).abs() < 0.001 && (depth2 - BASE_FONT).abs() < 0.001,
                "text_scale=1.0 must leave font_size at the base {BASE_FONT} at \
                 every depth; got depth1={depth1}, depth2={depth2}",
            );
        });

        // Keep an explicit reference for clarity.
        let _ = Point::new(0.0, 0.0);
    });
}
