//! SPEC-RED guards for chunk `widgets-catalog-overlays-data#6`.
//!
//! Each test pins a DOCUMENTED-BUT-MISSING (or partial) Phase 0-4
//! architecture feature from `docs/WIDGETS.md` (the canonical widget-API
//! spec referenced by `docs/ARCHITECTURE.md`). Every test COMPILES today
//! and FAILS today; each turns GREEN when the corresponding feature is
//! implemented per spec.
//!
//! For `missing`/`contradicted` findings the symbol is ABSENT, so the test
//! does NOT name the nonexistent symbol in compiled code — it reads the
//! owning source file via `CARGO_MANIFEST_DIR` and asserts the spec'd
//! signature substring is present (source-presence). For `partial` findings
//! whose behavior is observable through an existing public API a behavioral
//! test is used instead.

#[allow(unused_imports)]
use crate::common;

use std::num::NonZeroU64;
use std::time::{Duration, Instant};

use common::on_main;
use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::Runtime;
use openapp_widgets::{Toast, ToastQueue};

/// Read a source file under this crate (`openapp-widgets`) by a path
/// relative to the crate root (`CARGO_MANIFEST_DIR`).
fn read_crate_source(relative: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read crate source {path}: {e}"));
    xtask::walk::lex(&text)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

// ─────────────────────────────────────────────────────────────────────
// C180 — Combobox::options(self, Signal<Vec<T>>) -> Self builder
// ─────────────────────────────────────────────────────────────────────

// SPEC-RED: Combobox::options(self) builder — ARCH docs/WIDGETS.md §41 L1741
//
// Spec: `pub fn options(self, options: Signal<Vec<T>>) -> Self;` is a builder
// method. Today `options` is the SECOND positional arg of `Combobox::new`
// (combobox.rs:526 `pub fn new(text: Signal<String>, options: Signal<Vec<T>>)`)
// and there is NO `options` builder. Source-presence guard.
#[test]
fn c180_combobox_has_options_builder() {
    let src = read_crate_source("src/combobox.rs");
    assert!(
        src.contains("pub fn options("),
        "WIDGETS.md §41 L1741 documents a builder `Combobox::options(self, \
         options: Signal<Vec<T>>) -> Self`, but combobox.rs exposes no \
         `pub fn options(` builder (options is currently a `new` constructor arg)."
    );
}

// ─────────────────────────────────────────────────────────────────────
// C182 — Combobox::option_renderer + MatchScore type
// ─────────────────────────────────────────────────────────────────────

// SPEC-RED: Combobox::option_renderer + MatchScore — ARCH docs/WIDGETS.md §41 L1743
//
// Spec: `pub fn option_renderer(self, f: impl Fn(&T, &MatchScore) ->
// Box<dyn Widget> + 'static) -> Self;` plus a `MatchScore` type. Today neither
// the `option_renderer` builder nor the `MatchScore` type exists; rows are
// painted from the `option_label` string only. Source-presence guard.
#[test]
fn c182_combobox_has_option_renderer_and_matchscore() {
    let src = read_crate_source("src/combobox.rs");
    assert!(
        src.contains("pub fn option_renderer("),
        "WIDGETS.md §41 L1743 documents `Combobox::option_renderer(self, \
         f: impl Fn(&T, &MatchScore) -> Box<dyn Widget> + 'static) -> Self`, \
         but combobox.rs has no `pub fn option_renderer(` builder."
    );
    assert!(
        src.contains("MatchScore"),
        "WIDGETS.md §41 L1743/L1744 reference a `MatchScore` type (matcher \
         returns `Option<MatchScore>`; option_renderer takes `&MatchScore`), \
         but no `MatchScore` type appears in combobox.rs."
    );
}

// ─────────────────────────────────────────────────────────────────────
// C188 — Combobox::min_chars_to_open(self, n: usize) -> Self
// ─────────────────────────────────────────────────────────────────────

// SPEC-RED: Combobox::min_chars_to_open — ARCH docs/WIDGETS.md §41 L1751
//
// Spec: `pub fn min_chars_to_open(self, n: usize) -> Self;` (default 0).
// Today no such builder exists. Source-presence guard.
#[test]
fn c188_combobox_has_min_chars_to_open_builder() {
    let src = read_crate_source("src/combobox.rs");
    assert!(
        src.contains("pub fn min_chars_to_open("),
        "WIDGETS.md §41 L1751 documents `Combobox::min_chars_to_open(self, \
         n: usize) -> Self` (default 0), but combobox.rs has no \
         `pub fn min_chars_to_open(` builder."
    );
}

// ─────────────────────────────────────────────────────────────────────
// C190 — Combobox::disabled(self, impl Into<MaybeSignal<bool>>) -> Self
// ─────────────────────────────────────────────────────────────────────

// SPEC-RED: Combobox::disabled — ARCH docs/WIDGETS.md §41 L1753
//
// Spec: `pub fn disabled(self, disabled: impl Into<MaybeSignal<bool>>) ->
// Self;`. Today no `disabled` builder and no disabled field exist on Combobox.
// Source-presence guard.
#[test]
fn c190_combobox_has_disabled_builder() {
    let src = read_crate_source("src/combobox.rs");
    assert!(
        src.contains("pub fn disabled("),
        "WIDGETS.md §41 L1753 documents `Combobox::disabled(self, disabled: \
         impl Into<MaybeSignal<bool>>) -> Self`, but combobox.rs has no \
         `pub fn disabled(` builder."
    );
}

// ─────────────────────────────────────────────────────────────────────
// C191 — free function combobox<T>(text: Signal<String>) -> Combobox<T>
// ─────────────────────────────────────────────────────────────────────

// SPEC-RED: free fn combobox<T>() constructor — ARCH docs/WIDGETS.md §41 L1756
//
// Spec: `pub fn combobox<T: Clone + 'static>(text: Signal<String>) ->
// Combobox<T>;`. Today no free function `combobox` exists (only the
// `Combobox` / `ComboboxBody` types are re-exported). Source-presence guard.
#[test]
fn c191_combobox_free_function_exists() {
    let src = read_crate_source("src/combobox.rs");
    assert!(
        src.contains("pub fn combobox"),
        "WIDGETS.md §41 L1756 documents a free function `combobox<T: Clone + \
         'static>(text: Signal<String>) -> Combobox<T>`, but combobox.rs \
         defines no `pub fn combobox` free function."
    );
}

// ─────────────────────────────────────────────────────────────────────
// C55 — Toast window-targeting: show_in(self, window: &WindowHandle)
// ─────────────────────────────────────────────────────────────────────

// SPEC-RED: Toast per-window dispatch (show / show_in) — ARCH docs/WIDGETS.md §36 L1460-1464
//
// Spec: `Toast::show(self)` dispatches to the CURRENT WINDOW's queue, with a
// companion `pub fn show_in(self, window: &WindowHandle)` (L1464) for a
// specific window. Today `show` dispatches to a process-thread-local queue
// (TOAST_QUEUE_TLS) and there is NO `show_in` / `WindowHandle` plumbing — the
// per-window queue model is unimplemented. Source-presence guard for the
// documented window-targeted dispatch method.
#[test]
fn c55_toast_has_show_in_window_dispatch() {
    let src = read_crate_source("src/toast.rs");
    assert!(
        src.contains("fn show_in"),
        "WIDGETS.md §36 L1463-1464 documents per-window toast dispatch \
         `Toast::show_in(self, window: &WindowHandle)` (and `show` dispatching \
         to the current window's queue), but toast.rs has no `show_in` method \
         (dispatch is process-thread-local, not per-window)."
    );
}

// ─────────────────────────────────────────────────────────────────────
// C65 — Toast slide-in over ~250ms (currently 200ms)
// ─────────────────────────────────────────────────────────────────────

// SPEC-RED: Toast slide-in ~250ms — ARCH docs/WIDGETS.md §36 L1491
//
// Spec (Default behavior, L1491): "Slides in from the queue's anchor edge over
// ~250ms." Today the slide-in animation duration is 200ms
// (toast.rs:457 `SLIDE_IN_DURATION = Duration::from_millis(200)`).
//
// BEHAVIORAL: the slide-in is an `Animated<f32>` advanced by
// `Runtime::advance_animations`, observable through the public
// `ToastQueue::slide_in_value` / `slide_in_endpoints` accessors (same harness
// as `tests/toast_slide_in_pause_on_occluded.rs`). The `Animated<f32>` clamps
// `elapsed` to its configured `duration`, so once advanced PAST the duration
// the value lands EXACTLY on `target_x` (slide complete). We advance the clock
// to 225ms — strictly between the current 200ms and the documented 250ms.
//
//   * 200ms duration (today): 225ms ≥ 200ms ⇒ `elapsed` clamps to the
//     duration ⇒ value == `target_x` (slide already complete) ⇒ FAILS.
//   * 250ms duration (spec):  225ms < 250ms ⇒ still mid-slide ⇒
//     value strictly between `target_x` and `start_x` ⇒ PASSES.
//
// The slide is right-to-left (`target_x < start_x`), so "still mid-slide"
// means the live value is strictly greater than `target_x`. Compiles today
// (every symbol exists) and FAILS today (the 200ms slide is done by 225ms);
// greens when the slide-in duration matches the documented ~250ms.
#[test]
fn c65_toast_slide_in_duration_matches_spec_250ms() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));

        let q = runtime.scope_run(|| {
            let q = ToastQueue::new();
            q.set_viewport_size(Size {
                width: 800.0,
                height: 600.0,
            });
            q.push_at(Toast::info("slide me"), Instant::now());
            q
        });

        let (start_x, target_x) = q.slide_in_endpoints(0).expect("one visible toast present");
        // Sanity: the documented anchor-edge slide is right-to-left.
        assert!(
            target_x < start_x,
            "expected a right-to-left slide-in (target_x < start_x); got \
             start_x={start_x}, target_x={target_x}"
        );

        // Advance to 225ms — past the current 200ms duration but inside the
        // documented 250ms one.
        runtime.advance_animations(Duration::from_millis(225));
        let value = q.slide_in_value(0).expect("one visible toast present");

        // If the slide-in honors the documented ~250ms duration, it is still
        // in flight at 225ms: the value has not yet reached target_x. Today
        // (200ms) the slide is already complete at 225ms (value == target_x),
        // so this assertion fails.
        assert!(
            value > target_x + 1e-3,
            "WIDGETS.md §36 L1491 documents a ~250ms slide-in, but the toast \
             slide-in is already COMPLETE at 225ms (value={value} has reached \
             target_x={target_x}) — the slide-in duration is 200ms, not the \
             documented ~250ms."
        );
    });
}
