//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ IntrinsicFill editors carry a HUG-PREFERRED size — a hug-sized      ║
//! ║ ancestor chain renders a visible editor, never a silent 0-area.     ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! THE BUG these pin (the hug-collapse footgun, the flip side of the
//! fill-leaf displacement class): an `IntrinsicFill` leaf (TextArea /
//! RichTextArea / CodeArea / RichDocArea) had ZERO intrinsic extent — `Auto ×
//! Auto` size + `basis 0` and no measure — so any HUG-sized ancestor chain
//! gave it zero space and the editor silently vanished:
//!   * `root(column > bare column > editor)` → editor 900×0 (NO wrapper
//!     involved — plain flexbox hug over a zero-intrinsic child);
//!   * `row[box, dynamic > bare column > editor]` → 0×0 (the pass-through
//!     wrapper classifier reads the bare column as hug, and its anchored
//!     child-facing regime drops even the cross-stretch);
//!   * only the window-root viewport pin masked the class at top level.
//!
//! THE FIX (the IntrinsicFill × measure COMPOSE, `shadow.rs`): each editor
//! declares a `measure_context` whose answer is its PREFERRED extent (the
//! desktop-toolkit sizeHint idiom — a few line boxes; a definite width offer
//! is echoed so the min-content width probe stays 0). The reconciler keeps
//! the fill facets (grow 1 / shrink 1 / Stretch), flips `basis` to `Auto`
//! (so DEFINITE-available-space auto sizing sums real content, not a 0
//! basis) and stamps an explicit ZERO `min_size` (so the preferred NEVER
//! becomes a shrink floor — the displacement cure is preserved exactly).
//!
//! Every observable is a SOLVED absolute `Rect` from the production
//! `WidgetBounds` sidecar (`Runtime::bounds_for_test_support`).
//!
//! # AP#18 revert-replay (each facet has a dedicated, verified signature)
//!
//! * Disabling the COMPOSE branch (editors fall to the generic measure-leaf
//!   overwrite, grow 0) → the four FILL-context witnesses RED — (3)/(4),
//!   (5), (6), (7) — the editors stop filling (verified: 4 FAILED).
//! * Reverting ONLY `basis: Auto` → `Length(0)` → witness (2) RED alone
//!   (the Definite-available-space arm sums bases; verified: 1 FAILED).
//! * Dropping ONLY the zero-`min_size` stamp → witness (7) RED alone (the
//!   preferred becomes a shrink floor; verified: 1 FAILED).
//! * Removing a WIDGET's `measure_context` (compose intact) → that widget's
//!   hug witnesses RED alone — CodeArea: (1)+(2) (verified: 2 FAILED, the
//!   0-collapse returns).
//!
//! DO NOT delete / `#[ignore]` / weaken.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo test -p openapp-widgets --features __test-support \
//!   --test behav_intrinsic_fill_hug_preferred
//! ```

#![forbid(unsafe_code)]

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_widget::{dynamic, Widget, WidgetApp, WidgetArena};
use openapp_widgets::{code_area_shared, column, rich_doc_area, row, text_area};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

const EPS: f32 = 0.5;
const WIN: Size = Size {
    width: 900.0,
    height: 600.0,
};

/// CodeArea's grid: `font_size 13 × LINE_HEIGHT_FACTOR 1.5` — the widget's
/// own SSOT, restated here as the witness pin (a drift fails loudly).
const CODE_LINE_H: f32 = 13.0 * 1.5;
/// The editor-family hug-preferred extents (4 lines tall, 16 line boxes ≈
/// 24 em wide) — the `HUG_PREFERRED_*` constants' contract.
const CODE_PREF_H: f32 = CODE_LINE_H * 4.0; // 78
const CODE_PREF_W: f32 = CODE_LINE_H * 16.0; // 312
/// RichDocArea's documented v0.1 hug line box: 16 pt default body × 1.5.
const DOC_PREF_H: f32 = 16.0 * 1.5 * 4.0; // 96

fn collect(arena: &WidgetArena, root: WidgetId, out: &mut Vec<WidgetId>) {
    out.push(root);
    let mut kids = Vec::new();
    if let Some(w) = arena.get(root) {
        w.children(&mut kids);
    }
    for k in kids {
        collect(arena, k, out);
    }
}

/// The single node whose `type_name` CONTAINS `needle` (the editors keep the
/// default `std::any::type_name`, so exact matching is fragile by design).
fn node_containing(
    h: &HeadlessHarness<WidgetApp>,
    needle: &str,
) -> (
    WidgetId,
    openapp_geo::space::Rect<openapp_geo::space::Committed>,
) {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let root = rt.root().expect("root set");
    let arena = rt.arena();
    let mut all = Vec::new();
    collect(&arena, root, &mut all);
    let matches: Vec<WidgetId> = all
        .into_iter()
        .filter(|id| {
            arena
                .get(*id)
                .map(|w| w.type_name().contains(needle))
                .unwrap_or(false)
        })
        .collect();
    assert_eq!(
        matches.len(),
        1,
        "hug-preferred witness — expected exactly one `{needle}` node; found {n}.",
        n = matches.len(),
    );
    let id = matches[0];
    drop(arena);
    let rect = rt.bounds_for_test_support().get(id).unwrap_or_else(|| {
        panic!("hug-preferred witness — `{needle}` has no WidgetBounds entry (precondition).")
    });
    (id, rect)
}

macro_rules! harness {
    ($body:expr) => {{
        let mut h = HeadlessHarness::new(WidgetApp::new($body), WIN);
        for _ in 0..4 {
            let _ = h.tick();
        }
        h
    }};
}

fn editor() -> impl Widget {
    let m = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
        "line0\nline1\nline2".to_string(),
    ));
    code_area_shared(m)
}

fn assert_dims<S>(rect: openapp_geo::space::Rect<S>, w: f32, h: f32, label: &str) {
    assert!(
        (rect.size.width - w).abs() <= EPS && (rect.size.height - h).abs() <= EPS,
        "{label}: expected {w}×{h}, got {gw}×{gh}. rect = {rect:?}",
        gw = rect.size.width,
        gh = rect.size.height,
    );
}

// ─────────────────────────────────────────────────────────────────────────
// (1) THE filed symptom: nested bare column, NO wrapper. The editor must
//     render at its hug-preferred height, full stretched width — not 900×0.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn code_area_in_nested_bare_column_renders_at_hug_preferred() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let h = harness!(|| WidgetApp::root(column().child(column().child(editor()))));
        let (_, rect) = node_containing(&h, "CodeArea");
        assert_dims(rect, WIN.width, CODE_PREF_H, "nested-bare-column editor");
        assert!(
            rect.size.height > EPS,
            "non-vacuous: the pre-fix collapse was exactly 0-high"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (2) Wrapper variant: dynamic > column > editor, non-root, beside a fixed
//     sibling in a row. The editor is visible and takes exactly the rect it
//     takes with no wrapper (the column stretches across the row, and the
//     editor fills it — w5-150: a transparent wrapper IS its child's box); the
//     wrapper hugs the editor's preferred width. Pre-fix: 0×0. Was (before
//     w5-150): the editor at its 78-high preferred — the wrapper's own
//     top-left anchor kept the column from stretching as it does bare.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn code_area_under_pass_through_wrapper_column_is_visible() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let bare = harness!(|| {
            WidgetApp::root(
                row()
                    .child(test_box(100.0, 40.0))
                    .child(column().child(editor())),
            )
        });
        let (_, bare_ed) = node_containing(&bare, "CodeArea");
        let h = harness!(|| {
            WidgetApp::root(row().child(test_box(100.0, 40.0)).child(dynamic(
                openapp_signals::derived(|| 0_i32),
                (),
                |_, _| column().child(editor()),
            )))
        });
        let (_, ed) = node_containing(&h, "CodeArea");
        assert!(
            ed.size.width > EPS && ed.size.height > EPS,
            "wrapped nested editor: visible (the pre-fix collapse was 0×0); got {ed:?}"
        );
        assert_eq!(
            ed, bare_ed,
            "wrapped nested editor: took {ed:?}, bare it takes {bare_ed:?}"
        );
        assert_dims(ed, CODE_PREF_W, ed.size.height, "wrapped nested editor");
        let (_, dy) = node_containing(&h, "Dynamic");
        assert!(
            (dy.size.width - CODE_PREF_W).abs() <= EPS,
            "the pass-through wrapper must hug the editor's preferred width \
             ({CODE_PREF_W}); got {w}. dy = {dy:?}",
            w = dy.size.width,
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (3)+(4) Fill-context controls — the preferred must NOT change full-bleed
//     mounts: direct child of a wrapper, and direct child of a root column.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn fill_context_mounts_stay_full_bleed() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let h = harness!(|| WidgetApp::root(dynamic(
            openapp_signals::derived(|| 0_i32),
            (),
            |_, _| editor()
        )));
        let (_, rect) = node_containing(&h, "CodeArea");
        assert_dims(rect, WIN.width, WIN.height, "dynamic>editor direct");

        let h = harness!(|| WidgetApp::root(column().child(editor())));
        let (_, rect) = node_containing(&h, "CodeArea");
        assert_dims(rect, WIN.width, WIN.height, "root column>editor");
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (5) Anti-displacement invariant ON THE NEW BASIS: fixed/fill/fixed row.
//     The editor absorbs exactly the gap; both fixed siblings survive.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn displacement_row_still_exact_with_preferred_basis() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let h = harness!(|| {
            WidgetApp::root(
                row()
                    .child(test_box(80.0, 100.0))
                    .child(editor())
                    .child(test_box(120.0, 100.0)),
            )
        });
        let (_, ed) = node_containing(&h, "CodeArea");
        assert_dims(ed, WIN.width - 80.0 - 120.0, WIN.height, "gap editor");
        assert!(
            (ed.origin.x - 80.0).abs() <= EPS,
            "editor starts flush after the left sibling; got x {x}",
            x = ed.origin.x,
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (6) Distribution parity: two editors split a fill column EQUALLY (the
//     symmetric-basis contract — the basis flip must not skew peers).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn twin_editors_split_fill_column_equally() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let h = harness!(|| WidgetApp::root(column().child(editor()).child(editor())));
        let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let root = rt.root().expect("root");
        let arena = rt.arena();
        let mut all = Vec::new();
        collect(&arena, root, &mut all);
        let eds: Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> = all
            .into_iter()
            .filter(|id| {
                arena
                    .get(*id)
                    .map(|w| w.type_name().contains("CodeArea"))
                    .unwrap_or(false)
            })
            .map(|id| rt.bounds_for_test_support().get(id).expect("bounds"))
            .collect();
        drop(arena);
        assert_eq!(eds.len(), 2, "two editors expected");
        assert!(
            (eds[0].size.height - 300.0).abs() <= EPS && (eds[1].size.height - 300.0).abs() <= EPS,
            "equal 300/300 split expected; got {a} / {b}",
            a = eds[0].size.height,
            b = eds[1].size.height,
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (7) The squeeze: preferred must NEVER be a floor. 20px left → editor 20px.
//     Pins the explicit zero-`min_size` facet (min-size:auto would floor at
//     the preferred and re-open bounded displacement).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn squeeze_cell_still_compresses_editor_to_zero_floor() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let h = harness!(|| {
            WidgetApp::root(column().child(editor()).child(test_box(100.0, 580.0)))
        });
        let (_, ed) = node_containing(&h, "CodeArea");
        assert_dims(ed, WIN.width, WIN.height - 580.0, "squeezed editor");
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (8)/(9)/(10) The FAMILY sweep: TextArea, RichTextArea, RichDocArea in the
//     nested-bare-column symptom shape. TextArea/RTA row boxes are
//     caret-seeded (repaints refine them), so those two pin a VISIBLE BAND
//     (a collapse fails the lower bound); RichDocArea's documented 16pt×1.5
//     v0.1 line box pins exactly.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn text_area_in_nested_bare_column_is_visible() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let h = harness!(|| {
            WidgetApp::root(column().child(column().child(
                text_area(openapp_text::GapBuffer::from("alpha\nbeta".to_string())).build(),
            )))
        });
        let (_, rect) = node_containing(&h, "TextArea");
        assert!(
            rect.size.height >= 40.0 && rect.size.height <= 200.0,
            "TextArea hug-preferred must be a VISIBLE band (40..=200); got {h}. \
             0 means the hug collapse is back. rect = {rect:?}",
            h = rect.size.height,
        );
        assert!(
            (rect.size.width - WIN.width).abs() <= EPS,
            "full stretched width expected; got {w}",
            w = rect.size.width,
        );
    });
}

#[test]
fn rich_text_area_in_nested_bare_column_is_visible() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let h = harness!(|| {
            WidgetApp::root(
                column().child(
                    column().child(
                        openapp_widgets::rich_text_area(openapp_text::StyledString::with_text(
                            "alpha\nbeta",
                            openapp_text::RichStyle::plain(),
                        ))
                        .build(),
                    ),
                ),
            )
        });
        let (_, rect) = node_containing(&h, "RichTextArea");
        assert!(
            rect.size.height >= 40.0 && rect.size.height <= 200.0,
            "RichTextArea hug-preferred must be a VISIBLE band (40..=200); got {h}. \
             rect = {rect:?}",
            h = rect.size.height,
        );
    });
}

#[test]
fn rich_doc_area_in_nested_bare_column_renders_at_hug_preferred() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let h = harness!(|| WidgetApp::root(column().child(column().child(rich_doc_area()))));
        let (_, rect) = node_containing(&h, "RichDocArea");
        assert_dims(rect, WIN.width, DOC_PREF_H, "nested-bare-column doc area");
    });
}
