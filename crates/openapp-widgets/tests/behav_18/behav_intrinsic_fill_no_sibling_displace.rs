//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ CodeArea / RichDocArea are `IntrinsicFill` — a `.fill()` editor cell ║
//! ║ must NOT displace its fixed flex siblings.                          ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! THE BUG these pin (the ColumnView / Sonata displacement class, extended to
//! the two remaining `c.max`-fill editor leaves): `CodeArea::layout` and
//! `RichDocArea::layout` return `constraints.max` on BOTH axes — the widget IS
//! its scrolling viewport (content extent never leaks as widget size). Before
//! the fix NEITHER overrode `taffy_style_contribution`, so each fell to the
//! reconciler's no-hook-leaf arm (`no_hook_leaf_measure`), which FREEZES the
//! `c.max` answer as a RIGID `Length × Length` intrinsic (`flex_grow 0`,
//! `flex_shrink 0`). Inside a `.fill()` flex cell that rigid full-viewport box
//! becomes the parent line's min-content floor — flex-shrink can never compress
//! below it — so the editor DISPLACES its fixed siblings clean out of the
//! window: an IDE editor next to a fixed file-tree sidebar (a Row) shoves the
//! sidebar off-screen, exactly as a ColumnView erased Sonata's right panel.
//!
//! THE FIX (this witness): both editors now override
//! `taffy_style_contribution -> Some(TaffyStyleContribution::IntrinsicFill)`,
//! the SAME first-class mechanism `TextArea` / `RichTextArea` already use for
//! their identical `c.max` fill shape. The reconciler stamps `flex_grow 1` +
//! `flex_shrink 1` + `flex_basis Length(0)` + `align_self Stretch` +
//! `Auto × Auto`: the box still grows to fill via `flex_grow`, but `basis 0`
//! imposes NO minimum, so it yields the fixed siblings' space instead of
//! shoving them out.
//!
//! # Observable (band-aid-immune)
//!
//! `row(Start)[ test_box(80×100), <editor>, test_box(120×100) ]` at a 600×500
//! viewport. Every rect is the SOLVED absolute `Rect` from the production
//! `WidgetBounds` sidecar (`Runtime::bounds_for_test_support`) — the very
//! sidecar paint / hit-test consume, never a return value or source grep. The
//! two load-bearing assertions each diverge by ~200 px from the bug:
//!   * the RIGHT sibling's right edge stays within the viewport (pre-fix its
//!     origin is pushed to ~680, right edge ~800 — off-screen);
//!   * the editor fills only the 400-px GAP between the siblings (pre-fix it
//!     grabs the full ~600-px viewport width).
//!
//! # AP#18 revert that re-REDs this
//!
//! Deleting either editor's `taffy_style_contribution` override drops it back
//! to the no-hook-leaf rigid `c.max` freeze → the sibling is displaced
//! off-screen and the editor over-grows → both assertions flip RED. DO NOT
//! delete / `#[ignore]` / weaken the EPS, the fixtures, or the assertions.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo test -p openapp-widgets --features __test-support \
//!   --test behav_intrinsic_fill_no_sibling_displace
//! ```

#![forbid(unsafe_code)]

use openapp_geo::{Size, WidgetId};
use openapp_layout::AlignItems;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{TaffyStyleContribution, Widget, WidgetApp, WidgetArena};
use openapp_widgets::{code_area, rich_doc_area, row};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

/// Tolerance for floating-point `Rect` comparisons (logical px). Every fixture
/// is even-integral by construction (taffy's whole-pixel rounding is the
/// identity on these values), so a 0.5-px window never admits a real
/// regression: every signal pinned here diverges by ≥ ~200 px from the bug.
const EPS: f32 = 0.5;

const VIEW: Size = Size {
    width: 600.0,
    height: 500.0,
};
const LEFT_W: f32 = 80.0;
const RIGHT_W: f32 = 120.0;
const BOX_H: f32 = 100.0;
/// The editor must fill exactly the gap the two fixed siblings leave.
const EXPECTED_MID_W: f32 = VIEW.width - LEFT_W - RIGHT_W; // 400

/// Pre-order traversal of every reachable `WidgetId`.
fn collect_preorder(arena: &WidgetArena, root: WidgetId, out: &mut Vec<WidgetId>) {
    out.push(root);
    let mut kids: Vec<WidgetId> = Vec::new();
    if let Some(w) = arena.get(root) {
        w.children(&mut kids);
    }
    for k in kids {
        collect_preorder(arena, k, out);
    }
}

/// The declaration-ordered children of OUR probe row — the first node whose
/// direct children are exactly `[TestBox, <editor>, TestBox]`. Located
/// structurally (not by the editor's `type_name`, which the editors leave at
/// the default) so any WidgetApp root wrapper is transparent.
fn probe_row_children(arena: &WidgetArena, root: WidgetId) -> Vec<WidgetId> {
    let mut all: Vec<WidgetId> = Vec::new();
    collect_preorder(arena, root, &mut all);
    for id in all {
        let mut kids: Vec<WidgetId> = Vec::new();
        if let Some(w) = arena.get(id) {
            w.children(&mut kids);
        }
        if kids.len() == 3 {
            let is_box = |k: &WidgetId| {
                arena
                    .get(*k)
                    .map(|w| w.type_name() == "TestBox")
                    .unwrap_or(false)
            };
            if is_box(&kids[0]) && is_box(&kids[2]) && !is_box(&kids[1]) {
                return kids;
            }
        }
    }
    panic!(
        "displacement witness — no probe row `[TestBox, <editor>, TestBox]` found \
         under the solved tree (precondition failure)."
    );
}

/// Read a node's SOLVED absolute rect from the production `WidgetBounds`
/// sidecar. A missing entry is a PRECONDITION failure (the solve never reached
/// the node), not the observable.
fn rect_of(
    rt: &openapp_widget::Runtime,
    id: WidgetId,
    label: &str,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    rt.bounds_for_test_support().get(id).unwrap_or_else(|| {
        panic!(
            "displacement witness — node `{label}` (id {raw}) has NO entry in the \
             WidgetBounds sidecar after layout. The connected solve did not reach \
             it (precondition failure).",
            raw = id.raw().get(),
        )
    })
}

/// Drive the real headless app over `row(Start)[ left-box, editor, right-box ]`
/// and assert the fixed siblings survive AND the editor fills only the gap.
///
/// Generic over the CONCRETE editor type (`build_editor` is a non-capturing
/// `fn` pointer) so the row stores the widget DIRECTLY — never as a
/// `Box<dyn Widget>`. That matters: `taffy_style_contribution` is a first-class
/// declarative method the runtime reads off the stored object and is
/// deliberately NOT forwarded through the `impl Widget for Box<dyn Widget>`
/// blanket impl, so a double-boxed editor would hide its `IntrinsicFill` and
/// silently defeat the very fix under test.
fn assert_editor_does_not_displace<W: Widget + 'static>(
    editor_label: &'static str,
    build_editor: fn() -> W,
) {
    on_main(move || {
        let mut h = {
            let __w606_mount_app = WidgetApp::new(move || {
                WidgetApp::root(
                    row()
                        .align(AlignItems::Start)
                        .child(test_box(LEFT_W, BOX_H))
                        .child(build_editor())
                        .child(test_box(RIGHT_W, BOX_H)),
                )
            });
            let __w606_mount_size = VIEW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        // Settle theme-signal effect flush + layout so the WidgetBounds sidecar
        // is populated before we read it.
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let rt = h
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime present after ticks");
        let root = rt.root().expect("root set after ticks");
        let kids = {
            let arena = rt.arena();
            probe_row_children(&arena, root)
        };
        let left = rect_of(rt, kids[0], "left-fixed-box");
        let mid = rect_of(rt, kids[1], editor_label);
        let right = rect_of(rt, kids[2], "right-fixed-box");

        // (1) Both fixed siblings keep their declared widths — neither is
        //     compressed by an over-subscribed line.
        assert!(
            (left.size.width - LEFT_W).abs() <= EPS,
            "{editor_label}: LEFT fixed sibling must keep width {LEFT_W}; got {w}. \
             left = {left:?}",
            w = left.size.width,
        );
        assert!(
            (right.size.width - RIGHT_W).abs() <= EPS,
            "{editor_label}: RIGHT fixed sibling must keep width {RIGHT_W}; got {w}. \
             right = {right:?}",
            w = right.size.width,
        );

        // (2) THE anti-displacement pin: the right sibling's right edge stays
        //     within the viewport. Pre-fix the rigid c.max editor over-subscribed
        //     the line and pushed the right box to origin.x ~680 (right edge
        //     ~800) — off-screen.
        let right_edge = right.origin.x + right.size.width;
        assert!(
            right_edge <= VIEW.width + EPS,
            "{editor_label}: the RIGHT fixed sibling must stay WITHIN the {vw}-px \
             viewport (right edge ≤ {vw}); got right edge {right_edge}. A value \
             ~800 means the editor froze c.max as a rigid min-content floor and \
             displaced the sibling off-screen. right = {right:?}",
            vw = VIEW.width,
        );

        // (3) The editor fills ONLY the gap the siblings leave (~400), NOT the
        //     whole viewport (~600). Positions the editor between the siblings.
        assert!(
            (mid.size.width - EXPECTED_MID_W).abs() <= EPS,
            "{editor_label}: the editor must fill the GAP between the fixed \
             siblings (≈{EXPECTED_MID_W} = {vw} − {LEFT_W} − {RIGHT_W}), NOT the \
             full viewport width. got {w}. A value ~{vw} means IntrinsicFill is \
             missing and the editor grabbed the whole line. mid = {mid:?}",
            vw = VIEW.width,
            w = mid.size.width,
        );
        assert!(
            (mid.origin.x - LEFT_W).abs() <= EPS,
            "{editor_label}: the editor must begin flush after the left sibling \
             (origin.x ≈ {LEFT_W}); got {x}. mid = {mid:?}",
            x = mid.origin.x,
        );
        // Non-vacuous: the gap fill is strictly narrower than the viewport.
        assert!(
            mid.size.width + EPS < VIEW.width,
            "{editor_label} (non-vacuous): editor width ({w}) must be strictly \
             below the viewport width ({vw}). mid = {mid:?}",
            w = mid.size.width,
            vw = VIEW.width,
        );
    });
}

#[test]
fn code_area_fill_cell_does_not_displace_fixed_siblings() {
    assert_editor_does_not_displace("CodeArea", || {
        code_area(openapp_text::GapBuffer::from(
            "editor buffer\nsecond line".to_string(),
        ))
    });
}

#[test]
fn rich_doc_area_fill_cell_does_not_displace_fixed_siblings() {
    assert_editor_does_not_displace("RichDocArea", rich_doc_area);
}

// ─────────────────────────────────────────────────────────────────────────
// Localized intent pin — names the exact first-class mechanism. Catches a
// silent swap to a different contribution that might pass the behavioral gap
// test but drift the documented fill semantics.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn editors_declare_intrinsic_fill_contribution() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            assert_eq!(
                code_area(openapp_text::GapBuffer::from("x".to_string()))
                    .taffy_style_contribution(),
                Some(TaffyStyleContribution::IntrinsicFill),
                "CodeArea must contribute IntrinsicFill (grow 1 / shrink 1 / \
                 basis 0) — the fill-the-parent shape shared with TextArea — so \
                 it never freezes c.max as a sibling-displacing min-content floor.",
            );
            assert_eq!(
                rich_doc_area().taffy_style_contribution(),
                Some(TaffyStyleContribution::IntrinsicFill),
                "RichDocArea must contribute IntrinsicFill (grow 1 / shrink 1 / \
                 basis 0) — the fill-the-parent shape shared with RichTextArea.",
            );
        });
    });
}
