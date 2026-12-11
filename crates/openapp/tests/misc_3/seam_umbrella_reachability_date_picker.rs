//! **Phase 6.3 (phase6.3-PickersVisualControls) — `DatePicker` umbrella +
//! prelude reachability witness (public-surface gate, Doctrine rule 9).**
//!
//! ─────────────────────────────────────────────────────────────────────────
//! //! INTENTIONAL RED — EXPECTED TO FAIL until phase6.3-PickersVisualControls
//!     date-picker.
//!
//! Gap (re-derived on HEAD b6253acc):
//!   - `crates/openapp-widgets/src/lib.rs` has NO `mod date_picker;` and NO
//!     `pub use date_picker::{date_picker, DatePicker};` line beside the other
//!     widget re-exports (`grep -rnE "date_picker|DatePicker"
//!     crates/openapp-widgets/src/lib.rs` → empty; the module file is absent),
//!     so `openapp_widgets::{date_picker, DatePicker}` do not resolve.
//!   - `crates/openapp/src/lib.rs:785` `pub use openapp_widgets::{ Breadcrumb,
//!     ChevronPosition, Combobox, … }` (the P4.15 Breadcrumb/Combobox/
//!     DisclosureGroup top-level block — the picker neighborhood the p63-03 card
//!     extends at `~:785`) does NOT carry `date_picker` / `DatePicker`
//!     (`grep -nE "date_picker|DatePicker" crates/openapp/src/lib.rs` → empty).
//!   - `crates/openapp/src/lib.rs:1390` `pub mod prelude { … }` (the DISTINCT
//!     prelude block, `pub use crate::{…}`) has NO date-picker entry either; the
//!     matching P4.15 prelude line at `:1475` (`pub use crate::{ Breadcrumb,
//!     ChevronPosition, Combobox, … }` — the p63-03 card's `~:1476` extension
//!     site) carries no picker.
//! Verified RED on HEAD: `cargo test -p openapp --test
//! seam_umbrella_reachability_date_picker` → E0432/E0433/E0425 unresolved
//! `DatePicker` / `date_picker` / `CalendarDate` through `openapp::` AND
//! `openapp::prelude::*` (both umbrella sites + the sibling `CalendarDate` value
//! type the picker binds).
//!
//! ## COMPILE-IS-THE-ASSERTION (dual-site umbrella reachability)
//!
//! Precedent (the brief names it): `seam_umbrella_reachability_calendar_view.rs`
//! (`:131` the `use openapp::prelude::*;` fn / `:161` the crate-root `openapp::`
//! fn). This file mirrors that two-function shape so a TOP-LEVEL-ONLY add cannot
//! false-green the prelude half:
//!
//!   - `date_picker_surface_resolves_through_prelude` — opens a
//!     `use openapp::prelude::*;` glob scope and names BOTH `DatePicker` (the
//!     builder type) AND `date_picker` (the free fn, BUILT — `date_picker(
//!     Signal::new(CalendarDate::from_ymd(2026, 4, 1)))`) THROUGH that glob. This
//!     pins the PRELUDE BLOCK BODY specifically: the symbols must resolve THROUGH
//!     the prelude glob, so a top-level-only add (crate root but NOT the
//!     `pub mod prelude` block) leaves this fn RED. The prelude-glob scope is its
//!     own fn body exactly so a crate-root-only add can't satisfy it.
//!   - `date_picker_surface_resolves_at_crate_root` — names the SAME symbols
//!     fully-qualified at the umbrella CRATE ROOT (`openapp::DatePicker` /
//!     `openapp::date_picker`), pinning the top-level `pub use openapp_widgets::…`
//!     half of the two-step re-export.
//!
//! Both functions FAIL TO COMPILE today (neither `DatePicker` nor `date_picker`
//! exists at either umbrella site, nor in the widgets crate; `CalendarDate` — the
//! bound civil-date value owned by the sibling p63-01 calendar-view card — is also
//! absent today). The witness imports these names ONLY through the umbrella globs
//! (`openapp::` / `openapp::prelude::*`).
//!
//! ## Band-aid-immune observable (AP#15)
//!
//! Beyond mere name-resolution, `date_picker()` must construct a REAL widget that
//! publishes `AxRole::ComboBox` (the closed-trigger field role the p63-03 card
//! reuses — NO a11y-crate change). A name-only stub returning `None` from
//! `Widget::accessibility` — or a placeholder type alias — would FAIL the
//! assertion. So the green requires the genuine self-managing widget, not a
//! placeholder type. The ONLY date-picker imports in this file are the umbrella
//! globs (`use openapp::*` is NOT used — every symbol is reached via
//! `openapp::prelude::*` or the fully-qualified `openapp::` path). There is NO
//! `use openapp_widgets::…` / `use openapp_widget::…` for these names anywhere —
//! the umbrella alone (the v0.1 stable boundary per ARCH §3 + SA24/SA25 + Doctrine
//! rule 9) must carry the whole surface. A band-aid that re-exported the symbols
//! locally is forbidden by the file's import discipline; the only green is the
//! genuine two-step umbrella forward: the widgets-crate `pub use date_picker::{…}`
//! + crate-root `pub use openapp_widgets::{…, date_picker, DatePicker}` (`~:785`
//! block) AND prelude `pub use crate::{…, date_picker, DatePicker}`
//! (`pub mod prelude`).
//!
//! `CalendarDate` is the date-picker's BOUND value type (its popup hosts a
//! `CalendarView` over the SAME `Signal<CalendarDate>` — p63-03 card § Blast
//! radius). It is owned by the sibling p63-01 calendar-view card, on which p63-03
//! DEPENDS (INDEX Wave 3 / Dependencies: "Hosts `CalendarView` over its shared
//! `Signal<CalendarDate>`"). Binding `Signal<CalendarDate>` here therefore matches
//! the planned wiring — the maker MUST bind the same civil type so the shared-
//! signal write-back greens — NOT an improper coupling to an unrelated card.
//!
//! ## Thread affinity (greenability)
//!
//! `Signal::new` calls `assert_main_thread()`
//! (`crates/openapp-signals/src/runtime.rs:42`) and the process-wide
//! `static MAIN: OnceLock<ThreadId>` (runtime.rs:44, ARCH §4.3) is captured on the
//! FIRST signal-touching libtest worker; any later signal test on a different
//! worker trips the debug-assert. Every body here that constructs a `Signal` /
//! builds the widget therefore routes through the inlined `on_main()` worker — the
//! same convention as `seam_umbrella_reachability_calendar_view.rs` /
//! `seam_api_stability_reexport_surface.rs`. Without this the witness would
//! green-then-panic (un-greenable), not green.
//!
//! ## AP#18 revert-replay
//!
//! Remove EITHER umbrella site after they land:
//!   - drop `date_picker` / `DatePicker` from the crate-root
//!     `pub use openapp_widgets::{…}` block → `..._at_crate_root` re-REDs
//!     (E0432 / E0425 unresolved through `openapp::`); `..._through_prelude` ALSO
//!     re-REDs (the prelude forwards from the crate root via `pub use crate::…`).
//!   - drop ONLY the prelude-block `pub use crate::{…, date_picker, DatePicker}`
//!     (keeping the top-level re-export) → `..._through_prelude` re-REDs
//!     (E0432 / E0425 unresolved through `openapp::prelude::*`) while the crate-
//!     root fn STAYS GREEN — proving the prelude half is pinned independently of
//!     the crate-root half, so a top-level-only add cannot false-green.
//!   - revert `date_picker()`'s `Widget::accessibility` to return `None` →
//!     BOTH fns re-RED at the role assertion (a name-only stub cannot green).
//!
//! DO NOT delete, DO NOT `#[ignore]`, DO NOT weaken/invert the assertions.
//! Registry: docs/build/phase6.3-PickersVisualControls/INDEX.md.
//! ─────────────────────────────────────────────────────────────────────────

#![forbid(unsafe_code)]

// NO `use openapp_widgets::…` / `use openapp_widget::…` for the date-picker
// names anywhere in this file — the umbrella (crate root + prelude) must carry
// the whole surface (Doctrine rule 9, the two-crate + prelude reachability gate).
// There is deliberately NO file-level `use openapp::*;` either: the prelude glob
// lives INSIDE the `..._through_prelude` fn body (so the prelude half is pinned
// independently — a top-level-only add leaves that fn RED), and the crate-root fn
// names every symbol fully-qualified (`openapp::…`).

// ─────────────────────────────────────────────────────────────────────────
// Main-thread worker (thread-affinity convention).
//
// `Signal::new` (and any umbrella type that transitively touches the signal
// runtime) asserts the main thread and pins `static MAIN: OnceLock<ThreadId>`
// to the first signal-touching libtest worker; subsequent signal tests on a
// different worker trip the `debug_assert_eq!` in
// `crates/openapp-signals/src/runtime.rs`. Routing every signal-constructing
// body through a single dedicated worker keeps all of them on ONE thread.
// Inlined (not a shared `tests/common/` module) to match the sibling
// `seam_umbrella_reachability_calendar_view.rs`.
// ─────────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

/// The date-picker surface resolves THROUGH `openapp::prelude::*` and the free fn
/// constructs a REAL, bindable `DatePicker` (publishing its a11y node), not a
/// name-only stub. `Signal` is already on the umbrella prelude; `CalendarDate` —
/// the bound civil-date value — reaches the prelude via the sibling calendar-view
/// card's prelude re-export (p63-03 depends on it).
///
/// The body runs on the main-thread worker (signal affinity). Compilation pins
/// the umbrella PRELUDE half of the public surface; the runtime assertion pins the
/// REAL downstream effect (a constructed widget that publishes `AxRole::ComboBox`),
/// so a placeholder type alias cannot green it. The prelude-glob scope is its own
/// fn body so a TOP-LEVEL-ONLY add leaves this fn RED.
#[test]
fn date_picker_surface_resolves_through_prelude() {
    use openapp::prelude::*;

    on_main(|| {
        // `CalendarDate` (the bound date value), `date_picker` (free fn), and
        // `DatePicker` (builder type) all resolve UNQUALIFIED through the prelude.
        let selected: Signal<Option<CalendarDate>> =
            Signal::new(Some(CalendarDate::from_ymd(2026, 4, 1)));

        // The free-fn constructor builds the real widget — the `Signal<T>`
        // consuming → `Self` builder idiom (mirrors `calendar_view(selected)`).
        let picker: DatePicker = date_picker(selected);

        let node = <DatePicker as openapp::Widget>::accessibility(&picker)
            .expect("date-picker — prelude date_picker() builds a real DatePicker");
        assert_eq!(
            node.role,
            openapp_a11y::AxRole::ComboBox,
            "date-picker — the prelude-reachable free fn constructs the real \
             widget (AxRole::ComboBox, the closed-trigger field role)"
        );
    });
}

/// Companion: the SAME names ALSO resolve at the umbrella CRATE ROOT
/// (`openapp::DatePicker` / `openapp::date_picker` / `openapp::CalendarDate`), not
/// only through the prelude glob — the crate-root `pub use openapp_widgets::…` half
/// of the two-step re-export shape. A top-level-only add greens THIS fn but not
/// `..._through_prelude` (the prelude block is pinned independently above). The
/// body runs on the same main-thread worker (signal affinity).
#[test]
fn date_picker_surface_resolves_at_crate_root() {
    on_main(|| {
        let selected = openapp::Signal::new(Some(openapp::CalendarDate::from_ymd(2026, 4, 1)));
        let _picker: openapp::DatePicker = openapp::date_picker(selected);
    });
}
