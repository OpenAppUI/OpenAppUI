//! Behavioral witness — **`Dynamic<K>` is `Sizable`: a `dynamic(..)` pins/sizes
//! directly** (card C1).
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  WHAT THIS PINS
//! ════════════════════════════════════════════════════════════════════════════
//!
//! Before C1, `Dynamic<K>` (crates/openapp-widget/src/reactive.rs) had NO
//! sizing field, NO `impl Sizable`, and NO `layout_style` override — its ONLY
//! layout contribution was the `FillContainer` from `taffy_style_contribution`,
//! which the reconciler stamps `flex_grow: 1 / flex_shrink: 1 / align_self:
//! Stretch` (non-root). So a bare `dynamic(..)` dropped into a flex line
//! ABSORBS the free main-axis extent — silently stealing a sibling's share —
//! and the ONLY way to pin it was to wrap it in a
//! `container().flex_grow(0.0).child(dynamic(..))`.
//!
//! C1 gave `Dynamic` the same `Sizable` adoption `Container`/`Row` have (a
//! `sizing: Sizing` field + the 2 accessors + a `Widget::layout_style`
//! delegate); the declared `Sizing` composes OVER the wrapper's base via the
//! W1b overlay — so `.flex_grow(0.0)` / `.width(..)` / `.align_self(..)` /
//! `.fill()` pin a `dynamic(..)` DIRECTLY, no wrapper. Since **sizing-ssot-02
//! (S1)** the base itself is PASS-THROUGH: a bare `dynamic(..)` derives its
//! main-axis grow from its BUILT child per physical axis (hug child ⇒ hugs,
//! fill child ⇒ fills) instead of unconditionally growing.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  THE FOUR ARMS (all read off the LIVE arena bounds sidecar, EPS = 1.0)
//!
//!  a. PASS-THROUGH REGRESSION GUARD (INVERTED at sizing-ssot-02, the ONE
//!     declared re-bless — flip-to-new-contract, not a weaken) — a BARE
//!     `dynamic(-> test_box(60x40))` beside `test_box(100x40)` in
//!     `row().width(Px(600))` HUGS its built child's 60px width (it no longer
//!     absorbs the free 500px); sibling stays w≈100. Pre-02 this arm pinned
//!     the old ≈500 steal as the C1 regression guard; the acceptance gate for
//!     the flip is `redx_s1_dynamic_pass_through_hug.rs`, and THIS arm is the
//!     standing regression guard of the same hug contract now that it is green.
//!  b. `dynamic(..).flex_grow(0.0).align_self(Start)` in the SAME shape commits
//!     w≈60 (hugs content width) AND h≈40 (hugs content height, since align_self
//!     is declared non-Stretch); sibling stays w≈100 — a uniform-width
//!     regression cannot satisfy both the 60 and the 100.
//!  c. `dynamic(..).width(Px(200))` commits w=200 — the declared MAIN extent
//!     also zeroes its grow (CSZ-1), so it does NOT additionally absorb the free
//!     440px; sibling stays w≈100.
//!  d. `dynamic(..).fill()` as a `container()`'s single child SPANS the
//!     container on BOTH axes (the `Sizable::fill` contract holds for `Dynamic`
//!     itself as a flex child).
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  RED EVIDENCE (AP#15 SOURCE-PRESENCE idiom — HOUSE RULES)
//!
//! Arms b–d call `.flex_grow(..)` / `.align_self(..)` / `.width(..)` / `.fill()`
//! ON a `Dynamic<i32>`. Pre-fix `Dynamic` has NO `impl Sizable`, so the file
//! does not compile — the house SOURCE-PRESENCE RED idiom. Captured once at
//! HEAD (exit code read DIRECTLY, not through a pipe):
//!
//!   $ cargo test -p openapp-widgets --test behav_dynamic_sizable_pin --no-run
//!   exit = 101
//!   error[E0599]: no method named `flex_grow` found for struct `Dynamic<K>`
//!     in the current scope
//!   error[E0599]: no method named `width` found for struct `Dynamic<K>` ...
//!   error[E0599]: no method named `fill` found for struct `Dynamic<K>` ...
//!   (`.align_self(..)` is chained after `.flex_grow(..)`, so the compiler stops
//!    on the flex_grow failure before separately reporting it.)
//!
//! After C1 (`impl Sizable for Dynamic` + the `layout_style` delegate) all four
//! arms compile and pass. AP#18 revert-replay: reverting the production diff
//! re-REDs the file (compile failure); re-applying greens it. DO NOT weaken /
//! invert / `#[ignore]`.

#![forbid(unsafe_code)]

use openapp_geo::WidgetId;
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::WindowId;
use openapp_widget::{dynamic, Dimension, Dynamic, Runtime, SelfAlign, Sizable, WidgetApp};
use openapp_widgets::{container, row};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

/// Tolerance for floating-point Rect comparisons (logical px). Taffy rounds to
/// whole pixels; far smaller than every signal here (the 500-vs-60 width steal,
/// the 200-vs-40 cross-axis hug, the 100 sibling pin).
const EPS: f32 = 1.0;

/// Read a node's committed bounds rect from the runtime sidecar.
fn bounds_of(
    rt: &Runtime,
    id: WidgetId,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    rt.bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| panic!("no bounds entry for id {}", id.raw().get()))
}

/// Build the app root, tick it laid-out, and return `(dynamic_bounds,
/// leading_sibling_bounds)` for the arm-a/b/c row shape.
fn measure_row_arm(
    make_dynamic: impl FnOnce() -> Dynamic<i32> + Send + 'static,
) -> (
    openapp_geo::space::Rect<openapp_geo::space::Committed>,
    openapp_geo::space::Rect<openapp_geo::space::Committed>,
) {
    on_main(move || {
        // The SAME row shape across arms a/b/c: a 600×200 flex line whose FIRST
        // child is a fixed 100×40 leaf and whose SECOND is the `Dynamic` under
        // test. `.height(200)` gives the cross axis 160px of slack so the
        // Stretch-vs-hug height difference is observable in arm b.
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
            .first()
            .copied()
            .expect("Dynamic<i32> node in arena");
        let mut boxes = Vec::new();
        {
            boxes.extend(
                (rt).find(openapp_platform::query::Query::type_name("TestBox").in_subtree(root_id)),
            );
        };
        // The leading sibling is the FIRST TestBox in pre-order (the 100×40 one
        // is declared before the Dynamic's built 60×40 child).
        let sibling_id = *boxes.first().expect("leading sibling TestBox");
        (bounds_of(rt, dyn_id), bounds_of(rt, sibling_id))
    })
}

/// ARM A — PASS-THROUGH REGRESSION GUARD (inverted at sizing-ssot-02). A bare
/// `dynamic` HUGS its built child's main extent (pass-through: the reconciler
/// derives the wrapper's grow from the hug-natural `test_box` child); the
/// sibling keeps its 100px.
#[test]
fn bare_dynamic_hugs_built_child_width() {
    let (dyn_r, sib_r) = measure_row_arm(|| {
        dynamic(openapp_signals::derived(|| 0_i32), (), |_, _| {
            test_box(60.0, 40.0)
        })
    });
    assert!(
        (dyn_r.size.width - 60.0).abs() <= EPS,
        "S1 pass-through (sizing-ssot-02): a BARE dynamic in a 600px row beside \
         a 100px sibling must HUG its built child's 60px width, not absorb the \
         free 500px. got width = {}",
        dyn_r.size.width,
    );
    assert!(
        (sib_r.size.width - 100.0).abs() <= EPS,
        "leading sibling must keep its intrinsic 100px; got {}",
        sib_r.size.width,
    );
}

/// ARM B — `.flex_grow(0.0).align_self(Start)` pins the dynamic to its content
/// on BOTH axes: w≈60 (no longer steals) AND h≈40 (hugs, not Stretch), while
/// the sibling STILL reads 100 (band-aid immunity: a uniform-width collapse
/// cannot satisfy both the 60 and the 100).
#[test]
fn dynamic_flex_grow_zero_hugs_content_both_axes() {
    let (dyn_r, sib_r) = measure_row_arm(|| {
        dynamic(openapp_signals::derived(|| 0_i32), (), |_, _| {
            test_box(60.0, 40.0)
        })
        .flex_grow(0.0)
        .align_self(SelfAlign::Start)
    });
    assert!(
        (dyn_r.size.width - 60.0).abs() <= EPS,
        ".flex_grow(0.0) must pin the dynamic to its 60px content width (no \
         steal). got width = {}",
        dyn_r.size.width,
    );
    assert!(
        (dyn_r.size.height - 40.0).abs() <= EPS,
        ".align_self(Start) must let the dynamic hug its 40px content height \
         (not Stretch to the 200px cross axis). got height = {}",
        dyn_r.size.height,
    );
    assert!(
        (sib_r.size.width - 100.0).abs() <= EPS,
        "leading sibling must STILL read 100px (band-aid immunity). got {}",
        sib_r.size.width,
    );
}

/// ARM C — `.width(Px(200))` commits w=200; the declared MAIN extent zeroes its
/// grow (CSZ-1) so it does NOT additionally absorb the free 440px. Sibling
/// keeps 100.
#[test]
fn dynamic_declared_width_pins_and_zeroes_grow() {
    let (dyn_r, sib_r) = measure_row_arm(|| {
        dynamic(openapp_signals::derived(|| 0_i32), (), |_, _| {
            test_box(60.0, 40.0)
        })
        .width(Dimension::Px(200.0))
    });
    assert!(
        (dyn_r.size.width - 200.0).abs() <= EPS,
        ".width(Px(200)) must pin the dynamic to 200px (CSZ-1 zeroes the grow so \
         it does not also swallow the free 440px). got width = {}",
        dyn_r.size.width,
    );
    assert!(
        (sib_r.size.width - 100.0).abs() <= EPS,
        "leading sibling must keep 100px; got {}",
        sib_r.size.width,
    );
}

/// ARM D — `.fill()` as a `container()`'s single child SPANS the container on
/// both axes (the `Sizable::fill` grow-1 + shrink-1 + align_self-Stretch
/// contract holds for `Dynamic` itself as a flex child).
#[test]
fn dynamic_fill_spans_parent_container() {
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
            .first()
            .copied()
            .expect("Dynamic<i32> node in arena");
        (bounds_of(rt, dyn_id), bounds_of(rt, root_id))
    });
    assert!(
        (dyn_r.size.width - parent_r.size.width).abs() <= EPS
            && (parent_r.size.width - 400.0).abs() <= EPS,
        ".fill() must span the container width (400px). dynamic w = {}, parent w \
         = {}",
        dyn_r.size.width,
        parent_r.size.width,
    );
    assert!(
        (dyn_r.size.height - parent_r.size.height).abs() <= EPS
            && (parent_r.size.height - 300.0).abs() <= EPS,
        ".fill() must span the container height (300px). dynamic h = {}, parent \
         h = {}",
        dyn_r.size.height,
        parent_r.size.height,
    );
}
