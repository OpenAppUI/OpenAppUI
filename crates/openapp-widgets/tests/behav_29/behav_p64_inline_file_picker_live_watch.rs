//! GREEN behavioral acceptance witness — Phase 6.4 card **p64-13**
//! (`InlineFilePicker::live_watch()`: fs-watch → invalidate children cache +
//! repaint).
//!
//! **Authored at execution** (the `InlineFilePicker` type + the `.live_watch()`
//! builder did not exist before `p64-12` + `p64-13`), shaped to GREEN against
//! the freshly-landed real API and to re-RED if the watch/evict wiring is
//! reverted (AP#18). Band-aid-immune (AP#15): the load-bearing observable is the
//! **rendered child-row count dropping by one** off the production paint walk
//! over a genuinely-mutated tempdir, plus the model's REAL `children_cache`
//! contents — never a return value / trace / `NextWake` proxy.
//!
//! # The production path under test (the deterministic mock route)
//!
//! `InlineFilePicker::new(dir).with_file_system(MockFileSystemService).live_watch(true)`
//! arms a watch (`fs.watch(dir, false)`) when the picker lists `dir`; the
//! picker subscribes a production `effect()` on the watch's `events()` Signal.
//! A file is deleted on disk, then the watched-change event is driven through
//! the production stream — `mock_fs.trigger(FsEvent::Removed(dir.join("a.txt")))`
//! does ONE `Signal::set` (filesystem.rs:826, the one-set-per-flush contract),
//! `SignalRuntime::flush()` re-runs the picker's effect, which **evicts** the
//! directory's `children_cache` entry. The next `children()` re-`read_dir`s the
//! live (post-deletion) disk, so the next paint draws ONE FEWER row.
//!
//! **No notify/pump in this path** — `trigger` is a direct `Signal::set`, fully
//! CI-deterministic. The real `notify`→`pump_fs_watches`→`Signal::set` bridge is
//! already separately proven GREEN by the committed
//! `seam_p5ps_fs_watch_notify_roundtrip` + `seam_p5ps_fs_watch_drop_stops_and_pump_bridge`
//! floors; the picker's *reaction* to an `FsEvent` is identical on both paths
//! once the event reaches `events()`, so this witness does not re-prove the
//! bridge.
//!
//! # The four assertions (band-aid-immune)
//!
//!   1. Baseline: the live-watch picker lists the N real entries (one child-row
//!      label paragraph per entry). Caches `dir`'s children.
//!   2. After a real `remove_file` + `trigger(Removed)` + flush + re-layout +
//!      re-paint: EXACTLY N-1 child rows (the deleted file's row is gone — the
//!      cache was evicted and `children()` re-`read_dir`'d the live disk).
//!   3. Anti-cheat: after the event the model's `children_cache` no longer
//!      contains the watched directory (`children_cache_contains_for_test(dir)`
//!      is `false`) — proving a genuine cache-evict, not a coincidental
//!      re-render.
//!   4. `live_watch(false)` control: a SECOND picker over the SAME mutated
//!      directory, default-off, still paints the stale N rows (no watch armed,
//!      no evict) — pinning the refresh is genuinely gated on the builder.
//!
//! # AP#18 revert-replay
//!
//!   * Revert the effect's `children_cache.remove(&dir_id)` (the evict) → the
//!     next `children()` returns the stale cached vec → N rows persist →
//!     assertions (2) AND (3) re-RED.
//!   * Remove the `fs.watch(...)` arm (so no watch is ever subscribed) → the
//!     event never reaches the picker's effect → no evict → assertion (2)
//!     re-REDs.
//!
//! DO NOT delete, #[ignore], or weaken the assertions. Registry:
//! docs/build/phase6.4-ProAppStructural/INDEX.md (card p64-13).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::path::PathBuf;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform_services::{FsEvent, MockFileSystemService};
use openapp_signals::{SignalRuntime, SignalScope};
use openapp_widgets::{inline_file_picker, InlineFilePicker};

use common::{on_main, MockPainter};

// ── Picker geometry the witness paints into ─────────────────────────────────
// Roomy viewport so every visible row (the expanded root + its children) fits
// without bottom-clipping (the `Tree` row stack stops painting once a row falls
// off the bottom).
const VIEW_W: f32 = 320.0;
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

// ── The three KNOWN entries the witness writes into the real tempdir ────────
const FILE_A: &str = "a.txt";
const FILE_B: &str = "b.txt";
const SUBDIR: &str = "subdir";
const INITIAL_ENTRY_COUNT: usize = 3;

/// Count the label `DrawParagraph` ops the picker paints at the CHILD indent
/// band — paragraphs whose `origin.x` is strictly greater than the root row's
/// label x (children are indented one level deeper than the root). Isolates the
/// per-entry child rows from the root row's own label + the disclosure-triangle
/// glyphs (drawn LEFT of the label x). Mirrors `behav_p64_inline_file_picker_
/// lists_and_selects.rs`.
fn child_label_paragraphs(mock: &MockPainter, root_label_x: f32) -> usize {
    let eps = 1.0_f32;
    mock.calls
        .iter()
        .filter_map(|c| c.paragraph_origin())
        .filter(|origin| origin.x > root_label_x + eps)
        .count()
}

/// The x of the LEFT-most label paragraph — the root row's label x (the root is
/// the shallowest, least-indented row). The child-band threshold, read back
/// from the op stream so the witness does not hard-code the picker's indent.
fn leftmost_paragraph_x(mock: &MockPainter) -> Option<f32> {
    mock.calls
        .iter()
        .filter_map(|c| c.paragraph_origin())
        .map(|origin| origin.x)
        .fold(None, |acc, x| Some(acc.map_or(x, |a: f32| a.min(x))))
}

/// Expand the picker's root, paint one frame into a fresh `MockPainter`, and
/// return the count of child-row label paragraphs (one per listed entry).
fn list_and_count_children(
    picker: &openapp_widgets_testkit::strip_fixture::MountedStrip<InlineFilePicker>,
) -> usize {
    picker.inspect(|p| p.expand_root());
    let mock = picker.paint(bounds());
    let root_label_x = leftmost_paragraph_x(&mock).expect(
        "harness sanity: the expanded picker must paint at least the root row's \
         own label as a DrawParagraph op",
    );
    child_label_paragraphs(&mock, root_label_x)
}

#[test]
fn p64_live_watch_evicts_cache_and_re_lists_on_fs_event() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Build a REAL on-disk directory of known entries ──────────────
            let tmp = tempfile::tempdir().expect("create tempdir");
            let root: PathBuf = tmp.path().to_path_buf();
            std::fs::write(root.join(FILE_A), b"alpha").expect("write a.txt");
            std::fs::write(root.join(FILE_B), b"beta").expect("write b.txt");
            std::fs::create_dir(root.join(SUBDIR)).expect("create subdir");

            // ── Construct a LIVE-WATCH picker over the SHIPPED service ────────
            let picker = openapp_widgets_testkit::strip_fixture::MountedStrip::new(
                inline_file_picker(root.clone())
                    .with_file_system(MockFileSystemService::new())
                    .live_watch(true),
            );

            // ── Assertion (1): baseline — lists the N live entries ───────────
            let baseline = list_and_count_children(&picker);
            assert_eq!(
                baseline, INITIAL_ENTRY_COUNT,
                "P64-13 baseline: the live-watch picker must list the {INITIAL_ENTRY_COUNT} \
                 real entries ({FILE_A}, {FILE_B}, {SUBDIR}) — got {baseline}."
            );
            // The lazy populate cached the root's children.
            assert!(
                picker.inspect(|p| p.children_cache_contains_for_test(&root)),
                "P64-13 harness sanity: after listing, the model's children_cache must \
                 hold the root directory's entry (the lazy populate)."
            );

            // ── Drive a real deletion + the watched-change event ─────────────
            // Actually delete a.txt on disk, then drive the FsEvent through the
            // production stream (one Signal::set on the SAME signal the picker's
            // `fs.watch(root).events()` effect subscribed — the picker owns the
            // mock, so the witness drives the event via the picker's test seam,
            // which writes that exact signal). Flush so the subscribed effect
            // runs the evict.
            std::fs::remove_file(root.join(FILE_A)).expect("delete a.txt");
            let fired = picker
                .inspect(|p| p.trigger_watch_event_for_test(FsEvent::Removed(root.join(FILE_A))));
            assert!(
                fired,
                "P64-13 harness sanity: live_watch(true) must arm a watch on the listed \
                 root directory, so trigger_watch_event_for_test finds the armed watch's \
                 signal and fires the FsEvent. `false` => no watch was armed (the \
                 fs.watch(...) arm is missing)."
            );
            SignalRuntime::flush();

            // ── Assertion (3): the cache was EVICTED (anti-cheat) ────────────
            assert!(
                !picker.inspect(|p| p.children_cache_contains_for_test(&root)),
                "P64-13 anti-cheat (INTENDED RED until the live_watch effect evicts the \
                 children cache on an FsEvent): after trigger(Removed) + flush, the \
                 model's children_cache must NO LONGER contain the watched root directory \
                 — proving a genuine cache-evict + re-read_dir, not a coincidental \
                 re-render. The cache still containing the root => the effect did not \
                 evict (the watch/effect/evict wiring is reverted)."
            );

            // ── Assertion (2): re-list paints ONE FEWER row (the headline) ───
            let after = list_and_count_children(&picker);
            assert_eq!(
                after,
                INITIAL_ENTRY_COUNT - 1,
                "P64-13 HEADLINE (INTENDED RED until the live_watch refresh re-lists the \
                 live disk): after deleting {FILE_A} + trigger(Removed) + flush, the picker \
                 must re-`read_dir` (cache evicted) and paint EXACTLY {} child rows (the \
                 deleted file's row is gone). Got {after}. Still {INITIAL_ENTRY_COUNT} => \
                 the picker served the stale cached children (no evict / no re-read).",
                INITIAL_ENTRY_COUNT - 1
            );
        });
    });
}

#[test]
fn p64_live_watch_false_does_not_refresh_default_off_control() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Build a REAL on-disk directory of known entries ──────────────
            let tmp = tempfile::tempdir().expect("create tempdir");
            let root: PathBuf = tmp.path().to_path_buf();
            std::fs::write(root.join(FILE_A), b"alpha").expect("write a.txt");
            std::fs::write(root.join(FILE_B), b"beta").expect("write b.txt");
            std::fs::create_dir(root.join(SUBDIR)).expect("create subdir");

            // ── A DEFAULT-OFF picker (no .live_watch / .live_watch(false)) ───
            let picker = openapp_widgets_testkit::strip_fixture::MountedStrip::new(
                inline_file_picker(root.clone())
                    .with_file_system(MockFileSystemService::new())
                    .live_watch(false),
            );

            // Baseline N rows + cached.
            let baseline = list_and_count_children(&picker);
            assert_eq!(baseline, INITIAL_ENTRY_COUNT);
            assert!(picker.inspect(|p| p.children_cache_contains_for_test(&root)));

            // Delete a file + fire an event. No watch is armed (live_watch=false)
            // so the picker's effect is never subscribed → the cache is NOT
            // evicted.
            std::fs::remove_file(root.join(FILE_A)).expect("delete a.txt");
            picker.inspect(|p| p.trigger_watch_event_for_test(FsEvent::Removed(root.join(FILE_A))));
            SignalRuntime::flush();

            // The cache is NOT evicted → the picker re-paints the STALE N rows.
            assert!(
                picker.inspect(|p| p.children_cache_contains_for_test(&root)),
                "P64-13 default-off control: with live_watch(false), no watch is armed and \
                 the children_cache must NOT be evicted by an FsEvent — the cache must \
                 still hold the root directory."
            );
            let after = list_and_count_children(&picker);
            assert_eq!(
                after, INITIAL_ENTRY_COUNT,
                "P64-13 default-off control: with live_watch(false), the picker must show \
                 the STALE cached list ({INITIAL_ENTRY_COUNT} rows) after a file deletion + \
                 FsEvent — the watch path must be gated on the builder, NOT always-on. Got \
                 {after}."
            );
        });
    });
}
