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

#[test]
fn p61_b1_loadable_reloading_variant_present() {
    let code = reactive_code();
    assert!(
        code.contains(&canon("Reloading(T)")),
        "[phase6.1 p61-03 / B1] stale-while-revalidate requires the value-carrying \
         5th variant `Reloading(T)` on `pub enum Loadable<T, E>` in \
         crates/openapp-widget/src/reactive.rs (between `Loading` and `Ready(T)`) — \
         it carries the PRIOR good value so old content stays visible while a \
         refresh is in flight. A unit `Reloading` without the `(T)` payload \
         would not satisfy this presentation contract."
    );
}

// Card p61-04 (B1b) — the 5-arm render sugar gains a `reloading` arm.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn p61_b1_loadable_render_sugar_reloading_arm_present() {
    let code = reactive_code();
    assert!(
        code.contains(&canon("reloading: impl Fn(&T)")),
        "The loadable renderer must accept a reloading branch receiving &T, \
         so callers can render prior data while a refresh is pending."
    );
}
