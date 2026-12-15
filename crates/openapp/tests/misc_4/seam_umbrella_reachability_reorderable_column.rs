//! **P3 — `reorderable_column` umbrella + prelude reachability witness
//! (public-surface gate, Doctrine rule 9 — reachability is BOTH crates).**
//!
//! ─────────────────────────────────────────────────────────────────────────
//! INTENTIONAL RED (at HEAD before P3's umbrella wiring) — EXPECTED TO FAIL
//! until the P3 card folds `reorderable_column` / `ReorderableColumn` into
//! BOTH umbrella re-export sites of `crates/openapp/src/lib.rs`.
//!
//! # Why RED before P3
//!
//! P2 landed the widget in `crates/openapp-widgets` and re-exported it at that
//! crate's root (`pub use reorderable_column::{reorderable_column,
//! ReorderableColumn};`). But the UMBRELLA (`crates/openapp`) does not yet
//! re-export it — neither at the crate root (`pub use openapp_widgets::{ …
//! reorderable_column, ReorderableColumn … };`) nor in the DISTINCT
//! `pub mod prelude { … }` block. So through the v0.1 stable boundary — the
//! umbrella alone (ARCH §3 + Doctrine rule 9) — `openapp::reorderable_column`
//! and `openapp::prelude::reorderable_column` DO NOT RESOLVE. A consumer that
//! depends only on `openapp` (the layering rule every `examples/*` follows)
//! cannot name the widget. This witness pins the gap and greens when the
//! two-step forward lands.
//!
//! # COMPILE-IS-THE-ASSERTION (dual-site umbrella reachability)
//!
//! Precedent: `seam_umbrella_reachability_date_picker.rs` (`:191` the
//! `use openapp::prelude::*;` fn / `:221` the crate-root `openapp::` fn) and
//! `seam_umbrella_reachability_calendar_view.rs`. This file mirrors that
//! two-function shape so a TOP-LEVEL-ONLY add cannot false-green the prelude
//! half:
//!
//!   - `reorderable_column_surface_resolves_through_prelude` — opens a
//!     `use openapp::prelude::*;` glob scope and names `reorderable_column`
//!     (free fn, BUILT), `ReorderableColumn` (builder type), plus the row-view
//!     helper `container` and the `Widget` trait, all THROUGH that glob. This
//!     pins the PRELUDE BLOCK BODY specifically: a top-level-only add (crate
//!     root but NOT the `pub mod prelude` block) leaves this fn RED because the
//!     prelude glob would still not carry `reorderable_column` /
//!     `ReorderableColumn`. The prelude-glob scope is its OWN fn body exactly
//!     so a crate-root-only add can't satisfy it.
//!   - `reorderable_column_surface_resolves_at_crate_root` — names the SAME
//!     symbols fully-qualified at the umbrella CRATE ROOT
//!     (`openapp::reorderable_column` / `openapp::ReorderableColumn`), pinning
//!     the top-level `pub use openapp_widgets::…` half of the two-step
//!     re-export.
//!
//! Both functions FAIL TO COMPILE at HEAD (neither `reorderable_column` nor
//! `ReorderableColumn` resolves at either umbrella site). The witness imports
//! these names ONLY through the umbrella globs (`openapp::` /
//! `openapp::prelude::*`) — there is deliberately NO `use openapp_widgets::…`
//! / `use openapp_widget::…` for these names anywhere, so the umbrella alone
//! (the v0.1 stable boundary) must carry the whole surface.
//!
//! # Band-aid-immune observable (AP#15)
//!
//! Beyond mere name-resolution, the free fn must construct a REAL widget:
//! `Widget::type_name(&list)` must equal `"ReorderableColumn"`. A name-only
//! stub / placeholder type alias could resolve the import yet fail this
//! assertion, so the green requires the genuine widget, not a placeholder.
//!
//! # Thread affinity (greenability)
//!
//! `Signal::new` calls `assert_main_thread()`
//! (`crates/openapp-signals/src/runtime.rs`) and pins the process-wide
//! `static MAIN` to the FIRST signal-touching libtest worker; a later signal
//! test on a different worker trips the debug-assert. Every body that
//! constructs a `Signal` / builds the widget therefore routes through the
//! inlined `on_main()` singleton worker — the convention
//! `seam_umbrella_reachability_date_picker.rs` /
//! `seam_umbrella_reachability_calendar_view.rs` use. Without this the witness
//! would green-then-panic (un-greenable), not green.
//!
//! # AP#18 revert-replay
//!
//! After the P3 wiring lands:
//!   - drop `reorderable_column` / `ReorderableColumn` from the crate-root
//!     `pub use openapp_widgets::{…}` block → `..._at_crate_root` re-REDs
//!     (E0432 / E0425 unresolved through `openapp::`); `..._through_prelude`
//!     ALSO re-REDs (the prelude forwards from the crate root via
//!     `pub use crate::…`).
//!   - drop ONLY the prelude-block `pub use crate::{reorderable_column,
//!     ReorderableColumn}` (keeping the top-level re-export) →
//!     `..._through_prelude` re-REDs while the crate-root fn STAYS GREEN —
//!     proving the prelude half is pinned independently of the crate-root
//!     half, so a top-level-only add cannot false-green.
//!
//! DO NOT delete, DO NOT `#[ignore]`, DO NOT weaken/invert the assertions.
//! ─────────────────────────────────────────────────────────────────────────

#![forbid(unsafe_code)]

// NO `use openapp_widgets::…` / `use openapp_widget::…` for the
// reorderable-column names anywhere in this file — the umbrella (crate root +
// prelude) must carry the whole surface (Doctrine rule 9, the two-crate +
// prelude reachability gate). There is deliberately NO file-level
// `use openapp::*;` either: the prelude glob lives INSIDE the
// `..._through_prelude` fn body (so the prelude half is pinned independently —
// a top-level-only add leaves that fn RED), and the crate-root fn names every
// symbol fully-qualified (`openapp::…`).

// ─────────────────────────────────────────────────────────────────────────
// Main-thread worker (thread-affinity convention).
//
// `Signal::new` asserts the main thread and pins `static MAIN` to the first
// signal-touching libtest worker; subsequent signal tests on a different
// worker trip the `debug_assert_eq!` in `crates/openapp-signals/src/runtime`.
// Routing every signal-constructing body through a single dedicated worker
// keeps them all on ONE thread. Inlined (not a shared `tests/common/` module)
// to match the sibling `seam_umbrella_reachability_date_picker.rs`.
// ─────────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

/// The reorderable-column surface resolves THROUGH `openapp::prelude::*` and
/// the free fn constructs a REAL, bindable `ReorderableColumn` (a genuine
/// widget whose `type_name()` is `"ReorderableColumn"`), not a name-only stub.
/// `Signal` / `container` / `Widget` are already on the umbrella prelude; the
/// P3 wiring folds `reorderable_column` / `ReorderableColumn` in beside them.
///
/// The body runs on the main-thread worker (signal affinity). Compilation pins
/// the umbrella PRELUDE half of the public surface; the runtime assertion pins
/// the REAL downstream widget. The prelude-glob scope is its own fn body so a
/// TOP-LEVEL-ONLY add leaves this fn RED.
#[test]
fn reorderable_column_surface_resolves_through_prelude() {
    use openapp::prelude::*;

    on_main(|| {
        // A backing `Signal<Vec<T>>` with a stable per-item key.
        let items: Signal<Vec<u64>> = Signal::new(vec![1_u64, 2, 3]);

        // `reorderable_column` (free fn) + `ReorderableColumn` (builder type)
        // + `container` (the row-view helper) all resolve UNQUALIFIED through
        // the prelude glob. The `(items, key, view)` shape mirrors `for_each`.
        let list: ReorderableColumn<u64> =
            reorderable_column(items, |it: &u64| *it, |_it: &u64| container()).row_height(30.0);

        // Band-aid-immune observable: the constructed value is the genuine
        // widget node, not a placeholder type alias.
        assert_eq!(
            <ReorderableColumn<u64> as Widget>::type_name(&list),
            "ReorderableColumn",
            "P3 — the prelude-reachable free fn constructs the real \
             ReorderableColumn widget"
        );
    });
}

/// Companion: the SAME names ALSO resolve at the umbrella CRATE ROOT
/// (`openapp::reorderable_column` / `openapp::ReorderableColumn`), not only
/// through the prelude glob — the crate-root `pub use openapp_widgets::…` half
/// of the two-step re-export shape. A top-level-only add greens THIS fn but not
/// `..._through_prelude` (the prelude block is pinned independently above). The
/// body runs on the same main-thread worker (signal affinity).
#[test]
fn reorderable_column_surface_resolves_at_crate_root() {
    on_main(|| {
        let items = openapp::Signal::new(vec![10_u64, 20, 30]);
        let _list: openapp::ReorderableColumn<u64> =
            openapp::reorderable_column(items, |it: &u64| *it, |_it: &u64| openapp::container());
    });
}
