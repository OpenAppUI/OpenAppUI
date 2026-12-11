//! INTENTIONAL RED (greenfield, source-presence) — Phase 6.3
//! Pickers & Visual Controls, entry **datetime-picker** (the composite
//! `DateTimePicker` widget = one `DatePicker` + one `TimePicker` over a single
//! combined `Signal<DT>` source of truth, laid out inline in a Row).
//!
//! **EXPECTED TO FAIL until phase6.3-PickersVisualControls p63-05 (datetime-picker)
//! lands the composite picker in `crates/openapp-widgets/src/date_time_picker.rs`
//! (the `pub struct DateTimePicker` + `pub fn date_time_picker(selected:
//! Signal<DT>) -> DateTimePicker` free fn + `pub fn on_change(...)` builder) plus
//! the `src/lib.rs` `pub mod date_time_picker;` + `pub use date_time_picker::`
//! re-export.**
//!
//! # Gap (file:line — re-derived on the current tree @ b6253acc)
//!
//! Phase 6.3 ships a combined date+time picker. Today there is no such surface:
//!   - there is NO `crates/openapp-widgets/src/date_time_picker.rs` module
//!     (`ls crates/openapp-widgets/src/date_time_picker.rs` → absent; no
//!     `date|time|picker` widget modules exist in `openapp-widgets/src/` at all
//!     on this tree);
//!   - `src/lib.rs` declares no `date_time_picker` module nor any
//!     `date_time_picker` / `DateTimePicker` re-export. The closest sibling
//!     composite re-exports live in the picker neighborhood at
//!     `src/lib.rs:530` (`pub use chip::{chip, Chip, ChipGroup, ChipVariant};`)
//!     and `:532` (`pub use segmented_control::{segmented_control, Segment,
//!     SegmentedControl};`) — the two self-managing-container patterns this
//!     composite is modeled on.
//! Re-derived comment-stripped (AP#15 idiom — a doc-comment occurrence must NOT
//! false-green a source-presence guard).
//!
//! # Why this is RED (not a band-aid-able compile/setup error)
//!
//! SOURCE-PRESENCE guard — the house shape for a greenfield widget surface with
//! no symbol to link against yet. Direct precedent in THIS crate:
//! `tests/spec_red_p61_icon_widget_surface.rs` (reads a not-yet-existing
//! `src/icon.rs` as `""` so each assert fails at its genuine source-presence
//! claim). It uses only `std::fs`, so it compiles today with no new API named.
//! A missing target file reads as `""` (NOT `.expect()`-ed) so each failure
//! lands at its genuine source-presence claim.
//!
//! This pins the SHAPE so the composite's public surface cannot drift; it is
//! NOT a behavior proxy. The BEHAVIORAL half (the combined `Signal<DT>` is the
//! single source of truth: when the date half writes a new date OR the time half
//! writes a new time, the composite recomposes the WHOLE DT = date-half ⊕
//! time-half and calls `self.selected.set(new_dt)` + fires `on_change(&new_dt)`)
//! is authored by the EXECUTION maker once the symbol exists — see the
//! datetime-picker card. The composite is SELF-MANAGING (renders its two
//! sub-widgets inline, caches their hit rects, forwards events; `children()`
//! stays empty — NO arena registration, NO `dynamic()`/`show` reactive node,
//! because the reactive subtree-swap mechanism is DEAD on the prod mount path
//! per react-gap P0), modeled on `ChipGroup`
//! (`crates/openapp-widgets/src/chip/group.rs`) and `SegmentedControl`
//! (`crates/openapp-widgets/src/segmented_control/mod.rs`).
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! The **datetime-picker** card greens this by landing
//! `crates/openapp-widgets/src/date_time_picker.rs` with:
//!   - `pub struct DateTimePicker` — the self-managing composite holding one
//!     `DatePicker` + one `TimePicker` (owned by the sibling date-picker /
//!     time-picker cards) over the same combined `Signal<DT>`;
//!   - `pub fn date_time_picker(selected: Signal<DT>) -> DateTimePicker` — the
//!     free-fn constructor (mirroring `pub fn segmented_control(...)` /
//!     `pub fn chip(...)`), where `DT` is the editable date/time value type
//!     OWNED BY the sibling picker cards (NOT the format-only
//!     `openapp_i18n::format::DateTime`);
//!   - `pub fn on_change(...)` — the builder that registers the change callback
//!     fired when the recomposed `DT` is written back;
//! plus `src/lib.rs` `pub mod date_time_picker;` and the crate-root
//! `pub use date_time_picker::{date_time_picker, DateTimePicker};` near the
//! `:530` picker re-export neighborhood. Reverting the module / re-exports
//! re-REDs every assertion below.
//!
//! AxRole note: the composite publishes `AxRole::Generic` (the `ChipGroup`
//! precedent); the date / time halves carry their own roles from their cards.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `main`; RED by design, flips GREEN ONLY
//! when the datetime-picker card lands the real wiring (read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the
//! point").
//!
//! # Registry
//!
//! `docs/build/phase6.3-PickersVisualControls/INDEX.md` (RED-test registry;
//! entry datetime-picker). Sibling shape:
//! `tests/spec_red_p61_icon_widget_surface.rs`.

#![forbid(unsafe_code)]

use std::fs;

/// Read a crate-relative source file, returning the empty string if it does not
/// exist yet (the greenfield case — a missing file IS the absence the gap asserts).
fn read_crate_src(rel: &str) -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push('/');
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip Rust line + block comments so a doc-comment occurrence can not
/// false-green a source-presence guard (AP#15 idiom).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse ASCII whitespace runs to a single space (robust to rustfmt wrapping).
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped + normalized `src/date_time_picker.rs` (empty until it exists).
fn date_time_picker_src_code() -> String {
    normalize_ws(&strip_comments(&read_crate_src("src/date_time_picker.rs")))
}

/// Comment-stripped + normalized `src/lib.rs`.
fn lib_src_code() -> String {
    normalize_ws(&strip_comments(&read_crate_src("src/lib.rs")))
}

// SPEC-RED (a): the `DateTimePicker` composite widget struct exists.
#[test]
fn datetime_picker_struct_is_declared_per_phase6_3() {
    let src = date_time_picker_src_code();
    assert!(
        src.contains("pub struct DateTimePicker"),
        "phase6.3 p63-05 (datetime-picker) requires a `pub struct DateTimePicker` composite widget in \
         `crates/openapp-widgets/src/date_time_picker.rs` — the self-managing container that owns \
         one DatePicker + one TimePicker over a single combined `Signal<DT>` (modeled on \
         ChipGroup `src/chip/group.rs` / SegmentedControl `src/segmented_control/mod.rs`). \
         Absent today (checked comment-stripped). Land card p63-05 (datetime-picker)."
    );
}

// SPEC-RED (b): the `date_time_picker(...)` free-fn constructor exists.
#[test]
fn date_time_picker_free_fn_is_declared_per_phase6_3() {
    let src = date_time_picker_src_code();
    assert!(
        src.contains("pub fn date_time_picker("),
        "phase6.3 p63-05 (datetime-picker) requires a `date_time_picker(selected: Signal<DT>) -> \
         DateTimePicker` free-fn constructor in `src/date_time_picker.rs` (mirroring \
         `pub fn segmented_control(...)` / `pub fn chip(...)`; DT = the editable date/time value \
         type OWNED BY the sibling date-picker/time-picker cards, NOT the format-only \
         `openapp_i18n::format::DateTime`). Absent today (checked comment-stripped). \
         Land card p63-05 (datetime-picker)."
    );
}

// SPEC (c), INVERTED by owner ruling #1 (audit 2026-09, A6-15): NO
// `on_change(...)` builder — the bound `selected` Signal IS the change channel.
//
// Re-pointed (S10, main-green R4 §8) per `docs/datetime-selection-binding.md`:
// "Its hosted DatePicker and TimePicker receive writable `SignalBinding`
// projections of `date` and `time`." / "A field write modifies the current
// parent value, preserving its other field." / "Removed from DateTimePicker:
// … Forward recomposition and reverse reconciliation." The composite no longer
// recomposes + `self.selected.set(next)`s — each half writes its field
// THROUGH a `selected.project(..)` binding into the one canonical cell. The
// witness pins that binding as the change channel: BOTH halves must be
// constructed over a projection of `selected` (one `.date`, one `.time`), and
// no private half-value cell / bridge effect may resurface.
#[test]
fn datetime_picker_has_no_on_change_builder_per_owner_ruling_1() {
    let src = date_time_picker_src_code();
    assert!(
        !src.contains("pub fn on_change("),
        "owner ruling #1: `DateTimePicker` must NOT expose an `on_change(...)` callback \
         builder — the halves write their field through a binding into the bound \
         `selected` Signal (observe it with an `effect`). A resurrected builder re-REDs this."
    );
    let projections = src.matches("selected.project(").count();
    assert!(
        projections >= 2,
        "owner ruling #1 / datetime-selection-binding.md: both hosted halves must be \
         constructed over a `selected.project(..)` field binding into the ONE canonical \
         `Signal<DateTime>` — the change channel that replaced the callback; found {projections}"
    );
    assert!(
        src.contains("value.date = date") && src.contains("value.time = time"),
        "datetime-selection-binding.md: the two projections write `date` and `time` \
         back into the parent value (`value.date = date` / `value.time = time`), \
         preserving the sibling field"
    );
    assert!(
        !src.contains("date_signal:") && !src.contains("time_signal:"),
        "datetime-selection-binding.md removed the two independently writable half-value \
         signals; a resurrected `date_signal` / `time_signal` field re-REDs this"
    );
}

// SPEC-RED (d): lib.rs declares the module + re-exports `date_time_picker` + `DateTimePicker`.
#[test]
fn lib_reexports_datetime_picker_per_picker_neighborhood_precedent() {
    let src = lib_src_code();
    let has_mod = src.contains("pub mod date_time_picker");
    let reexports = src.contains("pub use date_time_picker::");
    assert!(
        has_mod && reexports,
        "phase6.3 p63-05 (datetime-picker) requires `src/lib.rs` to `pub mod date_time_picker;` and \
         `pub use date_time_picker::{{date_time_picker, DateTimePicker}};` near the picker \
         re-export neighborhood (`pub use chip::{{...}};` lib.rs:530 / \
         `pub use segmented_control::{{...}};` lib.rs:532). \
         Today: pub-mod-date_time_picker={has_mod}, reexports={reexports} (checked \
         comment-stripped). Land card p63-05 (datetime-picker)."
    );
}
