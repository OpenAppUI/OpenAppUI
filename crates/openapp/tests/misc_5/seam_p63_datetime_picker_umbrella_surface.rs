//! **Phase 6.3 (phase6.3-PickersVisualControls) — `DateTimePicker` umbrella +
//! prelude reachability witness (public-surface gate, Doctrine rule 9).**
//!
//! ─────────────────────────────────────────────────────────────────────────
//! //! INTENTIONAL RED — EXPECTED TO FAIL until phase6.3-PickersVisualControls
//!     p63-05 (datetime-picker).
//!
//! Gap (re-derived on HEAD b6253acc):
//!   - `crates/openapp-widgets/src/lib.rs:530-532` re-exports the picker-
//!     neighborhood widgets surface (`chip`, `number_field`,
//!     `segmented_control`, …); there is NO `date_time_picker` module and NO
//!     `date_time_picker` / `DateTimePicker` symbol anywhere in that crate
//!     (`grep -rn "date_time_picker\|DateTimePicker\|date_time_picker"
//!     crates/openapp-widgets/src/lib.rs` → empty).
//!   - `crates/openapp/src/lib.rs:879` `pub use openapp_widgets::{ chip,
//!     number_field, segmented_control, … }` (the P4.14 top-level block) does
//!     NOT carry `date_time_picker` / `DateTimePicker`.
//!   - `crates/openapp/src/lib.rs:1390` `pub mod prelude { … }` (the DISTINCT
//!     prelude block, `pub use crate::{…}`) has no datetime-picker entry either
//!     (the P4.14 prelude line at `:880`-equivalent inside the block carries
//!     `chip, number_field, segmented_control, …` but no picker).
//!
//! ## COMPILE-IS-THE-ASSERTION (dual-site umbrella reachability)
//!
//! Precedent: `crates/openapp/tests/seam_umbrella_reachability.rs:35` (the
//! top-level `use openapp::*;` fn) + `:131` (the `use openapp::prelude::*;`
//! glob fn). This file mirrors that two-function shape so a TOP-LEVEL-ONLY add
//! cannot false-green the prelude half:
//!
//!   - `date_time_picker_surface_resolves_at_crate_root` — names
//!     `let _: DateTimePicker;` and the free fn `let _ = date_time_picker;`
//!     under a top-level `use openapp::*;`. This pins the TOP-LEVEL re-export
//!     (`crates/openapp/src/lib.rs:879` block extension).
//!   - `date_time_picker_surface_resolves_through_prelude` — names BOTH
//!     `DateTimePicker` AND `let _ = date_time_picker;` INSIDE a
//!     `use openapp::prelude::*;` glob scope. This pins the PRELUDE BLOCK BODY
//!     specifically: the symbols must resolve THROUGH the prelude glob, so a
//!     top-level-only add (without the `pub mod prelude` entry) leaves this fn
//!     RED. The prelude-glob scope is extracted into its own fn body exactly so
//!     a crate-root-only add can't satisfy it.
//!
//! Both functions FAIL TO COMPILE today (neither `DateTimePicker` nor
//! `date_time_picker` exists at either umbrella site, nor in the widgets crate).
//!
//! ## Band-aid-immune observable (AP#15)
//!
//! The ONLY datetime-picker imports in this file are the umbrella globs
//! (`use openapp::*;` / `use openapp::prelude::*;`). There is NO
//! `use openapp_widgets::…` / `use openapp_widget::…` for these names anywhere —
//! the umbrella alone (the v0.1 stable boundary per ARCH §3 + SA24/SA25) must
//! carry the whole surface. A band-aid that re-exported the symbols locally is
//! forbidden by the file's import discipline; the only green is the genuine
//! two-step umbrella forward: crate-root `pub use openapp_widgets::{…,
//! date_time_picker, DateTimePicker}` (`:879` block) AND prelude
//! `pub use crate::{…, date_time_picker, DateTimePicker}` (`pub mod prelude`).
//!
//! `date_time_picker` is named as a VALUE (`let _ = date_time_picker;`), NOT
//! called — so this witness does not couple to the `DT` editable date/time
//! value type owned by the sibling date-picker / time-picker cards (that type
//! is NOT introduced by this card; `date_time_picker(selected: Signal<DT>)`
//! depends on it). Naming the fn as a value pins reachability without naming
//! its parameter type.
//!
//! ## AP#18 revert-replay
//!
//! Remove EITHER umbrella site after they land:
//!   - drop `date_time_picker` / `DateTimePicker` from the crate-root
//!     `pub use openapp_widgets::{…}` block → `..._at_crate_root` re-REDs
//!     (E0432 / E0425 unresolved through `openapp::`); the prelude fn also
//!     re-REDs (the prelude forwards from the crate root).
//!   - drop the `date_time_picker` / `DateTimePicker` entry from
//!     `pub mod prelude { pub use crate::{…} }` → `..._through_prelude` re-REDs
//!     (E0432 / E0425 unresolved through `openapp::prelude::*`) while the
//!     crate-root fn stays green — proving the prelude half is pinned
//!     independently.
//!
//! DO NOT delete, DO NOT `#[ignore]`, DO NOT weaken/invert the assertions.
//! Registry: docs/build/phase6.3-PickersVisualControls/INDEX.md.
//! ─────────────────────────────────────────────────────────────────────────

#![forbid(unsafe_code)]

// ── Test fn #1 — TOP-LEVEL crate-root re-export ───────────────────────────
//
// The ONLY datetime-picker import for this function is the top-level umbrella
// glob `use openapp::*;` (precedent: seam_umbrella_reachability.rs:29/35). NO
// `use openapp_widgets::…` anywhere — the crate-root `pub use openapp_widgets::{
// …, date_time_picker, DateTimePicker }` must carry the surface.
#[allow(unused_imports)]
use openapp::*;

/// Compile-only: the datetime-picker surface resolves at the umbrella CRATE
/// ROOT (`openapp::DateTimePicker` / `openapp::date_time_picker`) via the
/// top-level `use openapp::*;` glob — the crate-root `pub use openapp_widgets::…`
/// half of the two-step re-export. The body never runs; the assertion is "this
/// function compiles".
#[test]
fn date_time_picker_surface_resolves_at_crate_root() {
    // The builder TYPE resolves unqualified through `use openapp::*;`.
    #[allow(unused_assignments, unused_variables)]
    fn _names_type(picker: DateTimePicker) {
        let _: DateTimePicker = picker;
    }

    // The free-fn constructor resolves as a VALUE (NOT called — see banner:
    // avoids coupling to the `DT` value type the sibling cards define).
    let _: fn(openapp::Signal<openapp::DateTime>) -> DateTimePicker = date_time_picker;
}

/// Companion: the SAME names ALSO resolve THROUGH the prelude glob
/// (`use openapp::prelude::*;`), pinning the `pub mod prelude` block body
/// specifically. A top-level-only add (crate root but not prelude) leaves this
/// function RED — the prelude-glob scope is its own fn so the prelude half is
/// pinned independently of the crate-root half.
#[test]
fn date_time_picker_surface_resolves_through_prelude() {
    use openapp::prelude::*;

    // Both names must resolve THROUGH the prelude glob, INSIDE this scope.
    #[allow(unused_assignments, unused_variables)]
    fn _names_type_via_prelude(picker: DateTimePicker) {
        let _: DateTimePicker = picker;
    }

    // Free fn named as a value through the prelude glob (NOT called).
    let _: fn(openapp::Signal<openapp::DateTime>) -> DateTimePicker = date_time_picker;
}
