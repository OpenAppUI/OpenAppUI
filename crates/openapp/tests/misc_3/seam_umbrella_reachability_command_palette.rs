//! **Card C · G5 — `command_palette` / `CommandPalette` umbrella + prelude
//! reachability witness (public-surface gate, Doctrine rule 9 — reachability is
//! BOTH crates).**
//!
//! ─────────────────────────────────────────────────────────────────────────
//! INTENTIONAL RED at pre-fix HEAD (before Card C's prelude wiring).
//!
//! # Why RED before the fix
//!
//! The umbrella CRATE ROOT already re-exports the P4.11 command-palette surface
//! (`pub use openapp_widgets::{command_palette, shortcut_palette, CommandPalette,
//! PaletteBody};`), but the DISTINCT `pub mod prelude { … }` block did NOT — so
//! `use openapp::prelude::*;` failed to find `command_palette` / `CommandPalette`
//! while every sibling command/menu widget free fn (`menu_button` / `dropdown` /
//! `wizard` / …) resolved. A consumer that imports the prelude alone (the
//! umbrella-only-import discipline every `examples/*` follows) could not name the
//! palette. This witness pins that prelude gap and greens when Card C folds the
//! four symbols into the prelude block.
//!
//! # COMPILE-IS-THE-ASSERTION (dual-site umbrella reachability, AP#15)
//!
//! Precedent: `seam_umbrella_reachability_reorderable_column.rs`. This file
//! mirrors that two-function shape so a TOP-LEVEL-ONLY add cannot false-green
//! the prelude half:
//!
//!   - `command_palette_surface_resolves_through_prelude` — opens a
//!     `use openapp::prelude::*;` glob scope and names `command_palette` (free
//!     fn, BUILT), `CommandPalette` (builder type), `PaletteBody`, and `Signal`
//!     / `Widget` all THROUGH that glob. This pins the PRELUDE BLOCK BODY
//!     specifically: at HEAD the crate root already carries the surface, so a
//!     crate-root fn would already be GREEN — the gap is the prelude, and the
//!     prelude-glob scope is its OWN fn body so only a prelude add satisfies it.
//!   - `command_palette_surface_resolves_at_crate_root` — names the SAME
//!     symbols fully-qualified at the umbrella CRATE ROOT
//!     (`openapp::command_palette` / `openapp::CommandPalette`), pinning the
//!     top-level `pub use openapp_widgets::…` half (already GREEN at HEAD, kept
//!     as a regression guard so a future top-level drop re-REDs).
//!
//! The names are imported ONLY through the umbrella globs (`openapp::` /
//! `openapp::prelude::*`) — there is deliberately NO `use openapp_widgets::…`
//! for them anywhere, so the umbrella alone (the v0.1 stable boundary) must
//! carry the whole surface.
//!
//! # Band-aid-immune observable (AP#15)
//!
//! Beyond name-resolution, the free fn must construct a REAL widget:
//! `Widget::type_name(&palette)` must equal `"CommandPalette"`. A name-only stub
//! / placeholder alias could resolve the import yet fail this assertion.
//!
//! # AP#18 revert-replay
//!
//! After Card C lands, drop ONLY the prelude-block
//! `pub use crate::{command_palette, shortcut_palette, CommandPalette,
//! PaletteBody};` line (keeping the top-level re-export) →
//! `..._through_prelude` re-REDs (E0425 through the glob) while the crate-root
//! fn stays conceptually green — proving the prelude half is pinned
//! independently, so a top-level-only add cannot false-green.
//!
//! # Thread affinity (greenability)
//!
//! `Signal::new` pins the process-wide main-thread sentinel to the first
//! signal-touching libtest worker; a later signal test on a different worker
//! trips the debug-assert. Every body that constructs a `Signal` / builds the
//! widget routes through the inlined `on_main()` singleton worker — the
//! convention the sibling reachability witnesses use.
//!
//! DO NOT delete, DO NOT `#[ignore]`, DO NOT weaken/invert the assertions.
//! ─────────────────────────────────────────────────────────────────────────

#![forbid(unsafe_code)]

// NO `use openapp_widgets::…` for the command-palette names anywhere — the
// umbrella (crate root + prelude) must carry the whole surface. The prelude
// glob lives INSIDE the `..._through_prelude` fn body so the prelude half is
// pinned independently; the crate-root fn names every symbol fully-qualified.

// ─── singleton main-thread worker (thread-affinity convention) ─────────────

use openapp_test_worker::on_main;

/// The command-palette surface resolves THROUGH `openapp::prelude::*` and the
/// free fn constructs a REAL, bindable `CommandPalette` (a genuine widget whose
/// `type_name()` is `"CommandPalette"`), not a name-only stub. `Signal` /
/// `Widget` are already on the umbrella prelude; Card C folds `command_palette`
/// / `shortcut_palette` / `CommandPalette` / `PaletteBody` in beside them.
///
/// The prelude-glob scope is its own fn body so a TOP-LEVEL-ONLY add (already
/// present at HEAD) leaves this fn RED.
#[test]
fn command_palette_surface_resolves_through_prelude() {
    use openapp::prelude::*;

    on_main(|| {
        let visible: Signal<bool> = Signal::new(false);

        // `command_palette` (free fn) + `CommandPalette` (builder type) resolve
        // UNQUALIFIED through the prelude glob. `PaletteBody` is named in a type
        // position below to pin it too.
        let palette: CommandPalette<String> = command_palette(visible);

        // Band-aid-immune observable: the constructed value is the genuine
        // widget node, not a placeholder type alias.
        assert_eq!(
            <CommandPalette<String> as Widget>::type_name(&palette),
            "CommandPalette",
            "G5 — the prelude-reachable free fn constructs the real \
             CommandPalette widget"
        );

        // Name `PaletteBody` + `shortcut_palette` through the glob so the
        // prelude carries the whole re-export line, not just the two headline
        // symbols. (`fn` items can't be assigned; a fn-pointer binding names it.)
        let _body_ty: Option<PaletteBody<String>> = None;
        let _sc: fn(Shortcut, CommandPalette<String>) -> CommandPalette<String> =
            shortcut_palette::<String>;
    });
}

/// Companion: the SAME names ALSO resolve at the umbrella CRATE ROOT
/// (`openapp::command_palette` / `openapp::CommandPalette`) — the crate-root
/// `pub use openapp_widgets::…` half. GREEN already at HEAD; kept as a
/// regression guard so a future top-level drop re-REDs.
#[test]
fn command_palette_surface_resolves_at_crate_root() {
    on_main(|| {
        let visible = openapp::Signal::new(false);
        let _palette: openapp::CommandPalette<String> = openapp::command_palette(visible);
        let _body_ty: Option<openapp::PaletteBody<String>> = None;
    });
}
