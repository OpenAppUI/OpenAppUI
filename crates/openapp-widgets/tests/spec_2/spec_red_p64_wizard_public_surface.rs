//! INTENTIONAL RED (greenfield, source-presence) — Phase 6.4 ProApp Structural,
//! entry **wizard** (the documented-but-unbuilt multi-step `Wizard` widget +
//! `WizardPage` + the `wizard(current_step)` constructor, and its 4-site public
//! surface).
//!
//! **EXPECTED TO FAIL until phase6.4-ProAppStructural p64-08 (entry-id
//! `wizard`, the public-surface step of `p64-08-wizard-chrome-validation`) lands
//! the `Wizard` widget in NEW `crates/openapp-widgets/src/wizard.rs` (the
//! `pub struct Wizard` + `pub struct WizardPage` + the
//! `wizard(current_step: Signal<usize>)` free constructor) AND the 4
//! public-surface re-export edits: the widgets `pub mod wizard;` + crate-root
//! `pub use wizard::{wizard, Wizard, WizardPage};`, the umbrella `openapp`
//! top-level re-export, and the umbrella `pub mod prelude` entry.**
//!
//! # Gap (file:line — re-derived on the current tree @ origin/main b6253acc)
//!
//! `docs/WIDGETS.md:2449` (§A.1.5 "Wizards & Page-Switchers") + `:2453` spec the
//! multi-step flow as the v0.1 ship — "`Wizard` widget + `WizardPage` trait.
//! Validation hooks per page; Next disabled until page valid" — and
//! `docs/WIDGETS.md:2530` lists `Wizard` among the **+16 Qt-parity v0.1 widgets**.
//! But at this base ref the widget is ABSENT end-to-end:
//!   - `crates/openapp-widgets/src/wizard.rs` DOES NOT EXIST (the sibling
//!     structural containers are `stack.rs` / `form_dialog.rs` / `split_view.rs`;
//!     there is no `wizard.rs`);
//!   - no `pub struct Wizard` / `pub struct WizardPage` / `pub fn wizard`
//!     anywhere under `crates/openapp-widgets/src/`
//!     (`grep -rn 'Wizard\|\bwizard\b' crates/openapp-widgets/src/
//!     crates/openapp/src/` is EMPTY — verified greenfield);
//!   - `crates/openapp-widgets/src/lib.rs` declares no `wizard` module /
//!     `wizard` free-fn / `Wizard`+`WizardPage` re-export. The closest sibling
//!     export shapes are `pub use stack::{stack, Stack};` (lib.rs:335) and
//!     `pub use table_view::{table_view, TableView};` (lib.rs:465);
//!   - the `openapp` umbrella crate re-exports it NOWHERE — neither at the
//!     crate-root top-level `pub use` blocks NOR in the `pub mod prelude { … }`
//!     block (`crates/openapp/src/lib.rs:1390`).
//! All citations re-derived comment-stripped (AP#15 idiom — a rustdoc MENTION of
//! `wizard` / `Wizard` / `WizardPage` must NOT false-green a source-presence
//! guard).
//!
//! # Why this is RED (not a band-aid-able compile/setup error)
//!
//! SOURCE-PRESENCE guard — the established house shape for a greenfield
//! public-widget surface with no symbol to link against yet (direct precedents
//! in THIS crate: `tests/spec_red_p64_column_view_public_surface.rs`,
//! `tests/spec_red_p61_icon_widget_surface.rs`, `tests/spec_red_p61_stack_api.rs`,
//! `tests/spec_red_p5_4_splitter_api.rs`). Referencing `Wizard` /
//! `openapp::prelude::wizard` in test code today would be an E0432/E0433
//! *compile* error — a setup failure, NOT a right-reason runtime RED. So this
//! guard reads the three target source files as TEXT via `std::fs`, STRIPS
//! comments + block comments (so a rustdoc occurrence of `wizard` / `Wizard` /
//! `WizardPage` cannot false-green), NORMALIZES whitespace (robust to rustfmt
//! wrapping), and asserts the EXACT spec'd public symbols are present at each of
//! the 4 re-export sites. A missing target file reads as `""` (NOT
//! `.expect()`-ed) so every failure lands at its OWN genuine source-presence
//! claim, never a panic/missing-file setup error. The file references only
//! `std::fs` + `env!("CARGO_MANIFEST_DIR")`, so it COMPILES today and FAILS today.
//!
//! ## Why BOTH umbrella sites are pinned SEPARATELY (the false-green this kills)
//!
//! The `openapp` umbrella has TWO DISTINCT re-export surfaces: the crate-root
//! top-level `pub use …` blocks (so `use openapp::{Wizard, WizardPage, wizard};`
//! resolves), and the SEPARATE `pub mod prelude { … }` block (the
//! `use openapp::prelude::{Wizard, WizardPage, wizard};` / `use
//! openapp::prelude::*;` target, `crates/openapp/src/lib.rs:1390`) — see the
//! PUBLIC-WIDGET idiom in `docs/build/WORKFLOW_PLANNING_GUIDE.md`. A
//! top-level-only add would let `openapp::Wizard` resolve while
//! `use openapp::prelude::{Wizard, ...};` STILL would not reach it. To stop a
//! top-level-only umbrella add from false-greening the prelude pin, this witness
//! EXTRACTS the `pub mod prelude { … }` block BODY by brace-balancing (the body
//! contains nested `pub use crate::{ … }` groups, so a naive first-`}` scan is
//! wrong) and asserts `wizard` + `Wizard` + `WizardPage` appear INSIDE THE
//! PRELUDE BODY, AND (separately) that they appear in the umbrella source OUTSIDE
//! that block (the top-level re-export). Greening requires BOTH — exactly the
//! two name-resolution facts the entry must satisfy:
//!   (1) `use openapp::{Wizard, WizardPage, wizard};` resolves (top-level), and
//!   (2) `use openapp::prelude::{Wizard, WizardPage, wizard};` resolves (the
//!       DISTINCT prelude block).
//!
//! The genuine BEHAVIORAL observable (a `Next` click while the active
//! `WizardPage`'s validator returns `true` writes `current_step.set(n+1)` so the
//! next paint places page `n+1` at the content rect and emits its `DrawParagraph`
//! ops where page `n`'s were — the widget reads its own `current_step` Signal in
//! `structural_placement`, registering the `(wizard, current_step,
//! LayoutAffecting)` reactive edge, and selects the active page purely in layout;
//! SELF-MANAGING, no `dynamic`/`show`/`for_each` reactive-swap node per the
//! REACTIVE-SWAP P0 doctrine) is authored by the EXECUTION maker once the symbols
//! exist — see the card. This witness guards the public SHAPE so the 4-site
//! surface can't drift or be partially landed.
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! Entry **wizard**'s `p64-08-wizard-chrome-validation` card greens this by
//! landing:
//!   - NEW `crates/openapp-widgets/src/wizard.rs` with
//!     `pub fn wizard(current_step: Signal<usize>) -> Wizard` (the free
//!     constructor, mirroring `pub fn stack()` / `pub fn table_view(...)`),
//!     `pub struct Wizard` (the self-managing renderable holding the pages + the
//!     Back/Next/Finish chrome Buttons + the `Signal<usize>` current step), and
//!     `pub struct WizardPage` (content `Box<dyn Widget>` + title + an optional
//!     validity flag);
//!   - `crates/openapp-widgets/src/lib.rs`: `pub mod wizard;` + the crate-root
//!     `pub use wizard::{wizard, Wizard, WizardPage};`;
//!   - `crates/openapp/src/lib.rs`: the umbrella top-level re-export of `wizard`
//!     + `Wizard` + `WizardPage`, AND the matching `pub use crate::{…}` entry
//!     INSIDE the `pub mod prelude { … }` block.
//! Reverting ANY of the 4 re-export edits (or the module) re-REDs the
//! corresponding assertion below.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `main`; RED by design, flips GREEN ONLY
//! when entry `wizard`'s chrome-validation card lands the real wiring (read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the point").
//!
//! # Registry
//!
//! `docs/build/phase6.4-ProAppStructural/INDEX.md` (RED-test registry; entry
//! `wizard`). Sibling shapes: `tests/spec_red_p64_column_view_public_surface.rs`,
//! `tests/spec_red_p61_stack_api.rs`.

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

/// Strip Rust line + block comments so a doc-comment occurrence of `wizard` /
/// `Wizard` / `WizardPage` can NOT false-green a source-presence guard (AP#15
/// idiom).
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

// ── SITE 1: openapp-widgets crate-root `pub mod wizard;` ─────────────────────
#[test]
fn widgets_lib_declares_wizard_module() {
    let src = widgets_lib_code();
    assert!(
        src.contains("pub mod wizard") || src.contains("mod wizard"),
        "phase6.4 entry `wizard` requires `crates/openapp-widgets/src/lib.rs` to declare the \
         `wizard` module (`mod wizard;` or `pub mod wizard;`), homing the NEW `src/wizard.rs`. \
         No `wizard` module declaration found today (checked comment-stripped). Land entry \
         `wizard`'s chrome-validation card. Gap: docs/WIDGETS.md:2449."
    );
}

// ── SITE 1: openapp-widgets crate-root re-export of `wizard` + `Wizard` + `WizardPage`
#[test]
fn widgets_lib_reexports_wizard_free_fn_and_types() {
    let src = widgets_lib_code();
    let reexports_module = src.contains("pub use wizard::");
    let names_free_fn = src.contains("wizard");
    let names_type = src.contains("Wizard");
    let names_page_type = src.contains("WizardPage");
    assert!(
        reexports_module && names_free_fn && names_type && names_page_type,
        "phase6.4 entry `wizard` requires `crates/openapp-widgets/src/lib.rs` to \
         `pub use wizard::{{wizard, Wizard, WizardPage}};` at the crate root, mirroring \
         `pub use stack::{{stack, Stack}};` (lib.rs:335) / `pub use table_view::{{table_view, \
         TableView}};` (lib.rs:465). Today: pub-use-wizard-module={reexports_module}, \
         names-`wizard`={names_free_fn}, names-`Wizard`={names_type}, \
         names-`WizardPage`={names_page_type} (checked comment-stripped). Land the \
         chrome-validation card."
    );
}

// ── SITE 2: the NEW `src/wizard.rs` actually defines the public symbols ───────
#[test]
fn wizard_module_defines_public_widget_surface() {
    let src = normalize_ws(&strip_comments(&read_rel("src/wizard.rs")));
    let has_struct = src.contains("pub struct Wizard");
    let has_page_struct = src.contains("pub struct WizardPage");
    let has_free_fn = src.contains("pub fn wizard");
    assert!(
        has_struct && has_page_struct && has_free_fn,
        "phase6.4 entry `wizard` requires NEW `crates/openapp-widgets/src/wizard.rs` to define \
         `pub struct Wizard` (the self-managing renderable holding the pages + the Back/Next/\
         Finish chrome Buttons + the `Signal<usize>` current step), `pub struct WizardPage` (a \
         page = its content `Box<dyn Widget>` + a title + an optional validity flag), AND the \
         `pub fn wizard(current_step: Signal<usize>) -> Wizard` free constructor (mirroring \
         `pub fn stack()` / `pub fn table_view(...)`). Today: pub-struct-Wizard={has_struct}, \
         pub-struct-WizardPage={has_page_struct}, pub-fn-wizard={has_free_fn} (checked \
         comment-stripped). Land the chrome-validation card. \
         Gap: docs/WIDGETS.md:2453 (`Wizard` widget + `WizardPage`)."
    );
}

// ── SITE 3: umbrella TOP-LEVEL re-export (outside the prelude block) ─────────
// Pins fact (1): `use openapp::{Wizard, WizardPage, wizard};` resolves.
#[test]
fn umbrella_top_level_reexports_wizard_and_types() {
    let stripped = umbrella_lib_stripped();
    let top = umbrella_top_level_excluding_prelude(&stripped);
    let names_free_fn = top.contains("wizard");
    let names_type = top.contains("Wizard");
    let names_page_type = top.contains("WizardPage");
    assert!(
        names_free_fn && names_type && names_page_type,
        "phase6.4 entry `wizard` requires the `openapp` umbrella crate \
         (`crates/openapp/src/lib.rs`) to re-export `wizard` + `Wizard` + `WizardPage` at the \
         crate-root TOP LEVEL (so `use openapp::{{Wizard, WizardPage, wizard}};` resolves), \
         alongside the other widget re-exports. Checked the umbrella source with the \
         `pub mod prelude {{ … }}` block REMOVED (so a prelude-only add can't false-green this \
         top-level pin). Today: names-`wizard`={names_free_fn}, names-`Wizard`={names_type}, \
         names-`WizardPage`={names_page_type} (checked comment-stripped). Land the \
         chrome-validation card."
    );
}

// ── SITE 4: umbrella PRELUDE-BLOCK re-export (the `use openapp::prelude::*;` glob)
// Pins fact (2): `use openapp::prelude::{Wizard, WizardPage, wizard};` resolves.
#[test]
fn umbrella_prelude_block_reexports_wizard_and_types() {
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
    let names_free_fn = body.contains("wizard");
    let names_type = body.contains("Wizard");
    let names_page_type = body.contains("WizardPage");
    assert!(
        names_free_fn && names_type && names_page_type,
        "phase6.4 entry `wizard` requires the `openapp` umbrella PRELUDE block \
         (`pub mod prelude {{ … }}` at `crates/openapp/src/lib.rs:1390`) to re-export `wizard` + \
         `Wizard` + `WizardPage` via a `pub use crate::{{…}};` entry, so \
         `use openapp::prelude::{{Wizard, WizardPage, wizard}};` (and `use openapp::prelude::*;`) \
         ALONE reach them (the PUBLIC-WIDGET idiom — distinct from the top-level re-export \
         checked separately). This pin reads ONLY the brace-balanced prelude-block BODY, so a \
         top-level-only umbrella add can NOT false-green it. Today: names-`wizard`={names_free_fn}, \
         names-`Wizard`={names_type}, names-`WizardPage`={names_page_type} (checked \
         comment-stripped, prelude-body-only). Land the chrome-validation card."
    );
}
