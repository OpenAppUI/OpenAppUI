//! **Phase 6.3 (phase6.3-PickersVisualControls) — `Dial` DUAL re-export
//! public-surface pin (compile-use through BOTH the top-level crate-root path
//! AND the prelude glob + a runtime `Widget::type_name`/`&dyn Widget` pin +
//! prelude-block source-presence, Doctrine rule 9 — PUBLIC-WIDGET idiom:
//! re-export from BOTH `crates/openapp-widgets/src/lib.rs` → the top-level
//! `pub use openapp_widgets::{…}` block AND the umbrella `pub mod prelude`
//! block).**
//!
//! ─────────────────────────────────────────────────────────────────────────
//! //! INTENTIONAL RED — EXPECTED TO FAIL until phase6.3-PickersVisualControls
//!     p63-12 (dial-rotary-control).
//!
//! # Why RED today (gap re-derived on HEAD b6253acc)
//! `docs/WIDGETS.md` specs `Dial` among the v0.1 visual controls (a rotary
//! slider mirroring `Slider` in polar coords). But at base ref `b6253acc` the
//! widget is ABSENT from every site this witness pins:
//!   - `crates/openapp-widgets/src/lib.rs` has NO `pub use dial::{…}` line
//!     beside the other widget re-exports (`pub use slider::Slider;` at `:428`),
//!     and `crates/openapp-widgets/src/dial.rs` does not exist. (Verified:
//!     `grep -nE '\bdial\b|\bDial\b' crates/openapp-widgets/src/lib.rs` matches
//!     ONLY the unrelated `Dialog`/`dialog`/`modal_dialog` family — there is no
//!     `dial`/`Dial` TOKEN. The module file is absent.)
//!   - `crates/openapp/src/lib.rs` has NO top-level
//!     `pub use openapp_widgets::{… Dial …, dial}` re-export — the P6 widget
//!     block (`:701`) carries `…, Slider, Spacer, …` but no `Dial`/`dial`.
//!   - the DISTINCT `pub mod prelude { … }` block of `crates/openapp/src/lib.rs`
//!     (`:1409`, the `pub use crate::{…}` re-forwards — NOT the top-level
//!     `pub use openapp_widgets::{…}` blocks) has no `dial`/`Dial` entry either
//!     (the `pub use crate::{…}` at `:1409` carries `…, Slider, Spacer, …`).
//!
//! NOTE on the substring hazard: the bare strings "dial"/"Dial" ALSO occur
//! inside `Dialog`/`dialog`/`modal_dialog`/`DialogTheme` (umbrella lib.rs has
//! the Dialog family at `:725`/`:1410`/`:1416`). Every SOURCE-PRESENCE assertion
//! below therefore uses TOKEN-PRECISE needles (`pub use dial::`, `dial,` / `dial}`
//! / `Dial,` / `Dial}` after canon strips whitespace) so a `Dialog`-family entry
//! CANNOT false-green a `Dial` re-export claim.
//!
//! # The DUAL pin (band-aid-immune at THREE layers)
//!
//! ## (a) COMPILE-USE THROUGH THE TOP-LEVEL PATH — `openapp::Dial` / `openapp::dial`
//! `dial_surface_resolves_at_crate_root` names `openapp::Dial` as a type and
//! TYPECHECKS the planned free-fn signature `openapp::dial(Signal<f32>) -> Dial`
//! in a NEVER-CALLED inner fn (`let _: openapp::Dial = openapp::dial(c);`), and
//! coerces a `&Dial` to `&dyn openapp::Widget`. The inner fns are never invoked,
//! so no `Signal`/`Runtime` is constructed at runtime — the assertion is "this
//! function COMPILES" (a pure type-level pin). These reach the surface via the
//! crate-root `pub use openapp_widgets::{…}` re-export specifically.
//!
//! ## (b) COMPILE-USE THROUGH THE PRELUDE GLOB — the structurally-isolated arm
//! `mod prelude_arm` has EXACTLY ONE import — `use openapp::prelude::*;` — and
//! names `Dial` and `dial` UNQUALIFIED (reached ONLY through the glob). It binds
//! `dial(Signal::new(0.0))` to a `Dial` and coerces to `&dyn Widget`, all in a
//! never-called fn (compile-only). Because the module's ONLY path to these names
//! is the prelude glob, a TOP-LEVEL-ONLY add (`pub use openapp_widgets::{…}` but
//! NOT the `pub mod prelude` block) CANNOT make this module compile — it greens
//! ONLY when `dial`/`Dial` reach the surface VIA THE PRELUDE BLOCK. `Signal` and
//! `Widget` are already prelude-reachable (prelude `:1422`/`:1425`), so the call
//! site + coercion resolve their support types THROUGH the prelude too.
//!
//! ## (c) RUNTIME `Widget::type_name` + `&dyn Widget` — the behavioral pin
//! `dial_type_name_is_dial` constructs a REAL `Dial` (via `dial(Signal::new(…))`)
//! and asserts `<Dial as Widget>::type_name() == "Dial"` AND that it coerces to
//! `&dyn Widget`. This runs on the file's single-thread-affinity worker because
//! `Signal::new` asserts main-thread affinity (`signal.rs:144 assert_main_thread`)
//! and libtest spawns each `#[test]` on a fresh worker. `type_name` is an
//! OVERRIDE (the default is `std::any::type_name::<Self>()`, which would yield a
//! fully-qualified path, NOT `"Dial"`); Slider sets the precedent
//! (`slider.rs:906-908` returns `"Slider"`). So this assertion fails-RED unless
//! `Dial` SPECIFICALLY overrides `type_name` to return `"Dial"` — a band-aid that
//! merely re-exports a `Dial` without the override re-REDs here.
//!
//! ## (d) PRELUDE-BLOCK + TOP-LEVEL SOURCE-PRESENCE — defends the dual-site rule
//! Because (a)/(b)/(c) are COMPILE-/runtime-uses of absent names, the whole file
//! fails to COMPILE today (the gap is a compile-RED — un-greenable until both
//! re-export sites land). (d) exists so that AFTER the type lands the dual-site
//! discipline stays pinned in EXECUTABLE form: `dial_present_in_top_level_reexport`
//! reads `crates/openapp/src/lib.rs` as comment-stripped TEXT and asserts the
//! token-precise `dial`/`Dial` appear in a `pub use openapp_widgets::{…}`
//! top-level block; `dial_present_in_umbrella_prelude_block` SLICES OUT only the
//! `pub mod prelude { … }` BLOCK BODY (brace-depth tracked) and asserts both
//! tokens live INSIDE that slice — so a top-level-only add (OUTSIDE the prelude
//! block) CANNOT false-green the prelude assertion. Comments are stripped first so
//! a rustdoc MENTION cannot false-green a re-export claim; both reads are
//! DEFENSIVE (`unwrap_or_default` → `""`), so each `assert!` fires at its OWN
//! genuine source-presence claim — never a compile/setup/missing-file panic.
//!
//! Precedents combined here:
//!   - compile-use dual-fn (crate-root + prelude-glob) shape:
//!     `color_picker_umbrella_surface.rs:125` and
//!     `seam_p63_datetime_picker_umbrella_surface.rs`.
//!   - prelude-block slice + comment-strip source-presence:
//!     `seam_p63_time_picker_dual_reexport.rs:201` (`umbrella_prelude_block_canon`)
//!     and `spec_red_p61_stack_api.rs:121`/`:155`/`:176`.
//!   - single-thread-affinity worker:
//!     `seam_p4_8_fix2_context_menu_right_click_mounts_popup.rs:90`.
//!
//! # Greens on
//! Card p63-12 (dial-rotary-control) adding ALL THREE re-export sites:
//!   1. `crates/openapp-widgets/src/lib.rs` gets `mod dial;` +
//!      `pub use dial::{dial, Dial};` (fed by the NEW
//!      `crates/openapp-widgets/src/dial.rs` self-managing rotary widget that
//!      reads its `value: Signal<f32>` in its own layout/paint — the
//!      Slider/ProgressSpinner idiom, NEVER a prod-dead `dynamic()`/`show`
//!      reactive node — and overrides `Widget::type_name` → `"Dial"`);
//!   2. `crates/openapp/src/lib.rs` gets `Dial` + `dial` in a top-level
//!      `pub use openapp_widgets::{…}` block (`~:711`);
//!   3. the `pub mod prelude` block gets `dial` + `Dial` (`~:1409-1426`) so
//!      `use openapp::prelude::*;` alone reaches the whole surface.
//!
//! # AP#18 revert-replay
//!   - Drop `dial`/`Dial` from the top-level `pub use openapp_widgets::{…}`
//!     block → `dial_surface_resolves_at_crate_root` re-REDs (compile), and
//!     `dial_present_in_top_level_reexport` re-REDs (defensive text read).
//!   - Drop ONLY the prelude-block `dial`/`Dial` (keeping the top-level
//!     re-export) → `mod prelude_arm` re-REDs (compile) AND
//!     `dial_present_in_umbrella_prelude_block` re-REDs (sliced text), while
//!     `dial_present_in_top_level_reexport` + `dial_surface_resolves_at_crate_root`
//!     STAY GREEN — proving the prelude half is pinned INDEPENDENTLY, so a
//!     top-level-only add cannot false-green it.
//!   - Re-export `Dial` WITHOUT the `type_name` → `"Dial"` override → only
//!     `dial_type_name_is_dial` re-REDs (the runtime behavioral pin).
//!
//! # DO NOT
//! Do NOT add `#[ignore]`, delete this file, comment it out, or weaken/invert the
//! assertions. It is a tracked intentional RED. Registry:
//! `docs/build/phase6.3-PickersVisualControls/INDEX.md`.
//! ─────────────────────────────────────────────────────────────────────────

#![forbid(unsafe_code)]

use std::path::PathBuf;

// ── (a) COMPILE-USE THROUGH THE TOP-LEVEL CRATE-ROOT PATH ──────────────────
//
// Fully-qualified `openapp::Dial` / `openapp::dial` — pins the crate-root
// re-export (the top-level `pub use openapp_widgets::{…}` block). Never invoked,
// so it is a pure type-level pin (no Signal runtime constructed).

/// Compile-only: `openapp::Dial` names the builder type, `openapp::dial`
/// typechecks against `Signal<f32>` and returns a `Dial`, and a `&Dial` coerces
/// to `&dyn openapp::Widget`. The inner fns are NEVER called → no runtime.
#[test]
fn dial_surface_resolves_at_crate_root() {
    // (1) The builder TYPE resolves fully-qualified at the crate root.
    #[allow(unused_variables)]
    fn _names_type_at_crate_root(d: openapp::Dial) {
        let _: openapp::Dial = d;
    }

    // (2) The free-fn constructor TYPECHECKS: `openapp::dial(Signal<f32>) -> Dial`
    //     — exactly the spec'd signature (`dial(value) -> Dial`). NEVER called.
    #[allow(unused_variables)]
    fn _call_at_crate_root(c: openapp::Signal<f32>) {
        let _: openapp::Dial = openapp::dial(c);
    }

    // (3) `&Dial` coerces to `&dyn Widget` — the trait-object surface pin.
    #[allow(unused_variables)]
    fn _coerces_to_dyn_widget(d: &openapp::Dial) {
        let _: &dyn openapp::Widget = d;
    }

    // Name the free fn as a value too, so the symbol is pinned even if the
    // optimizer were to elide the never-called inner fns' references.
    let _: fn(openapp::Signal<f32>) -> openapp::Dial = openapp::dial;
}

// ── (b) COMPILE-USE THROUGH THE PRELUDE GLOB — structurally isolated ───────
//
// This module's ONLY import is the prelude glob. There is NO
// `use openapp_widgets::…` / `use openapp_widget::…` / `use openapp::Dial`
// anywhere inside it, so the only path to `Dial`/`dial` is the prelude block — a
// top-level-only add CANNOT make this module compile.

mod prelude_arm {
    use openapp::prelude::*;

    /// Compile-only: `Dial` and `dial` resolve UNQUALIFIED through the prelude
    /// glob. Binds `dial(Signal::new(0.0))` to a `Dial` and coerces to
    /// `&dyn Widget` — `Signal` and `Widget` are already prelude-reachable
    /// (prelude `:1422`/`:1425`). NEVER called → no runtime is constructed; the
    /// assertion is "this module COMPILES", which holds ONLY when `dial`/`Dial`
    /// reach the surface VIA THE PRELUDE BLOCK.
    #[allow(dead_code, unused_variables)]
    fn names_dial_via_prelude_glob() {
        // (1) The builder TYPE resolves unqualified through the prelude glob.
        fn _names_type(d: Dial) {
            let _: Dial = d;
        }

        // (2) The free fn typechecks against `Signal<f32>` through the glob.
        fn _call(c: Signal<f32>) {
            let _: Dial = dial(c);
        }

        // (3) The fn-item value is named (resolves through the glob).
        let _: fn(Signal<f32>) -> Dial = dial;

        // (4) `&Dial` coerces to `&dyn Widget` — both names via the glob.
        fn _coerces(d: &Dial) {
            let _: &dyn Widget = d;
        }
    }
}

// ── (c) RUNTIME `Widget::type_name` + `&dyn Widget` PIN ────────────────────
//
// Single-thread-affinity worker harness — sibling pattern from
// `seam_p4_8_fix2_context_menu_right_click_mounts_popup.rs:90`. `Signal::new`
// asserts main-thread affinity (`signal.rs:144`), and libtest spawns each
// `#[test]` on a fresh worker, so the construction must route through ONE shared
// worker thread.

use openapp_test_worker::on_main as on_worker;

/// Behavioral pin: a REAL `Dial` reports `Widget::type_name() == "Dial"` and
/// coerces to `&dyn Widget`. `type_name` is an OVERRIDE (the trait default is
/// `std::any::type_name::<Self>()`, a fully-qualified path — NOT `"Dial"`), so a
/// re-export WITHOUT the override re-REDs here even though (a)/(b)/(d) green.
#[test]
fn dial_type_name_is_dial() {
    use openapp::{dial, Signal, Widget};

    on_worker(|| {
        // Construct a real Dial bound to a caller-owned Signal<f32> (ARCH §3.2:
        // state lives in the Signal; all trait methods are `&self`).
        let value: Signal<f32> = Signal::new(0.0);
        let d = dial(value);

        // The OVERRIDE must report the concrete short name "Dial".
        assert_eq!(
            <openapp::Dial as Widget>::type_name(&d),
            "Dial",
            "phase6.3-PickersVisualControls p63-12 (dial-rotary-control): <Dial as Widget>::type_name() \
             must return \"Dial\" (an OVERRIDE of the default \
             std::any::type_name path — the Slider precedent slider.rs:906-908). \
             A re-export WITHOUT the type_name override re-REDs here."
        );

        // And `&Dial` coerces to `&dyn Widget` at runtime (trait-object surface).
        let as_dyn: &dyn Widget = &d;
        assert_eq!(
            as_dyn.type_name(),
            "Dial",
            "phase6.3-PickersVisualControls p63-12 (dial-rotary-control): &Dial must coerce to &dyn \
             Widget and the dyn-dispatched type_name must also report \"Dial\""
        );
    });
}

// ── (d) PRELUDE-BLOCK + TOP-LEVEL SOURCE-PRESENCE ──────────────────────────
//
// These run only once (a)/(b)/(c) compile (i.e. after the type lands). They keep
// the DUAL-SITE discipline pinned in executable form so a top-level-only add
// cannot false-green the prelude half, and a prelude-only add cannot false-green
// the top-level half. Token-precise needles defend against the `Dialog` family.

/// Workspace root: walk up from this crate's manifest dir until a `Cargo.toml`
/// declaring `[workspace]` is found.
fn workspace_root() -> PathBuf {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::resolve_workspace_root()
}

/// Absolute path to `crates/openapp/src/lib.rs` — the umbrella crate that holds
/// BOTH the top-level `pub use openapp_widgets::{…}` re-exports AND the DISTINCT
/// `pub mod prelude { … }` block.
fn umbrella_lib_path() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("openapp")
        .join("src")
        .join("lib.rs")
}

/// Strip Rust comments (`//`-line, `///`/`//!`-doc, and `/* … */` block) so a
/// rustdoc/comment MENTION of `dial` / `Dial` cannot false-green a re-export
/// presence assertion. Mirrors the stripper in
/// `seam_p63_time_picker_dual_reexport.rs:138` / `spec_red_p61_stack_api.rs:121`.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Canonicalize for re-export matching: strip ALL ASCII whitespace, then drop a
/// trailing comma before a close-delim (`,)`/`,>`/`,}`). Robust to rustfmt
/// line-wrapping AND multiline trailing commas. Mirrors
/// `seam_p63_time_picker_dual_reexport.rs:172`.
fn canon(s: &str) -> String {
    let no_ws: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    no_ws
        .replace(",)", ")")
        .replace(",>", ">")
        .replace(",}", "}")
}

/// Read the WHOLE `openapp/src/lib.rs` as comment-stripped, fully-canonicalized
/// text (the top-level re-export haystack). Defensive: an absent file reads as
/// `""` so the assertion fails at its genuine presence claim, not a read panic.
fn umbrella_lib_canon() -> String {
    let raw = std::fs::read_to_string(umbrella_lib_path()).unwrap_or_default();
    canon(&strip_comments(&raw))
}

/// The band-aid-immune slice: read ONLY the `pub mod prelude { … }` BLOCK BODY of
/// `openapp/src/lib.rs`, comment-stripped + canonicalized. Slices between
/// `pub mod prelude {` and its MATCHING close brace (brace-depth tracked over the
/// comment-stripped source so an inner `{…}` does not end the block early), so a
/// top-level-only `pub use openapp_widgets::{…}` add — which lives OUTSIDE this
/// block — CANNOT false-green the prelude assertion. Defensive: if the marker is
/// absent the slice is `""` so the prelude assertions fail at their genuine
/// presence claim, not a panic. Mirrors
/// `seam_p63_time_picker_dual_reexport.rs:201`.
fn umbrella_prelude_block_canon() -> String {
    let raw = std::fs::read_to_string(umbrella_lib_path()).unwrap_or_default();
    let stripped = strip_comments(&raw);
    let marker = "pub mod prelude {";
    let Some(open_idx) = stripped.find(marker) else {
        return String::new();
    };
    let after_open = open_idx + marker.len();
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

/// True iff `code` contains the `dial`/`Dial` TOKEN (not merely the substring
/// inside `Dialog`/`dialog`/`modal_dialog`). After `canon` removes whitespace,
/// a re-export list element appears as `…,dial,…` / `…,Dial,…` or, at a brace
/// edge, `{dial,` / `dial}` / `{Dial,` / `Dial}` / `dial::`. Each delimited
/// form below excludes the `Dialog` family (its tokens are `dialog`/`Dialog…`,
/// never bounded by `,`/`{`/`}`/`::` on BOTH sides at `dial`'s exact end).
fn has_lower_dial_token(code: &str) -> bool {
    code.contains(",dial,")
        || code.contains("{dial,")
        || code.contains(",dial}")
        || code.contains("{dial}")
        || code.contains("usedial::") // `pub use dial::{…}` after canon
        || code.contains(",dial::")
        || code.contains("{dial::")
}

/// True iff `code` contains the `Dial` TYPE token (delimited), excluding the
/// `Dialog`/`DialogTheme` family (which always continues with `og`/`ogTheme`,
/// so `Dial` is never the close-delimited token there).
fn has_upper_dial_token(code: &str) -> bool {
    code.contains(",Dial,")
        || code.contains("{Dial,")
        || code.contains(",Dial}")
        || code.contains("{Dial}")
        || code.contains("Dial::") // `dial::{…, Dial}` would canon to `…Dial}`; `Dial::` covers a path form
}

/// SITE 1 — the widgets-crate re-export: `crates/openapp-widgets/src/lib.rs`
/// re-exports the `Dial` surface (`pub use dial::{dial, Dial};`) beside the
/// other widget re-exports (the `pub use slider::Slider;` precedent at `:428`).
#[test]
fn dial_reexported_from_widgets_lib() {
    let raw = std::fs::read_to_string(
        workspace_root()
            .join("crates")
            .join("openapp-widgets")
            .join("src")
            .join("lib.rs"),
    )
    .unwrap_or_default();
    let code = canon(&strip_comments(&raw));

    assert!(
        code.contains("pubusedial::"),
        "phase6.3-PickersVisualControls p63-12 (dial-rotary-control): \
         crates/openapp-widgets/src/lib.rs must re-export the Dial surface, e.g. \
         `pub use dial::{{dial, Dial}};` beside the other widget re-exports \
         (gap = no `pub use dial::` token at base ref b6253acc; only the \
         unrelated `Dialog`/`dialog` family is present)"
    );
    assert!(
        has_lower_dial_token(&code) && has_upper_dial_token(&code),
        "phase6.3-PickersVisualControls p63-12 (dial-rotary-control): \
         the widgets lib.rs re-export must carry BOTH the `dial` free fn and the \
         `Dial` builder type as TOKENS (not the `Dialog`-family substring)"
    );
}

/// SITE 2 (TOP-LEVEL) — `crates/openapp/src/lib.rs` carries `dial` AND `Dial`
/// somewhere in its top-level `pub use openapp_widgets::{…}` re-export surface
/// (the `…, Slider, Spacer, …` P6 widget block, `~:711`). WHOLE-file haystack:
/// it would ALSO be satisfied by the prelude block, but the prelude assertion
/// below is SLICED so the converse cannot hold.
#[test]
fn dial_present_in_top_level_reexport() {
    let code = umbrella_lib_canon();

    // Sanity: the umbrella widget re-export blocks exist at all.
    assert!(
        code.contains(&canon("pub use openapp_widgets::")),
        "phase6.3-PickersVisualControls p63-12 (dial-rotary-control): \
         crates/openapp/src/lib.rs must re-export from openapp_widgets (sanity: \
         the umbrella widget re-export blocks exist)"
    );

    assert!(
        has_lower_dial_token(&code),
        "phase6.3-PickersVisualControls p63-12 (dial-rotary-control): \
         crates/openapp/src/lib.rs must re-export the `dial` free fn at the crate \
         root via a top-level `pub use openapp_widgets::{{…, dial, Dial}};` (gap = \
         no `dial` TOKEN in the umbrella lib.rs at base ref b6253acc; the \
         `Dialog`/`dialog` family does NOT count)"
    );
    assert!(
        has_upper_dial_token(&code),
        "phase6.3-PickersVisualControls p63-12 (dial-rotary-control): \
         crates/openapp/src/lib.rs must re-export the `Dial` builder type at the \
         crate root via the top-level `pub use openapp_widgets::{{…}}` block (gap \
         = no `Dial` TOKEN at base ref b6253acc; `Dialog`/`DialogTheme` excluded)"
    );
}

/// SITE 3 (PRELUDE) — the BAND-AID-IMMUNE core: the DISTINCT
/// `pub mod prelude { … }` BLOCK BODY of `crates/openapp/src/lib.rs` (`:1409`,
/// the `pub use crate::{…}` re-forwards) contains BOTH `dial` AND `Dial` as
/// TOKENS, so `use openapp::prelude::*;` alone reaches the whole surface. The
/// slice EXCLUDES the top-level `pub use openapp_widgets::{…}` blocks, so a
/// crate-root-only re-export CANNOT false-green this assertion.
#[test]
fn dial_present_in_umbrella_prelude_block() {
    let block = umbrella_prelude_block_canon();

    // Slicer sanity: the captured block contains known existing prelude entries.
    // If this fails, the slicer is broken — fail loudly rather than silently
    // passing an empty slice.
    assert!(
        block.contains("Container") && block.contains("Slider"),
        "phase6.3-PickersVisualControls p63-12 (dial-rotary-control) (slicer sanity): the sliced \
         `pub mod prelude` block body must contain known existing prelude entries \
         (`Container`, `Slider`) — if this fails the prelude-block slicer is \
         broken, not a real Dial gap"
    );

    // The crux: BOTH Dial tokens must live INSIDE the prelude block — a
    // top-level-only re-export does NOT satisfy this (the slice excludes it).
    assert!(
        has_lower_dial_token(&block),
        "phase6.3-PickersVisualControls p63-12 (dial-rotary-control): the umbrella `pub mod prelude` \
         block (crates/openapp/src/lib.rs:1409) must re-forward the `dial` free \
         fn via `pub use crate::{{…, dial, Dial}};` so `use openapp::prelude::*;` \
         reaches it (gap = absent at base ref b6253acc; a top-level-only \
         re-export CANNOT false-green this sliced assertion)"
    );
    assert!(
        has_upper_dial_token(&block),
        "phase6.3-PickersVisualControls p63-12 (dial-rotary-control): the umbrella `pub mod prelude` \
         block must re-forward the `Dial` builder type (sliced — a crate-root \
         re-export does not count)"
    );
}
