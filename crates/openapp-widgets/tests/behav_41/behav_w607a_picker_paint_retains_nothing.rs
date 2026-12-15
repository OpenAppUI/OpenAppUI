//! **Painting an unchanged file picker retains no allocation** (card `w6-07a`).
//!
//! The picker's tree model used to satisfy the old borrowed tree contract
//! (`node(id) -> &FsPickerNode`) by LEAKING a boxed node per id (bug #3 of
//! phase 6.4, then bounded by a leak cache); the file-explorer example leaked
//! one per call. The one tree contract hands out OWNED items (`item()`), so a
//! paint reads each visible row as a clone and keeps nothing.
//!
//! Mechanism: the binary's counting allocator (`behav_a4_seam_zero_alloc`)
//! tracks allocations MINUS deallocations while counting is on. After warm-up
//! frames (lazy listing, glyph and paragraph caches), 100 more paints of the
//! same picker must leave the net live count where it was — a leak of one
//! allocation per row per frame would grow it by 400.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform_services::MockFileSystemService;
use openapp_signals::SignalScope;
use openapp_widgets::{inline_file_picker, InlineFilePicker};

use crate::behav_a4_seam_zero_alloc::{COUNT_ENABLED, NET_LIVE};
use crate::common::on_main;

const BOUNDS: Rect = Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 320.0,
        height: 600.0,
    },
};

/// Slack for a lazily-grown shared structure (a cache bucket resize) that may
/// land inside the window; far below one allocation per row per frame.
const SLACK: isize = 16;

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=perf-witness; mechanism=a picker paint reads owned items and retains nothing (no per-row leak)
#[test]
fn painting_an_unchanged_picker_retains_no_allocation() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let tmp = tempfile::tempdir().expect("tempdir");
            let root: PathBuf = tmp.path().to_path_buf();
            for name in ["a.txt", "b.txt", "c.txt"] {
                std::fs::write(root.join(name), b"x").expect("write");
            }
            let picker: InlineFilePicker =
                inline_file_picker(root).with_file_system(MockFileSystemService::new());
            picker.expand_root();
            let picker = openapp_widgets_testkit::strip_fixture::MountedStrip::new(picker);
            let initial = picker.paint(BOUNDS);
            assert_eq!(initial.calls.iter().filter(|call| call.paragraph_origin().is_some()).count(), 4,
                "the retained-allocation witness must paint the actual root and all three file rows");
            drop(initial);
            for _ in 0..10 {
                let _ = picker.paint(BOUNDS);
            }

            const FRAMES: usize = 100;
            COUNT_ENABLED.store(1, Ordering::Relaxed);
            let before = NET_LIVE.load(Ordering::Relaxed);
            for _ in 0..FRAMES {
                let _ = picker.paint(BOUNDS);
            }
            let after = NET_LIVE.load(Ordering::Relaxed);
            COUNT_ENABLED.store(0, Ordering::Relaxed);

            let grown = after - before;
            assert!(
                grown <= SLACK,
                "[w6-07a picker leak] {FRAMES} paints of an unchanged 4-row picker left \
                 {grown} more live allocations (slack {SLACK}) — a paint retains memory \
                 per frame (a leaked row item?)"
            );
        });
    });
}
