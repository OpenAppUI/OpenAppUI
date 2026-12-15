//! **w8 — a scope resolves its [`ThemeSpec`] EXACTLY ONCE per distinct value,
//! never per frame (`SPEC.md` §Witness plan w8 / §Q6).**
//!
//! The scope's widget-owned effect resolves at `register_children`, dedups on
//! [`ThemeSpec`]'s `PartialEq`, and re-resolves ONLY on a real value change:
//!
//! - N frames (flushes) with NO payload write → 1 resolve (resolution is NOT a
//!   per-frame cost).
//! - one write to a DIFFERENT spec → 2 resolves.
//! - a VALUE-EQUAL rewrite (the signal fires, but the value is unchanged) →
//!   still 2 (the effect's `PartialEq` dedup absorbs it).
//!
//! # Band-aid immunity
//!
//! The observable is the `#[doc(hidden)]` resolve-count cell the effect
//! increments on each REAL (post-dedup) `ScopedTheme::resolve` — captured
//! BEFORE the scope moves into the arena, read after each flush. It counts
//! RESOLUTIONS, not frames or visits: a paint-time re-derivation impl (resolve
//! on every paint) would blow the count past 1 on the no-write flushes; a
//! missing dedup would push it to 3 on the value-equal rewrite. `Signal::set`
//! does NOT dedup equal values at the cell level (`set_write` always enqueues),
//! so the dedup under test is genuinely the effect's `PartialEq` guard.
//!
//! # RED-first evidence
//!
//! This witness is GREEN once the resolve effect + its `PartialEq` dedup exist
//! (the effect predates the paint bracket). Its RED evidence is the AP#18
//! revert-replay below (there is no pre-effect state in which `with_theme`
//! compiles).
//!
//! # AP#18 (revert-replay)
//!
//! - Reverting the `PartialEq` dedup in `ThemeScope::install_resolve_effect`
//!   (the early-return on `last == Some(spec)`) re-REDs
//!   `value_equal_rewrite_does_not_reresolve`: the value-equal set re-resolves
//!   → count 3.
//! - Moving the resolution out of the effect onto the paint path would re-RED
//!   `steady_frames_resolve_once` — N no-write flushes would each re-resolve.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::{Theme, ThemeSpec};
use openapp_widget::Runtime;
use openapp_widgets::{container, with_theme};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

#[test]
fn steady_frames_resolve_once() {
    let count = on_main(|| {
        let sig = Signal::new(ThemeSpec::from(Theme::light()));
        let scope = with_theme(sig.clone(), container());
        // Grab the shared resolve-count cell BEFORE the scope moves into the
        // arena (the widget is then owned by the arena; the cell is our handle).
        let count = scope.__resolve_count_cell();

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x70081).unwrap()));
        // insert_dyn runs register_children → install_resolve_effect → the
        // effect runs ONCE (root_effect runs at registration). So: 1 resolve.
        let (root, _h) = runtime.insert_dyn_scoped(Box::new(scope));
        runtime.set_root(root);

        let after_mount = count.get();
        assert_eq!(
            after_mount, 1,
            "w8: a scope must resolve exactly ONCE at mount (the register_children \
             effect run). Got {after_mount}."
        );

        // N frames with NO payload write — the effect must NOT re-run (resolution
        // is not a per-frame cost).
        for _ in 0..5 {
            SignalRuntime::flush();
        }
        drop(runtime);
        SignalRuntime::flush();
        count.get()
    });
    assert_eq!(
        count, 1,
        "w8: 5 no-write flushes must NOT re-resolve (resolution is once per \
         distinct spec, never per frame). Got {count}. If >1, resolution leaked \
         onto the per-frame path (AP#18)."
    );
}

#[test]
fn value_equal_rewrite_does_not_reresolve() {
    let (after_change, after_equal) = on_main(|| {
        let light = ThemeSpec::from(Theme::light());
        let dark = ThemeSpec::from(Theme::dark());
        // Setup invariant — the two specs must differ (else the "different spec"
        // arm would be a value-equal no-op and the test would be vacuous).
        assert_ne!(
            light, dark,
            "w8 setup — the light and dark specs must be PartialEq-distinct."
        );

        let sig = Signal::new(light);
        let scope = with_theme(sig.clone(), container());
        let count = scope.__resolve_count_cell();

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x70082).unwrap()));
        let (root, _h) = runtime.insert_dyn_scoped(Box::new(scope));
        runtime.set_root(root);
        assert_eq!(count.get(), 1, "w8: one resolve at mount");

        // Write a DIFFERENT spec → re-resolve (count 2).
        sig.set(dark.clone());
        SignalRuntime::flush();
        let after_change = count.get();

        // Write a VALUE-EQUAL spec (fires the signal, but the value is
        // unchanged) → the effect's PartialEq dedup absorbs it (count stays 2).
        sig.set(dark.clone());
        SignalRuntime::flush();
        let after_equal = count.get();

        drop(runtime);
        SignalRuntime::flush();
        (after_change, after_equal)
    });

    assert_eq!(
        after_change, 2,
        "w8: writing a DIFFERENT spec must re-resolve (count 2). Got \
         {after_change}."
    );
    assert_eq!(
        after_equal, 2,
        "w8: a VALUE-EQUAL rewrite must NOT re-resolve — the effect's PartialEq \
         dedup absorbs it (count stays 2). Got {after_equal}. If 3, the dedup is \
         missing / reverted (AP#18); Signal::set does not dedup at the cell level."
    );
}
