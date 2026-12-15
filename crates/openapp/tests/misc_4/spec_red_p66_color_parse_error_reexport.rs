//! ╔══════════════════════════════════════════════════════════════════════╗
//! ║  INTENTIONAL RED — phase6.6 B-color (B3 ColorParseError re-export)     ║
//! ╠══════════════════════════════════════════════════════════════════════╣
//! ║  EXPECTED TO FAIL until phase6.6 <card B3> lands the new public         ║
//! ║  `ColorParseError` type (the error returned by `Color::from_hex`) and   ║
//! ║  re-exports it at THREE distinct sites:                                 ║
//! ║    (1) the paint crate-root `pub use color::{ … };` re-export at        ║
//! ║        `crates/openapp-paint/src/lib.rs` (near :29);                    ║
//! ║    (2) the umbrella `pub mod paint { pub use openapp_paint::{ … } }`    ║
//! ║        block at `crates/openapp/src/lib.rs` (near :1660), OUTSIDE the   ║
//! ║        prelude span;                                                    ║
//! ║    (3) INSIDE the `pub mod prelude { … }` block body of                 ║
//! ║        `crates/openapp/src/lib.rs` (the `pub use crate::paint::{ … }`   ║
//! ║        line near :1809).                                                ║
//! ║                                                                         ║
//! ║  DO NOT delete this file. DO NOT add `#[ignore]`. DO NOT weaken or      ║
//! ║  invert its assertions. It is an un-`#[ignore]`'d, falsifiable          ║
//! ║  acceptance gate that flips GREEN only when the real production wiring  ║
//! ║  lands (AP#18 revert-replay: removing the symbol from the paint-root    ║
//! ║  re-export, the umbrella `pub mod paint` block, OR the prelude block    ║
//! ║  re-REDs the corresponding per-site arm below).                        ║
//! ║                                                                         ║
//! ║  Registry: docs/build/phase6.6/INDEX.md (stream `B-color`; the          ║
//! ║  reconcile phase canonicalizes the final card-id).                     ║
//! ╚══════════════════════════════════════════════════════════════════════╝
//!
//! # What this witness pins (band-aid-immune; AP#15 — THREE SITES, per-site)
//!
//! Phase 6.6 stream B-color adds `Color::from_hex(&str) -> Result<Color,
//! ColorParseError>` (B1/B2 are INHERENT methods on the already-re-exported
//! `Color` newtype — `from_hex` / `lighten` / `darken` — so they ride the
//! EXISTING `Color` re-export and need ZERO new re-export edits). The ONLY new
//! free public symbol the stream introduces is the error type
//! `ColorParseError` (a `pub enum { InvalidLength, InvalidDigit }` defined
//! alongside `Color` in `crates/openapp-paint/src/color.rs`, deriving
//! Debug/Clone/PartialEq/Eq + impls Display + `std::error::Error`). Because it
//! is a NEW free type, it must be threaded onto the public surface at three
//! DISTINCT re-export sites so app code can name it (`openapp::paint::
//! ColorParseError`, `use openapp::prelude::*; … ColorParseError`) when it
//! matches on the `from_hex` error:
//!
//!   (1) paint crate-root — `crates/openapp-paint/src/lib.rs:29`'s
//!       `pub use color::{Color, DIAGNOSTIC_RED};` must additionally export
//!       `ColorParseError` (so `openapp_paint::ColorParseError` resolves);
//!   (2) umbrella `pub mod paint` block — `crates/openapp/src/lib.rs:1660`'s
//!       `pub mod paint { pub use openapp_paint::{ … } }` must additionally
//!       forward `ColorParseError` (so `openapp::ColorParseError`
//!       resolves); this block lives OUTSIDE the `pub mod prelude` span;
//!   (3) umbrella prelude — `crates/openapp/src/lib.rs:1809`'s
//!       `pub use crate::paint::{Color, Paint, Painter, SkiaScope};` INSIDE
//!       the `pub mod prelude { … }` block must additionally re-export
//!       `ColorParseError` (so `use openapp::prelude::*;` reaches it
//!       unqualified). The brief requires umbrella + prelude.
//!
//! ## Why this is SOURCE-PRESENCE (and that is the honest form here)
//!
//! `ColorParseError` does NOT EXIST yet — it is absent from EVERY crate's
//! `src/` (verified at authoring: `grep -rn 'ColorParseError' crates/*/src`
//! is empty, exit 1). A compile-level reachability witness
//! (`use openapp::prelude::*; let _: ColorParseError;`) would fail with
//! E0412/E0433 — a legitimate RED, but a *compile* error in this test crate
//! explodes the WHOLE `--tests` build and so cannot distinguish "paint-root
//! missing" from "umbrella-paint missing" from "prelude missing". The point of
//! the THREE-SITES idiom is the per-site DISCRIMINATION (a maker who adds only
//! the paint-root or only the umbrella `pub mod paint` export must leave the
//! prelude arm RED, and vice-versa). The AP#15 RED-witness idiom for a
//! documented-but-absent API is therefore a SOURCE-PRESENCE guard: read the
//! production `lib.rs` files, comment-strip them, and assert each planned
//! symbol is present at its REQUIRED site. Precedent:
//! `spec_red_p64_splash_screen_public_surface.rs` (matched-brace prelude-span
//! extraction), `spec_red_arch-s3-interaction-primitives.rs`, the a11y / §5
//! spec_red guards. NOTE: this is a SOURCE-PRESENCE witness.
//!
//! ## Why per-site EXTRACTION — the false-greens this forecloses
//!
//! The three sites are made MUTUALLY EXCLUSIVE source regions so no single add
//! can satisfy more than its own site:
//!
//!   * Site 1 reads a DIFFERENT file (`openapp-paint/src/lib.rs`), naturally
//!     disjoint from the umbrella sites. To stop a comment from false-greening
//!     it the file is comment-stripped; to stop the umbrella forward from
//!     false-greening it the read targets the paint crate root's own
//!     `pub use color::{ … }` region (the file is read, comment-stripped, and
//!     a sanity check requires the `pub use color::` re-export line is present).
//!   * Site 2 extracts the `pub mod paint { … }` block body (matched-brace
//!     span) of the umbrella `lib.rs` and asserts `ColorParseError` is INSIDE
//!     it. A prelude-only add lands the symbol OUTSIDE this block → site-2 arm
//!     stays RED. A stray `pub use openapp_paint::ColorParseError;` placed
//!     somewhere else in the umbrella file also does NOT satisfy site 2 (it
//!     must be inside the `pub mod paint` block the umbrella public-paint
//!     surface routes through).
//!   * Site 3 extracts the `pub mod prelude { … }` block body (matched-brace
//!     span) and asserts `ColorParseError` is INSIDE it. A site-1 or site-2
//!     add lands the symbol OUTSIDE the prelude span → site-3 arm stays RED.
//!
//! Each block body is comment-stripped AFTER extraction so a symbol mentioned
//! only in a `//` or `/* … */` note inside the block cannot false-green it,
//! and `ColorParseError` must match as a WHOLE WORD (so it does not match
//! inside a hypothetical `ColorParseErrorKind`).
//!
//! # RED STATE (verified by `cargo test -p openapp --test
//! #  spec_red_p66_color_parse_error_reexport` on this worktree at authoring)
//!
//! `ColorParseError` is absent from `crates/openapp-paint/src/lib.rs`, from
//! the `pub mod paint` block of `crates/openapp/src/lib.rs`, and from the
//! `pub mod prelude` block of `crates/openapp/src/lib.rs`. So all three
//! source-presence arms fail at runtime. The absence IS the B-color
//! error-type public-surface gap.
//!
//! # is_red = true
//!
//! A genuine downstream assertion: each `assert!` fails at runtime because the
//! planned production symbol is not present at its required site. It greens
//! ONLY when B3 lands the re-exports at all three sites.
//!
//! # The mutations that flip GREEN → RED (greenability + AP#18 revert-replay)
//!
//!   M1: remove `ColorParseError` from the paint crate-root
//!       `pub use color::{ … };` (openapp-paint/src/lib.rs:29)
//!       → `paint_crate_root_reexports_color_parse_error` RED.
//!   M2: remove `ColorParseError` from the umbrella `pub mod paint { … }`
//!       block (openapp/src/lib.rs:1660)
//!       → `umbrella_paint_block_reexports_color_parse_error` RED.
//!   M3: remove `ColorParseError` from the `pub mod prelude { … }` block
//!       (openapp/src/lib.rs:1809)
//!       → `prelude_block_reexports_color_parse_error` RED.
//!
//! # Production mechanism it greens on (planned wiring)
//!
//!   B-color card B3 (the ONLY re-export edit of the stream): add
//!   `ColorParseError` to (1) the paint crate-root `pub use color::{ … };` at
//!   `crates/openapp-paint/src/lib.rs:29`, (2) the umbrella
//!   `pub mod paint { pub use openapp_paint::{ … } }` block at
//!   `crates/openapp/src/lib.rs:1660`, and (3) the umbrella prelude
//!   `pub use crate::paint::{ … };` at `crates/openapp/src/lib.rs:1809`.
//!   `ColorParseError` itself is a NEW free `pub` enum (`InvalidLength` +
//!   `InvalidDigit`; derives Debug/Clone/PartialEq/Eq + impls Display +
//!   `std::error::Error`) defined alongside `Color` in
//!   `crates/openapp-paint/src/color.rs`, returned by the new inherent method
//!   `Color::from_hex(&str) -> Result<Color, ColorParseError>` (B1/B2 ride the
//!   EXISTING `Color` re-export and need no re-export edit).

//!
//! RE-POINTED (card api-root-only): site (2) is now the umbrella ROOT
//! (`openapp::ColorParseError`, a top-level `pub use openapp_paint::…` line
//! outside the `pub mod paint` and `pub mod prelude` spans). The site-2 text
//! above describes the pre-root-only shape (`openapp::paint::ColorParseError`).
#![forbid(unsafe_code)]

use std::path::PathBuf;

/// The new free public error symbol B-color introduces. It must be re-exported
/// at the paint crate root, forwarded through the umbrella `pub mod paint`
/// block, AND folded into the `pub mod prelude` block so app code can name it
/// on the `from_hex` error path (`openapp::ColorParseError` and, via
/// the prelude glob, unqualified `ColorParseError`).
const SYMBOL: &str = "ColorParseError";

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

/// Extract the body of a `<opener>{ … }` block by matched-brace span: find the
/// `opener` (which must end in `{`), then walk braces from that opening brace
/// to its matching close. Returns the block body (between the braces,
/// exclusive). Used for both `pub mod paint {` and `pub mod prelude {`.
///
/// The walk runs over the COMMENT-STRIPPED source so a stray `{`/`}` inside a
/// comment cannot throw off the brace counter, and a `panic!` names the opener
/// if it is missing (so the test fails loudly rather than silently mis-reading
/// an empty span).
fn extract_block_body(stripped_src: &str, opener: &str) -> String {
    let open_idx = stripped_src.find(opener).unwrap_or_else(|| {
        panic!("crates/openapp/src/lib.rs (comment-stripped) must contain a `{opener}` block")
    });
    // The brace that opens the block is the last char of `opener`.
    let brace_open = open_idx + opener.len() - 1;
    let bytes = stripped_src.as_bytes();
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
        close_idx.unwrap_or_else(|| panic!("`{opener}` block must have a matching closing brace"));
    stripped_src[brace_open + 1..close_idx].to_string()
}

/// `true` iff `haystack` contains `needle` as a WHOLE word (so `ColorParseError`
/// does not match inside `ColorParseErrorKind`). Word chars = `[A-Za-z0-9_]`.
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
// SITE (1) — paint crate-root re-export: `openapp_paint::ColorParseError`
// resolves.
//
// Reads `crates/openapp-paint/src/lib.rs`, comment-strips it, and asserts the
// `pub use color::{ … };` crate-root re-export carries `ColorParseError`. The
// sanity check pins that the `pub use color::` line exists (the re-export
// region the symbol must join). A different FILE from the umbrella sites, so
// naturally disjoint from them.
// ───────────────────────────────────────────────────────────────────────
#[test]
fn paint_crate_root_reexports_color_parse_error() {
    let lib = crate_src_lib("openapp-paint");
    let src =
        std::fs::read_to_string(&lib).unwrap_or_else(|e| panic!("read {}: {e}", lib.display()));
    let code = strip_comments(&src);

    // Sanity: the crate root re-exports the `color` module's items.
    assert!(
        code.contains("pub use color::"),
        "sanity: crates/openapp-paint/src/lib.rs must have a `pub use color::{{ … }};` \
         crate-root re-export (extraction target is wrong if not)"
    );

    assert!(
        contains_word(&code, SYMBOL),
        "GAP (B-color, site 1/paint-root): `crates/openapp-paint/src/lib.rs` \
         must re-export `{SYMBOL}` from its `color` module (add it to the \
         `pub use color::{{Color, DIAGNOSTIC_RED}};` line near :29) so \
         `openapp_paint::{SYMBOL}` resolves — the error type returned by the \
         new `Color::from_hex` inherent method. It is absent today (the \
         `ColorParseError` enum does not exist yet). This is the B-color \
         paint-crate-root error-type public-surface gap. Greens when B3 adds \
         the paint-root re-export; AP#18: removing it re-REDs this."
    );
}

// ───────────────────────────────────────────────────────────────────────
// SITE (2) — the umbrella ROOT: `openapp::ColorParseError` resolves.
//
// Re-pointed by card api-root-only. The umbrella is root-only now and the
// prelude re-imports
// root names only, so the one path is the root. The arm removes the
// `pub mod prelude` span and the `pub mod paint` span from the comment-stripped
// umbrella lib.rs and asserts a remaining top-level `pub use openapp_paint::…`
// line forwards the symbol — a prelude-only or paint-module-only add does NOT
// satisfy it.
// ───────────────────────────────────────────────────────────────────────
#[test]
fn umbrella_root_reexports_color_parse_error() {
    let lib = crate_src_lib("openapp");
    let src =
        std::fs::read_to_string(&lib).unwrap_or_else(|e| panic!("read {}: {e}", lib.display()));
    let mut root = strip_comments(&src);
    for opener in ["pub mod prelude {", "pub mod paint {"] {
        let body = extract_block_body(&root, opener);
        root = root.replacen(&body, "", 1);
    }

    // Sanity: the root still forwards paint names (the extraction kept it).
    let root_paint_lines: Vec<&str> = root
        .split(';')
        .filter(|stmt| stmt.trim_start().starts_with("pub use openapp_paint::"))
        .collect();
    assert!(
        !root_paint_lines.is_empty(),
        "sanity: the umbrella root must keep its `pub use openapp_paint::…` lines \
         (extraction removed too much if not)"
    );

    assert!(
        root_paint_lines
            .iter()
            .any(|stmt| contains_word(stmt, SYMBOL)),
        "GAP (B-color, site 2/umbrella root): a top-level `pub use openapp_paint::…` \
         line in `crates/openapp/src/lib.rs` must forward `{SYMBOL}` so \
         `openapp::{SYMBOL}` resolves in app code (card api-root-only: the root is \
         its one path; was: inside `pub mod paint`). A prelude-only or \
         paint-module-only re-export does NOT satisfy this."
    );
}

// ───────────────────────────────────────────────────────────────────────
// SITE (3) — umbrella prelude block: `use openapp::prelude::*;` reaches it.
//
// EXTRACTS the `pub mod prelude { … }` block body (matched-brace span over the
// comment-stripped umbrella lib.rs) and asserts `ColorParseError` is INSIDE
// it (the `pub use crate::paint::{ … };` line near :1809). A site-1 or site-2
// add lands the symbol OUTSIDE this body → this arm stays RED. This is the
// false-green foreclosure for the prelude half.
// ───────────────────────────────────────────────────────────────────────
#[test]
fn prelude_block_reexports_color_parse_error() {
    let lib = crate_src_lib("openapp");
    let src =
        std::fs::read_to_string(&lib).unwrap_or_else(|e| panic!("read {}: {e}", lib.display()));
    let code = strip_comments(&src);
    let prelude_block = extract_block_body(&code, "pub mod prelude {");

    // Sanity: the prelude block re-imports the paint names as root names
    // (`pub use crate::{Color, ColorParseError, Paint, Painter};`). Re-pointed by
    // card api-root-only.
    assert!(
        prelude_block.contains("pub use crate::{Color,"),
        "sanity: the extracted `pub mod prelude` body must contain its \
         `pub use crate::{{Color, …}};` re-export (extraction span is wrong \
         if not)"
    );

    assert!(
        contains_word(&prelude_block, SYMBOL),
        "GAP (B-color, site 3/prelude): the `pub mod prelude {{ … }}` block in \
         `crates/openapp/src/lib.rs` (~:1809) must fold in `{SYMBOL}` (add it \
         to the `pub use crate::{{Color, ColorParseError, Paint, Painter}};` \
         line) so `use openapp::prelude::*;` reaches it unqualified on the \
         `from_hex` error path. It is absent from the extracted prelude body \
         today — a paint-root or `pub mod paint` add does NOT satisfy this \
         (the symbol must be INSIDE the prelude span). This is the B-color \
         prelude error-type public-surface gap. Greens when B3 folds it into \
         the prelude; AP#18: removing the prelude entry re-REDs this."
    );
}
