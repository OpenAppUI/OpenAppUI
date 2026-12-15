//! **CLASS D7 — a bare `App`'s harness introspection accessors PANIC instead of
//! reading a vacuous empty.**
//!
//! ## Background (OWNER RULING D7, 2026-09-11)
//!
//! The nine `HeadlessHarness` introspection probes — `widget_bounds`,
//! `mounted_popup_ids`, `ax_hits`, `hit_chain`, `tab_order`, `focus_path`,
//! `last_damage_rects`, `bounds_snapshot`, `layout_node_count` — used to carry
//! an empty/zero `App`-trait DEFAULT. A non-widget `App` (or, before G89, the
//! umbrella newtype that forgot to forward) read that default as a real answer:
//! an upper-bound damage assertion was VACUOUSLY satisfied by `[]`, and the
//! `examples/todo` determinism check compared two empty `annotations().bounds`
//! and passed for months. G89's forwarder "broke" that test by making it
//! honest.
//!
//! D7 makes the vacuity impossible: each probe now returns an OUTER `Option`
//! (`None` = this `App` does not implement the probe; `Some(..)` = it does), and
//! every harness accessor over such a probe PANICS with a legible message when
//! the answer is `None` — so a bare `App` can no longer be silently asserted
//! over.
//!
//! ## What this pins (band-aid-immune)
//!
//! A bare `App` (no widget tree — the trait defaults apply) drives a
//! [`HeadlessHarness`]; each of the nine accessors panics, and the message
//! names the probe and says to mount a `WidgetApp`. Reverting the D7 production
//! hunks (the trait defaults back to empty/zero `Vec`/`usize`, the accessors
//! back to a raw forward) makes every accessor return the vacuous empty instead
//! of panicking, and each `#[should_panic]` below goes RED — the AP#18 flip.
//!
//! This witness lives OUTSIDE `headless.rs` so the revert of the in-crate
//! production hunks does not take it with them.
//!
//! Run (single named target only):
//! ```text
//! cargo nextest run -p openapp-platform --features __test-support \
//!   -E "test(class_d7_bare_app_probe_panics::)"
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::Painter;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{App, EventResult, UiEvent, WindowId};

const SIZE: Size = Size {
    width: 200.0,
    height: 120.0,
};

/// The minimal non-widget `App`: it draws nothing and ignores every event, so
/// it owns no widget tree and inherits the `App`-trait DEFAULT (`None`) for all
/// nine D7 introspection probes.
struct BareApp;

impl App for BareApp {
    fn on_event(&mut self, _window: WindowId, _event: &UiEvent) -> EventResult {
        EventResult::Ignored
    }
    fn draw(&mut self, _window: WindowId, _painter: &mut dyn Painter, _size: Size) {}
}

fn bare_harness() -> HeadlessHarness<BareApp> {
    let mut h = HeadlessHarness::new(BareApp, SIZE);
    // A bare `App` still ticks (the per-tick internal machinery degrades
    // gracefully) — this proves the panic is on the ASSERTION accessors, not
    // on merely running a bare app through the harness.
    h.tick();
    h
}

fn a_widget_id() -> WidgetId {
    WidgetId::from_raw(NonZeroU64::new(0xD7).unwrap())
}

#[test]
#[should_panic(expected = "does not implement `widget_bounds`")]
fn bare_app_widget_bounds_panics() {
    let h = bare_harness();
    let _ = h.widget_bounds(a_widget_id());
}

#[test]
#[should_panic(expected = "does not implement `mounted_popup_ids`")]
fn bare_app_mounted_popup_ids_panics() {
    let h = bare_harness();
    let _ = h.mounted_popup_ids();
}

#[test]
#[should_panic(expected = "does not implement `ax_hits`")]
fn bare_app_ax_hits_panics() {
    let h = bare_harness();
    let _ = h.ax_hits();
}

#[test]
#[should_panic(expected = "does not implement `hit_chain`")]
fn bare_app_hit_chain_panics() {
    let h = bare_harness();
    let _ = h.hit_chain(Point::new(10.0, 10.0));
}

#[test]
#[should_panic(expected = "does not implement `tab_order`")]
fn bare_app_tab_order_panics() {
    let h = bare_harness();
    let _ = h.tab_order();
}

#[test]
#[should_panic(expected = "does not implement `focus_path`")]
fn bare_app_focus_path_panics() {
    let h = bare_harness();
    let _ = h.focus_path(a_widget_id());
}

#[test]
#[should_panic(expected = "does not implement `last_damage_rects`")]
fn bare_app_last_damage_rects_panics() {
    let h = bare_harness();
    let _ = h.last_damage_rects();
}

#[test]
#[should_panic(expected = "does not implement `layout_node_count`")]
fn bare_app_layout_node_count_panics() {
    let h = bare_harness();
    let _ = h.layout_node_count();
}

/// `annotations()` reads `bounds_snapshot` (and the damage / focus probes), so a
/// bare `App` panics naming `bounds_snapshot` — the exact vacuity that let the
/// determinism check compare two empty bounds and pass.
#[test]
#[should_panic(expected = "does not implement `bounds_snapshot`")]
fn bare_app_annotations_bounds_snapshot_panics() {
    let h = bare_harness();
    let _ = h.annotations();
}
