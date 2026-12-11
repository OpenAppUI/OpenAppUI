//! ╔══════════════════════════════════════════════════════════════════════╗
//! ║  INTENTIONAL RED — phase6.4-ProAppStructural p64-10 (splash-screen)    ║
//! ╠══════════════════════════════════════════════════════════════════════╣
//! ║  EXPECTED TO FAIL until phase6.4-ProAppStructural p64-10             ║
//! ║  lands the `splash_screen` / `SplashScreen` / `SplashHandle` public    ║
//! ║  surface and folds it into BOTH the umbrella crate-root                ║
//! ║  `pub use openapp_widgets::{…}` block AND the `pub mod prelude { … }`   ║
//! ║  block of `crates/openapp/src/lib.rs`.                                  ║
//! ║                                                                         ║
//! ║  DO NOT delete this file. DO NOT add `#[ignore]`. DO NOT weaken or      ║
//! ║  invert its assertions. It is an un-`#[ignore]`'d, falsifiable          ║
//! ║  acceptance gate that flips GREEN only when the real production wiring  ║
//! ║  lands (AP#18 revert-replay: removing the widgets re-export, the        ║
//! ║  crate-root re-export, OR the prelude entry re-REDs the corresponding   ║
//! ║  path below).                                                           ║
//! ║                                                                         ║
//! ║  Registry: docs/build/phase6.4-ProAppStructural/INDEX.md (entry        ║
//! ║  `splash-screen`; the reconcile phase canonicalizes the final card-id).║
//! ╚══════════════════════════════════════════════════════════════════════╝
//!
//! # What this witness pins (band-aid-immune; AP#15 — BOTH SITES)
//!
//! The Pro-app SplashScreen is a NEW public widget/window helper. Per the
//! PUBLIC-WIDGET idiom + Doctrine rule 9 ("reachability is BOTH crates"), a
//! new widget's user surface must be re-exported from BOTH of these DISTINCT
//! sites in `crates/openapp/src/lib.rs`:
//!
//!   (1) the umbrella crate-root re-export — a top-level
//!       `pub use openapp_widgets::{ … splash_screen, SplashScreen,
//!       SplashHandle … };` line (so `openapp::SplashScreen` resolves);
//!   (2) the `pub mod prelude { … }` block (~`crates/openapp/src/lib.rs:1390`)
//!       — a DISTINCT block from the top-level `pub use` blocks (so
//!       `use openapp::prelude::*;` reaches the splash surface unqualified).
//!
//! and from the widgets crate root:
//!
//!   (3) `crates/openapp-widgets/src/lib.rs` re-exports the splash surface
//!       from its (NEW) `splash` module.
//!
//! ## Why this is SOURCE-PRESENCE (and that is the honest form here)
//!
//! The splash types do NOT EXIST yet — `SplashScreen` / `SplashHandle` /
//! `splash_screen` are absent from every crate's `src/` (verified at
//! authoring: `grep -rn 'splash_screen\|SplashScreen\|SplashHandle'
//! crates/*/src` is empty). A compile-level reachability witness
//! (`use openapp::prelude::*; let _ = splash_screen;`) would fail with
//! E0432/E0433 — a *compile* error, which is a legitimate RED but cannot be a
//! *runnable* test that pins the BOTH-SITES observable per-site (a single
//! missing path explodes the whole crate's `--tests` build, so it cannot
//! distinguish "crate-root missing" from "prelude missing"). The AP#15
//! RED-witness idiom for a documented-but-absent API is therefore a
//! SOURCE-PRESENCE guard: read the production `lib.rs` files, comment-strip
//! them, and assert each planned symbol is present at its REQUIRED site. This
//! is the precedent set by `spec_red_arch-s3-interaction-primitives.rs`, the
//! a11y / §5 spec_red guards, and the sibling
//! `dock_public_surface_both_sites.rs`. NOTE: this is a SOURCE-PRESENCE
//! witness.
//!
//! A compile-reachability ARM is also included below (`_names`) as a
//! belt-and-suspenders proof: it names `openapp::SplashScreen` and reaches
//! `splash_screen` through `use openapp::prelude::*;`, so it fails to compile
//! until the symbols exist at BOTH sites. It is
//! `#[cfg(splash_compile_reachability)]`-gated OFF by default — DELIBERATELY,
//! so a compile error does NOT explode the whole `--tests` build and blind the
//! three runnable source-presence arms (the per-site discrimination — M1/M2/M3
//! — is what makes this band-aid-immune; a build explosion would collapse all
//! three into one undiscriminated failure). The default `cargo test` build
//! therefore compiles, and the source-presence arms RUN RED — that is the
//! is_red=true observable. The compile arm is the end-to-end backstop, GREEN
//! once the surface lands and the witness is run with
//! `RUSTFLAGS="--cfg splash_compile_reachability"`.
//!
//! ## Why BOTH SITES — the false-green this forecloses (Doctrine rule 9)
//!
//! The crux of the BOTH-SITES idiom is that the prelude block is a SEPARATE
//! `pub mod prelude { … }` body, so a maker who adds ONLY the crate-root
//! `pub use openapp_widgets::{ … SplashScreen … }` line (the easy half) would
//! make `openapp::SplashScreen` resolve while leaving `use openapp::prelude::
//! *;` DEAD for the splash surface. To make that false-green impossible, this
//! witness EXTRACTS the `pub mod prelude { … }` block body (the matched-brace
//! span starting at the `pub mod prelude {` line) and asserts the splash
//! symbols appear INSIDE that extracted block — NOT merely somewhere in the
//! file. A crate-root-only add lands the symbols OUTSIDE the prelude span, so
//! the prelude assertion stays RED. Symmetrically the crate-root assertion
//! reads the file with the prelude block body REMOVED, so a prelude-only add
//! cannot satisfy the crate-root assertion. The two halves are mutually
//! exclusive source regions — neither can be greened by an add to the other.
//!
//! # RED STATE (verified by `cargo test -p openapp --test
//! #  spec_red_p64_splash_screen_public_surface` on `main` at authoring)
//!
//! Every splash symbol is absent from `crates/openapp/src/lib.rs` (both the
//! crate-root re-exports and the prelude block) and from
//! `crates/openapp-widgets/src/lib.rs`. So all three source-presence
//! assertions fail at runtime. (The `_names` compile-reachability arm is
//! cfg-gated OFF by default precisely so the crate still compiles and those
//! three arms RUN their RED rather than the whole `--tests` build exploding on
//! the absent symbols.) The absence IS the splash-screen public-surface gap.
//!
//! # is_red = true
//!
//! A genuine downstream assertion: each `assert!` fails at runtime because the
//! planned production symbol is not present at its required site. It greens
//! ONLY when the splash-screen card lands the re-exports at BOTH sites + the
//! widgets crate root.
//!
//! # The mutations that flip GREEN → RED (greenability + AP#18 revert-replay)
//!
//!   M1: remove the splash entries from the crate-root `pub use
//!       openapp_widgets::{ … }` block in `crates/openapp/src/lib.rs`
//!       → `crate_root_reexports_splash_surface` RED (and `openapp::
//!       SplashScreen` would no longer resolve in app code).
//!   M2: remove the splash entries from the `pub mod prelude { … }` block
//!       → `prelude_block_reexports_splash_surface` RED (and
//!       `use openapp::prelude::*;` would no longer reach the splash surface).
//!   M3: remove the splash re-export from `crates/openapp-widgets/src/lib.rs`
//!       → `widgets_crate_root_reexports_splash_surface` RED (the umbrella
//!       has nothing to re-export).
//!
//! # Production mechanism it greens on (planned wiring)
//!
//!   splash-screen card: a NEW `splash` module in `crates/openapp-widgets/
//!   src/splash.rs` defines `SplashScreen` (the chromeless borderless splash
//!   window builder — `.size` / `.position` / `.centered_in` / `.transparent`
//!   / `.always_on_top`), `SplashHandle` (the dismissable handle returned by
//!   `SplashScreen::show() -> Result<SplashHandle, PlatformError>`), plus the
//!   `splash_screen(content: impl Widget + 'static) -> SplashScreen` free-fn
//!   builder (PUBLIC-WIDGET idiom: consuming → Self builder). `SplashScreen::
//!   show()` builds `WindowConfig::default().chrome(WindowChrome::None)
//!   .always_on_top(true).size(..).position(..)` then `WindowHandle::open(
//!   config)` (DevTools precedent inner/window.rs:817-824); chromelessness
//!   comes from the EXISTING wiring `WindowChrome::None ->
//!   effective_decorations()=false (window.rs:329) -> with_decorations(false)
//!   /with_transparent/with_position/with_window_level(AlwaysOnTop)
//!   (app.rs:727-785)`. The content body routes via the EXISTING per-window
//!   body factory keyed on the opened `WindowId` (`window_created`
//!   app.rs:2322-2342) — a STATIC body, NOT a `dynamic()`/`show` reactive
//!   swap node (REACTIVE-SWAP P0-safe; see MEMORY react-gap P0).
//!   `SplashHandle::dismiss(self)` calls `WindowHandle::close()`.
//!   `crates/openapp-widgets/src/lib.rs` re-exports the splash surface; the
//!   umbrella folds it into BOTH the crate-root `pub use openapp_widgets::
//!   { … }` block (lib.rs:724) AND the `pub mod prelude { … }` block
//!   (lib.rs:1390) per Doctrine rule 9. This witness pins only the
//!   public-surface half; the behavioral witness (drained `WindowConfig`
//!   chromeless/always-on-top/positioned via `drain_deferred_queue_for_test_
//!   support` + close-queue entry on dismiss via `drain_close_queue_for_test_
//!   support`) is a sibling target.

#![forbid(unsafe_code)]
// `splash_compile_reachability` is a DELIBERATE custom `--cfg` flag (see the
// `names_resolve_at_both_sites` arm below) — not a Cargo feature, since adding
// one would require a forbidden production `Cargo.toml` edit. Tell check-cfg
// it is expected so the default build is warning-clean.
#![allow(unexpected_cfgs)]

use std::path::PathBuf;

/// The three splash public-surface symbols this entry introduces. Each must be
/// re-exported at the umbrella crate root (so `openapp::SplashScreen`
/// resolves) AND folded into the `pub mod prelude` block (so `use openapp::
/// prelude::*;` reaches it) — Doctrine rule 9 ("reachability is BOTH crates").
const SPLASH_SYMBOLS: &[&str] = &[
    "splash_screen", // free-fn builder
    "SplashScreen",  // the chromeless splash-window builder
    "SplashHandle",  // the dismissable handle returned by `show()`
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

/// `true` iff `haystack` contains `needle` as a WHOLE word (so `SplashScreen`
/// does not match inside `SplashScreenBuilder`, and `splash_screen` does not
/// match inside `splash_screen_internal`). Word chars = `[A-Za-z0-9_]`.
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
// SITE (1) — crate-root re-export: `openapp::SplashScreen` resolves.
//
// Reads `crates/openapp/src/lib.rs` with the `pub mod prelude { … }` body
// REMOVED, comment-stripped, so a prelude-only add cannot satisfy this and a
// comment mention cannot false-green it. Each splash symbol must appear in a
// crate-root `pub use openapp_widgets::{ … }` (or `pub use openapp_widgets::
// X`) re-export.
// ───────────────────────────────────────────────────────────────────────
#[test]
fn crate_root_reexports_splash_surface() {
    let lib = crate_src_lib("openapp");
    let src =
        std::fs::read_to_string(&lib).unwrap_or_else(|e| panic!("read {}: {e}", lib.display()));
    let (_prelude_body, outside_prelude) = split_prelude_block(&src);
    let code = strip_comments(&outside_prelude);

    // The crate-root re-export must flow from `openapp_widgets` (the widgets
    // crate is where the splash-screen card defines the surface).
    assert!(
        code.contains("openapp_widgets"),
        "sanity: lib.rs (outside the prelude block) must re-export from \
         openapp_widgets"
    );

    for sym in SPLASH_SYMBOLS {
        assert!(
            contains_word(&code, sym),
            "GAP (splash-screen, site 1/crate-root): `crates/openapp/src/lib.rs` \
             must re-export `{sym}` at the umbrella crate root (a top-level \
             `pub use openapp_widgets::{{ … {sym} … }}` line near lib.rs:724, \
             OUTSIDE the `pub mod prelude` block) so `openapp::{sym}` resolves \
             in app code. It is absent today — this is the splash-screen \
             crate-root public-surface gap. Greens when the splash-screen card \
             adds the crate-root re-export; AP#18: removing it re-REDs this."
        );
    }
}

// ───────────────────────────────────────────────────────────────────────
// SITE (2) — prelude block: `use openapp::prelude::*;` reaches the surface.
//
// EXTRACTS the `pub mod prelude { … }` block body (matched-brace span) and
// asserts the splash symbols are present INSIDE it, comment-stripped. A
// crate-root-only add lands the symbols OUTSIDE this body → stays RED. This
// is the false-green foreclosure (Doctrine: extract the prelude block body so
// a top-level-only add can't false-green).
// ───────────────────────────────────────────────────────────────────────
#[test]
fn prelude_block_reexports_splash_surface() {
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

    for sym in SPLASH_SYMBOLS {
        assert!(
            contains_word(&code, sym),
            "GAP (splash-screen, site 2/prelude): the `pub mod prelude {{ … }}` \
             block in `crates/openapp/src/lib.rs` (~:1390) must fold in \
             `{sym}` (a `pub use crate::{{ … {sym} … }}` line INSIDE the \
             prelude block) so `use openapp::prelude::*;` reaches it \
             unqualified. It is absent from the extracted prelude body today \
             — a crate-root-only re-export does NOT satisfy this (the symbol \
             must be INSIDE the prelude span). This is the splash-screen \
             prelude public-surface gap. Greens when the splash-screen card \
             folds it into the prelude; AP#18: removing the prelude entry \
             re-REDs this."
        );
    }
}

// ───────────────────────────────────────────────────────────────────────
// SITE (3) — widgets crate root: the umbrella has a surface to re-export.
//
// `crates/openapp-widgets/src/lib.rs` must re-export the splash surface from
// its (NEW) `splash` module. Without this, sites (1) and (2) have nothing to
// pull.
// ───────────────────────────────────────────────────────────────────────
#[test]
fn widgets_crate_root_reexports_splash_surface() {
    let lib = crate_src_lib("openapp-widgets");
    let src =
        std::fs::read_to_string(&lib).unwrap_or_else(|e| panic!("read {}: {e}", lib.display()));
    let code = strip_comments(&src);

    for sym in SPLASH_SYMBOLS {
        assert!(
            contains_word(&code, sym),
            "GAP (splash-screen, site 3/widgets-root): \
             `crates/openapp-widgets/src/lib.rs` must re-export `{sym}` from \
             its `splash` module (e.g. `pub use splash::{{ … {sym} … }};` \
             after `pub mod splash;`) so the umbrella can re-export it in \
             turn. It is absent today — the `splash` module does not exist. \
             This is the splash-screen widgets-crate public-surface gap. \
             Greens when the splash-screen card lands `crates/openapp-widgets/\
             src/splash.rs` + its re-export; AP#18: removing it re-REDs this."
        );
    }
}

// ───────────────────────────────────────────────────────────────────────
// COMPILE-REACHABILITY ARM — end-to-end backstop (cfg-gated OFF by default).
//
// Names `openapp::SplashScreen` directly AND reaches `splash_screen` through
// `use openapp::prelude::*;`. This function FAILS TO COMPILE until the symbols
// exist at BOTH the crate root and inside the prelude — so a crate-root-only
// add leaves the prelude-glob `splash_screen` unresolved (E0425) and a
// prelude-only add leaves `openapp::SplashScreen` unresolved (E0412/E0433).
// Body never runs; it is purely a name-resolution proof.
//
// WHY `#[cfg(splash_compile_reachability)]` — DELIBERATE.
// A compile error in this test crate explodes the WHOLE `--tests` build, which
// would PREVENT the three runnable source-presence arms above from executing
// and reporting their per-site RED. The point of the BOTH-SITES idiom is the
// per-site DISCRIMINATION (M1/M2/M3 in the banner: removing the crate-root
// entry vs the prelude entry vs the widgets re-export must RED a SPECIFIC arm,
// not collapse the whole build). Gating this compile arm OFF by default keeps
// those runnable arms alive as the primary, band-aid-immune RED, while
// preserving the compile-reachability proof in-file: once the splash-screen
// card lands the surface, running with `RUSTFLAGS="--cfg
// splash_compile_reachability"` compiles this arm GREEN end-to-end (the
// umbrella+prelude name-resolution backstop). This is a CUSTOM `--cfg` flag
// (not a Cargo feature — adding a feature would require a production
// `Cargo.toml` edit, which planning forbids), so the default `cargo test -p
// openapp --test spec_red_p64_splash_screen_public_surface` build compiles and
// the source-presence arms RUN RED — which is the is_red=true observable for
// this witness. The crate-level `#![allow(unexpected_cfgs)]` (top of file)
// silences check-cfg's "unknown cfg" lint for this out-of-Cargo.toml flag.
// ───────────────────────────────────────────────────────────────────────
#[cfg(splash_compile_reachability)]
#[test]
fn names_resolve_at_both_sites() {
    fn _names() {
        // Crate-root path: `openapp::SplashScreen` must name the type.
        let _: fn(_) -> openapp::SplashScreen;
        // Prelude glob: `splash_screen` must resolve unqualified.
        use openapp::prelude::*;
        let _ = splash_screen;
    }
    let _: fn() = _names;
}
