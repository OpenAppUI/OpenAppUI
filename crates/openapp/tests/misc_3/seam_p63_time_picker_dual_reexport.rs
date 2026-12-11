//! **Phase 6.3 (phase6.3-PickersVisualControls) — `TimePicker` dual-re-export
//! public-surface witness (SOURCE-PRESENCE gate, Doctrine rule 9 — PUBLIC-WIDGET
//! idiom: re-export from BOTH `crates/openapp-widgets/src/lib.rs` AND the
//! umbrella `pub mod prelude` block).**
//!
//! ─────────────────────────────────────────────────────────────────────────
//! //! INTENTIONAL RED — EXPECTED TO FAIL until phase6.3-PickersVisualControls
//!     p63-04 (time-picker).
//!
//! # Why RED today (gap re-derived on HEAD b6253acc)
//! `docs/WIDGETS.md:2445` specs `TimePicker` among the v0.1 pickers ("v0.1
//! ship: `ColorPicker`, `FontPicker`, `CalendarView`, `DatePicker`,
//! `TimePicker`, `DateTimePicker`"). But at base ref `b6253acc` the widget is
//! ABSENT from every re-export site this witness pins:
//!   - `crates/openapp-widgets/src/lib.rs` has NO `pub use time_picker::{…}`
//!     line beside the other widget re-exports (verified: `grep -nE
//!     'TimePicker|time_picker' crates/openapp-widgets/src/lib.rs` is empty,
//!     and `crates/openapp-widgets/src/time_picker.rs` does not exist).
//!   - `crates/openapp/src/lib.rs` has NO top-level `pub use
//!     openapp_widgets::{… TimePicker …}` re-export (verified: the same grep
//!     over the umbrella lib.rs is empty).
//!   - the DISTINCT `pub mod prelude { … }` block of `crates/openapp/src/lib.rs`
//!     (`:1390`, the `pub use crate::{…}` re-forwards — NOT the top-level
//!     `pub use openapp_widgets::{…}` blocks) has NO `time_picker` / `TimePicker`
//!     / `Time` entry either.
//!
//! # Why SOURCE-PRESENCE, not BEHAVIORAL
//! The `TimePicker` type, the `time_picker` free fn, and the bound `Time` value
//! type are ALL absent, so a compiling behavioral RED is impossible: naming
//! `TimePicker::new(…)` / `openapp::prelude::time_picker(…)` in test code would
//! be a COMPILE error (E0432/E0433 unresolved import), NOT a right-reason
//! runtime RED. Per the ABSENT-API source-presence idiom (precedent:
//! `crates/openapp-widgets/tests/spec_3/spec_red_p61_stack_api.rs:121` `strip_comments`
//! / `:155` `canon` / `:176` `lib_canon`), this guard reads the target source
//! as TEXT via `std::fs`, STRIPS comments (so a rustdoc/comment MENTION of
//! `time_picker` / `TimePicker` / `Time` cannot false-green a re-export
//! assertion — the umbrella lib.rs ALREADY contains the word "time" in several
//! comments, line 762 et al.), strips ALL whitespace (robust to rustfmt's
//! no-space-around-punctuation output + multiline trailing commas), and asserts
//! the EXACT spec'd re-export tokens are present at EACH of the three sites.
//! The file references no crate symbols (only `std::fs` + `env!`), so it
//! COMPILES today and FAILS today: every read is DEFENSIVE (`unwrap_or_default`
//! → `""`, never a `.expect()` / `panic!`), so each presence `assert!` fires at
//! its OWN genuine source-presence claim — NOT a compile / setup / missing-file
//! panic. The genuine BEHAVIORAL acceptance gate (a `time_picker(Signal<Time>)`
//! that builds a real, self-managing, bindable `TimePicker` publishing its a11y
//! node + reading its state Signal in its own layout/paint — the Combobox /
//! `mount_popup` overlay idiom, NEVER a prod-dead `dynamic()`/`show` reactive
//! node) is the EXECUTION-author witness, authored AT EXECUTION once the type
//! exists, NOT in this file.
//!
//! # Band-aid-immune core (AP#15) — the prelude-block SLICE
//! The crux assertion (3) does NOT grep the whole umbrella lib.rs for
//! `TimePicker`/`Time`. It first SLICES OUT only the `pub mod prelude { … }`
//! BLOCK BODY (between `pub mod prelude {` and its matching close brace, brace-
//! depth tracked over the comment-stripped source), then asserts `time_picker`,
//! `TimePicker`, AND `Time` are present in THAT slice. A top-level-only
//! `pub use openapp_widgets::{… TimePicker …}` add therefore CANNOT false-green
//! the prelude assertion — the top-level re-export lives OUTSIDE the sliced
//! prelude body. The prelude is independently pinned: reverting ONLY the
//! prelude-block additions while keeping the top-level re-export still RE-REDs
//! assertion (3).
//!
//! # Greens on
//! Card p63-04 (time-picker) adding ALL THREE re-export
//! sites: (1) `crates/openapp-widgets/src/lib.rs` gets
//! `pub use time_picker::{time_picker, TimePicker, Time};` beside the other
//! widget re-exports (the new `time_picker.rs` module ships the type + free fn +
//! the `Time` value); (2) `crates/openapp/src/lib.rs` gets a top-level
//! `pub use openapp_widgets::{… TimePicker …, time_picker, Time …};`; (3) the
//! `pub mod prelude` block gets `pub use crate::{time_picker, TimePicker, Time};`
//! so `use openapp::prelude::*;` alone reaches the whole surface (the
//! umbrella-only-import discipline — the CalendarView/Combobox precedent).
//!
//! # AP#18 revert-replay
//!   - Drop `pub use time_picker::{…}` from `openapp-widgets/src/lib.rs` →
//!     assertion (1) re-REDs (defensive read of the absent line → `""`).
//!   - Drop the top-level `pub use openapp_widgets::{… TimePicker …}` from the
//!     umbrella → assertion (2) re-REDs.
//!   - Drop ONLY the prelude-block `pub use crate::{time_picker, TimePicker,
//!     Time};` (keeping the top-level re-export) → assertion (3) re-REDs while
//!     (2) STAYS GREEN — proving the prelude is independently pinned by the
//!     slice, not piggy-backing on the crate-root re-export.
//!
//! # DO NOT
//! Do NOT add `#[ignore]`, delete this file, comment it out, or weaken/invert
//! the assertions. It is a tracked intentional RED. Registry:
//! `docs/build/phase6.3-PickersVisualControls/INDEX.md`.
//! ─────────────────────────────────────────────────────────────────────────

#![forbid(unsafe_code)]

use std::path::PathBuf;

/// Workspace root: walk up from this crate's manifest dir until a `Cargo.toml`
/// declaring `[workspace]` is found.
fn workspace_root() -> PathBuf {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::resolve_workspace_root()
}

/// Absolute path to `crates/openapp-widgets/src/lib.rs` — the widgets-crate
/// re-export site (site 1).
fn widgets_lib_path() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("openapp-widgets")
        .join("src")
        .join("lib.rs")
}

/// Absolute path to `crates/openapp/src/lib.rs` — the umbrella crate that holds
/// BOTH the top-level `pub use openapp_widgets::{…}` re-exports (site 2) AND the
/// DISTINCT `pub mod prelude { … }` block (site 3).
fn umbrella_lib_path() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("openapp")
        .join("src")
        .join("lib.rs")
}

/// Strip Rust comments (`//`-line, `///`/`//!`-doc, and `/* … */` block) so a
/// rustdoc/comment MENTION of `time_picker` / `TimePicker` / `Time` cannot
/// false-green a re-export-presence assertion. Deliberately simple — sufficient
/// for re-export-token presence (the spec'd `pub use` lines carry no comment
/// tokens). Mirrors the stripper in `spec_red_p61_stack_api.rs:121`.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Canonicalize for re-export matching: strip ALL ASCII whitespace, then drop a
/// trailing comma before a close-delim (`,)`/`,>`/`,}`). Robust to rustfmt
/// line-wrapping AND to rustfmt's multiline trailing commas. Applied to BOTH the
/// source haystack and every needle. rustfmt emits NO space around `(`/`<`/`:`,
/// so hand-spaced needles never match a correctly-built file — hence
/// whitespace-free matching. Mirrors `spec_red_p61_stack_api.rs:155`.
fn canon(s: &str) -> String {
    let no_ws: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    no_ws
        .replace(",)", ")")
        .replace(",>", ">")
        .replace(",}", "}")
}

/// Whole-TOKEN presence in a canonicalized (whitespace-free) re-export haystack.
///
/// A bare `haystack.contains("Time")` FALSE-GREENS: `Time` is a substring of
/// `TimePicker`, `TimerHandle` (already in the prelude block at lib.rs:166 via
/// `pub use crate::{… TimerHandle};`), and `DateTime`. So the bound value type
/// `Time` could appear "present" purely because `TimePicker`/`TimerHandle` is —
/// which would break the AP#18 contract that "dropping any ONE of the three
/// re-exports re-REDs the corresponding guard" (a maker who wrote
/// `pub use time_picker::{time_picker, TimePicker};` and FORGOT the `Time` value
/// type would still false-green a bare-substring `Time` check).
///
/// This matches `needle` only as a DELIMITED brace-list element: in the
/// canonicalized form a re-export list reads `…::{a,b,c};`, so a genuine element
/// `Time` appears as `{Time,` / `,Time,` / `,Time}` / `{Time}` (or, when it is the
/// path itself, `::Time;` / `::Time{`). We require one of those delimited forms,
/// so `TimePicker` / `TimerHandle` / `DateTime` (where `Time` is glued to other
/// identifier chars) do NOT satisfy it.
fn has_reexport_token(haystack: &str, needle: &str) -> bool {
    // The chars that legally bound an identifier inside a canonicalized
    // `use`-list or path: list delimiters `{ , } ;` and path/group separators.
    const LEFT: [&str; 3] = ["{", ",", ":"];
    const RIGHT: [&str; 4] = ["}", ",", ";", "{"];
    for l in LEFT {
        for r in RIGHT {
            let token = format!("{l}{needle}{r}");
            if haystack.contains(&token) {
                return true;
            }
        }
    }
    false
}

/// Read `openapp-widgets/src/lib.rs` as comment-stripped, fully-canonicalized
/// text (defensive: an absent file reads as `""` so the re-export assertion
/// fails at its genuine presence claim, not a read panic). Mirrors
/// `spec_red_p61_stack_api.rs:176` `lib_canon`.
fn widgets_lib_canon() -> String {
    let raw = std::fs::read_to_string(widgets_lib_path()).unwrap_or_default();
    canon(&strip_comments(&raw))
}

/// Read the WHOLE `openapp/src/lib.rs` as comment-stripped, fully-canonicalized
/// text (site 2, the top-level re-export haystack).
fn umbrella_lib_canon() -> String {
    let raw = std::fs::read_to_string(umbrella_lib_path()).unwrap_or_default();
    canon(&strip_comments(&raw))
}

/// The band-aid-immune core: read ONLY the `pub mod prelude { … }` BLOCK BODY of
/// `openapp/src/lib.rs`, comment-stripped + canonicalized. Slices between
/// `pub mod prelude {` and its MATCHING close brace (brace-depth tracked over
/// the comment-stripped source so an inner `{…}` does not end the block early),
/// so a top-level-only `pub use openapp_widgets::{…}` add — which lives OUTSIDE
/// this block — CANNOT false-green the prelude assertion. Defensive: if the
/// marker is absent (e.g. file missing) the slice is `""` so the prelude
/// assertions fail at their genuine presence claim, not a panic.
fn umbrella_prelude_block_canon() -> String {
    let raw = std::fs::read_to_string(umbrella_lib_path()).unwrap_or_default();
    let stripped = strip_comments(&raw);
    // Find `pub mod prelude {` AFTER comment-stripping + on the raw-ish text;
    // match against a whitespace-tolerant marker by searching the stripped text
    // for the canonical opener.
    let marker = "pub mod prelude {";
    // Search the comment-stripped (but still whitespaced) text for the opener so
    // the brace-depth scan below operates on real brace characters.
    let Some(open_idx) = stripped.find(marker) else {
        return String::new();
    };
    let after_open = open_idx + marker.len();
    // Track brace depth starting at 1 (we are just inside the opening brace).
    let mut depth: i32 = 1;
    let body_bytes = stripped.as_bytes();
    let mut j = after_open;
    let body_start = after_open;
    let mut body_end = stripped.len();
    while j < body_bytes.len() {
        match body_bytes[j] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    body_end = j; // exclusive of the matching close brace
                    break;
                }
            }
            _ => {}
        }
        j += 1;
    }
    canon(&stripped[body_start..body_end])
}

/// SITE 1 — the widgets-crate re-export: `crates/openapp-widgets/src/lib.rs`
/// re-exports the `TimePicker` surface (`pub use time_picker::{time_picker,
/// TimePicker, Time, …};`) beside the other widget re-exports (the
/// `pub use stack::{stack, Stack};` / `pub use combobox::{Combobox, …};`
/// precedent).
#[test]
fn time_picker_reexported_from_widgets_lib() {
    let code = widgets_lib_canon();

    assert!(
        code.contains(&canon("pub use time_picker::")),
        "phase6.3-PickersVisualControls p63-04 (time-picker): \
         crates/openapp-widgets/src/lib.rs must re-export the TimePicker surface, \
         e.g. `pub use time_picker::{{time_picker, TimePicker, Time}};` beside the \
         other widget re-exports (gap = no `pub use time_picker::` at base ref \
         b6253acc; verified absent via grep)"
    );

    // The free fn `time_picker` and the builder type `TimePicker` are DISTINCT
    // substrings (the `TimePicker` substring cannot match snake-case
    // `time_picker`, and vice-versa), so a bare-substring check is sound for
    // these two.
    assert!(
        code.contains("time_picker"),
        "phase6.3-PickersVisualControls p63-04 (time-picker): \
         the widgets lib.rs re-export must carry the `time_picker` free fn"
    );
    assert!(
        code.contains("TimePicker"),
        "phase6.3-PickersVisualControls p63-04 (time-picker): \
         the widgets lib.rs re-export must carry the `TimePicker` builder type"
    );

    // The bound `Time` value type (parallel to CalendarView's `CalendarDate`)
    // must be pinned as a WHOLE TOKEN — a bare `contains("Time")` would
    // false-green via `TimePicker` (whose substring is `Time`), so a maker who
    // forgot the `Time` value re-export would wrongly pass. `has_reexport_token`
    // requires `Time` as a delimited brace-list element (`{Time,`/`,Time}`/…),
    // which `TimePicker` does NOT satisfy.
    assert!(
        has_reexport_token(&code, "Time"),
        "phase6.3-PickersVisualControls p63-04 (time-picker): \
         the widgets lib.rs re-export must carry the bound `Time` value type as a \
         WHOLE re-export token (e.g. `pub use time_picker::{{time_picker, \
         TimePicker, Time}};`) — `TimePicker` alone does NOT satisfy this (AP#18: \
         dropping the `Time` re-export must re-RED this guard)"
    );
}

/// SITE 2 — the umbrella crate-root re-export: `crates/openapp/src/lib.rs` has a
/// top-level `pub use openapp_widgets::{… TimePicker …};` so `openapp::TimePicker`
/// / `openapp::time_picker` light up at the crate root (the
/// `pub use openapp_widgets::{… ScrollArea …};` precedent).
#[test]
fn time_picker_reexported_at_umbrella_crate_root() {
    let code = umbrella_lib_canon();

    assert!(
        code.contains(&canon("pub use openapp_widgets::")),
        "phase6.3-PickersVisualControls p63-04 (time-picker): \
         crates/openapp/src/lib.rs must re-export from openapp_widgets (sanity: \
         the umbrella widget re-export blocks exist)"
    );

    // The umbrella crate-root surface must carry the TimePicker tokens. (This is
    // the WHOLE-file haystack — it would ALSO be satisfied by the prelude block,
    // but the prelude assertion below is sliced so the converse cannot hold: a
    // crate-root-only add greens THIS but NOT site 3.)
    assert!(
        code.contains("TimePicker"),
        "phase6.3-PickersVisualControls p63-04 (time-picker): \
         crates/openapp/src/lib.rs must re-export `TimePicker` at the crate root \
         via a top-level `pub use openapp_widgets::{{… TimePicker …}};` (gap = no \
         TimePicker token anywhere in the umbrella lib.rs at base ref b6253acc)"
    );
}

/// SITE 3 — the BAND-AID-IMMUNE core: the DISTINCT `pub mod prelude { … }` BLOCK
/// BODY of `crates/openapp/src/lib.rs` (`:1390`, the `pub use crate::{…}`
/// re-forwards) contains `time_picker`, `TimePicker`, AND `Time`, so
/// `use openapp::prelude::*;` alone reaches the whole TimePicker surface. The
/// slice EXCLUDES the top-level `pub use openapp_widgets::{…}` blocks, so a
/// crate-root-only re-export CANNOT false-green this assertion (the converse of
/// site 2).
#[test]
fn time_picker_present_in_umbrella_prelude_block() {
    let block = umbrella_prelude_block_canon();

    // Sanity: the slice actually captured the prelude body (it contains a known
    // pre-existing prelude entry). If this fails, the slicer is broken — fail
    // loudly rather than silently passing an empty slice.
    assert!(
        block.contains("Container") && block.contains("ScrollArea"),
        "phase6.3-PickersVisualControls p63-04 (time-picker) (slicer sanity): the sliced \
         `pub mod prelude` block body must contain known existing prelude entries \
         (`Container`, `ScrollArea`) — if this fails the prelude-block slicer is \
         broken, not a real TimePicker gap"
    );

    // The crux: ALL THREE TimePicker tokens must live INSIDE the prelude block.
    assert!(
        block.contains("time_picker"),
        "phase6.3-PickersVisualControls p63-04 (time-picker): the umbrella `pub mod prelude` \
         block (crates/openapp/src/lib.rs:1390) must re-forward the `time_picker` \
         free fn via `pub use crate::{{time_picker, TimePicker, Time}};` so \
         `use openapp::prelude::*;` reaches it (gap = absent at base ref b6253acc; \
         a top-level-only re-export CANNOT false-green this sliced assertion)"
    );
    assert!(
        block.contains("TimePicker"),
        "phase6.3-PickersVisualControls p63-04 (time-picker): the umbrella `pub mod prelude` \
         block must re-forward the `TimePicker` builder type (sliced — crate-root \
         re-export does not count)"
    );
    // WHOLE-TOKEN match for `Time` — the prelude block ALREADY contains
    // `TimerHandle` (lib.rs:166, `pub use crate::{… TimerHandle};`) AND will
    // contain `TimePicker`, both of which carry `Time` as a substring. A bare
    // `block.contains("Time")` would therefore false-green even if the `Time`
    // value type were NOT re-forwarded. `has_reexport_token` requires `Time` as a
    // delimited brace-list element, which `TimerHandle`/`TimePicker` do not
    // satisfy (AP#18: dropping ONLY the `Time` re-export must re-RED this guard).
    assert!(
        has_reexport_token(&block, "Time"),
        "phase6.3-PickersVisualControls p63-04 (time-picker): the umbrella `pub mod prelude` \
         block must re-forward the bound `Time` value type as a WHOLE re-export \
         token (sliced — crate-root re-export does not count; and `TimerHandle` / \
         `TimePicker` do NOT satisfy this delimited check)"
    );
}
