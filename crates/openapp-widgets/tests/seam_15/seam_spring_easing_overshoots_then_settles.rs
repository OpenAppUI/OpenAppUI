//! INTENTIONAL RED (greenfield API in an existing crate, source-presence) —
//! Phase 6.3 Pickers & Visual Controls, entry **spring-animated** (a physics
//! `spring()` animation primitive: `Animated<f32>` driven by a velocity-carry
//! semi-implicit Euler integrator with `stiffness`/`damping` from a
//! `SpringConfig`, so the value OVERSHOOTS its target and then SETTLES back —
//! behavior NO monotone duration-easing curve can produce).
//!
//! **EXPECTED TO FAIL until phase6.3-PickersVisualControls p63-14 (spring-easing)
//! lands the spring integrator in `crates/openapp-widget/src/animation.rs`:**
//!   1. the `Easing::Spring(SpringConfig)` enum variant (today `Easing` carries
//!      ONLY `Linear`/`EaseIn`/`EaseOut`/`EaseInOut` — animation.rs:289-299);
//!   2. the `pub struct SpringConfig` with `stiffness` + `damping` `f32` fields
//!      and a `Default` impl (today NO `SpringConfig` type exists anywhere under
//!      `crates/openapp-widget/src/`);
//!   3. the `pub fn spring(initial, SpringConfig) -> Animated<f32>` builder
//!      (today the only builder is the duration/easing `animated()`,
//!      animation.rs:617);
//!   4. velocity state on `AnimatedInner` (today `AnimatedInner` carries
//!      `start`/`current`/`target`/`duration`/`elapsed`/`easing` only — NO
//!      velocity field, animation.rs:465-473) + a spring branch in
//!      `AnimatedTickable::tick` doing semi-implicit Euler velocity-carry (today
//!      `tick` only does `start.lerp(&target, easing.apply(t))` —
//!      animation.rs:580-581, structurally MONOTONE in `t`);
//!   5. a settle-epsilon completion path (the spring is "done" when |value -
//!      target| and |velocity| both fall under an epsilon — NOT
//!      `elapsed >= duration`, animation.rs:568/583, which a spring has no
//!      bounded `duration` for).
//! PLUS the `Easing::Spring`/`SpringConfig`/`spring` symbols re-exported from
//! `crates/openapp-widget/src/lib.rs` (the line re-exporting
//! `animated, Animated, …, Easing, Lerp` — `Easing` is already
//! there as a path, but `SpringConfig` + `spring` are NOT) AND the umbrella
//! `crates/openapp/src/lib.rs` carrying `spring` + `SpringConfig` BOTH in the
//! top-level `pub use openapp_widget::{ … }` re-export (lib.rs:1061 today re-exports
//! `animated, Animated, Easing, Lerp`) AND inside the `pub mod prelude { … }`
//! block body (lib.rs:1390-onward; today the prelude re-exports `animated`,
//! lib.rs:1410, but NOT `spring`/`SpringConfig`).
//!
//! # Gap (file:line — re-derived on the current tree @ b6253acc)
//!
//! Phase 6.3 ships a SPRING animation primitive beside the existing
//! duration-based easings. Today there is no such surface:
//!   - `Easing` (`crates/openapp-widget/src/animation.rs:287-299`) is a 4-variant
//!     enum — `Linear`, `EaseIn`, `EaseOut`, `EaseInOut`. It even derives `Eq`
//!     (line 287) and its own doc-comment (lines 281-286) says the
//!     `Spring(SpringConfig)` variant is a FUTURE addition that "will drop `Eq`
//!     from the derive list when `SpringConfig` lands". There is NO `Spring`
//!     variant in the `enum Easing { … }` body, and the every `Spring`/
//!     `SpringConfig` token in this file is a DOC-COMMENT mention (lines 23, 282,
//!     285, 286) — confirmed comment-stripped.
//!   - NO `SpringConfig` type, NO `pub fn spring`, NO `stiffness`/`damping`/
//!     `velocity` field exists anywhere under `crates/openapp-widget/src/`
//!     (verified: a comment-stripped scan of the crate source finds none).
//!   - `AnimatedInner` (animation.rs:465-473) has no velocity field; the tick
//!     (animation.rs:562-592) computes `eased = easing.apply(t)` then
//!     `start.lerp(&target, eased)` — a convex combination that for any monotone
//!     `apply` over `t ∈ [0,1]` stays WITHIN `[start, target]` and can NEVER
//!     exceed `target`. Completion is `elapsed >= duration` (line 568) /
//!     `elapsed < duration` (line 583) — there is no settle-epsilon path.
//!   - `crates/openapp-widget/src/lib.rs:292` re-exports `Easing` but not
//!     `spring`/`SpringConfig`; `crates/openapp/src/lib.rs:1061` re-exports
//!     `Easing` (top-level) and the prelude (`pub mod prelude {`, lib.rs:1390)
//!     re-exports `animated` (lib.rs:1410) but neither names `spring`/
//!     `SpringConfig`.
//! Re-derived comment-stripped (AP#15 idiom — the existing rustdoc mentions of
//! `Spring(SpringConfig)` in `animation.rs` and `lib.rs` must NOT false-green a
//! source-presence guard).
//!
//! # Why this is RED (not a band-aid-able compile/setup error)
//!
//! SOURCE-PRESENCE guard — the house shape for an absent API surface there is no
//! symbol to link against yet. The BEHAVIORAL target (the band-aid-immune
//! observable, authored by the EXECUTION maker once the symbols exist — see the
//! p63-14 (spring-easing) card) is: build `spring(0.0, SpringConfig::default())`,
//! `animate_to(100.0)`, drive `runtime.advance_animations(~16ms)` over a frame
//! sequence recording `a.value().peek()` each frame, then assert
//!   (a) at least one recorded sample EXCEEDS the target (`> 100.0 + margin`) —
//!       a GENUINE overshoot, IMPOSSIBLE for any monotone duration-easing
//!       (`Linear`/`EaseIn`/`EaseOut`/`EaseInOut` are all monotone in `[0,1]`, so
//!       `start.lerp(&target, apply(t))` NEVER crosses `target`); a stub aliasing
//!       `Spring` to `EaseInOut`, or one that snaps straight to the target, FAILS
//!       this overshoot assert;
//!   (b) the sequence later CONVERGES back below the overshoot and settles within
//!       epsilon of `100.0` — a stub that overshoots but never returns FAILS this;
//!   (c) `is_animating()` reports `false` after settle — a stub that never settles
//!       (no settle-epsilon completion) FAILS this.
//! That behavioral half drives the PRODUCTION `advance_animations` tick and reads
//! the REAL signal value sequence through `value().peek()` — NOT a return value,
//! NOT `apply()`'s output, NOT a trace.
//!
//! It cannot be authored as a COMPILING behavioral test on this tree: referencing
//! `spring(...)`, `SpringConfig`, or `Easing::Spring` in test code is an E0433/E0599
//! UNRESOLVED-symbol COMPILE error — NOT a right-reason runtime RED. So per the
//! WORKFLOW_PLANNING_GUIDE fallback ("the widget type cannot be named yet → an
//! honest SOURCE-PRESENCE guard is acceptable"), this witness reads the crate
//! source as TEXT and pins the SHAPE of the spring surface so it cannot drift, and
//! so that a band-aid cannot false-green it: aliasing `Spring` to an existing
//! curve cannot satisfy the `velocity`/`stiffness`/`damping`/semi-implicit-Euler
//! and settle-epsilon presence asserts; adding only the enum variant without the
//! integrator/builder/velocity-state leaves the matching asserts RED. Direct
//! precedent in THIS crate's sibling tests:
//! `crates/openapp-widgets/tests/spec_3/spec_red_p63_range_slider_surface.rs`,
//! `crates/openapp-widgets/tests/spec_3/spec_red_p61_stack_api.rs`. Every absent target
//! reads as `""` via `unwrap_or_default` (NEVER `.expect()`/`panic!`), so each
//! presence `assert!` fires at its OWN genuine source-presence claim with a clear,
//! gap-naming message — never a generic file-read panic.
//!
//! The spring primitive is SELF-MANAGING: it reuses the existing
//! `Animated<T>`/`AnimationRegistry`/`advance_animations` tick driver (the
//! `seam_animated_value_lifecycle.rs` `on_main`/`make_runtime`/`advance_animations`
//! harness), threading velocity through the SAME registry tick — NO new runtime
//! seam, NO `dynamic()`/`show` reactive node (the reactive subtree-swap mechanism
//! is DEAD on the prod mount path per react-gap P0).
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! The **spring-animated** card greens this by landing, in
//! `crates/openapp-widget/src/animation.rs`:
//!   - `pub struct SpringConfig` with `pub stiffness: f32` + `pub damping: f32`
//!     and a `Default` impl (and dropping `Eq` from `Easing`'s derive, as the
//!     existing doc-comment foretells);
//!   - `Easing::Spring(SpringConfig)` enum variant;
//!   - `pub fn spring(initial: f32, config: SpringConfig) -> Animated<f32>`;
//!   - a `velocity` field on `AnimatedInner` + a `Spring`-branch in
//!     `AnimatedTickable::tick` performing semi-implicit Euler velocity-carry
//!     (`velocity += (stiffness*(target-current) - damping*velocity) * dt;
//!      current += velocity * dt`);
//!   - a settle-epsilon completion path (`is_animating()` / the tick's
//!     still-active result keyed on `|current-target|` + `|velocity|` under
//!     epsilon, NOT on `elapsed >= duration`);
//! PLUS the re-exports: `crates/openapp-widget/src/lib.rs` adding `spring` +
//! `SpringConfig` to the `pub use animation::{ … }` line, AND
//! `crates/openapp/src/lib.rs` adding `spring` + `SpringConfig` to BOTH the
//! top-level `pub use openapp_widget::{ … }` block (so `openapp::spring` resolves)
//! AND the `pub mod prelude { … }` block body (so `use openapp::prelude::*;`
//! reaches it), exactly as `animated`/`Easing` are dual-sited.
//! Reverting the variant, the `SpringConfig` type, the `spring` builder, the
//! velocity state, OR EITHER re-export site re-REDs the matching assertion below;
//! in particular, dropping `spring`/`SpringConfig` from the prelude body while
//! leaving the top-level add re-REDs the prelude-body slice assertion ALONE (the
//! slice is extracted from `pub mod prelude {` onward, so a top-level-only add —
//! which lives BEFORE the prelude block — cannot false-green it).
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `main`; RED by design, flips GREEN ONLY
//! when card p63-14 (spring-easing) lands the real wiring (read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the point").
//!
//! # Registry
//!
//! `docs/build/phase6.3-PickersVisualControls/INDEX.md` (RED-test registry; entry
//! spring-animated). Sibling shape:
//! `crates/openapp-widgets/tests/spec_3/spec_red_p63_range_slider_surface.rs`,
//! `crates/openapp-widgets/tests/spec_3/spec_red_p61_stack_api.rs`. Behavioral
//! companion harness: `crates/openapp-widget/tests/seam_13/seam_animated_value_lifecycle.rs`
//! (`on_main`/`make_runtime`/`advance_animations`).

#![forbid(unsafe_code)]

use std::path::PathBuf;

/// Workspace root: walk up from this crate's manifest dir until a `Cargo.toml`
/// declaring `[workspace]` is found.
fn workspace_root() -> PathBuf {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::resolve_workspace_root()
}

/// Absolute path to `crates/openapp-widget/src/animation.rs` — where the spring
/// integrator (`Easing::Spring` + `SpringConfig` + `spring()` + velocity state)
/// lands.
fn animation_src_path() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("openapp-widget")
        .join("src")
        .join("animation.rs")
}

/// Absolute path to `crates/openapp-widget/src/lib.rs` (the widget-crate re-export
/// site — the `pub use animation::{ … }` line).
fn widget_lib_path() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("openapp-widget")
        .join("src")
        .join("lib.rs")
}

/// Absolute path to `crates/openapp/src/lib.rs` (the umbrella crate — carries BOTH
/// the top-level `pub use openapp_widget::{ … }` re-export AND the
/// `pub mod prelude`).
fn umbrella_lib_path() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("openapp")
        .join("src")
        .join("lib.rs")
}

/// Strip Rust comments (`//`-line, `///`/`//!`-doc, and `/* … */` block) so that
/// rustdoc MENTIONS of `Spring(SpringConfig)` / `SpringConfig` / `spring` (which
/// ALREADY exist in `animation.rs` and `lib.rs` as future-API doc-comment prose)
/// cannot false-green a signature-presence assertion. Deliberately simple —
/// sufficient for signature presence (the spec'd signatures carry no comment
/// tokens). Mirrors the stripper in `spec_red_p63_range_slider_surface.rs`.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Canonicalize for signature matching: strip ALL ASCII whitespace, then drop a
/// trailing comma before a close-delim (`,)`/`,>`/`,}`). Robust to rustfmt
/// line-wrapping AND to rustfmt's multiline trailing commas. Applied to BOTH the
/// source haystack and every needle. rustfmt emits NO space around `(`/`<`/`:`, so
/// hand-spaced needles never match a correctly-built file — hence whitespace-free
/// matching. Mirrors `spec_red_p63_range_slider_surface.rs`.
fn canon(s: &str) -> String {
    let no_ws: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    no_ws
        .replace(",)", ")")
        .replace(",>", ">")
        .replace(",}", "}")
}

/// Read `animation.rs` as comment-stripped, fully-canonicalized text. Defensive:
/// an absent file reads as `""` (NEVER `.expect()`/`panic!`-ed), so each presence
/// `assert!` lands at its OWN genuine source-presence claim — not a file-read panic.
fn animation_canon() -> String {
    let raw = std::fs::read_to_string(animation_src_path()).unwrap_or_default();
    canon(&strip_comments(&raw))
}

/// Read the widget-crate `lib.rs` as comment-stripped, fully-canonicalized text.
fn widget_lib_canon() -> String {
    let raw = std::fs::read_to_string(widget_lib_path()).unwrap_or_default();
    canon(&strip_comments(&raw))
}

/// Read the umbrella-crate `lib.rs` as comment-stripped, fully-canonicalized text —
/// the WHOLE file (top-level re-exports + prelude). Defensive `""`.
fn umbrella_lib_canon() -> String {
    let raw = std::fs::read_to_string(umbrella_lib_path()).unwrap_or_default();
    canon(&strip_comments(&raw))
}

/// Extract ONLY the body of the `pub mod prelude { … }` block from the umbrella
/// `lib.rs` (comment-stripped + canonicalized), as a DISTINCT slice from the
/// top-level `pub use openapp_widget::{ … }` re-export blocks that live BEFORE it.
/// This is the false-green guard the prompt requires: a top-level-only `spring`/
/// `SpringConfig` add — which lives in the `pub use openapp_widget::{ … }` block
/// (lib.rs:1061) BEFORE the prelude — does NOT appear in this slice, so the
/// prelude-body assertion stays RED until the symbol is ALSO added inside
/// `pub mod prelude`.
///
/// `pub mod prelude {` is the FINAL top-level item in `crates/openapp/src/lib.rs`
/// (opens at lib.rs:1390; its `}` is the last line of the file), so the slice =
/// everything from the `pubmodprelude{` marker to end-of-source. Returns `""` if
/// the marker is absent so the assertion fails at its genuine presence claim,
/// never a slice/panic.
fn umbrella_prelude_body_canon() -> String {
    let whole = umbrella_lib_canon();
    let marker = canon("pub mod prelude {");
    match whole.find(&marker) {
        Some(idx) => whole[idx + marker.len()..].to_string(),
        None => String::new(),
    }
}

/// SPEC-RED (a): the `Easing::Spring(SpringConfig)` enum variant exists — the
/// distinct curve identity for a physics spring (vs the four monotone curves).
#[test]
fn easing_spring_variant_present() {
    let code = animation_canon();
    // The variant body `Spring(SpringConfig)` is the load-bearing token: a bare
    // `Spring` unit variant would not carry the config, and the doc-comment
    // mentions are stripped, so only a genuine enum-arm `Spring(SpringConfig)`
    // (canonicalized whitespace-free) matches.
    assert!(
        code.contains(&canon("Spring(SpringConfig)")),
        "phase6.3 p63-14 (spring-easing): animation.rs `enum Easing` must add the \
         `Spring(SpringConfig)` variant (the physics-spring curve identity). Today \
         `Easing` carries ONLY Linear/EaseIn/EaseOut/EaseInOut (animation.rs:289-299) \
         and `Spring(SpringConfig)` appears ONLY in doc-comments (stripped here). \
         Land card p63-14 (spring-easing)."
    );
}

/// SPEC-RED (b): the `pub struct SpringConfig` with `stiffness` + `damping` `f32`
/// fields and a `Default` impl exists — the spring's physical parameters.
#[test]
fn spring_config_struct_and_default_present() {
    let code = animation_canon();

    assert!(
        code.contains(&canon("pub struct SpringConfig")),
        "phase6.3 p63-14 (spring-easing): animation.rs must declare `pub struct SpringConfig` — \
         the spring's physical parameters. No `pub struct SpringConfig` exists under \
         crates/openapp-widget/src at base ref b6253acc (checked comment-stripped). \
         Land card p63-14 (spring-easing)."
    );

    // `stiffness`/`damping` `f32` fields are the load-bearing physics knobs that
    // distinguish a spring config from any duration/easing config.
    assert!(
        code.contains(&canon("stiffness:f32")),
        "phase6.3 p63-14 (spring-easing): SpringConfig must carry a `stiffness: f32` field — \
         the restoring-force coefficient of the semi-implicit Euler integrator. \
         Absent today (checked comment-stripped). Land card p63-14 (spring-easing)."
    );
    assert!(
        code.contains(&canon("damping:f32")),
        "phase6.3 p63-14 (spring-easing): SpringConfig must carry a `damping: f32` field — the \
         velocity-decay coefficient (without it the spring oscillates forever and never \
         settles). Absent today (checked comment-stripped). Land card p63-14 (spring-easing)."
    );

    // `SpringConfig::default()` is the documented constructor in the behavioral
    // target (`spring(0.0, SpringConfig::default())`) — pin a `Default` impl.
    assert!(
        code.contains(&canon("impl Default for SpringConfig"))
            || code.contains(&canon("Default)]"))
                && code.contains(&canon("pub struct SpringConfig")),
        "phase6.3 p63-14 (spring-easing): SpringConfig must be constructible via \
         `SpringConfig::default()` (the behavioral target uses \
         `spring(0.0, SpringConfig::default())`) — i.e. a hand-written \
         `impl Default for SpringConfig` OR a `#[derive(.., Default)]` on the struct. \
         Absent today (checked comment-stripped). Land card p63-14 (spring-easing)."
    );
}

/// SPEC-RED (c): the `pub fn spring(initial, SpringConfig) -> Animated<f32>`
/// builder exists — the public constructor for a spring-driven `Animated<f32>`.
#[test]
fn spring_builder_fn_present() {
    let code = animation_canon();
    // Pin the builder by name + the SpringConfig parameter + the Animated<f32>
    // return — distinct from the duration/easing `animated()` builder.
    assert!(
        code.contains(&canon("pub fn spring(")),
        "phase6.3 p63-14 (spring-easing): animation.rs must expose `pub fn spring(...)` — the \
         public constructor for a spring-driven `Animated<f32>` (mirrors the `animated()` \
         builder family). Absent today (checked comment-stripped). Land card p63-14 (spring-easing)."
    );
    assert!(
        code.contains(&canon("SpringConfig")) && code.contains(&canon("->Animated<f32>")),
        "phase6.3 p63-14 (spring-easing): `spring(...)` must take a `SpringConfig` and return \
         `Animated<f32>` (the spec'd signature `spring(initial: f32, config: SpringConfig) \
         -> Animated<f32>`). The SpringConfig param + `Animated<f32>` return are load-bearing. \
         Absent today (checked comment-stripped). Land card p63-14 (spring-easing)."
    );
}

/// SPEC-RED (d): velocity state threads through the tick — `AnimatedInner` carries
/// a `velocity` field. WITHOUT it there is no momentum to carry past the target,
/// so no overshoot is possible (the band-aid-immunity crux: a `Spring` variant
/// aliased to an existing monotone curve has no velocity and cannot overshoot).
#[test]
fn animated_inner_velocity_state_present() {
    let code = animation_canon();
    assert!(
        code.contains(&canon("velocity:f32")),
        "phase6.3 p63-14 (spring-easing): `AnimatedInner` must carry a `velocity: f32` field — the \
         momentum the semi-implicit Euler integrator carries PAST the target to produce \
         overshoot. Today `AnimatedInner` (animation.rs:465-473) has \
         start/current/target/duration/elapsed/easing only — NO velocity (checked \
         comment-stripped). Without velocity state a `Spring` curve cannot overshoot, so \
         this is the band-aid-immunity anchor. Land card p63-14 (spring-easing)."
    );
}

/// SPEC-RED (e): the widget-crate `lib.rs` re-exports `spring` + `SpringConfig`
/// (the `Easing` path is already re-exported, so `Easing::Spring` rides on it).
#[test]
fn widget_lib_reexports_spring_surface() {
    let code = widget_lib_canon();
    assert!(
        code.contains("SpringConfig"),
        "phase6.3 p63-14 (spring-easing): crates/openapp-widget/src/lib.rs must re-export \
         `SpringConfig` (e.g. add it to the `pub use animation::{{ … }};` line at lib.rs:292 \
         beside `Easing`). Absent today (checked comment-stripped). Land card p63-14 (spring-easing)."
    );
    assert!(
        code.contains(&canon("spring,")) || code.contains(&canon(",spring")),
        "phase6.3 p63-14 (spring-easing): crates/openapp-widget/src/lib.rs must re-export the \
         `spring` builder (add `spring` to the `pub use animation::{{ … }};` line at \
         lib.rs:292). No `spring` re-export token found today (checked comment-stripped; \
         the doc-comment mentions of `spring` are stripped). Land card p63-14 (spring-easing)."
    );
}

/// SPEC-RED (f): the umbrella crate `lib.rs` names `spring` + `SpringConfig` in the
/// TOP-LEVEL `openapp_widget` re-export — so `openapp::spring`/`openapp::SpringConfig`
/// resolve (mirroring the dual-sited `animated`/`Easing`, top-level at lib.rs:1061).
#[test]
fn umbrella_lib_top_level_reexports_spring_surface() {
    let whole = umbrella_lib_canon();
    let before_prelude = {
        let marker = canon("pub mod prelude {");
        match whole.find(&marker) {
            Some(idx) => whole[..idx].to_string(),
            None => whole.clone(),
        }
    };

    assert!(
        before_prelude.contains("SpringConfig"),
        "phase6.3 p63-14 (spring-easing): crates/openapp/src/lib.rs must add `SpringConfig` to the \
         TOP-LEVEL `pub use openapp_widget::{{ … }};` block (the one carrying `Easing`, \
         lib.rs:1061) so `openapp::SpringConfig` resolves. Not found in the file region \
         BEFORE `pub mod prelude {{` today (checked comment-stripped; prelude-body matches \
         do NOT count here). Land card p63-14 (spring-easing)."
    );
    assert!(
        before_prelude.contains(&canon("spring,")) || before_prelude.contains(&canon(",spring")),
        "phase6.3 p63-14 (spring-easing): crates/openapp/src/lib.rs must add the `spring` builder to \
         the TOP-LEVEL `pub use openapp_widget::{{ … }};` block (the one carrying `animated`, \
         lib.rs:1061) so `openapp::spring` resolves. No `spring` re-export token found in the \
         region BEFORE `pub mod prelude {{` today (checked comment-stripped). Land \
         card p63-14 (spring-easing)."
    );
}

/// SPEC-RED (g): the umbrella crate `lib.rs` names `spring` + `SpringConfig` INSIDE
/// the `pub mod prelude { … }` block body — so `use openapp::prelude::*;` reaches
/// them (mirroring the dual-sited `animated`, prelude at lib.rs:1410).
///
/// This is the FALSE-GREEN guard: the prelude body is extracted as a slice from the
/// `pub mod prelude {` marker onward (the prelude is the final top-level item in
/// the file). A top-level-only `spring`/`SpringConfig` add — which lives in the
/// `pub use openapp_widget::{ … }` block (lib.rs:1061) BEFORE the prelude — does NOT
/// appear in this slice, so this assertion stays RED until the symbols are ALSO
/// added inside the prelude block.
#[test]
fn umbrella_prelude_body_reexports_spring_surface() {
    let prelude_body = umbrella_prelude_body_canon();
    assert!(
        prelude_body.contains("SpringConfig"),
        "phase6.3 p63-14 (spring-easing): crates/openapp/src/lib.rs must add `SpringConfig` INSIDE \
         the `pub mod prelude {{ … }}` block body (beside `animated`, lib.rs:1410) so \
         `use openapp::prelude::*;` reaches it. Not found within the prelude-body slice \
         (extracted from `pub mod prelude {{` onward) today (checked comment-stripped). A \
         top-level-only add does NOT satisfy this. Land card p63-14 (spring-easing)."
    );
    assert!(
        prelude_body.contains(&canon("spring,")) || prelude_body.contains(&canon(",spring")),
        "phase6.3 p63-14 (spring-easing): crates/openapp/src/lib.rs must add the `spring` builder \
         INSIDE the `pub mod prelude {{ … }}` block body (beside `animated`, lib.rs:1410) so \
         `use openapp::prelude::*;` reaches it. No `spring` re-export token found within the \
         prelude-body slice today (checked comment-stripped). A top-level-only add does NOT \
         satisfy this. Land card p63-14 (spring-easing)."
    );
}
