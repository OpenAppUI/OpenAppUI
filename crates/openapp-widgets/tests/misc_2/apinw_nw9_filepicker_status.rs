//! API next-wave witness — card **nw9-filepicker-status**
//! (`InlineFilePicker` publishes a picker-owned `Signal<SelectionStatus>`).
//!
//! # What this pins
//!
//! The picker exposes a NEW picker-owned status Signal — read via
//! [`InlineFilePicker::selection_status_signal`] — reporting whether the
//! currently-selected entry still exists on the live disk (NSOpenPanel parity),
//! with (at minimum) the variants `Valid` and `Vanished`. It is driven off the
//! existing `.live_watch()` machinery: the picker's subscribed watch `effect()`
//! re-checks the selected path against the SHIPPED `FileSystemService` on each
//! `FsEvent` and publishes the status. There are **no callbacks** — the surface
//! is a reactive Signal.
//!
//! The caller-owned `selected: Signal<PathBuf>` is UNTOUCHED by this feature:
//! the status effect NEVER writes it. A vanished selection retains its
//! last-committed path exactly (the consumer, reading `selected`, decides what
//! to do); only the picker-owned `selection_status` flips to `Vanished`.
//!
//! # The three arms (band-aid-immune — public API only)
//!
//!   1. Select an existing file → `selection_status` is `Valid`.
//!   2. Delete the selected file behind the picker (a real `remove_file` +
//!      the production watch `FsEvent` stream) → `selection_status` becomes
//!      `Vanished`, AND `selected` is unchanged (still the deleted path), AND
//!      `on_select` did NOT re-fire.
//!   3. Re-select a still-valid file → `selection_status` is back to `Valid`.
//!
//! The observable is the PUBLIC `selection_status_signal().get()` +
//! `selected_signal().get()` + a caller `on_select` fire counter — never an
//! internal flag. The disk mutation is a genuine `std::fs::remove_file` on a
//! real tempdir listed through the shipped `MockFileSystemService` (whose
//! `read_dir` runs real `std::fs`), so `Vanished` reflects the REAL disk.
//!
//! # AP#18 revert-replay
//!
//!   * Neuter the effect's status re-check (never `selection_status.set(...)`)
//!     → arm 2 stays `Valid` after the deletion → RED.
//!   * Neuter `bridge_selection`'s `Valid` publish → arm 3 stays `Vanished`
//!     after re-selecting a live file → RED.
//!
//! DO NOT delete, #[ignore], or weaken the assertions.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use openapp_geo::{Point, Rect, Size};
use openapp_platform_services::{FsEvent, MockFileSystemService};
use openapp_signals::{SignalRuntime, SignalScope};
use openapp_style::Theme;
use openapp_widgets::{inline_file_picker, InlineFilePicker, SelectionStatus};
use openapp_widgets_testkit::runtime_probe::RuntimeProbe;

use common::on_main;

// ── Picker geometry (mirrors behav_adv_c6_c2_inline_file_picker_watch.rs) ────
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

/// Card `w6-05a` — the picker mounted as the window's root in the production
/// runtime: its inner Tree is an arena child with its item host, so a click's
/// row is the runtime's (the detached, pre-drain picker's delegation to its
/// detached inner Tree resolves no row).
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

    /// Click the first child row (row 1) and return the `PathBuf` the picker
    /// committed to `selected`. Card `w6-05a` re-point (SETUP): Was
    /// `InlineFilePicker::handle(MouseDown)` on the detached picker; Is the
    /// harness's click through the runtime.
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
// The full arc: select existing → Valid; delete behind the picker → Vanished
// (selected retained, no on_select re-fire); re-select a live file → Valid.
// Two FILES so the row-1 target is a file regardless of read_dir order.
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn selection_status_valid_then_vanished_on_delete_then_valid_on_reselect() {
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

            // ── ARM 1: select an existing file → status Valid ───────────────────
            let selected = m.select_row1();
            assert!(
                selected.starts_with(&root) && selected != root && !selected.is_dir(),
                "harness sanity: row 1 is one of the two files (got {selected:?})."
            );
            openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
            assert_eq!(
                on_select_count.get(),
                1,
                "harness sanity: one on_select fire on the select."
            );
            assert_eq!(
                m.picker(|p| p.selection_status_signal().get()),
                SelectionStatus::Valid,
                "ARM 1: selecting an existing file publishes Valid status."
            );

            // ── ARM 2: delete the selected file behind the picker → Vanished ────
            std::fs::remove_file(&selected).expect("remove selected file");
            assert!(
                m.picker(|p| p.trigger_watch_event_for_test(FsEvent::Removed(selected.clone()))),
                "harness sanity: the Removed event reaches the picker's watch effect."
            );
            SignalRuntime::flush();

            assert_eq!(
                m.picker(|p| p.selection_status_signal().get()),
                SelectionStatus::Vanished,
                "ARM 2: after the selected file is deleted on disk, the picker-owned \
                 status flips to Vanished (the selected entry no longer exists)."
            );
            // The caller-owned selection is UNTOUCHED by the status feature.
            assert_eq!(
                m.picker(|p| p.selection_signal().clone().get()),
                selected,
                "ARM 2: the caller-owned `selected` retains the last-committed path — \
                 the status feature never writes it."
            );
            assert_eq!(
                on_select_count.get(),
                1,
                "ARM 2: the deletion must NOT re-fire on_select (not a user selection \
                 change). Got {}.",
                on_select_count.get()
            );

            // The visible tree also reconciled (the deleted row is gone).
            assert_eq!(
                m.children(),
                1,
                "ARM 2: the picker re-`read_dir`s and paints 1 child row after the \
                 deletion."
            );

            // ── ARM 3: re-select a still-valid file → status back to Valid ──────
            let reselected = m.select_row1();
            assert!(
                reselected.starts_with(&root)
                    && reselected != root
                    && reselected != selected
                    && reselected.exists(),
                "harness sanity: row 1 is now the surviving live file (got {reselected:?})."
            );
            openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
            assert_eq!(
                on_select_count.get(),
                2,
                "ARM 3: the re-select fires on_select once more."
            );
            assert_eq!(
                m.picker(|p| p.selection_status_signal().get()),
                SelectionStatus::Valid,
                "ARM 3: re-selecting a still-existing file publishes Valid again."
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════════
// Default status is Valid before any selection, and a NON-selection-affecting
// watch event (a Modified on a still-present file) keeps it Valid — the status
// does not spuriously flip.
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn selection_status_default_valid_and_stays_valid_on_unrelated_event() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let tmp = tempfile::tempdir().expect("tempdir");
            let root = tmp.path().to_path_buf();
            std::fs::write(root.join("a.txt"), b"a").expect("write a");
            std::fs::write(root.join("b.txt"), b"b").expect("write b");

            let (picker, _c) = live_watch_picker(&root);
            let mut m = Mounted::new(picker);
            assert_eq!(m.children(), 2, "baseline: 2 files.");

            // Default (nothing selected yet) is Valid.
            assert_eq!(
                m.picker(|p| p.selection_status_signal().get()),
                SelectionStatus::Valid,
                "default selection status is Valid before any selection."
            );

            let selected = m.select_row1();
            // w6-05a: a precondition this cell lacked — it stayed green while a
            // detached click selected NOTHING (every arm holds for "").
            assert!(
                selected.starts_with(&root) && selected != root && !selected.is_dir(),
                "precondition: row 1 is one of the two files (got {selected:?})."
            );
            assert_eq!(
                m.picker(|p| p.selection_status_signal().get()),
                SelectionStatus::Valid
            );

            // A Modified event on the OTHER, still-present file must not flip the
            // selected entry's status — it still exists on disk.
            let other = if selected.ends_with("a.txt") {
                root.join("b.txt")
            } else {
                root.join("a.txt")
            };
            assert!(m.picker(|p| p.trigger_watch_event_for_test(FsEvent::Modified(other))));
            SignalRuntime::flush();

            assert_eq!(
                m.picker(|p| p.selection_status_signal().get()),
                SelectionStatus::Valid,
                "an unrelated Modified event on a still-present file keeps the selected \
                 entry Valid (no spurious flip)."
            );
            assert_eq!(
                m.picker(|p| p.selection_signal().clone().get()),
                selected,
                "the caller-owned selection is unchanged by the unrelated event."
            );
        });
    });
}
