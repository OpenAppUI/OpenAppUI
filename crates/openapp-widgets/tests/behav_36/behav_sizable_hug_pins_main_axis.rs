//! Behavioral witness — **`.hug()` pins a grow-by-default node at its content
//! size on the parent's MAIN axis, WITHOUT touching shrink or cross-axis
//! placement** (card C2).
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  WHAT THIS PINS
//! ════════════════════════════════════════════════════════════════════════════
//!
//! A `Container` (and any grow-by-default family node — `ScrollArea`) is
//! stamped `flex_grow: 1` by the reconciler, so a bare header/footer/pill
//! fights the body for a `Column`'s free main extent. (A `Dynamic`'s
//! `FillContainer` was in that list until **sizing-ssot-02**: a transparent
//! reactive wrapper now PASSES THROUGH its built child's intent — a hug child
//! hugs by default — so for a `Dynamic`, `.hug()` is an explicit declared
//! override on top of the derived base, not the only escape from grow-1.)
//! The pin move is `.flex_grow(0.0)`, which reads with a paragraph of comment
//! at every site. C2 adds the `.hug()` sugar (`self.flex_grow(0.0)`) — "size
//! to content on the parent's MAIN axis" — the inverse of `.fill()` for the
//! grow half ONLY.
//!
//! `.hug()` is deliberately NARROW, and the three non-arms below pin that:
//!   • it does NOT touch `flex_shrink` — a hugged header still COMPRESSES under
//!     overflow pressure (arm B);
//!   • it does NOT touch `align_self` — a hugged node still CROSS-STRETCHES, and
//!     `.hug().align_self(Center)` is the shrink-wrapped-chip idiom (arm C).
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  THE FOUR ARMS (all read off the LIVE arena bounds sidecar, EPS = 1.0)
//!
//!  A. In `column().height(300)` with two `container(test_box(100×30))`
//!     children, `.hug()` on the FIRST pins it to h≈30 (content) while the bare
//!     sibling GROWS to h≈270 — assert BOTH (a uniform collapse cannot satisfy
//!     30 AND 270, so the pair is band-aid immune).
//!  B. `.hug()` does NOT zero shrink: overflow the same column (two children
//!     content 200 each in a 300-tall column) — the hugged child still
//!     compresses BELOW its 200 content (h < 200).
//!  C. `.hug()` leaves cross-axis stretch intact: in a `column().width(260)`
//!     the hugged container commits w≈260 (still cross-stretches); adding
//!     `.align_self(Center)` shrink-wraps it to its 100 content width.
//!  D. `dynamic(..).hug()` in the C1 row shape commits w≈60 — the sugar
//!     reaches `Dynamic` too. (Post sizing-ssot-02 a bare hug-child dynamic
//!     ALREADY hugs via pass-through; this arm pins that the DECLARED `.hug()`
//!     channel keeps working on a wrapper — the W1b overlay composes it over
//!     the derived base.)
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  RED EVIDENCE (AP#15 SOURCE-PRESENCE idiom — HOUSE RULES)
//!
//! Every arm calls `.hug()` on a `Container`/`Dynamic`. Pre-fix `Sizable` has
//! NO `hug` default builder, so the file does not compile — the house
//! SOURCE-PRESENCE RED idiom. Captured once at HEAD (exit read DIRECTLY, not
//! through a pipe):
//!
//!   $ cargo test -p openapp-widgets --test behav_sizable_hug_pins_main_axis --no-run
//!   exit = 101
//!   error[E0599]: no method named `hug` found for struct `Container`
//!     in the current scope
//!   error[E0599]: no method named `hug` found for struct `Dynamic<K>` ...
//!
//! After C2 (`fn hug(self) -> Self { self.flex_grow(0.0) }` trait default) all
//! four arms compile and pass. AP#18 revert-replay: reverting the production
//! diff re-REDs the file (compile failure); re-applying greens it. DO NOT
//! weaken / invert / `#[ignore]`.

#![forbid(unsafe_code)]

use openapp_geo::WidgetId;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::WindowId;
use openapp_widget::{dynamic, Dimension, Dynamic, Runtime, SelfAlign, Sizable, WidgetApp};
use openapp_widgets::{column, container, row, text, Column, Row};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

/// Tolerance for floating-point Rect comparisons (logical px). Taffy rounds to
/// whole pixels; far smaller than every signal here (the 30-vs-270 height split,
/// the 260-vs-100 cross-axis stretch-vs-hug, the 500-vs-60 width steal).
const EPS: f32 = 1.0;

/// Read a node's committed bounds rect from the runtime sidecar.
fn bounds_of(rt: &Runtime, id: WidgetId) -> Rect {
    rt.bounds_for_test_support()
        .get(id)
        .unwrap_or_else(|| panic!("no bounds entry for id {}", id.raw().get()))
}

/// Build the `Column` app root, tick it laid-out, and return the committed
/// bounds of each DIRECT child of the root column, in declaration order.
fn measure_column_children(build: impl FnOnce() -> Column + Send + 'static) -> Vec<Rect> {
    on_main(move || {
        let app = WidgetApp::new_once(move || WidgetApp::root(build()));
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
        let mut kids = Vec::new();
        rt.arena()
            .get(root_id)
            .expect("root present")
            .children(&mut kids);
        kids.iter().map(|id| bounds_of(rt, *id)).collect()
    })
}

/// Build the `Row` app root, tick it laid-out, and return the committed bounds
/// of each DIRECT child of the root row, in declaration order.
fn measure_row_children(build: impl FnOnce() -> Row + Send + 'static) -> Vec<Rect> {
    on_main(move || {
        let app = WidgetApp::new_once(move || WidgetApp::root(build()));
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
        let mut kids = Vec::new();
        rt.arena()
            .get(root_id)
            .expect("root present")
            .children(&mut kids);
        kids.iter().map(|id| bounds_of(rt, *id)).collect()
    })
}

/// The multi-word string whose flex BASIS (natural one-line width) is well above
/// its min-content width (longest word) — so a `Container` wrapping it can shrink
/// its WIDTH below basis, unlike a fixed-content child whose content-min floor
/// (== basis) blocks all shrink. Long enough that its natural width far exceeds
/// the 300px pressure row (so a non-shrinking control OVERFLOWS it visibly).
const WRAPPY: &str = "the quick brown fox jumps over the lazy dog again and again";

/// ARM A — `.hug()` pins the first container to its 30px content height while
/// the bare sibling GROWS to absorb the free 270px. Assert BOTH (band-aid
/// immune: no uniform collapse can read 30 AND 270).
#[test]
fn hug_pins_main_axis_sibling_grows() {
    let rects = measure_column_children(|| {
        column()
            .height(Dimension::Px(300.0))
            .child(container().hug().body(test_box(100.0, 30.0)))
            .child(container().body(test_box(100.0, 30.0)))
    });
    assert_eq!(rects.len(), 2, "expected two direct column children");
    let (hugged, sibling) = (rects[0], rects[1]);
    assert!(
        (hugged.size.height - 30.0).abs() <= EPS,
        ".hug() must pin the header to its 30px content height (no grow). got \
         height = {}",
        hugged.size.height,
    );
    assert!(
        (sibling.size.height - 270.0).abs() <= EPS,
        "the bare (grow-1) sibling must absorb the free 270px. got height = {}",
        sibling.size.height,
    );
}

/// ARM B — `.hug()` does NOT touch `flex_shrink`: a hugged header still
/// COMPRESSES under overflow pressure.
///
/// # Why a wrapping `text`, and why differential
///
/// A `Container` wrapping a FIXED-size child (a `TestBox`) has a content-min
/// floor EQUAL to its flex basis, so flexbox shrink has no room and the box
/// cannot compress below content — a real, correct framework floor, NOT a hug
/// concern (probed: two 200px-content children in a 300px column BOTH hold 200).
/// A `Container` wrapping a WRAPPING `text` instead has content-min (longest
/// word) BELOW its basis (natural one-line width), so its WIDTH genuinely
/// shrinks under row overflow — the axis on which `flex_shrink` is observable.
///
/// The arm is DIFFERENTIAL against a `.hug().flex_shrink(0.0)` control under
/// IDENTICAL 300px-row pressure: the ONLY variable is `flex_shrink`. If `.hug()`
/// preserved shrink (correct), the hugged box compresses far below the control;
/// if `.hug()` erroneously ZEROED shrink, the two would be equal. So
/// `hug_w < control_w` is a genuine "shrink survived" signal, band-aid immune
/// and font-metric agnostic (no absolute width is asserted).
#[test]
fn hug_does_not_zero_shrink() {
    // (i) `.hug()` alone — shrink preserved.
    let hug_rects = measure_row_children(|| {
        row()
            .width(Dimension::Px(300.0))
            .height(Dimension::Px(100.0))
            .child(container().hug().body(text(WRAPPY)))
            .child(container().body(test_box(150.0, 40.0)))
    });
    let hug_w = hug_rects[0].size.width;

    // (ii) `.hug().flex_shrink(0.0)` control — shrink explicitly OFF, same
    // pressure. This box CANNOT compress, so it holds its natural basis and
    // overflows the 300px row.
    let control_rects = measure_row_children(|| {
        row()
            .width(Dimension::Px(300.0))
            .height(Dimension::Px(100.0))
            .child(container().hug().flex_shrink(0.0).body(text(WRAPPY)))
            .child(container().body(test_box(150.0, 40.0)))
    });
    let control_w = control_rects[0].size.width;

    assert!(
        control_w > 300.0,
        "sanity: the flex_shrink(0.0) control must hold its natural basis and \
         OVERFLOW the 300px row (proving shrink is what differs). got control \
         width = {}",
        control_w,
    );
    assert!(
        hug_w < control_w - EPS,
        ".hug() must leave flex_shrink intact — under identical overflow the \
         hugged box must compress FAR below the flex_shrink(0.0) control. got \
         hug width = {}, control width = {}",
        hug_w,
        control_w,
    );
}

/// ARM C — `.hug()` leaves `align_self` alone: in a 260px-wide column the
/// hugged container still CROSS-STRETCHES to w≈260, while `.hug().align_self(
/// Center)` shrink-wraps it to its 100px content width.
#[test]
fn hug_leaves_cross_axis_stretch_intact() {
    // (i) bare `.hug()` — cross-stretch survives.
    let rects = measure_column_children(|| {
        column()
            .width(Dimension::Px(260.0))
            .height(Dimension::Px(300.0))
            .child(container().hug().body(test_box(100.0, 30.0)))
            .child(container().body(test_box(100.0, 30.0)))
    });
    let hugged_stretched = rects[0];
    assert!(
        (hugged_stretched.size.width - 260.0).abs() <= EPS,
        ".hug() must NOT touch align_self — the hugged container must still \
         cross-stretch to the 260px column width. got width = {}",
        hugged_stretched.size.width,
    );

    // (ii) `.hug().align_self(Center)` — the shrink-wrapped-chip idiom.
    let rects = measure_column_children(|| {
        column()
            .width(Dimension::Px(260.0))
            .height(Dimension::Px(300.0))
            .child(
                container()
                    .hug()
                    .align_self(SelfAlign::Center)
                    .body(test_box(100.0, 30.0)),
            )
            .child(container().body(test_box(100.0, 30.0)))
    });
    let hugged_wrapped = rects[0];
    assert!(
        (hugged_wrapped.size.width - 100.0).abs() <= EPS,
        ".hug().align_self(Center) must shrink-wrap the chip to its 100px content \
         width. got width = {}",
        hugged_wrapped.size.width,
    );
}

/// ARM D — `dynamic(..).hug()` in the C1 row shape (600px row, 100px leading
/// sibling) commits w≈60 — the sugar reaches `Dynamic` too (no wrapper). Post
/// sizing-ssot-02 the bare wrapper already hugs a hug child (pass-through);
/// this pins the DECLARED `.hug()` override channel on top of that base.
#[test]
fn hug_pins_a_dynamic() {
    let dyn_w = on_main(|| {
        let app = WidgetApp::new_once(|| {
            WidgetApp::root(
                row()
                    .width(Dimension::Px(600.0))
                    .height(Dimension::Px(200.0))
                    .child(test_box(100.0, 40.0))
                    .child(
                        dynamic(openapp_signals::derived(|| 0_i32), (), |_, _| {
                            test_box(60.0, 40.0)
                        })
                        .hug(),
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
        let dyn_id = rt
            .find(openapp_platform::query::Query::of::<Dynamic<i32>>())
            .first()
            .copied()
            .expect("Dynamic<i32> node in arena");
        bounds_of(rt, dyn_id).size.width
    });
    assert!(
        (dyn_w - 60.0).abs() <= EPS,
        ".hug() on a dynamic must pin it to its 60px content width (no steal). \
         got width = {}",
        dyn_w,
    );
}
