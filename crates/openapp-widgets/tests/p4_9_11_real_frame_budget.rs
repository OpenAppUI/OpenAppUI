//! **P4.9.11 — the REAL workspace hot paths pin WORK, not milliseconds**
//! (card `w5-59`; perf-frame-1 / perf-layout-2 / perf-dispatch-3).
//!
//! A ~1000-widget tree is driven through the production frame path
//! (`HeadlessHarness` → `App::draw` → `Runtime::layout` → `Runtime::paint`)
//! and the production dispatcher. What each witness pins, with the bound
//! derived from the algorithm, never from a run:
//!
//! - **perf-dispatch-3** — a MouseDown does ONE hit test, the hit test
//!   examines at most the children of the nodes on its path (the reverse
//!   sibling scan short-circuits at the hit), and exactly one leaf handler
//!   runs: no per-event O(tree) walk. It replaced a p99/p75 wall-clock band
//!   that read 0.76 ms quiet and 2.35–2.98 ms under load, and was on the
//!   allowed-red registry.
//! - **perf-layout-2** — a cold layout is ONE solve that measures each text
//!   leaf a bounded number of times; a steady frame does no layout work. It
//!   replaced an `#[ignore]`d release-only band (3.33 ms against 1.95 ms in
//!   the dev profile).
//! - **perf-frame-1** — the ONE wall-clock smoke: a real frame's p99 stays
//!   under the ARCH §15.4 vsync interval × the headless-raster multiple. It
//!   runs only in the full gate (the nextest default-filter excludes it;
//!   `scripts/staff_test.sh --workspace` runs it).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{Modifiers, MouseButton, UiEvent, WindowId};
use openapp_widget::test_support::{hit_test_visits_for_test, layout_work_counts_for_test};
use openapp_widget::{EventCtx, EventResult, PaintCtx, Renderable, Widget, WidgetApp};
use openapp_widgets::Column;

#[path = "perf_baselines/harness.rs"]
mod perf_harness;

// ── Singleton main-thread worker (signals runtime thread-affinity). ─────
use openapp_widgets_testkit::on_main;

thread_local! {
    /// Every `LeafBox::handle` call, over ALL leaves (one shared count), so a
    /// walk over siblings shows as more than one call per event.
    static LEAF_HANDLES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// A leaf box that fills its bounds and handles `MouseDown` (so the dispatch
/// hit-test resolves to a real handler walk). ~1000 of these in a Column is the
/// representative workspace tree.
struct LeafBox {
    color: Color,
}

impl Renderable for LeafBox {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(self.color));
    }
}
impl Widget for LeafBox {
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(|input| {
            openapp_widget::Measured::new(Size {
                width: input.width.unwrap_or(0.0),
                height: 4.0,
            })
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _c: &mut EventCtx<'_>,
        e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        LEAF_HANDLES.with(|n| n.set(n.get() + 1));
        if let UiEvent::MouseDown { .. } = e {
            EventResult::Handled
        } else {
            EventResult::Ignored
        }
    }

    fn type_name(&self) -> &'static str {
        "LeafBox"
    }
}

/// Number of leaves in the representative tree (~1000-widget tree per the card).
const TREE_LEAVES: usize = 1000;

/// Build a Column of `TREE_LEAVES` leaf boxes — the representative workspace
/// tree the hot-path witnesses drive.
fn build_tree() -> Column {
    let mut col = Column::new();
    for i in 0..TREE_LEAVES {
        let c = ((i * 37) % 256) as u8;
        col = col.child(LeafBox {
            color: Color::rgb(c, 0x40, 0xFF - c),
        });
    }
    col
}

fn build_harness() -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(|| WidgetApp::root(build_tree()));
    {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    }
}

// ── perf-frame-1: the ONE wall-clock smoke (full gate only) ──────────────

/// The ARCH §15.4 whole-frame budget: one vsync interval, 16.6 ms.
const FRAME_BUDGET_NS: u128 = 16_600_000;
/// The headless raster multiple: the headless path rasterises on the CPU
/// (the production path is the GPU), and the suite runs in the dev/test
/// profile, not release. A frame over 3 vsync intervals here is a real frame
/// problem on any machine the gate runs on.
const FRAME_BUDGET_MULTIPLE: u128 = 3;

// SEAM-TEST-TAXONOMY: cell=D8 × L5; kind=flake-tolerated; mechanism=a ~1000-widget tree driven through the production HeadlessHarness tick (App::draw → Runtime::layout → Runtime::paint), p99 over 60 frames ≤ 3 × the ARCH §15.4 16.6 ms vsync interval (dev/test profile, CPU raster). The ONE wall-clock arm of p4_9_11 (card w5-59): excluded from the nextest default-filter, run by scripts/staff_test.sh --workspace; NOT the sole witness for frame correctness
#[test]
fn real_frame_within_budget_p99() {
    on_main(|| {
        let mut harness = build_harness();
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let p99 = perf_harness::measure_p99_ns(5, 60, || {
            let _ = harness.tick();
        });
        eprintln!("[perf-frame-1] real frame p99 = {p99} ns");
        let budget = FRAME_BUDGET_NS * FRAME_BUDGET_MULTIPLE;
        assert!(
            p99 <= budget,
            "[perf-frame-1] real frame p99 {p99} ns exceeds {FRAME_BUDGET_MULTIPLE}× the ARCH \
             §15.4 16.6 ms vsync interval ({budget} ns)"
        );
    });
}

// ── perf-layout-2 ────────────────────────────────────────────────────────

/// Text leaves in the layout witness's column: measured leaves, so the cold
/// solve does real measure work (the LeafBox tree has no measure function).
const TEXT_LEAVES: usize = 200;

/// Measure queries per text leaf in ONE cold solve of a column: taffy's flex
/// protocol asks each item four distinct questions, each its own cache key —
/// (1) the flex basis, max-content height at the stretched width; (2) the
/// automatic minimum, min-content height; (3) the cross size at the resolved
/// main size; (4) the item's final layout. A repeat is a cache hit.
const MEASURES_PER_LEAF: u64 = 4;

// SEAM-WITNESS-REVERT-ARM: force a steady frame dirty (or re-solve per leaf) → the steady (0, 0) or the cold 1-solve / ≤ 4×N-measure count breaks → RED, while the layout-cache correctness tests stay GREEN.
// SEAM-TEST-TAXONOMY: cell=D8 × L3; kind=work-count; mechanism=a Column of 200 Text leaves through the production tick: the cold frame is exactly ONE shadow solve with N ≤ measures ≤ 4 × N (taffy's four flex queries per item; the floor keeps the count non-vacuous), and every later steady frame does (0 solves, 0 measures) (perf-layout-2, w5-59)
#[test]
fn a_cold_layout_is_one_solve_linear_in_its_leaves_and_a_steady_frame_is_free() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let app = WidgetApp::new(|| {
            let mut col = Column::new();
            for i in 0..TEXT_LEAVES {
                col = col.child(openapp_widgets::text(format!("row {i} with a few words")));
            }
            WidgetApp::root(col)
        });
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let _ = layout_work_counts_for_test();
        let _ = harness.tick();
        let (solves, measures) = layout_work_counts_for_test();
        let n = TEXT_LEAVES as u64;
        assert_eq!(
            solves, 1,
            "[perf-layout-2] the cold frame is ONE solve (got {solves})"
        );
        assert!(
            (n..=MEASURES_PER_LEAF * n).contains(&measures),
            "[perf-layout-2] the cold solve measured {measures} times over {n} text leaves; \
             taffy's flex protocol asks each leaf at most {MEASURES_PER_LEAF} distinct questions \
             (and every leaf at least once)"
        );
        for frame in 1..=3 {
            let _ = harness.tick();
            assert_eq!(
                layout_work_counts_for_test(),
                (0, 0),
                "[perf-layout-2] steady frame {frame} did layout work (solves, measures)"
            );
        }
    });
}

// ── perf-dispatch-3 ──────────────────────────────────────────────────────

/// A realistic per-frame input batch: ~16 pointer events at 60Hz across the
/// tree (the K5 input-storm cadence).
const DISPATCH_BATCH: usize = 16;

/// The widgets a node's reverse sibling scan may examine: its children.
fn children_count(harness: &HeadlessHarness<WidgetApp>, id: WidgetId) -> u64 {
    let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let mut out = Vec::new();
    if let Some(w) = rt.arena().get(id) {
        w.children(&mut out);
    }
    out.len() as u64
}

// SEAM-WITNESS-REVERT-ARM: resolve the MouseDown path at a second site again (a second hit test per event), or walk every leaf's handler per event → the per-event counts break → RED.
// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=work-count; mechanism=16 MouseDowns scattered over the ~1000-widget tree through Runtime::dispatch_event; per event: exactly ONE hit test (the path is resolved once and shared by the press target, the drag-source resolution and the dispatch chain), node visits ≤ 1 + Σ children of the path's nodes (the reverse sibling scan short-circuits at the hit), exactly ONE LeafBox handler call, and no layout work (perf-dispatch-3, w5-59)
#[test]
fn a_mouse_down_does_one_hit_test_bounded_by_its_path_and_one_handler() {
    on_main(|| {
        let mut harness = build_harness();
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        }; // settle layout so hit-tests resolve to real widgets
        let mut offenders = Vec::new();
        for i in 0..DISPATCH_BATCH {
            let pos = Point::new(
                DEFAULT_SIZE.width * 0.5,
                DEFAULT_SIZE.height * (i as f32 / DISPATCH_BATCH as f32),
            );
            let path: Vec<WidgetId> = harness
                .hit_chain(pos)
                .into_iter()
                .map(|e| e.widget)
                .collect();
            let scan: u64 = 1 + path
                .iter()
                .map(|id| children_count(&harness, *id))
                .sum::<u64>();
            let _ = hit_test_visits_for_test();
            let _ = layout_work_counts_for_test();
            LEAF_HANDLES.with(|n| n.set(0));
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let (tests, visits) = hit_test_visits_for_test();
            let handles = LEAF_HANDLES.with(|n| n.get());
            let layout = layout_work_counts_for_test();
            if tests != 1 || visits > scan || handles != 1 || layout != (0, 0) {
                offenders.push(format!(
                    "MouseDown at {pos:?}: hit tests {tests} (want 1), visits {visits} (bound \
                     {scan} = 1 + children along the {}-node path), leaf handler calls {handles} \
                     (want 1), layout work {layout:?} (want (0, 0))",
                    path.len()
                ));
            }
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        }
        assert!(
            offenders.is_empty(),
            "[perf-dispatch-3]\n  {}",
            offenders.join("\n  ")
        );
    });
}

/// Alternating same-process comparison separates the optimization from host drift.
#[test]
fn geometry_pruning_same_process_comparison() {
    on_main(|| {
        let mut harness = build_harness();
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let event = openapp_platform::input_recipe::MouseDown {
            pos: Point::new(DEFAULT_SIZE.width * 0.5, DEFAULT_SIZE.height * 0.5),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build();
        let mut baseline = Vec::new();
        let mut pruned = Vec::new();
        for round in 0..40 {
            for enabled in if round % 2 == 0 {
                [false, true]
            } else {
                [true, false]
            } {
                harness
                    .app_mut()
                    .runtime_mut(WindowId::MAIN)
                    .unwrap()
                    .set_geometry_pruning_for_test(enabled);
                let start = std::time::Instant::now();
                for _ in 0..DISPATCH_BATCH {
                    harness.dispatch_event(&event);
                }
                if round > 3 {
                    if enabled {
                        pruned.push(start.elapsed().as_nanos());
                    } else {
                        baseline.push(start.elapsed().as_nanos());
                    }
                }
            }
        }
        baseline.sort_unstable();
        pruned.sort_unstable();
        eprintln!(
            "DISPATCH_GEOMETRY_AB baseline_median_ns={} pruned_median_ns={}",
            baseline[baseline.len() / 2],
            pruned[pruned.len() / 2]
        );
        assert_eq!(baseline.len(), 36);
        assert_eq!(pruned.len(), 36);
    });
}

/// Read-only profile of the exact reference dispatch batch. No new timing budget.
#[test]
fn geometry_discovery_reference_dispatch_profile() {
    use openapp_widget::geometry_discovery_probe::{self as probe, Mode};
    on_main(|| {
        let samples = std::env::var("OPENAPP_DISCOVERY_SAMPLES")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(32)
            .clamp(8, 1000);
        for active_pointer in [false, true] {
            let mut harness = build_harness();
            {
                let __w606_frame_count: u64 = 3;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
            if active_pointer {
                harness.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: Point::new(DEFAULT_SIZE.width * 0.5, DEFAULT_SIZE.height * 0.5),
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            }
            let batch: Vec<_> = (0..DISPATCH_BATCH)
                .map(|i| {
                    openapp_platform::input_recipe::MouseDown {
                        pos: Point::new(
                            DEFAULT_SIZE.width * 0.5,
                            DEFAULT_SIZE.height * (i as f32 / DISPATCH_BATCH as f32),
                        ),
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build()
                })
                .collect();
            for _ in 0..10 {
                for ev in &batch {
                    harness.dispatch_event(ev);
                }
            }
            let (_, work) = probe::capture(Mode::Counts, || {
                for ev in &batch {
                    harness.dispatch_event(ev);
                }
            });
            eprintln!(
                "DISCOVERY_DISPATCH_WORK pointer={active_pointer} events={} {:?}",
                DISPATCH_BATCH, work.work
            );
            assert_eq!(work.work.registrations_drained, 0);
            assert_eq!(work.work.ids_collected, 0);
            assert_eq!(work.work.participation_checks, 0);
            assert_eq!(work.work.bindings, 0);
            assert_eq!(work.work.preparations, 0);
            let mut stages: Vec<_> = (0..probe::STAGES)
                .map(|_| Vec::with_capacity(samples))
                .collect();
            let mut off = Vec::with_capacity(samples);
            let mut on = Vec::with_capacity(samples);
            for i in 0..samples {
                for enabled in if i % 2 == 0 {
                    [false, true]
                } else {
                    [true, false]
                } {
                    let start = std::time::Instant::now();
                    if enabled {
                        let (_, r) = probe::capture(Mode::Timing, || {
                            for ev in &batch {
                                harness.dispatch_event(ev);
                            }
                        });
                        assert_eq!(
                            r.stage_calls[probe::Stage::Dispatch as usize],
                            DISPATCH_BATCH as u64
                        );
                        on.push(start.elapsed().as_nanos());
                        for stage in probe::ALL_STAGES {
                            stages[stage as usize].push(r.stage_ns[stage as usize]);
                        }
                    } else {
                        for ev in &batch {
                            harness.dispatch_event(ev);
                        }
                        off.push(start.elapsed().as_nanos());
                    }
                }
            }
            for (mode, v) in [("off", &mut off), ("timed", &mut on)] {
                v.sort_unstable();
                eprintln!("DISCOVERY_DISPATCH_TIME pointer={active_pointer} samples={samples} events={} stage=WholeBatch mode={mode} p50_ns={} p95_ns={} p99_ns={} max_ns={}",DISPATCH_BATCH,v[samples/2],v[(samples*95/100).min(samples-1)],v[(samples*99/100).min(samples-1)],v[samples-1]);
            }
            for stage in probe::ALL_STAGES {
                let v = &mut stages[stage as usize];
                v.sort_unstable();
                eprintln!("DISCOVERY_DISPATCH_TIME pointer={active_pointer} samples={samples} events={} stage={stage:?} mode=timed p50_ns={} p95_ns={} p99_ns={} max_ns={}",DISPATCH_BATCH,v[samples/2],v[(samples*95/100).min(samples-1)],v[(samples*99/100).min(samples-1)],v[samples-1]);
            }
        }
    });
}
