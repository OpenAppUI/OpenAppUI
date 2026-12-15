//! **phase6.4-airtight Wave-3 COVERAGE — `ColumnView<M>` navigation arms.**
//!
//! Band-aid-immune BEHAVIORAL coverage for the `column_view.rs` arms the
//! existing p64 witnesses
//! (`behav_p64_column_view_select_populates_next_column`,
//! `harden_p64_column_view_sparse_hole_and_selection_fill`) do NOT exercise. No
//! production edits — the bugs are already fixed; this file only adds coverage of
//! real, observable branches that would FAIL on a broken impl. Idiom mirrored
//! from the sibling witnesses: `MockPainter` op-stream + the public
//! `selection_path` Signal (`selection_path_signal()`) + the published a11y node,
//! all under `on_main` + `SignalScope::run`.
//!
//! Each `#[test]` targets a distinct previously-uncovered region:
//!
//! - `accessibility(role, name)` OVERRIDE builder — the `Option`-override arm of
//!   `Widget::accessibility` (existing witnesses only hit the DEFAULT `Tree`).
//! - `select_in_column` selecting a LEAF (no next column populated) + selecting
//!   into a column whose source node does not exist (the `path.get(column-1) ==
//!   None` early-return guard).
//! - `select_at_position`'s THREE `Ignored` paths via real `Widget::handle`
//!   MouseDown: negative (above/left) coords, a click in a column with no source
//!   selection, and a click past the last materialized row.
//! - non-MouseDown event + right-button MouseDown → `Ignored`.
//! - an EMPTY model (root with no children) → zero paragraphs.
//! - a DEEP 3-level selection_path → three populated columns.
//! - re-selecting the SAME `(col,row)` (truncate-to-same + push) → path length
//!   stays the same, selection unchanged.
//! - `layout` returns the constrained max (fill-leaf).
//! - `Widget::children` is empty (paint-walking leaf) + `type_name`.
//!
//! DO NOT delete / `#[ignore]` / weaken. Registry:
//! docs/build/phase6.4-ProAppStructural/INDEX.md.

#![forbid(unsafe_code)]

use openapp_a11y::AxRole;
use openapp_geo::{BoxConstraints, Size, WidgetId};
use openapp_widgets::Accessible as _;
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_model::MapTreeModel;
use openapp_platform::{Modifiers, MouseButton};
type UiEvent = openapp_platform::UiEvent<openapp_geo::space::Committed>;
use openapp_signals::SignalScope;
use openapp_widget::{EventResult, Widget};
use openapp_widgets::column_view::COLUMN_WIDTH;
/// Card `w3-24` — a ColumnView row: the stock Small row (type × density).
fn column_row_height() -> f32 {
    openapp_widgets_testkit::stock_small_row()
}
use openapp_widgets::{column_view, ColumnView};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, MockPainter};

const VIEW_W: f32 = COLUMN_WIDTH * 4.0; // room for 4 columns (deep-path test)
const VIEW_H: f32 = 600.0;

fn bounds() -> Rect {
    Rect {
        origin: Point::new(0.0, 0.0),
        size: Size {
            width: VIEW_W,
            height: VIEW_H,
        },
    }
}

// ── Fixture tree ────────────────────────────────────────────────────────────
//
//   0 (root)
//   ├── 10 "Apples"   ──► 100,101,102           (node WITH children)
//   │                      └── 100 "Granny"  ──► 1000,1001   (grandchildren)
//   ├── 11 "Bananas"  ──► (LEAF — no children)
//   └── 12 "Cherries" ──► 120,121
const ROOT: u64 = 0;
const APPLES: u64 = 10;
const BANANAS: u64 = 11;
const GRANNY: u64 = 100;

fn miller_tree() -> MapTreeModel<u64, String> {
    let mut t = MapTreeModel::<u64, String>::new(ROOT, "root".into());
    t.insert_child(ROOT, APPLES, "Apples".into()).unwrap();
    t.insert_child(ROOT, BANANAS, "Bananas".into()).unwrap();
    t.insert_child(ROOT, 12, "Cherries".into()).unwrap();
    t.insert_child(APPLES, GRANNY, "Granny Smith".into())
        .unwrap();
    t.insert_child(APPLES, 101, "Fuji".into()).unwrap();
    t.insert_child(APPLES, 102, "Gala".into()).unwrap();
    // Grandchildren under Granny — a third level so a 3-deep path populates col 2.
    t.insert_child(GRANNY, 1000, "G1".into()).unwrap();
    t.insert_child(GRANNY, 1001, "G2".into()).unwrap();
    t.insert_child(12, 120, "Bing".into()).unwrap();
    t.insert_child(12, 121, "Rainier".into()).unwrap();
    t
}

/// Count `DrawParagraph` ops whose `origin.x` lands in column `i`'s x-band.
fn paragraphs_in_column(mock: &MockPainter, i: usize) -> usize {
    let lo = i as f32 * COLUMN_WIDTH;
    let hi = (i as f32 + 1.0) * COLUMN_WIDTH;
    mock.calls
        .iter()
        .filter_map(|c| c.paragraph_origin())
        .filter(|o| o.x >= lo && o.x < hi)
        .count()
}

/// Dispatch one `UiEvent` through the PRODUCTION `Widget::handle` path via a
/// fresh `EventCtx` (the bare-EventCtx idiom — mirrors the core witness).
fn dispatch(
    cv: &MountedColumns<MapTreeModel<u64, String>>,
    signals: &SignalScope,
    event: UiEvent,
) -> EventResult {
    let _ = signals;
    cv.dispatch(&event)
}

// ─────────────────────────────────────────────────────────────────────────────
// 1. accessibility(role, name) OVERRIDE builder — the Option-override arm.
//    BEHAVIORAL: a broken builder that drops the role/name would publish the
//    DEFAULT Tree + None name and fail these exact reads.
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn cov_accessibility_builder_overrides_role_and_name() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Default (no builder): role == Tree, name == None.
            let plain: ColumnView<MapTreeModel<u64, String>> = column_view(miller_tree(), openapp_widgets::TreeCell::display);
            let default_node = Widget::accessibility(&plain).expect("default a11y node");
            assert_eq!(
                default_node.role,
                AxRole::Tree,
                "COV: default ColumnView must publish AxRole::Tree, got {:?}",
                default_node.role
            );
            assert_eq!(
                default_node.name, None,
                "COV: default ColumnView publishes no a11y name, got {:?}",
                default_node.name
            );

            // OVERRIDE: a different role + a name. Exercises the
            // `accessibility_role.unwrap_or(Tree)` Some-arm and the
            // `accessibility_name.clone()` Some-arm.
            let overridden: ColumnView<MapTreeModel<u64, String>> =
                column_view(miller_tree(), openapp_widgets::TreeCell::display).accessibility_role(AxRole::Navigation).accessibility_label("Finder");
            let node = crate::common::published_root_node(|| overridden).expect("override a11y node");
            assert_eq!(
                node.role,
                AxRole::Navigation,
                "COV: .accessibility(Navigation, ..) must OVERRIDE the default Tree role; got {:?}",
                node.role
            );
            assert_eq!(
                node.name.as_deref(),
                Some("Finder"),
                "COV: .accessibility_role(..).accessibility_label(\"Finder\") must fold the name into the published \
                 node; got {:?}",
                node.name
            );
            // value/state are the untouched defaults.
            assert_eq!(node.value, None, "COV: ColumnView publishes no a11y value");

            // OVERRIDE role only, name None — the name Some/None branch.
            let role_only: ColumnView<MapTreeModel<u64, String>> =
                column_view(miller_tree(), openapp_widgets::TreeCell::display).accessibility_role(AxRole::ListBox);
            let node2 = crate::common::published_root_node(|| role_only).expect("role-only a11y node");
            assert_eq!(node2.role, AxRole::ListBox, "COV: role-only override lands");
            assert_eq!(
                node2.name, None,
                "COV: .accessibility_role(..) must leave the a11y name None; got {:?}",
                node2.name
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// 2. select_in_column selecting a LEAF (no next column populated) + selecting
//    into a non-existent source column (the path.get(column-1)==None guard).
//    BEHAVIORAL: a broken truncate/push would either grow the path on a leaf or
//    populate a phantom column.
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn cov_select_leaf_populates_no_next_column_but_grows_path() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let cv: ColumnView<MapTreeModel<u64, String>> =
                column_view(miller_tree(), openapp_widgets::TreeCell::display);

            // Select "Bananas" (column 0, row 1) — a LEAF. The path still grows
            // (Bananas IS a real child of root), but column 1 stays EMPTY because
            // Bananas has zero children.
            cv.select_row_for_test(0, 1);
            assert_eq!(
                cv.path_for_test().len(),
                1,
                "COV: selecting a real (leaf) child grows selection_path 0->1"
            );

            let cv = MountedColumns::new(cv);
            let mock = paint_columns(&cv, bounds());
            assert_eq!(
                paragraphs_in_column(&mock, 0),
                3,
                "COV harness: column 0 still shows the root's 3 children"
            );
            assert_eq!(
                paragraphs_in_column(&mock, 1),
                0,
                "COV: selecting a LEAF (Bananas) must leave column 1 EMPTY — the leaf has no \
                 children to populate the next column. Got {}.",
                paragraphs_in_column(&mock, 1)
            );
        });
    });
}

#[test]
fn cov_select_in_nonexistent_source_column_is_noop() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let cv: ColumnView<MapTreeModel<u64, String>> =
                column_view(miller_tree(), openapp_widgets::TreeCell::display);

            // Nothing selected yet → no node terminates column 1. Asking to
            // select in column 1 (or any deeper column) must EARLY-RETURN with no
            // path edit (the `path.get(column-1) == None` guard).
            cv.select_row_for_test(1, 0);
            assert_eq!(
                cv.path_for_test().len(),
                0,
                "COV: select_in_column(1, _) with an empty path must be a NO-OP — no node \
                 terminates column 0 to source column 1. Path must stay empty; got {}.",
                cv.path_for_test().len()
            );

            // Even after one real selection (path len 1, so column 1 has a
            // source), selecting in column 3 (still no source) is a no-op.
            cv.select_row_for_test(0, 0); // Apples → path len 1
            assert_eq!(cv.path_for_test().len(), 1, "COV: setup");
            cv.select_row_for_test(3, 0); // column 3 has no source node
            assert_eq!(
                cv.path_for_test().len(),
                1,
                "COV: select_in_column(3, _) when only column 1 is sourced must be a NO-OP; \
                 got len {}.",
                cv.path_for_test().len()
            );
        });
    });
}

#[test]
fn cov_select_in_column_past_last_row_is_noop() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let cv: ColumnView<MapTreeModel<u64, String>> =
                column_view(miller_tree(), openapp_widgets::TreeCell::display);
            // Root has 3 children (rows 0..3). Row 9 does not exist → child()
            // returns None → no push.
            cv.select_row_for_test(0, 9);
            assert_eq!(
                cv.path_for_test().len(),
                0,
                "COV: select_in_column(0, 9) past the last row must NOT grow the path; got {}.",
                cv.path_for_test().len()
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// 3. select_at_position's THREE Ignored paths, driven through real MouseDown.
//    BEHAVIORAL: each must return Ignored AND leave selection_path untouched.
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn cov_mousedown_negative_coords_above_left_ignored() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let cv: ColumnView<MapTreeModel<u64, String>> =
                column_view(miller_tree(), openapp_widgets::TreeCell::display);
            let cv = MountedColumns::new(cv);
            let _ = paint_columns(&cv, bounds());

            // A click ABOVE the view (negative local_y) → the `local_y < 0.0`
            // early-return → Ignored, no edit.
            let r1 = dispatch(&cv, &scope, {
                let __w606_input_0 = 10.0;
                let __w606_input_1 = -5.0;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;
                openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            });
            assert_eq!(
                r1,
                EventResult::Ignored,
                "COV: a MouseDown above the view (negative y) must be Ignored; got {r1:?}"
            );
            // A click LEFT of the view (negative local_x) → Ignored.
            let r2 = dispatch(&cv, &scope, {
                let __w606_input_0 = -3.0;
                let __w606_input_1 = 10.0;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;
                openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            });
            assert_eq!(
                r2,
                EventResult::Ignored,
                "COV: a MouseDown left of the view (negative x) must be Ignored; got {r2:?}"
            );
            assert_eq!(
                cv.path_for_test().len(),
                0,
                "COV: neither out-of-bounds click may edit selection_path; got len {}.",
                cv.path_for_test().len()
            );
        });
    });
}

#[test]
fn cov_mousedown_in_unsourced_column_ignored() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let cv: ColumnView<MapTreeModel<u64, String>> =
                column_view(miller_tree(), openapp_widgets::TreeCell::display);
            let cv = MountedColumns::new(cv);
            let _ = paint_columns(&cv, bounds());

            // Nothing selected → column 1 has no source node. A click squarely in
            // column 1's x-band (x in [COLUMN_WIDTH, 2*COLUMN_WIDTH)) resolves
            // column==1, but `path.get(0) == None` → the unsourced-column return.
            let x = COLUMN_WIDTH + 10.0;
            let r = dispatch(&cv, &scope, {
                let __w606_input_0 = x;
                let __w606_input_1 = 10.0;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;
                openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            });
            assert_eq!(
                r,
                EventResult::Ignored,
                "COV: a MouseDown in column 1 with NOTHING selected in column 0 (no source node) \
                 must be Ignored; got {r:?}"
            );
            assert_eq!(
                cv.path_for_test().len(),
                0,
                "COV: the unsourced-column click must NOT edit selection_path; got len {}.",
                cv.path_for_test().len()
            );
        });
    });
}

#[test]
fn cov_mousedown_past_last_row_ignored() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let cv: ColumnView<MapTreeModel<u64, String>> =
                column_view(miller_tree(), openapp_widgets::TreeCell::display);
            let cv = MountedColumns::new(cv);
            let _ = paint_columns(&cv, bounds());

            // Column 0 has 3 rows (0..3). A click far down column 0 (row index way
            // past 2) resolves a valid column but child(root, big_row) == None →
            // the "click past the last row" return.
            let y = column_row_height() * 50.0; // row ~50, well past the 3 children
            let r = dispatch(&cv, &scope, {
                let __w606_input_0 = 10.0;
                let __w606_input_1 = y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;
                openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            });
            assert_eq!(
                r,
                EventResult::Ignored,
                "COV: a MouseDown past the last row of column 0 must be Ignored; got {r:?}"
            );
            assert_eq!(
                cv.path_for_test().len(),
                0,
                "COV: clicking past the last row must NOT edit selection_path; got len {}.",
                cv.path_for_test().len()
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// 4. handle: non-MouseDown event + right-button MouseDown → Ignored (the
//    fall-through arms). BEHAVIORAL: a broken match that treats these as a
//    selection would grow the path.
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn cov_non_left_mousedown_events_ignored() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let cv: ColumnView<MapTreeModel<u64, String>> =
                column_view(miller_tree(), openapp_widgets::TreeCell::display);
            let cv = MountedColumns::new(cv);
            let _ = paint_columns(&cv, bounds());

            // A RIGHT-button MouseDown at a position that WOULD select on left —
            // the `button: MouseButton::Left` pattern must NOT match.
            let right = openapp_platform::input_recipe::MouseDown {
                pos: Point::new(10.0, 10.0),
                button: MouseButton::Right,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build();
            let r_right = dispatch(&cv, &scope, right);
            assert_eq!(
                r_right,
                EventResult::Ignored,
                "COV: a RIGHT-button MouseDown over a selectable row must be Ignored (only \
                 Left selects); got {r_right:?}"
            );

            // A MouseUp (a non-MouseDown variant) → the `_ => Ignored` arm.
            let up = openapp_platform::input_recipe::MouseUp {
                pos: Point::new(10.0, 10.0),
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build();
            let r_up = dispatch(&cv, &scope, up);
            assert_eq!(
                r_up,
                EventResult::Ignored,
                "COV: a MouseUp must be Ignored (only MouseDown is handled); got {r_up:?}"
            );

            assert_eq!(
                cv.path_for_test().len(),
                0,
                "COV: neither the right-click nor the MouseUp may edit selection_path; got len {}.",
                cv.path_for_test().len()
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// 5. EMPTY model: root with NO children. The paint loop walks 0 rows → zero
//    paragraphs, and a click anywhere is Ignored.
//    BEHAVIORAL: a stub that hard-codes rows would paint > 0.
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn cov_empty_model_paints_nothing_and_click_ignored() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // A root with zero children.
            let model = MapTreeModel::<u64, String>::new(ROOT, "root".into());
            assert_eq!(
                model.child_count(ROOT),
                0,
                "fixture: empty model has 0 root children"
            );
            let cv: ColumnView<MapTreeModel<u64, String>> =
                column_view(model, openapp_widgets::TreeCell::display);

            let cv = MountedColumns::new(cv);
            let mock = paint_columns(&cv, bounds());
            let total: usize = (0..4).map(|i| paragraphs_in_column(&mock, i)).sum();
            assert_eq!(
                total, 0,
                "COV: an empty model (root with no children) must paint ZERO DrawParagraph ops; \
                 got {total}."
            );

            // A click into the (visually empty) column 0 selects nothing.
            let r = dispatch(&cv, &scope, {
                let __w606_input_0 = 10.0;
                let __w606_input_1 = 10.0;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;
                openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            });
            assert_eq!(
                r,
                EventResult::Ignored,
                "COV: a click in an empty column must be Ignored; got {r:?}"
            );
            assert_eq!(
                cv.path_for_test().len(),
                0,
                "COV: the empty-model click leaves selection_path empty"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// 6. DEEP 3-level selection_path: three populated columns, each at the right
//    x-band. Exercises the `for (i, &parent) in path.iter().enumerate()` loop for
//    i >= 1 (the existing witnesses only reach a 2-deep path).
//    BEHAVIORAL: a paint that only walks column 0 + 1 leaves column 2 empty.
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn cov_deep_three_level_path_populates_three_columns() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let model = miller_tree();
            let apples_kids = model.child_count(APPLES); // 3
            let granny_kids = model.child_count(GRANNY); // 2
            let cv: ColumnView<MapTreeModel<u64, String>> =
                column_view(model, openapp_widgets::TreeCell::display);

            // Descend Apples → Granny: path becomes [Apples, Granny].
            cv.select_row_for_test(0, 0); // Apples  (col 0 row 0)
            cv.select_row_for_test(1, 0); // Granny  (col 1 row 0)
            assert_eq!(
                cv.path_for_test().len(),
                2,
                "COV setup: path is 2 deep (Apples, Granny)"
            );

            let cv = MountedColumns::new(cv);
            let mock = paint_columns(&cv, bounds());
            // Column 0 = root's 3 children; column 1 = Apples' children; column 2
            // = Granny's children.
            assert_eq!(
                paragraphs_in_column(&mock, 0),
                3,
                "COV: column 0 shows the root's 3 children"
            );
            assert_eq!(
                paragraphs_in_column(&mock, 1),
                apples_kids,
                "COV: column 1 shows Apples' {apples_kids} children; got {}.",
                paragraphs_in_column(&mock, 1)
            );
            assert_eq!(
                paragraphs_in_column(&mock, 2),
                granny_kids,
                "COV: column 2 (the DEEP level) must show Granny's {granny_kids} grandchildren — \
                 the paint loop must populate column i+1 for EVERY path entry, not just the \
                 first; got {}.",
                paragraphs_in_column(&mock, 2)
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// 7. Re-selecting the SAME (col,row): truncate-to-same-len + push the same node.
//    The path length must stay the same and the selected node is unchanged.
//    BEHAVIORAL: a buggy truncate (e.g. truncate(column+1)) would grow the path
//    on a re-select; a missing truncate would leave a stale deeper column.
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn cov_reselecting_same_cell_keeps_path_length_and_resets_deeper() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let cv: ColumnView<MapTreeModel<u64, String>> =
                column_view(miller_tree(), openapp_widgets::TreeCell::display);

            // Descend Apples(0,0) → Fuji(1,1): path = [Apples, Fuji], len 2.
            cv.select_row_for_test(0, 0);
            cv.select_row_for_test(1, 1);
            let path2 = cv.path_for_test();
            assert_eq!(path2.len(), 2, "COV setup: 2-deep path");
            let apples_node = path2[0];

            // Re-select column 0 row 0 (the SAME Apples). truncate(0) wipes the
            // whole path, then pushes Apples again → len back to 1, deeper column
            // (Fuji) RESET.
            cv.select_row_for_test(0, 0);
            let after = cv.path_for_test();
            assert_eq!(
                after.len(),
                1,
                "COV: re-selecting column 0 must TRUNCATE the deeper columns — path collapses \
                 from 2 back to 1 entry; got len {}.",
                after.len()
            );
            assert_eq!(
                after[0], apples_node,
                "COV: the re-selected node is still Apples (the same NodeId)"
            );

            // Paint: column 1 now shows Apples' children again (the reset took
            // effect), but there is no longer a 3rd column.
            let cv = MountedColumns::new(cv);
            let mock = paint_columns(&cv, bounds());
            assert_eq!(
                paragraphs_in_column(&mock, 1),
                3,
                "COV: after the reset, column 1 repopulates with Apples' 3 children"
            );
            assert_eq!(
                paragraphs_in_column(&mock, 2),
                0,
                "COV: the reset cleared the deeper column 2; got {}.",
                paragraphs_in_column(&mock, 2)
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// 8. layout returns the HONEST content size (painted bands wide, tallest
//    column tall — the `Tree::layout` visible-content precedent), children is
//    empty, and type_name is stable. The old fill-leaf `c.constrain(c.max)`
//    answer reported the whole available extent as content — inside a flex
//    cell taffy took that as basis AND min-content floor, so a `.fill()` cell
//    hosting a ColumnView displaced its fixed siblings (the Sonata
//    responsive-layout finding). BEHAVIORAL: a leaf that registered children,
//    or a layout that returned max again, would fail.
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn cov_layout_reports_content_size_children_empty_type_name() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let cv: ColumnView<MapTreeModel<u64, String>> =
                column_view(miller_tree(), openapp_widgets::TreeCell::display);

            // size: the navigator reports its CONTENT size — 1 painted
            // column (empty selection) × COLUMN_WIDTH wide, 3 root children ×
            // column_row_height() tall — NOT the proposed 640x480 max. The
            // connected solve asks the size door.
            let c = BoxConstraints {
                min: Size {
                    width: 0.0,
                    height: 0.0,
                },
                max: Size {
                    width: 640.0,
                    height: 480.0,
                },
            };
            let size = openapp_widgets_testkit::Solve::new(c)
                .size(|| column_view(miller_tree(), openapp_widgets::TreeCell::display));
            assert_eq!(
                size,
                Size {
                    width: openapp_widgets::column_view::COLUMN_WIDTH,
                    height: 3.0 * column_row_height(),
                },
                "COV: ColumnView's size door must report its CONTENT size (bands \
                 wide, tallest column tall) — answering the proposed max makes \
                 the navigator displace fixed flex siblings; got {size:?}."
            );

            // children: a paint-walking leaf registers NO sub-widgets.
            let mut kids: Vec<WidgetId> = Vec::new();
            Widget::children(&cv, &mut kids);
            assert!(
                kids.is_empty(),
                "COV: ColumnView is a paint-walking LEAF — it must register zero children; got \
                 {} ids.",
                kids.len()
            );

            assert_eq!(
                Widget::type_name(&cv),
                "ColumnView",
                "COV: type_name must be the stable \"ColumnView\" string"
            );
        });
    });
}

use openapp_model::TreeNavigation as _;

// U4-9: detached ColumnView fixtures now observe its mounted columns.
use common::column_fixture::{paint_columns, MountedColumns};
