//! **Audit 2026-09 · A2-08 — the dead `LayoutCtx::arena()` accessor + the
//! four `ctx.arena()` consumer arms + the orphaned
//! `compute_child_layouts_from_arena_no_span` helper are REMOVED.**
//!
//! # The finding
//!
//! Since the P4.15.14-a driver deletion, NO production path installs an
//! arena borrow onto a `LayoutCtx`: all three constructors hard-set
//! `arena: None`, there is no `install_arena` / `arena: Some(..)` anywhere,
//! and the connected per-window reconciler installs nothing. Yet:
//!
//!   * `LayoutCtx::arena()` remained a **public** accessor whose rustdoc
//!     told a custom-container author it yields `Some(&arena)` "when the
//!     runtime installs it" — it uniformly yields `None`; and
//!   * `Column` / `Row` / `Grid` / `SplitButton` kept `match ctx.arena()`
//!     `Some(arena) => { .. }` arms (~100 lines) that are live-compiled
//!     but structurally UNREACHABLE, whose comments still cited the
//!     DELETED `Runtime::layout_subtree{,_children}` + the removed
//!     `widget_to_node` sidecar; and
//!   * `flex_helper::compute_child_layouts_from_arena_no_span` — the
//!     `pub(crate)` helper those four arms alone called — was dead.
//!
//! The fix removes the accessor + field (openapp-widget), collapses the
//! four arms to their `None`-arm result (`c.constrain(c.max)`), removes the
//! orphaned helper, and re-points the stale comments at the connected
//! reconciler. The collapse is **behavior-preserving**: the `Some` arms
//! never executed on any path, so production already returned exactly the
//! `None`-arm value.
//!
//! # RED-first (AP#15 source-presence — the removed-symbol inversion)
//!
//! [`arena_accessor_and_dead_arms_removed`] reads the six crate source
//! files and asserts the removed symbols are ABSENT (line-comments stripped
//! first, per the AP#15 comment-match robustness note, so a surviving
//! doc-mention cannot false-green or false-red the code check). It FAILS on
//! the pre-fix tree (the accessor / arms / helper are all present) and
//! greens once the fix lands. A per-file sentinel precondition guards
//! against a moved/renamed file silently passing the `!contains` checks.
//!
//! # Behavior-preservation (regression lock, GREEN both sides)
//!
//! [`runtime_column_stacks_registered_children`] /
//! [`runtime_row_places_registered_children`] drive a REGISTERED flex
//! container through the production `Runtime::layout` path (`common::
//! lay_out_column` / `lay_out_row` — mount as root, connected solve, read
//! `bounds_for_test_support`). This exercises the very
//! `if !self.child_ids.is_empty()` branch the fix collapses, and pins that
//! it still yields a fill size the connected solve places children into
//! (in-order, non-overlapping, inside the viewport). A fumbled collapse
//! (returning `c.min`, dropping the branch, mis-sizing) would break these.

#![forbid(unsafe_code)]

use std::fs;

use openapp_geo::{BoxConstraints, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_widgets::{column, row};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

// ─────────────────────────── source-presence helpers ───────────────────────

/// Read a crate source file by a path relative to this crate's
/// `CARGO_MANIFEST_DIR` (`crates/openapp-widgets`). `layout.rs` lives in
/// the sibling `openapp-widget` crate, reached via `..`.
fn read_src(rel: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"))
}

/// Strip whole-line `//` / `//!` comments (leading whitespace tolerated)
/// then collapse every whitespace run to a single space. A doc-comment or
/// tombstone that mentions a removed symbol thus cannot flip either the
/// precondition (present) or the removal (absent) check — only real code
/// tokens survive. Trailing end-of-line comments are rare in the scanned
/// spans and are additionally covered by asserting FULL signatures.
fn code_only(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

#[test]
fn arena_accessor_and_dead_arms_removed() {
    // openapp-widget/src/layout.rs — the public accessor + backing field.
    let layout = code_only(&read_src("../openapp-widget/src/layout.rs"));
    // Heat 3 / U5-1 c — `LayoutCtx` itself is deleted, so the sentinel is a
    // type layout.rs keeps.
    assert!(
        layout.contains("pub struct MeasureCtx"),
        "precondition: layout.rs still defines `MeasureCtx` (file moved/renamed?) \
         — the absence checks below would false-green"
    );
    assert!(
        !layout.contains("struct LayoutCtx"),
        "U5-1 c: `LayoutCtx` (and with it the A2-08 accessor) is deleted"
    );
    assert!(
        !layout.contains("pub fn arena(&self) -> Option<&'a WidgetArena>"),
        "A2-08: the dead public `LayoutCtx::arena()` accessor (uniformly \
         `None` on every path) must be REMOVED"
    );
    assert!(
        !layout.contains("arena: Option<&'a WidgetArena>"),
        "A2-08: the backing `LayoutCtx::arena` field must be REMOVED with \
         its accessor"
    );

    // The four consumer arms — `ctx.arena()` must no longer appear in code.
    for (rel, sentinel) in [
        ("src/column.rs", "impl Renderable for Column"),
        ("src/row.rs", "impl Renderable for Row"),
        ("src/grid.rs", "impl Renderable for Grid"),
        ("src/split_button.rs", "impl Renderable for SplitButton"),
    ] {
        let code = code_only(&read_src(rel));
        assert!(
            code.contains(sentinel),
            "precondition: {rel} still defines `{sentinel}` (moved?) — the \
             `ctx.arena()` absence check below would false-green"
        );
        assert!(
            !code.contains("ctx.arena()"),
            "A2-08: {rel} must no longer read the removed `ctx.arena()` \
             accessor — the dead `Some(arena)` arm is collapsed to the \
             `c.constrain(c.max)` result"
        );
    }

    // The orphaned pre-measure helper only those arms called.
    let flex = code_only(&read_src("src/flex_helper.rs"));
    // Heat 3 / U5-1 c — `compute_child_layouts` went with the detached flex
    // glue; the sentinel is a mapper flex_helper keeps.
    assert!(
        flex.contains("fn floor_min_width("),
        "precondition: the current shared band-floor helper must remain live; the canonical flex vocabulary needs no conversion table"
    );
    assert!(
        !flex.contains("fn compute_child_layouts_from_arena_no_span"),
        "A2-08: the dead `compute_child_layouts_from_arena_no_span` helper \
         (called only from the removed `ctx.arena()` arms) must be REMOVED"
    );
}

// ─────────────────────────── behavior-preservation ─────────────────────────

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 300.0,
};
const EPS: f32 = 1.0;

/// The two children stack on the container's main axis, in declaration
/// order, without overlap, inside the viewport. Shared by the Column
/// (vertical) and Row (horizontal) guards via an axis selector.
fn assert_two_children_placed(rects: &[Rect], vertical: bool) {
    assert_eq!(
        rects.len(),
        2,
        "the registered flex container lays out exactly its two children; got {}",
        rects.len()
    );
    let (a, b) = (rects[0], rects[1]);
    for (i, r) in rects.iter().enumerate() {
        assert!(
            r.size.width > 0.0 && r.size.height > 0.0,
            "child[{i}] must have a positive resolved size, got {:?}",
            r.size
        );
        assert!(
            r.origin.x >= -EPS
                && r.origin.y >= -EPS
                && r.origin.x + r.size.width <= VIEWPORT.width + EPS
                && r.origin.y + r.size.height <= VIEWPORT.height + EPS,
            "child[{i}] {r:?} must lie within the {VIEWPORT:?} viewport"
        );
    }
    if vertical {
        assert!(
            b.origin.y >= a.origin.y + a.size.height - EPS,
            "Column: child[1].top ({}) must sit at or below child[0].bottom \
             ({}) — no overlap, declaration order preserved",
            b.origin.y,
            a.origin.y + a.size.height
        );
    } else {
        assert!(
            b.origin.x >= a.origin.x + a.size.width - EPS,
            "Row: child[1].left ({}) must sit at or right of child[0].right \
             ({}) — no overlap, declaration order preserved",
            b.origin.x,
            a.origin.x + a.size.width
        );
    }
}

#[test]
fn runtime_column_stacks_registered_children() {
    let (size, rects) = on_main(|| {
        let build = || {
            column()
                .child(test_box(80.0, 40.0))
                .child(test_box(80.0, 40.0))
                .gap(10.0)
        };
        let laid = common::lay_out_column(
            build,
            BoxConstraints {
                min: Size::default(),
                max: VIEWPORT,
            },
        );
        (laid.size, laid.child_rects().to_vec())
    });
    assert!(
        (size.width - VIEWPORT.width).abs() <= EPS && (size.height - VIEWPORT.height).abs() <= EPS,
        "the root Column fills the tight viewport; got {size:?}"
    );
    assert_two_children_placed(&rects, /* vertical */ true);
}

#[test]
fn runtime_row_places_registered_children() {
    let (size, rects) = on_main(|| {
        let build = || {
            row()
                .child(test_box(80.0, 40.0))
                .child(test_box(80.0, 40.0))
                .gap(10.0)
        };
        let laid = common::lay_out_row(
            build,
            BoxConstraints {
                min: Size::default(),
                max: VIEWPORT,
            },
        );
        (laid.size, laid.child_rects().to_vec())
    });
    assert!(
        (size.width - VIEWPORT.width).abs() <= EPS && (size.height - VIEWPORT.height).abs() <= EPS,
        "the root Row fills the tight viewport; got {size:?}"
    );
    assert_two_children_placed(&rects, /* vertical */ false);
}
