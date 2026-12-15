//! ╔══════════════════════════════════════════════════════════════════════╗
//! ║  INTENTIONAL RED — phase6.4-ProAppStructural p64-11 (about-dialog)     ║
//! ╠══════════════════════════════════════════════════════════════════════╣
//! ║  EXPECTED TO FAIL until phase6.4-ProAppStructural p64-11              ║
//! ║  lands the `about_dialog` / `AboutDialog` public surface and folds it   ║
//! ║  into BOTH the umbrella crate-root `pub use openapp_widgets::{…}` block  ║
//! ║  AND the `pub mod prelude { … }` block of `crates/openapp/src/lib.rs`.   ║
//! ║                                                                         ║
//! ║  DO NOT delete this file. DO NOT add `#[ignore]`. DO NOT weaken or      ║
//! ║  invert its assertions. It is an un-`#[ignore]`'d, falsifiable          ║
//! ║  acceptance gate that flips GREEN only when the real production wiring  ║
//! ║  lands (AP#18 revert-replay: removing the widgets-lib re-export, the     ║
//! ║  umbrella crate-root re-export, OR the prelude entry re-REDs the         ║
//! ║  corresponding path below).                                             ║
//! ║                                                                         ║
//! ║  Registry: docs/build/phase6.4-ProAppStructural/INDEX.md (entry        ║
//! ║  `about-dialog`; the reconcile phase canonicalizes the final card-id).  ║
//! ╚══════════════════════════════════════════════════════════════════════╝
//!
//! # What this witness pins (band-aid-immune; AP#15 — BOTH SITES + dual-export)
//!
//! The Pro-app AboutDialog is a NEW public widget. Per the PUBLIC-WIDGET idiom
//! + Doctrine rule 9 ("reachability is BOTH crates"), a new widget's user
//! surface must be re-exported from BOTH of these DISTINCT sites in
//! `crates/openapp/src/lib.rs`:
//!
//!   (1) the umbrella crate-root re-export — a top-level
//!       `pub use openapp_widgets::{ … about_dialog, AboutDialog … };` line
//!       (so `openapp::AboutDialog` / `openapp::about_dialog` resolve);
//!   (2) the `pub mod prelude { … }` block (~`crates/openapp/src/lib.rs:1409`)
//!       — a DISTINCT block from the top-level `pub use` blocks (so
//!       `use openapp::prelude::*;` reaches the about-dialog surface
//!       unqualified, NOT merely the qualified umbrella path);
//!
//! and from the widgets crate root:
//!
//!   (3) `crates/openapp-widgets/src/lib.rs` re-exports the about-dialog
//!       surface from its (NEW) `about_dialog` module
//!       (`pub use about_dialog::{about_dialog, AboutDialog};`).
//!
//! ## Why this is a DUAL-FORM witness: compile-fail HEADLINE + per-site source
//!
//! This entry's symbols (`about_dialog`, `AboutDialog`) ARE nameable through a
//! linked dependency: `openapp-widgets` is a direct dependency of the `openapp`
//! crate, so a test can write `use openapp_widgets::{about_dialog, AboutDialog};`
//! and `use openapp::{about_dialog, AboutDialog};` directly — these are real
//! `use` paths that FAIL TO COMPILE on `main` because the names are absent
//! (E0432 / E0433 / E0412). So unlike a pure documented-but-absent FFI surface,
//! the HONEST headline form here is a *compile-reachability* witness: each
//! `use` is referenced by a fn-pointer binding (`let _f: fn(Signal<bool>) ->
//! AboutDialog = about_dialog;`) so the file fails to COMPILE on `main` (names
//! absent) and greens only once BOTH the widgets-lib re-export AND the umbrella
//! re-exports carry the symbol.
//!
//! BUT a single missing path explodes the whole crate's `--tests` build, so a
//! compile-only witness cannot DISCRIMINATE "crate-root re-export missing" from
//! "prelude entry missing" — both halves of the BOTH-SITES contract would look
//! identical (the crate doesn't compile either way). To make a crate-root-only
//! add (the easy half) NOT false-green the prelude half, this witness ALSO
//! carries the proven per-site SOURCE-PRESENCE arms (the precedent set by the
//! sibling `dock_public_surface_both_sites.rs` /
//! `spec_red_p64_splash_screen_public_surface.rs` and
//! `spec_red_arch-s3-interaction-primitives.rs`): read the production `lib.rs`
//! files, comment-strip them, EXTRACT the `pub mod prelude { … }` block body by
//! matched-brace span, and assert each symbol is present at its REQUIRED,
//! MUTUALLY-EXCLUSIVE source region. NOTE: the per-site arms are
//! SOURCE-PRESENCE; the dual-export arm is COMPILE-REACHABILITY.
//!
//! ## Why BOTH SITES — the false-green this forecloses (Doctrine rule 9)
//!
//! The crux of the BOTH-SITES idiom is that the prelude block is a SEPARATE
//! `pub mod prelude { … }` body, so a maker who adds ONLY the crate-root
//! `pub use openapp_widgets::{ … AboutDialog … }` line (the easy half) would
//! make `openapp::AboutDialog` resolve while leaving `use openapp::prelude::*;`
//! DEAD for the about-dialog surface. To make that false-green impossible, this
//! witness EXTRACTS the `pub mod prelude { … }` block body (the matched-brace
//! span starting at the `pub mod prelude {` line) and asserts the about-dialog
//! symbols appear INSIDE that extracted block — NOT merely somewhere in the
//! file. A crate-root-only add lands the symbols OUTSIDE the prelude span, so
//! the prelude assertion stays RED. Symmetrically the crate-root assertion
//! reads the file with the prelude block body REMOVED, so a prelude-only add
//! cannot satisfy the crate-root assertion. The two halves are mutually
//! exclusive source regions — neither can be greened by an add to the other.
//!
//! # RED STATE (verified by `cargo test -p openapp --test
//! #  seam_p64_about_dialog_public_surface_dual_export` on `main` at authoring)
//!
//! Every about-dialog symbol is absent from `crates/openapp/src/lib.rs` (both
//! the crate-root re-exports and the prelude block) and from
//! `crates/openapp-widgets/src/lib.rs` (verified at authoring:
//! `grep -rn 'about_dialog\|AboutDialog' crates/*/src` is empty). So the
//! compile-reachability arm fails to COMPILE (E0432/E0433/E0412), which makes
//! the whole test target RED. The absence IS the about-dialog public-surface
//! gap.
//!
//! # is_red = true
//!
//! A genuine downstream failure: the `use` paths fail to resolve (the crate
//! does not compile) AND, once it does, each per-site `assert!` fails because
//! the planned production symbol is not present at its required source region.
//! It greens ONLY when the about-dialog card lands the re-exports at BOTH sites
//! + the widgets crate root.
//!
//! # The mutations that flip GREEN → RED (greenability + AP#18 revert-replay)
//!
//!   M1: remove the about-dialog entries from the crate-root `pub use
//!       openapp_widgets::{ … }` block in `crates/openapp/src/lib.rs`
//!       → `crate_root_reexports_about_dialog_surface` RED AND the dual-export
//!       arm's `use openapp::{about_dialog as _r1, AboutDialog as _R1};` fails
//!       to compile (`openapp::AboutDialog` no longer resolves).
//!   M2: remove the about-dialog entries from the `pub mod prelude { … }` block
//!       → `prelude_block_reexports_about_dialog_surface` RED AND the dual-
//!       export arm's `mod via_prelude { use openapp::prelude::*; … }` block
//!       fails to compile (`use openapp::prelude::*;` no longer reaches the
//!       about-dialog surface unqualified).
//!   M3: remove the about-dialog re-export from
//!       `crates/openapp-widgets/src/lib.rs`
//!       → `widgets_crate_root_reexports_about_dialog_surface` RED AND the
//!       dual-export arm's `use openapp_widgets::{about_dialog, AboutDialog};`
//!       fails to compile (the umbrella + widgets root have nothing to pull).
//!
//! # Production mechanism it greens on (planned wiring)
//!
//!   about-dialog card: a NEW `about_dialog` module in `crates/openapp-widgets/
//!   src/about_dialog.rs` defines a NON-GENERIC `pub struct AboutDialog` + the
//!   `pub fn about_dialog(visible: Signal<bool>) -> AboutDialog` free-fn builder
//!   (PUBLIC-WIDGET idiom: consuming → Self builders —
//!   `.app_name(impl Into<MaybeSignal<String>>)` / `.version(…)` /
//!   `.copyright(…)` / `.credits(…)` / `.accessibility(…)`). AboutDialog OWNS
//!   the templated state (app_name / version / copyright / credits as
//!   `MaybeSignal<String>`, plus the caller-owned `visible: Signal<bool>`) and
//!   is a thin TEMPLATE over the SHIPPED `ModalDialog<Column, Button>`
//!   substrate: its `Renderable`/`Widget` impls compose a body
//!   `Column` of `Text` leaves + an OK/Close action `Button`, then delegate
//!   paint/layout/event/accessibility to an internally-held `ModalDialog`
//!   (FIXED body + action types → AboutDialog is NON-GENERIC, no `C/A` params
//!   leak to the public surface — the key simplification vs the generic
//!   `ModalDialog`). Visibility is SELF-MANAGING (read via the held
//!   `ModalDialog`'s `visible.get()`/`peek()` subscription in its OWN
//!   layout/paint body — the existing ModalDialog idiom — NOT a `dynamic()`/
//!   `show` reactive swap node, because the reactive subtree-swap path is dead
//!   on the real prod mount; see MEMORY react-gap P0). `crates/openapp-widgets/
//!   src/lib.rs` re-exports the surface (`mod about_dialog;` near :98-108 +
//!   `pub use about_dialog::{about_dialog, AboutDialog};` near :369); the
//!   umbrella folds it into BOTH the crate-root `pub use openapp_widgets::{ … }`
//!   block (lib.rs:724-726) AND the `pub mod prelude { … }` block (lib.rs:1409-
//!   1426) per Doctrine rule 9. This witness pins only the public-surface half;
//!   the behavioral witness (the body `Column` of `Text` rows recording a
//!   `DrawParagraph` per non-empty template row on a `MockPainter` when
//!   `visible == true`) is a sibling target.

#![forbid(unsafe_code)]

use std::path::PathBuf;

// ───────────────────────────────────────────────────────────────────────
// DUAL-EXPORT COMPILE-REACHABILITY ARM (the HEADLINE) — fails to COMPILE on
// `main`. Three `use` forms + a fn-pointer binding that REFERENCES each named
// symbol so the file cannot compile until the surface exists at the widgets
// root, the umbrella crate root, AND the prelude block:
//
//   (a) `use openapp_widgets::{about_dialog, AboutDialog};` resolves (the
//       widgets-crate root re-export);
//   (b) `use openapp::{about_dialog as _r1, AboutDialog as _R1};` resolves
//       (the umbrella crate-root re-export);
//   (c) a `mod via_prelude { use openapp::prelude::*; … }` block names
//       `about_dialog` + `AboutDialog` so a crate-root-only add cannot
//       false-green the prelude half via this arm.
//
// Each name is REFERENCED by a fn-pointer binding of the spec'd builder type
// `fn(openapp_signals::Signal<bool>) -> AboutDialog`, so an unused-import lint
// can never hollow the witness and the names are load-bearing. Bodies never
// run — these are purely name-resolution proofs. (Per the rationale in the
// banner, a single missing path explodes the whole crate's `--tests` build, so
// the per-site DISCRIMINATION is carried by the SOURCE-PRESENCE arms further
// down; this arm is the end-to-end compile backstop + the dual-export proof.)
// ───────────────────────────────────────────────────────────────────────

// (a) widgets-crate root path + (b) umbrella crate-root path.
#[allow(unused_imports)]
use openapp::{about_dialog as _r1, AboutDialog as _R1};
#[allow(unused_imports)]
use openapp_widgets::{about_dialog, AboutDialog};

// (c) prelude glob path — a DISTINCT module so a crate-root-only add cannot
// satisfy it (the prelude block must carry the symbols for `use openapp::
// prelude::*;` to reach them unqualified).
mod via_prelude {
    #[allow(unused_imports)]
    use openapp::prelude::*;

    // Reference both symbols through the prelude glob via fn-pointer bindings
    // of the spec'd builder signature, so the prelude path is load-bearing.
    #[allow(dead_code)]
    fn _prelude_reaches_about_dialog() {
        let _f: fn(openapp_signals::Signal<bool>) -> AboutDialog = about_dialog;
        let _: fn(openapp_signals::Signal<bool>) -> AboutDialog = _f;
    }
}

/// The HEADLINE: the about-dialog builder + type are reachable through the
/// umbrella crate root (`openapp::about_dialog` / `openapp::AboutDialog`) with
/// the spec'd signature `fn(Signal<bool>) -> AboutDialog`. Names them via a
/// fn-pointer binding so removing the umbrella re-export re-REDs the COMPILE.
#[test]
fn about_dialog_dual_export_names_resolve_at_both_sites() {
    fn _names() {
        // (b) umbrella crate-root path — the spec'd builder signature.
        let _f: fn(openapp_signals::Signal<bool>) -> openapp::AboutDialog = openapp::about_dialog;
        let _: fn(openapp_signals::Signal<bool>) -> openapp::AboutDialog = _f;
        // (a) widgets-crate root path — same builder, named through the
        // widgets crate root (re-exported above).
        let _g: fn(openapp_signals::Signal<bool>) -> AboutDialog = about_dialog;
        let _: fn(openapp_signals::Signal<bool>) -> AboutDialog = _g;
        // Both umbrella-root aliases name the same surface.
        let _h: fn(openapp_signals::Signal<bool>) -> _R1 = _r1;
        let _: fn(openapp_signals::Signal<bool>) -> _R1 = _h;
    }
    let _: fn() = _names;
}

// ───────────────────────────────────────────────────────────────────────
// SOURCE-PRESENCE helpers (per-site discrimination — the false-green
// foreclosure the compile arm above cannot give on its own).
// ───────────────────────────────────────────────────────────────────────

/// The two about-dialog public-surface symbols this entry introduces. Each
/// must be re-exported at the umbrella crate root (so `openapp::AboutDialog`
/// resolves) AND folded into the `pub mod prelude` block (so `use openapp::
/// prelude::*;` reaches it) — Doctrine rule 9 ("reachability is BOTH crates").
const ABOUT_DIALOG_SYMBOLS: &[&str] = &[
    "about_dialog", // free-fn builder: `fn(Signal<bool>) -> AboutDialog`
    "AboutDialog",  // the non-generic templated modal-dialog widget
];

/// Absolute path to a workspace `crates/<crate>/src/lib.rs`, resolved from
/// this test crate's manifest dir (`crates/openapp`).
fn crate_src_lib(crate_dir: &str) -> PathBuf {
    // CARGO_MANIFEST_DIR for this test = `<workspace>/crates/openapp`.
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace = manifest
        .parent() // crates/
        .and_then(|p| p.parent()) // workspace root
        .expect("openapp manifest dir has a crates/ parent and a workspace root");
    workspace.join("crates").join(crate_dir).join("src/lib.rs")
}

/// Strip Rust comments so a symbol mentioned only in a `//` comment or a
/// `/* … */` block (e.g. a "pre-check grep returned no occurrences" note, or
/// a doc-comment naming a future symbol) can NOT false-green the presence
/// assertions. Handles line comments, block comments, and skips string
/// literals so a `"//"` inside a string is not mistaken for a comment start.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Extract the body of the `pub mod prelude { … }` block by matched-brace
/// span: find the `pub mod prelude {` opener, then walk braces to its close.
/// Returns `(prelude_body, file_without_prelude_body)` so the two presence
/// assertions read MUTUALLY EXCLUSIVE source regions — a crate-root-only add
/// lands OUTSIDE the prelude body, and a prelude-only add lands OUTSIDE the
/// "rest of file". This is the false-green foreclosure (Doctrine: extract the
/// prelude body so a top-level-only add can't false-green).
fn split_prelude_block(src: &str) -> (String, String) {
    let opener = "pub mod prelude {";
    let open_idx = src
        .find(opener)
        .expect("crates/openapp/src/lib.rs must contain a `pub mod prelude {` block");
    // The brace that opens the block is the last char of `opener`.
    let brace_open = open_idx + opener.len() - 1;
    let bytes = src.as_bytes();
    let mut depth = 0usize;
    let mut close_idx = None;
    let mut i = brace_open;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    close_idx = Some(i);
                    break;
                }
            }
            _ => {}
        }
        i += 1;
    }
    let close_idx =
        close_idx.expect("`pub mod prelude {` block must have a matching closing brace");
    // Body = between the opening and closing brace (exclusive).
    let body = src[brace_open + 1..close_idx].to_string();
    // Rest = everything OUTSIDE the prelude body (before the opener + after
    // the close). A crate-root re-export lives here, never in `body`.
    let mut rest = String::with_capacity(src.len());
    rest.push_str(&src[..brace_open + 1]);
    rest.push_str(&src[close_idx..]);
    (body, rest)
}

/// `true` iff `haystack` contains `needle` as a WHOLE word (so `AboutDialog`
/// does not match inside `AboutDialogBuilder`, and `about_dialog` does not
/// match inside `about_dialog_internal`). Word chars = `[A-Za-z0-9_]`.
fn contains_word(haystack: &str, needle: &str) -> bool {
    let nb = needle.as_bytes();
    let hb = haystack.as_bytes();
    if nb.is_empty() {
        return false;
    }
    let mut start = 0;
    while let Some(rel) = haystack[start..].find(needle) {
        let pos = start + rel;
        let before_ok = pos == 0 || !is_word_byte(hb[pos - 1]);
        let after = pos + nb.len();
        let after_ok = after >= hb.len() || !is_word_byte(hb[after]);
        if before_ok && after_ok {
            return true;
        }
        start = pos + 1;
    }
    false
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

// ───────────────────────────────────────────────────────────────────────
// SITE (1) — crate-root re-export: `openapp::AboutDialog` resolves.
//
// Reads `crates/openapp/src/lib.rs` with the `pub mod prelude { … }` body
// REMOVED, comment-stripped, so a prelude-only add cannot satisfy this and a
// comment mention cannot false-green it. Each about-dialog symbol must appear
// in a crate-root `pub use openapp_widgets::{ … }` re-export.
// ───────────────────────────────────────────────────────────────────────
#[test]
fn crate_root_reexports_about_dialog_surface() {
    let lib = crate_src_lib("openapp");
    let src =
        std::fs::read_to_string(&lib).unwrap_or_else(|e| panic!("read {}: {e}", lib.display()));
    let (_prelude_body, outside_prelude) = split_prelude_block(&src);
    let code = strip_comments(&outside_prelude);

    // The crate-root re-export must flow from `openapp_widgets` (the widgets
    // crate is where the about-dialog card defines the surface).
    assert!(
        code.contains("openapp_widgets"),
        "sanity: lib.rs (outside the prelude block) must re-export from \
         openapp_widgets"
    );

    for sym in ABOUT_DIALOG_SYMBOLS {
        assert!(
            contains_word(&code, sym),
            "GAP (about-dialog, site 1/crate-root): `crates/openapp/src/lib.rs` \
             must re-export `{sym}` at the umbrella crate root (fold it into the \
             Dialog-family `pub use openapp_widgets::{{ … {sym} … }}` block near \
             lib.rs:724-726, OUTSIDE the `pub mod prelude` block) so \
             `openapp::{sym}` resolves in app code. It is absent today — this is \
             the about-dialog crate-root public-surface gap. Greens when the \
             about-dialog card adds the crate-root re-export; AP#18: removing it \
             re-REDs this."
        );
    }
}

// ───────────────────────────────────────────────────────────────────────
// SITE (2) — prelude block: `use openapp::prelude::*;` reaches the surface.
//
// EXTRACTS the `pub mod prelude { … }` block body (matched-brace span) and
// asserts the about-dialog symbols are present INSIDE it, comment-stripped. A
// crate-root-only add lands the symbols OUTSIDE this body → stays RED. This is
// the false-green foreclosure (Doctrine: extract the prelude block body so a
// top-level-only add can't false-green).
// ───────────────────────────────────────────────────────────────────────
#[test]
fn prelude_block_reexports_about_dialog_surface() {
    let lib = crate_src_lib("openapp");
    let src =
        std::fs::read_to_string(&lib).unwrap_or_else(|e| panic!("read {}: {e}", lib.display()));
    let (prelude_body, _outside) = split_prelude_block(&src);
    let code = strip_comments(&prelude_body);

    // The prelude block re-exports through `crate::{ … }` (it lives in the
    // umbrella crate, so it pulls from `crate`, not `openapp_widgets`). Sanity
    // that we extracted a real prelude body and not an empty span.
    assert!(
        code.contains("pub use crate::"),
        "sanity: the extracted `pub mod prelude` body must contain its \
         `pub use crate::{{ … }}` re-exports (extraction span is wrong if not)"
    );

    for sym in ABOUT_DIALOG_SYMBOLS {
        assert!(
            contains_word(&code, sym),
            "GAP (about-dialog, site 2/prelude): the `pub mod prelude {{ … }}` \
             block in `crates/openapp/src/lib.rs` (~:1409) must fold in `{sym}` \
             (a `pub use crate::{{ … {sym} … }}` line INSIDE the prelude block) \
             so `use openapp::prelude::*;` reaches it unqualified. It is absent \
             from the extracted prelude body today — a crate-root-only \
             re-export does NOT satisfy this (the symbol must be INSIDE the \
             prelude span). This is the about-dialog prelude public-surface \
             gap. Greens when the about-dialog card folds it into the prelude; \
             AP#18: removing the prelude entry re-REDs this."
        );
    }
}

// ───────────────────────────────────────────────────────────────────────
// SITE (3) — widgets crate root: the umbrella has a surface to re-export.
//
// `crates/openapp-widgets/src/lib.rs` must re-export the about-dialog surface
// from its (NEW) `about_dialog` module. Without this, sites (1) and (2) have
// nothing to pull.
// ───────────────────────────────────────────────────────────────────────
#[test]
fn widgets_crate_root_reexports_about_dialog_surface() {
    let lib = crate_src_lib("openapp-widgets");
    let src =
        std::fs::read_to_string(&lib).unwrap_or_else(|e| panic!("read {}: {e}", lib.display()));
    let code = strip_comments(&src);

    for sym in ABOUT_DIALOG_SYMBOLS {
        assert!(
            contains_word(&code, sym),
            "GAP (about-dialog, site 3/widgets-root): \
             `crates/openapp-widgets/src/lib.rs` must re-export `{sym}` from its \
             (NEW) `about_dialog` module (`mod about_dialog;` near :98-108 + \
             `pub use about_dialog::{{ about_dialog, AboutDialog }};` near :369) \
             so the umbrella can re-export it in turn. It is absent today — the \
             `about_dialog` module does not exist. This is the about-dialog \
             widgets-crate public-surface gap. Greens when the about-dialog \
             card lands `crates/openapp-widgets/src/about_dialog.rs` + its \
             re-export; AP#18: removing it re-REDs this."
        );
    }
}
