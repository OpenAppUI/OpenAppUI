//! PR #228 review note 9: `TextDocument::is_dirty` is read by the close
//! coordinator's effect and by status text on every keystroke, so a read must
//! not copy the saved baseline. The baseline is one shared `Arc<str>`; a read
//! compares against it by reference.
//!
//! This module carries the `witness` binary's `#[global_allocator]` (a counting
//! forwarder to `System`, the idiom of openapp-model's
//! `redx_advmodel_selection_alloc_footprint`). Nextest runs each test in its own
//! process, so the counter only sees this test's allocations.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use openapp_model::DocumentModel;
use openapp_text::{EditHistory, GapBuffer, SharedTextModel, TextDocument};

static ALLOCATED: AtomicUsize = AtomicUsize::new(0);

struct Counting;

// SAFETY: every method forwards to `System` unchanged; the only added work is a
// relaxed counter bump, which cannot affect allocator correctness.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ALLOCATED.fetch_add(l.size(), Ordering::Relaxed);
        // SAFETY: forwards this method's own contract to `System` unchanged.
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        // SAFETY: as above.
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        ALLOCATED.fetch_add(l.size(), Ordering::Relaxed);
        // SAFETY: as above.
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        if new > l.size() {
            ALLOCATED.fetch_add(new - l.size(), Ordering::Relaxed);
        }
        // SAFETY: as above.
        unsafe { System.realloc(p, l, new) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

fn bytes_for(f: impl FnOnce()) -> usize {
    let before = ALLOCATED.load(Ordering::Relaxed);
    f();
    ALLOCATED.load(Ordering::Relaxed).saturating_sub(before)
}

const DOCUMENT_BYTES: usize = 1 << 20;
const READS: usize = 64;

#[test]
fn reading_dirty_never_copies_the_saved_baseline() {
    let text = "x".repeat(DOCUMENT_BYTES);
    let model = SharedTextModel::new(EditHistory::new(GapBuffer::from(text.as_str())));
    let document = TextDocument::new(model).expect("a settled plaintext model");
    // Warm up any one-time tracking/runtime setup outside the measurement.
    assert!(!document.is_dirty());

    let bytes = bytes_for(|| {
        for _ in 0..READS {
            assert!(!document.is_dirty());
        }
    });
    assert!(
        bytes < DOCUMENT_BYTES,
        "{READS} dirty reads of a {DOCUMENT_BYTES}-byte document allocated {bytes} bytes; \
         a read must compare against the shared baseline, not copy it \
         (a per-read copy costs {} bytes)",
        READS * DOCUMENT_BYTES
    );
}
