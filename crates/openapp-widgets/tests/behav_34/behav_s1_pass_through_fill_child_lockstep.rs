//! **S1 — transparent-wrapper pass-through: GREEN COVERAGE SEAM (is_red = false).**
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  GREEN COVERAGE SEAM — NOT an INTENTIONAL-RED witness
//! ════════════════════════════════════════════════════════════════════════════
//!
//! Sizing-SSOT entry **S1** makes a transparent reactive wrapper
//! (`dynamic()`/`dynamic`/`dynamic`, and
//! `show`/`suspend`/`loadable` which each wrap a `ReactiveBranch`) hug or fill
//! per its BUILT CHILD instead of unconditionally growing. The behavioural
//! FLIP — a `dynamic(-> hug_leaf)` that today balloons to grow-1 but must hug
//! after the fix — lives in the SEPARATE `is_red = true` witness (the cadence
//! header case). THIS file is its GREEN companion + parity seam: it pins the
//! behaviours that hold in BOTH worlds (pre- and post-fix) by design, so its
//! value is LOCKSTEP COVERAGE, not a behavioural flip. It STAYS GREEN across
//! the transition and gates the S1 cards by mutation-resistance — each arm is
//! authored so a specific production MUTANT flips it RED.
//!
//! The three seams S1 wires (per the plan):
//!   1. a `pass_through: bool` discriminator on
//!      `TaffyStyleContribution::FillContainer` (layout.rs), set `true` only at
//!      `Dynamic`/`ReactiveBranch::taffy_style_contribution` (reactive.rs) and
//!      `false` at all 9 openapp-widgets emitters (container/selectable_row/…);
//!   2. a resolver in `ShadowTree::reconcile` (shadow.rs) that, for a
//!      pass_through node, composes the ARENA child's per-physical-axis intent
//!      (fills-width ⇔ grow>0 in the wrapper-Row; fills-height ⇔ align_self≠Start)
//!      and maps it onto the wrapper's `flex_grow`;
//!   3. the detached-path SSOT parity — the openapp-widget
//!      `family_sizing_defaults` table (shadow.rs; the post-40 home of the
//!      deleted `flex_helper::family_default_flex` hand-mirror) gains a
//!      `FillContainer { pass_through: true }` DETACHED arm returning the HUG
//!      base `(0.0, 1.0, Some(Stretch))`, pinned EQUAL to
//!      the arena resolver's childless fallback (a detached-built wrapper's
//!      child is unminted pre-registration, so its intent is unknowable there —
//!      the childless-fallback equality is the parity contract).
//!
//! Because the `pass_through` field and the new `family_sizing_defaults` arm
//! are POST-fix surface, this file references NEITHER directly (that would
//! source-presence-RED it and contradict is_red = false). Every arm drives PUBLIC,
//! HEAD-stable APIs (`dynamic`, `container`, `row`, `Sizable`, the CARD-B
//! detached↔arena parity harness).
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  THE ARMS AND THE MUTANT EACH KILLS
//! ─────────────────────────────────────────────────────────────────────────────
//!
//!  (a) `pass_through_fill_child_propagates_grow`
//!      A `dynamic(-> container())` (a NESTED fill-intent `FillContainer`
//!      child) in a 600px row beside a 100px sibling still commits w≈500. This
//!      is the deliberate CONTRAST to the RED hug-child witness: a fill child
//!      keeps the wrapper filling in both worlds (pre-fix: unconditional
//!      grow-1; post-fix: the resolver walks to the fill child → fills-width →
//!      grow-1). MUTANT KILLED: "hardcode pass_through → hug" (grow-0 regardless
//!      of child) — the wrapper would collapse to the child's ~0 intrinsic and
//!      the assert (≈500) REDs. So the resolver must genuinely CONSULT the
//!      built child, not blanket-hug pass_through nodes.
//!
//!  (b) `declared_flex_grow_zero_overrides_resolved_base`
//!      `declared_fill_overrides_resolved_base`
//!      `.flex_grow(0.0).align_self(Start)` pins the wrapper to its 60×40
//!      content; `.fill()` spans its parent. Declared `Sizing` overrides (the
//!      W1b `apply_declared_flex_overrides` overlay, landed in card C1) must win
//!      OVER the S1-resolved base in both worlds. MUTANT KILLED: "overlay
//!      reorder" — if S1 composed the resolved base OVER the declared overlay
//!      (instead of the overlay Some-gated over the base), `.flex_grow(0.0)`
//!      would be overwritten back to grow-1 (wrapper steals 500, not 60 → RED)
//!      and `.fill()` would be lost (wrapper hugs, not spans → RED).
//!
//!  (c) `detached_arena_fill_family_base_lockstep`
//!      The CARD-B parity idiom (arena `lay_out_row` vs detached
//!      `ctx.paint_detached`) on the `FillContainer` FAMILY base that S1's
//!      `family_sizing_defaults` split must PRESERVE for the 9 non-pass_through
//!      emitters: an unsized `container()` and a `container().fill()` fill the
//!      row's slack AND stretch the cross axis IDENTICALLY through both paths
//!      (grow-1 / shrink-1 / align_self Stretch). MUTANT KILLED: "detached-path
//!      drift" — when S1 splits the `FillContainer` arm of the shared
//!      `family_sizing_defaults` table into pass_through-vs-not, a
//!      mutant that reroutes the DELIBERATE container into the new hug arm (or
//!      drops the `Stretch`) makes the detached container hug/top-align while
//!      the arena container fills/stretches → the two paths DIVERGE and the
//!      parity REDs. `Dynamic` itself paints NOTHING on the detached inline path
//!      (its `paint` is a no-op — it renders only via the arena `children()`
//!      recursion), so the detached SSOT is exercised through the fill-FAMILY
//!      emitters, which is exactly the arm the split edits.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  AP#18 note / DO-NOT
//!
//! This seam is GREEN at HEAD and MUST STAY GREEN once S1 lands (reverting the
//! S1 production diff must leave it GREEN too — it pins the invariant across the
//! transition, not the flip). Its guarantee is the documented mutation-
//! resistance above: applying any listed MUTANT to the S1 production wiring must
//! flip the named arm RED. DO NOT delete, `#[ignore]`, or weaken/invert these
//! asserts. If an arm goes RED, the S1 wiring broke an invariant — fix the
//! wiring, not the test.
//!
//! Registry: `docs/build/sizing-ssot/INDEX.md` (entry S1 — GREEN seam).

#![forbid(unsafe_code)]

use openapp_geo::{BoxConstraints, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Color, Paint};
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::WindowId;
use openapp_widget::{dynamic, Dimension, Dynamic, Runtime, SelfAlign, Sizable, WidgetApp};
use openapp_widgets::Styled;
use openapp_widgets::{container, row, Row};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box, MockPainter, PaintCall};

/// Tolerance for float Rect comparisons (logical px). Taffy rounds to whole
/// pixels; far smaller than every signal here (the 500-vs-60 width split, the
/// 200-vs-40 cross-axis hug, the 100 sibling pin, the 40-vs-160 fill split).
const EPS: f32 = 1.0;

/// Read a node's committed bounds rect from the runtime sidecar.
fn bounds_of(rt: &Runtime, id: WidgetId) -> Rect {
    rt.bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| panic!("no bounds entry for id {}", id.raw().get()))
}

/// Build the app root (a 600×200 row: fixed 100×40 leaf + the `Dynamic` under
/// test), tick it laid-out, and return `(dynamic_bounds, leading_sibling_bounds)`.
fn measure_row_arm(make_dynamic: impl FnOnce() -> Dynamic<i32> + Send + 'static) -> (Rect, Rect) {
    on_main(move || {
        let dynamic_node = make_dynamic();
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(
                row()
                    .width(Dimension::Px(600.0))
                    .height(Dimension::Px(200.0))
                    .child(test_box(100.0, 40.0))
                    .child(dynamic_node),
            )
        });
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let root_id = rt.root().expect("root mounted");
        let dyn_id = rt
            .find(openapp_platform::query::Query::of::<Dynamic<i32>>())
            .into_iter()
            .next()
            .expect("Dynamic<i32> node in arena");
        let mut boxes = Vec::new();
        {
            boxes.extend(
                (rt).find(openapp_platform::query::Query::type_name("TestBox").in_subtree(root_id)),
            );
        };
        let sibling_id = *boxes.first().expect("leading sibling TestBox");
        (bounds_of(rt, dyn_id), bounds_of(rt, sibling_id))
    })
}

// ─────────────────────────────────────────────────────────────────────────────
//  ARM (a) — pass-through FILL child keeps the wrapper filling (both worlds)
// ─────────────────────────────────────────────────────────────────────────────

/// A `dynamic(-> container())` wraps a NESTED fill-intent `FillContainer`
/// child; in a 600px row beside a 100px sibling the wrapper still commits
/// w≈500. GREEN both worlds (pre-fix: unconditional grow-1; post-fix: the
/// resolver walks to the fill child → fills-width → grow-1). Kills the
/// "hardcode pass_through → hug" mutant (which would collapse the wrapper to
/// the child's ~0 intrinsic).
#[test]
fn pass_through_fill_child_propagates_grow() {
    let (dyn_r, sib_r) =
        measure_row_arm(|| dynamic(openapp_signals::derived(|| 0_i32), (), |_, _| container()));
    assert!(
        (dyn_r.size.width - 500.0).abs() <= EPS,
        "a dynamic wrapping a FILL-intent container() must keep filling the free \
         500px (a fill child propagates fill in BOTH worlds); a resolver that \
         blanket-hugs pass_through nodes would collapse it. got width = {}",
        dyn_r.size.width,
    );
    assert!(
        (sib_r.size.width - 100.0).abs() <= EPS,
        "leading sibling must keep its intrinsic 100px; got {}",
        sib_r.size.width,
    );
}

// ─────────────────────────────────────────────────────────────────────────────
//  ARM (b) — declared Sizing overrides win OVER the S1-resolved base
// ─────────────────────────────────────────────────────────────────────────────

/// `.flex_grow(0.0).align_self(Start)` pins the wrapper to its 60×40 content on
/// BOTH axes; the sibling STILL reads 100 (band-aid immunity: a uniform-width
/// collapse cannot satisfy both the 60 and the 100). Kills the "overlay
/// reorder" mutant — a resolved base composed OVER the declared overlay would
/// re-inflate grow to 1 (wrapper steals 500, not 60).
#[test]
fn declared_flex_grow_zero_overrides_resolved_base() {
    let (dyn_r, sib_r) = measure_row_arm(|| {
        dynamic(openapp_signals::derived(|| 0_i32), (), |_, _| {
            test_box(60.0, 40.0)
        })
        .flex_grow(0.0)
        .align_self(SelfAlign::Start)
    });
    assert!(
        (dyn_r.size.width - 60.0).abs() <= EPS,
        ".flex_grow(0.0) must win over the resolved base and pin the wrapper to \
         its 60px content width (no steal). got width = {}",
        dyn_r.size.width,
    );
    assert!(
        (dyn_r.size.height - 40.0).abs() <= EPS,
        ".align_self(Start) must win over the family Stretch and let the wrapper \
         hug its 40px content height (not stretch to the 200px cross axis). got \
         height = {}",
        dyn_r.size.height,
    );
    assert!(
        (sib_r.size.width - 100.0).abs() <= EPS,
        "leading sibling must STILL read 100px (band-aid immunity). got {}",
        sib_r.size.width,
    );
}

/// `.fill()` as a `container()`'s single child SPANS the container on both axes.
/// Kills the "overlay reorder" mutant — a resolved base composed OVER the
/// declared overlay would drop the `.fill()` grow (wrapper hugs, not spans).
#[test]
fn declared_fill_overrides_resolved_base() {
    let (dyn_r, parent_r) = on_main(|| {
        let app = WidgetApp::new_once(|| {
            WidgetApp::root(
                container()
                    .width(Dimension::Px(400.0))
                    .height(Dimension::Px(300.0))
                    .body(
                        dynamic(openapp_signals::derived(|| 0_i32), (), |_, _| {
                            test_box(20.0, 20.0)
                        })
                        .fill(),
                    ),
            )
        });
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let root_id = rt.root().expect("root mounted");
        let dyn_id = rt
            .find(openapp_platform::query::Query::of::<Dynamic<i32>>())
            .into_iter()
            .next()
            .expect("Dynamic<i32> node in arena");
        (bounds_of(rt, dyn_id), bounds_of(rt, root_id))
    });
    assert!(
        (dyn_r.size.width - parent_r.size.width).abs() <= EPS
            && (parent_r.size.width - 400.0).abs() <= EPS,
        ".fill() must span the container width (400px). wrapper w = {}, parent w = {}",
        dyn_r.size.width,
        parent_r.size.width,
    );
    assert!(
        (dyn_r.size.height - parent_r.size.height).abs() <= EPS
            && (parent_r.size.height - 300.0).abs() <= EPS,
        ".fill() must span the container height (300px). wrapper h = {}, parent h = {}",
        dyn_r.size.height,
        parent_r.size.height,
    );
}

// ─────────────────────────────────────────────────────────────────────────────
//  ARM (c) — detached↔arena FillContainer-family base lockstep (CARD-B idiom)
// ─────────────────────────────────────────────────────────────────────────────

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 80.0,
};

/// Fixed sibling fill (A) and grow-fill child fill (B), distinct so a child's
/// painted box is identifiable in the detached op stream.
const A: Color = Color::from_rgba_u32(0xFF_A0_10_10);
const B: Color = Color::from_rgba_u32(0xFF_10_A0_10);

fn viewport_c() -> BoxConstraints {
    BoxConstraints {
        min: Size::default(),
        max: VIEWPORT,
    }
}

/// The painted `FillRrect`/`FillRect` rect for the given solid fill, if any.
fn fill_rect_for(mock: &MockPainter, color: Color) -> Option<Rect> {
    mock.calls.iter().find_map(|call| match call {
        PaintCall::FillRrect { rect, paint, .. } | PaintCall::FillRect { rect, paint } => {
            match paint {
                Paint::Solid(pc) if *pc == color => Some(*rect),
                _ => None,
            }
        }
        _ => None,
    })
}

fn approx_rect(a: Rect, b: Rect) -> bool {
    (a.origin.x - b.origin.x).abs() <= EPS
        && (a.origin.y - b.origin.y).abs() <= EPS
        && (a.size.width - b.size.width).abs() <= EPS
        && (a.size.height - b.size.height).abs() <= EPS
}

/// The FillContainer FAMILY base (grow-1 / shrink-1 / align_self Stretch) that
/// S1's `family_sizing_defaults` split MUST preserve for the 9 non-pass_through
/// emitters. An unsized `container()` and a `container().fill()` fill the row's
/// slack (grow) AND stretch the cross axis (Stretch) IDENTICALLY through the
/// arena reconciler and the detached ephemeral solve. Kills the "detached-path
/// drift" mutant: rerouting the deliberate container into the new hug arm (or
/// dropping the Stretch) makes the detached box diverge from the arena box.
#[test]
fn detached_arena_fill_family_base_lockstep() {
    // Case 1 — unsized container() = the PURE FillContainer family default.
    assert_fill_family_parity("unsized-fill-family", || {
        row()
            .gap(0.0)
            .child(
                container()
                    .background(Paint::Solid(A))
                    .width(40.0)
                    .height(40.0),
            )
            .child(container().background(Paint::Solid(B)))
    });
    // Case 2 — container().fill() = the family default made explicit (also
    // confirms the declared overlay composes onto the SAME base in both paths).
    assert_fill_family_parity("explicit-fill", || {
        row()
            .gap(0.0)
            .child(
                container()
                    .background(Paint::Solid(A))
                    .width(40.0)
                    .height(40.0),
            )
            .child(container().background(Paint::Solid(B)).fill())
    });
}

/// Assert the two children of `build`'s row solve to IDENTICAL rects through
/// the arena reconciler and the detached path, AND that the fill child actually
/// grows (w≈160) and stretches the cross axis (h≈80) — so a both-worlds-wrong
/// collapse cannot pass.
fn assert_fill_family_parity(name: &str, build: impl Fn() -> Row + Send + Copy + 'static) {
    let (arena_rects, mock) = on_main(move || {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let arena = common::lay_out_row(build, viewport_c());
        let mut harness = common::mount(VIEWPORT, build);
        let mut mock = MockPainter::new();
        common::paint_frame_into(&mut harness, &mut mock);
        (arena.rects, mock)
    });

    assert_eq!(
        arena_rects.len(),
        2,
        "{name}: arena returned {} child rects, expected 2",
        arena_rects.len()
    );
    let a_arena = arena_rects[0];
    let b_arena = arena_rects[1];
    let a_det =
        fill_rect_for(&mock, A).unwrap_or_else(|| panic!("{name}: sibling painted no fill"));
    let b_det =
        fill_rect_for(&mock, B).unwrap_or_else(|| panic!("{name}: fill child painted no fill"));

    // Lockstep: the two paths must agree per child.
    assert!(
        approx_rect(a_arena, a_det),
        "{name}: fixed sibling DIVERGED arena-vs-detached.\n  arena    = {a_arena:?}\n  \
         detached = {b_det:?}",
    );
    assert!(
        approx_rect(b_arena, b_det),
        "{name}: FILL child DIVERGED arena-vs-detached — the S1 family_sizing_defaults \
         split must keep the non-pass_through FillContainer base at (grow 1, shrink 1, \
         Stretch) in the detached SSOT.\n  arena    = {b_arena:?}\n  detached = {b_det:?}",
    );

    // Absolute floor so both-wrong-together cannot slip through: the fill child
    // GROWS to absorb the row's 160px slack and STRETCHES to the 80px cross axis.
    assert!(
        (b_det.size.width - 160.0).abs() <= EPS,
        "{name}: the FillContainer family base must GROW the fill child to 160px \
         (grow-1). got width = {}",
        b_det.size.width,
    );
    assert!(
        (b_det.size.height - 80.0).abs() <= EPS,
        "{name}: the FillContainer family base must STRETCH the fill child to the \
         80px cross axis (align_self Stretch). got height = {}",
        b_det.size.height,
    );
    assert!(
        (a_det.size.width - 40.0).abs() <= EPS,
        "{name}: the fixed sibling must keep its declared 40px width. got {}",
        a_det.size.width,
    );
}
