//! INTENTIONAL RED — CrossFade outgoing-subtree is INERT to hit-test
//! during the fade.
//!
//! ════════════════════════════════════════════════════════════════════
//!  EXPECTED TO FAIL until phase5.8-StyleCascade <crossfade card>
//! ════════════════════════════════════════════════════════════════════
//!
//! **Phase 5.8 — entry `crossfade`.**
//!
//! This is an AP#15 band-aid-immune RED witness on `main`. It asserts the
//! spec-mandated downstream observable — the REAL hit-test PATH
//! (`Vec<WidgetId>`) that dispatch walks
//! (`openapp_widget::test_support::hit_test`, the thin shim around
//! `crate::hit_test::hit_test`, `lib.rs:485`) — never a `handle()`
//! `EventResult`, a trace event, or a `NextWake` proxy. It STAYS RED until
//! the execution phase makes the CrossFade outgoing subtree non-hit-testable.
//!
//! # The observable (band-aid-immune)
//!
//! During the fade (the CrossFade reports `is_animating() == true`), a
//! point geometrically INSIDE the OUTGOING subtree's bounds must hit-test
//! to a path that does NOT contain `outgoing_id`. The path must resolve to
//! the INCOMING subtree (or the CrossFade root only) — never into the
//! fading-out content. This is asserted against the resolved
//! `Vec<WidgetId>` PATH, the exact list dispatch walks
//! (`crate::dispatch::dispatch` consumes `target_path`, `lib.rs:498-505`).
//! Returning `EventResult::Ignored` from the outgoing widget's `handle`
//! would be INSUFFICIENT: the id still appears in the PATH, so a focus /
//! hover / capture-phase consumer earlier in the walk still sees it, and a
//! `cursor_icon` probe at that id still fires. Only EXCLUSION FROM THE PATH
//! is the real inert semantics.
//!
//! # The gap (re-derived against HEAD `97a9d48d`)
//!
//! `hit_test::visit` (`crates/openapp-widget/src/hit_test.rs:307`) descends
//! into `widget.children(&mut child_ids)` — the SAME `children()` accessor
//! the paint walk and the runtime traversal use
//! (`runtime.rs` paint child loop). There is NO hit-test-only children
//! accessor, and NO per-widget `inert` / `pointer-events` flag anywhere in
//! `openapp-widget` / `openapp-widgets` (the interaction surface on `Widget` at
//! `widget.rs:52-66` carries only `handle` / `cursor_icon` / `is_focusable`;
//! confirmed zero `inert` / `pointer_event` matches in either crate's src).
//!
//! A CrossFade CANNOT make the outgoing subtree inert for free, because it
//! MUST keep `outgoing_id` in `children()` until the fade completes:
//! deferred teardown discovers descendants to free (Taffy / AX / signal
//! subscriptions) by walking `children()` (`remove_widget_now`,
//! `runtime.rs:9015-9031`, `widget_ref.children(&mut child_buf)` at
//! `runtime.rs:9026`). Dropping `outgoing_id` from `children()` early would
//! leak its slots; keeping it in `children()` makes it hit-testable. So a
//! plain `Dynamic` is ALSO insufficient: `Dynamic::rebuild` does an EAGER
//! atomic flip (`reactive.rs:503-504`: `std::mem::take` of `child_ids` then
//! install ONLY `new_id`) and queues `remove_widget` the same frame
//! (`reactive.rs:539-542`) — there is no coexistence window at all, never
//! mind an inert one.
//!
//! This witness mounts the exact COEXISTENCE state a CrossFade carries
//! mid-fade — a `CrossFadeFixture` whose `children()` returns BOTH
//! `incoming_id` and `outgoing_id` (the teardown requirement) and whose
//! `is_animating()` reports `true` — then probes a point inside the
//! outgoing subtree's bounds.
//!
//! # Why it is RED today (the genuine downstream failure)
//!
//! `hit_test::visit` walks `children()`, which returns BOTH ids, and the
//! outgoing leaf's rect contains the probe point — so the resolved path is
//! `[root, outgoing_leaf]` and the assertion "path does NOT contain
//! `outgoing_id`" FAILS on a measured `WidgetId`, not a proxy. This is the
//! genuine spec-mandated effect being absent, NOT a compile / setup / proxy
//! error: the arena + bounds are real, registered structure; the INCOMING
//! leaf's own positive-path probe (asserted first, as a setup sanity gate)
//! ALREADY resolves correctly today, proving the hit-test machinery ran
//! end-to-end. Only the outgoing-exclusion is missing.
//!
//! # Production mechanism it greens on
//!
//! `hit_test::visit` (`hit_test.rs:307`) is changed to consult a NEW
//! hit-test-only children accessor — `Widget::hit_test_children(&self, out)`
//! whose trait DEFAULT forwards to `children()` (so every existing widget
//! is unaffected) — instead of `children()` directly. The CrossFade node
//! (NEW `CrossFade<K>` in `crates/openapp-widget/src/reactive.rs`, sibling
//! to `Dynamic<K>`) overrides `hit_test_children()` to EXCLUDE
//! `outgoing_id` while `is_animating()`, while still returning BOTH ids
//! from `children()` for deferred teardown. The `CrossFadeFixture` below is
//! the in-test analog of that production override — exactly as
//! `tests/p58_group_opacity_push_pop_balance.rs`'s `OpacityBox` carries the
//! `style()` override that the production `paint_subtree` consumes. When the
//! trait method lands, the fixture's `hit_test_children()` override
//! (mirroring CrossFade's) makes `visit` skip the outgoing id → the path no
//! longer contains it → GREEN. The trait-method addition + the `visit`
//! consultation + the fixture override land together as ONE atomic wiring
//! change; the witness is NOT otherwise edited, weakened, or inverted.
//!
//! # AP#18 revert-replay
//!
//! Once the wiring lands and this flips GREEN, reverting the
//! `hit_test::visit` change so it walks `children()` again (or removing the
//! `hit_test_children()` override) makes the outgoing id REAPPEAR in the
//! resolved path → re-RED. The witness is therefore a falsifiable
//! acceptance gate for the inert-subtree wiring, not a proxy.
//!
//! # DO NOT delete / DO NOT `#[ignore]` this test.
//! Its RED status on `main` is the entire mechanism (a falsifiable,
//! executable acceptance gate tracking the CrossFade inert-hit-test gap).
//! It flips GREEN only when the real `hit_test::visit` + `hit_test_children`
//! wiring lands — never by editing, ignoring, weakening, or inverting the
//! assertions. See `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on
//! `main` are the point".
//!
//! # Registry
//! `docs/build/phase5.8-StyleCascade/INDEX.md` (RED-test registry, entry
//! `crossfade`).

#![forbid(unsafe_code)]

use std::cell::Cell;

use openapp_geo::{Point, Size, WidgetId};
use openapp_widget::test_support::{hit_test, WidgetBounds};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetArena};

// ── Fixtures (inline so the assertions stay inside `openapp-widget`'s
//    dependency graph — the `Dynamic`/`CrossFade` reactive nodes + the
//    upstream concrete-widget builders live in `openapp-widget` /
//    `openapp-widgets`, which depend on THIS crate; referencing a not-yet-
//    existent `crossfade()` builder would invert the dep direction AND fail
//    to compile, the WRONG RED reason. Mirrors
//    `tests/p58_group_opacity_push_pop_balance.rs` +
//    `tests/hit_test_proptest.rs`). ───────────────────────────────────────

/// A leaf occupying a known rect — the incoming OR outgoing subtree's
/// content. Carries no children; paints nothing. Its presence in a
/// resolved hit-test path is the whole point.
struct Leaf;

impl Renderable for Leaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Leaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Leaf"
    }
}

/// The in-test analog of the production `CrossFade<K>` mid-fade.
///
/// Carries TWO live child slots (`incoming_id`, `outgoing_id`) — both alive
/// SIMULTANEOUSLY, the coexistence window a plain `Dynamic` never has — and
/// reports `is_animating() == true`. Its `children()` returns BOTH ids (the
/// deferred-teardown requirement: `remove_widget_now` walks `children()`).
///
/// PRODUCTION GREENING NOTE: when the `crossfade` card lands the
/// `Widget::hit_test_children(&self, out)` accessor (trait default forwards
/// to `children()`) and changes `hit_test::visit` to consult it, this
/// fixture gains the SAME override the production `CrossFade` carries —
///
/// ```ignore
/// fn hit_test_children(&self, out: &mut Vec<WidgetId>) {
///     // EXCLUDE the outgoing id while fading out.
///     if !self.is_animating() {
///         out.push(self.outgoing_id);
///     }
///     out.push(self.incoming_id);
/// }
/// ```
///
/// — which is the in-test mirror of CrossFade's override, exactly as
/// `OpacityBox` in `tests/p58_group_opacity_push_pop_balance.rs` mirrors
/// the production `style()` override. It is added in lockstep with the
/// trait method, as part of the one atomic wiring change — NOT a witness
/// weakening.
struct CrossFadeFixture {
    incoming_id: WidgetId,
    outgoing_id: WidgetId,
    animating: Cell<bool>,
}

impl CrossFadeFixture {
    fn new(incoming_id: WidgetId, outgoing_id: WidgetId) -> Self {
        Self {
            incoming_id,
            outgoing_id,
            // Mid-fade: BOTH tracks live, the outgoing is fading 1->0.
            animating: Cell::new(true),
        }
    }

    /// The CrossFade fade-completion poll (`is_animating() == false` ⇒ the
    /// fade is done and the outgoing slot is eligible for `queue_drop`).
    /// `true` here = mid-fade, the window in which the outgoing subtree must
    /// be inert.
    fn is_animating(&self) -> bool {
        self.animating.get()
    }
}

impl Renderable for CrossFadeFixture {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for CrossFadeFixture {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "CrossFadeFixture"
    }

    /// BOTH ids — the deferred-teardown contract. `remove_widget_now`
    /// discovers the outgoing subtree's slots (Taffy / AX / signals) by
    /// walking `children()`, so the outgoing id MUST stay here until the
    /// fade completes and `queue_drop` is issued. This is precisely what
    /// makes the outgoing id hit-testable today.
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.push(self.incoming_id);
        out.push(self.outgoing_id);
    }

    /// The in-test mirror of the production `CrossFade::hit_test_children`
    /// override (`reactive.rs`): the incoming id is always hit-testable; the
    /// outgoing id is hit-testable ONLY when the fade is NOT in flight. While
    /// `is_animating()`, the fading-OUT subtree is dropped from the hit-test
    /// set even though `children()` still carries it for deferred teardown.
    /// This is the in-test analog exactly as `OpacityBox` in
    /// `tests/p58_group_opacity_push_pop_balance.rs` mirrors the production
    /// `style()` override — it lands in lockstep with the trait method as part
    /// of the one atomic wiring change, NOT a witness weakening.
    fn mapping(&self) -> openapp_widget::Mapping {
        openapp_widget::Mapping::new().hit_children({
            let input_animating = self.animating.clone();
            let input_incoming_id = self.incoming_id;
            let input_outgoing_id = self.outgoing_id;
            openapp_widget::MappingValue::computed(move |_bounds| {
                let mut out = Vec::new();
                if !input_animating.get() {
                    out.push(input_outgoing_id);
                }
                out.push(input_incoming_id);

                out
            })
        })
    }
}

/// Native probe for this explicitly identity-mapped, hand-placed fixture.
/// Interior-center point of a committed rect. `Rect::contains` is half-open
/// (`[origin, origin+size)`), so the exact center is strictly inside on
/// both axes for any positive-extent rect.
fn center_of(r: openapp_geo::space::Rect<openapp_geo::space::Committed>) -> Point {
    openapp_geo::space::Point::new(
        r.origin.x + r.size.width * 0.5,
        r.origin.y + r.size.height * 0.5,
    )
}

/// Mount `CrossFadeFixture(incoming, outgoing)` over two DISJOINT leaf
/// rects, mid-fade, and assert the hit-test PATH at a point inside the
/// OUTGOING leaf's rect does NOT contain `outgoing_id`.
///
/// Tree (synthetic arena + hand-placed bounds, no layout pass — the same
/// shape `tests/hit_test_proptest.rs` uses):
///
/// ```text
/// CrossFadeFixture (root, covers the whole viewport, is_animating == true)
///  ├─ incoming_leaf   rect = LEFT  band   (the fading-IN content)
///  └─ outgoing_leaf   rect = RIGHT band   (the fading-OUT content — INERT)
/// ```
///
/// The two leaf rects are DISJOINT so a point inside the outgoing band can
/// ONLY legitimately resolve to the outgoing leaf — there is no ambiguity
/// that could mask the assertion.
#[test]
fn crossfade_outgoing_subtree_is_excluded_from_hit_test_path_during_fade() {
    let mut arena = WidgetArena::new();
    let mut bounds = WidgetBounds::new();

    // ── Two disjoint leaf rects in a 400×200 viewport. ────────────────
    let incoming_rect = openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0); // LEFT half
    let outgoing_rect = openapp_geo::space::Rect::new(200.0, 0.0, 200.0, 200.0); // RIGHT half

    // Insert the two leaves first so the CrossFade root captures their
    // real ids (same ordering trick as `hit_test_proptest::build_arena_from`).
    let (incoming_id, _hi) = arena.insert(Box::new(Leaf));
    bounds.insert(incoming_id, incoming_rect);
    let (outgoing_id, _ho) = arena.insert(Box::new(Leaf));
    bounds.insert(outgoing_id, outgoing_rect);

    assert_ne!(
        incoming_id, outgoing_id,
        "test setup: the two leaves must have distinct real ids"
    );

    // ── Setup sanity #1: the fixture is MID-FADE. The inert semantics
    //    apply ONLY during the fade; assert the state we build before
    //    handing the fixture to the arena. ──────────────────────────────
    let cf = CrossFadeFixture::new(incoming_id, outgoing_id);
    assert!(
        cf.is_animating(),
        "test setup: the CrossFadeFixture must report is_animating() == true \
         (mid-fade) — the outgoing-subtree-inert contract applies only while \
         the fade is in flight."
    );

    // The CrossFade root covers the whole viewport (so a probe inside
    // either band first hits the root, then recurses into children).
    let (root_id, _hr) = arena.insert(Box::new(cf));
    bounds.insert(
        root_id,
        openapp_geo::space::Rect::new(0.0, 0.0, 400.0, 200.0),
    );

    // ── Setup sanity #2: both ids are live in `children()` (the deferred-
    //    teardown coexistence window). This is what makes the outgoing id
    //    hit-testable today — and what the production wiring must override
    //    for HIT-TEST only, while keeping it here for teardown. ──────────
    let mut kids: Vec<WidgetId> = Vec::new();
    arena
        .get(root_id)
        .expect("root present")
        .children(&mut kids);
    assert!(
        kids.contains(&incoming_id) && kids.contains(&outgoing_id),
        "test setup: the CrossFade's children() must carry BOTH the incoming and \
         outgoing ids during the fade (deferred-teardown requirement: \
         remove_widget_now walks children()). Got {kids:?}."
    );

    // ── Setup sanity #3 (positive path): a point inside the INCOMING
    //    leaf's rect resolves to the incoming leaf TODAY. This proves the
    //    hit-test machinery runs end-to-end, so the RED below is the
    //    missing outgoing-exclusion, NOT a broken fixture. ───────────────
    let incoming_path = hit_test(&arena, &bounds, root_id, center_of(incoming_rect));
    assert_eq!(
        incoming_path.last().copied(),
        Some(incoming_id),
        "setup/positive-path: a point inside the INCOMING leaf's rect ({incoming_rect:?}) \
         must hit-test to the incoming leaf. Got path {incoming_path:?}. If THIS fails the \
         fixture/bounds are mis-wired — fix the setup, not the load-bearing assertion below."
    );
    assert!(
        incoming_path.contains(&root_id),
        "setup/positive-path: the incoming-leaf path {incoming_path:?} must start at the \
         CrossFade root (WidgetId={}).",
        root_id.raw().get(),
    );

    // ── LOAD-BEARING ASSERTION (the RED point): a point inside the
    //    OUTGOING leaf's rect must NOT resolve into the outgoing subtree.
    //    The resolved PATH must NOT contain `outgoing_id`. ───────────────
    let probe = center_of(outgoing_rect);
    let outgoing_path = hit_test(&arena, &bounds, root_id, probe);

    assert!(
        !outgoing_path.contains(&outgoing_id),
        "CrossFade inert-hit-test: a point {probe:?} inside the OUTGOING subtree's bounds \
         ({outgoing_rect:?}) resolved to a hit-test path {outgoing_path:?} that CONTAINS the \
         outgoing leaf (WidgetId={}). During the fade (is_animating() == true) the outgoing \
         subtree must be INERT: it must NOT appear in the resolved path dispatch walks. \
         RED today because hit_test::visit (hit_test.rs:307) descends widget.children(), which \
         carries the outgoing id for deferred teardown, and there is no hit-test-only children \
         accessor that excludes it. Greens when visit consults Widget::hit_test_children() and \
         CrossFade overrides it to drop the outgoing id while animating.",
        outgoing_id.raw().get(),
    );

    // The path, having excluded the outgoing subtree, must resolve to the
    // INCOMING subtree or the CrossFade root ONLY — never the fading-out
    // content. (The exact tail is mechanism-dependent — incoming leaf if it
    // overlaps the probe, else the root — so we pin the inclusive contract:
    // every id in the path is a permitted id.)
    for id in &outgoing_path {
        assert!(
            *id == root_id || *id == incoming_id,
            "CrossFade inert-hit-test: the path for a point inside the outgoing band \
             {outgoing_path:?} must contain ONLY the CrossFade root (WidgetId={}) and/or the \
             incoming leaf (WidgetId={}); found a stray id {:?}.",
            root_id.raw().get(),
            incoming_id.raw().get(),
            id.raw().get(),
        );
    }
}
