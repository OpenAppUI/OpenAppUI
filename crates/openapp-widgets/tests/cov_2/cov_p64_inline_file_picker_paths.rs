//! Coverage witnesses — `phase6.4-airtight` Wave 3, the `InlineFilePicker`
//! (`crates/openapp-widgets/src/inline_file_picker.rs`) PATHS the behavioral
//! `behav_p64_inline_file_picker_*` floors do not already pin.
//!
//! Each test here exercises a real branch of the PRODUCTION
//! `Renderable`/`Widget`/`children()` surface (driven through the shipped
//! `FileSystemService`, the model's REAL shared maps, and `Signal::peek()` /
//! committed paint ops) — never a source string. Each is band-aid-immune:
//! the listed AP#18 revert in each test's doc comment re-REDs it.
//!
//! # The regions newly covered (gaps in the existing p64 witnesses)
//!
//!   * `children()` read_dir **Err** result — a non-existent directory makes
//!     the shipped `read_dir_std` return `Err`, so `children()` hits its
//!     `.unwrap_or_default()` graceful-empty arm: ZERO child rows, NO panic,
//!     and the spy STILL records the queried path (the push happens before the
//!     read, so an error still proves the picker drove the service).
//!   * a consumer `.filter(pred)` predicate HIDING entries — the filter arm in
//!     `children()` (`if !filter(&entry.path) { continue; }`) drops the
//!     non-matching rows, so only the surviving entries paint.
//!   * `.show_hidden(true)` vs the default `false` — the dotfile-gating arm
//!     (`if !show_hidden && name.starts_with('.') { continue; }`): a `.hidden`
//!     entry is skipped by default and listed when `show_hidden(true)`.
//!   * a builder REBUILD (`with_file_system` / `show_hidden` / `filter`)
//!     PRESERVING the bound `selected` Signal — the `rebuild` path threads
//!     `selected: Some(self.selected)` into `build`, so a selection written
//!     before a `.filter(..)` rebuild survives onto the rebuilt picker (the
//!     SAME `Signal<PathBuf>` slot).
//!   * the live_watch `FsEvent::Renamed { from, to }` arm of the subscribed
//!     `effect()` — a rename event evicts the affected directory's children
//!     cache (the `Renamed` match arm + its `evict_dir_for_path` on `to`).
//!   * selecting a DIRECTORY row (not a file row) — the selection bridge
//!     commits a directory entry's `PathBuf` into `selected` just as it does a
//!     file's (the bridge resolves `NodeId → PathBuf` regardless of `is_dir`).
//!
//! DO NOT delete, #[ignore], or weaken. Registry:
//! docs/build/phase6.4-ProAppStructural/INDEX.md.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::path::PathBuf;

use openapp_geo::{Point, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform_services::{FsEvent, MockFileSystemService};
use openapp_signals::{SignalRuntime, SignalScope};
use openapp_widgets::{inline_file_picker, InlineFilePicker};

use common::{on_main, MockPainter};

// ── Picker geometry the witnesses paint / click into ────────────────────────
const ROW_H: f32 = 22.0; // `tree::DEFAULT_ROW_HEIGHT`
const VIEW_W: f32 = 320.0;
const VIEW_H: f32 = 600.0;

fn bounds() -> Rect {
    Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: VIEW_W,
            height: VIEW_H,
        },
    }
}

const FILE_A: &str = "a.txt";
const FILE_B: &str = "b.txt";
const SUBDIR: &str = "subdir";

/// Count child-row label paragraphs (one per listed entry) — paragraphs whose
/// `origin.x` is strictly greater than the root row's label x. Mirrors the
/// `behav_p64_inline_file_picker_*` idiom.
fn child_label_paragraphs(mock: &MockPainter, root_label_x: f32) -> usize {
    let eps = 1.0_f32;
    mock.calls
        .iter()
        .filter_map(|c| c.paragraph_origin())
        .filter(|origin| origin.x > root_label_x + eps)
        .count()
}

/// The x of the LEFT-most label paragraph — the root row's label x. The
/// child-band threshold, read back from the op stream so the witness does not
/// hard-code the picker's indent.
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
    match leftmost_paragraph_x(&mock) {
        // The root row's own label is the shallowest paragraph; children are
        // strictly deeper. When the directory lists ZERO children, the root row
        // is still painted, so `leftmost` is the root label x and the child
        // count is 0.
        Some(root_label_x) => child_label_paragraphs(&mock, root_label_x),
        // No paragraph at all => not even the root painted (should not happen
        // for an expanded picker); treat as zero children.
        None => 0,
    }
}

// ─────────────────────────────────────────────────────────────────────────
// read_dir Err result — a non-existent directory: the shipped read_dir
// returns Err, `children()` hits `.unwrap_or_default()` → graceful EMPTY
// (no panic), and the spy STILL records the queried path.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn p64_cov_read_dir_err_lists_empty_without_panic_but_spies_the_call() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // A path that does NOT exist on disk — `std::fs::read_dir` (the
            // shipped `read_dir_std` body the mock runs) returns `Err` for it.
            let tmp = tempfile::tempdir().expect("tempdir");
            let missing: PathBuf = tmp.path().join("does-not-exist-dir");
            assert!(
                !missing.exists(),
                "fixture sanity: the chosen root must NOT exist on disk"
            );

            let picker = openapp_widgets_testkit::strip_fixture::MountedStrip::new(
                inline_file_picker(missing.clone()).with_file_system(MockFileSystemService::new()),
            );

            // Expanding + painting must NOT panic even though `read_dir` errs;
            // the `.unwrap_or_default()` arm yields an empty child Vec.
            let child_rows = list_and_count_children(&picker);
            assert_eq!(
                child_rows, 0,
                "P64 COV read_dir-Err: a non-existent root must list ZERO child \
                 rows (the `children()` `.unwrap_or_default()` graceful-empty arm \
                 on a `read_dir` Err). Got {child_rows}."
            );

            // The push into the spy happens BEFORE the (failing) read, so an Err
            // still proves the picker drove the SHIPPED service for the bad path
            // — NOT raw std::fs, and NOT a silent skip of the query.
            let queried = picker.inspect(|p| p.file_system_calls_for_test());
            assert!(
                queried.iter().any(|p| p == &missing),
                "P64 COV read_dir-Err: even when `read_dir` returns Err, the \
                 picker must have DRIVEN the injected service for the queried \
                 path {missing:?} (the spy records the path before the read). Spy \
                 = {queried:?}."
            );
        });
    });
    // AP#18 revert: drop the `.unwrap_or_default()` (let the `?`/`expect`
    // propagate) → expanding the non-existent root PANICS → the test aborts (no
    // green). Drop the pre-read spy push → the spy is empty → the spy assertion
    // re-REDs.
}

// ─────────────────────────────────────────────────────────────────────────
// A consumer `.filter(pred)` predicate HIDING entries — only the surviving
// entries paint a row.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn p64_cov_filter_predicate_hides_non_matching_entries() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let tmp = tempfile::tempdir().expect("tempdir");
            let root: PathBuf = tmp.path().to_path_buf();
            std::fs::write(root.join(FILE_A), b"alpha").expect("write a.txt");
            std::fs::write(root.join(FILE_B), b"beta").expect("write b.txt");
            std::fs::create_dir(root.join(SUBDIR)).expect("create subdir");

            // Filter: keep ONLY entries whose file name ends in `.txt`. That is
            // {a.txt, b.txt} = 2 entries; `subdir` is hidden by the predicate.
            let picker = openapp_widgets_testkit::strip_fixture::MountedStrip::new(
                inline_file_picker(root.clone())
                    .with_file_system(MockFileSystemService::new())
                    .filter(|p| {
                        p.file_name()
                            .and_then(|n| n.to_str())
                            .map(|n| n.ends_with(".txt"))
                            .unwrap_or(false)
                    }),
            );

            let child_rows = list_and_count_children(&picker);
            assert_eq!(
                child_rows, 2,
                "P64 COV filter: with a `.txt`-only filter over {{a.txt, b.txt, \
                 subdir}}, the picker must paint EXACTLY 2 child rows (subdir is \
                 hidden by the predicate). Got {child_rows} — the filter arm in \
                 `children()` is not dropping non-matching entries."
            );
        });
    });
    // AP#18 revert: remove the `if !filter(&entry.path) { continue; }` arm in
    // `children()` → all 3 entries list → 3 rows → re-RED.
}

#[test]
fn p64_cov_filter_keeping_nothing_lists_empty() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let tmp = tempfile::tempdir().expect("tempdir");
            let root: PathBuf = tmp.path().to_path_buf();
            std::fs::write(root.join(FILE_A), b"alpha").expect("write a.txt");
            std::fs::write(root.join(FILE_B), b"beta").expect("write b.txt");

            // A predicate that rejects EVERY entry → zero rows (the filter arm
            // `continue`s on every entry).
            let picker = openapp_widgets_testkit::strip_fixture::MountedStrip::new(
                inline_file_picker(root.clone())
                    .with_file_system(MockFileSystemService::new())
                    .filter(|_p| false),
            );

            let child_rows = list_and_count_children(&picker);
            assert_eq!(
                child_rows, 0,
                "P64 COV filter-all-rejected: a `|_| false` filter must hide \
                 every entry — ZERO child rows. Got {child_rows}."
            );
            // The picker still drove the service (the listing ran; the filter
            // dropped the rows AFTER read_dir).
            assert!(
                picker
                    .inspect(|p| p.file_system_calls_for_test())
                    .iter()
                    .any(|p| p == &root),
                "P64 COV filter-all-rejected: the service must still have been \
                 driven (the filter rejects post-read, it does not skip the read)."
            );
        });
    });
    // AP#18 revert: a filter that always passes (`|_| true`) baked in instead of
    // the supplied predicate → 2 rows → re-RED.
}

// ─────────────────────────────────────────────────────────────────────────
// `.show_hidden(true)` vs the default `false` — the dotfile-gating arm.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn p64_cov_show_hidden_default_skips_dotfiles_and_true_lists_them() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let tmp = tempfile::tempdir().expect("tempdir");
            let root: PathBuf = tmp.path().to_path_buf();
            std::fs::write(root.join(FILE_A), b"alpha").expect("write a.txt");
            std::fs::write(root.join(".hidden"), b"secret").expect("write .hidden");

            // (1) Default (show_hidden = false): the `.hidden` dotfile is skipped
            // → exactly 1 visible entry (a.txt).
            let default_picker = openapp_widgets_testkit::strip_fixture::MountedStrip::new(
                inline_file_picker(root.clone()).with_file_system(MockFileSystemService::new()),
            );
            let default_rows = list_and_count_children(&default_picker);
            assert_eq!(
                default_rows, 1,
                "P64 COV show_hidden default: the default picker must SKIP the \
                 `.hidden` dotfile (the `if !show_hidden && name.starts_with('.')` \
                 arm), listing only a.txt = 1 row. Got {default_rows}."
            );

            // (2) show_hidden(true): the dotfile is now listed → 2 entries.
            let shown_picker = openapp_widgets_testkit::strip_fixture::MountedStrip::new(
                inline_file_picker(root.clone())
                    .with_file_system(MockFileSystemService::new())
                    .show_hidden(true),
            );
            let shown_rows = list_and_count_children(&shown_picker);
            assert_eq!(
                shown_rows, 2,
                "P64 COV show_hidden(true): with the flag set, the `.hidden` \
                 dotfile must be LISTED — 2 rows (a.txt + .hidden). Got \
                 {shown_rows} — the show_hidden flag did not reach `children()`'s \
                 dotfile gate (the rebuild dropped it)."
            );
        });
    });
    // AP#18 revert: drop the `!self.show_hidden && ...` guard → the default
    // lists the dotfile too → default_rows == 2 → re-RED. Drop the show_hidden
    // flag from the rebuild → shown_rows stays 1 → re-RED.
}

// ─────────────────────────────────────────────────────────────────────────
// A builder REBUILD (`.filter(..)`) PRESERVES the bound `selected` Signal —
// a selection written before the rebuild survives onto the rebuilt picker
// (the SAME Signal<PathBuf> slot, threaded through `rebuild`).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn p64_cov_builder_rebuild_preserves_bound_selected_signal() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let tmp = tempfile::tempdir().expect("tempdir");
            let root: PathBuf = tmp.path().to_path_buf();
            std::fs::write(root.join(FILE_A), b"alpha").expect("write a.txt");
            std::fs::write(root.join(FILE_B), b"beta").expect("write b.txt");

            let picker: InlineFilePicker =
                inline_file_picker(root.clone()).with_file_system(MockFileSystemService::new());
            picker.expand_root();

            // Hold the SAME signal handle the picker exposes; it is `Copy`, so a
            // value written through the picker is observable on this clone.
            let selected_signal = picker.selection_signal().clone();

            // Card `w6-05a` re-point (SETUP): the selection is SEEDED on a real
            // entry. A click's row is the runtime's item host's, and the
            // rebuild below consumes the picker (it cannot be mounted). The subject is the rebuild threading the SAME
            // bound `selected` slot, not the click.
            picker.set_selection_for_test(root.join(FILE_A));
            let selected_before: PathBuf = selected_signal.peek();
            assert!(
                selected_before.starts_with(&root) && selected_before != root,
                "P64 COV rebuild-preserve harness: the click must have committed a \
                 real entry path under {root:?} to `selected`; got \
                 {selected_before:?}."
            );

            // Now consume the picker into a `.filter(..)` REBUILD. The rebuild
            // mints a fresh inner model + Tree but threads the SAME `selected`
            // Signal (`selected: Some(self.selected)`), so the value written
            // above SURVIVES onto the rebuilt picker.
            let rebuilt: InlineFilePicker = picker.filter(|_p| true);

            let preserved: PathBuf = rebuilt.selection_signal().clone().peek();
            assert_eq!(
                preserved, selected_before,
                "P64 COV rebuild-preserve: a `.filter(..)` rebuild must PRESERVE \
                 the bound `selected` Signal — the path selected before the \
                 rebuild ({selected_before:?}) must still read back on the rebuilt \
                 picker. Got {preserved:?} — the rebuild minted a fresh empty \
                 signal instead of threading `Some(self.selected)`."
            );
            // And it is the SAME signal slot the externally-held handle points to
            // (the rebuild did not swap the slot out from under the consumer).
            assert_eq!(
                selected_signal.peek(),
                preserved,
                "P64 COV rebuild-preserve: the externally-held selected_signal() \
                 handle must observe the SAME value after the rebuild (the rebuild \
                 preserved the slot, not just a copy of the value)."
            );
        });
    });
    // AP#18 revert: change `rebuild` to mint a fresh signal (drop the
    // `selected: Some(self.selected)` thread, pass `None`) → the rebuilt picker
    // reads an empty PathBuf → re-RED.
}

// ─────────────────────────────────────────────────────────────────────────
// The live_watch `FsEvent::Renamed { from, to }` arm — a rename event evicts
// the affected directory's children cache (the `Renamed` match arm +
// `evict_dir_for_path(to)`).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn p64_cov_live_watch_renamed_event_evicts_affected_dir_cache() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let tmp = tempfile::tempdir().expect("tempdir");
            let root: PathBuf = tmp.path().to_path_buf();
            std::fs::write(root.join(FILE_A), b"alpha").expect("write a.txt");
            std::fs::write(root.join(FILE_B), b"beta").expect("write b.txt");

            let picker = openapp_widgets_testkit::strip_fixture::MountedStrip::new(
                inline_file_picker(root.clone())
                    .with_file_system(MockFileSystemService::new())
                    .live_watch(true),
            );

            // List + cache the root (arms the watch).
            let _ = list_and_count_children(&picker);
            assert!(
                picker.inspect(|p| p.children_cache_contains_for_test(&root)),
                "P64 COV renamed harness: after listing, the root must be cached."
            );

            // Perform a real rename on disk: a.txt → c.txt (both under root). The
            // affected directory is `root` (the parent of `to`). Drive the
            // `Renamed` event through the picker's own armed-watch signal — the
            // test seam resolves the watch from `to`'s parent (= root), so the
            // subscribed effect's `Renamed` match arm runs `evict_dir_for_path`.
            let to = root.join("c.txt");
            std::fs::rename(root.join(FILE_A), &to).expect("rename a.txt -> c.txt");
            let fired = picker.inspect(|p| {
                p.trigger_watch_event_for_test(FsEvent::Renamed {
                    from: root.join(FILE_A),
                    to: to.clone(),
                })
            });
            assert!(
                fired,
                "P64 COV renamed: live_watch(true) must arm a watch on the listed \
                 root so a Renamed event whose `to` is under root finds the armed \
                 signal. `false` => no watch armed."
            );
            SignalRuntime::flush();

            // Anti-cheat: the `Renamed` arm must have EVICTED the root's cache
            // (the genuine evict, not a coincidental re-render).
            assert!(
                !picker.inspect(|p| p.children_cache_contains_for_test(&root)),
                "P64 COV renamed (the `FsEvent::Renamed` match arm): after a \
                 rename within root + flush, the root's children_cache must be \
                 EVICTED. Still cached => the Renamed arm did not run \
                 `evict_dir_for_path` on the rename target's directory."
            );

            // The re-list reflects the rename: still 2 entries (b.txt + c.txt),
            // a.txt gone, c.txt present — and a fresh read_dir ran.
            let after_rows = list_and_count_children(&picker);
            assert_eq!(
                after_rows, 2,
                "P64 COV renamed: after the rename + evict + re-list, the picker \
                 must paint 2 rows (b.txt + the renamed c.txt). Got {after_rows}."
            );
        });
    });
    // AP#18 revert: collapse the `FsEvent::Renamed {..}` arm into the `_ => {}`
    // no-op (no evict) → the cache survives → the anti-cheat assertion re-REDs.
}

// ─────────────────────────────────────────────────────────────────────────
// Selecting a DIRECTORY row (not a file row) — the selection bridge commits a
// directory entry's PathBuf into `selected`, exactly as it does a file's.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn p64_cov_selecting_a_directory_row_writes_its_path() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let tmp = tempfile::tempdir().expect("tempdir");
            let root: PathBuf = tmp.path().to_path_buf();
            // A SINGLE directory child so the only selectable child row is the
            // directory (row 1), independent of read_dir ordering.
            let sub: PathBuf = root.join(SUBDIR);
            std::fs::create_dir(&sub).expect("create subdir");

            let picker: InlineFilePicker =
                inline_file_picker(root.clone()).with_file_system(MockFileSystemService::new());
            picker.expand_root();

            // Click row 1 (the only child = the subdirectory) in the LABEL band
            // (right of the disclosure triangle) so it is a row-SELECT, not a
            // disclosure-toggle. The bridge must resolve this directory NodeId to
            // its PathBuf and commit it to `selected`. Card `w6-05a` re-point
            // (SUBJECT): the picker is mounted as the window's root in the
            // production runtime and the click is the harness's.
            let selection = picker.selection_signal().clone();
            let mut probe = openapp_widgets_testkit::runtime_probe::RuntimeProbe::mount(
                picker,
                bounds().size,
                openapp_style::Theme::light(),
            );
            {
                let __w606_frame_h = &mut (probe.harness_mut());
                let __w606_frame_count: u64 = 2;
                let _ = __w606_frame_h.now();
                for _ in 0..__w606_frame_count {
                    let _ = __w606_frame_h.tick();
                }
            };
            let _ = probe
                .harness_mut()
                .click_at(Point::new(VIEW_W / 2.0, ROW_H + ROW_H / 2.0));

            let selected: PathBuf = selection.peek();
            assert_eq!(
                selected, sub,
                "P64 COV directory-row-select: clicking a DIRECTORY row must \
                 commit that directory's EXACT PathBuf ({sub:?}) to `selected` — \
                 the selection bridge resolves NodeId -> PathBuf regardless of \
                 `is_dir`. Got {selected:?} (empty / wrong => the bridge skips \
                 directory rows or wrote the wrong path)."
            );
        });
    });
    // AP#18 revert: gate the `selected` write on `is_dir == false` (file-only)
    // → a directory click leaves `selected` empty → re-RED.
}
