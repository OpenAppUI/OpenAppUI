//! Retained presentation-surface gates. Lifecycle behavior is covered in behav_5.

#![forbid(unsafe_code)]

use std::path::PathBuf;

fn workspace_root() -> PathBuf {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::resolve_workspace_root()
}

fn reactive_src_path() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("openapp-widget")
        .join("src")
        .join("reactive.rs")
}

fn reactive_src_or_empty() -> String {
    std::fs::read_to_string(reactive_src_path()).unwrap_or_default()
}

fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

fn canon(s: &str) -> String {
    let despaced: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    despaced
        .replace(",)", ")")
        .replace(",>", ">")
        .replace(",}", "}")
}

fn reactive_code() -> String {
    canon(&strip_comments(&reactive_src_or_empty()))
}

// ─────────────────────────────────────────────────────────────────────────
// Sanity floor — the haystack must contain the KNOWN-present sibling surface
// (`SuspenseState` + `suspend`), else the read/strip/canon infra broke and a
// later RED assertion could falsely "pass" by querying garbage. This must always
// hold (today AND after p5-2-3..p5-2-5 land). If THIS fails, fix the test infra;
// do NOT touch the RED assertions below.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn p5_2_reactive_source_hosts_known_suspense_surface() {
    let code = reactive_code();
    assert!(
        !code.is_empty(),
        "p5-2 sanity floor: crates/openapp-widget/src/reactive.rs read empty — the \
         module moved or the reader broke. Resolve the infra before trusting the RED \
         assertions."
    );
    assert!(
        code.contains(&canon("pub enum SuspenseState<T>")),
        "p5-2 sanity floor: comment-stripped reactive.rs must still contain the \
         known-present `pub enum SuspenseState<T>` (reactive.rs:1457) — the source \
         layout moved or strip_comments()/canon() broke. Fix the infra; do NOT touch \
         the RED guards."
    );
    assert!(
        code.contains(&canon("pub fn suspend<T, L, R>")),
        "p5-2 sanity floor: comment-stripped reactive.rs must still contain the \
         known-present `pub fn suspend<T, L, R>` (reactive.rs:1502) — the strip/canon \
         infra broke or `suspend` was renamed. Fix the infra; do NOT touch the RED \
         guards."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Card B (p5-2-3) — `Loadable<T,E>` 4-state payload + the 4-arm render sugar.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn p5_2_loadable_enum_four_arms_present() {
    let code = reactive_code();
    assert!(
        code.contains(&canon("pub enum Loadable<T, E>")),
        "[phase5.2 p5-2-3 / B] The async-data primitive requires \
         `pub enum Loadable<T, E> {{ Idle, Loading, Ready(T), Failed(E) }}` in \
         crates/openapp-widget/src/reactive.rs (beside the existing SuspenseState at \
         reactive.rs:1457) — ABSENT on this tree. INTENTIONAL RED — do NOT delete or \
         #[ignore]; greens only when p5-2-3 lands the enum. AP#18: removing it re-REDs \
         this guard."
    );
    // All four spec-locked arms (ASYNC_RESOURCE_SCOPING.md §"v0.1 scope" Card B).
    // `Ready(T)` / `Failed(E)` pin the payload-carrying shape; `Idle` / `Loading`
    // pin the two unit arms — so a 2-arm SuspenseState clone cannot vacuously green.
    for arm in ["Idle", "Loading", "Ready(T)", "Failed(E)"] {
        assert!(
            code.contains(&canon(arm)),
            "[phase5.2 p5-2-3 / B] `Loadable<T, E>` must expose the spec'd arm `{arm}` \
             (the four states are Idle | Loading | Ready(T) | Failed(E)) — absent on \
             this tree. The EXACT four-arm shape is required so a 2-arm SuspenseState \
             clone does not vacuously green. INTENTIONAL RED — greens only when p5-2-3 \
             lands the arm; AP#18: removing/renaming it re-REDs this guard."
        );
    }
}

#[test]
fn p5_2_loadable_render_sugar_present() {
    let code = reactive_code();
    assert!(
        code.contains(&canon("pub fn loadable")),
        "[phase5.2 p5-2-3 / B] The async-data render side requires a 4-arm \
         `suspend`-style sugar fn `pub fn loadable(state: Signal<Loadable<T, E>>, \
         idle, loading, ready, failed) -> Dynamic<..>` in \
         crates/openapp-widget/src/reactive.rs (extends the existing 2-arm `suspend` \
         at reactive.rs:1502, keyed on the Loadable discriminant) — ABSENT on this \
         tree. INTENTIONAL RED — do NOT delete or #[ignore]; greens only when p5-2-3 \
         lands the sugar fn. AP#18: removing it re-REDs this guard."
    );
    // It must be DRIVEN by a readable `Loadable<T, E>` signal (the reactive
    // source the sugar tracks) — pins it to the Loadable payload, not a bare bool.
    assert!(
        code.contains(&canon("state: impl Into<ReadSignal<Loadable<T, E>>>")),
        "[phase5.2 p5-2-3 / B] the `loadable` sugar must take a \
         `state: impl Into<ReadSignal<Loadable<T, E>>>` driver (any readable signal, \
         `Resource::state_signal()` included)."
    );
    // All four render-branch params (one per Loadable arm) — so a 2-arm
    // (loading/ready only) stub borrowed from `suspend` stays RED.
    for branch in ["idle:", "loading:", "ready:", "failed:"] {
        assert!(
            code.contains(&canon(branch)),
            "[phase5.2 p5-2-3 / B] the `loadable` sugar must take one render branch \
             per arm — the `{branch}` parameter is absent. The full four-branch shape \
             (idle / loading / ready / failed) is required so a 2-arm SuspenseState-style \
             stub does not vacuously green. INTENTIONAL RED — greens only when p5-2-3 \
             lands the branch; AP#18: removing it re-REDs this guard."
        );
    }
}
