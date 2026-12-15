//! **Class R (reachability / re-export) — mechanical gate.**
//!
//! Instance: **G103 (b) + (c)** — the design-token surface an app builder needs
//! is `pub` on `openapp-style` but is NOT reachable through the umbrella.
//!
//! - **(b)** The four token-ramp types `TypeScale` / `SpacingScale` /
//!   `RadiusScale` / `ElevationScale` are `pub` at the `openapp-style` crate
//!   root (`crates/openapp-style/src/lib.rs:74`) but the umbrella forwards only
//!   `{ButtonVariantKind, ComputedStyle, FontStyle, FontWeight, Style, Theme}`
//!   (`crates/openapp/src/lib.rs:667`). A downstream crate cannot name a ramp to
//!   build `ThemeSpec::with_spacing(..)` umbrella-only.
//! - **(c)** The `openapp_style::defaults` colour-role module
//!   (`defaults::border` / `neutral_fill` / `wash` — the
//!   framework's OWN control border + neutral fill; there is no `outline` /
//!   `muted` role on `Theme`, these functions ARE it) is not re-exported. An app
//!   that wants a hairline matching the framework's controls has to restate the
//!   literal `#C9C9CE` by hand (the consumer's `ui::dialog_chrome` does exactly
//!   this, GAPS G103).
//!
//! ## Why source-presence (AP#15), not a compile witness
//!
//! Reachability is a compile-time property, so a naive witness would `use
//! openapp::TypeScale;` — but a compile FAILURE aborts the whole consolidated
//! `misc_3` binary and takes every sibling module down with it. The house
//! RED-witness idiom for a missing re-export is therefore source-presence: read
//! the real workspace tree and assert the re-export the fix must add is PRESENT
//! (the assert-EXISTS direction, never assert-not-exists). RED while the fix is
//! absent; GREEN the moment the umbrella re-exports land.
//!
//! ## RED / GREEN
//!
//! - **RED at base `428a7256c`:** the ramp types and the `defaults` module are
//!   absent from the umbrella's `openapp_style` re-export block.
//! - **GREEN** once the umbrella adds `pub use openapp_style::{TypeScale,
//!   SpacingScale, RadiusScale, ElevationScale};` and `pub use
//!   openapp_style::defaults;`.
//!
//! The general fix for the class: the umbrella re-exports WHOLE MODULES
//! (`pub use openapp_style::defaults;`, `pub use openapp_style::*` tiers), not
//! curated per-type lists that lag every new public type in a sub-crate.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

const RAMP_TYPES: &[&str] = &["TypeScale", "SpacingScale", "RadiusScale", "ElevationScale"];

fn read(rel: &str) -> String {
    let manifest = env!("CARGO_MANIFEST_DIR"); // .../crates/openapp
    std::fs::read_to_string(format!("{manifest}/{rel}"))
        .unwrap_or_else(|e| panic!("cannot read {rel}: {e}"))
}

/// Drop `//`-style line comments so a doc-comment naming a type (or a URL) can
/// never false-match a re-export.
fn strip_line_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Names re-exported from `openapp_style` by the umbrella: scan every
/// `pub use openapp_style::{ ... };` / `pub use openapp_style::Name;` statement
/// (comments stripped) and collect the braced members / single tail segment,
/// resolving `X as Y` to the source name `X`.
fn umbrella_reexports_from_style(umbrella_src: &str) -> BTreeSet<String> {
    let src = strip_line_comments(umbrella_src);
    let mut out = BTreeSet::new();

    // Join into one string so brace groups spanning lines are captured, then
    // split on `;` to get individual statements.
    for stmt in src.split(';') {
        let stmt = stmt.trim();
        let marker = "pub use openapp_style::";
        let Some(pos) = stmt.find(marker) else {
            continue;
        };
        let tail = &stmt[pos + marker.len()..];
        if let (Some(lb), Some(rb)) = (tail.find('{'), tail.rfind('}')) {
            if lb < rb {
                for part in tail[lb + 1..rb].split(',') {
                    let name = part.trim().split(" as ").next().unwrap_or("").trim();
                    if !name.is_empty() {
                        out.insert(name.to_string());
                    }
                }
                continue;
            }
        }
        // Single: `Name` (possibly `mod::Name`) — take the last path segment.
        let name = tail.split(" as ").next().unwrap_or("").trim();
        if let Some(seg) = name.rsplit("::").next() {
            if !seg.is_empty() {
                out.insert(seg.to_string());
            }
        }
    }
    out
}

/// True if `name` appears in `hay` delimited by non-identifier bytes.
fn contains_word(hay: &str, name: &str) -> bool {
    let bytes = hay.as_bytes();
    let nb = name.as_bytes();
    if nb.is_empty() {
        return false;
    }
    let mut start = 0usize;
    while let Some(pos) = hay[start..].find(name) {
        let idx = start + pos;
        let before_ok = idx == 0 || !is_ident_byte(bytes[idx - 1]);
        let after = idx + nb.len();
        let after_ok = after >= bytes.len() || !is_ident_byte(bytes[after]);
        if before_ok && after_ok {
            return true;
        }
        start = idx + 1;
    }
    false
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// G103(b): the four token-ramp types are reachable through the umbrella.
///
/// RED at base: the umbrella's `openapp_style` re-export block omits all four.
/// First asserts they are genuinely `pub` at the `openapp-style` root, so the
/// gap is proven to be a re-export omission (not a private type).
#[test]
fn g103b_token_ramp_types_reachable_via_umbrella() {
    let style_root = strip_line_comments(&read("../openapp-style/src/lib.rs"));
    for ty in RAMP_TYPES {
        assert!(
            contains_word(&style_root, ty),
            "precondition: `{ty}` is expected to be public at the openapp-style \
             crate root — the parser or the crate changed"
        );
    }

    let reexported = umbrella_reexports_from_style(&read("src/lib.rs"));
    let missing: Vec<&str> = RAMP_TYPES
        .iter()
        .copied()
        .filter(|ty| !reexported.contains(*ty))
        .collect();

    assert!(
        missing.is_empty(),
        "G103(b): these openapp-style token-ramp types are NOT reachable through \
         the `openapp` umbrella (add `pub use openapp_style::{{{}}};` beside the \
         existing `{{ButtonVariantKind, ComputedStyle, …, Theme}}` block in \
         crates/openapp/src/lib.rs) — a downstream crate cannot build a custom \
         ramp for `ThemeSpec::with_spacing(..)` umbrella-only:\n  {}",
        RAMP_TYPES.join(", "),
        missing.join("\n  ")
    );
}

/// G103(c): the `openapp_style::defaults` colour-role module is reachable
/// through the umbrella.
///
/// RED at base: the umbrella never writes `pub use openapp_style::defaults`
/// (the only `defaults` tokens in lib.rs are doc-comment mentions). The
/// framework's own control-border / neutral-fill colours live ONLY in that
/// module, so an umbrella-only app cannot match them without restating literals.
#[test]
fn g103c_defaults_colour_module_reachable_via_umbrella() {
    let umbrella = strip_line_comments(&read("src/lib.rs"));
    // Accept any principled shape: `pub use openapp_style::defaults;`,
    // `pub use openapp_style::defaults::{ ... };`, or `pub use
    // openapp_style::defaults as ...;` — all contain the token
    // `openapp_style::defaults`.
    assert!(
        umbrella.contains("openapp_style::defaults"),
        "G103(c): the `openapp` umbrella does not re-export the \
         `openapp_style::defaults` colour-role module (add \
         `pub use openapp_style::defaults;` to crates/openapp/src/lib.rs). \
         `defaults::border` / `neutral_fill` / `wash` are the \
         framework's OWN control border + neutral fill — there is no equivalent \
         colour ROLE on `Theme` — so an umbrella-only app must restate the \
         literals (the consumer's `ui::dialog_chrome` hard-codes `#C9C9CE`)."
    );
}
