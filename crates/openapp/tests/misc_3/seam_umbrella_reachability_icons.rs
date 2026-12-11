//! **`openapp::icons` bundled-icon-set umbrella + prelude reachability witness
//! (public-surface gate, Doctrine rule 9).** Confirmed api-gap.
//!
//! ─────────────────────────────────────────────────────────────────────────
//! Gap (re-derived on HEAD):
//!   - `openapp-icons` (Crate 24 — the in-house set: `OpenIcon` ~110-glyph enum,
//!     `icon`/`owned_icon`/`svg_source`/`IconCategory`,
//!     `crates/openapp-icons/src/lib.rs`) was reachable ONLY from its owning
//!     crate and its sibling consumer `openapp-widgets`. The umbrella re-exported
//!     NEITHER the crate nor any of its symbols — only `TrayIcon` (the unrelated
//!     macOS menu-bar icon) carried the `Icon` name. An umbrella-only app (the
//!     `examples/*` layering rule — examples must not reach into sub-crates) could
//!     therefore NOT feed a built-in glyph to the widget builders that take
//!     `openapp_paint::Icon` — `Button::icon`,
//!     `SegmentedControl::segment_with_icon` / `segment_icon_only`,
//!     `Toolbar::overflow_icon` — leaving the whole bundled set unusable from the
//!     public surface. Found building `examples/feed-reader`, which wanted a
//!     refresh / rss / dot glyph in its toolbar + sidebar and had to design
//!     icon-free.
//!
//! Verified RED on HEAD (pre-fix): `cargo test -p openapp --test
//! seam_umbrella_reachability_icons` → E0433 unresolved `icons` through
//! `openapp::prelude::*` AND `openapp::icons::…` (both umbrella sites).
//!
//! Band-aid-immune observable (AP#15): COMPILE-as-assertion (the canonical
//! `seam_umbrella_reachability_grid_track.rs` / `_window_size.rs` shape). The set
//! is imported ONLY through the umbrella (`use openapp::prelude::*;` for the
//! `icons` namespace + `PaintIcon`, and `openapp::icons::…` at the crate root)
//! with NO `openapp_icons` / `openapp_widgets` / `openapp_paint` import anywhere
//! in this file — a band-aid that re-exported the symbol locally is forbidden by
//! the file's import discipline. The load-bearing pin is
//! `feed_builtin_glyphs_into_builders` (below): `icons::owned_icon(..)` is FED to
//! the REAL `Button::icon` / `SegmentedControl::segment_with_icon` /
//! `segment_icon_only` / `Toolbar::overflow_icon` builders, so its compilation
//! asserts the re-exported `owned_icon` returns the SAME `openapp_paint::Icon`
//! those builders accept by value (a mis-typed placeholder fails to bind).
//!
//! Why compile-only (fn-pointer coercion + a never-called builder fn): the
//! accessors are namespaced (`icons::icon` collides in name with the SA88
//! DISPLAY-widget `openapp::icon`, which is precisely why the module form is
//! used) and the widget builders mint main-thread-pinned reactive signals —
//! executing them on a `cargo test` worker thread would panic at
//! `assert_main_thread`. Coercing the accessors to fn pointers (the
//! `column`/`text_field` idiom in `seam_umbrella_reachability.rs`) proves
//! reachability + signature WITHOUT running the SVG parser or minting a signal;
//! `owned_icon` would also panic on an unauthored-placeholder glyph, a second
//! reason not to execute it here.
//!
//! Greenability trace: the green is the umbrella forward — (1) `crates/openapp`
//! adds the `openapp-icons` dependency; (2) the umbrella crate-root adds the
//! curated `pub mod icons { pub use openapp_icons::{OpenIcon, IconCategory, icon,
//! owned_icon, svg_source}; }` (the generic `icon` name
//! collides with the SA88 display-widget constructor, so the whole set is
//! namespaced under `icons::`); (3) the umbrella prelude
//! `pub use crate::icons;` re-forwards the module. Reverting the crate-root
//! re-export OR the prelude re-forward re-REDs this file.
//!
//! AP#18 revert-replay: delete the `pub mod icons { … }` block from the
//! umbrella crate root OR `pub use crate::icons;` from the prelude → this file
//! re-REDs (E0433 unresolved `icons` through `openapp::` / `openapp::prelude::*`).
//! Delete `pub use crate::OpenIcon;` from the prelude → the direct-form
//! block in `feed_builtin_glyphs_into_builders` re-REDs (unqualified `OpenIcon`
//! unresolved). Revert the `impl From<OpenIcon> for openapp_paint::Icon`
//! (openapp-icons) → the `.icon(OpenIcon::…)` calls re-RED (E0277: `OpenIcon:
//! Into<openapp_paint::Icon>` unsatisfied). The direct-form block ALSO pins the
//! ergonomic that retired the `owned_icon(..)` wrapper: builders take
//! `impl Into<openapp_paint::Icon>`, fed a bare `OpenIcon` via the `From` bridge.
//!
//! DO NOT delete, DO NOT `#[ignore]`, DO NOT weaken/invert the assertions.
//! ─────────────────────────────────────────────────────────────────────────
//!
//! RE-POINTED (card api-root-only): the glyph enum is the root `openapp::OpenIcon`
//! (prelude: `pub use crate::OpenIcon;`) and the shared accessor is
//! `icons::shared_icon`. The pins above
//! that name `icons::OpenIcon` / `icons::icon` describe the pre-root-only shape.

#![forbid(unsafe_code)]

// The ONLY icon-surface import. NO `use openapp_icons::…` / `use
// openapp_widgets::…` / `use openapp_paint::…` for these names anywhere in this
// file — the umbrella prelude must carry the whole surface (Doctrine rule 9, the
// two-crate + prelude reachability gate). `PaintIcon` rides the prelude glob too.
use openapp::prelude::*;
use std::rc::Rc;

/// **NEVER CALLED — compilation is the assertion.** The `button` /
/// `segmented_control` / `toolbar` builders mint main-thread-pinned reactive
/// signals, so running this on a `cargo test` worker thread would panic at
/// `assert_main_thread`. Type-checking this body pins the load-bearing identity:
/// `icons::owned_icon(..)` returns the SAME `openapp_paint::Icon` the four widget
/// builders accept by value (a mis-typed re-export fails to bind at these call
/// sites). Every name resolves through the umbrella prelude alone.
#[allow(dead_code)]
fn feed_builtin_glyphs_into_builders() {
    // Button::icon — the toolbar/sidebar refresh affordance feed-reader wanted.
    let _btn: Button = button("Refresh").icon(icons::owned_icon(OpenIcon::Refresh));

    // SegmentedControl::segment_with_icon / segment_icon_only.
    let selected: Signal<u8> = Signal::new(0);
    let _seg: SegmentedControl<u8> = segmented_control::<u8>(selected)
        .segment_with_icon(0, icons::owned_icon(OpenIcon::ListBullet), "List")
        .segment_icon_only(1, icons::owned_icon(OpenIcon::Grid), "Grid");

    // Toolbar::overflow_icon.
    let _tb: Toolbar = toolbar().overflow_icon(icons::owned_icon(OpenIcon::EllipsisHorizontal));

    // DIRECT-FORM ergonomic — the builders take `impl Into<openapp_paint::Icon>`
    // and openapp-icons ships `From<OpenIcon>`, so a bundled glyph feeds a builder
    // with NO `owned_icon(..)` wrapper. `OpenIcon` here is UNQUALIFIED — it rides
    // the prelude FLAT (`pub use crate::OpenIcon;`), not only `icons::`.
    // Reverting the `From<OpenIcon>` impl OR the prelude flat re-REDs this block.
    let _btn_direct: Button = button("Refresh").icon(OpenIcon::Refresh);
    let sel2: Signal<u8> = Signal::new(0);
    let _seg_direct: SegmentedControl<u8> = segmented_control::<u8>(sel2)
        .segment_with_icon(0, OpenIcon::ListBullet, "List")
        .segment_icon_only(1, OpenIcon::Grid, "Grid");
    let _tb_direct: Toolbar = toolbar().overflow_icon(OpenIcon::EllipsisHorizontal);
}

/// Compile-only reachability: the `icons` namespace + its accessors resolve
/// through `openapp::prelude::*` (unqualified `icons::…`), and `owned_icon`'s
/// return type is `openapp::PaintIcon` (= `openapp_paint::Icon`), the type the
/// widget builders accept. The body never runs the SVG parser or mints a signal
/// (accessors coerced to fn pointers) — the assertion is "this file compiles".
#[test]
fn seam_umbrella_icons_resolve_through_prelude() {
    // Accessors resolve UNQUALIFIED via the `icons` module the prelude glob brings
    // into scope. Coerced to fn pointers (the `column`/`text_field` idiom in
    // `seam_umbrella_reachability.rs`) — reachability + signature, no execution.
    let _shared: fn(OpenIcon) -> Rc<PaintIcon> = icons::shared_icon;
    let _owned: fn(OpenIcon) -> PaintIcon = icons::owned_icon;
    let _src: fn(OpenIcon) -> &'static str = icons::svg_source;

    // The value-only surface (enum + category) names through the prelude too.
    let _ = OpenIcon::Refresh;
    let _ = icons::IconCategory::Navigation;

    // The builder type-identity pin lives in `feed_builtin_glyphs_into_builders`
    // (never called — signal-minting), whose compilation gates this file.
    let _ = feed_builtin_glyphs_into_builders as fn();
}

/// Companion: the `icons` namespace ALSO resolves at the umbrella CRATE ROOT
/// (`openapp::icons::…`), not only through the prelude glob — the crate-root half
/// of the two-step re-export shape. Compile-only; no signal runtime, no parser.
#[test]
fn seam_umbrella_icons_resolve_at_crate_root() {
    let _shared: fn(openapp::OpenIcon) -> Rc<openapp::PaintIcon> = openapp::icons::shared_icon;
    let _owned: fn(openapp::OpenIcon) -> openapp::PaintIcon = openapp::icons::owned_icon;
    let _src: fn(openapp::OpenIcon) -> &'static str = openapp::icons::svg_source;
    let _ = openapp::OpenIcon::Refresh;
    let _ = openapp::icons::IconCategory::Navigation;
}
