//! INTENTIONAL RED — Phase 6.3 (Pickers & Visual Controls), entry **font-picker**.
//! The `FontPicker` widget must populate its options list from the LIVE host
//! font enumeration (`openapp_text::available_font_families()`), NOT a hardcoded
//! stub.
//!
//! EXPECTED TO FAIL until phase6.3-PickersVisualControls p63-10 (font-picker-widget)
//! wires `FontPicker::new` / `font_picker(selected)` to build its
//! internal options `Signal<Vec<String>>` from
//! `openapp_text::available_font_families()` + exposes a `#[doc(hidden)]` options
//! accessor (mirroring `Combobox::options_signal` at
//! `crates/openapp-widgets/src/combobox.rs:822` / the filtered-snapshot accessor
//! `filtered_for_test` at `combobox.rs:707`).
//!
//! ## Gap (file:line — re-derived on `main`, commit b6253acc, 2026-06-22)
//! No `FontPicker` widget exists, and nothing populates a picker from the host
//! font set:
//!   - `crates/openapp-widgets/src/font_picker.rs` DOES NOT EXIST (verified:
//!     `ls crates/openapp-widgets/src/font_picker.rs` → "No such file"); no
//!     `pub struct FontPicker` / `pub fn font_picker` anywhere under
//!     `crates/openapp-widgets/src/` or `crates/openapp/src/` (verified:
//!     `grep -rn "FontPicker\|font_picker"` over both `src/` trees is empty);
//!   - `crates/openapp-widgets/src/lib.rs` has no `pub use font_picker::{…}`
//!     re-export, and neither `font_picker` nor `FontPicker` reaches the
//!     top-level `openapp` umbrella or its `pub mod prelude` block
//!     (`crates/openapp/src/lib.rs:1390`);
//!   - the live enumeration this widget consumes
//!     (`openapp_text::available_font_families`) is itself absent at base ref —
//!     it is the deliverable of the sibling card p63-09 (witness
//!     `crates/openapp-text/tests/behav/behav_p63_available_font_families.rs`). This
//!     widget-side witness pins that the FontPicker actually CALLS that
//!     enumeration to build its options, rather than re-listing fonts inline.
//! `docs/WIDGETS.md:2445` lists `FontPicker` in the v0.1 ship set
//! ("v0.1 ship: `ColorPicker`, `FontPicker`, `CalendarView`, `DatePicker`,
//! `TimePicker`, `DateTimePicker`") and again in the Qt-parity v0.1 additions
//! (`docs/WIDGETS.md:2530`).
//!
//! ## Why a SOURCE-PRESENCE guard, not a compiling BEHAVIORAL RED
//! The intended band-aid-immune BEHAVIORAL acceptance gate (the one the
//! EXECUTION card authors once the type exists) is exactly the shape this entry
//! describes:
//!   - construct `font_picker(selected)` (a `Signal<String>` of the chosen
//!     family);
//!   - read its options snapshot via the `#[doc(hidden)]` options accessor
//!     (mirror `Combobox::options_signal` / `filtered_for_test`);
//!   - assert the options EQUAL `openapp_text::available_font_families()` — the
//!     live enumeration oracle — proving the list is populated from real
//!     enumeration, NOT a hardcoded stub. (Oracle-disciplined + fontless-robust:
//!     skip the equality when the enumeration is empty, exactly as the sibling
//!     `behav_p63_available_font_families.rs` non-empty leg skips on a fontless
//!     host.)
//!
//! That behavioral witness CANNOT COMPILE today: it names
//! `openapp_widgets::{font_picker, FontPicker}` (absent → E0432/E0433 unresolved
//! import) AND `openapp_text::available_font_families` (absent → E0425/E0433), so
//! it would die at compile/link, NOT at the genuine `options == enumeration`
//! assertion. A compile error is NOT a right-reason runtime RED. Per the
//! ABSENT-API source-presence idiom (WORKFLOW_PLANNING_GUIDE.md "RED tests on
//! `main` are the point"; precedents in THIS crate
//! `tests/behav_p63_time_picker_hour_increment.rs`,
//! `tests/spec_red_p63_datetime_picker_surface.rs`,
//! `tests/spec_red_p61_stack_api.rs`), this guard reads the live SOURCE at
//! runtime via `std::fs`, STRIPS comments (so a rustdoc MENTION of
//! `FontPicker` / `available_font_families` cannot false-green), normalizes
//! whitespace (robust to rustfmt line-wrapping), and pins the EXACT production
//! wiring that greens the behavioral gate. It references NO crate symbols (only
//! `std::fs` + `env!("CARGO_MANIFEST_DIR")`), so it COMPILES regardless and
//! FAILS today at its genuine source-presence claims — an absent file reads as
//! `""` so each `assert!` lands at its OWN gap-naming message (never an
//! `unwrap`/missing-file panic dressed up as the assertion).
//!
//! ## Band-aid immunity (AP#15) — the enumeration-source pin is the crux
//! The pins are not a loose "contains FontPicker":
//!   - Guard 1 requires the `font_picker` source to CALL
//!     `available_font_families(` — the exact live-enumeration entry point. A
//!     stub `FontPicker` whose options are a hardcoded `vec!["Helvetica".into(),
//!     "Arial".into(), …]` does NOT contain that call token, so it does NOT
//!     satisfy the guard. This is the source-presence stand-in for the
//!     band-aid-immune behavioral observable: "the options snapshot EQUALS the
//!     live enumeration", which a hardcoded list provably diverges from on any
//!     real host (the sibling `behav_p63_available_font_families.rs` equality
//!     oracle is what keeps it honest at execution).
//!   - Guard 1 also requires a `#[doc(hidden)]` options accessor (an
//!     `options_signal` / `options_for_test`-shaped method returning the bound
//!     options) — the read seam the EXECUTION behavioral witness consumes
//!     (mirroring `Combobox::options_signal`). Without it the behavioral gate has
//!     no band-aid-immune observable to read.
//! Comments (`//`-line, `//!`/`///`-doc, `/* */`-block) are STRIPPED before
//! matching, so a doc-comment mention of `available_font_families` /
//! `options_signal` cannot false-green any pin.
//!
//! ## REACTIVE-SWAP P0 — self-managing, not a reactive node
//! The FontPicker must be SELF-MANAGING: it reads its own state Signal in its own
//! layout/paint and uses the live `ctx.mount_popup` overlay path for its dropdown
//! (the Combobox idiom), NEVER a prod-dead `dynamic()`/`show`/`crossfade`
//! reactive node (the reactive subtree-swap mechanism is DEAD on the real prod
//! mount path). This witness pins the options SOURCE; the EXECUTION behavioral
//! witness reads the options accessor directly (no harness `finalize(queue)`), so
//! it cannot false-green a prod-dead reactive path.
//!
//! ## Public-surface DUAL-PIN (top-level re-export AND the `pub mod prelude`)
//! This is a NEW-WIDGET public-surface witness, so per the binding doctrine it
//! pins BOTH umbrella surfaces of `crates/openapp/src/lib.rs`:
//!   - Guard 2 — the openapp-widgets crate umbrella
//!     (`crates/openapp-widgets/src/lib.rs`): `font_picker` / `FontPicker`
//!     re-exported via a `pub use font_picker::{ … };` block (beside
//!     `pub use combobox::{Combobox, ComboboxBody};` at lib.rs:297).
//!   - Guard 3 — the TOP-LEVEL `pub use openapp_widgets::{ … }` block (the
//!     surface that lifts widget symbols into `openapp`'s crate scope, the same
//!     surface `Combobox` reaches through, `crates/openapp/src/lib.rs:786`).
//!   - Guard 4 — the literal `pub mod prelude { … }` block
//!     (`crates/openapp/src/lib.rs:1390`): the prelude body is EXTRACTED (the
//!     slice between `pub mod prelude {` and its matching close brace) and the
//!     symbol must appear in a `pub use crate::{ … }` block WITHIN that slice —
//!     exactly how `Combobox` reaches the prelude (`lib.rs:1476`). Extracting the
//!     body is load-bearing: a top-level-only add (Guard 3) would false-green a
//!     naive "anywhere in lib.rs" check, because the prelude re-exports through
//!     `crate::`, not `openapp_widgets::`. Mirrors the dual-pin discipline of
//!     `tests/behav_p63_time_picker_hour_increment.rs` (Guards 3+4) and
//!     `tests/seam_p63_time_picker_dual_reexport.rs` (the slicer sanity check).
//!
//! ## RED-for-the-right-reason → GREEN
//! RED NOW because every pinned symbol is GENUINELY ABSENT. GREEN on the same
//! commit Card p63-10 lands `font_picker.rs` with `FontPicker::new` /
//! `font_picker(selected)` building its options `Signal<Vec<String>>` from
//! `openapp_text::available_font_families()` + the `#[doc(hidden)]` options
//! accessor, plus `lib.rs` `pub mod font_picker` + the crate-root re-export + the
//! two umbrella re-exports above. At THAT point the companion BEHAVIORAL witness
//! the execution card authors (the `options == available_font_families()`
//! equality gate, now compilable) is the load-bearing acceptance gate; this guard
//! pins the PUBLIC SURFACE + the enumeration-source call-site so a hardcoded-stub
//! options list cannot ship without them.
//!
//! ## AP#18 revert-replay
//! Reverting the `available_font_families(` call in `font_picker.rs` (or
//! replacing it with a hardcoded `vec![…]`) re-REDs Guard 1's enumeration-source
//! pin; removing the `#[doc(hidden)]` options accessor re-REDs Guard 1's accessor
//! pin; deleting `font_picker.rs` re-REDs Guard 1 wholesale; dropping the
//! crate-root re-export, the top-level `pub use openapp_widgets::{…}` entry, or
//! the prelude `pub use crate::{…}` entry re-REDs Guards 2/3/4 respectively. Per
//! the EXECUTION behavioral observable, replacing the enumeration call with a
//! hardcoded list makes the options snapshot DIVERGE from
//! `available_font_families()` — re-REDding the behavioral witness.
//!
//! ## DO NOT delete / DO NOT `#[ignore]`
//! This witness is a committed, falsifiable acceptance gate on `main`. Do NOT add
//! `#[ignore]`, delete it, comment it out, or weaken/invert its assertions. It is
//! RED **by design** and flips GREEN ONLY when card p63-10 lands the real
//! production wiring. Its RED status is not a CI failure to "fix" by editing the
//! test (read `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are
//! the point").
//!
//! ## Registry
//! `docs/build/phase6.3-PickersVisualControls/INDEX.md` (RED-test registry;
//! phase6.3 font-picker / card p63-10).

use std::path::PathBuf;

// ── Source-reading helpers (the established spec_red idiom; reference NO crate
//    symbols so this file compiles at base ref). Mirrors
//    `behav_p63_time_picker_hour_increment.rs`. ────────────────────────────────

/// Read a path relative to this crate's manifest dir; `None` if absent (the
/// greenfield case at base ref — never `.expect()`/`panic!`-ed for the source
/// haystacks, so each presence `assert!` lands at its OWN gap-naming claim).
fn try_read_relative(relative_path: &str) -> Option<String> {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs).ok()
}

/// Strip Rust comments (`//`-line incl. `///`/`//!`, and `/* … */` block) so a
/// rustdoc/comment MENTION of `FontPicker` / `available_font_families` /
/// `options_signal` cannot false-green a source-presence assertion. Mirrors the
/// stripper in `behav_p63_time_picker_hour_increment.rs`.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse all runs of ASCII whitespace to single spaces (robust to rustfmt
/// line-wrapping; applied to BOTH haystack and needles).
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped, whitespace-normalized concatenation of every `.rs` file
/// under `crates/openapp-widgets/src/` (recursive). The maker MAY house the
/// widget in `font_picker.rs` or fold it into a `font/` module; concatenating the
/// whole `src/` tree pins the production wiring without false-REDing on a filename
/// choice. (The umbrella RE-EXPORT guards below DO pin exact files.)
fn widgets_src_concat_norm() -> String {
    let root = format!("{}/src", env!("CARGO_MANIFEST_DIR"));
    let mut buf = String::new();
    let mut stack = vec![PathBuf::from(&root)];
    while let Some(dir) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                if let Ok(s) = std::fs::read_to_string(&path) {
                    buf.push_str(&s);
                    buf.push('\n');
                }
            }
        }
    }
    normalize_ws(&strip_comments(&buf))
}

/// True iff `item` appears as a WHOLE re-exported item inside SOME
/// `pub use <prefix> ... { ... };` block of `norm` (word-boundary safe — a
/// constructor token does not satisfy its type's check, and `font_picker` does
/// not satisfy `FontPicker`). `prefix` is the module path that opens the block
/// (`"pub use font_picker::"`, `"pub use openapp_widgets::{"`,
/// `"pub use crate::{"`).
fn reexported_in(norm: &str, prefix: &str, item: &str) -> bool {
    norm.split(prefix).skip(1).any(|seg| {
        let block = seg.split("};").next().unwrap_or(seg);
        match block.find('{') {
            Some(open) => block[open + 1..]
                .split([',', ' ', '{', '}'])
                .any(|tok| tok.trim() == item),
            // `pub use openapp_widgets::{` / `pub use crate::{` already include
            // the brace in the prefix, so the split slice begins INSIDE the
            // group — scan it directly.
            None => block
                .split([',', ' ', '{', '}'])
                .any(|tok| tok.trim() == item),
        }
    })
}

/// Extract the body of the `pub mod prelude { ... }` block by brace-matching from
/// the opener. Returns the text strictly BETWEEN the opening `{` and its matching
/// `}` (so a `pub use crate::{...}` OUTSIDE the prelude cannot false-green Guard
/// 4). `None` if no `pub mod prelude {` opener is found. Mirrors
/// `behav_p63_time_picker_hour_increment.rs::extract_prelude_body`.
fn extract_prelude_body(src: &str) -> Option<String> {
    let anchor = src.find("pub mod prelude")?;
    let rel_open = src[anchor..].find('{')?;
    let open = anchor + rel_open;
    let bytes = src.as_bytes();
    let mut depth = 0usize;
    let mut i = open;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(src[open + 1..i].to_string());
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 1 — the `FontPicker` widget type + the LIVE-ENUMERATION options-source
//           call + the `#[doc(hidden)]` options read accessor land in
//           crates/openapp-widgets/src/.
//
//           This is the source-presence stand-in for the band-aid-immune
//           behavioral observable: the options snapshot EQUALS the live
//           `available_font_families()` enumeration — which a hardcoded `vec!`
//           stub provably diverges from. The crux pin is the
//           `available_font_families(` CALL token (a stub does not call it).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn font_picker_type_and_enumeration_source_present() {
    let norm = widgets_src_concat_norm();
    assert!(
        !norm.is_empty(),
        "RED (setup): crates/openapp-widgets/src/ produced no readable .rs source — \
         re-anchor this witness if the crate moved. \
         (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
    );

    // The picker widget type.
    assert!(
        norm.contains("pub struct FontPicker"),
        "phase6.3 p63-10 (font-picker-widget): crates/openapp-widgets/src/ must declare \
         `pub struct FontPicker` (WIDGETS.md A.1.4 v0.1 ship, docs/WIDGETS.md:2445), but it \
         is absent in live (comment-stripped) code. (gap: no `pub struct FontPicker` anywhere \
         under crates/*/src at base ref b6253acc)"
    );

    // The free-fn consuming builder (the entry's `font_picker(selected)` shape).
    assert!(
        norm.contains("pub fn font_picker"),
        "phase6.3 p63-10 (font-picker-widget): crates/openapp-widgets/src/ must expose the \
         `pub fn font_picker(selected: Signal<String>) -> FontPicker` free fn (the \
         consuming-builder shape this entry constructs: `font_picker(selected)`), but it is \
         absent in live code. (the catalog uses the free-fn-into-Self idiom — `combobox`-style)"
    );

    // THE CRUX — the live-enumeration options source. A hardcoded
    // `vec!["Helvetica".into(), …]` stub does NOT contain this call token, so it
    // does NOT satisfy this pin. This is the source-presence stand-in for the
    // band-aid-immune behavioral observable (options == live enumeration).
    assert!(
        norm.contains("available_font_families("),
        "phase6.3 p63-10 (font-picker-widget): the FontPicker must build its options list by CALLING the live \
         enumeration `openapp_text::available_font_families()` (the deliverable of sibling card \
         p63-01), NOT by hardcoding a `vec![\"Helvetica\".into(), …]` stub. No \
         `available_font_families(` call token appears in live (comment-stripped) widget code. \
         (AP#18: replacing the enumeration call with a hardcoded list re-REDs this — and makes \
         the options snapshot DIVERGE from `available_font_families()` in the EXECUTION \
         behavioral gate.)"
    );

    // The `#[doc(hidden)]` options read accessor — the band-aid-immune observable
    // the EXECUTION behavioral witness consumes (mirroring
    // `Combobox::options_signal` at combobox.rs:822). An `options_signal` /
    // `options_for_test`-shaped read seam returning the bound options.
    assert!(
        norm.contains("options_signal") || norm.contains("options_for_test"),
        "phase6.3 p63-10 (font-picker-widget): FontPicker must expose a `#[doc(hidden)]` options read accessor \
         (`options_signal()` / `options_for_test()`, mirroring `Combobox::options_signal` at \
         crates/openapp-widgets/src/combobox.rs:822 / `filtered_for_test` at :707) so the \
         EXECUTION behavioral witness can read the options snapshot and assert it EQUALS \
         `available_font_families()`. No such accessor appears in live code. (AP#18: removing \
         the accessor re-REDs this — the behavioral gate would have no band-aid-immune \
         observable to read.)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 2 — `font_picker` / `FontPicker` re-exported from the openapp-widgets
//           crate umbrella (crates/openapp-widgets/src/lib.rs).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn font_picker_reexported_from_widgets_umbrella() {
    let src = match try_read_relative("src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp-widgets/src/lib.rs — re-anchor this \
             witness if the crate moved. (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    for item in ["font_picker", "FontPicker"] {
        assert!(
            reexported_in(&norm, "pub use font_picker::", item),
            "phase6.3 p63-10 (font-picker-widget): the openapp-widgets umbrella \
             (crates/openapp-widgets/src/lib.rs) must re-export `{item}` via \
             `pub use font_picker::{{ ... {item} ... }};` (beside the existing \
             `pub use combobox::{{Combobox, ComboboxBody}};` re-export at lib.rs:297), but it \
             is absent in live (comment-stripped) code. (AP#18: deleting this re-export re-REDs \
             this guard.)"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 3 — `FontPicker` reaches the TOP-LEVEL `openapp` umbrella via a
//           `pub use openapp_widgets::{ ... }` block (the surface that lifts
//           widget symbols into `openapp`'s crate scope — the same surface
//           `Combobox` reaches through, crates/openapp/src/lib.rs:786).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn font_picker_reexported_from_top_level_widgets_umbrella() {
    let src = match try_read_relative("../openapp/src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp/src/lib.rs (the top-level umbrella, sibling \
             of openapp-widgets) — re-anchor this witness if the layout moved. \
             (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    assert!(
        reexported_in(&norm, "pub use openapp_widgets::{", "FontPicker"),
        "phase6.3 p63-10 (font-picker-widget): the top-level `openapp` umbrella (crates/openapp/src/lib.rs) \
         must lift `FontPicker` into crate scope via a `pub use openapp_widgets::{{ ... \
         FontPicker ... }};` block (the surface `Combobox` reaches through, lib.rs:786), but it \
         is absent in live (comment-stripped) code. (AP#18: deleting this re-export re-REDs this \
         guard.)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 4 — `font_picker` / `FontPicker` reach the literal
//           `pub mod prelude { ... }` block (crates/openapp/src/lib.rs:1390).
//           The prelude BODY is EXTRACTED (slice between `pub mod prelude {` and
//           its matching close brace) and the symbol must appear in a
//           `pub use crate::{ ... }` block WITHIN that slice — exactly how
//           `Combobox` reaches the prelude (lib.rs:1476). Extracting the body is
//           load-bearing: a top-level-only add (Guard 3) re-exports through
//           `openapp_widgets::`, NOT `crate::`, so it would NOT light up the
//           prelude — a naive "anywhere in lib.rs" check would false-green it.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn font_picker_reexported_from_top_level_prelude_block() {
    let src = match try_read_relative("../openapp/src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp/src/lib.rs (the top-level umbrella prelude, \
             sibling of openapp-widgets) — re-anchor this witness if the layout moved. \
             (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
        ),
    };
    // Strip comments FIRST (so a `pub mod prelude` mention in a comment cannot
    // anchor the slice), then extract the prelude body by brace-matching from the
    // `pub mod prelude {` opener.
    let stripped = strip_comments(&src);
    let prelude_body = extract_prelude_body(&stripped).unwrap_or_default();
    assert!(
        !prelude_body.is_empty(),
        "RED (setup): could not locate the `pub mod prelude {{ ... }}` block in \
         crates/openapp/src/lib.rs (expected ~lib.rs:1390) — re-anchor this witness if the \
         prelude moved. (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
    );
    let norm = normalize_ws(&prelude_body);

    // Slicer sanity: the extracted prelude body must contain a known pre-existing
    // prelude entry (`Combobox`). If this fails the slicer is broken, not a real
    // FontPicker gap (mirrors the seam_p63 slicer-sanity guard).
    assert!(
        norm.contains("Combobox"),
        "phase6.3 p63-10 (font-picker-widget) (slicer sanity): the extracted `pub mod prelude` block body must \
         contain the known existing prelude entry `Combobox` (lib.rs:1476) — if this fails the \
         prelude-block slicer is broken, not a real FontPicker gap."
    );

    for item in ["font_picker", "FontPicker"] {
        assert!(
            reexported_in(&norm, "pub use crate::{", item),
            "phase6.3 p63-10 (font-picker-widget): the literal `pub mod prelude {{ ... }}` block \
             (crates/openapp/src/lib.rs:1390) must re-export `{item}` via a \
             `pub use crate::{{ ... {item} ... }};` block WITHIN the prelude body (exactly how \
             `Combobox` reaches the prelude, lib.rs:1476), so `use openapp::prelude::*;` alone \
             names it. A top-level-only add (Guard 3) re-exports through `openapp_widgets::`, \
             not `crate::`, so it does NOT reach the prelude. The symbol is absent from the \
             extracted prelude body. (AP#18: deleting the prelude re-export re-REDs this guard.)"
        );
    }
}

// ═════════════════════════════════════════════════════════════════════════
// BEHAVIORAL UPGRADE (p63-10 execution) — the live options-equality oracle.
//
// The source-presence guards above pin that the production code CALLS
// `available_font_families(` and exposes a `#[doc(hidden)]` options accessor.
// This behavioral test is the band-aid-immune downstream effect they stand in
// for: the FontPicker's bound options snapshot EQUALS the live host enumeration
// `openapp_text::available_font_families()`. A hardcoded `vec![…]` stub provably
// diverges from this on any real host (the sibling
// `behav_p63_available_font_families.rs` keeps the enumeration honest, and this
// picker rides it).
//
// Fontless-robust: on a genuinely fontless host the enumeration is empty, so the
// non-empty leg is skipped (exactly as `behav_p63_available_font_families.rs`
// skips), but the EQUALITY (empty == empty) still holds and is asserted.
//
// AP#18 revert-replay: replacing the `available_font_families()` call in
// `font_picker.rs` with a hardcoded `vec![…]` makes the snapshot DIVERGE from
// the live oracle, re-REDding this test.
// ═════════════════════════════════════════════════════════════════════════

#[allow(unused_imports)]
use crate::common;

use openapp_signals::Signal;
use openapp_widgets::font_picker;

#[test]
fn font_picker_options_equal_live_enumeration() {
    common::on_main(|| {
        // The live host enumeration oracle (the SAME entry point the production
        // FontPicker must call to build its options).
        let oracle: Vec<String> = openapp_text::available_font_families();

        let selected: Signal<String> = Signal::new(String::new());
        let fp = font_picker(selected);

        // Read the bound options snapshot through the `#[doc(hidden)]` accessor
        // (NOT a return/trace proxy — the real bound `Signal<Vec<String>>`).
        let bound: Vec<String> = fp.options_signal().peek();

        // Band-aid-immune: the options the picker is bound to EQUAL the live
        // enumeration. (A hardcoded stub would diverge.) Holds for empty==empty
        // on a fontless host, and element-for-element on a host with fonts.
        assert_eq!(
            bound, oracle,
            "phase6.3 p63-10: FontPicker options must EQUAL the live \
             `openapp_text::available_font_families()` enumeration, not a hardcoded stub"
        );

        if !oracle.is_empty() {
            assert_eq!(
                bound.len(),
                oracle.len(),
                "non-empty host: the bound options count must match the live enumeration"
            );
        }
    });
}
