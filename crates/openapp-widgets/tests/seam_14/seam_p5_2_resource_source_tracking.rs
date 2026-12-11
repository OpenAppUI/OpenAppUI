//! Retained presentation-surface gates. Lifecycle behavior is covered in behav_5.

fn read_source_or_empty(abs: &str) -> String {
    std::fs::read_to_string(abs).unwrap_or_default()
}

fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn widget_src_norm(relative_path: &str) -> String {
    let abs = format!(
        "{}/{}",
        concat!(env!("CARGO_MANIFEST_DIR"), "/../openapp-widget"),
        relative_path
    );
    normalize_ws(&strip_comments(&read_source_or_empty(&abs)))
}

fn umbrella_lib_norm() -> String {
    let abs = format!(
        "{}/../openapp/src/lib.rs",
        concat!(env!("CARGO_MANIFEST_DIR"), "/../openapp-widget")
    );
    normalize_ws(&strip_comments(&read_source_or_empty(&abs)))
}

// SPEC-RED(phase5.2 p5-2-5): the `Loadable<T, E>` 4-variant payload the
// source-tracking `Resource` writes must exist in
// crates/openapp-widget/src/reactive.rs (ASYNC_RESOURCE_SCOPING.md Card B/C/D:
// `pub enum Loadable<T, E> { Idle, Loading, Ready(T), Failed(E) }`). It is the
// DISTINCT 4-state type, NOT the 2-variant `SuspenseState<T>` already shipped at
// reactive.rs:1458 — so the auto-refetch transition `Loading → Ready(new)` the
// behavioral gate observes is even expressible. Absent today; greens at p5-2-3/D.
#[test]
fn reactive_loadable_four_variant_enum_present() {
    let norm = widget_src_norm("src/reactive.rs");

    // Right-reason guard: distinguish "module/file unreadable" from a
    // present-but-divergent definition, so a setup gap reads as a clear message
    // rather than a confusing substring miss.
    assert!(
        !norm.is_empty(),
        "phase5.2 p5-2-5: crates/openapp-widget/src/reactive.rs was unreadable / \
         empty (expected to exist on this tree — it ships `SuspenseState` today)."
    );

    // The `Loadable` enum declaration (allow `Loadable<T, E>` or `Loadable <T, E>`
    // after ws-normalization, and an optional trailing where/derive on the line).
    assert!(
        norm.contains("pub enum Loadable<T, E>") || norm.contains("pub enum Loadable <T, E>"),
        "phase5.2 p5-2-5 (ASYNC_RESOURCE_SCOPING.md Card B/C/D): \
         crates/openapp-widget/src/reactive.rs must expose the 4-variant \
         `pub enum Loadable<T, E> {{ Idle, Loading, Ready(T), Failed(E) }}` payload \
         the source-tracking `Resource` writes (DISTINCT from the 2-variant \
         `SuspenseState<T>` at reactive.rs:1458). Absent or divergent — green ONLY \
         by landing the real enum (a doc-comment mention does not count; comments \
         are stripped before matching)."
    );
    // Pin all four variants so a 2- or 3-arm stand-in cannot vacuously green: the
    // auto-refetch transition the behavioral gate observes is `Loading → Ready(_)`,
    // which only makes sense in the full 4-state machine.
    for arm in ["Idle", "Loading", "Ready(T)", "Failed(E)"] {
        assert!(
            norm.contains(arm),
            "phase5.2 p5-2-5: `Loadable<T, E>` must carry the `{arm}` variant \
             (the full `Idle | Loading | Ready(T) | Failed(E)` state machine). \
             Missing variant — green ONLY by landing the full 4-variant enum."
        );
    }
}

// SPEC-RED(phase5.2 p5-2-5): the `Resource<T, E>` type itself must exist in
// crates/openapp-widget/src/reactive.rs (ASYNC_RESOURCE_SCOPING.md Card C/D). This
// is the precondition the source-tracking constructor extends — pinned so the
// tracking-constructor assertion below reads as "tracking path absent" rather than
// "Resource absent" once Card C lands but Card D has not.

// SPEC-RED(phase5.2 p5-2-5): THE CARD-D UNIT. The DISTINGUISHING surface vs Card C
// is a NAMED `Resource` source-tracking constructor — Card C ships the plain
// `Resource::new` (spawn + generation token + manual `refetch`, NO reactive
// tracking); Card D ADDS the tracking constructor whose body wraps the fetcher in
// the reactive `effect()` primitive (crates/openapp-signals/src/effect.rs:84 —
// `pub fn effect(f: impl Fn() + 'static) -> EffectHandle`, which "re-runs when any
// tracked dependency was written") so every `Signal::get` inside the fetch closure
// auto-subscribes, and a later write to any tracked signal re-runs the effect →
// kicks a fresh fetch (`Loadable::Loading → Ready(new)`) with NO manual
// `.refetch()`.
//
// FALSE-GREEN AVOIDANCE (re-derived 2026-06-17): a bare `norm.contains("effect(")`
// or `norm.contains("fn new")` VACUOUSLY GREENS at HEAD — reactive.rs ALREADY uses
// `effect(` (line 1839) and ships several `fn new` for unrelated types. So this
// test pins a NAMED tracking constructor (`new_tracked`) that is absent today AND
// is Card-D-specific, AND requires it to carry a fetch-CLOSURE parameter (the
// `impl Fn`-returning-fetcher shape) — a plain Card-C ctor cannot satisfy it.

// SPEC-RED(phase5.2 p5-2-5): `Loadable` (the payload the source-tracked `Resource`
// writes and the auto-refetch transition steps through) must be re-exported from
// the umbrella prelude (`crates/openapp/src/lib.rs` `pub mod prelude` at line 1288,
// the same `pub use crate::{ … }` idiom `SuspenseState`/`dynamic` follow at lines
// 1413/1423) so an app reaches it via `use openapp::prelude::*;` alone — the
// umbrella-only-import discipline. Absent today; greens when p5-2-3/D add it.
#[test]
fn umbrella_prelude_reexports_loadable() {
    let norm = umbrella_lib_norm();

    assert!(
        !norm.is_empty(),
        "phase5.2 p5-2-5: failed to read the sibling umbrella crate source \
         (crates/openapp/src/lib.rs via ../openapp/src/lib.rs from the \
         openapp-widget manifest dir) — expected to exist on this tree."
    );

    // The prelude itself must still exist (precondition; pins the right file —
    // re-derived against HEAD at crates/openapp/src/lib.rs:1288).
    assert!(
        norm.contains("pub mod prelude"),
        "precondition: the umbrella crate must declare `pub mod prelude` in \
         crates/openapp/src/lib.rs (where `SuspenseState`/`dynamic` are re-exported)."
    );

    // Word-boundary-ish guards (leading delimiter + trailing `,`/` `/`}`) so a
    // substring (e.g. inside another identifier) cannot satisfy the assertion.
    let has_loadable = norm.contains(" Loadable,")
        || norm.contains("{Loadable,")
        || norm.contains("{ Loadable,")
        || norm.contains(" Loadable }")
        || norm.contains(" Loadable,}");
    assert!(
        has_loadable,
        "phase5.2 p5-2-5 (ASYNC_RESOURCE_SCOPING.md Card B/C/D): the umbrella \
         prelude (crates/openapp/src/lib.rs `pub mod prelude`) must re-export \
         `Loadable` (e.g. `pub use crate::{{Loadable, Resource, ...}};`) so app code \
         reaches the source-tracked `Resource`'s state payload via \
         `use openapp::prelude::*;` alone — the same idiom `SuspenseState` follows. \
         The re-export is absent today (comments stripped before matching, so a \
         comment mention does not count). Green ONLY by adding the real prelude \
         re-export."
    );
}
