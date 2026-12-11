//! INTENTIONAL RED (greenfield, source-presence) — Phase 6.4 ProApp Structural,
//! entry **notification-banner** (the documented-but-unbuilt page-level inline
//! `NotificationBanner` widget + its public surface, incl. the umbrella prelude
//! `notification_banner` / `NotificationBanner` / `Severity` triad).
//!
//! **EXPECTED TO FAIL until phase6.4-ProAppStructural p64-09 (entry-id
//! `notification-banner`) lands the `NotificationBanner` widget in NEW
//! `crates/openapp-widgets/src/notification_banner.rs` (the
//! `notification_banner(message)` free constructor + `NotificationBanner`
//! struct) AND the public-surface re-export edits: the widgets `pub mod
//! notification_banner;` + crate-root `pub use notification_banner::{
//! notification_banner, NotificationBanner};`, the umbrella `openapp` top-level
//! re-export, and the umbrella `pub mod prelude` entry (which must surface
//! `notification_banner` + `NotificationBanner` + the shared `Severity` level
//! enum so `use openapp::prelude::*;` reaches the whole banner-building triad).**
//!
//! # Gap (file:line — re-derived on the current tree @ origin/main b6253acc)
//!
//! `docs/WIDGETS.md:2161` specs `## 47. NotificationBanner` — a page-level
//! (in-content) inline notification banner distinct from v0.1's window-level
//! `Toast`: "used for 'You have unsaved changes. [Save] [Discard]' prompts,
//! persistent error states, info bars at top of pages" (`docs/WIDGETS.md:2163`),
//! with `pub fn notification_banner(...)` / `pub struct NotificationBanner` /
//! `.level(...)` / `.dismissible(...)` / `.action(...)` / `.visible(Signal<bool>)`
//! (`docs/WIDGETS.md:2168`-:2198). The catalog marks it "(v0.2)", but per the
//! Phase 6.4 V0.1 SCOPE owner ruling EVERY 6.4 item is v0.1-intended (only
//! openapp-charts + ImageView + MediaPlayer are deferred); the doc-reconcile
//! card flips §47 to SHIPPED. This witness therefore guards a v0.1 BUILD, not a
//! "stays-deferred" premise. At this base ref the widget is ABSENT end-to-end:
//!   - `crates/openapp-widgets/src/notification_banner.rs` DOES NOT EXIST (the
//!     sibling transient-notification widget is `toast.rs`; there is no
//!     `notification_banner.rs`);
//!   - no `pub struct NotificationBanner` / `pub fn notification_banner`
//!     anywhere under `crates/openapp-widgets/src/` or `crates/openapp/src/`
//!     (`grep -rn 'NotificationBanner\|notification_banner'
//!     crates/openapp-widgets/src/ crates/openapp/src/` is EMPTY — verified
//!     greenfield);
//!   - `crates/openapp-widgets/src/lib.rs` declares no `notification_banner`
//!     module / free-fn / `NotificationBanner` re-export. The closest sibling is
//!     the window-level toast surface (`pub use toast::{...};` at lib.rs:512);
//!   - the `openapp` umbrella crate re-exports `notification_banner` /
//!     `NotificationBanner` NOWHERE — neither at the crate-root top-level
//!     `pub use` blocks NOR in the `pub mod prelude { … }` block
//!     (`crates/openapp/src/lib.rs:1390`-:1599).
//!   - The shared `Severity` level enum (already shipped in this widgets crate at
//!     `src/badge.rs:125`, re-exported at `lib.rs:498`, and surfaced at the
//!     umbrella TOP LEVEL via the P4.13 toolbar/badge block,
//!     `crates/openapp/src/lib.rs:842`) is NOT YET in the umbrella PRELUDE block
//!     body — so `use openapp::prelude::*;` does not reach `Severity` today, and
//!     a banner author writing `notification_banner("x").level(Severity::Warning)`
//!     after `use openapp::prelude::*;` cannot name `Severity`. (Verified: the
//!     `Severity` occurrence at umbrella lib.rs:842 is in a TOP-LEVEL
//!     `pub use openapp_widgets::{…}` block, OUTSIDE the `pub mod prelude` span.)
//! All citations re-derived comment-stripped (AP#15 idiom — a rustdoc MENTION of
//! `notification_banner` / `NotificationBanner` must NOT false-green a
//! source-presence guard).
//!
//! # Why this is RED (not a band-aid-able compile/setup error)
//!
//! SOURCE-PRESENCE guard — the established house shape for a greenfield
//! public-widget surface with no symbol to link against yet (direct precedents
//! in THIS crate: `tests/spec_red_p64_column_view_public_surface.rs`,
//! `tests/spec_red_p61_icon_widget_surface.rs`, `tests/spec_red_p61_stack_api.rs`,
//! `tests/spec_red_p5_4_splitter_api.rs`). Referencing `NotificationBanner` in
//! test code today would be an E0433 *compile* error — a setup failure, NOT a
//! right-reason runtime RED. So this guard reads the three target source files as
//! TEXT via `std::fs`, STRIPS line + block comments (so a rustdoc occurrence of
//! `notification_banner` / `NotificationBanner` cannot false-green), NORMALIZES
//! whitespace (robust to rustfmt wrapping), and asserts the EXACT spec'd public
//! symbols are present at each re-export site. A missing target file reads as
//! `""` (NOT `.expect()`-ed) so every failure lands at its OWN genuine
//! source-presence claim, never a panic/missing-file setup error. The file
//! references only `std::fs` + `env!("CARGO_MANIFEST_DIR")`, so it COMPILES today
//! and FAILS today.
//!
//! ## Why BOTH umbrella sites are pinned SEPARATELY (the false-green this kills)
//!
//! The `openapp` umbrella has TWO DISTINCT re-export surfaces: the crate-root
//! top-level `pub use …` blocks, and the SEPARATE `pub mod prelude { … }` block
//! (the `use openapp::prelude::*;` glob target, `crates/openapp/src/lib.rs:1390`)
//! — see the PUBLIC-WIDGET idiom in `docs/build/WORKFLOW_PLANNING_GUIDE.md`. A
//! top-level-only add would let `openapp::NotificationBanner` resolve while
//! `use openapp::prelude::*;` STILL would not reach it. This matters acutely for
//! `Severity`: it is ALREADY at the umbrella top level (lib.rs:842), so a naive
//! whole-file grep for `Severity` would FALSE-GREEN a prelude pin that a
//! top-level-only check performs. To kill that, this witness EXTRACTS the
//! `pub mod prelude { … }` block BODY by brace-balancing (the body contains
//! nested `pub use crate::{ … }` groups, so a naive first-`}` scan is wrong) and
//! asserts `notification_banner` + `NotificationBanner` + `Severity` appear
//! INSIDE THE PRELUDE BODY, AND (separately) that `notification_banner` +
//! `NotificationBanner` appear in the umbrella source OUTSIDE that block (the
//! top-level re-export). Greening the prelude `Severity` arm requires a real
//! prelude-block edit even though `Severity` already exists at the top level.
//!
//! The genuine BEHAVIORAL observable (a `.dismissible(true)` banner with
//! `visible: Signal<bool>` renders an inline bar — its paint emits a
//! `FillRoundedRect` accent band + a `DrawParagraph` for the message at the
//! banner's bounds; clicking the dismiss affordance flips `visible` to `false`
//! and the next paint emits ZERO banner ops; SELF-MANAGING via the `visible`
//! signal read in `Renderable::layout`/`paint`, NO reactive-swap node per the
//! REACTIVE-SWAP P0 doctrine) is authored by the EXECUTION maker once the symbols
//! exist — see the card. This witness guards the public SHAPE so the re-export
//! surface can't drift or be partially landed.
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! Entry **notification-banner**'s `…-notification-banner` card greens this by
//! landing:
//!   - NEW `crates/openapp-widgets/src/notification_banner.rs` with
//!     `pub fn notification_banner(message: impl Into<MaybeSignal<String>>) ->
//!     NotificationBanner` (the free constructor, mirroring the catalog's
//!     `notification_banner(...)` usage) and `pub struct NotificationBanner` (the
//!     renderable holding the message + `level: Severity` + `visible:
//!     Signal<bool>` + builder state);
//!   - `crates/openapp-widgets/src/lib.rs`: `pub mod notification_banner;` + the
//!     crate-root `pub use notification_banner::{notification_banner,
//!     NotificationBanner};` (NOT re-exporting `Severity` here — it already comes
//!     from `pub use badge::{…, Severity, …};` at lib.rs:498, so re-listing it
//!     would E0252-collide);
//!   - `crates/openapp/src/lib.rs`: the umbrella TOP-LEVEL re-export of
//!     `notification_banner` + `NotificationBanner`, AND the matching
//!     `pub use crate::{…}` entry INSIDE the `pub mod prelude { … }` block adding
//!     `notification_banner` + `NotificationBanner` + `Severity` (the last is
//!     `crate::Severity`, already resolvable at the umbrella top level — the
//!     prelude edit simply surfaces it into the glob so the banner's
//!     `.level(Severity::…)` example compiles after `use openapp::prelude::*;`).
//! Reverting ANY of those re-export edits (or the module) re-REDs the
//! corresponding assertion below.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `main`; RED by design, flips GREEN ONLY
//! when entry `notification-banner`'s card lands the real wiring (read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the point").
//!
//! # Registry
//!
//! `docs/build/phase6.4-ProAppStructural/INDEX.md` (RED-test registry; entry
//! `notification-banner`). Sibling shapes:
//! `tests/spec_red_p64_column_view_public_surface.rs`,
//! `tests/spec_red_p61_icon_widget_surface.rs`.

#![forbid(unsafe_code)]

use std::fs;

/// Read a path RELATIVE to this crate's manifest dir (`crates/openapp-widgets`),
/// returning the empty string if it does not exist yet (the greenfield case — a
/// missing file IS the absence the gap asserts; never `.expect()`/`panic!`).
fn read_rel(rel: &str) -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push('/');
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip Rust line + block comments so a doc-comment occurrence of
/// `notification_banner` / `NotificationBanner` / `Severity` can NOT false-green
/// a source-presence guard (AP#15 idiom).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse ASCII whitespace runs to a single space (robust to rustfmt wrapping).
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped + ws-normalized `crates/openapp-widgets/src/lib.rs`.
fn widgets_lib_code() -> String {
    normalize_ws(&strip_comments(&read_rel("src/lib.rs")))
}

/// Comment-stripped (NOT yet ws-normalized) full source of the `openapp` umbrella
/// crate's `lib.rs`. The umbrella crate is the sibling of THIS crate under
/// `crates/`, reached via the `../openapp/...` relative path from this manifest
/// dir. Comments are stripped BEFORE the prelude-block extraction so a commented
/// `pub mod prelude` mention can not mis-anchor the brace scan.
fn umbrella_lib_stripped() -> String {
    strip_comments(&read_rel("../openapp/src/lib.rs"))
}

/// Extract the BODY of the `pub mod prelude { … }` block from already-
/// comment-stripped umbrella source, by brace-balancing from the opening `{`
/// (the body contains nested `pub use crate::{ … }` groups, so a naive
/// first-`}` scan would truncate at the first group's close). Returns the
/// ws-normalized body text, or `""` if no `pub mod prelude` block is found.
fn prelude_body(stripped: &str) -> String {
    let Some(kw) = stripped.find("pub mod prelude") else {
        return String::new();
    };
    // Find the opening brace that starts the module body.
    let Some(open_rel) = stripped[kw..].find('{') else {
        return String::new();
    };
    let open = kw + open_rel;
    let bytes = stripped.as_bytes();
    let mut depth = 0usize;
    let mut i = open;
    let mut body_start = open + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => {
                depth += 1;
                if depth == 1 {
                    body_start = i + 1;
                }
            }
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    // `i` is the matching close brace of `pub mod prelude`.
                    return normalize_ws(&stripped[body_start..i]);
                }
            }
            _ => {}
        }
        i += 1;
    }
    // Unbalanced (should never happen on real source) → empty so the
    // prelude-pin assertions fire honestly rather than reading the tail of file.
    String::new()
}

/// Comment-stripped + ws-normalized umbrella source with the `pub mod prelude`
/// block body REMOVED — this is the "top-level (outside the prelude)" surface,
/// so a prelude-only add can NOT false-green the top-level re-export pin and a
/// top-level-only add can NOT false-green the prelude pin (they are checked
/// against disjoint text). Returns `""` only if the prelude block is absent
/// (greenfield umbrella would still have the block — it pre-exists this entry).
fn umbrella_top_level_excluding_prelude(stripped: &str) -> String {
    let Some(kw) = stripped.find("pub mod prelude") else {
        // No prelude block at all → the whole file is "top level".
        return normalize_ws(stripped);
    };
    let Some(open_rel) = stripped[kw..].find('{') else {
        return normalize_ws(stripped);
    };
    let open = kw + open_rel;
    let bytes = stripped.as_bytes();
    let mut depth = 0usize;
    let mut i = open;
    let mut close = stripped.len();
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    close = i + 1;
                    break;
                }
            }
            _ => {}
        }
        i += 1;
    }
    // Everything BEFORE `pub mod prelude` plus everything AFTER its close brace.
    let mut top = String::with_capacity(stripped.len());
    top.push_str(&stripped[..kw]);
    top.push(' ');
    top.push_str(&stripped[close..]);
    normalize_ws(&top)
}

// ── SITE 1: openapp-widgets crate-root `pub mod notification_banner;` ────────
#[test]
fn widgets_lib_declares_notification_banner_module() {
    let src = widgets_lib_code();
    assert!(
        src.contains("pub mod notification_banner") || src.contains("mod notification_banner"),
        "phase6.4 entry `notification-banner` requires `crates/openapp-widgets/src/lib.rs` to \
         declare the `notification_banner` module (`mod notification_banner;` or \
         `pub mod notification_banner;`), homing the NEW `src/notification_banner.rs`. No \
         `notification_banner` module declaration found today (checked comment-stripped). Land \
         entry `notification-banner`'s card. Gap: docs/WIDGETS.md:2161."
    );
}

// ── SITE 1: openapp-widgets crate-root re-export of `notification_banner` + `NotificationBanner`
#[test]
fn widgets_lib_reexports_notification_banner_free_fn_and_type() {
    let src = widgets_lib_code();
    let reexports_module = src.contains("pub use notification_banner::");
    let names_free_fn = src.contains("notification_banner");
    let names_type = src.contains("NotificationBanner");
    assert!(
        reexports_module && names_free_fn && names_type,
        "phase6.4 entry `notification-banner` requires `crates/openapp-widgets/src/lib.rs` to \
         `pub use notification_banner::{{notification_banner, NotificationBanner}};` at the crate \
         root, mirroring `pub use toast::{{...}};` (lib.rs:512). (`Severity` is NOT re-listed \
         here — it already comes from `pub use badge::{{…, Severity, …}};` at lib.rs:498; \
         re-listing would E0252-collide.) Today: pub-use-notification_banner-module=\
         {reexports_module}, names-`notification_banner`={names_free_fn}, \
         names-`NotificationBanner`={names_type} (checked comment-stripped). Land the card."
    );
}

// ── SITE 2: the NEW `src/notification_banner.rs` actually defines the public symbols
#[test]
fn notification_banner_module_defines_public_widget_surface() {
    let src = normalize_ws(&strip_comments(&read_rel("src/notification_banner.rs")));
    let has_struct = src.contains("pub struct NotificationBanner");
    let has_free_fn = src.contains("pub fn notification_banner");
    assert!(
        has_struct && has_free_fn,
        "phase6.4 entry `notification-banner` requires NEW \
         `crates/openapp-widgets/src/notification_banner.rs` to define `pub struct \
         NotificationBanner` (the page-level inline banner renderable holding the message + \
         `level: Severity` + `visible: Signal<bool>` + builder state) AND the \
         `pub fn notification_banner(message: impl Into<MaybeSignal<String>>) -> \
         NotificationBanner` free constructor (mirroring the catalog's `notification_banner(...)` \
         usage). Today: pub-struct-NotificationBanner={has_struct}, \
         pub-fn-notification_banner={has_free_fn} (checked comment-stripped). Land the card. \
         Gap: docs/WIDGETS.md:2168."
    );
}

// ── SITE 3: umbrella TOP-LEVEL re-export (outside the prelude block) ─────────
#[test]
fn umbrella_top_level_reexports_notification_banner_and_type() {
    let stripped = umbrella_lib_stripped();
    let top = umbrella_top_level_excluding_prelude(&stripped);
    let names_free_fn = top.contains("notification_banner");
    let names_type = top.contains("NotificationBanner");
    assert!(
        names_free_fn && names_type,
        "phase6.4 entry `notification-banner` requires the `openapp` umbrella crate \
         (`crates/openapp/src/lib.rs`) to re-export `notification_banner` + `NotificationBanner` \
         at the crate-root TOP LEVEL (so `openapp::NotificationBanner` / \
         `openapp::notification_banner` resolve), alongside the other widget re-exports. Checked \
         the umbrella source with the `pub mod prelude {{ … }}` block REMOVED (so a prelude-only \
         add can't false-green this top-level pin). Today: \
         names-`notification_banner`={names_free_fn}, names-`NotificationBanner`={names_type} \
         (checked comment-stripped). Land the card."
    );
}

// ── SITE 4: umbrella PRELUDE-BLOCK re-export (the `use openapp::prelude::*;` glob)
// Pins the FULL banner-building triad — `notification_banner` + `NotificationBanner`
// + the shared `Severity` level enum — INSIDE the brace-balanced prelude body, so a
// top-level-only umbrella add (which already exists for `Severity` at lib.rs:842!)
// can NOT false-green any of the three.
#[test]
fn umbrella_prelude_block_reexports_notification_banner_triad() {
    let stripped = umbrella_lib_stripped();
    let body = prelude_body(&stripped);
    // Sanity: the prelude block pre-exists this entry; if extraction yields ""
    // the brace scan failed — surface that explicitly rather than silently
    // passing/failing on a misread.
    assert!(
        !body.is_empty(),
        "internal: failed to extract the `pub mod prelude {{ … }}` body from \
         `crates/openapp/src/lib.rs` — the brace-balancing scan found no block. The umbrella \
         prelude block pre-exists this entry (lib.rs:1390); a non-empty extraction is required \
         for this pin to mean anything."
    );
    let names_free_fn = body.contains("notification_banner");
    let names_type = body.contains("NotificationBanner");
    let names_severity = body.contains("Severity");
    assert!(
        names_free_fn && names_type && names_severity,
        "phase6.4 entry `notification-banner` requires the `openapp` umbrella PRELUDE block \
         (`pub mod prelude {{ … }}` at `crates/openapp/src/lib.rs:1390`) to re-export the full \
         banner-building triad — `notification_banner` + `NotificationBanner` + the shared \
         `Severity` level enum — via a `pub use crate::{{…}};` entry, so `use openapp::prelude::*;` \
         ALONE reaches them (the PUBLIC-WIDGET idiom — distinct from the top-level re-export \
         checked separately). `Severity` already exists at the umbrella TOP LEVEL (lib.rs:842), \
         so this pin reads ONLY the brace-balanced prelude-block BODY — a top-level-only add can \
         NOT false-green it; greening requires a real prelude edit adding `crate::Severity` \
         (already resolvable at the top level) to the glob. Today (prelude-body-only, \
         comment-stripped): names-`notification_banner`={names_free_fn}, \
         names-`NotificationBanner`={names_type}, names-`Severity`={names_severity}. Land the card."
    );
}
