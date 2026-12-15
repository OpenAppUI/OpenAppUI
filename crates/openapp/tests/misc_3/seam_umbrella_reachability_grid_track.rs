//! **`GridTrack` umbrella + prelude reachability witness (public-surface gate,
//! Doctrine rule 9).** Confirmed api-gap.
//!
//! ─────────────────────────────────────────────────────────────────────────
//! Gap (re-derived on HEAD):
//!   - `Grid::columns` / `Grid::rows` (`openapp-widgets/src/grid.rs`) require a
//!     `Vec<GridTrack>` where `GridTrack` is `openapp_layout::GridTrack` (the
//!     `#[non_exhaustive]` `Px`/`Fr`/`Auto`/`MinMax` track enum,
//!     `openapp-layout/src/layout_ctx.rs`). The `grid()` / `Grid` builder is
//!     re-exported from the widget crate root AND the umbrella root AND the
//!     prelude — but `GridTrack`, the ONLY companion type its column/row
//!     builders name, was re-exported from NEITHER `openapp_widgets` NOR the
//!     `openapp` umbrella root NOR the `openapp::prelude`. An umbrella-only app
//!     could name `Grid` / `grid()` but could NOT construct the `Vec<GridTrack>`
//!     its two load-bearing builders demand — the builder is unusable from the
//!     umbrella alone.
//!
//! Verified RED on HEAD: `cargo test -p openapp --test
//! seam_umbrella_reachability_grid_track` → E0412/E0433 unresolved `GridTrack`
//! through `openapp::prelude::*` AND `openapp::` (both umbrella sites).
//!
//! Band-aid-immune observable (AP#15): COMPILE-as-assertion (the canonical
//! `seam_umbrella_reachability_window_size.rs` / `_spring.rs` shape). The type
//! is imported ONLY through the umbrella (`use openapp::prelude::*;` and
//! `openapp::GridTrack`) with NO `openapp_layout` / `openapp_widgets` import
//! anywhere in this file — a band-aid that re-exported the symbol locally is
//! forbidden by the file's import discipline. The `Vec<GridTrack>` is BUILT and
//! FED to the REAL `Grid::columns` / `Grid::rows` builders, so the assertion
//! pins that the re-exported `GridTrack` is the SAME type those builders accept
//! (a mis-typed placeholder fails to bind). Constructing the value-only enum +
//! the `Grid` node touches NO signal runtime, so this is compile-only — no
//! `Runtime` scope, no thread-affinity worker (mirrors the window-size / spring
//! siblings).
//!
//! Greenability trace: the green is the three-edit forward — (1)
//! `openapp-widgets/src/lib.rs` adds `pub use openapp_layout::GridTrack;` beside
//! the `pub use grid::{grid, Grid};` re-export; (2) the umbrella crate-root adds
//! `GridTrack` to the `pub use openapp_layout::{AlignItems, JustifyContent};`
//! re-export (the AlignItems/JustifyContent precedent — both are layout enums
//! named in `Row`/`Grid` builder signatures); (3) the umbrella prelude
//! `pub use crate::{…}` block gains `GridTrack`. Reverting ANY of the three
//! re-exports re-REDs this file.
//!
//! AP#18 revert-replay: delete `GridTrack` from the umbrella crate-root
//! re-export OR the prelude entry → this file re-REDs (E0412/E0433 unresolved
//! through `openapp::prelude::*` / `openapp::`).
//!
//! DO NOT delete, DO NOT `#[ignore]`, DO NOT weaken/invert the assertions.
//! ─────────────────────────────────────────────────────────────────────────

#![forbid(unsafe_code)]

// The ONLY grid-surface import. NO `use openapp_layout::…` / `use
// openapp_widgets::…` for these names anywhere in this file — the umbrella
// prelude must carry the whole surface (Doctrine rule 9, the two-crate +
// prelude reachability gate).
use openapp::prelude::*;

/// Compile-only reachability: `GridTrack` resolves through `openapp::prelude::*`
/// and is the SAME type the `Grid::columns`/`Grid::rows` builders accept. The
/// body never runs (value-only enum + node construction touches no signal
/// runtime), so there is no `Runtime` scope and no thread-affinity worker — the
/// assertion is "this file compiles".
///
/// (`grid()` / `Grid` themselves are re-exported at the umbrella ROOT but are
/// NOT preluded — a pre-existing, separate matter outside this card. This card
/// preludes `GridTrack` alongside its `AlignItems`/`JustifyContent` siblings, so
/// the builder INPUT type is the load-bearing pin here; the builder is named at
/// the crate root.)
#[test]
fn seam_umbrella_grid_track_resolves_through_prelude() {
    // `GridTrack` resolves UNQUALIFIED through the prelude glob, with all four
    // `#[non_exhaustive]` v0.1 variants nameable (a name-only placeholder with a
    // different variant set fails to construct these).
    let columns: Vec<GridTrack> = vec![
        GridTrack::Px(50.0),
        GridTrack::Fr(1.0),
        GridTrack::Auto,
        GridTrack::MinMax(Box::new(GridTrack::Px(20.0)), Box::new(GridTrack::Fr(1.0))),
    ];
    let rows: Vec<GridTrack> = vec![GridTrack::Px(24.0), GridTrack::Auto];

    // The prelude-resolved `GridTrack` is the SAME type the REAL `grid()`
    // builder accepts — feeding it to `Grid::columns` / `Grid::rows` pins the
    // type identity (a mis-typed re-export fails to bind at this call site).
    let _g: openapp::Grid = openapp::grid().columns(columns).rows(rows);
}

/// Companion: `GridTrack` ALSO resolves at the umbrella CRATE ROOT
/// (`openapp::GridTrack`), not only through the prelude glob — the crate-root
/// half of the two-step re-export shape. Compile-only; no signal runtime.
#[test]
fn seam_umbrella_grid_track_resolves_at_crate_root() {
    let columns: Vec<openapp::GridTrack> =
        vec![openapp::GridTrack::Px(50.0), openapp::GridTrack::Auto];
    let _g: openapp::Grid = openapp::grid().columns(columns);
}
