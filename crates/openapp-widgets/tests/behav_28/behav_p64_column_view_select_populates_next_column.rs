//! INTENTIONAL RED — EXPECTED TO FAIL until phase6.4-ProAppStructural p64-05
//! (card p64-05-column-view-core; the INTERACTION arm
//! `p64_column_view_real_mousedown_repopulates_next_column` greens at p64-06).
//!
//! # The interaction arm (p64-06)
//!
//! `p64_column_view_real_mousedown_repopulates_next_column` drives the SAME
//! column-1 repopulation through a REAL `UiEvent::MouseDown` dispatched into the
//! production `Widget::handle` (a fresh `EventCtx`, the bare-EventCtx idiom),
//! NOT the public `select_in_column` helper. The card p64-06 lands the
//! `Widget::handle` MouseDown `(column, row)` hit-test arm that recovers
//! widget-local coords from the cached paint bounds and edits `selection_path`.
//! Band-aid-immune: (1) col-1 empty before the click; (2) the MouseDown returns
//! `EventResult::Handled`; (3) `selection_path` grows `0 -> 1`; (4) exactly
//! `child_count(Apples)` `DrawParagraph` ops land in col-1's x-band after — all
//! produced by a real click. The arm also pins the DEFAULT `AxRole::Tree` a11y
//! emit. AP#18: reverting the `Widget::handle` MouseDown arm (so it returns
//! `Ignored`) re-REDs assertions (2)/(3)/(4).
//!
//! # What this pins (band-aid-immune, behavioral)
//!
//! WIDGETS.md §"Collection / data-driven" (docs/WIDGETS.md:2439, :2530) ships a
//! Miller-columns `ColumnView` over a `TreeModel` (the multi-column variant of
//! `TreeView`): selecting a node-with-children in column `i` populates column
//! `i+1` with that node's children. This is the defining behavior of the
//! widget.
//!
//! The DOWNSTREAM OBSERVABLE is the real ink the widget paints, captured as a
//! `MockPainter` op-stream:
//!
//! - **BEFORE any selection**, ZERO `PaintCall::DrawParagraph` ops have an
//!   `origin.x` inside column-1's x-band `[col_width, 2*col_width)` — column 1
//!   is empty because nothing in column 0 is selected.
//! - **AFTER driving a selection of a node-with-children in column 0** (via the
//!   public `ColumnView::select_in_column` helper that writes the internal
//!   `selection_path` Signal), the next paint emits EXACTLY
//!   `child_count(selected)` `DrawParagraph` ops whose `origin.x` lands in
//!   column-1's x-band — one label per child of the selected node.
//!
//! Backed by a public read of the `selection_path` Signal: its length grows
//! `0 -> 1` across the selection.
//!
//! This is band-aid-immune: it is REAL ink at a REAL x-offset, produced by the
//! genuine `Renderable::paint` body walking `TreeModel::child()` /
//! `child_count()` of each selected-path node to populate the next column,
//! under `on_main` + `SignalScope::run`. A stub that paints column 0 only, or
//! that hard-codes a fixed number of column-1 rows, fails the exact-count
//! assertion; a stub that ignores the selection write leaves column 1 empty and
//! fails the "grew to child_count" assertion.
//!
//! ## Why RED today (the gap, re-derived on b6253acc)
//!
//! `ColumnView` / the `column_view()` free fn DO NOT EXIST in
//! `crates/openapp-widgets/src` — there is no `column_view.rs` module, no
//! `pub mod column_view` / `pub use column_view::{...}` in
//! `crates/openapp-widgets/src/lib.rs`, and no `ColumnView` re-export at the
//! umbrella top-level (`crates/openapp/src/lib.rs`, the
//! `pub use openapp_widgets::{...}` blocks) or in the umbrella `pub mod prelude`
//! block (`crates/openapp/src/lib.rs:~1390`). The only `ColumnView` mentions in
//! the tree are doc prose (`docs/WIDGETS.md`, `docs/MODEL_VIEW.md`).
//!
//! So today this witness DOES NOT COMPILE: `openapp_widgets::{column_view,
//! ColumnView}` are unresolved names. That is a RED for the right reason — the
//! production widget + its public surface are absent. Once
//! `p64-05-column-view-core` lands the widget + the 4-site dual re-export,
//! this compiles and the column-1-population assertions pass.
//!
//! The two source-presence guards below ALSO pin the public-surface re-export
//! at BOTH sites independently (the new-widget public-surface idiom): a
//! top-level `pub use openapp_widgets::{ColumnView, column_view}` alone must NOT
//! false-green the witness — the umbrella `pub mod prelude` body must ALSO carry
//! the symbols (the prelude body is extracted and checked on its own so a
//! top-level-only add cannot satisfy it).
//!
//! ## Greens on
//!
//! phase6.4-ProAppStructural column-view (card p64-05-column-view-core):
//!   * NEW `crates/openapp-widgets/src/column_view.rs`: `ColumnView<M: TreeModel>`
//!     holding an internal `selection_path: Signal<Vec<M::NodeId>>` + the free fn
//!     `column_view(model) -> ColumnView<M>`;
//!   * self-managing `Renderable::layout`/`paint` (the RadioGroup/Tree idiom — NO
//!     dynamic()/show reactive-swap node, which is P0-dead on the prod mount
//!     path) that reads `selection_path` and walks `model.child()` /
//!     `child_count()` to populate column `i+1` from column-`i`'s selected node;
//!   * a public `select_in_column(column, row)` helper that
//!     `selection_path.update(truncate-to-`column`+push child)` and a public
//!     `selection_path_signal()` read accessor;
//!   * the 4-site dual re-export: `pub mod column_view` + `pub use` in
//!     `crates/openapp-widgets/src/lib.rs`, the umbrella top-level
//!     `pub use openapp_widgets::{ColumnView, column_view}`, AND the umbrella
//!     `pub mod prelude` `pub use crate::{ColumnView, column_view}`.
//!
//! ## AP#18 revert-replay
//!
//! Reverting the `select_in_column` -> `selection_path` write (or the per-column
//! `model.child()` population in `paint`) leaves column 1 empty after the
//! selection: the next paint emits ZERO `DrawParagraph` ops in column-1's x-band
//! and the `selection_path` length stays 0 -> re-RED.
//!
//! DO NOT delete, #[ignore], or weaken this test. Registry:
//! docs/build/phase6.4-ProAppStructural/INDEX.md.

#![forbid(unsafe_code)]

use openapp_a11y::AxRole;
use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_model::MapTreeModel;
use openapp_platform::{Modifiers, MouseButton, UiEvent};
use openapp_signals::SignalScope;
use openapp_widget::{EventResult, Widget};
use openapp_widgets::{column_view, ColumnView};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, MockPainter};

// ── Per-column geometry the widget lays out columns at ──────────────────────
//
// Columns tile left-to-right at a fixed width; column `i` occupies the x-band
// `[i*COL_W, (i+1)*COL_W)`. The widget's exact internal column width is its own
// concern, so the witness reads it back from where column 0's labels actually
// painted (see `column_band_of`) rather than hard-coding it.
const COL_W: f32 = 200.0;
const VIEW_W: f32 = COL_W * 3.0; // room for 3 columns
const VIEW_H: f32 = 600.0;

fn bounds() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: VIEW_W,
            height: VIEW_H,
        },
    }
}

// ── A Miller-columns fixture tree (a REAL `MapTreeModel`, the shipped v0.1
//    tree-side model — stable u64 NodeIds, NOT positional paths) ─────────────
//
//   0 (root)
//   ├── 10  "Apples"   ──► children 100,101,102        (a node WITH children)
//   ├── 11  "Bananas"  ──► (leaf)
//   └── 12  "Cherries" ──► children 120,121            (a node WITH children)
//
// Column 0 paints the root's 3 children {10,11,12}. Selecting node 10 (which
// has 3 children) must populate column 1 with EXACTLY 3 labels {100,101,102}.
const ROOT: u64 = 0;
const APPLES: u64 = 10;
const APPLES_CHILDREN: [u64; 3] = [100, 101, 102];

/// Build the Miller fixture tree as a genuine `MapTreeModel<u64, String>` (the
/// shipped `openapp-model` tree-side model), so the `ColumnView` drives a REAL
/// `TreeModel` — `child()`/`child_count()`/`item()`/`subscribe()` are the
/// production impls, not hand-rolled stubs.
fn miller_tree() -> MapTreeModel<u64, String> {
    let mut t = MapTreeModel::<u64, String>::new(ROOT, "root".into());
    // Column-0 nodes (root's children).
    t.insert_child(ROOT, APPLES, "Apples".into()).unwrap();
    t.insert_child(ROOT, 11, "Bananas".into()).unwrap();
    t.insert_child(ROOT, 12, "Cherries".into()).unwrap();
    // Apples' children (column 1 once Apples is selected).
    t.insert_child(APPLES, APPLES_CHILDREN[0], "Granny Smith".into())
        .unwrap();
    t.insert_child(APPLES, APPLES_CHILDREN[1], "Fuji".into())
        .unwrap();
    t.insert_child(APPLES, APPLES_CHILDREN[2], "Gala".into())
        .unwrap();
    // Cherries' children (a second expandable node, so column 1 is not vacuous).
    t.insert_child(12, 120, "Bing".into()).unwrap();
    t.insert_child(12, 121, "Rainier".into()).unwrap();
    t
}

/// Count `DrawParagraph` ops whose `origin.x` lands in column `i`'s x-band
/// `[i*COL_W, (i+1)*COL_W)`.
fn paragraphs_in_column(mock: &MockPainter, i: usize) -> usize {
    let lo = i as f32 * COL_W;
    let hi = (i as f32 + 1.0) * COL_W;
    mock.calls
        .iter()
        .filter_map(|c| c.paragraph_origin())
        .filter(|origin| origin.x >= lo && origin.x < hi)
        .count()
}

#[test]
fn p64_column_view_selecting_node_with_children_populates_next_column() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let model = miller_tree();
            let expected = model.child_count(APPLES);
            let cv: ColumnView<MapTreeModel<u64, String>> =
                column_view(model, openapp_widgets::TreeCell::display);

            // ── BEFORE selection: column 0 shows the root's 3 children; column
            //    1 is EMPTY (nothing selected). ──────────────────────────────
            let cv = MountedColumns::new(cv);
            let before = paint_columns(&cv, bounds());
            let col0_before = paragraphs_in_column(&before, 0);
            let col1_before = paragraphs_in_column(&before, 1);

            assert_eq!(
                col0_before, 3,
                "harness sanity: column 0 must paint the root's 3 children \
                 (Apples/Bananas/Cherries) as 3 DrawParagraph ops in band 0; got {col0_before}"
            );
            assert_eq!(
                col1_before,
                0,
                "P64 WITNESS precondition: BEFORE any selection, column 1's x-band \
                 [{COL_W}, {}) must contain ZERO DrawParagraph ops — nothing in column 0 \
                 is selected yet. Got {col1_before}.",
                2.0 * COL_W
            );

            // ── DRIVE the selection through the PRODUCTION path: select the
            //    node-with-children at (column 0, row 0) = node 10 "Apples".
            //    `select_in_column` writes the internal `selection_path` Signal
            //    (truncate-to-column then push the child at that row). ─────────
            let path_len_before = cv.path_for_test().len();
            cv.select_row_for_test(0, 0);
            let path_len_after = cv.path_for_test().len();

            assert_eq!(
                path_len_before, 0,
                "P64 WITNESS: the selection_path Signal must start empty; got {path_len_before}"
            );
            assert_eq!(
                path_len_after, 1,
                "P64 WITNESS (band-aid-immune state read): selecting a node in column 0 must \
                 grow the selection_path Signal from 0 to 1 entry (the selected node). Got \
                 {path_len_after} — the select_in_column -> selection_path write is being dropped."
            );

            // ── AFTER selection: the next paint must populate column 1 with
            //    EXACTLY child_count(selected) = 3 labels (Apples' children). ──
            let after = paint_columns(&cv, bounds());
            let col1_after = paragraphs_in_column(&after, 1);

            assert_eq!(expected, APPLES_CHILDREN.len(), "fixture self-check");
            assert_eq!(
                col1_after,
                expected,
                "P64 WITNESS (INTENDED RED until column-view's self-managing paint walks \
                 model.child() to populate the next column): after selecting node {APPLES} \
                 (\"Apples\", child_count={expected}) in column 0, the next paint must emit \
                 EXACTLY {expected} DrawParagraph ops in column 1's x-band [{COL_W}, {}). Got \
                 {col1_after}. The paint body is not reading selection_path / not walking \
                 model.child() to render the next column.",
                2.0 * COL_W
            );
        });
    });
}

// ── The INTERACTION arm (p64-06): a REAL MouseDown repopulates column 1 ──────
//
// Identical downstream observable to the core arm, but the selection is driven
// by a genuine `UiEvent::MouseDown { button: Left }` dispatched through the
// production `Widget::handle` (NOT the public `select_in_column` helper).
// The hit-test recovers widget-local `(column, row)` from the bounds the prior
// paint cached, so the witness paints ONCE first to seed `last_paint_bounds`,
// then clicks at the on-screen position of "Apples" in column 0.

/// Dispatch one `UiEvent` through the PRODUCTION `Widget::handle` path via
/// a fresh `EventCtx` (the bare-EventCtx idiom — `EventCtx::new` with a fresh
/// `InterceptionStack`, no harness queue).
fn dispatch(
    cv: &MountedColumns<MapTreeModel<u64, String>>,
    signals: &SignalScope,
    event: UiEvent<openapp_geo::space::Committed>,
) -> EventResult {
    let _ = signals;
    cv.dispatch(&event)
}

#[test]
fn p64_column_view_real_mousedown_repopulates_next_column() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let model = miller_tree();
            let expected = model.child_count(APPLES);
            let cv: ColumnView<MapTreeModel<u64, String>> =
                column_view(model, openapp_widgets::TreeCell::display);

            // ── PAINT ONCE to cache `last_paint_bounds` (the hit-test depends
            //    on it) and confirm column 1 is EMPTY before any click. ───────
            let cv = MountedColumns::new(cv);
            let before = paint_columns(&cv, bounds());
            let col1_before = paragraphs_in_column(&before, 1);
            assert_eq!(
                col1_before,
                0,
                "P64-06 WITNESS precondition: BEFORE the click, column 1's x-band \
                 [{COL_W}, {}) must contain ZERO DrawParagraph ops. Got {col1_before}.",
                2.0 * COL_W
            );

            // ── (1) DRIVE a REAL MouseDown at the on-screen position of
            //    "Apples" (column 0, row 0). Column 0 occupies the x-band
            //    [0, COL_W); row 0 occupies the top COLUMN_ROW_HEIGHT band — a
            //    click at (10, 10) lands squarely inside (column 0, row 0). ────
            let path_len_before = cv.path_for_test().len();
            let result = dispatch(
                &cv,
                &scope,
                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(10.0, 10.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );

            // ── (2) the MouseDown was HANDLED (a real selection was made). ────
            assert_eq!(
                result,
                EventResult::Handled,
                "P64-06 WITNESS: a left MouseDown at (column 0, row 0) = \"Apples\" (a \
                 node WITH children) must be Handled by the Widget::handle hit-test \
                 arm. Got {result:?} — the MouseDown hit-test arm is missing / returns Ignored."
            );

            // ── (3) `selection_path` grew 0 -> 1 (a genuine Signal value, read
            //    via the public accessor — not a return proxy). ───────────────
            let path_len_after = cv.path_for_test().len();
            assert_eq!(
                path_len_before, 0,
                "P64-06 WITNESS: the selection_path Signal must start empty; got {path_len_before}"
            );
            assert_eq!(
                path_len_after, 1,
                "P64-06 WITNESS (band-aid-immune state read): a REAL MouseDown in column 0 must \
                 grow the selection_path Signal from 0 to 1 entry. Got {path_len_after} — the \
                 Widget::handle MouseDown arm is not writing selection_path."
            );

            // ── (4) AFTER the click: the next paint repopulates column 1 with
            //    EXACTLY child_count(Apples) = 3 labels, produced by the genuine
            //    paint walk over model.child() — NOT the public helper. ────────
            let after = paint_columns(&cv, bounds());
            let col1_after = paragraphs_in_column(&after, 1);
            assert_eq!(expected, APPLES_CHILDREN.len(), "fixture self-check");
            assert_eq!(
                col1_after,
                expected,
                "P64-06 WITNESS (INTENDED RED until the Widget::handle MouseDown hit-test \
                 arm lands): after a REAL click on node {APPLES} (\"Apples\", child_count=\
                 {expected}) in column 0, the next paint must emit EXACTLY {expected} \
                 DrawParagraph ops in column 1's x-band [{COL_W}, {}). Got {col1_after}.",
                2.0 * COL_W
            );

            // ── a11y obligation: Widget::accessibility() publishes the DEFAULT
            //    AxRole::Tree (p64-06's a11y emit; pinned by AP#18 — deleting the
            //    accessibility() body re-REDs this). ───────────────────────────
            let node = cv
                .inspect(Widget::accessibility)
                .expect("P64-06 WITNESS: ColumnView must publish a default AccessibilityNode");
            assert_eq!(
                node.role,
                AxRole::Tree,
                "P64-06 WITNESS (a11y): ColumnView is a hierarchy navigator → it must publish \
                 the default AxRole::Tree (the shipped Tree role). Got {:?}.",
                node.role
            );
        });
    });
}

// ── Public-surface guards: pin the dual re-export at BOTH sites independently ─
//
// The behavioral test above already requires `openapp_widgets::{ColumnView,
// column_view}` to resolve. These source-presence guards additionally pin the
// UMBRELLA surface: the top-level `pub use openapp_widgets::{...}` re-export AND
// the umbrella `pub mod prelude` block must BOTH carry `ColumnView` +
// `column_view`. The prelude body is EXTRACTED and checked on its own, so a
// top-level-only add cannot false-green the prelude guard (the new-widget
// public-surface idiom). Comments are stripped before matching so a mention in
// a `//` comment does not count.

/// Read the umbrella crate's `lib.rs`, comment-stripped (whole-line `//`
/// comments removed), so source-presence checks pin REAL `pub use` lines, not
/// prose.
fn umbrella_lib_rs_no_comments() -> String {
    let src = include_str!("../../../openapp/src/lib.rs");
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n")
}

/// Extract just the body of the umbrella `pub mod prelude { ... }` block so a
/// top-level re-export elsewhere in the file cannot satisfy the prelude guard.
fn umbrella_prelude_body() -> String {
    let src = umbrella_lib_rs_no_comments();
    let start = src
        .find("pub mod prelude")
        .expect("umbrella lib.rs must declare `pub mod prelude`");
    // Walk braces from the first `{` after the declaration to its match.
    let after = &src[start..];
    let open = after.find('{').expect("prelude block opening brace");
    let bytes = after.as_bytes();
    let mut depth = 0usize;
    let mut end = open;
    for (i, &b) in bytes.iter().enumerate().skip(open) {
        match b {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    end = i;
                    break;
                }
            }
            _ => {}
        }
    }
    after[open + 1..end].to_string()
}

#[test]
fn p64_column_view_reexported_at_umbrella_top_level() {
    let src = umbrella_lib_rs_no_comments();
    assert!(
        src.contains("ColumnView"),
        "P64 WITNESS (public-surface, INTENDED RED until column-view lands the umbrella \
         re-export): the umbrella crate `crates/openapp/src/lib.rs` must re-export `ColumnView` \
         from `openapp_widgets` at the top level (a `pub use openapp_widgets::{{...}}` block)."
    );
    assert!(
        src.contains("column_view"),
        "P64 WITNESS (public-surface): the umbrella crate must also re-export the `column_view` \
         free fn at the top level."
    );
}

#[test]
fn p64_column_view_in_umbrella_prelude_block() {
    let prelude = umbrella_prelude_body();
    assert!(
        prelude.contains("ColumnView"),
        "P64 WITNESS (public-surface, INTENDED RED until column-view lands the prelude \
         re-export): the umbrella `pub mod prelude {{ ... }}` block body must carry `ColumnView` \
         so `use openapp::prelude::*;` reaches it. A top-level-only re-export does NOT satisfy \
         this — the prelude body is extracted and checked on its own."
    );
    assert!(
        prelude.contains("column_view"),
        "P64 WITNESS (public-surface): the umbrella prelude block body must also carry the \
         `column_view` free fn."
    );
}

use openapp_model::TreeNavigation as _;

// U4-9: detached ColumnView fixtures now observe its mounted columns.
use common::column_fixture::{paint_columns, MountedColumns};
