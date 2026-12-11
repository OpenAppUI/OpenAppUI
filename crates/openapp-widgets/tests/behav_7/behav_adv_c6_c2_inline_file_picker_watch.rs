//! ADVERSARIAL CONFORMANCE — Card **I** (`InlineFilePicker` live-watch adversity).
//!
//! Conditions **C2** (model mutated DURING a live interaction) + **C6**
//! (async/watch completion delivered AFTER the consumer is torn down).
//!
//! The `.live_watch(true)` picker subscribes each listed directory to
//! [`FileSystemService::watch`] and, on an [`FsEvent`], evicts that directory's
//! children cache + repaints (WIDGETS.md §45; `p64-13`). The steady-state
//! evict/re-list path is already pinned GREEN by
//! `behav_p64_inline_file_picker_live_watch.rs`. This card drives the two
//! ADVERSARIAL axes that witness left open:
//!
//!   * **C2** — the watcher removes / renames the node the user has SELECTED
//!     while it is selected. What happens to the caller-owned
//!     `selected: Signal<PathBuf>`, the on-select callback, the rendered rows,
//!     and the model's node map?
//!   * **C6** — an [`FsEvent`] is delivered AFTER the picker (the widget) has
//!     been dropped. Does the disposed watch effect stay severed (fail-clean),
//!     or does a zombie reaction fire against torn-down state?
//!
//! # Oracle
//!
//! WIDGETS.md §45 documents the picker's surface (`Tree<FsPickerModel>` over the
//! shipped `FileSystemService::read_dir` + a `selected: Signal<PathBuf>` bridge +
//! `.live_watch()`) but does **NOT** document selection reconciliation under a
//! live-watch removal, nor the teardown-race contract. Those axes are
//! **NO_SPEC**: each asserts the most defensible coherent behavior and stands as
//! a doctrine PROPOSAL — UNLESS the observed behavior diverges from the doc's own
//! stated live-watch MECHANISM, in which case the cell is RED_CODE (kept red).
//!
//! The `.live_watch()` rustdoc (inline_file_picker.rs) states: "when an FsEvent
//! arrives for a watched directory the picker **evicts that directory's children
//! cache** (so the next listing re-`read_dir`s the live disk) ... so ... a
//! deleted/created file is reflected without a manual re-expand." A file is
//! listed by its PARENT directory (the watched one), so a deletion of a listed
//! entry must evict the PARENT's cache and drop the entry's row. This is the
//! contract cell 2 tests against.
//!
//! ## Proposed doctrine — C2 (selected node removed/renamed by the watcher)
//!
//! Selection is a **caller-owned** `Signal<PathBuf>` (the RadioGroup idiom, §44).
//! A filesystem event is NOT a user selection change, so:
//!
//!   1. The public `selected` Signal is NEVER spuriously mutated by an
//!      `FsEvent` — it retains the last-committed path (the consumer, reading
//!      `selected`, decides what to do when that file vanishes). `on_select`
//!      does NOT re-fire.
//!   2. The VISIBLE tree still reconciles to the live disk: the removed row
//!      disappears / the renamed entry lists under its new name, and the removed
//!      node's id is purged from the model (`has_node_for_test(old) == false`) —
//!      so the selection HIGHLIGHT clears with no stale-id lookup panic.
//!
//! ## Proposed doctrine — C6 (event after widget teardown)
//!
//! The `.live_watch()` refresh runs in the picker's own subscribed `effect()`,
//! whose `EffectHandle` disposes on drop (the zombie-widget family oracle:
//! teardown SEVERS the reaction). After the picker is dropped, delivering an
//! `FsEvent` on the same watch signal must produce ZERO reaction — band-aid-
//! immune observable: a retained selection-status signal changes while the
//! picker is alive and must stop reacting after teardown.
//!
//! # Band-aid-immune observables (no-crash is NOT the oracle)
//!
//!   * rendered child-row label `DrawParagraph` count off the production paint
//!     walk (the removed/renamed row is really gone);
//!   * `selected_signal().get()` — the caller-owned `PathBuf` (retained, exact);
//!   * an `on_select` fire COUNTER (`Rc<Cell<usize>>`) — no spurious re-fire;
//!   * `has_node_for_test(path)` — `true`/`false` proves node presence/purge in
//!     the REAL model node map (__test-support accessor);
//!   * retained selection status — the live-vs-dropped effect contrast
//!     (the C6 fail-clean observable).
//!
//! DO NOT delete, #[ignore], or weaken the assertions. Card I, adversarial
//! conformance campaign.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use openapp_geo::space::Point;
use openapp_geo::Size;
use openapp_style::Theme;
use openapp_widgets_testkit::runtime_probe::RuntimeProbe;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;

use openapp_platform_services::{FileSystemService, FsEvent, MockFileSystemService};
use openapp_signals::{SignalRuntime, SignalScope};
use openapp_widgets::{inline_file_picker, InlineFilePicker};

use common::{on_main, MockPainter};

// ── Picker geometry (mirrors behav_p64_inline_file_picker_live_watch.rs) ─────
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

/// Count the label `DrawParagraph` ops the picker paints at the CHILD indent
/// band — paragraphs whose `origin.x` is strictly greater than the root row's
/// label x (children are indented one level deeper than the root). Isolates the
/// per-entry child rows from the root row's own label + disclosure glyphs.
fn child_label_paragraphs(mock: &MockPainter, root_label_x: f32) -> usize {
    let eps = 1.0_f32;
    mock.calls
        .iter()
        .filter_map(|c| c.paragraph_origin())
        .filter(|origin| origin.x > root_label_x + eps)
        .count()
}

/// The x of the LEFT-most label paragraph — the root row's label x. The
/// child-band threshold, read back from the op stream so nothing hard-codes the
/// picker's indent.
fn leftmost_paragraph_x(mock: &MockPainter) -> Option<f32> {
    mock.calls
        .iter()
        .filter_map(|c| c.paragraph_origin())
        .map(|origin| origin.x)
        .fold(None, |acc, x| Some(acc.map_or(x, |a: f32| a.min(x))))
}

/// Expand the picker's root, paint one frame into a fresh `MockPainter`, and
/// return the count of child-row label paragraphs (one per listed entry). Also
/// re-drives `children()` so an evicted cache re-`read_dir`s the live disk.
fn list_and_count_children(picker: &mut Mounted) -> usize {
    picker.picker(|p| p.expand_root());
    picker.probe.harness_mut().tick_until_idle();
    let mut mock = MockPainter::new();
    openapp_widgets_testkit::paint_frame_into(picker.probe.harness_mut(), &mut mock);
    let root_label_x = leftmost_paragraph_x(&mock).expect(
        "harness sanity: the expanded picker must paint at least the root row's \
         own label as a DrawParagraph op",
    );
    child_label_paragraphs(&mock, root_label_x)
}

/// Card `w6-05a` — the picker mounted as the window's root in the production
/// runtime: its inner Tree is an arena child with its item host, so a click's
/// row is the runtime's (the detached, pre-drain picker's delegation to its
/// detached inner Tree resolves no row). The C2 cells drive it through here.
struct Mounted {
    probe: RuntimeProbe,
}

impl Mounted {
    fn new(picker: InlineFilePicker) -> Self {
        picker.expand_root();
        let mut probe = RuntimeProbe::mount(picker, bounds().size, Theme::light());
        {
            let __w606_frame_h = &mut (probe.harness_mut());
            let __w606_frame_count: u64 = 2;
            let _ = __w606_frame_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_frame_h.tick();
            }
        };
        Self { probe }
    }

    /// The mounted picker's hooks.
    fn picker<R>(&self, f: impl FnOnce(&InlineFilePicker) -> R) -> R {
        self.probe.with_widget(self.probe.root_id(), f)
    }

    /// Re-expand the root (an evicted cache re-`read_dir`s the live disk) and
    /// count the listed entries: the inner Tree's published rows at nesting
    /// level 2 (the root is level 1).
    fn children(&mut self) -> usize {
        self.picker(|p| p.expand_root());
        {
            let __w606_frame_h = &mut (self.probe.harness_mut());
            let __w606_frame_count: u64 = 2;
            let _ = __w606_frame_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_frame_h.tick();
            }
        };
        let tree = self
            .probe
            .find("Tree")
            .expect("the picker's inner Tree is mounted");
        let rt = self
            .probe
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
            .filter(|item| item.node.state.level == Some(2))
            .count()
    }

    /// Click the first child row (row 1) at the row-label centre (not the
    /// left-edge disclosure triangle, so a directory row SELECTS rather than
    /// toggling) and return the `PathBuf` the picker committed to `selected`.
    /// Card `w6-05a` re-point (SETUP): Was `InlineFilePicker::handle(MouseDown)`
    /// on the detached picker; Is the harness's click through the runtime.
    fn select_row1(&mut self) -> PathBuf {
        let row1_y = ROW_H + ROW_H / 2.0; // mid-band of row 1 (the first child)
        let _ = self
            .probe
            .harness_mut()
            .click_at(Point::new(VIEW_W / 2.0, row1_y));
        self.picker(|p| p.selection_signal().clone().get())
    }
}

/// A live-watch picker over the shipped `MockFileSystemService`, with an
/// `on_select` fire counter wired in. Returns `(picker, counter)`.
fn live_watch_picker(root: &Path) -> (InlineFilePicker, Rc<Cell<usize>>) {
    let counter = Rc::new(Cell::new(0usize));
    let c = Rc::clone(&counter);
    let picker = inline_file_picker(root.to_path_buf())
        .with_file_system(MockFileSystemService::new())
        .live_watch(true);
    // Owner ruling #1: the selection is STATE (`selected_signal`); count its
    // writes with an effect (registration run skipped).
    {
        let sel = picker.selection_signal().clone();
        let first = std::cell::Cell::new(true);
        openapp_signals::effect(move || {
            let _ = sel.get();
            if first.replace(false) {
                return;
            }
            c.set(c.get() + 1);
        });
    }
    (picker, counter)
}

// ═════════════════════════════════════════════════════════════════════════════
// Cell 1 — C2: the watcher REMOVES the selected FILE (documented happy path).
// Deterministic layout: two FILES, so whichever lands at row 1 is a file and
// the eviction path is identical regardless of read_dir order.  Verdict: GREEN.
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn c2_watcher_removes_selected_file_reconciles_tree_and_retains_selection() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let tmp = tempfile::tempdir().expect("tempdir");
            let root = tmp.path().to_path_buf();
            std::fs::write(root.join("a.txt"), b"a").expect("write a");
            std::fs::write(root.join("b.txt"), b"b").expect("write b");

            let (picker, on_select_count) = live_watch_picker(&root);
            let mut m = Mounted::new(picker);

            assert_eq!(m.children(), 2, "baseline: 2 files listed.");

            let selected = m.select_row1();
            assert!(
                selected.starts_with(&root) && selected != root && !selected.is_dir(),
                "harness sanity: row 1 is one of the two files (got {selected:?})."
            );
            openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
            assert_eq!(
                on_select_count.get(),
                1,
                "harness sanity: one on_select fire."
            );
            assert!(m.picker(|p| p.has_node_for_test(&selected)));

            // ── ADVERSITY: the watcher removes the SELECTED file, mid-selection ──
            std::fs::remove_file(&selected).expect("remove selected file");
            assert!(
                m.picker(|p| p.trigger_watch_event_for_test(FsEvent::Removed(selected.clone()))),
                "harness sanity: the Removed event reaches the picker's effect."
            );
            SignalRuntime::flush();

            let after = m.children();

            // Doctrine (1): the visible tree reconciled — the removed row is gone.
            assert_eq!(
                after, 1,
                "C2 doctrine: after the watcher removes the selected file, the picker \
                 re-`read_dir`s and paints EXACTLY 1 child row (the removed file's row \
                 is gone). Got {after}."
            );
            assert!(
                !m.picker(|p| p.has_node_for_test(&selected)),
                "C2 doctrine: the removed file's node id is PURGED from the model."
            );

            // Doctrine (2): the caller-owned selection is retained, no re-fire.
            assert_eq!(
                m.picker(|p| p.selection_signal().clone().get()),
                selected,
                "C2 doctrine: the caller-owned `selected` retains the last-committed \
                 path — a filesystem event does not rewrite the consumer's selection."
            );
            assert_eq!(
                on_select_count.get(),
                1,
                "C2 doctrine: the removal must NOT re-fire on_select (not a user \
                 selection change). Got {}.",
                on_select_count.get()
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════════
// Cell 2 — C2: the watcher REMOVES the selected DIRECTORY (the divergence).
// Deterministic layout: a single subdirectory, so row 1 is unambiguously the
// folder. Per the `.live_watch()` doc ("evicts that [watched] directory's cache
// ... a deletion is reflected"), removing the folder must drop its row → 0 rows.
//
// OBSERVED: the folder's row PERSISTS (still 1 row). Root cause —
// `evict_dir_for_path` (inline_file_picker.rs:439) resolves the event path
// `root/folder` to the folder's OWN (unexpanded, empty) node cache and evicts
// THAT, never the PARENT `root` whose listing actually changed; the `Removed`
// arm should evict the parent for a listed-entry deletion. So the RED assertion
// below (0 rows / node purged) fails. Verdict: RED_CODE — kept red, NOT weakened.
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn c2_watcher_removes_selected_directory_must_drop_its_row_red_code() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let tmp = tempfile::tempdir().expect("tempdir");
            let root = tmp.path().to_path_buf();
            std::fs::create_dir(root.join("folder")).expect("create folder");
            let folder = root.join("folder");

            let (picker, on_select_count) = live_watch_picker(&root);
            let mut m = Mounted::new(picker);

            assert_eq!(m.children(), 1, "baseline: 1 folder listed.");

            let selected = m.select_row1();
            assert_eq!(
                selected, folder,
                "harness sanity: the sole child row is the folder; clicking its label \
                 SELECTS it (got {selected:?})."
            );
            openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
            assert_eq!(
                on_select_count.get(),
                1,
                "harness sanity: one on_select fire."
            );

            // ── ADVERSITY: the watcher removes the SELECTED directory ───────────
            std::fs::remove_dir(&folder).expect("remove folder");
            assert!(
                m.picker(|p| p.trigger_watch_event_for_test(FsEvent::Removed(folder.clone()))),
                "harness sanity: the Removed(folder) event reaches the picker's effect \
                 (its parent `root` is watched)."
            );
            SignalRuntime::flush();

            let after = m.children();

            // The caller-owned selection stays retained regardless (coherent).
            assert_eq!(
                m.picker(|p| p.selection_signal().clone().get()),
                folder,
                "the caller-owned `selected` retains the folder path (unchanged by the \
                 fs event)."
            );

            // ── RED_CODE — the documented live-watch refresh must drop the row ──
            assert_eq!(
                after, 0,
                "C2 / live_watch CONTRACT (RED_CODE): the `.live_watch()` doc promises a \
                 deletion is reflected by evicting the WATCHED directory's cache. \
                 Removing the listed folder `root/folder` must evict `root`'s cache and \
                 re-`read_dir` to paint 0 child rows. OBSERVED {after} — the folder row \
                 PERSISTS. Root cause: evict_dir_for_path resolves the event path to the \
                 folder's OWN empty cache (inline_file_picker.rs:439-467) instead of the \
                 parent `root`; a listed-entry Removed must evict the PARENT."
            );
            assert!(
                !m.picker(|p| p.has_node_for_test(&folder)),
                "C2 / live_watch CONTRACT (RED_CODE): the removed folder's node id must be \
                 purged from the model after re-`read_dir`. It is not — the stale parent \
                 cache re-served the folder's row."
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════════
// Cell 3 — C2: the watcher RENAMES the selected node while it is selected.
// The Renamed{from,to} effect arm evicts the `to` path's parent (`root`), so the
// parent DOES re-list here (unlike the Removed case above): the new name lists,
// the old node purges, the caller-owned selection stays stale. Verdict: GREEN.
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn c2_watcher_renames_selected_node_lists_new_name_and_retains_stale_selection() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let tmp = tempfile::tempdir().expect("tempdir");
            let root = tmp.path().to_path_buf();
            std::fs::write(root.join("a.txt"), b"a").expect("write a");
            std::fs::write(root.join("b.txt"), b"b").expect("write b");

            let (picker, on_select_count) = live_watch_picker(&root);
            let mut m = Mounted::new(picker);
            assert_eq!(m.children(), 2, "baseline: 2 files listed.");

            let selected = m.select_row1();
            assert!(selected.starts_with(&root) && selected != root);
            openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
            assert_eq!(on_select_count.get(), 1);

            // ── ADVERSITY: the watcher renames the SELECTED node ────────────────
            let renamed = root.join("renamed_entry");
            std::fs::rename(&selected, &renamed).expect("rename selected entry");
            assert!(
                m.picker(|p| p.trigger_watch_event_for_test(FsEvent::Renamed {
                    from: selected.clone(),
                    to: renamed.clone(),
                }))
            );
            SignalRuntime::flush();

            let after = m.children();

            // Doctrine (1): the visible tree reconciled — a rename replaces the entry.
            assert_eq!(
                after, 2,
                "C2 doctrine: a rename replaces the entry — still 2 rows after \
                 re-`read_dir`. Got {after}."
            );
            assert!(
                !m.picker(|p| p.has_node_for_test(&selected)),
                "C2 doctrine: the renamed-away path is purged from the model."
            );
            assert!(
                m.picker(|p| p.has_node_for_test(&renamed)),
                "C2 doctrine: the new name is listed after re-`read_dir`."
            );

            // Doctrine (2): the caller-owned selection retains the stale path.
            assert_eq!(
                m.picker(|p| p.selection_signal().clone().get()),
                selected,
                "C2 doctrine: `selected` retains the pre-rename path; a rename does not \
                 silently rewrite the consumer's selection."
            );
            assert_eq!(
                on_select_count.get(),
                1,
                "C2 doctrine: no on_select re-fire."
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════════
// Cell 4 — C6: an FsEvent delivered AFTER the picker (widget) is torn down.
// Verdict: GREEN (teardown severs the effect; no zombie reaction).
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn c6_fs_event_after_picker_teardown_is_fail_clean_no_zombie_reaction() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let tmp = tempfile::tempdir().expect("tempdir");
            let root = tmp.path().to_path_buf();
            std::fs::write(root.join("a.txt"), b"a").expect("write a");
            std::fs::write(root.join("b.txt"), b"b").expect("write b");

            // Capture the watch's events Signal BEFORE moving the mock into the
            // picker. `MockFileSystemService::watch` returns an inert `FsWatch`
            // whose `events()` IS the mock's single inner signal — the SAME signal
            // the picker's internal `fs.watch(dir)` subscribes. This handle drives
            // that exact signal and outlives the picker (it lives in `scope`).
            let mock = MockFileSystemService::new();
            // w7-18a: `events()` is read-only; the watch's named test writer
            // drives the mock's one inner signal.
            let watch_sig = FileSystemService::watch(&mock, &root, false).expect("mock watch");

            let picker: InlineFilePicker = inline_file_picker(root.clone())
                .with_file_system(mock)
                .live_watch(true);
            let mut picker = Mounted::new(picker);

            assert_eq!(
                list_and_count_children(&mut picker),
                2,
                "baseline: 2 files listed."
            );
            assert!(
                picker.picker(|p| p.children_cache_contains_for_test(&root)),
                "harness sanity: the root's children were cached by the lazy populate."
            );

            // Retain a real effect output across teardown. Its value changes
            // while alive and must stop changing after the effect is disposed.
            let selected = root.join("b.txt");
            picker.picker(|p| p.set_selection_for_test(selected.clone()));
            let status = picker.picker(|p| p.selection_status_signal());
            std::fs::remove_file(&selected).expect("remove selected while alive");
            watch_sig.set_event_for_test(Some(FsEvent::Modified(root.join("b.txt"))));
            SignalRuntime::flush();
            assert!(
                !picker.picker(|p| p.children_cache_contains_for_test(&root)),
                "harness sanity: while alive, the effect evicts the watched dir's cache."
            );
            assert_eq!(status.peek(), openapp_widgets::SelectionStatus::Vanished);

            // A second live event proves the output can return to Valid.
            std::fs::write(&selected, b"b").expect("restore selected");
            watch_sig.set_event_for_test(Some(FsEvent::Created(selected.clone())));
            SignalRuntime::flush();
            assert_eq!(status.peek(), openapp_widgets::SelectionStatus::Valid);
            let _ = list_and_count_children(&mut picker);
            SignalRuntime::flush();

            // ── TEARDOWN: drop the picker. Its model + retained EffectHandle drop,
            //    disposing the subscribed watch effect. ──────────────────────────
            drop(picker);

            // ── ADVERSITY: deliver an FsEvent AFTER teardown on the same signal ─
            // Genuinely delete the selected file, so the later fresh-picker coherence check
            // reflects the live (post-deletion) directory.
            std::fs::remove_file(&selected).expect("delete selected post-teardown");
            watch_sig.set_event_for_test(Some(FsEvent::Removed(selected)));
            SignalRuntime::flush();

            // A zombie watch effect would now publish Vanished. Keeping Valid
            // proves disposal severed the reaction, independent of paint queues.
            assert_eq!(status.peek(), openapp_widgets::SelectionStatus::Valid);

            // The runtime stays coherent: a FRESH live picker over the same signal
            // still reacts (teardown severed only the dropped picker's effect).
            let (revived, _c) = live_watch_picker(&root);
            let mut revived = Mounted::new(revived);
            assert_eq!(
                list_and_count_children(&mut revived),
                1,
                "C6 coherence: after teardown + a real deletion of b.txt, a FRESH picker \
                 lists the live disk (1 entry) — the runtime is unharmed."
            );
        });
    });
}

/// A directory move changes both parents' listings, even when the moved
/// directory already has its own node in the picker's cache.
#[test]
fn c2_watcher_directory_move_reconciles_both_parent_listings() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let tmp = tempfile::tempdir().expect("tempdir");
            let source = tmp.path().join("source");
            let destination = tmp.path().join("destination");
            let before = source.join("moved-directory");
            let after = destination.join("moved-directory");
            std::fs::create_dir_all(&before).expect("create source subtree");
            std::fs::create_dir(&destination).expect("create destination");
            let (picker, _) = live_watch_picker(tmp.path());
            let mut mounted = Mounted::new(picker);

            // Expand each parent through the mounted Tree's real accessibility
            // route. Looking up names avoids depending on read_dir ordering.
            for name in ["source", "destination"] {
                let tree = mounted.probe.find("Tree").expect("mounted Tree");
                let harness = mounted.probe.harness_mut();
                let window = harness.window_id();
                let runtime = harness.app_mut().runtime_mut(window).expect("runtime");
                let items = runtime.arena().get(tree).unwrap()
                    .accessibility_items().expect("published rows");
                let key = items.items.iter()
                    .find(|item| item.node.name.as_deref() == Some(name))
                    .expect("parent directory is listed").key;
                let _ = runtime.publish_full_ax_tree().into_accesskit();
                let target = runtime.ax_state_for_test().ax_item_nodes()
                    .get(&(tree, key)).copied().expect("published parent item");
                openapp_widgets_testkit::queue_ax_request(runtime, accesskit::ActionRequest {
                    action: accesskit::Action::Expand,
                    target_tree: accesskit::TreeId::ROOT,
                    target_node: target,
                    data: None,
                });
                harness.tick_until_idle();
            }
            assert!(mounted.picker(|p| p.children_cache_contains_for_test(&source)));
            assert!(mounted.picker(|p| p.children_cache_contains_for_test(&destination)));
            assert!(mounted.picker(|p| p.has_node_for_test(&before)));
            assert!(!mounted.picker(|p| p.has_node_for_test(&after)));

            std::fs::rename(&before, &after).expect("move directory between parents");
            assert!(mounted.picker(|p| p.trigger_watch_event_for_test(FsEvent::Renamed {
                from: before.clone(),
                to: after.clone(),
            })));
            SignalRuntime::flush();
            mounted.probe.harness_mut().tick_until_idle();

            assert_eq!(
                mounted.picker(|p| (p.has_node_for_test(&before), p.has_node_for_test(&after))),
                (false, true),
                "the moved directory must disappear from the source listing and appear in the destination listing",
            );
            let tree = mounted.probe.find("Tree").expect("mounted Tree");
            let harness = mounted.probe.harness_mut();
            let runtime = harness.app().runtime(harness.window_id()).expect("runtime");
            let items = runtime.arena().get(tree).unwrap()
                .accessibility_items().expect("published rows after move");
            assert_eq!(items.items.iter().filter(|item|
                item.node.name.as_deref() == Some("moved-directory")
            ).count(), 1, "the visible tree must contain exactly one moved-directory row");
        });
    });
}
