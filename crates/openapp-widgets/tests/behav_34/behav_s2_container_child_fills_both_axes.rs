//! INTENTIONAL RED — behavioral witness for sizing-ssot **S2** (Card -21):
//! a default `container()` fills its sole measure-leaf child on BOTH physical
//! axes, so the child's COMMITTED arena rect equals the container's padded
//! content box.
//!
//! EXPECTED TO FAIL until sizing-ssot **S2 (Card -21)** lands the two-half
//! FillContainer wiring. This file is committed to the phase branch
//! UN-`#[ignore]`'d and STAYS RED until the production wiring greens it — that
//! is the merge gate, not a CI failure to be "fixed" by editing the test.
//!
//! # The band-aid-immune observable
//!
//! The single child's COMMITTED absolute `Rect`, read back from the runtime's
//! `bounds_for_test_support()` sidecar AFTER the genuine production connected
//! solve (`Runtime::layout` → `ShadowTree::solve` → the `FillContainer`
//! `Row`-flex `align_items` / child `flex_grow` conversion → committed
//! `WidgetBounds`) — the very rects the runtime PAINTS from and hit-tests
//! against. NOT a return value, NOT a config getter, NOT source text, NOT a
//! trace/`NextWake` proxy. The child is a real measure-context leaf
//! (`text(..)` — `Widget::measure_context`, `text.rs:2207`), so its size is
//! decided by the connected taffy solve, not a fixture constant.
//!
//! # Fixture
//!
//! A definite `container().width(Px(160)).height(Px(90))` mounted as the
//! `Runtime` root (the W1b definite-size overlay is the LAST writer of
//! `style.size`, so a definite-sized root FILL solves to its declared box, NOT
//! the viewport). Its single child is a short `text("Hi")` — a measure-context
//! leaf whose intrinsic max-content width (~a dozen px) and intrinsic line
//! height (~a score of px) are BOTH far smaller than the 160×90 box, so the
//! difference between "fills the content box" and "hugs its intrinsic ink" is
//! ~140 px on width and ~65 px on height — no rounding window admits a false
//! pass.
//!
//! - **Arm A (no padding)** — content box == border box. Fill on both axes ⇒
//!   child rect == `(0, 0, 160, 90)`.
//! - **Arm B (uniform 12 px padding)** — the fill must respect the padding
//!   insets: child rect == the CONTENT box `(12, 12, 136, 66)`, NOT the border
//!   box. Guards that the grow-1/stretch fill is against the padded inner rect
//!   (`container.rs` FILL padding), not the outer node.
//!
//! # Why RED today (the genuine downstream gap)
//!
//! `container()` contributes `TaffyStyleContribution::FillContainer` and the
//! `C::FillContainer` reconciler arm is a `Row`:
//! - **Width is the MAIN axis** — governed by the child's `flex_grow` (absent)
//!   and `justify_content`; taffy has no `justify: Stretch`, so the hug-natural
//!   leaf keeps its max-content intrinsic width. The reconciler's
//!   measure-context block resets `flex_grow` to `0`
//!   (`shadow.rs:~2296`) and stamps NO sole-child fill base, so nothing grows
//!   the child to the content-box width.
//! - **Height is the CROSS axis** — the arm unconditionally stamps
//!   `align_items: Start` (`shadow.rs:~3740/3745`), so the child hugs its
//!   intrinsic line height instead of stretching to the content-box height.
//!
//! Result today: the child rect is `(≈0, ≈0, ≈intrinsic_w, ≈line_h)` in Arm A
//! and `(≈12, ≈12, ≈intrinsic_w, ≈line_h)` in Arm B — both asserts fail at the
//! genuine committed geometry (~140 px off on width, ~65 px off on height), not
//! at a compile/setup/proxy.
//!
//! # Production mechanism it greens on (Card -21, two coordinated halves)
//!
//! 1. **CROSS AXIS** — the `C::FillContainer` arm emits `align_items: Stretch`
//!    (instead of `Start`) when the container did not opt into an anchor
//!    (`align == None` after the field becomes `Option<Alignment>`), stretching
//!    the child's `Auto` cross size to the content-box height.
//! 2. **MAIN AXIS** — the reconcile loop stamps `flex_grow = 1.0` as a BASE on
//!    the FILL's sole fill-eligible child, positioned AFTER the measure-context
//!    grow-reset (`shadow.rs:~2296`) and BEFORE the W1b overlay
//!    (`apply_declared_flex_overrides`), so the content-box width is
//!    distributed to the child while a declared `.hug()` / width still wins.
//!
//! # AP#18 revert-replay
//!
//! The two halves are per-axis independent: reverting half (1) alone (force
//! `align_items: Start`) re-REDs the HEIGHT assert only; reverting half (2)
//! alone (drop the sole-child `flex_grow: 1` base) re-REDs the WIDTH assert
//! only. Neither revert disturbs the other axis's assert — proving each assert
//! is pinned to its own production half, not to an incidental co-effect.
//!
//! # DO NOT delete, `#[ignore]`, comment out, or weaken/invert these asserts.
//! Its RED status is the executable acceptance gate for Card -21; flip it GREEN
//! ONLY by landing the real FillContainer fill wiring. See the RED registry:
//! `docs/build/sizing-ssot/INDEX.md`.
//!
//! Run (single named target only — never the whole-crate suite, which carries
//! an intentional RED-spec backlog):
//! ```text
//! cargo test -p openapp-widgets --features __test-support \
//!   --test behav_s2_container_child_fills_both_axes
//! ```

#![forbid(unsafe_code)]
use openapp_widgets::Styled;
use std::num::NonZeroU64;

use openapp_geo::{Insets, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::Dimension;
use openapp_widget::{Runtime, Sizable};
use openapp_widgets::{container, text};

// ── `on_main` single-worker serializer (canonical crate template). The
//    `openapp-signals` runtime is main-thread-pinned (`assert_main_thread`); a
//    single-worker serializer runs every test body on ONE worker thread so the
//    thread-affinity flake cannot fire. ────────────────────────────────────────

use openapp_widgets_testkit::on_main;

// ── Fixture geometry. The definite outer box STRICTLY exceeds the text child's
//    intrinsic ink on both axes, so the difference between "fills" and "hugs"
//    is unmistakable (≈140 px width, ≈65 px height). ─────────────────────────
const BOX_W: f32 = 160.0;
const BOX_H: f32 = 90.0;
const PAD: f32 = 12.0;
const VIEW: Size = Size {
    width: 400.0,
    height: 300.0,
};
/// Whole-pixel fixtures + the ~140/65 px divergence at base leave a wide margin;
/// 1.0 px admits no real regression (a forced-Start / grow-0 mapping diverges by
/// two orders of magnitude more).
const EPS: f32 = 1.0;

/// Build a default `container()` (optionally padded) with a single short-`text`
/// measure-leaf child as the connected-tree ROOT, drive it through the
/// production `Runtime::layout` path, and read back the child's COMMITTED
/// absolute rect from the runtime's `WidgetBounds` sidecar (the rects paint +
/// hit-test read).
fn child_rect(padding: Insets, seed: u64) -> Rect {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut rt = Runtime::new(WindowId::from_raw(
            NonZeroU64::new(seed).expect("non-zero window seed"),
        ));
        let outer = rt.scope_run(|| {
            container()
                .width(Dimension::Px(BOX_W))
                .height(Dimension::Px(BOX_H))
                .padding(padding)
                .body(text("Hi"))
        });

        let (root_id, _h) = rt.insert_dyn_scoped(Box::new(outer));
        rt.set_root(root_id);
        rt.layout(VIEW);

        let mut child_ids: Vec<WidgetId> = Vec::new();
        rt.arena()
            .get(root_id)
            .expect("outer container root present in arena")
            .children(&mut child_ids);
        assert_eq!(
            child_ids.len(),
            1,
            "the container must register exactly ONE child, got {}",
            child_ids.len()
        );

        rt.bounds_for_test_support()
            .get(child_ids[0])
            .expect("the child must have a committed bounds entry after Runtime::layout")
    })
}

// ── Arm A — NO padding: the child fills the FULL border/content box. ─────────

#[test]
fn container_fills_child_on_both_axes_no_padding() {
    let rect = on_main(|| child_rect(Insets::default(), 0xB2_00_01));
    // WIDTH (main axis): the child must grow to the content-box width.
    assert!(
        (rect.size.width - BOX_W).abs() <= EPS,
        "default container(): the sole measure-leaf child must FILL the content-box \
         WIDTH ({BOX_W}), got {w}. A value near the text's intrinsic max-content \
         width means the FillContainer Row never stamped a sole-child flex_grow: 1 \
         base (main axis un-filled). child rect = {rect:?}",
        w = rect.size.width
    );
    // HEIGHT (cross axis): the child must stretch to the content-box height.
    assert!(
        (rect.size.height - BOX_H).abs() <= EPS,
        "default container(): the sole measure-leaf child must FILL the content-box \
         HEIGHT ({BOX_H}), got {h}. A value near the text's intrinsic line height \
         means the FillContainer arm still stamps align_items: Start (cross axis \
         un-stretched). child rect = {rect:?}",
        h = rect.size.height
    );
    // Origin at the box top-left (no padding).
    assert!(
        rect.origin.x.abs() <= EPS && rect.origin.y.abs() <= EPS,
        "no-padding: the filled child must originate at (0, 0), got {rect:?}"
    );
}

// ── Arm B — uniform 12 px padding: the child fills the CONTENT box (inset),
//    NOT the border box. ────────────────────────────────────────────────────

#[test]
fn container_fills_child_within_padding_content_box() {
    let rect = on_main(|| child_rect(Insets::uniform(PAD), 0xB2_00_02));
    let content_w = BOX_W - 2.0 * PAD; // 136
    let content_h = BOX_H - 2.0 * PAD; // 66
                                       // The rect must equal the CONTENT box: origin (12,12), size (136,66).
    assert!(
        (rect.origin.x - PAD).abs() <= EPS && (rect.origin.y - PAD).abs() <= EPS,
        "padded fill: the child must originate at the padding inset ({PAD}, {PAD}), \
         got {rect:?}. A (0,0) origin means the fill ignored the FILL padding."
    );
    assert!(
        (rect.size.width - content_w).abs() <= EPS,
        "padded fill: the child WIDTH must equal the CONTENT-box width ({content_w} \
         = {BOX_W} − 2×{PAD}), got {w}. A value == {BOX_W} means the fill grew against \
         the BORDER box (padding not respected); a value near the intrinsic ink means \
         the main-axis grow base is missing. child rect = {rect:?}",
        w = rect.size.width
    );
    assert!(
        (rect.size.height - content_h).abs() <= EPS,
        "padded fill: the child HEIGHT must equal the CONTENT-box height ({content_h} \
         = {BOX_H} − 2×{PAD}), got {h}. A value == {BOX_H} means the fill stretched \
         against the BORDER box; a value near the line height means align_items is \
         still Start. child rect = {rect:?}",
        h = rect.size.height
    );
}
