//! §3.4 RETIREMENT witness — the `SaveScope`/`enter_save` extension hatch
//! is DELETED (owner-ruled "delete the hatch").
//!
//! ## What was retired and why
//!
//! `Painter::enter_save(&mut self) -> SaveScope<'_>` was a REQUIRED trait
//! method returning a RAII guard (`SaveScope`, whose `Drop` called
//! `restore()`). Its sole constructor `SaveScope::new` was crate-private to
//! `openapp-paint`, so NO external `impl Painter` could ever return a real
//! guard — every one of the ~150 `impl Painter` sites across the workspace
//! either hand-wrote `self.save(); SaveScope::new(self)` (crate-internal
//! only) or stubbed `unreachable!("SaveScope::new is crate-private…")`.
//! Production usage was ZERO: real widget code hand-pairs `save()`/
//! `restore()` through `&mut dyn Painter`, and the generic `with_save`
//! convenience helper inlines its OWN save/restore pair (it never called
//! `enter_save`). The hatch's only effect was forcing every impl to carry a
//! dead, mispairing-prone stub — a trap ratified nowhere anymore. So it was
//! deleted at the root.
//!
//! ## RED form (AP#15 canonical SOURCE-PRESENCE absence certificate)
//!
//! Following the precedent
//! `crates/openapp-widget/tests/spec_2/spec_red_arch-s3-interaction-primitives.rs`:
//! read the crate source via `std::fs::read_to_string`, strip line-comments
//! (so a doc-comment quoting the retired symbol cannot false-green the scan),
//! normalize whitespace, and assert the ABSENCE of the retired declarations.
//! These are RED at the pre-retirement HEAD (the symbols still exist there)
//! and flip GREEN exactly when the hatch is deleted. No `#[should_panic]`,
//! no `trybuild`: source-presence references no crate symbols, always
//! COMPILES, and is feature-independent.
//!
//! ## What is NOT retired (the surviving contract, pinned elsewhere)
//!
//! `save`/`restore` (the manual state-stack primitives) and the generic
//! `with_save<R>` convenience helper STAY. Their save/restore-balance
//! contract remains audited by
//! `crates/openapp-paint/tests/conf_s3_3_4_state.rs`,
//! `crates/openapp-paint/tests/cov_s3_34_save_restore_stack_depth_balance.rs`,
//! and `crates/openapp-paint/tests/seam_extension_painter_contract.rs`. This
//! file pins ONLY the retirement of the hatch.

#![forbid(unsafe_code)]

// ───────────────────────────────────────────────────────────────────
// SOURCE-PRESENCE helpers (copied verbatim from the AP#15 precedent
// crates/openapp-widget/tests/spec_2/spec_red_arch-s3-interaction-primitives.rs),
// plus a line-comment stripper so a doc-comment quoting a retired symbol
// cannot false-green the ABSENCE scan.
// ───────────────────────────────────────────────────────────────────

/// Reads a file relative to this crate's manifest dir (crates/openapp-paint).
fn read_crate_source(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs)
        .unwrap_or_else(|e| panic!("failed to read crate source {abs}: {e}"))
}

/// Collapse all ASCII whitespace runs to a single space so signature
/// matching is robust to formatting / line-wrapping in the source.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Drop every line whose trimmed start is `//` (line-comments + doc-comments)
/// so a comment quoting a retired symbol cannot false-green a `contains` scan.
fn strip_line_comments(s: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(s)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

// ═══════════════════════════════════════════════════════════════════
// RETIREMENT PIN 1 — `fn enter_save` is GONE from the Painter trait.
//
// The trait method `fn enter_save(&mut self) -> SaveScope<'_>` is deleted.
// The comment-stripped, whitespace-normalized `src/painter.rs` must contain
// NO `fn enter_save` declaration anywhere (the trait method, the in-file
// `NoopPainter` test impl, and every downstream impl are all gone).
// ═══════════════════════════════════════════════════════════════════

/// **§3.4 — `Painter::enter_save` is retired.** ABSENCE certificate: the
/// comment-stripped `src/painter.rs` contains no `fn enter_save`. RED at the
/// pre-retirement HEAD (the trait method + the `NoopPainter` impl declare it);
/// GREEN once the hatch is deleted.
#[test]
fn enter_save_is_gone_from_painter_trait() {
    let src = read_crate_source("src/painter.rs");
    let code = strip_line_comments(&src);
    let norm = normalize_ws(&code);
    assert!(
        !norm.contains("fn enter_save"),
        "the `enter_save` extension hatch is retired (owner-ruled): \
         src/painter.rs must declare NO `fn enter_save` — neither the \
         `Painter` trait method nor the in-file `NoopPainter` test impl. \
         Found a `fn enter_save` declaration still present."
    );
}

// ═══════════════════════════════════════════════════════════════════
// RETIREMENT PIN 2 — the `SaveScope` type is GONE.
//
// `struct SaveScope`, its `impl` block (the `new` constructor), and its
// `impl Drop` are all deleted. The comment-stripped `src/painter.rs` must
// contain no `struct SaveScope` and no `SaveScope::new`.
// ═══════════════════════════════════════════════════════════════════

/// **§3.4 — the `SaveScope` RAII guard type is retired.** ABSENCE
/// certificate: the comment-stripped `src/painter.rs` contains no
/// `struct SaveScope` and no `SaveScope::new` constructor. RED at the
/// pre-retirement HEAD; GREEN once the type is deleted.
#[test]
fn save_scope_type_is_gone_from_painter_source() {
    let src = read_crate_source("src/painter.rs");
    let code = strip_line_comments(&src);
    let norm = normalize_ws(&code);
    assert!(
        !norm.contains("struct SaveScope"),
        "the `SaveScope` RAII guard type is retired (owner-ruled): \
         src/painter.rs must declare NO `struct SaveScope`. Found the \
         struct still present."
    );
    assert!(
        !norm.contains("SaveScope :: new") && !norm.contains("SaveScope::new"),
        "the `SaveScope::new` constructor is retired with the type: \
         src/painter.rs must contain NO `SaveScope::new` call site. Found \
         one still present."
    );
}

// ═══════════════════════════════════════════════════════════════════
// RETIREMENT PIN 3 — `SaveScope` is dropped from the crate-root re-export.
//
// `crates/openapp-paint/src/lib.rs` previously re-exported the type via
// `pub use painter::{Painter, SaveScope};`. The `SaveScope` name must be
// gone from that re-export line so the type is no longer part of the public
// crate surface.
// ═══════════════════════════════════════════════════════════════════

/// **§3.4 — `SaveScope` is dropped from the `openapp-paint` public
/// surface.** ABSENCE certificate: the comment-stripped `src/lib.rs`
/// `pub use painter::{…}` re-export no longer names `SaveScope`. RED at the
/// pre-retirement HEAD (`pub use painter::{Painter, SaveScope};`); GREEN once
/// the re-export drops it. Scans the whole comment-stripped `lib.rs` for any
/// surviving `SaveScope` mention so a stray re-export or doc-list entry can't
/// slip through.
#[test]
fn save_scope_is_gone_from_crate_reexport() {
    let src = read_crate_source("src/lib.rs");
    let code = strip_line_comments(&src);
    let norm = normalize_ws(&code);
    assert!(
        !norm.contains("SaveScope"),
        "the `SaveScope` type is retired (owner-ruled): src/lib.rs must no \
         longer name `SaveScope` — neither in the `pub use painter::{{…}}` \
         re-export nor anywhere else in the crate root. Found a surviving \
         `SaveScope` mention."
    );
}
