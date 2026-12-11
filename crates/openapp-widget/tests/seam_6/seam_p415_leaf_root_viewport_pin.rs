//! **P4.15.18-c — leaf-as-window-root viewport-pin seam (GREEN seam /
//! `is_red = false`).**
//!
//! ════════════════════════════════════════════════════════════════════
//!  THE SHIM-MASKING TRAP THIS WITNESS FENCES
//! ════════════════════════════════════════════════════════════════════
//!
//! The ADR §(a) size-unpin rule pins the WINDOW ROOT to the viewport
//! (a definite `Length × Length`) and leaves every NON-root node `Auto`
//! (intrinsic / connected-solve-derived). The P4.15.13 driver swap +
//! P4.15.14-a bridge retirement implemented the ROOT half of that rule
//! ARM-BY-ARM in `shadow.rs`, and got it right in MOST arms
//! (`captured_style:953`, the `FlexContainer` / `FillContainer` arms, and
//! the `IntrinsicFill` arm at `:1313` added by P4.15.17 council-fix1) —
//! but MISSED it in the two BARE-LEAF arms:
//!
//!   1. the **measure-context leaf path** (`shadow.rs`, the reconcile
//!      loop's `None`/`leaf_measure_present` arm + the `measure.is_some()`
//!      style block) — a childless leaf carrying a `measure_context`
//!      (`Text`, `ChipGroup`, `Button`, `TextField`, `Slider`, …);
//!   2. the **`IntrinsicLeaf` arm** (`shadow.rs`,
//!      `style_from_contribution`'s `C::IntrinsicLeaf` arm) — `Avatar` /
//!      `Badge` / `ProgressSpinner`.
//!
//! Pre-fix, a bare leaf used as the WINDOW ROOT (a single-widget body —
//! `WidgetApp::new(Box::new(button(..).build()))`) resolved to its
//! INTRINSIC content extent at `(0,0)` (a measure leaf collapsed to its
//! measured intrinsic; an `IntrinsicLeaf` to its `Length × Length`)
//! instead of the viewport. The blast radius: a centroid `MouseMove` /
//! `MouseDown` lands OUTSIDE the collapsed box → the production hit-test
//! routes to nothing → HOVER / ACTIVE / focus never flip, `on_click`
//! never fires (`crates/openapp-widgets/tests/misc_20/button_state_machine.rs`
//! was RED from exactly this). This is the THIRD instance of the same
//! root-pin gap (after the wave-4 focus-ring rebuild drop and the wave-5
//! `IntrinsicFill`-root 0×0 collapse).
//!
//! A test that mounts a leaf UNDER a container root is BLIND to this bug:
//! a container root already pins correctly (`captured_style:953` /
//! `FillContainer`), so a leaf-under-container never exercises a leaf AS
//! the root. This witness mounts each leaf DIRECTLY as `set_root`.
//!
//! ════════════════════════════════════════════════════════════════════
//!  HOW THIS WITNESS IS DIFFERENT (and why it cannot be shim-faked)
//! ════════════════════════════════════════════════════════════════════
//!
//! Every leg drives the **bare production path** —
//!   `Runtime::new` → `arena_mut().insert_dyn(..)` → `set_root(..)` →
//!   `Runtime::layout(viewport)` → assert on
//!   `bounds_for_test_support().get(id)` (and, for the hit-test leg,
//!   `dispatch_event` → `arena().pseudo_state_bits(id)`)
//! — NEVER a shim that hand-writes the root's rect. The committed box is
//! produced ONLY by the connected solve's commit walk, so:
//!
//!   * with the `id == root` pin PRESENT (the fix) → a leaf root is pinned
//!     to the viewport → the bounds == the viewport, the centroid hits →
//!     these asserts pass (GREEN);
//!   * with the pin REMOVED (AP#18 revert-replay) → a leaf root collapses
//!     to its intrinsic at `(0,0)` → the bounds shrink, the centroid
//!     misses → these asserts FAIL.
//!
//! AP#18 A/B result (the maker proved it; the verifier re-proves it):
//!
//!   * Reverting the measure-context arm (replacing the `if *id == root`
//!     viewport branch with the unconditional `style.size = Auto × Auto`)
//!     turns LEG 1 RED — the bare `MeasureLeaf` root commits its measured
//!     intrinsic (`80 × 24`) instead of the `200 × 60` viewport — AND
//!     turns LEG 5 RED (the centroid `(100, 30)` lands outside the
//!     `80 × 24` box → HOVER/ACTIVE never flip).
//!   * Reverting the `IntrinsicLeaf` arm (dropping its `if id == root`
//!     branch) turns LEG 2 RED — the bare `StubLeaf` root commits its
//!     `48 × 48` intrinsic instead of the viewport.
//!   * LEG 3 (the NON-root fence) stays GREEN under BOTH reverts: the
//!     rule fires ONLY at root, so a non-root leaf is byte-unchanged.
//!
//! ════════════════════════════════════════════════════════════════════
//!  REGISTRY
//! ════════════════════════════════════════════════════════════════════
//!
//! GREEN seam (`is_red = false`): lands + stays GREEN; the production-path
//! regression fence for the leaf-as-window-root viewport pin. DO NOT
//! `#[ignore]`, weaken, or delete. Registered under Phase 4.15 P4.15.18-c
//! (`docs/build/phase4.15/INDEX.md`).
//!
//! Run: `cargo nextest run -p openapp-widget --features __test-support \
//!        -E 'binary(/seam_p415_leaf_root_viewport_pin/)'`

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{EventResult, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_widget::{
    pseudo, AlignItems, EventCtx, FlexDirection, PaintCtx, Renderable, Runtime,
    TaffyStyleContribution, Widget,
};

// ── Fixtures ────────────────────────────────────────────────────────
//
// Two driver-independent leaf fixtures, one per missed arm:
//
//   * `MeasureLeaf` overrides `measure_context` (Mechanism B, the
//     reconcile loop's `measure.is_some()` arm) — the SHAPE of `Text` /
//     `ChipGroup` / `Button` / `TextField` / `Slider`. As a non-root it
//     resolves to its measured intrinsic; as a root it must take the
//     viewport.
//   * `IntrinsicStub` carries an `IntrinsicLeaf` contribution
//     (Mechanism A, `style_from_contribution`'s `C::IntrinsicLeaf` arm) —
//     the SHAPE of `Avatar` / `Badge` / `ProgressSpinner`.
//
// Neither concrete widget (`Button` / `Avatar`) is reachable here:
// they live in `openapp-widgets`, the inverted-dep crate ABOVE this one.
// Exercising the bare `shadow.rs` arms by their CONTRACT (the
// `measure_context` / `taffy_style_contribution` hooks) is exactly the
// production path the reconciler walks — no concrete-widget coupling.

/// A measure-context leaf. Its `measure_context` returns a fixed
/// `MEASURE_INTRINSIC` at any proposed width (the simplest content-sized
/// shape). Hit-testable (a finite paint body); `is_focusable` so the
/// hit-test leg exercises a real interactive leaf. Models `Button`.
struct MeasureLeaf;

const MEASURE_INTRINSIC: Size = Size {
    width: 80.0,
    height: 24.0,
};

impl Renderable for MeasureLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for MeasureLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // The HOVER/ACTIVE bits the hit-test leg asserts are set by the
        // runtime's hit-test arms (`runtime.rs` MouseMove/MouseDown),
        // NOT by this handler — so `Ignored` is correct and the leg
        // measures the GEOMETRY consequence, not handler behavior.
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }

    fn type_name(&self) -> &'static str {
        "MeasureLeaf"
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        // Width-independent intrinsic (`Text`-shaped contract): the
        // measure callback returns the same `Size` at any proposed width.
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed = input.width;
            let size = { MEASURE_INTRINSIC };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

/// An `IntrinsicLeaf` fixture — a fixed, theme-/width-independent
/// intrinsic carried as a `TaffyStyleContribution::IntrinsicLeaf`.
/// Models `Avatar` / `Badge` / `ProgressSpinner`.
struct IntrinsicStub;

const INTRINSIC_LEAF_SIZE: Size = Size {
    width: 48.0,
    height: 48.0,
};

impl Renderable for IntrinsicStub {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for IntrinsicStub {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "IntrinsicStub"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(INTRINSIC_LEAF_SIZE))
    }
}

/// A plain `Auto × Auto` container (a `FlexContainer` Column) whose
/// `children()` reads a shared store. Used as the NON-root fence's root:
/// it pins to the viewport (the container-root arm, UNCHANGED), and the
/// leaf CHILD under it stays intrinsic. Models a `Column` body wrapping a
/// single widget.
struct ColumnLike {
    children: std::rc::Rc<std::cell::RefCell<Vec<WidgetId>>>,
}
impl Renderable for ColumnLike {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ColumnLike {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ColumnLike"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.children.borrow().iter().copied());
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(
            TaffyStyleContribution::flex(FlexDirection::Column).with_align(AlignItems::Start), // P4.15.18-d — new optional cross-fill channel; OFF = byte-identical.
        )
    }
}

// ── Helpers ─────────────────────────────────────────────────────────

/// The viewport every leg lays out to. Chosen so the FULL viewport is
/// strictly LARGER than either leaf's intrinsic (`80 × 24` measure /
/// `48 × 48` intrinsic) on BOTH axes — so a viewport-pinned root is
/// UNAMBIGUOUSLY distinguishable from a collapsed-intrinsic root, and the
/// centroid `(100, 30)` lands inside the viewport but OUTSIDE either
/// intrinsic box at `(0,0)`.
const VIEWPORT: Size = Size {
    width: 200.0,
    height: 60.0,
};

/// The viewport centroid — inside the `200 × 60` viewport, OUTSIDE the
/// `80 × 24` measure intrinsic and the `48 × 48` intrinsic-leaf box (both
/// anchored at `(0,0)`).
const CENTROID: Point = openapp_geo::space::Point::new(100.0, 30.0);

fn new_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(
        std::num::NonZeroU64::new(seed.max(1)).unwrap(),
    ))
}

fn bounds_of(
    rt: &Runtime,
    id: WidgetId,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    rt.bounds_for_test_support()
        .get(id)
        .expect("the layout pass commits a bounds entry for every solved node")
}

fn approx(actual: f32, expected: f32, what: &str) {
    assert!(
        (actual - expected).abs() < 0.5,
        "{what}: expected ~{expected}, got {actual}"
    );
}

// ════════════════════════════════════════════════════════════════════
//  LEG 1 — a measure-context leaf AS ROOT pins to the viewport.
//
//  Bare `MeasureLeaf` `set_root` → its committed box is the FULL viewport
//  (`200 × 60` at origin `(0,0)`), NOT its `80 × 24` measured intrinsic.
//  Pre-fix (AP#18 revert): the `measure.is_some()` arm left the root
//  `Auto × Auto` → the solve sized it from the measure callback at its
//  intrinsic → `80 × 24` at `(0,0)` — RED.
// ════════════════════════════════════════════════════════════════════

#[test]
fn measure_context_leaf_as_root_pins_to_viewport() {
    let mut rt = new_runtime(8401);
    let id = rt.arena_mut().insert_dyn(Box::new(MeasureLeaf)).0;
    rt.set_root(id);
    rt.layout(VIEWPORT);

    let b = bounds_of(&rt, id);
    approx(b.origin.x, 0.0, "measure-leaf root origin.x");
    approx(b.origin.y, 0.0, "measure-leaf root origin.y");
    approx(
        b.size.width,
        VIEWPORT.width,
        "measure-leaf root WIDTH == viewport (not the 80 measured intrinsic). \
         If this is ~80, the measure-context arm did not honor `id == root` \
         (P4.15.18-c regression).",
    );
    approx(
        b.size.height,
        VIEWPORT.height,
        "measure-leaf root HEIGHT == viewport (not the 24 measured intrinsic). \
         If this is ~24, the measure-context arm did not honor `id == root` \
         (P4.15.18-c regression).",
    );
}

// ════════════════════════════════════════════════════════════════════
//  LEG 2 — an `IntrinsicLeaf` leaf AS ROOT pins to the viewport.
//
//  Bare `IntrinsicStub` `set_root` → committed box == the viewport, NOT
//  its `48 × 48` intrinsic. Pre-fix (AP#18 revert): the `C::IntrinsicLeaf`
//  arm committed `Length(48) × Length(48)` for the root → `48 × 48` at
//  `(0,0)` — RED.
// ════════════════════════════════════════════════════════════════════

#[test]
fn intrinsic_leaf_as_root_pins_to_viewport() {
    let mut rt = new_runtime(8402);
    let id = rt.arena_mut().insert_dyn(Box::new(IntrinsicStub)).0;
    rt.set_root(id);
    rt.layout(VIEWPORT);

    let b = bounds_of(&rt, id);
    approx(b.origin.x, 0.0, "intrinsic-leaf root origin.x");
    approx(b.origin.y, 0.0, "intrinsic-leaf root origin.y");
    approx(
        b.size.width,
        VIEWPORT.width,
        "intrinsic-leaf root WIDTH == viewport (not the 48 intrinsic). \
         If this is ~48, the `C::IntrinsicLeaf` arm did not honor \
         `id == root` (P4.15.18-c regression).",
    );
    approx(
        b.size.height,
        VIEWPORT.height,
        "intrinsic-leaf root HEIGHT == viewport (not the 48 intrinsic). \
         If this is ~48, the `C::IntrinsicLeaf` arm did not honor \
         `id == root` (P4.15.18-c regression).",
    );
}

// ════════════════════════════════════════════════════════════════════
//  LEG 3 — a NON-root leaf STAYS intrinsic (the rule fires ONLY at root).
//
//  The no-off-root-change fence. A `ColumnLike` container root (pins to
//  the viewport — the UNCHANGED container-root arm) holds a `MeasureLeaf`
//  AND an `IntrinsicStub` child. Each child's committed box is its
//  intrinsic (`80 × 24` / `48 × 48`), UNCHANGED by this card. This leg is
//  byte-identical pre/post-fix (under either AP#18 revert it stays GREEN).
// ════════════════════════════════════════════════════════════════════

#[test]
fn non_root_leaves_stay_intrinsic() {
    let mut rt = new_runtime(8403);
    let store: std::rc::Rc<std::cell::RefCell<Vec<WidgetId>>> =
        std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let root = rt
        .arena_mut()
        .insert_dyn(Box::new(ColumnLike {
            children: std::rc::Rc::clone(&store),
        }))
        .0;
    let measure_child = rt.arena_mut().insert_dyn(Box::new(MeasureLeaf)).0;
    let intrinsic_child = rt.arena_mut().insert_dyn(Box::new(IntrinsicStub)).0;
    store.borrow_mut().push(measure_child);
    store.borrow_mut().push(intrinsic_child);
    rt.set_root(root);
    rt.layout(VIEWPORT);

    // The container ROOT pins to the viewport (the UNCHANGED container-root
    // arm — proves the container path is unaffected by this card).
    let rb = bounds_of(&rt, root);
    approx(
        rb.size.width,
        VIEWPORT.width,
        "container root WIDTH == viewport",
    );
    approx(
        rb.size.height,
        VIEWPORT.height,
        "container root HEIGHT == viewport",
    );

    // The measure-context CHILD stays its measured intrinsic width
    // (`Auto × Auto` content leaf resolved by the solve) — UNCHANGED.
    let mb = bounds_of(&rt, measure_child);
    approx(
        mb.size.width,
        MEASURE_INTRINSIC.width,
        "NON-root measure leaf stays its 80 measured intrinsic width \
         (the root pin must NOT leak to a non-root leaf — off-root \
         byte-unchanged fence)",
    );
    approx(
        mb.size.height,
        MEASURE_INTRINSIC.height,
        "NON-root measure leaf stays its 24 measured intrinsic height",
    );

    // The `IntrinsicLeaf` CHILD stays its `48 × 48` intrinsic — UNCHANGED.
    let ib = bounds_of(&rt, intrinsic_child);
    approx(
        ib.size.width,
        INTRINSIC_LEAF_SIZE.width,
        "NON-root intrinsic leaf stays its 48 intrinsic width \
         (off-root byte-unchanged fence)",
    );
    approx(
        ib.size.height,
        INTRINSIC_LEAF_SIZE.height,
        "NON-root intrinsic leaf stays its 48 intrinsic height",
    );
}

// ════════════════════════════════════════════════════════════════════
//  LEG 4 — AP#18 revert-replay (documented; the verifier re-proves).
//
//  This leg DOCUMENTS the A/B result the maker proved by hand; it is not
//  a runtime assertion (the production code is committed in the GREEN
//  state). See the module banner "AP#18 A/B result". The verifier
//  re-runs the revert: dropping EITHER `if id == root` branch in
//  `shadow.rs` turns LEG 1 (measure) or LEG 2 (intrinsic) RED — the leaf
//  root collapses back to its intrinsic — while LEG 3 stays GREEN. The
//  assertion below is a structural reminder that the witness's RED-ness
//  is GATED on the production pin, never on a shim.
// ════════════════════════════════════════════════════════════════════

// The masking-proofs are expressed as COMPILE-TIME `const` assertions
// (stronger than a runtime check — the witness fails to BUILD if any
// fixture geometry is chosen that would let the AP#18 revert pass
// silently). They gate the legs above so a future maintainer cannot
// neuter the witness by tweaking a constant:
//
//   * the two intrinsics are STRICTLY smaller than the viewport on both
//     axes → a collapsed-intrinsic root (the AP#18 revert) is
//     unambiguously distinguishable from a viewport-pinned root (LEGs
//     1/2 turn RED on revert; if an intrinsic equaled the viewport the
//     revert would be invisible);
//   * the centroid (LEG 5) lands OUTSIDE both intrinsic boxes anchored at
//     `(0,0)` but INSIDE the viewport → the hit-test leg cannot pass with
//     a collapsed root (no false green).
const _: () = assert!(
    MEASURE_INTRINSIC.width < VIEWPORT.width && MEASURE_INTRINSIC.height < VIEWPORT.height,
    "the measure intrinsic must be strictly inside the viewport so the AP#18 revert is observable",
);
const _: () = assert!(
    INTRINSIC_LEAF_SIZE.width < VIEWPORT.width && INTRINSIC_LEAF_SIZE.height < VIEWPORT.height,
    "the intrinsic-leaf size must be strictly inside the viewport so the AP#18 revert is observable",
);
const _: () = assert!(
    CENTROID.x > MEASURE_INTRINSIC.width || CENTROID.y > MEASURE_INTRINSIC.height,
    "the centroid must be outside the measure intrinsic box",
);
const _: () = assert!(
    CENTROID.x > INTRINSIC_LEAF_SIZE.width || CENTROID.y > INTRINSIC_LEAF_SIZE.height,
    "the centroid must be outside the intrinsic-leaf box",
);
const _: () = assert!(
    CENTROID.x < VIEWPORT.width && CENTROID.y < VIEWPORT.height,
    "the centroid must be inside the viewport",
);

/// LEG 4 — AP#18 revert-replay. The A/B result is proven by the maker +
/// re-proven by the verifier (see the module banner "AP#18 A/B result"
/// and the LEG 4 header): dropping EITHER `if id == root` branch in
/// `shadow.rs` turns LEG 1 (measure) or LEG 2 (intrinsic) RED while LEG 3
/// stays GREEN. The masking-proof PRECONDITIONS that make that revert
/// OBSERVABLE (intrinsics strictly inside the viewport; the centroid
/// outside both intrinsic boxes but inside the viewport) are enforced at
/// COMPILE TIME by the `const _: () = assert!(..)` items above — the
/// witness fails to BUILD if a future maintainer tweaks a fixture
/// constant in a way that would let a collapsed root pass silently. This
/// `#[test]` is the leg's roster entry; the compile-time guards above are
/// its teeth.
#[test]
fn ap18_revert_replay_documented() {
    // Intentionally body-light: the masking-proof is the `const`-assert
    // block above (compile-time enforced). If this binary built, the
    // fixture geometry is revert-observable by construction.
}

// ════════════════════════════════════════════════════════════════════
//  LEG 5 — the HIT-TEST leg (the real-app blast).
//
//  A bare `MeasureLeaf` `set_root` + layout, then a centroid `MouseMove`
//  followed by `MouseDown` → the arena's HOVER then ACTIVE bit on the
//  leaf is SET (the production hit-test resolves the centroid to the
//  viewport-pinned leaf root). Pre-fix the centroid `(100, 30)` is
//  OUTSIDE the collapsed `80 × 24` intrinsic box → no hit → bits never
//  flip → RED. This leg pins the PRODUCTION CONSEQUENCE (hit-test /
//  hover / click routing), not just the committed geometry.
//
//  Note: the runtime's MouseMove/MouseDown arms (`runtime.rs`) set
//  HOVER/ACTIVE from the `hit_test` leaf directly — the bit flip is a
//  function of the committed bounds, NOT the widget's `handle` return.
//  So this leg measures the geometry's hit-test consequence cleanly.
// ════════════════════════════════════════════════════════════════════

#[test]
fn centroid_event_on_leaf_root_resolves_to_the_leaf() {
    let mut rt = new_runtime(8404);
    let id = rt.arena_mut().insert_dyn(Box::new(MeasureLeaf)).0;
    rt.set_root(id);
    rt.layout(VIEWPORT);

    // Pre-event sanity: no bits set on a fresh runtime.
    assert_eq!(
        rt.arena().pseudo_state_bits(id),
        0,
        "pre-event: a fresh leaf root has no pseudo-state bits set"
    );

    // MouseMove at the viewport centroid → HOVER. Only lands if the root
    // box is the viewport (the fix); the collapsed-intrinsic box (pre-fix)
    // does not contain (100, 30).
    let _ = rt.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: CENTROID,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    assert_eq!(
        rt.arena().pseudo_state_bits(id) & pseudo::HOVER,
        pseudo::HOVER,
        "after MouseMove at the viewport centroid: HOVER set on the leaf \
         root. If this is 0, the centroid missed the leaf's box — the \
         leaf root collapsed to its intrinsic (P4.15.18-c regression: the \
         hit-test/hover routing break for a single-widget body)."
    );

    // MouseDown at the centroid → ACTIVE (HOVER stays).
    let _ = rt.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: CENTROID,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    assert_eq!(
        rt.arena().pseudo_state_bits(id) & pseudo::ACTIVE,
        pseudo::ACTIVE,
        "after MouseDown at the viewport centroid: ACTIVE set on the leaf \
         root (the press hit-test resolved to the leaf). If this is 0, the \
         leaf root collapsed and the press missed."
    );
    assert_eq!(
        rt.arena().pseudo_state_bits(id) & pseudo::HOVER,
        pseudo::HOVER,
        "after MouseDown: HOVER stays set"
    );
}
