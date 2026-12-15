//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ GREEN PARITY CORPUS — P4.15.14-a0 intrinsic-leaf style source.     ║
//! ║ Phase 4.15 card P4.15.14-a0 (`is_red = false`, SUBSTRATE CARD).    ║
//! ║ This file is the per-card corpus that EXTENDS the P4.15.5          ║
//! ║ shadow-parity harness (`seam_p415_shadow_parity_harness.rs`) per   ║
//! ║ the wave-3 binding — a SEPARATE per-card corpus file, NO edit to   ║
//! ║ the harness core. DO NOT delete. DO NOT `#[ignore]`. DO NOT widen  ║
//! ║ the tolerance to absorb a parity defect.                          ║
//! ║ Registry: docs/build/phase4.15/INDEX.md (P4.15.14-a0).            ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! # What this pins (the PARITY bar + the fallback-unreached seam)
//!
//! P4.15.13 made the connected `ShadowTree` authoritative but kept the old
//! per-container driver RUNNING for ONE reason: an **intrinsic leaf** that
//! provides NEITHER `taffy_style_contribution` NOR `measure_context` (`Avatar`,
//! `Button`, `ImageWidget`, …) sourced its size SOLELY from the live `Runtime.taffy`
//! tree the old driver populates (`ShadowTree::captured_style`'s
//! `live_node_style` clone OR the `live_bounds` fallback). P4.15.14-a0 gives
//! every such leaf a FIRST-CLASS size source:
//!
//! - **Mechanism A** (`TaffyStyleContribution::IntrinsicLeaf`) — a definite
//!   `Length × Length` leaf, for the theme- and width-independent
//!   fixed/configured families (`Avatar`, `ProgressSpinner`, `Badge`).
//! - **Mechanism B** (`Widget::measure_context`) — a width→`Size` closure,
//!   for the content/theme-derived (`Button`, `Checkbox`, `Chip`, …) and
//!   width-dependent (`Divider`, `Slider`, `TextField`, …) families.
//! - **Mechanism A FILL variant** (`TaffyStyleContribution::IntrinsicFill`,
//!   P4.15.14-a0c / orchestrator ruling #7) — "fill the parent-assigned box
//!   on both axes," for the one `c.max`-returning fill leaf (`TextArea`, the
//!   20th family) that neither a definite `IntrinsicLeaf` nor a width→`Size`
//!   measure context can reproduce (the available HEIGHT is a hidden runtime
//!   input both are blind to).
//!
//! For EVERY enumerated leaf this corpus asserts, in THREE placements:
//!
//! 1. **SOLO** — the leaf as the sole child under a window root.
//! 2. **FLEX ROW** — the leaf as a child in a `Row` with a fixed sibling.
//! 3. **GRID CELL** — the leaf in a `Grid` `Auto` cell.
//!
//! TWO things per placement (the CARD's gate):
//!
//! - **PARITY** — the SHADOW (connected-solve) committed rect for the leaf
//!   equals the LIVE-driver committed rect within `TOLERANCE_PX`. The old
//!   driver still runs this card, so parity is directly testable: the
//!   first-class source must reproduce the size the old bridge produced.
//! - **FALLBACK UNREACHED** — structural since heat 3 / U5-1 c: the
//!   capture-from-bridge LEAF arm is deleted, and a childless widget with no
//!   size door trips the reconcile's debug refusal, so the leaf's solve
//!   completing IS the witness.
//!
//! # Mutation resistance (the negative control)
//!
//! `negative_control_corrupted_intrinsic_leaf_breaks_parity` corrupts a
//! leaf's shadow style to a wrong size and proves the comparator FAILS (the
//! report localizes the leaf). A frozen `Size::ZERO` source would fail the
//! parity legs. A comparator hard-wired empty cannot gate anything.
//!
//! # Producers (the harness's two)
//!
//! - **Producer A (live, authoritative):** `Runtime::layout` → the live
//!   per-container bridge → committed `WidgetBounds`
//!   (`Runtime::bounds_for_test_support`).
//! - **Producer B (the shadow):** the per-window CONNECTED shadow tree,
//!   reconciled + solved via `Runtime::shadow_parity_report_for_test`.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo nextest run -p openapp-widgets --features __test-support \
//!   -E 'binary(/par_p415_intrinsic_leaf_parity/)'
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::num::NonZeroU64;

use common::on_main;
use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::GridTrack;
use openapp_paint::ImageSource;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{
    avatar, button, checkbox, chip, divider, find_bar, number_field, radio_group,
    segmented_control, spacer_of, switch, text_area, text_field, Badge, Breadcrumb, Column,
    Combobox, Grid, ImageWidget, ProgressBar, ProgressSpinner, Row, Slider, ToggleButton, Tree,
};
use std::sync::Arc;

// ── Minimal Tree fixture (BasicTreeModel) — a 2-node tree (root + 1 leaf). ──
#[derive(Clone)]
struct TreeNode {
    label: String,
    expandable: bool,
}
impl TreeNode {
    fn label(&self) -> &str {
        &self.label
    }
    fn is_expandable(&self) -> bool {
        self.expandable
    }
}

impl std::fmt::Display for TreeNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}
struct TreeFixture {
    notifier: openapp_model::TreeNotifier,
    nodes: Vec<TreeNode>,
}
impl TreeFixture {
    fn new() -> Self {
        Self {
            notifier: Default::default(),
            nodes: vec![
                TreeNode {
                    label: "Root".into(),
                    expandable: true,
                },
                TreeNode {
                    label: "Leaf".into(),
                    expandable: false,
                },
            ],
        }
    }
}
impl openapp_model::TreeNavigation for TreeFixture {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        0
    }
    fn child_slots_untracked(&self, id: Self::NodeId) -> openapp_model::TreeChildren<Self::NodeId> {
        openapp_model::TreeChildren::dense(match id {
            0 => vec![1],
            _ => vec![],
        })
    }
}

impl openapp_model::ModelPublisher for TreeFixture {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.notifier.clone()
    }
}

impl openapp_model::TreeModel for TreeFixture {
    type Item = TreeNode;

    fn parent_untracked(&self, id: u32) -> Option<u32> {
        openapp_widgets_testkit::tree_parent_by_search(self, id)
    }

    fn item_untracked(&self, id: u32) -> Option<TreeNode> {
        let node: &TreeNode = { &self.nodes[id as usize] };
        Some(node.clone())
    }

    fn is_expandable_untracked(&self, id: u32) -> bool {
        let node: &TreeNode = { &self.nodes[id as usize] };
        node.is_expandable()
    }
}

/// Parity tolerance (per dimension). The connected solve has rounding
/// DISABLED on the shadow tree (`ShadowTree::new` `disable_rounding`), and
/// the live driver rounds per-container; 1.0px absorbs that rounding-
/// composition difference without ever masking a real placement defect
/// (which is whole intrinsic extents away). Same value the P4.15.5 harness
/// (`seam_p415_shadow_parity_harness.rs:208`) uses.
const TOLERANCE_PX: f32 = 1.0;

const VIEWPORT_W: f32 = 400.0;
const VIEWPORT_H: f32 = 300.0;

fn viewport() -> Size {
    Size {
        width: VIEWPORT_W,
        height: VIEWPORT_H,
    }
}

fn children_of(rt: &Runtime, id: WidgetId) -> Vec<WidgetId> {
    let mut out = Vec::new();
    if let Some(w) = rt.arena().get(id) {
        w.children(&mut out);
    }
    out
}

/// The single descendant whose `type_name()` CONTAINS `type_substr`,
/// reachable from `root`. Substring (not exact) so a widget using the
/// default `type_name()` (the full Rust path, e.g. `…::FindBar`) still
/// matches; the only sibling in every fixture is a `Spacer` (`spacer_of`),
/// which never collides with a leaf-under-test's type name.
fn find_single(rt: &Runtime, root: WidgetId, type_substr: &str) -> WidgetId {
    let mut stack = vec![root];
    let mut found = Vec::new();
    while let Some(id) = stack.pop() {
        if rt
            .arena()
            .get(id)
            .map(|w| w.type_name().contains(type_substr))
            .unwrap_or(false)
        {
            found.push(id);
        }
        stack.extend(children_of(rt, id));
    }
    assert_eq!(
        found.len(),
        1,
        "corpus fixture: expected exactly ONE `{type_substr}` descendant, found {}",
        found.len()
    );
    found[0]
}

/// Live committed rect for `id` (Producer A).
fn live_rect(rt: &Runtime, id: WidgetId) -> Rect {
    rt.bounds_for_test_support()
        .get(id)
        .expect("live committed bounds present for the corpus leaf")
}

/// Shadow committed rect for `id` from the connected solve (Producer B).
fn shadow_rect(rt: &mut Runtime, vp: Size, id: WidgetId) -> Rect {
    rt.shadow_parity_report_for_test(vp)
        .into_iter()
        .find(|(w, _)| *w == id)
        .map(|(_, r)| r)
        .expect("shadow node present for the corpus leaf")
}

fn close(a: Rect, b: Rect) -> bool {
    (a.origin.x - b.origin.x).abs() <= TOLERANCE_PX
        && (a.origin.y - b.origin.y).abs() <= TOLERANCE_PX
        && (a.size.width - b.size.width).abs() <= TOLERANCE_PX
        && (a.size.height - b.size.height).abs() <= TOLERANCE_PX
}

/// Drive `root` through one live layout + one connected solve and assert
/// PARITY (shadow == live) for the single `leaf_type` descendant, AND
/// FALLBACK-UNREACHED (the capture-from-bridge leaf counter reads ZERO).
fn assert_placement_parity(
    window_raw: u64,
    leaf_type: &str,
    root_widget: impl FnOnce() -> Box<dyn Widget>,
) {
    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(window_raw).unwrap()));
    let root_widget = rt.scope_run(root_widget);
    let (root, _h) = rt.insert_dyn_scoped(root_widget);
    rt.set_root(root);
    let vp = viewport();
    rt.layout(vp);

    let leaf = find_single(&rt, root, leaf_type);
    let live = live_rect(&rt, leaf);
    let shadow = shadow_rect(&mut rt, vp, leaf);

    assert!(
        close(shadow, live),
        "P4.15.14-a0 PARITY ({leaf_type}): the connected first-class shadow \
         rect {shadow:?} must equal the live-driver committed rect {live:?} \
         within {TOLERANCE_PX}px. The first-class source (IntrinsicLeaf / \
         measure context) must reproduce the size the old bridge produced.",
    );
}

/// Run all THREE placements (solo / flex-row / grid-cell) for a leaf built
/// by `make` (called fresh each placement — widgets are not `Clone`).
fn assert_three_placements<W: Widget + 'static>(
    window_base: u64,
    leaf_type: &str,
    mut make: impl FnMut() -> W,
) {
    // SOLO — the leaf as the sole child under a Column root.
    assert_placement_parity(window_base, leaf_type, || {
        Box::new(Column::new().child(make()))
    });
    // FLEX ROW — the leaf beside a fixed-size sibling in a Row. The sibling
    // is a `spacer_of` (a `FixedSpacer`, never an enumerated intrinsic leaf),
    // so `find_single(leaf_type)` is unambiguous for EVERY leaf family.
    assert_placement_parity(window_base + 1, leaf_type, || {
        Box::new(Row::new().gap(8.0).child(make()).child(spacer_of(24.0)))
    });
    // GRID CELL — the leaf in an Auto/Auto grid cell (Auto track so the
    // cell sizes to the leaf's content floor — the Mechanism-A/B floor
    // path). The 2nd cell holds a `spacer_of` (same disambiguation reason).
    assert_placement_parity(window_base + 2, leaf_type, || {
        Box::new(
            Grid::new()
                .columns(vec![GridTrack::Auto, GridTrack::Px(40.0)])
                .rows(vec![GridTrack::Auto])
                .child_at(0, 0, make())
                .child_at(1, 0, spacer_of(24.0)),
        )
    });
}

// ════════════════════════════════════════════════════════════════════
// Mechanism-A families (P4.15.14-a0a): theme- and width-independent
// fixed/configured `IntrinsicLeaf` leaves.
// ════════════════════════════════════════════════════════════════════

#[test]
fn parity_avatar_all_placements() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            assert_three_placements(0x14A0_0100, "Avatar", || avatar("Alice").size(48.0));
        });
    });
}

#[test]
fn parity_progress_spinner_all_placements() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            assert_three_placements(0x14A0_0200, "ProgressSpinner", || {
                ProgressSpinner::new().size(36.0)
            });
        });
    });
}

#[test]
fn parity_badge_dot_all_placements() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            assert_three_placements(0x14A0_0300, "Badge", Badge::dot);
        });
    });
}

#[test]
fn parity_badge_count_all_placements() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            assert_three_placements(0x14A0_0400, "Badge", || Badge::count(42u32));
        });
    });
}

// ════════════════════════════════════════════════════════════════════
// Mechanism-B families (P4.15.14-a0b): content/theme/width-dependent
// leaves wired via `measure_context`.
// ════════════════════════════════════════════════════════════════════

#[test]
fn parity_button_all_placements() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            assert_three_placements(0x14A0_1000, "Button", || button("Save changes"));
        });
    });
}

#[test]
fn parity_toggle_button_all_placements() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            assert_three_placements(0x14A0_1100, "ToggleButton", || {
                ToggleButton::new("Bold", Signal::new(false))
            });
        });
    });
}

#[test]
fn parity_checkbox_all_placements() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            assert_three_placements(0x14A0_1200, "Checkbox", || {
                checkbox("Enable feature", Signal::new(false))
            });
        });
    });
}

#[test]
fn parity_switch_all_placements() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            assert_three_placements(0x14A0_1300, "Switch", || {
                switch(Signal::new(false)).label("Wi-Fi")
            });
        });
    });
}

#[test]
fn parity_progress_bar_all_placements() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            assert_three_placements(0x14A0_1400, "ProgressBar", || {
                ProgressBar::new(Signal::new(0.4))
            });
        });
    });
}

#[test]
fn parity_chip_all_placements() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            assert_three_placements(0x14A0_1500, "Chip", || chip("Filter"));
        });
    });
}

#[test]
fn parity_radio_group_all_placements() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            assert_three_placements(0x14A0_1600, "RadioGroup", || {
                radio_group(Signal::new(0u8))
                    .option(0, "Small")
                    .option(1, "Medium")
                    .option(2, "Large")
            });
        });
    });
}

#[test]
fn parity_slider_all_placements() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            assert_three_placements(0x14A0_1700, "Slider", || Slider::new(Signal::new(0.5)));
        });
    });
}

#[test]
fn parity_divider_all_placements() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            assert_three_placements(0x14A0_1800, "Divider", divider);
        });
    });
}

#[test]
fn parity_image_configured_all_placements() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            assert_three_placements(0x14A0_1900, "Image", || {
                // Keep the non-square intrinsic-measurement witness. Fixed
                // Sizable declarations would bypass the very leaf source
                // whose reach/parity this test certifies.
                ImageWidget::new(ImageSource::Bytes(Arc::from(
                    openapp_paint::test_support::fixtures::sample_png_bytes(
                        64,
                        48,
                        [30, 150, 220, 255],
                    ),
                )))
            });
        });
    });
}

#[test]
fn parity_segmented_control_all_placements() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            assert_three_placements(0x14A0_2000, "SegmentedControl", || {
                segmented_control(Signal::new(0u8))
                    .segment(0, "Day")
                    .segment(1, "Week")
                    .segment(2, "Month")
            });
        });
    });
}

#[test]
fn parity_number_field_all_placements() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            assert_three_placements(0x14A0_2100, "NumberField", || {
                number_field(Signal::new(Some(0i64)))
            });
        });
    });
}

#[test]
fn parity_combobox_all_placements() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            assert_three_placements(0x14A0_2200, "Combobox", || {
                Combobox::new(Signal::new(String::new()))
                    .options(Signal::new(vec!["Alpha".to_string(), "Beta".to_string()]))
            });
        });
    });
}

#[test]
fn parity_breadcrumb_all_placements() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            assert_three_placements(0x14A0_2300, "Breadcrumb", || {
                Breadcrumb::new(
                    Signal::new(vec![
                        "Home".to_string(),
                        "Docs".to_string(),
                        "Page".to_string(),
                    ]),
                    |s: &String| s.clone(),
                )
            });
        });
    });
}

#[test]
fn parity_text_field_all_placements() {
    openapp_text::install_default_text_model_registry_factory();
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            assert_three_placements(0x14A0_2400, "TextField", || {
                text_field(openapp_text::GapBuffer::from("hello")).build()
            });
        });
    });
}

#[test]
fn parity_tree_all_placements() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            assert_three_placements(0x14A0_2500, "Tree", || {
                let t = Tree::new(TreeFixture::new(), openapp_widgets::TreeCell::display);
                t.expand(0);
                t
            });
        });
    });
}

#[test]
fn parity_find_bar_all_placements() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let scope = SignalScope::new();
        scope.run(|| {
            // FindBar uses the default `type_name()` (full Rust path), matched
            // by the `find_single` substring "FindBar".
            assert_three_placements(0x14A0_2600, "FindBar", || find_bar().build());
        });
    });
}

// ════════════════════════════════════════════════════════════════════
// Mechanism-A FILL variant (P4.15.14-a0c, orchestrator ruling #7): the
// `c.max`-returning fill leaf (`TextArea`) — the 20th family — wired via
// `TaffyStyleContribution::IntrinsicFill`. `TextArea::layout` returns
// `c.max` UNCONDITIONALLY (fills its parent-assigned box on BOTH axes), so
// it is reproducible by NEITHER a definite `IntrinsicLeaf { size }` (the
// available HEIGHT is invisible to `taffy_style_contribution(&self)`) NOR a width→Size
// measure context (the D7 width-in fence never receives a proposed HEIGHT);
// the FILL variant expresses "fill the box on both axes" first-class. Parity
// is arbitrated against the live `c.max` fill exactly as the other 19
// families — solo (400×300), flex-row (368×300 beside a 24px spacer + 8px
// gap), grid-cell (0×cell_height; the grid arm overlays the cell-fitting
// shape). With this leg the corpus covers all 20 families and the
// capture-from-bridge arm stays unreached for the FULL set (structural since
// heat 3 / U5-1 c).
// ════════════════════════════════════════════════════════════════════

#[test]
fn parity_text_area_all_placements() {
    openapp_text::install_default_text_model_registry_factory();
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            assert_three_placements(0x14A0_2700, "TextArea", || {
                text_area(openapp_text::GapBuffer::from("hello")).build()
            });
        });
    });
}

// ════════════════════════════════════════════════════════════════════
// Negative control (mutation resistance).
// ════════════════════════════════════════════════════════════════════

#[test]
fn negative_control_corrupted_intrinsic_leaf_breaks_parity() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x14A0_0900).unwrap()));
            let body = rt.scope_run(|| Column::new().child(avatar("Alice").size(48.0)));
            let (root, _h) = rt.insert_dyn_scoped(Box::new(body));
            rt.set_root(root);
            let vp = viewport();
            rt.layout(vp);

            let leaf = find_single(&rt, root, "Avatar");
            let live = live_rect(&rt, leaf);
            let shadow = shadow_rect(&mut rt, vp, leaf);
            assert!(
                close(shadow, live),
                "precondition: parity holds before corruption (shadow {shadow:?} \
                 == live {live:?})"
            );

            // Corrupt the leaf's shadow style to a wrong (+50px) size; the
            // next solve must diverge from live.
            rt.corrupt_shadow_style_for_test(
                leaf,
                taffy::Style {
                    size: taffy::Size {
                        width: taffy::Dimension::length(48.0 + 50.0),
                        height: taffy::Dimension::length(48.0 + 50.0),
                    },
                    flex_grow: 0.0,
                    flex_shrink: 0.0,
                    ..Default::default()
                },
            );
            rt.root_layout_for_test(vp, openapp_widget::RootLayoutTestStep::Finish);
            let corrupted = rt
                .shadow_absolute_rects_for_test()
                .into_iter()
                .find(|(w, _)| *w == leaf)
                .map(|(_, r)| r)
                .expect("shadow node present");
            assert!(
                !close(corrupted, live),
                "negative control: corrupting the Avatar's shadow size by +50px \
                 must make the shadow rect {corrupted:?} DIVERGE from the live \
                 rect {live:?} — a comparator that false-passes here cannot gate \
                 the parity bar."
            );
        });
    });
}

/// FILL-variant mutation resistance (P4.15.14-a0c). Corrupting the
/// `TextArea` leaf's shadow style away from the `IntrinsicFill` "fill both
/// axes" shape — to a frozen `Length × Length` that does NOT track the
/// parent box — must break parity. A leaf that merely carried the variant
/// without it actually expressing a parent-fill (e.g. a `flex_grow 0` /
/// pinned regression) would diverge from the live `c.max` fill, and this
/// control proves the comparator catches it.
#[test]
fn negative_control_corrupted_text_area_fill_breaks_parity() {
    openapp_text::install_default_text_model_registry_factory();
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x14A0_2800).unwrap()));
            let body = rt.scope_run(|| {
                Column::new().child(text_area(openapp_text::GapBuffer::from("hello")).build())
            });
            let (root, _h) = rt.insert_dyn_scoped(Box::new(body));
            rt.set_root(root);
            let vp = viewport();
            rt.layout(vp);

            let leaf = find_single(&rt, root, "TextArea");
            let live = live_rect(&rt, leaf);
            let shadow = shadow_rect(&mut rt, vp, leaf);
            assert!(
                close(shadow, live),
                "precondition: TextArea fill parity holds before corruption \
                 (shadow {shadow:?} == live {live:?})"
            );

            // Corrupt the fill leaf to a FROZEN 50×50 box that does NOT track
            // the parent-assigned 400×300; the next solve must diverge.
            rt.corrupt_shadow_style_for_test(
                leaf,
                taffy::Style {
                    size: taffy::Size {
                        width: taffy::Dimension::length(50.0),
                        height: taffy::Dimension::length(50.0),
                    },
                    flex_grow: 0.0,
                    flex_shrink: 0.0,
                    ..Default::default()
                },
            );
            rt.root_layout_for_test(vp, openapp_widget::RootLayoutTestStep::Finish);
            let corrupted = rt
                .shadow_absolute_rects_for_test()
                .into_iter()
                .find(|(w, _)| *w == leaf)
                .map(|(_, r)| r)
                .expect("shadow node present");
            assert!(
                !close(corrupted, live),
                "negative control: pinning the TextArea fill leaf to a frozen \
                 50×50 box must make the shadow rect {corrupted:?} DIVERGE from \
                 the live `c.max` fill {live:?} — a fill leaf that froze to a \
                 fixed extent would re-introduce the very defect IntrinsicFill \
                 exists to kill, and the comparator must catch it."
            );
        });
    });
}
