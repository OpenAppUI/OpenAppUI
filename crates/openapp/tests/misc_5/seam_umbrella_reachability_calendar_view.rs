//! **Phase 6.3 (phase6.3-PickersVisualControls) — `CalendarView` umbrella +
//! prelude reachability witness (public-surface gate, Doctrine rule 9).**
//!
//! ─────────────────────────────────────────────────────────────────────────
//! //! INTENTIONAL RED — EXPECTED TO FAIL until phase6.3-PickersVisualControls
//!     p63-02 (calendar-header-keyboard-a11y).
//!
//! Gap (re-derived on HEAD b6253acc):
//!   - `crates/openapp/src/lib.rs:701` `pub use openapp_widgets::{…}` re-exports
//!     the widgets surface (`radio_group, RadioGroup, …`) at the umbrella crate
//!     root; there is NO `calendar_view` / `CalendarView` / `CalendarDate` in
//!     that block.
//!   - `crates/openapp/src/lib.rs:1390` `pub mod prelude { … }` (the DISTINCT
//!     prelude block, `pub use crate::{…}` at :1409) has no calendar entry
//!     either.
//! Verified RED on HEAD: `cargo test -p openapp --test
//! seam_umbrella_reachability_calendar_view` → E0433/E0425 unresolved
//! `CalendarDate` / `CalendarView` / `calendar_view` through `openapp::prelude::*`
//! AND `openapp::` (both umbrella sites).
//!
//! Why RED right now: `openapp::prelude::{calendar_view, CalendarView,
//! CalendarDate}` and `openapp::{…}` do not resolve — this file imports them
//! through `use openapp::prelude::*;` ONLY (the umbrella alone; NO
//! `openapp_widgets` / `openapp_widget` import for these names anywhere), so it
//! FAILS TO COMPILE until BOTH umbrella sites land. This is the prelude half of
//! the public surface a widgets-crate test CANNOT pin (that crate is a
//! dependency of this umbrella — naming `openapp::prelude::*` there is a
//! dependency cycle).
//!
//! Band-aid-immune observable (AP#15): COMPILE-as-assertion + a REAL downstream
//! effect. The surface is imported via the umbrella prelude glob with NO
//! `openapp_widget`/`openapp_widgets` re-export inside this file — the canonical
//! `seam_umbrella_reachability_window_size.rs` shape. A band-aid that
//! re-exported the symbols locally is forbidden by the file's import discipline.
//! Beyond mere name-resolution, `calendar_view()` must construct a REAL widget
//! that publishes `AxRole::ListBox` (a name-only stub returning `None` from
//! `Widget::accessibility` would fail the assertion) — so the green requires the
//! genuine widget, not a placeholder type alias. The only green is the genuine
//! two-step umbrella forward (crate-root `pub use openapp_widgets::…` + prelude
//! `pub use crate::…`) on top of a real `CalendarView` impl.
//!
//! Thread affinity (greenability): `Signal::new` calls `assert_main_thread()`
//! (`crates/openapp-signals/src/runtime.rs:42`) and the process-wide
//! `static MAIN: OnceLock<ThreadId>` (runtime.rs:44, ARCH §4.3) is captured on
//! the FIRST signal-touching libtest worker; any later signal test on a
//! different worker trips the debug-assert. Every body here that constructs a
//! `Signal` / builds the widget therefore routes through the inlined `on_main()`
//! worker — the same convention as `seam_api_stability_reexport_surface.rs`.
//! Without this the witness would green-then-panic (un-greenable), not green.
//!
//! AP#18 revert-replay: delete the umbrella crate-root re-export OR the prelude
//! entry for `calendar_view`/`CalendarView`/`CalendarDate` → this file re-REDs
//! (E0432/E0425 unresolved import through `openapp::prelude::*` / `openapp::`).
//!
//! DO NOT delete, DO NOT `#[ignore]`, DO NOT weaken/invert the assertions.
//! Registry: docs/build/phase6.3-PickersVisualControls/INDEX.md.
//! ─────────────────────────────────────────────────────────────────────────

#![forbid(unsafe_code)]

// The ONLY calendar-surface import. NO `use openapp_widgets::…` / `use
// openapp_widget::…` for these names anywhere in this file — the umbrella
// prelude must carry the whole surface (Doctrine rule 9, the two-crate +
// prelude reachability gate).
use openapp::prelude::*;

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
// `seam_api_stability_reexport_surface.rs`.
// ─────────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

/// The calendar surface resolves through `openapp::prelude::*` and constructs a
/// real, bindable `CalendarView` (publishing its a11y node), not a name-only
/// stub. `Signal` is already on the umbrella prelude.
///
/// The body runs on the main-thread worker (signal affinity). Compilation pins
/// the umbrella PRELUDE half of the public surface; the runtime assertion pins
/// the REAL downstream effect (a constructed widget that publishes
/// `AxRole::ListBox`), so a placeholder type alias cannot green it.
#[test]
fn calendar_view_surface_resolves_through_prelude() {
    on_main(|| {
        // `CalendarDate` (the bound date value), `calendar_view` (free fn), and
        // `CalendarView` (builder type) all resolve UNQUALIFIED through the
        // prelude.
        let selected: Signal<CalendarDate> = Signal::new(CalendarDate::from_ymd(2026, 4, 1));

        // The free-fn constructor builds the real widget — the `Signal<T>`
        // consuming → `Self` idiom (mirrors `radio_group(selected)`).
        let cal = calendar_view(selected.clone());
        let node = <CalendarView as openapp::Widget>::accessibility(&cal)
            .expect("calendar-view — prelude calendar_view() builds a real CalendarView");
        assert_eq!(
            node.role,
            openapp_a11y::AxRole::ListBox,
            "calendar-view — the prelude-reachable free fn constructs the real \
             widget (AxRole::ListBox)"
        );

        // The builder type is also prelude-reachable via its `new` constructor.
        let _via_type: CalendarView = CalendarView::new(selected);
    });
}

/// Companion: the same names ALSO resolve at the umbrella CRATE ROOT
/// (`openapp::CalendarView` / `openapp::calendar_view` / `openapp::CalendarDate`),
/// not only through the prelude glob — the crate-root `pub use openapp_widgets::…`
/// half of the two-step re-export shape. The body runs on the same main-thread
/// worker (signal affinity).
#[test]
fn calendar_view_surface_resolves_at_crate_root() {
    on_main(|| {
        let selected = openapp::Signal::new(openapp::CalendarDate::from_ymd(2026, 4, 1));
        let _cal: openapp::CalendarView = openapp::calendar_view(selected);
    });
}
