//! **item-geometry, the OPTIONED / HIERARCHICAL collections (a11y-airtight
//! NS-tier) — a radio option / tree row / day cell / popup option / segment /
//! tab must carry the frame of the thing that was actually PAINTED.**
//!
//! The sibling [`behav_a11y_item_bounds_match_painted_rows`] pins the FLAT
//! virtualized collections (`ListView` / `TableView`). This file pins the rest
//! of the catalog — the widgets whose items are *not* uniform virtualized rows:
//!
//! | widget | item | geometry source |
//! |---|---|---|
//! | `RadioGroup` | option cell | `option_rects` (paint-placed, hit-tested) |
//! | `Tree` | visible row | `row_rect_local` (the row-geometry SSOT) |
//! | `CalendarView` | day cell | `day_cells` (the month-grid layout) |
//! | `DropdownBody` | option row | `row_bounds` (scroll-offset screen rects) |
//! | `ComboboxBody` | candidate row | `row_bounds` (filtered display slots) |
//! | `SegmentedControl` | segment | `segment_rects` (equal / proportional) |
//! | `TabPanel` | tab header | `header_rects` (bar layout) |
//!
//! # The live-VoiceOver finding this closes
//!
//! Every one of these published `bounds = None`. A boundless `accesskit::Node`
//! reports `NSRect::ZERO` on macOS (`accesskit_macos`'s `accessibilityFrame` is
//! `node.bounding_box().map_or(ZERO, ..)`), and a zero-frame element is
//! - SKIPPED by the accessibility-cursor arrows — **the user could not reach the
//!   radio options ("Compact" / "Cozy" / "Comfortable") in Accessibility
//!   Inspector**, which is the repro this file re-runs headlessly,
//! - unclickable by Voice Control,
//! - untrackable by the zoom / magnifier.
//!
//! # Why these assertions cannot be band-aided
//!
//! Nothing here is a hand-typed constant. Each expectation comes from ONE of:
//! (a) the widget's OWN paint-written geometry cache (`option_rects_for_test` /
//! `day_cell_rect_for_test` / `segment_rect_for_test` — the very rects the
//! pointer hit-test consumes), or (b) the ink the `MockPainter` actually
//! recorded (the per-item label paragraph origin, the selection wash band).
//! Every published frame must both MATCH the cache and CONTAIN its own item's
//! painted label — so a wrong origin, a dropped scale, a transposed axis or an
//! off-by-one item↔rect pairing all RED.
//!
//! # AP#18 reverts that re-RED this
//!
//! Dropping any widget's `AxItem::rect` back to `None`; publishing the
//! SCREEN-space cached rect without subtracting the widget origin (the
//! end-to-end radio arm's container-containment + shared-top assertions);
//! pairing item `i` with rect `i+1`; or deleting the `compose_local_rect` →
//! `set_bounds` leg in `attach_items`. DO NOT delete or `#[ignore]` this file.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::{on_main, paint_into_mock};

use std::collections::HashSet;
use std::num::NonZeroU64;

use openapp_a11y::AxItemCollection;
use openapp_geo::{Insets, Size};
type Point = openapp_geo::space::Point<openapp_geo::space::Local>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Local>;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Painter;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{
    calendar_view, column, radio_group, segmented_control, tab_panel, CalendarDate, CalendarView,
    Column, ComboboxBody, DropdownBody, Orientation, RadioGroup, SegmentedControl, Styled,
    TabPanel, Tree,
};

/// The box every stand-alone paint arm uses. The ORIGIN is deliberately
/// non-zero: the `AxItem::rect` convention is WIDGET-LOCAL, so a publisher that
/// forgets to subtract the widget origin lands every frame `(120, 60)` off.
const BOX: openapp_geo::space::Rect<openapp_geo::space::Committed> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(120.0, 60.0),
    size: Size {
        width: 300.0,
        height: 220.0,
    },
};

// ════════════════════════════════════════════════════════════════════════
// Shared assertions.
// ════════════════════════════════════════════════════════════════════════

/// The per-item widget-local rects, in item order — panicking (with the
/// live-session diagnosis) on the first FRAMELESS item, which is the assertion
/// that is RED before the fix.
fn framed_rects(what: &str, items: &AxItemCollection) -> Vec<Rect> {
    assert!(
        !items.items.is_empty(),
        "fixture: `{what}` published no items to check"
    );
    items
        .items
        .iter()
        .map(|it| {
            let [x, y, w, h] = it.rect.unwrap_or_else(|| {
                panic!(
                    "`{what}` item {} ({:?}) published NO rect — a frameless item \
                     node reports NSRect::ZERO on macOS, so the accessibility \
                     cursor skips it, Voice Control cannot click it and the \
                     magnifier cannot track it (the live-VoiceOver finding).",
                    it.position, it.node.name
                )
            });
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(x, y),
                size: Size {
                    width: w,
                    height: h,
                },
            }
        })
        .collect()
}

fn assert_rect_eq(got: Rect, want: Rect, what: &str) {
    const EPS: f32 = 1e-3;
    let ok = (got.origin.x - want.origin.x).abs() < EPS
        && (got.origin.y - want.origin.y).abs() < EPS
        && (got.size.width - want.size.width).abs() < EPS
        && (got.size.height - want.size.height).abs() < EPS;
    assert!(ok, "{what}\n  published = {got:?}\n  painted   = {want:?}");
}

/// `painted` (a committed-space rect recorded from widget paint) expressed in the
/// WIDGET-LOCAL convention `AxItem::rect` is defined in.
fn local_of(
    painted: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    widget_box: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(
            painted.origin.x - widget_box.origin.x,
            painted.origin.y - widget_box.origin.y,
        ),
        size: painted.size,
    }
}

fn contains<S>(r: openapp_geo::space::Rect<S>, p: openapp_geo::space::Point<S>) -> bool {
    p.x >= r.origin.x
        && p.x <= r.origin.x + r.size.width
        && p.y >= r.origin.y
        && p.y <= r.origin.y + r.size.height
}

/// Every frame is non-empty, strictly ordered along `axis`, and disjoint from
/// its neighbour — the shape an AT cursor walks. `axis` is `'y'` for a stacked
/// collection, `'x'` for a flowed one.
fn assert_ordered_and_disjoint(what: &str, rects: &[Rect], axis: char) {
    for (i, r) in rects.iter().enumerate() {
        assert!(
            r.size.width > 0.0 && r.size.height > 0.0,
            "`{what}` item {i} published an EMPTY frame {r:?} — an empty rect is \
             as unreachable as no rect at all"
        );
    }
    for w in rects.windows(2) {
        let (a, b) = (w[0], w[1]);
        let ok = match axis {
            'y' => b.origin.y >= a.origin.y + a.size.height - 1e-3,
            _ => b.origin.x >= a.origin.x + a.size.width - 1e-3,
        };
        assert!(
            ok,
            "`{what}` item frames must advance along the {axis} axis without \
             overlapping (an AT cursor lands on ONE item per step). Got {a:?} \
             then {b:?}"
        );
    }
}

/// Each item's frame CONTAINS the origin of the label paragraph paint drew for
/// it — the paint-derived cross-check that ties the published geometry to real
/// ink (never to a repeated copy of the layout math). `labels` are the recorded
/// paragraph origins for the items, in the same order.
fn assert_frames_hold_their_labels(what: &str, rects: &[Rect], labels: &[Point]) {
    assert_eq!(
        rects.len(),
        labels.len(),
        "fixture: `{what}` painted {} item labels for {} published items",
        labels.len(),
        rects.len()
    );
    for (i, (r, p)) in rects.iter().zip(labels).enumerate() {
        assert!(
            contains(*r, *p),
            "`{what}` item {i}'s published frame {r:?} does NOT contain the \
             label ink paint drew for it at {p:?} — the AT cursor box would sit \
             somewhere other than the thing it reads"
        );
    }
}

/// The paragraph origins recorded by `painter`, in paint order, expressed in
/// the widget-local convention.
fn local_label_origins(
    painter: &MockPainter,
    widget_box: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> Vec<Point> {
    painter
        .paragraph_calls()
        .map(|(origin, _)| {
            openapp_geo::space::Point::new(
                origin.x - widget_box.origin.x,
                origin.y - widget_box.origin.y,
            )
        })
        .collect()
}

// ════════════════════════════════════════════════════════════════════════
// 1. RadioGroup — THE live-session repro (the user could not reach the
//    "Compact" / "Cozy" / "Comfortable" options with the a11y cursor).
// ════════════════════════════════════════════════════════════════════════

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Density {
    Compact,
    Cozy,
    Comfortable,
}

fn density_group(selected: Signal<Density>) -> RadioGroup<Density> {
    radio_group(selected)
        .option(Density::Compact, "Compact")
        .option(Density::Cozy, "Cozy")
        .option(Density::Comfortable, "Comfortable")
}

#[test]
fn radio_options_carry_their_painted_option_cells() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rg = density_group(Signal::new(Density::Cozy));
            let _geo = crate::common::prepare_widget_geometry(&mut rg, BOX);
            let painter = paint_into_mock(&rg, BOX);

            let items = <RadioGroup<Density> as Widget>::accessibility_items(&rg)
                .expect("a non-empty radio group publishes its options");
            let rects = framed_rects("radio_group", &items);
            assert_eq!(rects.len(), 3, "fixture: three options");

            // (1) Each option's frame IS its painted cell — the same rect the
            //     pointer hit-test consumes, folded to widget-local.
            for (i, got) in rects.iter().enumerate() {
                let painted = rg.option_rects_for_test()[i];
                assert_rect_eq(
                    *got,
                    local_of(painted, BOX),
                    &format!(
                        "radio option {i}'s published frame must be the option \
                         cell paint placed (and `handle` hit-tests), expressed \
                         widget-local"
                    ),
                );
            }

            // (2) …and it holds that option's LABEL ink (paint-derived).
            assert_frames_hold_their_labels(
                "radio_group",
                &rects,
                &local_label_origins(&painter, BOX),
            );

            // (3) The default VERTICAL group reads top-to-bottom.
            assert_ordered_and_disjoint("radio_group", &rects, 'y');
        });
    });
}

#[test]
fn horizontal_radio_options_flow_leading_to_trailing() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rg =
                density_group(Signal::new(Density::Compact)).orientation(Orientation::Horizontal);
            let _geo = crate::common::prepare_widget_geometry(&mut rg, BOX);
            let painter = paint_into_mock(&rg, BOX);
            let items = <RadioGroup<Density> as Widget>::accessibility_items(&rg)
                .expect("a non-empty radio group publishes its options");
            let rects = framed_rects("radio_group(horizontal)", &items);
            // The AXIS follows the layout — a copy of the vertical math would
            // stack these frames instead of flowing them.
            assert_ordered_and_disjoint("radio_group(horizontal)", &rects, 'x');
            assert_frames_hold_their_labels(
                "radio_group(horizontal)",
                &rects,
                &local_label_origins(&painter, BOX),
            );
        });
    });
}

#[test]
fn an_unpainted_radio_group_publishes_honestly_frameless() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            // NEVER painted → no geometry exists. The contract is a FRAMELESS
            // item (the documented degradation), never a fabricated zero-area
            // frame at the window origin.
            let rg = density_group(Signal::new(Density::Cozy));
            let items = <RadioGroup<Density> as Widget>::accessibility_items(&rg)
                .expect("a non-empty radio group publishes its options");
            for it in &items.items {
                assert!(
                    it.rect.is_none(),
                    "an unpainted radio group must publish frameless items, not \
                     an invented frame (got {:?})",
                    it.rect
                );
            }
        });
    });
}

// ── The END-TO-END leg: through a real Runtime + the real publish engine, ──
//    with the group INSET from the window origin so a missing widget-origin
//    subtraction doubles the offset and shows up as an option escaping its
//    own container's box.

const INSET: f32 = 40.0;

#[test]
fn mounted_radio_options_publish_frames_inside_their_container() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(9411).unwrap()));
            // Build INSIDE the runtime's own construction scope (phase7.3
            // session-only construction) so the group is adopted by the LIVE
            // window arena, exactly as a real app builds it.
            let root: Column = rt.scope_run(|| {
                column()
                    .padding(Insets::uniform(INSET))
                    .child(density_group(Signal::new(Density::Cozy)))
            });
            let id = rt.insert_dyn_scoped(Box::new(root)).0;
            rt.set_root(id);

            let mut painter = MockPainter::new();
            rt.tick(
                &[],
                Size {
                    width: 400.0,
                    height: 300.0,
                },
                &mut painter as &mut dyn Painter,
            );
            let update = rt.publish_full_ax_tree().into_accesskit();

            let container = update
                .nodes
                .iter()
                .find(|(_, n)| n.role() == accesskit::Role::RadioGroup)
                .map(|(_, n)| n.clone())
                .expect("the mounted radio group publishes its container node");
            let cb = container
                .bounds()
                .expect("the container node itself carries bounds");
            assert!(
                cb.y0 >= INSET as f64,
                "fixture: the padded container must sit INSET from the window \
                 origin (got y0 = {})",
                cb.y0
            );

            let mut options: Vec<(usize, accesskit::Rect)> = update
                .nodes
                .iter()
                .filter(|(_, n)| n.role() == accesskit::Role::RadioButton)
                .map(|(_, n)| {
                    (
                        n.position_in_set()
                            .expect("every item node carries position_in_set"),
                        n.bounds().unwrap_or_else(|| {
                            panic!(
                                "a mounted radio OPTION published NO bounds — this \
                                 is the live-VoiceOver repro: the accessibility \
                                 cursor's arrows skip a frameless element, so the \
                                 options were unreachable in Accessibility \
                                 Inspector"
                            )
                        }),
                    )
                })
                .collect();
            options.sort_by_key(|(pos, _)| *pos);
            assert_eq!(options.len(), 3, "fixture: three published options");

            // Every option frame lies INSIDE the container's own frame. A
            // publisher that fed the SCREEN-space cell rect as the widget-local
            // one would compose `container.origin + cell.origin` and push every
            // option a full INSET below its container.
            for (pos, b) in &options {
                // EPS absorbs the f32→f64 promotion of two separately-summed
                // extents (the container's measured height vs the last cell's
                // top+height); a real offset error is TENS of px (the INSET).
                const EPS: f64 = 1e-3;
                assert!(
                    b.x0 >= cb.x0 - EPS
                        && b.y0 >= cb.y0 - EPS
                        && b.x1 <= cb.x1 + EPS
                        && b.y1 <= cb.y1 + EPS,
                    "option {pos}'s published frame {b:?} escapes its RadioGroup \
                     container {cb:?} — the item rect is CONTAINER-relative, so a \
                     window-space rect published as a local one double-counts the \
                     container origin"
                );
            }
            // The first option's cell starts at the group's own top-left
            // (`paint` seeds the cursor at `bounds.origin`), so their tops meet
            // exactly — the tightest available check that the fold neither
            // dropped nor doubled the offset.
            assert!(
                (options[0].1.y0 - cb.y0).abs() < 1e-3,
                "the FIRST option's frame must start at the group's own top \
                 (got {} vs container {})",
                options[0].1.y0,
                cb.y0
            );
            // …and the a11y cursor walks them top-to-bottom.
            assert!(
                options[0].1.y0 < options[1].1.y0 && options[1].1.y0 < options[2].1.y0,
                "the published option frames must be ordered top-to-bottom like \
                 the painted column: {:?}",
                options.iter().map(|(_, b)| b.y0).collect::<Vec<_>>()
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// 2. Tree — visible-row bands from the row-geometry SSOT.
// ════════════════════════════════════════════════════════════════════════

#[derive(Clone)]
struct Node {
    label: String,
    expandable: bool,
}
impl Node {
    fn label(&self) -> &str {
        &self.label
    }
    fn is_expandable(&self) -> bool {
        self.expandable
    }
}

impl std::fmt::Display for Node {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

/// root (id 0, expandable) + `n` leaves (ids 1..=n): expanded, the visible row
/// index equals the node id.
struct FlatTree {
    notifier: openapp_model::TreeNotifier,
    n: u32,
}
impl openapp_model::TreeNavigation for FlatTree {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        0
    }
    fn child_slots_untracked(&self, id: Self::NodeId) -> openapp_model::TreeChildren<Self::NodeId> {
        openapp_model::TreeChildren::dense(if id == 0 {
            (1..=self.n).collect()
        } else {
            Vec::new()
        })
    }
}

impl openapp_model::ModelPublisher for FlatTree {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.notifier.clone()
    }
}

impl openapp_model::TreeModel for FlatTree {
    type Item = Node;

    fn parent_untracked(&self, id: u32) -> Option<u32> {
        openapp_widgets_testkit::tree_parent_by_search(self, id)
    }

    fn item_untracked(&self, id: u32) -> Option<Node> {
        let node: &Node = {
            Box::leak(Box::new(Node {
                label: format!("node {id}"),
                expandable: id == 0,
            }))
        };
        Some(node.clone())
    }

    fn is_expandable_untracked(&self, id: u32) -> bool {
        let node: &Node = {
            Box::leak(Box::new(Node {
                label: format!("node {id}"),
                expandable: id == 0,
            }))
        };
        node.is_expandable()
    }
}

#[test]
fn tree_row_items_carry_the_painted_row_bands() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            const SELECTED_ROW: u32 = 2;
            let expanded = Signal::new(HashSet::from([0u32]));
            let selected = Signal::new(openapp_model::Selection::single(SELECTED_ROW));
            let mut tree = Tree::new(
                FlatTree {
                    notifier: Default::default(),
                    n: 4,
                },
                openapp_widgets::TreeCell::display,
            )
            .expanded(expanded)
            .selection(selected)
            .row_height(26.0);

            // b46801d00 moved the per-row band geometry (which the item nodes'
            // frames read) out of paint into prepare_geometry; bind + prepare it
            // the sanctioned way so the published item rects match the paint.
            let _bounds_source = crate::common::prepare_widget_geometry(&mut tree, BOX);
            let painter = paint_into_mock(&tree, BOX);
            let items = <Tree<FlatTree> as Widget>::accessibility_items(&tree)
                .expect("a tree publishes its visible rows");
            let rects = framed_rects("tree", &items);
            assert_eq!(rects.len(), 5, "fixture: root + 4 expanded leaves");
            assert_ordered_and_disjoint("tree", &rects, 'y');

            // The SELECTED row paints a full-width selection wash — an exact
            // painted band to compare the published frame against.
            let wash = painter
                .rect_fill_calls()
                .map(|(rect, _)| rect)
                .find(|r| {
                    (r.size.width - BOX.size.width).abs() < 1e-3
                        && (r.size.height - 26.0).abs() < 1e-3
                })
                .expect("fixture: the selected row painted its selection wash");
            assert_rect_eq(
                rects[SELECTED_ROW as usize],
                local_of(wash, BOX),
                "the selected tree row's published frame must be the row band \
                 paint washed (both come from `row_rect_local`)",
            );
        });
    });
}

#[test]
fn an_unpainted_tree_publishes_honestly_frameless() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let tree = Tree::new(
                FlatTree {
                    notifier: Default::default(),
                    n: 2,
                },
                openapp_widgets::TreeCell::display,
            );
            let items = <Tree<FlatTree> as Widget>::accessibility_items(&tree)
                .expect("a tree publishes its visible rows");
            for it in &items.items {
                assert!(
                    it.rect.is_none(),
                    "an unpainted tree must publish frameless rows, not an \
                     invented frame (got {:?})",
                    it.rect
                );
            }
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// 3. CalendarView — day cells from the month grid.
// ════════════════════════════════════════════════════════════════════════

#[test]
fn calendar_day_items_carry_their_painted_grid_cells() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::new(CalendarDate::from_ymd(2026, 7, 15));
            let mut cal = calendar_view(selected);
            // Re-pointed (S8, main-green R4 §8) per
            // `docs/geometry-implementation-report.md:66` ("Detached test
            // fixtures now explicitly bind/prepare and publish resized bounds
            // before painting … paint-time geometry fallback was not restored
            // to satisfy old fixtures") and `docs/geometry-ownership.md:128`
            // ("Calendar navigation/day cells … are prepared before paint"):
            // the day cells are a PREPARATION output, so the detached fixture
            // binds + prepares its geometry before the paint (the lane's own
            // `prepare_widget_geometry`). And per
            // `docs/selection-controls-inventory.md:41` (dispatch "compared
            // those coordinates directly with local prepared segment
            // rectangles … CalendarView had the same coordinate mismatch")
            // the prepared cell `day_cell_rect_for_test` exposes is
            // widget-LOCAL since b46801d00 — the same convention
            // `AxItem::rect` uses — so it is compared directly (no window→
            // local fold). The ink cross-check below still ties every
            // published frame to the day number paint drew at
            // `BOX.origin + cell`, so a publisher that forgets the origin
            // (or a stale accessor) REDs on the label containment.
            let mut _bounds_source = crate::common::FixtureGeometry::default();
            _bounds_source.prepare(&mut cal, BOX);
            let painter = crate::native_paint_recorder::NativePaintRecorder::fixture_mock(
                &_bounds_source,
                &cal,
            );

            let items = <CalendarView as Widget>::accessibility_items(&cal)
                .expect("a calendar publishes its day cells");
            let rects = framed_rects("calendar_view", &items);
            assert_eq!(rects.len(), 31, "fixture: July 2026 has 31 day cells");

            // Every day's frame IS the grid cell paint placed it in.
            for (i, got) in rects.iter().enumerate() {
                // Item `i` is day `i + 1` of the displayed month (the grid's
                // day sequence, leading/trailing pad excluded).
                let date = CalendarDate::from_ymd(2026, 7, (i + 1) as u8);
                let prepared = cal
                    .day_cell_rect_for_test(date)
                    .expect("the day is on the prepared month grid");
                assert_rect_eq(
                    *got,
                    prepared,
                    &format!(
                        "day cell {i}'s published frame must be the (widget-local) \
                         month-grid cell paint drew the day number in"
                    ),
                );
            }

            // Paint-derived cross-check: the day-number paragraphs are the LAST
            // `rects.len()` paragraphs `paint` draws (after the arrows, the
            // month label and the weekday names), in day order; each published
            // frame must contain its own day's label ink.
            let labels = local_label_origins(&painter, BOX);
            assert!(
                labels.len() >= rects.len(),
                "fixture: paint drew at least one paragraph per day cell \
                 (got {} paragraphs for {} days)",
                labels.len(),
                rects.len()
            );
            let day_labels = &labels[labels.len() - rects.len()..];
            assert_frames_hold_their_labels("calendar_view", &rects, day_labels);

            // The GRID shape survives: consecutive days either advance along x
            // within the SAME week row, or wrap to a strictly lower row. (A
            // frame set that ignored the grid — one flat column, or every cell
            // at the same origin — fails both arms.)
            let mut wraps = 0usize;
            for w in rects.windows(2) {
                let (a, b) = (w[0], w[1]);
                let same_row = (b.origin.y - a.origin.y).abs() < 1e-3;
                if same_row {
                    assert!(
                        b.origin.x > a.origin.x,
                        "consecutive days within a week advance along x: {a:?} then {b:?}"
                    );
                } else {
                    wraps += 1;
                    assert!(
                        b.origin.y > a.origin.y && b.origin.x < a.origin.x,
                        "a week WRAP moves to a strictly lower row and back to a \
                         leading column: {a:?} then {b:?}"
                    );
                }
            }
            assert!(
                (4..=5).contains(&wraps),
                "fixture: a 31-day month grid wraps 4-5 times (got {wraps})"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// 4 + 5. The OPEN popup bodies — dropdown options + combobox candidates.
// ════════════════════════════════════════════════════════════════════════

/// A popup body is laid out by its `Popup` host; the stand-alone arms paint it
/// into a body-sized box (still origin-offset, so the widget-local fold stays
/// load-bearing).
const BODY: openapp_geo::space::Rect<openapp_geo::space::Committed> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(90.0, 210.0),
    size: Size {
        width: 180.0,
        height: 200.0,
    },
};

#[test]
fn dropdown_open_options_carry_their_painted_rows() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::new(2i32);
            let mut body = DropdownBody::new_for_test(
                (0..4i32)
                    .map(|i| (i, format!("option {i}")))
                    .collect::<Vec<_>>(),
                selected,
            );
            let _geometry_source = common::prepare_widget_geometry(&mut body, BODY);
            let painter = paint_into_mock(&body, BODY);
            let items = <DropdownBody<i32> as Widget>::accessibility_items(&body)
                .expect("an OPEN dropdown body publishes its options");
            let rects = framed_rects("dropdown_body", &items);
            assert_eq!(rects.len(), 4, "fixture: four options");
            assert_ordered_and_disjoint("dropdown_body", &rects, 'y');
            for (i, r) in rects.iter().enumerate() {
                assert!(
                    r.origin.x >= 0.0 && r.origin.x + r.size.width <= BODY.size.width,
                    "option {i}'s frame {r:?} must lie inside the popup body's \
                     own box (width {})",
                    BODY.size.width
                );
            }
            // Labels share a leading edge; the selected checkmark is a trailing
            // template icon (card glyph-icons) — its box centre must lie in the
            // selected row's frame.
            let labels = local_label_origins(&painter, BODY);
            assert_eq!(labels.len(), 4, "four labels");
            let marks: Vec<Point> = painter
                .image_rects
                .iter()
                .map(|d| {
                    openapp_geo::space::Point::new(
                        d.origin.x + d.size.width * 0.5 - BODY.origin.x,
                        d.origin.y + d.size.height * 0.5 - BODY.origin.y,
                    )
                })
                .collect();
            assert_eq!(marks.len(), 1, "one trailing selected checkmark");
            assert!(
                contains(rects[2], marks[0]),
                "checkmark belongs to selected row"
            );
            assert_frames_hold_their_labels("dropdown_body", &rects, &labels);
        });
    });
}

#[test]
fn combobox_open_candidates_carry_their_painted_rows() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut body: ComboboxBody<String> = ComboboxBody::new_for_test(
                (0..4).map(|i| format!("candidate {i}")).collect::<Vec<_>>(),
                10,
            );
            let _geometry_source = common::prepare_widget_geometry(&mut body, BODY);
            let painter = paint_into_mock(&body, BODY);
            let items = <ComboboxBody<String> as Widget>::accessibility_items(&body)
                .expect("an OPEN combobox body publishes its candidates");
            let rects = framed_rects("combobox_body", &items);
            assert_eq!(rects.len(), 4, "fixture: four unfiltered candidates");
            assert_ordered_and_disjoint("combobox_body", &rects, 'y');
            assert_frames_hold_their_labels(
                "combobox_body",
                &rects,
                &local_label_origins(&painter, BODY),
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// 6 + 7. SegmentedControl segments + TabPanel tab headers.
// ════════════════════════════════════════════════════════════════════════

const STRIP: openapp_geo::space::Rect<openapp_geo::space::Committed> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(24.0, 12.0),
    size: Size {
        width: 300.0,
        height: 32.0,
    },
};

#[test]
fn segments_carry_their_painted_bands() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut sc: SegmentedControl<u8> = segmented_control(Signal::new(1u8))
                .segment(0u8, "Day")
                .segment(1u8, "Week")
                .segment(2u8, "Month");
            let _geo = crate::common::prepare_widget_geometry(&mut sc, STRIP);
            let painter = paint_into_mock(&sc, STRIP);
            let items = <SegmentedControl<u8> as Widget>::accessibility_items(&sc)
                .expect("a non-empty segmented control publishes its segments");
            let rects = framed_rects("segmented_control", &items);
            assert_eq!(rects.len(), 3, "fixture: three segments");
            for (i, got) in rects.iter().enumerate() {
                let painted = sc
                    .segment_rect_for_test(i)
                    .expect("paint cached this segment's band");
                assert_rect_eq(
                    *got,
                    local_of(painted, STRIP),
                    &format!(
                        "segment {i}'s published frame must be the band paint \
                         placed (and `handle` hit-tests), widget-local"
                    ),
                );
            }
            // A segmented control FLOWS along x — a stacked copy would RED here.
            assert_ordered_and_disjoint("segmented_control", &rects, 'x');
            assert_frames_hold_their_labels(
                "segmented_control",
                &rects,
                &local_label_origins(&painter, STRIP),
            );
        });
    });
}

#[test]
fn tab_headers_carry_their_painted_headers() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = SignalScope::new();
        scope.run(|| {
            let mut tp: TabPanel<u8> = openapp_widget::build_arena::detached_build(|| {
                tab_panel(Signal::new(1u8))
                    .tab(0u8, "Files", Column::new())
                    .tab(1u8, "Search", Column::new())
                    .tab(2u8, "Debug", Column::new())
            });
            let _geo = crate::common::prepare_widget_geometry(&mut tp, STRIP);
            let painter = paint_into_mock(&tp, STRIP);
            let items = <TabPanel<u8> as Widget>::accessibility_items(&tp)
                .expect("a tab panel publishes its live tabs");
            let rects = framed_rects("tab_panel", &items);
            assert_eq!(rects.len(), 3, "fixture: three on-bar tabs");
            // The strip flows along x (TabPosition::Top default).
            assert_ordered_and_disjoint("tab_panel", &rects, 'x');

            // The ACTIVE tab paints a header-sized highlight fill: the published
            // frame must be a rect the painter actually filled.
            let active = rects[1];
            let filled = painter.rect_fill_calls().map(|(r, _)| r).any(|r| {
                (r.origin.x - (active.origin.x + STRIP.origin.x)).abs() < 1e-3
                    && (r.origin.y - (active.origin.y + STRIP.origin.y)).abs() < 1e-3
                    && (r.size.width - active.size.width).abs() < 1e-3
                    && (r.size.height - active.size.height).abs() < 1e-3
            });
            assert!(
                filled,
                "the ACTIVE tab's published frame {active:?} is not a rect paint \
                 actually filled — the tab node's bounds must be the header band \
                 the user sees highlighted"
            );

            // Each tab's frame holds its own label ink.
            assert_frames_hold_their_labels(
                "tab_panel",
                &rects,
                &local_label_origins(&painter, STRIP),
            );
        });
    });
}
