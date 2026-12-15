//! Airtight regression witnesses — `phase6.4-airtight` card INLINE-FILE-PICKER
//! (bugs #3, #4, #15, #16, #17 in `crates/openapp-widgets/src/inline_file_picker.rs`).
//!
//! Band-aid-immune behavioral observables ONLY (AP#15):
//!   * #3  — (card w6-07a: the leak is gone by construction — owned `item()`)
//!           repeated reads resolve the same node and a BOUNDED N-frame paint
//!           soak retains no new node (`nodes_len_for_test`); the per-paint
//!           leak witness is the allocator soak in behav_41.
//!   * #4  — after K live-watch refresh cycles on an UNCHANGED entry set,
//!           `nodes_len_for_test()` stays ~N (not `N + K*N`).
//!   * #17 — nested live_watch identity drift: deleting a file in an
//!           expanded subdir AFTER a root-level re-list is reflected
//!           DETERMINISTICALLY across repeated runs (the deleted row is gone).
//!   * #15 — `on_select` fires ONLY on a genuine selection change: first
//!           row-select → 1; a subsequent MouseMove / Scroll / missed-MouseDown
//!           → STAYS 1.
//!   * #16 — an event whose path IS a watched subdir evicts the SUBDIR's cache,
//!           not the root's. Plus the two named proptests:
//!             - `evict_dir_for_path` evicts at most one key, only the event
//!               path or its parent (fuzz `/`, trailing-slash, `..` shapes);
//!             - `children()` id-stability + idempotence (repeated `children(id)`
//!               on an unchanged listing → identical Vec; no duplicate same-path
//!               generations accumulate).
//!
//! Every observable is driven through the PRODUCTION `Renderable`/`Widget`
//! surface + the model's REAL shared maps — never a source string. DO NOT
//! delete, #[ignore], or weaken. Registry:
//! docs/build/phase6.4-ProAppStructural/INDEX.md.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use openapp_geo::space::Point;
use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;

use openapp_platform_services::{FsEvent, MockFileSystemService};
use openapp_signals::{SignalRuntime, SignalScope};
use openapp_style::Theme;
use openapp_widgets::{inline_file_picker, InlineFilePicker};
use openapp_widgets_testkit::runtime_probe::RuntimeProbe;

use common::{on_main, MockPainter};

// ── Picker geometry the witnesses paint / click into ────────────────────────
const ROW_H: f32 = 22.0; // `tree::DEFAULT_ROW_HEIGHT`
const VIEW_W: f32 = 320.0;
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

const FILE_A: &str = "a.txt";
const FILE_B: &str = "b.txt";
const SUBDIR: &str = "subdir";
const INITIAL_ENTRY_COUNT: usize = 3;

/// Count child-row label paragraphs (one per listed entry) — paragraphs whose
/// `origin.x` is strictly greater than the root row's label x.
fn child_label_paragraphs(mock: &MockPainter, root_label_x: f32) -> usize {
    let eps = 1.0_f32;
    mock.calls
        .iter()
        .filter_map(|c| c.paragraph_origin())
        .filter(|origin| origin.x > root_label_x + eps)
        .count()
}

fn leftmost_paragraph_x(mock: &MockPainter) -> Option<f32> {
    mock.calls
        .iter()
        .filter_map(|c| c.paragraph_origin())
        .map(|origin| origin.x)
        .fold(None, |acc, x| Some(acc.map_or(x, |a: f32| a.min(x))))
}

/// Expand the root, paint one frame, return the count of child-row paragraphs.
fn list_and_count_children(
    picker: &openapp_widgets_testkit::strip_fixture::MountedStrip<InlineFilePicker>,
) -> usize {
    picker.inspect(|p| p.expand_root());
    let mock = picker.paint(bounds());
    let root_label_x = leftmost_paragraph_x(&mock)
        .expect("harness sanity: the expanded picker must paint at least the root row's label");
    child_label_paragraphs(&mock, root_label_x)
}

// ─────────────────────────────────────────────────────────────────────────
// Bug #3 — per-paint leak: node(id) leaked a FRESH Box every call.
//
// Card w6-07a: the leak is gone BY CONSTRUCTION. The picker's model now
// implements the one tree contract, `TreeModel`, whose `item()` hands out an
// OWNED clone — the old borrowed `node(id) -> &FsPickerNode` contract is what
// forced a `Box::leak` per node, and it is removed with its leak cache (and
// with the `node_ptr_for_test` / `leaked_node_count_for_test` seams that
// observed it). The per-paint LEAK witness is now the allocator soak in
// `tests/behav_41/behav_w607a_picker_paint_retains_nothing.rs`. These two legs
// keep their names and pin what stays observable at the picker: repeated
// reads resolve the same node, and repainting retains no new node.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn p64_node_returns_same_leaked_ref_on_repeated_calls() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let tmp = tempfile::tempdir().expect("tempdir");
            let root: PathBuf = tmp.path().to_path_buf();
            std::fs::write(root.join(FILE_A), b"alpha").expect("write a");

            let picker = openapp_widgets_testkit::strip_fixture::MountedStrip::new(
                inline_file_picker(root.clone()).with_file_system(MockFileSystemService::new()),
            );
            // List so the root node + its children are known to the model.
            let _ = list_and_count_children(&picker);
            let held = picker.inspect(|p| p.nodes_len_for_test());
            assert!(
                picker.inspect(|p| p.has_node_for_test(&root)),
                "the root node resolves"
            );
            assert!(
                picker.inspect(|p| p.has_node_for_test(&root.join(FILE_A))),
                "the listed file resolves"
            );
            assert!(
                picker.inspect(|p| p.has_node_for_test(&root)),
                "the root node resolves again"
            );
            assert_eq!(
                picker.inspect(|p| p.nodes_len_for_test()),
                held,
                "P64 #3: reading the same nodes again retains nothing new (the model \
                 holds its listed nodes only; `item()` is an owned clone, never a leak)"
            );
        });
    });
}

#[test]
fn p64_repaint_does_not_grow_distinct_leaks_bounded_soak() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let tmp = tempfile::tempdir().expect("tempdir");
            let root: PathBuf = tmp.path().to_path_buf();
            std::fs::write(root.join(FILE_A), b"alpha").expect("write a");
            std::fs::write(root.join(FILE_B), b"beta").expect("write b");
            std::fs::create_dir(root.join(SUBDIR)).expect("subdir");

            let picker = openapp_widgets_testkit::strip_fixture::MountedStrip::new(
                inline_file_picker(root.clone()).with_file_system(MockFileSystemService::new()),
            );
            picker.inspect(|p| p.expand_root());
            let _ = picker.paint(bounds());
            let held = picker.inspect(|p| p.nodes_len_for_test());

            // BOUNDED soak: repaint the SAME unchanged picker N=100 frames; the
            // model's retained node set must not move (every paint reads the
            // visible rows' items as owned clones and keeps none of them).
            const FRAMES: usize = 100;
            for _ in 0..FRAMES {
                let _ = picker.paint(bounds());
            }
            let visible_nodes = 1 + INITIAL_ENTRY_COUNT; // root + 3 children
            assert_eq!(
                picker.inspect(|p| p.nodes_len_for_test()),
                held,
                "P64 #3 SOAK: {FRAMES} repaints of an unchanged picker grew the \
                 retained node set"
            );
            assert!(
                held <= visible_nodes,
                "P64 #3 SOAK: the picker retains {held} nodes for {visible_nodes} listed rows"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Bug #4 — live_watch evict + re-list grows `nodes` unboundedly.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn p64_live_watch_refresh_cycles_do_not_grow_nodes_bounded_soak() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let tmp = tempfile::tempdir().expect("tempdir");
            let root: PathBuf = tmp.path().to_path_buf();
            std::fs::write(root.join(FILE_A), b"alpha").expect("write a");
            std::fs::write(root.join(FILE_B), b"beta").expect("write b");
            std::fs::create_dir(root.join(SUBDIR)).expect("subdir");

            let picker = openapp_widgets_testkit::strip_fixture::MountedStrip::new(
                inline_file_picker(root.clone())
                    .with_file_system(MockFileSystemService::new())
                    .live_watch(true),
            );

            // Initial list + cache.
            let baseline_rows = list_and_count_children(&picker);
            assert_eq!(baseline_rows, INITIAL_ENTRY_COUNT);
            let baseline_nodes = picker.inspect(|p| p.nodes_len_for_test());

            // K=20 refresh cycles on an UNCHANGED entry set: each cycle fires an
            // FsEvent for the root dir (evicts the cache) then re-lists +
            // re-paints. With path-keyed reuse the re-list reuses the SAME ids,
            // so `nodes` does not grow. Pre-fix each cycle mints N FRESH ids and
            // never purges the stale ones → `nodes` grows by N each cycle.
            const K: usize = 20;
            for _ in 0..K {
                // A Modified event on the root directory itself evicts its cache.
                let fired = picker
                    .inspect(|p| p.trigger_watch_event_for_test(FsEvent::Modified(root.clone())));
                assert!(fired, "watch must be armed on the listed root");
                SignalRuntime::flush();
                let rows = list_and_count_children(&picker);
                assert_eq!(
                    rows, INITIAL_ENTRY_COUNT,
                    "row count must stay stable across refresh cycles (unchanged set)"
                );
            }

            let final_nodes = picker.inspect(|p| p.nodes_len_for_test());
            // Bound: an unchanged set must NOT grow `nodes` per cycle. Allow a
            // tiny constant slack but reject the K*N growth.
            assert!(
                final_nodes <= baseline_nodes + INITIAL_ENTRY_COUNT,
                "P64 #4 SOAK (INTENDED RED until children() purges/reuses prior \
                 child rows on a re-list): after {K} live_watch refresh cycles on \
                 an UNCHANGED entry set, the model's node count must stay ~N \
                 (baseline {baseline_nodes}), NOT N + K*N. Got {final_nodes} — the \
                 evict+re-list mints fresh ids each cycle without purging the \
                 stale ones (unbounded growth: ~{}).",
                baseline_nodes + K * INITIAL_ENTRY_COUNT
            );
        });
    });
}

/// Card `w6-05a` — the picker mounted as the window's root in the production
/// runtime: its inner Tree is an arena child with its item host, so a click's
/// row is the runtime's (the detached, pre-drain picker's delegation to its
/// detached inner Tree resolves no row).
fn mount(picker: InlineFilePicker) -> RuntimeProbe {
    let mut probe = RuntimeProbe::mount(
        picker,
        Size {
            width: VIEW_W,
            height: VIEW_H,
        },
        Theme::light(),
    );
    {
        let __w606_frame_h = &mut (probe.harness_mut());
        let __w606_frame_count: u64 = 2;
        let _ = __w606_frame_h.now();
        for _ in 0..__w606_frame_count {
            let _ = __w606_frame_h.tick();
        }
    };
    probe
}

/// The mounted picker's test hooks.
fn with_picker<R>(probe: &RuntimeProbe, f: impl FnOnce(&InlineFilePicker) -> R) -> R {
    probe.with_widget(probe.root_id(), f)
}

/// The inner Tree's published visible rows at nesting `level` (1 = the root).
fn rows_at_level(probe: &mut RuntimeProbe, level: usize) -> usize {
    let tree = probe
        .find("Tree")
        .expect("the picker's inner Tree is mounted");
    let rt = probe
        .harness_mut()
        .app()
        .runtime(openapp_platform::WindowId::MAIN)
        .expect("MAIN runtime");
    let items = rt
        .arena()
        .get(tree)
        .and_then(|w| w.accessibility_items())
        .expect("the Tree publishes its rows");
    items
        .items
        .iter()
        .filter(|item| item.node.state.level == Some(level))
        .count()
}

// ─────────────────────────────────────────────────────────────────────────
// Bug #17 — nested live_watch identity drift: a root re-list must not lose the
// expanded subdir's contents; deleting a file in the subdir is reflected
// deterministically across repeated runs.
// ─────────────────────────────────────────────────────────────────────────

fn run_nested_identity_drift_once() -> usize {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root: PathBuf = tmp.path().to_path_buf();
    let sub: PathBuf = root.join(SUBDIR);
    std::fs::create_dir(&sub).expect("subdir");
    std::fs::write(sub.join(FILE_A), b"alpha").expect("write sub/a");
    std::fs::write(sub.join(FILE_B), b"beta").expect("write sub/b");

    let picker: InlineFilePicker = inline_file_picker(root.clone())
        .with_file_system(MockFileSystemService::new())
        .live_watch(true);

    // Expand root → it lists [subdir] (the mounted frames list it).
    picker.expand_root();
    let mut probe = mount(picker);

    // A ROOT-level event re-lists the root (re-mints/refuses ids per the
    // path-keyed reuse). With stable identity the subdir keeps its id.
    let _ = with_picker(&probe, |p| {
        p.trigger_watch_event_for_test(FsEvent::Modified(root.clone()))
    });
    SignalRuntime::flush();
    {
        let __w606_frame_h = &mut (probe.harness_mut());
        let __w606_frame_count: u64 = 2;
        let _ = __w606_frame_h.now();
        for _ in 0..__w606_frame_count {
            let _ = __w606_frame_h.tick();
        }
    };

    // Now expand the subdir by clicking its disclosure triangle (row 1): the
    // triangle is at the child indent (depth 1 * indent 16). Card `w6-05a`
    // re-point (SETUP): Was `InlineFilePicker::handle(MouseDown)` on the
    // detached picker; Is the harness's click through the runtime (the subject
    // is the subdir's identity across the re-list).
    let _ = probe.harness_mut().click_at(Point::new(
        16.0 + 4.0, // depth-1 triangle band (indent 16, disclosure width ~> 4)
        ROW_H + ROW_H / 2.0,
    ));
    {
        let __w606_frame_h = &mut (probe.harness_mut());
        let __w606_frame_count: u64 = 2;
        let _ = __w606_frame_h.now();
        for _ in 0..__w606_frame_count {
            let _ = __w606_frame_h.tick();
        }
    };

    // Delete sub/a.txt on disk + fire the subdir event + flush + frames.
    std::fs::remove_file(sub.join(FILE_A)).expect("delete sub/a");
    let _ = with_picker(&probe, |p| {
        p.trigger_watch_event_for_test(FsEvent::Removed(sub.join(FILE_A)))
    });
    SignalRuntime::flush();
    {
        let __w606_frame_h = &mut (probe.harness_mut());
        let __w606_frame_count: u64 = 2;
        let _ = __w606_frame_h.now();
        for _ in 0..__w606_frame_count {
            let _ = __w606_frame_h.tick();
        }
    };

    // Count the DEEPEST (subdir CHILD) rows only: nesting level 3 (root = 1,
    // subdir = 2).
    rows_at_level(&mut probe, 3)
}

#[test]
fn p64_nested_live_watch_identity_is_deterministic_across_runs() {
    // Determinism across repeated runs: the deep (subdir child) row count after
    // the delete+event must be identical every run. Pre-fix, the root re-list
    // drifts the subdir's id (id-keyed cache vs path-keyed watch), so the
    // expanded subtree's contents become ambiguous / vary.
    let r1 = on_main(run_nested_identity_drift_once);
    let r2 = on_main(run_nested_identity_drift_once);
    let r3 = on_main(run_nested_identity_drift_once);
    assert_eq!(
        r1, r2,
        "P64 #17 (INTENDED RED until path-keyed stable identity): the nested \
         subdir's post-delete row count must be DETERMINISTIC across runs; got \
         {r1} vs {r2}."
    );
    assert_eq!(
        r2, r3,
        "P64 #17: nested identity must be deterministic across runs; got {r2} vs {r3}."
    );
    // And the subdir, expanded, must show exactly ONE child after deleting one
    // of its two files (b.txt remains) — proving the subdir's contents survived
    // the root re-list AND the delete was reflected.
    assert_eq!(
        r1, 1,
        "P64 #17 HEADLINE: after a root re-list, re-expanding the subdir and \
         deleting one of its two files must leave EXACTLY 1 subdir child row \
         (b.txt). Got {r1} — the subdir's identity drifted on the root re-list \
         (the expanded subtree collapsed or duplicated)."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Bug #15 — on_select fires on EVERY event after a selection, not just changes.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn p64_on_select_fires_only_on_genuine_change() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let tmp = tempfile::tempdir().expect("tempdir");
            let root: PathBuf = tmp.path().to_path_buf();
            std::fs::write(root.join(FILE_A), b"alpha").expect("write a");
            std::fs::write(root.join(FILE_B), b"beta").expect("write b");

            let count = Arc::new(AtomicUsize::new(0));
            let count_cb = Rc::new(count.clone());
            let picker: InlineFilePicker =
                inline_file_picker(root.clone()).with_file_system(MockFileSystemService::new());
            // Owner ruling #1: the selection is STATE (`selected_signal`); count
            // its writes with an effect (registration run skipped).
            {
                let sel = picker.selection_signal().clone();
                let first = std::cell::Cell::new(true);
                openapp_signals::effect(move || {
                    let _ = sel.get();
                    if first.replace(false) {
                        return;
                    }
                    count_cb.fetch_add(1, Ordering::SeqCst);
                });
            }
            picker.expand_root();
            // Card `w6-05a` re-point (SUBJECT): every event is the harness's,
            // through the production runtime.
            let mut probe = mount(picker);

            // (1) First row-select → on_select count 1.
            let _ = probe
                .harness_mut()
                .click_at(Point::new(VIEW_W / 2.0, ROW_H + ROW_H / 2.0));
            openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
            assert_eq!(
                count.load(Ordering::SeqCst),
                1,
                "P64 #15 baseline: the first genuine row-select must fire on_select once."
            );

            // (2) A subsequent MouseMove (selected_id unchanged).
            let _ = probe
                .harness_mut()
                .mouse_move(Point::new(VIEW_W / 2.0, ROW_H + ROW_H / 2.0));
            // (3) A Scroll (selected_id unchanged).
            let _ = probe
                .harness_mut()
                .dispatch_event(&openapp_platform::UiEvent::Scroll {
                    phase: openapp_platform::ScrollPhase::Moved,
                    pos: Point::new(VIEW_W / 2.0, ROW_H + ROW_H / 2.0),
                    delta_x: 0.0,
                    delta_y: 12.0,
                    modifiers: openapp_platform::Modifiers::default(),
                });
            // (4) A MouseDown that misses every row (below the last row).
            let _ = probe
                .harness_mut()
                .click_at(Point::new(VIEW_W / 2.0, VIEW_H - 1.0));

            assert_eq!(
                count.load(Ordering::SeqCst),
                1,
                "P64 #15 (INTENDED RED until on_select is moved INSIDE the change \
                 guard): after the first selection, a MouseMove / Scroll / \
                 missed-MouseDown that leaves the selection UNCHANGED must NOT \
                 re-fire on_select. Count > 1 => on_select fires on every event."
            );

            // (5) A genuine change to the OTHER row → count goes to 2.
            let _ = probe
                .harness_mut()
                .click_at(Point::new(VIEW_W / 2.0, 2.0 * ROW_H + ROW_H / 2.0));
            openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
            assert_eq!(
                count.load(Ordering::SeqCst),
                2,
                "P64 #15: selecting a DIFFERENT row IS a genuine change and must \
                 fire on_select again (count 2)."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Bug #16 — a direct event on a watched subdir must evict the SUBDIR's cache,
// not the root's.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn p64_event_on_subdir_evicts_subdir_not_root() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let tmp = tempfile::tempdir().expect("tempdir");
            let root: PathBuf = tmp.path().to_path_buf();
            let sub: PathBuf = root.join(SUBDIR);
            std::fs::create_dir(&sub).expect("subdir");
            std::fs::write(sub.join(FILE_A), b"alpha").expect("write sub/a");

            let picker: InlineFilePicker = inline_file_picker(root.clone())
                .with_file_system(MockFileSystemService::new())
                .live_watch(true);

            // List root (caches root + arms a watch). Then expand+list the subdir
            // (caches subdir + arms its watch). Both dirs are now cached.
            picker.expand_root();
            let mut probe = mount(picker);

            // Expand the subdir by clicking its disclosure triangle (row 1).
            // Card `w6-05a` re-point (SETUP): Was `InlineFilePicker::handle(
            // MouseDown)` on the detached picker; Is the harness's click through
            // the runtime (the subject is which cache an event evicts).
            let _ = probe
                .harness_mut()
                .click_at(Point::new(16.0 + 4.0, ROW_H + ROW_H / 2.0));
            {
                let __w606_frame_h = &mut (probe.harness_mut());
                let __w606_frame_count: u64 = 2;
                let _ = __w606_frame_h.now();
                for _ in 0..__w606_frame_count {
                    let _ = __w606_frame_h.tick();
                }
            };

            // Both directories must now be cached.
            assert!(
                with_picker(&probe, |p| p.children_cache_contains_for_test(&root)),
                "harness: root must be cached after listing"
            );
            assert!(
                with_picker(&probe, |p| p.children_cache_contains_for_test(&sub)),
                "harness: subdir must be cached after expanding it (if not, the \
                 subdir never listed — adjust the click band)"
            );

            // Fire an event whose path IS the subdir (a direct directory event).
            // The affected directory is the SUBDIR — its cache must be evicted,
            // and the ROOT's cache must SURVIVE. Pre-fix, the [parent, event_path]
            // candidate order resolves the parent (root) first and evicts ROOT.
            let fired = with_picker(&probe, |p| {
                p.trigger_watch_event_for_test(FsEvent::Modified(sub.clone()))
            });
            assert!(fired, "the subdir must have an armed watch");
            SignalRuntime::flush();

            assert!(
                !with_picker(&probe, |p| p.children_cache_contains_for_test(&sub)),
                "P64 #16 (INTENDED RED until evict_dir_for_path tries event_path \
                 FIRST): an event on the subdir must EVICT the subdir's cache. \
                 Still cached => the parent (root) was evicted instead."
            );
            assert!(
                with_picker(&probe, |p| p.children_cache_contains_for_test(&root)),
                "P64 #16 (INTENDED RED): an event on the subdir must NOT evict the \
                 ROOT's cache. Root evicted => the wrong directory was evicted \
                 (parent-first short-circuit)."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// PROPTESTS — the named clamp/index/totality invariants (#16).
// ─────────────────────────────────────────────────────────────────────────
//
// `evict_dir_for_path` is crate-private, so the proptest exercises the public
// `trigger_watch_event_for_test` + `children_cache_contains_for_test` surface
// over a built picker, asserting the eviction INVARIANT: an event evicts AT
// MOST one directory's cache, and only the event path or its parent.

use proptest::prelude::*;

/// A path-component shape generator that includes the tricky cases named in the
/// card: `/`, trailing-slash, `..`, plain names.
fn path_component() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("a".to_string()),
        Just("b".to_string()),
        Just("..".to_string()),
        Just("sub".to_string()),
        Just("nested".to_string()),
        "[a-z]{1,4}".prop_map(|s| s),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// #16 INVARIANT (eviction totality): driving any event path against a
    /// live-watch picker rooted at a real tempdir evicts AT MOST ONE directory's
    /// cache, and the evicted directory is the event path itself (when it is a
    /// known dir) or its parent — never an unrelated dir, never two.
    #[test]
    fn prop_evict_targets_only_event_path_or_parent(
        comps in proptest::collection::vec(path_component(), 0..4),
        as_dir_event in any::<bool>(),
    ) {
        on_main(move || {
            let scope = SignalScope::new();
            scope.run(|| {
                let tmp = tempfile::tempdir().expect("tempdir");
                let root: PathBuf = tmp.path().to_path_buf();
                let sub = root.join(SUBDIR);
                std::fs::create_dir(&sub).expect("subdir");
                std::fs::write(sub.join(FILE_A), b"x").expect("write sub/a");

                let picker: InlineFilePicker = inline_file_picker(root.clone())
                    .with_file_system(MockFileSystemService::new())
                    .live_watch(true);

                // Cache root + subdir. Card w5-119 re-point (SUBJECT): the picker
                // is mounted in the production runtime and the click on the
                // subdirectory's disclosure is the harness's.
                picker.expand_root();
                let mut probe = openapp_widgets_testkit::runtime_probe::RuntimeProbe::mount(
                    picker,
                    bounds().size,
                    openapp_style::Theme::light(),
                );
                { let __w606_frame_h = &mut (probe.harness_mut()); let __w606_frame_count: u64 = 2; let _ = __w606_frame_h.now(); for _ in 0..__w606_frame_count { let _ = __w606_frame_h.tick(); } };
                let _ = probe.harness_mut().click_at(Point::new(20.0, ROW_H + ROW_H / 2.0));
                { let __w606_frame_h = &mut (probe.harness_mut()); let __w606_frame_count: u64 = 2; let _ = __w606_frame_h.now(); for _ in 0..__w606_frame_count { let _ = __w606_frame_h.tick(); } };
                let root_id = probe.root_id();
                let cached = |path: &PathBuf| {
                    probe.with_widget::<InlineFilePicker, _>(root_id, |p| p.children_cache_contains_for_test(path))
                };

                let root_cached_before = cached(&root);
                let sub_cached_before = cached(&sub);
                // w5-119 — PRECONDITION: the click expanded the subdirectory, so
                // it is cached before the event; without it the subdirectory
                // arm below checks nothing (measured: never cached since w6-05a).
                prop_assert!(
                    root_cached_before && sub_cached_before,
                    "precondition: the root and the clicked subdirectory are cached before the event; root={root_cached_before} sub={sub_cached_before}"
                );

                // Build an arbitrary event path under the tempdir.
                let mut ev_path = root.clone();
                for c in &comps {
                    ev_path.push(c);
                }
                let event = if as_dir_event {
                    FsEvent::Modified(ev_path.clone())
                } else {
                    FsEvent::Removed(ev_path.clone())
                };
                let _ = probe.with_widget::<InlineFilePicker, _>(root_id, |p| p.trigger_watch_event_for_test(event));
                SignalRuntime::flush();

                let root_cached_after = cached(&root);
                let sub_cached_after = cached(&sub);

                // Count how many of the two known dirs were evicted.
                let root_evicted = root_cached_before && !root_cached_after;
                let sub_evicted = sub_cached_before && !sub_cached_after;
                let evicted = (root_evicted as u8) + (sub_evicted as u8);
                prop_assert!(
                    evicted <= 1,
                    "evict_dir_for_path must evict AT MOST one directory; root_evicted={root_evicted} sub_evicted={sub_evicted}"
                );

                // If exactly one was evicted, it must be the event path itself or
                // its parent (normalized via the tempdir join above).
                if root_evicted {
                    prop_assert!(
                        ev_path.as_path() == root.as_path() || ev_path.parent() == Some(root.as_path()),
                        "root evicted but the event path {ev_path:?} is neither root nor a direct child of root"
                    );
                }
                if sub_evicted {
                    prop_assert!(
                        ev_path.as_path() == sub.as_path() || ev_path.parent() == Some(sub.as_path()),
                        "subdir evicted but the event path {ev_path:?} is neither subdir nor a direct child of subdir"
                    );
                }
                Ok(())
            })
        })?;
    }

    /// #4/#17 INVARIANT (children() id-stability + idempotence): re-listing an
    /// UNCHANGED directory K times (via evict + re-list) returns an identical
    /// rendered child-row count every time, and the model's node count does NOT
    /// accumulate duplicate same-path generations.
    #[test]
    fn prop_children_relist_is_idempotent(
        cycles in 1usize..6,
    ) {
        on_main(move || {
            let scope = SignalScope::new();
            scope.run(|| {
                let tmp = tempfile::tempdir().expect("tempdir");
                let root: PathBuf = tmp.path().to_path_buf();
                std::fs::write(root.join(FILE_A), b"a").expect("a");
                std::fs::write(root.join(FILE_B), b"b").expect("b");
                std::fs::create_dir(root.join(SUBDIR)).expect("subdir");

                let picker = openapp_widgets_testkit::strip_fixture::MountedStrip::new(inline_file_picker(root.clone())
                    .with_file_system(MockFileSystemService::new())
                    .live_watch(true));

                let first = list_and_count_children(&picker);
                let baseline_nodes = picker.inspect(|p| p.nodes_len_for_test());
                for _ in 0..cycles {
                    let _ = picker.inspect(|p| p.trigger_watch_event_for_test(FsEvent::Modified(root.clone())));
                    SignalRuntime::flush();
                    let n = list_and_count_children(&picker);
                    prop_assert_eq!(n, first, "re-list must be idempotent in row count");
                }
                let final_nodes = picker.inspect(|p| p.nodes_len_for_test());
                prop_assert!(
                    final_nodes <= baseline_nodes + INITIAL_ENTRY_COUNT,
                    "re-listing an unchanged set must not accumulate duplicate same-path nodes; baseline {baseline_nodes} final {final_nodes} cycles {cycles}"
                );
                Ok(())
            })
        })?;
    }
}
