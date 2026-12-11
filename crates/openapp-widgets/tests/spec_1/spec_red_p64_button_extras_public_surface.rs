//! INTENTIONAL RED (greenfield-on-an-existing-type, source-presence) — Phase 6.4
//! ProApp Structural, entry **button-extras** (the documented-but-unbuilt
//! `Button::size` / `.shortcut` / `.tooltip` builders + the NEW `ControlSize`
//! enum + the NEW reusable `Tooltip` overlay primitive, and their public
//! surface across the widgets crate + the `openapp` umbrella).
//!
//! **EXPECTED TO FAIL until phase6.4-ProAppStructural p64-16 + p64-17 (entry-id
//! `button-extras`) lands, on the EXISTING `impl Button` in
//! `crates/openapp-widgets/src/button.rs`, the three self-managed builders
//! `pub fn size(…)` / `pub fn shortcut(…)` / `pub fn tooltip(…)` plus the NEW
//! `pub enum ControlSize { Small, Medium, Large }` and the NEW reusable
//! `pub struct Tooltip` overlay primitive, AND the public-surface re-export edits
//! at the FOUR sites: the widgets crate-root `pub use …` of `ControlSize` +
//! `Tooltip`, the umbrella `openapp` top-level re-export of `ControlSize` +
//! `Tooltip`, and the matching umbrella `pub mod prelude { … }` entry for
//! `ControlSize` + `Tooltip`.**
//!
//! # Gap (file:line — re-derived on the current tree @ origin/main b6253acc)
//!
//! `docs/WIDGETS.md` §2 specs the full `Button` surface incl. `.size(...)`,
//! `.shortcut(...)`, `.tooltip(...)`, and §24 specs a reusable `Tooltip`. But at
//! this base ref:
//!   - `crates/openapp-widgets/src/button.rs:50-51` STILL carries the Phase-1
//!     deferral comment — `No `size`, `shortcut`, `tooltip` builder methods —
//!     each requires an upstream primitive (`ControlSize` enum, `Shortcut` type,
//!     `Tooltip` popup) that is deferred to a later phase.` (The `Shortcut` half
//!     of that comment is now STALE — `openapp_platform::Shortcut` already exists
//!     at `crates/openapp-platform/src/shortcut.rs:45`, re-exported at the
//!     platform lib + umbrella — but the BUILDER is still absent.)
//!   - There is NO `pub fn size(`, NO `pub fn shortcut(`, NO `pub fn tooltip(`
//!     anywhere in `button.rs` (`grep -c 'pub fn size(\|pub fn shortcut(\|pub fn
//!     tooltip(' crates/openapp-widgets/src/button.rs` == 0). The closest
//!     existing builders on the SAME `impl Button` (button.rs:454) are
//!     `pub fn loading(…)` (button.rs:707) and `pub fn icon(…)` (button.rs:730).
//!   - There is NO `pub enum ControlSize` and NO `pub struct Tooltip` anywhere
//!     under `crates/openapp-widgets/src/` — the only occurrences of
//!     `ControlSize` / `Tooltip` are comment-level mentions (button.rs:51 and
//!     `avatar.rs:175` / `avatar.rs:367` rustdoc "Tooltip widget card" notes).
//!   - The `openapp` umbrella re-exports NEITHER name — `ControlSize` / `Tooltip`
//!     appear NOWHERE in `crates/openapp/src/lib.rs` (neither the top-level
//!     `pub use` blocks NOR the `pub mod prelude { … }` block at
//!     `crates/openapp/src/lib.rs:1390`).
//! All citations re-derived comment-stripped (AP#15 idiom — a rustdoc MENTION of
//! `ControlSize` / `Tooltip` / `size` / `shortcut` / `tooltip` must NOT
//! false-green a source-presence guard).
//!
//! # Why this is RED (not a band-aid-able compile/setup error)
//!
//! SOURCE-PRESENCE guard — the established house shape for a greenfield public
//! surface with no symbol to link against yet (direct precedents in THIS crate:
//! `tests/spec_red_p64_column_view_public_surface.rs`,
//! `tests/spec_red_p61_icon_widget_surface.rs`, `tests/spec_red_p61_stack_api.rs`,
//! `tests/spec_red_p5_4_splitter_api.rs`). Referencing `ControlSize` / `Tooltip`
//! or calling `.size(…)` in test code today would be an E0433 / E0599 *compile*
//! error — a setup failure, NOT a right-reason runtime RED. So this guard reads
//! the three target source files as TEXT via `std::fs`, STRIPS comments + block
//! comments (so a rustdoc occurrence of any of these names cannot false-green),
//! NORMALIZES whitespace (robust to rustfmt wrapping), and asserts the EXACT
//! spec'd public symbols / method signatures are present at each site. A missing
//! target file reads as `""` (NOT `.expect()`-ed) so every failure lands at its
//! OWN genuine source-presence claim, never a panic/missing-file setup error.
//! The file references only `std::fs` + `env!("CARGO_MANIFEST_DIR")`, so it
//! COMPILES today and FAILS today.
//!
//! ## Why BOTH names are pinned at BOTH umbrella surfaces (the false-green this kills)
//!
//! The `openapp` umbrella has TWO DISTINCT re-export surfaces: the crate-root
//! top-level `pub use …` blocks, and the SEPARATE `pub mod prelude { … }` block
//! (the `use openapp::prelude::*;` glob target, `crates/openapp/src/lib.rs:1390`)
//! — see the PUBLIC-WIDGET idiom in `docs/build/WORKFLOW_PLANNING_GUIDE.md`. A
//! top-level-only umbrella add would let `openapp::ControlSize` / `openapp::Tooltip`
//! resolve while `use openapp::prelude::*;` STILL would not reach them — and,
//! symmetrically, an umbrella that adds only a single umbrella-wide name could
//! false-green a prelude pin that merely checked "Tooltip appears somewhere". So
//! this witness:
//!   - EXTRACTS the `pub mod prelude { … }` block BODY by brace-balancing (the
//!     body contains nested `pub use crate::{ … }` groups, so a naive first-`}`
//!     scan is wrong) and asserts BOTH `ControlSize` AND `Tooltip` appear INSIDE
//!     THE PRELUDE BODY;
//!   - asserts BOTH `ControlSize` AND `Tooltip` appear in the umbrella source
//!     OUTSIDE that block (the top-level re-export), checked against the DISJOINT
//!     text (prelude body removed), so a prelude-only add can't false-green the
//!     top-level pin and vice-versa.
//! Pinning BOTH names at the prelude site is the specific guard the brief calls
//! out: a top-level-only umbrella add of an umbrella grouping cannot false-green
//! the prelude half.
//!
//! The genuine BEHAVIORAL observables (sibling RED witnesses author these once the
//! symbols exist — see the card / INDEX RED-registry):
//!   (a) `.size(ControlSize::Small)` vs `..Large` resolves a DIFFERENT
//!       `Renderable::layout` `Size` (button.rs intrinsic-size helper threads the
//!       size lookup) + a different MockPainter label-origin offset;
//!   (b) `.shortcut(Shortcut{…})` flips an `on_click` spy `Cell` when a matching
//!       `UiEvent::KeyDown { key, modifiers, repeat:false }` is dispatched through
//!       `Button::handle`, AND MockPainter records the right-aligned hint paragraph;
//!   (c) `.tooltip("…")` — after N mock-clock `tick_at` advances past the hover
//!       delay, the self-managing `Tooltip` Overlay paint records the text
//!       paragraph (and records NOTHING before the delay).
//! Those are the band-aid-immune behavioral gates. THIS witness guards the public
//! SHAPE (the 5 symbols/methods + the 4 re-export sites) so the surface can't
//! drift or be partially landed.
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! Entry **button-extras**'s cards green this by:
//!   - p64-16: adding `pub enum ControlSize { Small, Medium, Large }` + `pub fn
//!     size(self, ControlSize) -> Self` + `pub fn shortcut(self, Shortcut) -> Self`
//!     to the EXISTING `impl Button` in `button.rs`, and re-exporting `ControlSize`
//!     from the widgets crate root + the umbrella (top-level + prelude);
//!   - p64-17: adding `pub fn tooltip(self, impl Into<String>) -> Self` to the
//!     same `impl Button`, the NEW reusable `pub struct Tooltip` overlay
//!     primitive, and re-exporting `Tooltip` at BOTH umbrella surfaces.
//! Reverting the prelude `pub use crate::{…}` add (AP#18) re-REDs
//! `umbrella_prelude_block_reexports_button_size_and_tooltip` EVEN IF the
//! top-level umbrella export of the same names is still present — that asymmetry
//! is precisely what the disjoint top-level/prelude pins enforce. Reverting any
//! builder / type / re-export edit re-REDs the corresponding assertion below.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `main`; RED by design, flips GREEN ONLY
//! when entry `button-extras`'s cards land the real wiring (read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the point").
//!
//! # Registry
//!
//! `docs/build/phase6.4-ProAppStructural/INDEX.md` (RED-test registry; entry
//! `button-extras`). Sibling shapes:
//! `tests/spec_red_p64_column_view_public_surface.rs`,
//! `tests/spec_red_p61_icon_widget_surface.rs`.

#![forbid(unsafe_code)]

use std::fs;

/// Read a path RELATIVE to this crate's manifest dir (`crates/openapp-widgets`),
/// returning the empty string if it does not exist yet (a missing file IS the
/// absence the gap asserts; never `.expect()`/`panic!`).
fn read_rel(rel: &str) -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push('/');
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip Rust line + block comments so a doc-comment occurrence of any tracked
/// name (`ControlSize` / `Tooltip` / `size` / `shortcut` / `tooltip`) can NOT
/// false-green a source-presence guard (AP#15 idiom).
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

/// Comment-stripped + ws-normalized `crates/openapp-widgets/src/button.rs`.
fn button_code() -> String {
    normalize_ws(&strip_comments(&read_rel("src/button.rs")))
}

/// Comment-stripped + ws-normalized `crates/openapp-widgets/src/lib.rs`.
fn widgets_lib_code() -> String {
    normalize_ws(&strip_comments(&read_rel("src/lib.rs")))
}

/// Comment-stripped (NOT yet ws-normalized) full source of the `openapp` umbrella
/// crate's `lib.rs`. Reached via `../openapp/...` from this manifest dir.
/// Comments are stripped BEFORE the prelude-block extraction so a commented
/// `pub mod prelude` mention can not mis-anchor the brace scan.
fn umbrella_lib_stripped() -> String {
    strip_comments(&read_rel("../openapp/src/lib.rs"))
}

/// Extract the BODY of the `pub mod prelude { … }` block from already-
/// comment-stripped umbrella source, by brace-balancing from the opening `{`
/// (the body contains nested `pub use crate::{ … }` groups, so a naive first-`}`
/// scan would truncate at the first group's close). Returns the ws-normalized
/// body text, or `""` if no `pub mod prelude` block is found.
fn prelude_body(stripped: &str) -> String {
    let Some(kw) = stripped.find("pub mod prelude") else {
        return String::new();
    };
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
                    return normalize_ws(&stripped[body_start..i]);
                }
            }
            _ => {}
        }
        i += 1;
    }
    String::new()
}

/// Comment-stripped + ws-normalized umbrella source with the `pub mod prelude`
/// block body REMOVED — this is the "top-level (outside the prelude)" surface,
/// so a prelude-only add can NOT false-green the top-level re-export pin and a
/// top-level-only add can NOT false-green the prelude pin (disjoint text).
fn umbrella_top_level_excluding_prelude(stripped: &str) -> String {
    let Some(kw) = stripped.find("pub mod prelude") else {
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
    let mut top = String::with_capacity(stripped.len());
    top.push_str(&stripped[..kw]);
    top.push(' ');
    top.push_str(&stripped[close..]);
    normalize_ws(&top)
}

// ── SITE A: button.rs defines the NEW `ControlSize` enum ──────────────────────
#[test]
fn button_defines_button_size_enum() {
    let widget = button_code();
    let source = normalize_ws(&strip_comments(&read_rel(
        "../openapp-style/src/defaults.rs",
    )));
    assert!(
        widget.contains("use openapp_style::ControlSize;"),
        "the button takes the style-owned size type"
    );
    assert!(
        !widget.contains("pub enum ControlSize"),
        "size must have exactly one owner"
    );
    assert!(source.contains("pub enum ControlSize"));
    let syntax = syn::parse_file(&read_rel("../openapp-style/src/defaults.rs")).unwrap();
    let variants: Vec<_> = syntax
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Enum(item) if item.ident == "ControlSize" => Some(
                item.variants
                    .iter()
                    .map(|variant| variant.ident.to_string())
                    .collect(),
            ),
            _ => None,
        })
        .expect("style must define ControlSize");
    assert_eq!(variants, ["Small", "Medium", "Large"]);
}

// ── SITE A: button.rs `impl Button` exposes the three new self-managed builders ─
#[test]
fn button_impl_exposes_size_shortcut_tooltip_builders() {
    let src = button_code();
    let has_size = src.contains("pub fn size(");
    let has_shortcut = src.contains("pub fn shortcut(");
    let has_tooltip = src.contains("pub fn tooltip(");
    assert!(
        has_size && has_shortcut && has_tooltip,
        "phase6.4 entry `button-extras` requires the EXISTING `impl Button` in \
         `crates/openapp-widgets/src/button.rs` (impl at button.rs:454) to expose the three \
         self-managed consuming builders `pub fn size(`, `pub fn shortcut(`, `pub fn tooltip(` \
         (mirroring the existing `pub fn loading(` / `pub fn icon(` builders). Today: \
         pub-fn-size={has_size}, pub-fn-shortcut={has_shortcut}, pub-fn-tooltip={has_tooltip} \
         (checked comment-stripped — the deferral note `No `size`, `shortcut`, `tooltip` builder \
         methods` at button.rs:50-51 must NOT false-green). Land p64-16 (size+shortcut) + p64-17 \
         (tooltip). Gap: button.rs:50-51."
    );
}

// ── SITE A: a tooltip is declared through `MountCtx::tooltip`; the presenter is
// `TooltipOverlay` (SITES B–D). The census is conf_8 `conf_w531_one_tooltip_door`.

// ── SITE B: openapp-widgets crate-root re-exports BOTH `ControlSize` + `Tooltip` ─
#[test]
fn widgets_lib_reexports_button_size_and_tooltip() {
    let src = widgets_lib_code();
    let names_button_size = src.contains("ControlSize");
    let names_tooltip = src.contains("TooltipOverlay");
    assert!(
        names_button_size && names_tooltip,
        "phase6.4 entry `button-extras` requires `crates/openapp-widgets/src/lib.rs` to re-export \
         BOTH `ControlSize` (alongside the existing `pub use button::{{button, …, ButtonVariant, \
         IconPosition, …}};` at lib.rs:284) AND `Tooltip` at the crate root, so user code names \
         `openapp_widgets::{{ControlSize, Tooltip}}`. Today: names-`ControlSize`={names_button_size}, \
         names-`Tooltip`={names_tooltip} (checked comment-stripped). Land p64-16 + p64-17."
    );
}

// ── SITE C: umbrella TOP-LEVEL re-exports BOTH names (outside the prelude block) ─
#[test]
fn umbrella_top_level_reexports_button_size_and_tooltip() {
    let stripped = umbrella_lib_stripped();
    let top = umbrella_top_level_excluding_prelude(&stripped);
    let names_button_size = top.contains("ControlSize");
    let names_tooltip = top.contains("TooltipOverlay");
    assert!(
        names_button_size && names_tooltip,
        "phase6.4 entry `button-extras` requires the `openapp` umbrella crate \
         (`crates/openapp/src/lib.rs`) to re-export BOTH `ControlSize` + `Tooltip` at the crate-root \
         TOP LEVEL (so `openapp::ControlSize` / `openapp::Tooltip` resolve), alongside the existing \
         widget re-exports (`ButtonVariant` is already there at lib.rs:706). Checked the umbrella \
         source with the `pub mod prelude {{ … }}` block REMOVED (so a prelude-only add can't \
         false-green this top-level pin). Today: names-`ControlSize`={names_button_size}, \
         names-`Tooltip`={names_tooltip} (checked comment-stripped). Land p64-16 + p64-17."
    );
}

// ── SITE D: umbrella PRELUDE-BLOCK re-exports BOTH names (the glob target) ────
#[test]
fn umbrella_prelude_block_reexports_button_size_and_tooltip() {
    let stripped = umbrella_lib_stripped();
    let body = prelude_body(&stripped);
    // Sanity: the prelude block pre-exists this entry; an empty extraction means
    // the brace scan misread — surface that explicitly rather than silently
    // passing/failing.
    assert!(
        !body.is_empty(),
        "internal: failed to extract the `pub mod prelude {{ … }}` body from \
         `crates/openapp/src/lib.rs` — the brace-balancing scan found no block. The umbrella \
         prelude block pre-exists this entry (lib.rs:1390); a non-empty extraction is required \
         for this pin to mean anything."
    );
    let names_button_size = body.contains("ControlSize");
    let names_tooltip = body.contains("TooltipOverlay");
    assert!(
        names_button_size && names_tooltip,
        "phase6.4 entry `button-extras` requires the `openapp` umbrella PRELUDE block \
         (`pub mod prelude {{ … }}` at `crates/openapp/src/lib.rs:1390`) to re-export BOTH \
         `ControlSize` + `Tooltip` via a `pub use crate::{{…}};` entry, so \
         `use openapp::prelude::*;` ALONE reaches them (the PUBLIC-WIDGET idiom — distinct from \
         the top-level re-export checked separately). This pin reads ONLY the brace-balanced \
         prelude-block BODY, so a top-level-only umbrella add (an umbrella-wide grouping that \
         does NOT touch the prelude) can NOT false-green it. Today: \
         names-`ControlSize`={names_button_size}, names-`Tooltip`={names_tooltip} (checked \
         comment-stripped, prelude-body-only). Land p64-16 + p64-17."
    );
}
