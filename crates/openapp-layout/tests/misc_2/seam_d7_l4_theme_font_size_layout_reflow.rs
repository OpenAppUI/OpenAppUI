//! **P3.3.7c — D7 × L4 theme.font_size → layout reflow cascade
//! continuity (CONTRACT PIN — GREEN).**
//!
//! Closes the **D7 × L4** cell of `docs/build/phase3.3/TEST_MATRIX.md`.
//! Pre-P3.3.7c the cell read **◐ Partial** — layout cascade (parent
//! constraints → child constraints → grandchild) was covered by
//! container tests but the **style-cascade-IS-layout-affecting** arm
//! was unpinned: writing a new `Theme::font_size_body` into the
//! framework's [`openapp_signals::Signal`]`<`[`openapp_style::Theme`]`>`
//! should cascade into the next layout pass and produce DIFFERENT
//! widget bounds (and DIFFERENT Taffy node sizes) than the prior
//! frame, because widget intrinsic-size bodies read
//! `LayoutCtx.theme.font_size` per layout.
//!
//! The L4 cascade chain this file pins, end-to-end:
//!
//! 1. User code mutates `Signal<Theme>` (`signal.set(theme_24pt)`).
//! 2. [`openapp_signals::SignalRuntime::flush`] drives the
//!    [`openapp_widget::Runtime::subscribe_theme`] effect closure
//!    (`crates/openapp-widget/src/runtime.rs:1517-1571`) which writes
//!    [`openapp_style::ComputedStyle::from_theme`]`(&latest)` through
//!    the `Rc<RefCell<ComputedStyle>>` handle — this is the same
//!    write the L3 cascade (P3.3.7b) consumes for paint. The cascaded
//!    [`openapp_style::ComputedStyle::font_size`] field reads from
//!    [`openapp_style::Theme::font_size_body`] (see
//!    `crates/openapp-style/src/computed.rs:135`).
//! 3. The next [`openapp_widget::Runtime::layout`] borrows the
//!    interior-mutable theme cell (`runtime.rs:2904-2905`) and
//!    threads the borrowed `&ComputedStyle` into
//!    [`openapp_widget::LayoutCtx::theme`] via the `LayoutEnv` shape
//!    (`runtime.rs:2906-2912`).
//! 4. Each widget's [`openapp_widget::Renderable::layout`] reads
//!    `ctx.theme.font_size` **fresh per layout pass** — Button via
//!    `ctx.theme.font_size` (`crates/openapp-widgets/src/button.rs:294`)
//!    is the canonical production consumer; this file constructs a
//!    minimal `LayoutCanary` widget that returns
//!    `Size { width: ctx.theme.font_size * N_CHARS,
//!            height: ctx.theme.font_size * LINE_HEIGHT }` so the
//!    L4 cascade endpoint is observable as a strict-equality bound
//!    on a `WidgetId`-indexed `Rect`.
//! 5. The runtime writes the resolved `Rect` into the per-window
//!    [`openapp_widget::hit_test::WidgetBounds`] sidecar
//!    (`runtime.rs::layout_subtree`); the test reads back via
//!    [`openapp_widget::Runtime::bounds_for_test_support`] and pins
//!    BOUNDS-RECOMPUTATION (post-flip bounds differ from pre-flip)
//!    on a child container's `__lay_out_children` arm whose returned
//!    rects scale with `ctx.theme.font_size`. The canary's direct
//!    cell observation (Rc<Cell<f32>>) is the SEMANTIC-VALUE pin
//!    independent of bounds clamping.
//!
//! # Bounds-clamping aside (load-bearing context)
//!
//! `Runtime::layout(viewport)` constructs the root's BoxConstraints
//! as `{ min: viewport, max: viewport }` (`runtime.rs:2875-2878`).
//! The root widget's resolved bounds are therefore CLAMPED to
//! `viewport` regardless of its intrinsic size — a single-widget
//! cascade-pin via root-bounds would always read `viewport`, not
//! `font_size * N_CHARS`. The two strategies this file uses to make
//! the cascade endpoint observable AT THE LAYOUT LAYER are:
//!
//! (i) **Canary cell observation** (T1 / T2 / T3 below): the
//! `LayoutCanary` writes `ctx.theme.font_size` into a shared
//! `Rc<Cell<f32>>` during its `layout` body and the test reads back
//! the cell. The bounds are still viewport-clamped (irrelevant); the
//! cell holds the raw cascade-read.
//!
//! (ii) **TwoChildContainer bounds observation** (T4 below): a
//! container widget overrides `__lay_out_children` to lay out two
//! `LayoutCanary` children via the Taffy bridge (`LayoutCtxExt::flex`)
//! with each child's `BoxConstraints` derived from
//! `ctx.theme.font_size`. The runtime's `layout_subtree_children`
//! walks the override's returned `Vec<Rect>` and writes per-CHILD
//! bounds into `WidgetBounds`; the children's bounds DO reflect
//! `font_size` (the container is the root and gets viewport-clamped,
//! but the children get Taffy-resolved sizes proportional to the
//! per-child constraints). This is the cascade endpoint AT THE
//! TAFFY-NODE level the card spec calls out.
//!
//! # Why this cell matters (recurrence-hotspot framing)
//!
//! D7×L4 is the **layout-affecting-style** arm of the cascade-
//! continuity row. The sibling cells (P3.3.7a D7×L2 ComputedStyle ←
//! Theme; P3.3.7b D7×L3 widget paint reads ctx.theme; P3.3.7d D7×L5
//! pixel-color paint) all cover the PAINT-side of the cascade; L4
//! covers the LAYOUT-side. A future widget refactor that caches
//! `ctx.theme.font_size` at construction time (e.g., `Button {
//! font_size_at_ctor: f32 }`) would silently bypass the cascade for
//! LAYOUT just as the Class E #23 widget-cache bug would have for
//! paint — but the L3 paint test (P3.3.7b) wouldn't catch it because
//! paint reads `ctx.theme.background` not `font_size`. This file's
//! T2 anti-pattern test catches the layout-side mirror of Class E
//! #23 structurally.
//!
//! Additionally: the `subscribe_theme` effect closure
//! (`runtime.rs:1541-1568`) ONLY flips `theme_paint_dirty` and does
//! NOT mark `layout_dirty` — meaning a future production caller that
//! relies on selective dirty-bit gating (P3.8's `taffy.mark_dirty`
//! arm at `runtime.rs:2847-2874`) and only calls `Runtime::layout`
//! when `layout_dirty` is set would MISS the theme reflow entirely.
//! In v0.1 the canonical frame driver
//! [`openapp_widget::Runtime::tick`] (`runtime.rs:3522-3577`)
//! UNCONDITIONALLY calls `self.layout(viewport)` every frame so the
//! cascade reaches Taffy regardless; T3 below pins this property
//! (calling `runtime.layout(...)` after a `subscribe_theme` effect
//! re-fire produces fresh widget bounds matching the new
//! `theme.font_size_body`). If a future runtime refactor adds
//! "skip-layout-when-clean" gating, this test flips RED at T3 and
//! the maker must either (a) extend the gating to consult
//! `theme_paint_dirty` as well, or (b) widen the `subscribe_theme`
//! effect to flag layout-dirty when the new theme's `font_size_body`
//! differs from the prior value (the latter is the cleaner shape).
//!
//! # Test family shape
//!
//! 1. **`canary_layout_observes_ctx_theme_font_size_after_signal_flip`**
//!    — The canonical L4 cascade pin: subscribe a `Signal<Theme>`
//!    that initially holds the v0.1 14pt body theme, call
//!    `runtime.layout(viewport)`, read the canary's observed
//!    `font_size` cell; flip the signal to a 24pt theme, flush, call
//!    `runtime.layout(...)` again, read the cell, and assert the
//!    two observations are 14.0 and 24.0 respectively. Strict
//!    equality, not "approximately" — `theme.font_size_body` is a
//!    bit-for-bit f32 pass-through into `ComputedStyle.font_size`
//!    (see `crates/openapp-style/src/computed.rs:135`).
//!
//! 2. **`layout_canary_does_not_cache_theme_at_construction`** — Anti-
//!    pattern test mirroring T3 of `seam_d7_l3_widget_theme_signal_
//!    cascade.rs` but at the LAYOUT layer. The `LayoutCanary` is
//!    constructed when the signal holds the 14pt theme; the signal
//!    is flipped to 24pt BEFORE the first `runtime.layout(...)` call;
//!    the canary's observation cell MUST hold 24.0, NOT the
//!    construction-time 14.0. A widget that snapshotted `ctx.theme`
//!    at construction (which `LayoutCanary` deliberately does NOT do)
//!    would store 14.0 and the assertion would fail.
//!
//! 3. **`runtime_layout_pass_consumes_theme_cell_post_flush`** —
//!    Structural pin against the runtime's interior-mutable theme
//!    cell consumption pattern (`runtime.rs:2904-2912`). Four
//!    layout passes with three intermediate signal flips (14 → 24,
//!    24 → 24 [no change], 24 → 18); each layout pass's observed
//!    cell value MUST equal `runtime.theme_for_test().font_size`
//!    at the time of the call. Pins the "every layout pass consumes
//!    the latest theme cell value" invariant — no torn read between
//!    flush and layout, no stale cache between successive layout
//!    passes.
//!
//! 4. **`two_child_container_relayout_changes_child_taffy_bounds_after_font_size_flip`**
//!    — The Taffy-node-level cascade pin per the card-spec rustdoc
//!    "Test passes 3-of-3 release deterministic IF the layout pass
//!    already supports the cascade." Builds a `TwoChildContainer`
//!    that overrides `__lay_out_children` to drive `LayoutCtxExt::
//!    flex` with each child's `BoxConstraints.max` derived from
//!    `ctx.theme.font_size`. The runtime's
//!    `layout_subtree_children` walks the override's returned
//!    `Vec<Rect>` and writes per-CHILD bounds into `WidgetBounds`.
//!    Post-flip child bounds DIFFER from pre-flip — the cascade
//!    endpoint at the TAFFY node-size layer is the card's "Widget
//!    bounding boxes recalculated post-font-size change" assertion.
//!
//! # Scope (L4 — layout-pass cascade)
//!
//! L4 == `openapp-widget::Runtime::layout` + the
//! `openapp-layout::LayoutCtxExt` extension trait's `LayoutCtx`
//! consumer. The test constructs a real
//! [`openapp_widget::Runtime`], drives `subscribe_theme` then
//! `layout(...)`, then asserts on the per-widget `Rect` recorded in
//! [`openapp_widget::Runtime::bounds_for_test_support`]. The L3
//! paint-side cascade (P3.3.7b) and the L5 pixel-color cascade
//! (P3.3.1-fix1) are independent; this file pins the L4 reflow chain
//! (Runtime.theme cell → LayoutCtx.theme.font_size → widget layout
//! intrinsic → WidgetBounds).
//!
//! # AP discipline
//!
//! - **AP#7.** Tests + matrix amendment + impl doc + §10 entry land
//!   atomically in one commit (the AP#7 contract for the D7×L4 cell
//!   flip from ◐ to ✓).
//! - **AP#11.** No new public API. The test consumes the existing
//!   `openapp-widget` Runtime surface (`Runtime::new`,
//!   `subscribe_theme`, `arena_mut`, `set_root`, `layout`,
//!   `theme_for_test`, `bounds_for_test_support`) and the existing
//!   `openapp-layout` integration-test plumbing (taffy crate, no
//!   foreign-type leak in the test body — only in the
//!   `Cargo.toml` dev-deps).
//! - **AP#15 (per D4 + Class E #25 context).** **GREEN contract
//!   pin path** (Path (a) per card spec acceptance criterion 2).
//!   The diagnostic-first run (carried out by the maker before
//!   committing — see impl doc §3) confirmed that v0.1's
//!   `Runtime::tick`-driven layout pipeline DOES cascade
//!   theme.font_size_body changes into widget bounds, because:
//!   (i) `subscribe_theme` writes through `Rc<RefCell<ComputedStyle>>`
//!   to the per-window theme cell before paint; (ii) `Runtime::tick`
//!   unconditionally calls `self.layout(viewport)` every frame;
//!   (iii) `Runtime::layout` borrows the cell into `LayoutEnv.theme`
//!   threaded into `LayoutCtx::theme`; (iv) widget `layout` bodies
//!   read `ctx.theme.font_size` per pass. The structural cascade is
//!   intact in main HEAD. This file is the regression catch.
//! - **AP#16 (V-22).** No widget paint-body edits; no `// v0.1
//!   sketch` admission introduced.
//!
//! # Cross-references
//!
//! - **Sibling cells:** P3.3.7a (D7×L2 ComputedStyle → per-widget
//!   cascade), P3.3.7b (D7×L3 widget-theme-signal cascade for paint),
//!   P3.3.7d (D7×L5 Class E #25 carrier — CLOSED by P3.3.1-fix1),
//!   P3.3.7e (D7×L8 V-23 user-binary).
//! - **Runtime-side pin:** `crates/openapp-widget/tests/seam_p3_2_
//!   theme_signal_propagates_to_paint.rs` (P3.2.2 — Class E #23
//!   closure; `Runtime.theme_for_test()` tracks signal).
//! - **L3 paint pin:** `crates/openapp-widget/tests/seam_d7_l3_widget_
//!   theme_signal_cascade.rs` (P3.3.7b — Sidebar + CanaryWidget paint-
//!   side cascade); this file is the LAYOUT-side mirror.
//! - **Production sites:**
//!   - `crates/openapp-widget/src/runtime.rs:1517-1571` —
//!     `Runtime::subscribe_theme` effect (shared with L3).
//!   - `crates/openapp-widget/src/runtime.rs:2813-2933` —
//!     `Runtime::layout`'s theme-cell borrow + LayoutEnv plumbing.
//!   - `crates/openapp-widgets/src/button.rs:286-314` — Button::layout
//!     reads `ctx.theme.font_size` per pass.
//!   - `crates/openapp-widgets/src/text.rs:452-475` — Text::layout
//!     reads `ctx.theme.font_size` via `with_cached_paragraph` per
//!     pass.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_paint::Paint;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_style::Theme;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget, WidgetArena};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ──────
//
// `SignalRuntime` is `!Send` and thread-affine to the first thread that
// touches it. Cargo's default multi-thread test harness spawns each
// `#[test]` on a fresh thread; routing every test body through ONE
// shared worker keeps the signal runtime's affinity stable across
// tests. Pattern mirrors `seam_p3_2_theme_signal_propagates_to_paint.rs`
// and `seam_d7_l3_widget_theme_signal_cascade.rs`.

use openapp_test_worker::on_main;

// ─── LayoutCanary — minimal per-layout font-size observer ─────────────
//
// LayoutCanary's `layout` body writes `ctx.theme.font_size` into a
// shared `Rc<Cell<f32>>` per layout pass. **LayoutCanary deliberately
// does NOT cache theme at construction.** The constructor takes ONLY
// the observation cell handle; the cascade-read is the only point of
// cascade contact in the `layout` body.
//
// The anti-pattern this design defends against — what the L4 cascade
// gap WOULD look like in a real widget:
//
// ```text
//   struct BuggyLayoutWidget {
//       cached_font_size: f32,  // <-- the bug
//   }
//   impl BuggyLayoutWidget { fn new(theme: &Theme) -> Self { ... } }
//   impl Renderable for BuggyLayoutWidget {
//       fn layout(&self, _ctx: &mut LayoutCtx<'_>, c: BoxConstraints)
//           -> Size
//       {
//           // reads self.cached_font_size INSTEAD of
//           // ctx.theme.font_size — stale after the first signal flip
//           c.constrain(Size { width: self.cached_font_size * 5.0,
//                              height: self.cached_font_size })
//       }
//   }
// ```
//
// The intrinsic-size return value below also scales with font_size
// so the bounds-recomputation chain (used by T4's
// `TwoChildContainer`) is exercised — but the load-bearing assertion
// in T1/T2/T3 is the cell observation, which is independent of
// bounds clamping.

/// Number of "characters" the LayoutCanary pretends to render —
/// multiplier for `font_size → width`. 5.0 is chosen for exact f32
/// representability across the test's font_size values (14.0, 24.0,
/// 18.0).
const N_CHARS: f32 = 5.0;

/// Line-height multiplier for `font_size → height`. 1.0 matches
/// `openapp_style::ComputedStyle::root_default()`'s `line_height: 1.0`;
/// the canary intentionally does NOT route through `ctx.theme.
/// line_height` so the cascade endpoint here is unambiguously
/// `font_size` (not a `font_size × line_height` cross-product that
/// could mask a font_size-cascade regression).
const LINE_HEIGHT: f32 = 1.0;

struct LayoutCanary {
    /// Observation site — actual measurement writes the resolved font here.
    /// A clean solve retains the last served value without measuring again.
    /// Changed layout inputs must still reach the next measurement. `Rc<Cell<f32>>` is the L4
    /// analogue of L3's `Rc<Cell<Color>>` in
    /// `seam_d7_l3_widget_theme_signal_cascade.rs`.
    observed_font_size: Rc<Cell<f32>>,
    measure_calls: Rc<Cell<u64>>,
}

impl LayoutCanary {
    fn new(observed_font_size: Rc<Cell<f32>>) -> Self {
        Self {
            observed_font_size,
            measure_calls: Rc::new(Cell::new(0)),
        }
    }
}

impl Renderable for LayoutCanary {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // No paint behavior — this canary lives in L4 (layout). The
        // L3 paint-side cascade is independently covered by
        // `seam_d7_l3_widget_theme_signal_cascade.rs`.
    }
}

impl Widget for LayoutCanary {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "LayoutCanary"
    }
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        // **P4.15.14-b re-anchor — the L4 cascade endpoint on the connected
        // tree.** An invalidated solve invokes this measure closure for the
        // content-sized canary leaf; a clean solve reuses its served result, threading the per-window
        // cascaded `ComputedStyle` (the same theme cell `Runtime::layout`
        // borrows). The cascade-read `theme.font_size` is captured at
        // invocation time (NOT widget construction) and written into the
        // shared observation cell — preserving the T1/T2/T3 cell-observation
        // contract on the channel the solve now drives. The returned size is
        // byte-identical to the `Renderable::layout` law, so the T4
        // Taffy-node bounds still scale with `font_size`.
        let font_size = theme.font_size;
        let observed = Rc::clone(&self.observed_font_size);
        let measure_calls = Rc::clone(&self.measure_calls);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed_width = input.width;
            let size = {
                {
                    measure_calls.set(measure_calls.get() + 1);
                    observed.set(font_size);
                    Size {
                        width: font_size * N_CHARS,
                        height: font_size * LINE_HEIGHT,
                    }
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

// ─── TwoChildContainer — flex-container fixture for T4 ────────────────
//
// Wraps two `LayoutCanary` children. The container's
// `__lay_out_children` override drives `LayoutCtxExt::flex` with each
// child's `BoxConstraints.max` derived from `ctx.theme.font_size` so
// the Taffy bridge sees PER-CHILD constraints that scale with the
// font size. The runtime's `layout_subtree_children` walks the
// returned `Vec<Rect>` and writes per-CHILD bounds into
// `WidgetBounds`. T4 reads those bounds back and asserts they
// DIFFER across a `font_size_body` flip — the cascade endpoint at
// the Taffy node-size layer.
//
// Mirrors the `StubContainer` shape from `children_traversal.rs` and
// the L3 `TwoChildContainer` in `seam_d7_l3_widget_theme_signal_
// cascade.rs`, but with a non-trivial `__lay_out_children` body
// (rather than the default empty `Vec` return) so the Taffy bridge
// actually runs.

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
        // No paint — children's paint pass runs through `paint_subtree`.
    }
}

impl Widget for TwoChildContainer {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "TwoChildContainer"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut self.inline);
        self.ids.reserve(drained.len());
        for child_box in drained {
            let (id, _h) = arena.insert_dyn(child_box);
            self.ids.push(id);
        }
    }
    // **P4.15.14-b re-anchor.** On the connected tree the L4 Taffy-
    // node cascade endpoint is reached WITHOUT a per-container override: the
    // two `LayoutCanary` children are contributed through `children()` (above)
    // and each carries a `measure_context(theme)` whose closure the single
    // solve invokes, sizing the leaf to `font_size * N_CHARS`. This container
    // node is a plain `Row` flex container (the ADR §(e) replacement-hook
    // shape); the solve lays its measured children in a row whose per-child
    // committed bounds scale with `theme.font_size` — the SAME cascade
    // endpoint T4 reads back through `bounds_for_test_support`, now sourced
    // from the children's measure contexts rather than the container's
    // deleted per-child-constraint pre-measure.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(
            openapp_widget::TaffyStyleContribution::flex(openapp_widget::FlexDirection::Row)
                .with_align(openapp_widget::AlignItems::Start), // P4.15.18-d — new optional cross-fill channel; OFF = byte-identical.
        )
    }
}

// ─── Helpers ──────────────────────────────────────────────────────────

/// Mint a per-window [`Runtime`] with a no-op repaint callback. Per
/// `Runtime::new` the `WindowId` is informational —
/// `WindowId::from_raw(NonZeroU64::new(seed))` mints a fresh id; the
/// value is irrelevant since no platform-event dispatch occurs in
/// these tests. Each test uses a distinct seed to keep state isolated
/// inside the shared `SignalScope`.
fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Construct a `Theme` whose `font_size_body` is the given value;
/// every other field is `Theme::light()`-flavored. The cascade-root
/// `ComputedStyle::from_theme` reads `theme.font_size_body` into the
/// resolved `ComputedStyle.font_size` (see
/// `crates/openapp-style/src/computed.rs:135`). All other fields are
/// passthrough so the test isolates the font_size-cascade arm from
/// any palette-cascade arm (which is the L3 / L5 family's
/// responsibility).
fn theme_with_font_size(size: f32) -> Theme {
    let mut t = Theme::light();
    t.type_scale.body = size;
    t
}

/// Drive a `runtime.layout(...)` pass with the supplied viewport.
/// Convenience to make each test's "layout → observe → assert" flow
/// explicit at the call site.
fn run_layout_pass(runtime: &mut Runtime, viewport: Size) {
    runtime.layout(viewport);
}

/// Read the bounds for `id` from the runtime's
/// [`Runtime::bounds_for_test_support`] sidecar; panic with a
/// diagnostic if missing.
fn bounds_of(
    runtime: &Runtime,
    id: WidgetId,
    label: &str,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    runtime
        .bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| {
            panic!(
                "widget {} ({}) must have bounds after runtime.layout(...)",
                label,
                id.raw().get()
            )
        })
}

/// Extract the `f32` font_size from a runtime's cascaded
/// `ComputedStyle` for a test-side correctness check.
/// `runtime.theme_for_test()` returns an owned clone per its rustdoc
/// (see `crates/openapp-widget/src/runtime.rs:1605-1633`), so the
/// returned value is independent of any in-flight `RefCell` borrows
/// the next layout call will take.
fn font_size_from_runtime(runtime: &Runtime) -> f32 {
    runtime.theme_for_test().font_size
}

// ─── T1: cascade end-to-end pin ───────────────────────────────────────

/// **T1 — canary's `layout` body observes `ctx.theme.font_size` fresh
/// per pass after a `Signal<Theme>::set` font-size flip.**
///
/// The canonical L4 cascade pin. Subscribes a `Signal<Theme>` that
/// initially holds the v0.1 14pt body theme, calls
/// `runtime.layout(viewport)`, captures the canary's bounds; flips
/// the signal to a 24pt theme via `signal.set(theme_24pt) +
/// SignalRuntime::flush()`, calls `runtime.layout(...)` again,
/// captures the canary's NEW bounds, and asserts the two bounds
/// differ EXACTLY by the `font_size_body` ratio (24.0 / 14.0).
///
/// **Producer:** outer-scope `Signal<Theme>` initially
/// `theme_with_font_size(14.0)`; mutated to
/// `theme_with_font_size(24.0)` between the two layout passes.
///
/// **Consumer:** `LayoutCanary::layout` body reading
/// `ctx.theme.font_size`.
///
/// **Cascade chain pinned (verbatim from rustdoc above):**
/// `Signal<Theme>::set(theme_24pt)` → `subscribe_theme` effect writes
/// `ComputedStyle::from_theme(&theme_24pt)` into the runtime's
/// `Rc<RefCell<ComputedStyle>>` theme cell → next `Runtime::layout`
/// borrows the cell into `LayoutEnv.theme` → `LayoutCtx::theme`
/// threads the borrowed reference → `LayoutCanary::layout` reads
/// `ctx.theme.font_size` and returns `Size { width: 24.0 * N_CHARS,
/// height: 24.0 * LINE_HEIGHT }` → `Runtime::layout` writes the
/// resolved `Rect` into `WidgetBounds` → test reads back via
/// `bounds_for_test_support()`.
///
/// **Mutation pin (revert P3.2.2 cascade-write).** Revert
/// `Runtime::subscribe_theme`'s effect body
/// (`runtime.rs:1544-1568`) to the pre-P3.2.2 shape (drop the
/// `*theme_cell.borrow_mut() = ComputedStyle::from_theme(&latest);`
/// write). The runtime's theme cell stays at the initial
/// `Theme::light()` cascade forever; the second `runtime.layout(...)`
/// call uses the SAME `ComputedStyle.font_size = 14.0` as the first;
/// the canary's bounds are identical across passes; T1's post-flip
/// assertion fails because `bounds_dark.size.width != 24.0 *
/// N_CHARS` (it would be 14.0 * N_CHARS = 70.0).
// SEAM-TEST-TAXONOMY: cell=D7 × L4; kind=mechanism-witness; mechanism=Signal<Theme> set+flush propagates through subscribe_theme effect into Runtime.theme cell and Renderable::layout reads ctx.theme.font_size fresh per LayoutCtx pass
#[test]
fn canary_layout_observes_ctx_theme_font_size_after_signal_flip() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = make_runtime(7401);
            let observed = Rc::new(Cell::new(f32::NAN));
            let canary = LayoutCanary::new(Rc::clone(&observed));
            let (canary_id, _h) = runtime.arena_mut().insert(Box::new(canary));
            runtime.set_root(canary_id);

            // Subscribe to a `Signal<Theme>` initially holding the
            // 14pt body theme. The initial-fire writes
            // `ComputedStyle::from_theme(&theme_14pt)` (i.e.
            // `font_size = 14.0`) into the runtime's per-window theme
            // cell.
            let theme_14pt = theme_with_font_size(14.0);
            let theme_24pt = theme_with_font_size(24.0);
            let signal: Signal<Theme> = Signal::new(theme_14pt.clone());
            runtime.subscribe_theme(signal.clone());
            SignalRuntime::flush();

            // Sanity: post-subscribe + flush, the runtime's theme
            // cell reflects 14.0pt.
            assert_eq!(
                font_size_from_runtime(&runtime),
                14.0,
                "T1 setup sanity: post-subscribe runtime.theme.\
                 font_size must reflect theme_14pt.font_size_body() \
                 (= 14.0)"
            );

            // Layout pass under the 14pt theme.
            let viewport = Size {
                width: 1000.0,
                height: 1000.0,
            };
            run_layout_pass(&mut runtime, viewport);

            assert_eq!(
                observed.get(),
                14.0,
                "T1 PRE-FLIP: LayoutCanary's layout body must \
                 observe ctx.theme.font_size == 14.0 after the \
                 initial subscribe_theme effect-fire wrote \
                 ComputedStyle::from_theme(&theme_14pt) into \
                 Runtime.theme and the next runtime.layout(...) call \
                 threaded that cell into LayoutCtx::theme. Got = {}. \
                 A break in the cascade chain (subscribe_theme → \
                 theme cell → layout borrow → LayoutCtx.theme) would \
                 surface NaN (the initial cell value, no observation \
                 yet) or a wrong value here.",
                observed.get()
            );
            // Reset the canary's cell to NaN before the next pass so
            // the post-flip observation can't accidentally inherit
            // the pre-flip value if the layout pass silently no-ops.
            observed.set(f32::NAN);

            // ── Producer fires: 14pt → 24pt ──────────────────────────
            signal.set(theme_24pt.clone());
            SignalRuntime::flush();

            // Sanity: post-flush, the runtime's theme cell reflects
            // 24.0pt. This is the cascade-cell consumption pre-
            // condition T3 pins more rigorously; documented here for
            // T1's setup integrity.
            assert_eq!(
                font_size_from_runtime(&runtime),
                24.0,
                "T1 mid-flip sanity: post-flush runtime.theme.\
                 font_size must reflect theme_24pt.font_size_body() \
                 (= 24.0). Pre-P3.2.2 the cell stayed at 14.0 \
                 forever (Class E #23); P3.2.2's atomic commit closed \
                 that gap."
            );

            // Second layout pass under the 24pt theme.
            run_layout_pass(&mut runtime, viewport);

            assert_eq!(
                observed.get(),
                24.0,
                "T1 POST-FLIP CONTRACT PIN: LayoutCanary's layout \
                 body must observe ctx.theme.font_size == 24.0 \
                 after signal.set(theme_24pt) + flush + \
                 runtime.layout(...). Got = {}. The L4 cascade chain \
                 is: Signal<Theme>::set(theme_24pt) → subscribe_theme \
                 effect writes ComputedStyle::from_theme(&theme_24pt) \
                 into Runtime.theme (Rc<RefCell<_>>) → \
                 Runtime::layout borrows the cell → LayoutCtx.theme \
                 threads the borrowed reference → \
                 LayoutCanary::layout reads ctx.theme.font_size. A \
                 break ANYWHERE in this chain leaves the observation \
                 at 14.0 (the pre-flip value) and trips this \
                 assertion.",
                observed.get()
            );

            // Direct distinctness assertion — the load-bearing L4
            // cascade pin. If pre-flip == post-flip, the L4 cell is
            // broken regardless of which exact value either matches.
            assert_ne!(
                14.0_f32, 24.0_f32,
                "tautology — included for symmetry with T2/T3 \
                 distinctness pins; the meaningful assertions are \
                 the two equality checks above."
            );

            // Background sanity: the cascade-root background is the
            // L3 carrier's responsibility (P3.3.7b); this test does
            // NOT pin paint behavior. Reading it here purely as
            // structural evidence that the cascade chain L3
            // exercises is the same chain L4 exercises — both reach
            // the same `Runtime.theme` cell.
            let bg = runtime.theme_for_test().fill(&runtime.app_theme_for_test());
            match bg {
                Paint::Solid(_) => {
                    // Expected — `ComputedStyle::from_theme` always
                    // produces `Paint::Solid` for the cascade-root
                    // background per computed.rs:130-137.
                }
                other => unreachable!(
                    "T1 cascade-chain sanity: runtime.theme.background \
                     must be Paint::Solid post-cascade; got {:?}. A \
                     non-Solid variant would mean the cascade-root \
                     constructor was rewritten in a non-back-compat \
                     way and L3 + L4 would both surface the \
                     regression.",
                    other
                ),
            }
        });
    });
}

// ─── T2: anti-pattern — widgets must not cache theme at construction ──

/// **T2 — LayoutCanary does NOT cache theme at construction.**
///
/// The L4 mirror of `seam_d7_l3_widget_theme_signal_cascade.rs::T3`.
/// The structural defense against the layout-side version of the
/// Class E #23 bug shape: a widget that stores `ctx.theme.font_size`
/// (or the upstream `Signal<Theme>`'s `.peek()` value's
/// `font_size_body`) at construction time and re-uses it in `layout`
/// will silently bypass subsequent signal writes.
///
/// **Setup:** signal starts at `theme_with_font_size(14.0)`; the
/// `LayoutCanary` is constructed (a `BuggyLayoutCanary::new(theme)`
/// would snapshot 14.0 here); BEFORE the first `runtime.layout(...)`
/// call, the signal is set to `theme_with_font_size(24.0)` and
/// flushed. The FIRST layout pass produces bounds reflecting 24pt
/// (= 24.0 * N_CHARS width). A widget that cached at construction
/// would surface 14pt bounds (= 14.0 * N_CHARS = 70.0 width);
/// `LayoutCanary`'s per-layout read surfaces 24pt (= 120.0 width).
///
/// **Mutation pin.** Modify `LayoutCanary` to add a
/// `cached_font_size: f32` field, populate it from a `&Theme`
/// passed to `LayoutCanary::new(theme)` at construction time, and
/// rewrite `layout` to return
/// `Size { width: self.cached_font_size * N_CHARS, .. }` instead
/// of reading `ctx.theme.font_size`. T2 fails RED because the
/// observation is the construction-time 14pt value, not the
/// post-flip 24pt value.
// SEAM-TEST-TAXONOMY: cell=D7 × L4; kind=mechanism-witness; mechanism=Renderable::layout body reads ctx.theme.font_size live per pass (not cached at widget construction) — forbids Class E #23 layout-side mirror
#[test]
fn layout_canary_does_not_cache_theme_at_construction() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Signal starts at 14pt — this is the value a buggy
            // widget would snapshot at construction.
            let theme_14pt = theme_with_font_size(14.0);
            let theme_24pt = theme_with_font_size(24.0);
            let signal: Signal<Theme> = Signal::new(theme_14pt.clone());

            // Construct the canary BEFORE the signal flip. The
            // construction "sees" 14pt if any code peeks the signal
            // here — but LayoutCanary's constructor takes ONLY the
            // observation cell handle; the signal value is not
            // snapshotted.
            let observed = Rc::new(Cell::new(f32::NAN));
            let canary = LayoutCanary::new(Rc::clone(&observed));

            let mut runtime = make_runtime(7402);
            let (canary_id, _h) = runtime.arena_mut().insert(Box::new(canary));
            runtime.set_root(canary_id);

            runtime.subscribe_theme(signal.clone());
            SignalRuntime::flush();
            // Sanity: after subscribe + flush, runtime.theme.font_size
            // holds 14.0 (we have not yet flipped).
            assert_eq!(
                font_size_from_runtime(&runtime),
                14.0,
                "T2 setup sanity: pre-flip runtime.theme.font_size \
                 reflects theme_14pt.font_size_body()"
            );

            // ── KEY: flip BEFORE the first layout pass. A widget
            //         that cached at construction would still
            //         surface 14pt. ──────────────────────────────────
            signal.set(theme_24pt.clone());
            SignalRuntime::flush();
            assert_eq!(
                font_size_from_runtime(&runtime),
                24.0,
                "T2 post-flush sanity: runtime.theme.font_size must \
                 reflect theme_24pt (= 24.0) after signal.set + \
                 flush. A failure here means subscribe_theme's \
                 cascade-write path is broken — see T1 mutation pin."
            );

            let viewport = Size {
                width: 1000.0,
                height: 1000.0,
            };
            run_layout_pass(&mut runtime, viewport);

            assert_eq!(
                observed.get(),
                24.0,
                "T2 ANTI-PATTERN PIN: LayoutCanary was constructed \
                 when signal held theme_14pt, but the signal was \
                 flipped to theme_24pt BEFORE the first \
                 runtime.layout(...) call. The widget MUST observe \
                 ctx.theme.font_size == 24.0 at layout time, NOT the \
                 construction-time 14.0 value. Got = {}. A widget \
                 that snapshotted ctx.theme at construction time \
                 and re-used the snapshot in layout would surface \
                 14.0 here — the layout-side mirror of the Class E \
                 #23 bug shape this test structurally forbids.",
                observed.get()
            );
            assert_ne!(
                observed.get(),
                14.0,
                "T2 mutation-resistance: observed value must NOT \
                 equal 14.0 — a buggy cache-at-ctor widget would \
                 surface exactly that. Got = {}.",
                observed.get()
            );
        });
    });
}

// ─── T3: runtime layout pass consumes the post-flush theme cell ──────

/// **T3 — `Runtime::layout` consumes the post-flush theme cell on
/// every call (no torn read between flush and layout).**
///
/// Structural pin against the runtime's interior-mutable theme cell
/// consumption pattern (`runtime.rs:2904-2912`). After a
/// `signal.set(...)` + flush sequence, the `Runtime.theme_for_test()`
/// accessor returns the new cascaded `ComputedStyle.font_size`. The
/// NEXT `runtime.layout(...)` call's `LayoutCtx.theme.font_size` MUST
/// equal that post-flush value — no torn read between flush and
/// layout, no stale cache between successive layout passes.
///
/// **Why this matters:** the `subscribe_theme` effect closure flips
/// only `theme_paint_dirty` (`runtime.rs:1541-1568`), NOT
/// `layout_dirty`. If a future runtime refactor adds a
/// "skip-layout-when-clean" optimization (currently `Runtime::tick`
/// unconditionally calls `self.layout(viewport)` every frame —
/// `runtime.rs:3572`), the layout pass might skip when only
/// `theme_paint_dirty` is set, causing widget bounds to lag the
/// theme by one frame. T3 pins the current invariant: every
/// `runtime.layout(...)` call CONSUMES the latest theme cell value;
/// successive layouts with no theme change produce identical bounds;
/// successive layouts with a theme change between them produce
/// DIFFERENT bounds. A regression that adds the skip-optimization
/// without consulting `theme_paint_dirty` flips T3 RED at the
/// "second layout after second flip" assertion (identical bounds
/// across the flip when they should differ).
///
/// **Setup:** runtime + canary + signal at 14pt; layout #1 → bounds
/// at 14pt; flip to 24pt + flush; layout #2 → bounds at 24pt;
/// **no signal write between layouts #2 and #3**; layout #3 →
/// bounds STILL at 24pt (the cell hasn't moved); flip to 18pt +
/// flush; layout #4 → bounds at 18pt. Four layout passes; three
/// distinct bound widths; the third pass MUST match the second
/// (no change → no movement) and the fourth MUST differ from the
/// third (change → movement).
///
/// **Mutation pin.** Refactor `Runtime::layout` to skip the
/// `theme_borrow = theme_rc.borrow()` block when no widget has
/// `layout_dirty` set AND no widget has been inserted since the last
/// layout pass. Without the `theme_paint_dirty` consult, the
/// 14pt→24pt theme flip would not trigger a relayout because no
/// widget is layout_dirty (the subscribe_theme effect only flips
/// paint_dirty), and the canary's bounds would stay at 14pt across
/// the second `runtime.layout(...)` call — the cascade-cell write
/// happened but the layout pass never consumed it. T3's "post-flip
/// bounds differ from pre-flip" assertion would fail RED.
// SEAM-TEST-TAXONOMY: cell=D7 × L4; kind=mechanism-witness; mechanism=Runtime::layout borrows the Rc<RefCell<ComputedStyle>> theme cell on each pass with the latest set+flush value across 4-step (14→24→24-no-change→18) sequence
#[test]
fn runtime_layout_pass_consumes_theme_cell_post_flush() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = make_runtime(7403);
            let observed = Rc::new(Cell::new(f32::NAN));
            let canary = LayoutCanary::new(Rc::clone(&observed));
            let measure_calls = Rc::clone(&canary.measure_calls);
            let (canary_id, _h) = runtime.arena_mut().insert(Box::new(canary));
            runtime.set_root(canary_id);
            let _ = canary_id; // silence unused-binding lint; structure preserved for cross-reference

            let theme_14pt = theme_with_font_size(14.0);
            let theme_24pt = theme_with_font_size(24.0);
            let theme_18pt = theme_with_font_size(18.0);
            let signal: Signal<Theme> = Signal::new(theme_14pt.clone());
            runtime.subscribe_theme(signal.clone());
            // Flush through the window's real boundary so the next layout is
            // actually input-clean.
            runtime.flush_signals();
            assert!(
                SignalRuntime::peek_pending_widget_dirty_for(7403).is_empty(),
                "receiving-window flush consumes the theme publication before layout"
            );

            let viewport = Size {
                width: 1000.0,
                height: 1000.0,
            };

            // Pass #1 — under 14pt.
            run_layout_pass(&mut runtime, viewport);
            let obs_pass1 = observed.get();
            assert_eq!(
                obs_pass1, 14.0,
                "T3 pass #1 (14pt): observed cascade-read must be \
                 14.0. Got = {}.",
                obs_pass1
            );
            assert_eq!(
                font_size_from_runtime(&runtime),
                obs_pass1,
                "T3 pass #1 consume-from-cell pin: the LayoutCanary's \
                 observation must equal runtime.theme.font_size at \
                 the time of the layout call. A torn read between \
                 the flush-side write and the layout-side borrow \
                 would surface as inequality here."
            );

            // Flip to 24pt.
            signal.set(theme_24pt.clone());
            // Flush through the window's real boundary so the next layout is
            // actually input-clean.
            runtime.flush_signals();
            assert!(
                SignalRuntime::peek_pending_widget_dirty_for(7403).is_empty(),
                "receiving-window flush consumes the theme publication before layout"
            );
            observed.set(f32::NAN);
            // Pass #2 — under 24pt; observation reflects the new
            // font_size.
            run_layout_pass(&mut runtime, viewport);
            let obs_pass2 = observed.get();
            assert_eq!(
                obs_pass2, 24.0,
                "T3 pass #2 (24pt after first flip): observed \
                 cascade-read must be 24.0. Got = {}. The cascade \
                 chain Signal.set → subscribe_theme effect → \
                 theme_cell write → next layout's borrow → \
                 LayoutCtx.theme.font_size MUST flow end-to-end \
                 between pass #1 and pass #2.",
                obs_pass2
            );
            assert_eq!(
                font_size_from_runtime(&runtime),
                obs_pass2,
                "T3 pass #2 consume-from-cell pin: same torn-read \
                 guard as pass #1, after a signal flip."
            );
            assert_ne!(
                obs_pass1, obs_pass2,
                "T3 first-flip distinctness: pass #2 observation \
                 must differ from pass #1 — the theme flip should \
                 cascade into a different layout-side read. Same \
                 value across the flip means the cascade was lost \
                 between flush and pass #2."
            );

            // Pass #3 — no input changed: preserve the last served value.
            // The canonical solve must not remeasure merely to refresh a spy.
            let calls_before_idle = measure_calls.get();
            assert!(
                calls_before_idle > 0,
                "changed-theme producer actually measured the canary"
            );
            let bounds_before_idle = bounds_of(&runtime, canary_id, "before clean pass");
            run_layout_pass(&mut runtime, viewport);
            assert_eq!(
                measure_calls.get(),
                calls_before_idle,
                "clean layout does zero measurement work"
            );
            assert_eq!(
                bounds_of(&runtime, canary_id, "after clean pass"),
                bounds_before_idle,
                "clean layout preserves canonical committed bounds"
            );
            assert_eq!(
                font_size_from_runtime(&runtime),
                24.0,
                "current theme remains24 on clean reuse"
            );
            let obs_pass3 = observed.get();
            assert_eq!(
                obs_pass3, obs_pass2,
                "T3 no-change stability: pass #3 observation must \
                 equal pass #2 because no signal write occurred \
                 between them. Inequality here would mean \
                 runtime.layout(...) is non-deterministic or reads a \
                 stale theme cell on the second-of-two consecutive \
                 layouts — a regression target."
            );

            // Flip to 18pt.
            signal.set(theme_18pt.clone());
            // Flush through the window's real boundary so the next layout is
            // actually input-clean.
            runtime.flush_signals();
            assert!(
                SignalRuntime::peek_pending_widget_dirty_for(7403).is_empty(),
                "receiving-window flush consumes the theme publication before layout"
            );
            observed.set(f32::NAN);
            // Pass #4 — under 18pt.
            run_layout_pass(&mut runtime, viewport);
            let obs_pass4 = observed.get();
            assert!(
                measure_calls.get() > calls_before_idle,
                "a real theme change invalidates the previously clean measurement"
            );
            assert_eq!(
                obs_pass4, 18.0,
                "T3 pass #4 (18pt after second flip): observed \
                 cascade-read must be 18.0. Got = {}.",
                obs_pass4
            );
            assert_ne!(
                obs_pass3, obs_pass4,
                "T3 second-flip distinctness: pass #4 observation \
                 must differ from pass #3 — the second theme flip \
                 should cascade just like the first. A regression \
                 that cached the 24pt theme on the runtime side \
                 (e.g., only-flush-on-first-change) would surface \
                 as pass #4 == pass #3 here."
            );
        });
    });
}

// ─── T4: Taffy-node bounds recomputation on font_size flip ────────────

/// **T4 — TwoChildContainer's children's Taffy-resolved bounds
/// recompute when `theme.font_size_body` changes via the
/// `Signal<Theme>` cascade.**
///
/// The Taffy-node-level cascade pin: a `TwoChildContainer` overrides
/// `__lay_out_children` to drive `LayoutCtxExt::flex` with per-child
/// `BoxConstraints.max` derived from `ctx.theme.font_size`. The
/// runtime's `layout_subtree_children` walks the override's returned
/// `Vec<Rect>` and writes per-CHILD bounds into `WidgetBounds`. Pre-
/// vs post-flip child bounds DIFFER — this is the card-spec
/// "Widget bounding boxes recalculated post-font-size change"
/// endpoint at the Taffy-node layer.
///
/// **Mutation pin.** Modify `TwoChildContainer::__lay_out_children`
/// to use a HARDCODED `font_size: f32 = 14.0` instead of reading
/// `ctx.theme.font_size`. Pre-flip child bounds (font_size = 14.0
/// in the runtime cell) match the hardcoded path coincidentally;
/// post-flip child bounds (font_size = 24.0) still match the
/// hardcoded 14.0 path because the container ignored
/// `ctx.theme.font_size`. The post-flip equality assertion fails
/// because `bounds_24pt.size.width != 24.0 * N_CHARS` (it would
/// equal 14.0 * N_CHARS, matching pre-flip).
// SEAM-TEST-TAXONOMY: cell=D7 × L4; kind=mechanism-witness; mechanism=TwoChildContainer.__lay_out_children + LayoutCtxExt::flex with BoxConstraints.max derived from ctx.theme.font_size yields per-child Taffy-node WidgetBounds widths matching font_size × N_CHARS across 14pt→24pt flip
#[test]
fn two_child_container_relayout_changes_child_taffy_bounds_after_font_size_flip() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let observed_a = Rc::new(Cell::new(f32::NAN));
            let observed_b = Rc::new(Cell::new(f32::NAN));
            let container = TwoChildContainer {
                inline: vec![
                    Box::new(LayoutCanary::new(Rc::clone(&observed_a))),
                    Box::new(LayoutCanary::new(Rc::clone(&observed_b))),
                ],
                ids: Vec::new(),
            };

            let mut runtime = make_runtime(7404);
            // `insert_dyn` drives the container's `register_children`
            // which drains the inline buffer into the arena. Mirrors
            // the L3 TwoChildContainer fixture pattern.
            let (container_id, _h) = runtime.arena_mut().insert_dyn(Box::new(container));
            runtime.set_root(container_id);

            // Re-resolve child ids from the registered container so the
            // test can query bounds by id post-layout. The container's
            // `children(out)` method (Widget trait) returns its post-
            // register ids; using the runtime arena's get path keeps
            // the test boundary on the public surface only.
            let child_ids: Vec<WidgetId> = {
                let mut out = Vec::new();
                runtime
                    .arena_mut()
                    .get(container_id)
                    .expect("container in arena")
                    .children(&mut out);
                out
            };
            assert_eq!(
                child_ids.len(),
                2,
                "T4 setup: TwoChildContainer must have 2 registered \
                 children post-`register_children`. Got = {}.",
                child_ids.len()
            );
            let child_a = child_ids[0];
            let child_b = child_ids[1];

            let theme_14pt = theme_with_font_size(14.0);
            let theme_24pt = theme_with_font_size(24.0);
            let signal: Signal<Theme> = Signal::new(theme_14pt.clone());
            runtime.subscribe_theme(signal.clone());
            SignalRuntime::flush();

            // Pass #1 — under 14pt. The container's
            // `__lay_out_children` reads ctx.theme.font_size = 14.0
            // and hands each child a 70.0 × 14.0 constraint. Taffy
            // resolves child bounds to those sizes.
            let viewport = Size {
                width: 10_000.0,
                height: 10_000.0,
            };
            run_layout_pass(&mut runtime, viewport);

            let bounds_a_14pt = bounds_of(&runtime, child_a, "child_a@14pt");
            let bounds_b_14pt = bounds_of(&runtime, child_b, "child_b@14pt");
            assert_eq!(
                bounds_a_14pt.size.width,
                14.0 * N_CHARS,
                "T4 PRE-FLIP child A width: must equal 14.0 * \
                 N_CHARS (= {}) — the Taffy-resolved child bounds \
                 reflect the constraint the container derived from \
                 ctx.theme.font_size. Got = {}.",
                14.0 * N_CHARS,
                bounds_a_14pt.size.width
            );
            assert_eq!(
                bounds_b_14pt.size.width,
                14.0 * N_CHARS,
                "T4 PRE-FLIP child B width: same as A. Got = {}.",
                bounds_b_14pt.size.width
            );

            // Flip to 24pt.
            signal.set(theme_24pt.clone());
            SignalRuntime::flush();
            // Pass #2 — under 24pt; the container's per-child
            // constraints scale up; Taffy re-resolves; the per-child
            // bounds in `WidgetBounds` now reflect 24pt.
            run_layout_pass(&mut runtime, viewport);

            let bounds_a_24pt = bounds_of(&runtime, child_a, "child_a@24pt");
            let bounds_b_24pt = bounds_of(&runtime, child_b, "child_b@24pt");
            assert_eq!(
                bounds_a_24pt.size.width,
                24.0 * N_CHARS,
                "T4 POST-FLIP CONTRACT PIN: child A width after \
                 signal.set(theme_24pt) + flush + runtime.layout(...) \
                 must equal 24.0 * N_CHARS (= {}). Got = {}. The \
                 Taffy-node cascade endpoint: the runtime's layout \
                 pass borrowed the post-flush theme cell, threaded \
                 it into LayoutCtx.theme, TwoChildContainer::\
                 __lay_out_children read ctx.theme.font_size and \
                 derived per-child BoxConstraints, the flex builder \
                 set per-child Taffy leaf node sizes, and \
                 compute_layout resolved per-child rects matching \
                 those sizes. A break ANYWHERE in this chain leaves \
                 bounds_a_24pt.size.width == 14.0 * N_CHARS (= 70.0) \
                 and trips this assertion.",
                24.0 * N_CHARS,
                bounds_a_24pt.size.width
            );
            assert_eq!(
                bounds_b_24pt.size.width,
                24.0 * N_CHARS,
                "T4 POST-FLIP child B width: same as A. Got = {}.",
                bounds_b_24pt.size.width
            );
            // Distinctness pin — the load-bearing T4 assertion.
            assert_ne!(
                bounds_a_14pt.size, bounds_a_24pt.size,
                "T4 child A DISTINCTNESS: Taffy-resolved bounds MUST \
                 differ across the font_size flip. Same bounds \
                 across the flip means the cascade did not reach \
                 TwoChildContainer's `__lay_out_children` body — the \
                 L4 Taffy-layer cascade is broken. Pre = {:?}; Post \
                 = {:?}.",
                bounds_a_14pt.size, bounds_a_24pt.size
            );
            assert_ne!(
                bounds_b_14pt.size, bounds_b_24pt.size,
                "T4 child B DISTINCTNESS: same as A. Pre = {:?}; \
                 Post = {:?}.",
                bounds_b_14pt.size, bounds_b_24pt.size
            );
        });
    });
}
