//! w4-12 GREEN controls shared by the old full walk and its delegated form.
//! Captures compare structural keys and every f32 bit, never allocation IDs.
//! Run the nested-scroll case with OPENAPP_COMMIT_DUAL_WALK=1 externally; a
//! pre-existing stored-order debug-walk failure is a scope boundary to report.

use std::collections::{BTreeMap, HashMap};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;

use openapp_geo::{Insets, Size, WidgetId};
use openapp_layout::{AlignItems, JustifyContent};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{PaintCtx, Renderable, Runtime, Sizable, Widget, WidgetApp};
use openapp_widgets::{column, row, scroll_area, tab_panel, Column, ScrollController, Styled};
use openapp_widgets_testkit::on_main;

const VIEW: Size = Size {
    width: 340.0,
    height: 260.0,
};
type Bits = [u32; 4];
type Geometry = BTreeMap<String, (String, Option<Bits>, Option<Bits>)>;

fn bits<S>(rect: openapp_geo::space::Rect<S>) -> Bits {
    [
        rect.origin.x.to_bits(),
        rect.origin.y.to_bits(),
        rect.size.width.to_bits(),
        rect.size.height.to_bits(),
    ]
}

fn pad(value: f32) -> Insets {
    Insets {
        top: value,
        right: value,
        bottom: value,
        left: value,
    }
}

struct Leaf {
    name: &'static str,
    width: f32,
    height: Signal<f32>,
}
impl Renderable for Leaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Leaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        self.name
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: self.width,
            height: self.height.get(),
        }))
    }
}
fn leaf(name: &'static str, width: f32, height: f32) -> Leaf {
    Leaf {
        name,
        width,
        height: Signal::new(height),
    }
}

fn geometry(runtime: &Runtime) -> Geometry {
    let entries = runtime.shadow_absolute_rects_for_test();
    let full: HashMap<_, _> = entries.iter().copied().collect();
    assert_eq!(
        full.len(),
        entries.len(),
        "the full accessor repeated a key"
    );
    let arena = runtime.arena();
    let mut seen = HashMap::new();
    let mut out = Geometry::new();
    let mut pending: Vec<_> = runtime
        .root()
        .into_iter()
        .map(|id| (id, "root".to_owned()))
        .collect();
    while let Some((id, path)) = pending.pop() {
        assert!(
            seen.insert(id, path.clone()).is_none(),
            "fixture is not a tree"
        );
        let widget = arena.get(id).expect("reachable fixture widget");
        let computed = full.get(&id).copied().map(bits);
        let committed = runtime.bounds_for_test_support().get(id).map(bits);
        out.insert(
            path.clone(),
            (widget.type_name().to_owned(), computed, committed),
        );
        let mut children = Vec::new();
        widget.children(&mut children);
        for (index, child) in children.into_iter().enumerate().rev() {
            pending.push((child, format!("{path}/{index}")));
        }
    }
    assert!(
        full.keys().all(|id| seen.contains_key(id)),
        "the capture omitted a full-map key"
    );
    out
}

// The paths below are declarations of these two fixtures, not paths learned
// from either geometry candidate. IDs are captured once from that declared
// arena topology before an edit, then reused for every exact-map assertion.
type LiteralNode = (&'static [usize], &'static str, [f32; 4]);
const PLAIN_INITIAL: [LiteralNode; 5] = [
    (&[], "Column", [0.0, 0.0, 340.0, 260.0]),
    (&[0], "Row", [11.0, 11.0, 65.0, 25.0]),
    (&[0, 0], "A", [14.0, 14.0, 23.0, 17.0]),
    (&[0, 1], "B", [42.0, 14.0, 31.0, 19.0]),
    (&[1], "C", [11.0, 43.0, 37.0, 13.0]),
];
const PLAIN_MOVED: [LiteralNode; 5] = [
    (&[], "Column", [0.0, 0.0, 340.0, 260.0]),
    (&[0], "Row", [29.0, 31.0, 65.0, 25.0]),
    (&[0, 0], "A", [32.0, 34.0, 23.0, 17.0]),
    (&[0, 1], "B", [60.0, 34.0, 31.0, 19.0]),
    (&[1], "C", [29.0, 63.0, 37.0, 13.0]),
];
const SCROLL_INITIAL: [LiteralNode; 9] = [
    (&[], "Column", [0.0, 0.0, 340.0, 260.0]),
    (&[0], "BeforeBody", [11.0, 11.0, 17.0, 21.0]),
    (&[1], "ScrollArea", [11.0, 45.0, 190.0, 100.0]),
    (&[1, 0], "Column", [11.0, 45.0, 190.0, 184.0]),
    (&[1, 0, 0], "Prelude", [11.0, 45.0, 73.0, 115.0]),
    (&[1, 0, 1], "ScrollArea", [11.0, 169.0, 155.0, 60.0]),
    (&[1, 0, 1, 0], "Column", [11.0, 169.0, 155.0, 169.0]),
    (&[1, 0, 1, 0, 0], "Changing", [11.0, 169.0, 41.0, 29.0]),
    (&[1, 0, 1, 0, 1], "InnerTail", [11.0, 203.0, 67.0, 135.0]),
];
const SCROLL_GROWN: [LiteralNode; 9] = [
    (&[], "Column", [0.0, 0.0, 340.0, 260.0]),
    (&[0], "BeforeBody", [11.0, 11.0, 17.0, 21.0]),
    (&[1], "ScrollArea", [11.0, 45.0, 190.0, 100.0]),
    (&[1, 0], "Column", [11.0, 45.0, 190.0, 184.0]),
    (&[1, 0, 0], "Prelude", [11.0, 45.0, 73.0, 115.0]),
    (&[1, 0, 1], "ScrollArea", [11.0, 169.0, 155.0, 60.0]),
    (&[1, 0, 1, 0], "Column", [11.0, 169.0, 155.0, 183.0]),
    (&[1, 0, 1, 0, 0], "Changing", [11.0, 169.0, 41.0, 43.0]),
    (&[1, 0, 1, 0, 1], "InnerTail", [11.0, 217.0, 67.0, 135.0]),
];

fn fixture_ids(runtime: &Runtime, declared: &[LiteralNode]) -> Vec<WidgetId> {
    let arena = runtime.arena();
    declared
        .iter()
        .map(|(path, expected_type, _)| {
            let mut id = runtime.root().expect("declared root exists");
            for &index in *path {
                let mut children = Vec::new();
                arena
                    .get(id)
                    .expect("declared parent exists")
                    .children(&mut children);
                id = *children.get(index).expect("declared child exists");
            }
            assert_eq!(
                arena.get(id).unwrap().type_name(),
                *expected_type,
                "fixture path {path:?}"
            );
            id
        })
        .collect()
}

fn literal_map(ids: &[WidgetId], declared: &[LiteralNode]) -> HashMap<WidgetId, Bits> {
    assert_eq!(ids.len(), declared.len());
    let result: HashMap<_, _> = ids
        .iter()
        .copied()
        .zip(declared.iter().map(|(_, _, rect)| rect.map(f32::to_bits)))
        .collect();
    assert_eq!(
        result.len(),
        declared.len(),
        "fixture declarations must own distinct IDs"
    );
    result
}

fn assert_literal_maps(
    runtime: &Runtime,
    ids: &[WidgetId],
    full: &[LiteralNode],
    committed: &[LiteralNode],
) {
    let full_entries = runtime.shadow_absolute_rects_for_test();
    let full_actual: HashMap<_, _> = full_entries
        .iter()
        .map(|(id, rect)| (*id, bits(*rect)))
        .collect();
    assert_eq!(
        full_entries.len(),
        full_actual.len(),
        "duplicate full-map key"
    );
    assert_eq!(
        full_actual,
        literal_map(ids, full),
        "full geometry differs from declared literal contract (keys and all four f32 bit patterns)"
    );
    let committed_entries = runtime.bounds_snapshot_for_test();
    let committed_actual: HashMap<_, _> = committed_entries
        .iter()
        .map(|(id, rect)| (*id, bits(*rect)))
        .collect();
    assert_eq!(
        committed_entries.len(),
        committed_actual.len(),
        "duplicate committed-map key"
    );
    assert_eq!(committed_actual, literal_map(ids, committed), "committed geometry differs from declared literal contract (keys and all four f32 bit patterns)");
}

fn capture(name: &str, geometry: &Geometry) {
    let directory = std::env::var_os("OPENAPP_W412_CAPTURE_DIR");
    let leg = std::env::var("OPENAPP_W412_CAPTURE_LEG").ok();
    let (Some(directory), Some(leg)) = (directory, leg) else {
        assert!(
            !openapp_env::configured("OPENAPP_W412_CAPTURE_DIR")
                && !openapp_env::configured("OPENAPP_W412_CAPTURE_LEG"),
            "set both w412 capture variables"
        );
        return;
    };
    assert!(
        matches!(leg.as_str(), "G1" | "G2"),
        "capture leg must be G1 or G2"
    );
    let root = PathBuf::from(directory);
    let target = root.join(&leg);
    std::fs::create_dir_all(&target).expect("create capture directory");
    let mut data = serde_json::to_vec_pretty(geometry).expect("serialize exact rect bits");
    data.push(b'\n');
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target.join(format!("{name}.json")))
        .expect("fresh capture path; do not overwrite evidence")
        .write_all(&data)
        .expect("write capture");
    if leg == "G2" {
        let previous = std::fs::read(root.join("G1").join(format!("{name}.json")))
            .expect("G2 requires the old-production G1 capture");
        assert_eq!(
            data, previous,
            "{name}: structural keys or rect bit patterns changed"
        );
    }
}

fn visible_geometry(runtime: &Runtime, name: &str) -> Geometry {
    let current = geometry(runtime);
    assert!(
        current.len() >= 4,
        "{name}: nonempty nested geometry premise"
    );
    for (path, (kind, full, committed)) in &current {
        assert!(
            full.is_some(),
            "{name}/{path}/{kind}: full walk omitted a visible node"
        );
        assert_eq!(
            full, committed,
            "{name}/{path}/{kind}: full and committed geometry differ"
        );
    }
    capture(name, &current);
    current
}

fn mount(build: impl FnOnce() -> Column + 'static) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new_once(move || WidgetApp::root(build()));
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = VIEW;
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
    harness
}
fn runtime(harness: &HeadlessHarness<WidgetApp>) -> &Runtime {
    harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("main fixture runtime")
}
fn full_leaf(
    runtime: &Runtime,
    name: &str,
) -> Option<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
    let ids = runtime.find(openapp_platform::query::Query::type_name(name).mounted());
    assert_eq!(ids.len(), 1, "unique named fixture leaf");
    runtime
        .shadow_absolute_rects_for_test()
        .into_iter()
        .find_map(|(id, rect)| (id == ids[0]).then_some(rect))
}

#[test]
fn full_map_empty_and_uncommitted_geometry_are_not_a_previous_bounds_snapshot() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let empty = Runtime::new(WindowId::MAIN);
            assert!(empty.shadow_absolute_rects_for_test().is_empty());
            capture("empty", &geometry(&empty));
            drop(empty);
            let mut harness = mount(|| column().align(AlignItems::Start).gap(7.0).padding(pad(11.0))
                .child(row().align(AlignItems::Start).justify(JustifyContent::Start).gap(5.0).padding(pad(3.0))
                    .child(leaf("A", 23.0, 17.0)).child(leaf("B", 31.0, 19.0)))
                .child(leaf("C", 37.0, 13.0)));
            let ids = fixture_ids(runtime(&harness), &PLAIN_INITIAL);
            assert_literal_maps(runtime(&harness), &ids, &PLAIN_INITIAL, &PLAIN_INITIAL);
            let initial = visible_geometry(runtime(&harness), "nested-initial");
            let old_a = full_leaf(runtime(&harness), "A").unwrap();
            assert!(old_a.origin.x > 0.0 && old_a.origin.y > 0.0, "nonzero composition premise");
            let rt = harness.app_mut().runtime_mut(WindowId::MAIN).unwrap();
            let root = rt.root().unwrap();
            for &id in &ids {
                assert!(!rt.arena().dirty_bits_for(id).expect("arena dirty slot").layout_dirty(),
                    "stale-prev control requires a clean arena before shadow-only mutation");
            }
            let changed = taffy::Style {
                display: taffy::Display::Flex,
                flex_direction: taffy::FlexDirection::Column,
                size: taffy::Size {
                    width: taffy::Dimension::length(VIEW.width),
                    height: taffy::Dimension::length(VIEW.height),
                },
                gap: taffy::Size { width: taffy::LengthPercentage::length(7.0), height: taffy::LengthPercentage::length(7.0) },
                padding: taffy::Rect {
                    left: taffy::LengthPercentage::length(29.0), right: taffy::LengthPercentage::length(11.0),
                    top: taffy::LengthPercentage::length(31.0), bottom: taffy::LengthPercentage::length(11.0),
                },
                align_items: Some(taffy::AlignItems::START),
                ..Default::default()
            };
            rt.corrupt_shadow_style_for_test(root, changed);
            rt.root_layout_for_test(VIEW, openapp_widget::RootLayoutTestStep::Finish);
            assert_literal_maps(rt, &ids, &PLAIN_MOVED, &PLAIN_INITIAL);
            let fresh = geometry(rt);
            assert_eq!(fresh["root"].1, initial["root"].2,
                "same root rectangle plus clean descendants must make the stale-prev prune eligible");
            let new_a = full_leaf(rt, "A").unwrap();
            assert_eq!(new_a.origin.x.to_bits(), (old_a.origin.x + 18.0).to_bits());
            assert_eq!(new_a.origin.y.to_bits(), (old_a.origin.y + 20.0).to_bits());
            assert_eq!(bits(new_a)[2..], bits(old_a)[2..], "the clean leaf only moved");
            for (path, (_, _, committed)) in &fresh {
                assert_eq!(*committed, initial[path].2, "shadow-only solve must not commit bounds");
            }
            assert_ne!(fresh, initial, "real changed geometry must defeat a stale committed-map substitute");
            capture("nested-uncommitted-padding", &fresh);
        });
    });
}

#[test]
fn full_map_preserves_nested_scroll_geometry_after_outer_revisit() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let height = Signal::new(29.0);
            let input = height.clone();
            let outer_controller = ScrollController::new();
            let inner_controller = ScrollController::new();
            let outer_input = outer_controller.clone();
            let inner_input = inner_controller.clone();
            let mut harness = mount(move || {
                let changing = Leaf {
                    name: "Changing",
                    width: 41.0,
                    height: input,
                };
                column()
                    .align(AlignItems::Start)
                    .padding(pad(11.0))
                    .gap(13.0)
                    .child(leaf("BeforeBody", 17.0, 21.0))
                    .child(
                        scroll_area(
                            column().gap(9.0).child(leaf("Prelude", 73.0, 115.0)).child(
                                scroll_area(column().gap(5.0).child(changing).child(leaf(
                                    "InnerTail",
                                    67.0,
                                    135.0,
                                )))
                                .width(155.0)
                                .height(60.0)
                                .with_controller(inner_input),
                            ),
                        )
                        .width(190.0)
                        .height(100.0)
                        .with_controller(outer_input),
                    )
            });
            let ids = fixture_ids(runtime(&harness), &SCROLL_INITIAL);
            assert_literal_maps(runtime(&harness), &ids, &SCROLL_INITIAL, &SCROLL_INITIAL);
            let initial = visible_geometry(runtime(&harness), "nested-scroll-initial");
            let before = full_leaf(runtime(&harness), "Changing").unwrap();
            assert!(
                before.origin.x > 0.0 && before.origin.y > 0.0,
                "offset fixture premise"
            );
            height.set(43.0);
            {
                let __w606_frame_count: u64 = 3;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
            assert_literal_maps(runtime(&harness), &ids, &SCROLL_GROWN, &SCROLL_GROWN);
            let changed = visible_geometry(runtime(&harness), "nested-scroll-dirty-descendant");
            let after = full_leaf(runtime(&harness), "Changing").unwrap();
            assert_ne!(
                bits(before),
                bits(after),
                "the reactive geometry edit must run"
            );
            assert_ne!(
                initial, changed,
                "dirty-descendant control must not be vacuous"
            );
            let rt = harness.app_mut().runtime_mut(WindowId::MAIN).unwrap();
            let outer = ids[2]; // the declared root's second child, never chosen by candidate bounds
            assert!(rt.arena().mark_layout_dirty_for_test(outer));
            {
                let __w606_frame_count: u64 = 3;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
            assert_literal_maps(runtime(&harness), &ids, &SCROLL_GROWN, &SCROLL_GROWN);
            let revisited = visible_geometry(runtime(&harness), "nested-scroll-outer-revisit");
            assert_eq!(
                revisited, changed,
                "revisiting the clean-sized outer viewport moved inner geometry"
            );
            outer_controller.scroll_to(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 23.0),
            );
            inner_controller.scroll_to(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 17.0),
            );
            {
                let __w606_frame_count: u64 = 3;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
            assert_eq!(
                outer_controller.offset_signal().peek(),
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 23.0),
                "outer offset must be genuinely nonzero"
            );
            assert_eq!(
                inner_controller.offset_signal().peek(),
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 17.0),
                "inner offset must be genuinely nonzero"
            );
            assert_literal_maps(runtime(&harness), &ids, &SCROLL_GROWN, &SCROLL_GROWN);
            assert_eq!(
                geometry(runtime(&harness)),
                revisited,
                "scroll transforms must not enter absolute geometry or remove clipped descendants"
            );
        });
    });
}

#[test]
fn full_map_omits_hidden_descendants_even_when_previous_committed_bounds_exist() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::new(0usize);
            let selection = selected.clone();
            let mut harness = mount(move || {
                column().padding(pad(11.0)).child(
                    tab_panel(selection)
                        .width(230.0)
                        .height(150.0)
                        .tab(0, "First", column().child(leaf("FirstBody", 47.0, 31.0)))
                        .tab(1, "Second", column().child(leaf("SecondBody", 53.0, 37.0))),
                )
            });
            assert!(full_leaf(runtime(&harness), "FirstBody").is_some());
            assert!(
                full_leaf(runtime(&harness), "SecondBody").is_none(),
                "never-shown descendants are absent"
            );
            capture("hidden-never-shown", &geometry(runtime(&harness)));
            selected.set(1);
            {
                let __w606_frame_count: u64 = 3;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
            let rt = runtime(&harness);
            assert!(
                full_leaf(rt, "FirstBody").is_none(),
                "full walk must not copy a hidden child's old solve"
            );
            assert!(full_leaf(rt, "SecondBody").is_some());
            let old = rt.find(openapp_platform::query::Query::type_name("FirstBody").mounted())[0];
            assert!(
                rt.bounds_for_test_support().get(old).is_some(),
                "negative control needs genuine prior committed bounds"
            );
            capture("hidden-previously-shown", &geometry(rt));
            selected.set(0);
            {
                let __w606_frame_count: u64 = 3;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
            assert!(full_leaf(runtime(&harness), "FirstBody").is_some());
            assert!(full_leaf(runtime(&harness), "SecondBody").is_none());
            capture("hidden-restored", &geometry(runtime(&harness)));
        });
    });
}
