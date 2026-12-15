//! INTENTIONAL RED — source-presence guard for the Phase 6.5 DevTools-scroll
//! single-translate enabler: the `VirtualList::parent_offset_windowing` builder.
//!
//! EXPECTED TO FAIL until phase6.5-devtools-scroll p6-5-01 adds the builder.
//!
//! ## Gap (file:line)
//!
//! `crates/openapp-widgets/src/virtual_list/widget.rs` — the
//! `impl<M, W> VirtualList<M, W>` block (widget.rs:129-243) declares `new`,
//! `row_height`, `scroll`, `accessibility`, `controller`, `model_len`,
//! `content_height`, and `row_at`, but NO `parent_offset_windowing` builder.
//! The double-translate composition (VirtualList self-translates from its own
//! controller at widget.rs:327 `- oy` AND a wrapping ScrollArea makes the
//! runtime translate the child at scroll.rs:1432) is resolved by mechanism (iii):
//! a VirtualList variant that WINDOWS from the parent offset but does NOT
//! self-translate. `parent_offset_windowing(true)` selects that mode (default
//! `false` = today's byte-identical self-translate behavior).
//!
//! ## Why RED today
//!
//! The builder does not exist, so this guard fails at the genuine
//! source-presence assertion (the exact spec'd signature is absent in live,
//! comment-stripped code) — NOT a compile error, NOT a missing-file panic
//! dressed as the assertion.
//!
//! ## Why source-presence (band-aid immunity)
//!
//! This pins the public-surface SHAPE so the behavioral single-translate
//! witness cannot be band-aided by a private/differently-named helper. The
//! mechanism MUST be reachable as the documented public builder
//! `pub fn parent_offset_windowing(mut self, enabled: bool) -> Self` on
//! `impl<M, W> VirtualList<M, W>`. Comments (`//` line AND `/* */` block) are
//! STRIPPED before matching, so a doc-comment or commented-out stub cannot
//! false-GREEN this. The full spec'd signature head is pinned, not a loose
//! substring. (Precedent: `spec_red_arch-s3-interaction-primitives.rs` and
//! `spec_red_p5_3_virtual_list_api.rs` — read crate src, strip comments, assert
//! the FULL spec'd signature.)
//!
//! ## Greens on
//!
//! phase6.5-devtools-scroll p6-5-01 — add the
//! `pub fn parent_offset_windowing(mut self, enabled: bool) -> Self` builder to
//! `VirtualList` (the single-translate enabler).
//!
//! ## AP#18 revert-replay
//!
//! Renaming or removing the `parent_offset_windowing` builder (or changing its
//! spec'd signature) must re-RED this witness.
//!
//! ## DO NOT
//!
//! DO NOT delete this test, DO NOT add `#[ignore]`, DO NOT comment it out, DO
//! NOT weaken/invert its assertions. A RED status here is the executable
//! acceptance gate, not a CI failure to "fix" by editing the test.
//!
//! ## Registry
//! docs/build/phase6.5-devtools-scroll/INDEX.md (composition card p6-5-01).

/// Read a file relative to this crate's manifest dir (crates/openapp-widgets).
/// Returns `Some(text)` if present; `None` only if the file is genuinely
/// missing (re-anchor the witness if the crate layout moved).
fn try_read_relative(relative_path: &str) -> Option<String> {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs).ok()
}

/// Strip `/* */` block comments AND `//` line comments so a doc-comment or
/// commented-out stub of the signature cannot false-GREEN the guard.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse ASCII whitespace runs to a single space so signature matching is
/// robust to formatting / line-wrapping in the source.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ─────────────────────────────────────────────────────────────────────────
// Guard — the `pub fn parent_offset_windowing(mut self, enabled: bool) -> Self`
//         builder lands on `impl<M, W> VirtualList<M, W>` in
//         crates/openapp-widgets/src/virtual_list/widget.rs.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn virtual_list_declares_parent_offset_windowing_builder() {
    let src = match try_read_relative("src/virtual_list/widget.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp-widgets/src/virtual_list/widget.rs — \
             re-anchor this witness if the crate layout moved. (INDEX \
             docs/build/phase6.5-devtools-scroll/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    // Precondition: the owning impl block exists (so this guard pins a *new
    // builder on an existing type*, not a wholesale-missing widget).
    assert!(
        norm.contains("impl<M, W> VirtualList<M, W>"),
        "precondition: src/virtual_list/widget.rs should already declare \
         `impl<M, W> VirtualList<M, W>` (the builder-method impl block)."
    );

    // The load-bearing assertion: the EXACT spec'd public builder signature is
    // present in live (comment-stripped) code. RED today because the builder
    // does not exist.
    assert!(
        norm.contains("pub fn parent_offset_windowing(mut self, enabled: bool) -> Self"),
        "phase6.5-devtools-scroll p6-5-01: VirtualList must declare the single-translate \
         enabler builder \
         `pub fn parent_offset_windowing(mut self, enabled: bool) -> Self` on \
         `impl<M, W> VirtualList<M, W>` (default false = today's self-translate behavior; \
         true = window-from-parent-offset, no self-translate — so a wrapping ScrollArea owns \
         the single runtime translate). It is absent in live (comment-stripped) code. \
         (AP#18: renaming/removing this builder must re-RED this guard.)"
    );
}
