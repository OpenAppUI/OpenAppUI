//! **CARD A4 — the layout-sees-cascade seam allocates nothing per node.**
//!
//! `layout_style_resolved(cascade)` takes the cascade by BORROW (`&ComputedStyle`
//! — no clone of the whole cascade per node, the card's cost constraint) and
//! returns a `Copy` `LayoutStyle`. So resolving a node's layout box — even the
//! menu-row override that reads the resolved type and builds a fresh
//! `LayoutStyle` — must not touch the heap.
//!
//! Mechanism (the house `CountingAlloc` idiom): a global allocator counts
//! `alloc` calls only while `COUNT_ENABLED == 1`. The test builds the widget +
//! cascade OUTSIDE the window, snapshots the counter, calls
//! `layout_style_resolved` `N` times, and asserts the delta is exactly ZERO.
//! Each `tests/*.rs` is its own binary, so this `#[global_allocator]` is scoped
//! to this file.
//!
//! `OPENAPP_PERF_BUDGET_2X` doubles a perf allowance — but `2 × 0 == 0`, so the
//! revert env is a no-op for a zero budget; ANY allocation flips this red.

use crate::common::on_main;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use openapp_platform_services::MenuItem;
use openapp_style::ComputedStyle;
use openapp_widget::Widget;
use openapp_widgets::Menu;

pub(crate) static BUFFER_ALLOCS: AtomicUsize = AtomicUsize::new(0);
static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);
/// While `1`, the allocator counts (shared with the w6-07a picker soak in this
/// binary — one `#[global_allocator]` per test binary).
pub(crate) static COUNT_ENABLED: AtomicUsize = AtomicUsize::new(0);
/// Card w6-07a: allocations minus deallocations while counting is on — the
/// NET live-allocation delta a leak grows and a transient allocation does not.
pub(crate) static NET_LIVE: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

struct CountingAlloc;

// SAFETY: every alloc/dealloc is delegated unchanged to `System` (itself a
// valid `GlobalAlloc`); the counter is a `Relaxed` atomic that does not affect
// the memory ordering of the underlying allocations.
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNT_ENABLED.load(Ordering::Relaxed) == 1 {
            if layout.size() >= 1024 * 1024 {
                BUFFER_ALLOCS.fetch_add(1, Ordering::Relaxed);
            }
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
            NET_LIVE.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if COUNT_ENABLED.load(Ordering::Relaxed) == 1 {
            NET_LIVE.fetch_sub(1, Ordering::Relaxed);
        }
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAlloc = CountingAlloc;

fn cascade_with_font(size: f32) -> ComputedStyle {
    let mut cs = ComputedStyle::root_default();
    cs.font_size = size;
    cs
}

/// Resolving a node's cascade layout box is zero-allocation — the seam is a
/// borrow + a `Copy` return, even for the menu-row type-derived override.
#[test]
fn layout_style_resolved_is_zero_allocation() {
    on_main(|| {
        // Build everything OUTSIDE the measured window.
        let menu = Menu::new(vec![
            MenuItem::item(
                "first",
                None,
                "u48.fixture.crates.openapp-widgets.tests.behav_41.behav_a4_seam_zero_alloc.rs:76",
                openapp_signals::Event::new(),
            ),
            MenuItem::item(
                "second",
                None,
                "u48.fixture.crates.openapp-widgets.tests.behav_41.behav_a4_seam_zero_alloc.rs:77",
                openapp_signals::Event::new(),
            ),
        ]);
        let cascade = cascade_with_font(28.0);
        // Warm any lazy statics the first resolve might touch, uncounted.
        let _warm = <Menu as Widget>::layout_style_resolved(&menu, &cascade);

        COUNT_ENABLED.store(1, Ordering::Relaxed);
        let before = ALLOC_COUNT.load(Ordering::Relaxed);
        let mut acc = 0.0_f32;
        for _ in 0..1000 {
            let ls = <Menu as Widget>::layout_style_resolved(&menu, &cascade);
            // Consume the result so the call is not optimized away.
            acc += ls.min_height.map(|_| 1.0).unwrap_or(0.0);
        }
        let after = ALLOC_COUNT.load(Ordering::Relaxed);
        COUNT_ENABLED.store(0, Ordering::Relaxed);

        assert!(acc >= 0.0, "keep the loop result live");
        assert_eq!(
            after - before,
            0,
            "resolving a node's cascade layout box must not allocate (1000 calls \
             added {} allocations)",
            after - before
        );
    });
}
