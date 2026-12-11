//! **Phase 6.3 (phase6.3-PickersVisualControls) — `spring` / `SpringConfig` /
//! `Easing::Spring` umbrella + prelude reachability witness (public-surface
//! gate, Doctrine rule 9).**
//!
//! ─────────────────────────────────────────────────────────────────────────
//! //! INTENTIONAL RED — EXPECTED TO FAIL until phase6.3-PickersVisualControls
//!     p63-14 (spring-easing).
//!
//! Gap (re-derived on HEAD b6253acc):
//!   - `crates/openapp-widget/src/animation.rs:289-292` re-exports the P3.5
//!     animation surface at the WIDGET-crate root:
//!     `pub use animation::{animated, Animated, …, Easing, Lerp};` — there is
//!     NO `spring` free fn and NO `SpringConfig` type. The
//!     `Easing` enum (animation.rs:287-299) is `#[non_exhaustive]` with FOUR
//!     v0.1 variants (`Linear`, `EaseIn`, `EaseOut`, `EaseInOut`) and NO
//!     `Spring(SpringConfig)` variant — animation.rs:23-25 / :281-286 document
//!     it as a deferred v0.2 addition, but the variant + builder + config type
//!     do not exist (grep for `pub fn spring` / `pub struct SpringConfig` /
//!     `Easing::Spring` across `crates/` returns nothing on HEAD).
//!   - `crates/openapp/src/lib.rs:1061` `pub use openapp_widget::{animated,
//!     Animated, Easing, Lerp};` forwards the animation surface at the UMBRELLA
//!     crate root; it carries no `spring` / `SpringConfig`.
//!   - `crates/openapp/src/lib.rs:1409-1426` `pub mod prelude { … }` (the
//!     DISTINCT prelude block, `pub use crate::{…}` at :1409) re-exports
//!     `animated, Animated, Easing, Lerp` but no `spring` / `SpringConfig`.
//!
//! Verified RED on HEAD: `cargo test -p openapp --test
//! seam_umbrella_reachability_spring` → E0425/E0412/E0599 unresolved `spring` /
//! `SpringConfig` / `Easing::Spring` through `openapp::prelude::*` AND
//! `openapp::` (both umbrella sites).
//!
//! Why RED right now: `openapp::prelude::{spring, SpringConfig}` and
//! `openapp::Easing::Spring` do not resolve — this file imports the surface
//! through `use openapp::prelude::*;` ONLY (the umbrella alone; NO
//! `openapp_widget`/`openapp_widgets` import for these names anywhere), so it
//! FAILS TO COMPILE until the widget-crate root + BOTH umbrella sites land. The
//! `Easing` name itself already resolves (it was a v0.1 export), but the new
//! `Spring` VARIANT does not — `Easing::Spring(SpringConfig::default())` is the
//! load-bearing pin for the variant + the config type together.
//!
//! Band-aid-immune observable (AP#15): COMPILE-as-assertion (the canonical
//! `seam_umbrella_reachability_window_size.rs` shape). The surface is imported
//! via the umbrella prelude glob with NO `openapp_widget` re-export inside this
//! file — a band-aid that re-exported the symbols locally is forbidden by the
//! file's import discipline. The fn ITEM is BOUND with its full type signature
//! (`fn(f32, SpringConfig) -> openapp::Animated<f32>`) rather than INVOKED, so
//! the assertion pins the REAL builder signature (a name-only re-export of a
//! mis-typed `spring` fails to bind), and `Easing::Spring(SpringConfig)` pins
//! the REAL `#[non_exhaustive]` variant carrying the config payload (a unit
//! `Spring` variant, or a `SpringConfig` placeholder with no fields, fails to
//! construct). Binding fn-items / building value-only constructors touches NO
//! signal runtime, so this is compile-only — no `Runtime` scope, no
//! thread-affinity worker (mirrors the window-size sibling, NOT the
//! signal-touching calendar-view sibling).
//!
//! Greenability trace (end-to-end to the observable): the green is the genuine
//! three-edit forward — (1) widget `animation.rs` adds the `pub fn spring`
//! builder + `pub struct SpringConfig` + the `Easing::Spring(SpringConfig)`
//! variant and joins them to the `pub use animation::{…}` block (animation.rs
//! :289-292) so the WIDGET-crate root carries `Spring` alongside `Easing` +
//! `SpringConfig` + `spring`; (2) the umbrella crate-root `pub use
//! openapp_widget::{…}` (lib.rs:1061) gains `spring, SpringConfig`; (3) the
//! umbrella prelude `pub use crate::{…}` (lib.rs:1409-1426) gains `spring,
//! SpringConfig`. The `Easing::Spring` variant rides the existing `Easing`
//! export through all three. Reverting ANY of the three pub-use additions
//! re-REDs this file. (Per the V0.1-scope ruling, `spring` is v0.1-intended —
//! the animation.rs "v0.2" prose is doc-drift card p63-14 (spring-easing) flips.)
//!
//! AP#18 revert-replay: delete `spring` / `SpringConfig` from the umbrella
//! crate-root re-export (lib.rs:1061) OR the prelude entry (lib.rs:1409-1426)
//! OR the `Spring` variant from the `Easing` enum → this file re-REDs
//! (E0425/E0412/E0599 unresolved through `openapp::prelude::*` / `openapp::`).
//!
//! DO NOT delete, DO NOT `#[ignore]`, DO NOT weaken/invert the assertions.
//! Registry: docs/build/phase6.3-PickersVisualControls/INDEX.md.
//! ─────────────────────────────────────────────────────────────────────────

#![forbid(unsafe_code)]

// The ONLY spring/animation-surface import. NO `use openapp_widget::…` / `use
// openapp_widgets::…` for these names anywhere in this file — the umbrella
// prelude must carry the whole surface (Doctrine rule 9, the two-crate +
// prelude reachability gate). `Animated` is already on the umbrella prelude,
// so `Animated<f32>` is nameable here without any extra import.
use openapp::prelude::*;

/// Compile-only reachability: every Phase 6.3 spring symbol resolves through
/// `openapp::prelude::*` and binds to its REAL type. The function body never
/// runs (binding the fn item + constructing the value-only config/variant
/// touches no signal runtime), so there is no `Runtime` scope and no
/// thread-affinity worker — the assertion is "this file compiles".
#[test]
fn seam_umbrella_spring_surface_resolves_through_prelude() {
    // ── `spring` resolves to the spring-animation builder ────────────────────
    // Binding the fn ITEM (not calling it) pins the exact
    // `fn(f32, SpringConfig) -> openapp::Animated<f32>` signature through the
    // prelude. `Animated` is already on the umbrella prelude. A name-only
    // re-export of a mis-typed `spring` (wrong arity / wrong return) fails to
    // bind here.
    let _spring: fn(f32, SpringConfig) -> openapp::Animated<f32> = spring;

    // ── `SpringConfig` resolves UNQUALIFIED through the prelude, with a real
    //    `Default` impl (a value-only construction — no signal, no scope). A
    //    name-only placeholder type with no `Default` fails to construct here.
    let _config: SpringConfig = SpringConfig::default();

    // ── `Easing::Spring(SpringConfig)` — the NEW `#[non_exhaustive]` variant
    //    resolves and carries the config payload. `Easing` itself was a v0.1
    //    export; the `Spring` VARIANT is the load-bearing pin. A unit `Spring`
    //    variant (no payload) or a `SpringConfig` with no fields fails to
    //    construct this expression.
    let _easing: Easing = Easing::Spring(SpringConfig::default());

    // The pre-existing v0.1 `Easing` variants still resolve (proves the new
    // variant rode in beside them on the `#[non_exhaustive]` enum, not a
    // replacement export).
    let _linear: Easing = Easing::Linear;

    // Silence unused-binding lints on the bindings (they exist purely to pin
    // the resolved types).
    let _ = (_spring, _config, _easing, _linear);
}

/// Companion: the same names ALSO resolve at the umbrella CRATE ROOT
/// (`openapp::spring` / `openapp::SpringConfig` / `openapp::Easing::Spring`),
/// not only through the prelude glob — the crate-root `pub use
/// openapp_widget::{…}` half of the two-step re-export shape (lib.rs:1061).
/// Compile-only; no signal runtime is touched.
#[test]
fn seam_umbrella_spring_surface_resolves_at_crate_root() {
    let _spring: fn(f32, openapp::SpringConfig) -> openapp::Animated<f32> = openapp::spring;
    let _config: openapp::SpringConfig = openapp::SpringConfig::default();
    let _easing: openapp::Easing = openapp::Easing::Spring(openapp::SpringConfig::default());
    let _ = (_spring, _config, _easing);
}
