//! INTENTIONAL RED — Phase 6.4 ProAppStructural, entry **splash-screen**
//! (card p64-10).
//!
//! EXPECTED TO FAIL until phase6.4-ProAppStructural p64-10 (splash-screen) lands
//! `crates/openapp-widgets/src/splash.rs` (the `splash_screen(...)` builder +
//! `SplashScreen::show()` → chromeless always-on-top `WindowHandle::open`, and
//! `SplashHandle::dismiss()` → `WindowHandle::close()`), plus the umbrella
//! re-exports.
//!
//! ## Gap (file:line)
//!
//! `crates/openapp-widgets/src/splash.rs` is ABSENT on `main` (no
//! `splash_screen` / `SplashScreen` / `SplashHandle` symbol exists anywhere in
//! `crates/` as of the planning commit). The platform-side wiring it consumes
//! ALREADY exists: `WindowChrome::None` →
//! `WindowConfig::effective_decorations() == false`
//! (crates/openapp-platform/src/window.rs:329-333), the
//! `WindowConfig::always_on_top` field + builder (window.rs:219, :283), the
//! deferred-open production path (`WindowHandle::open`,
//! crates/openapp-platform/src/window.rs:580), and the deferred-CLOSE channel
//! (`WindowHandle::close`, window.rs:618). The DevTools window-builder is the
//! exact production precedent: `WindowConfig::default().kind(..).size(..)` →
//! `WindowHandle::open(config)` at
//! crates/openapp-devtools/src/inner/window.rs:817-824. The splash card builds
//! the SAME shape with `.chrome(WindowChrome::None).always_on_top(true)`.
//!
//! ## Why a SOURCE-PRESENCE witness (not the live behavioral drive)
//!
//! The band-aid-immune *behavioral* observable for this entry is the DRAINED
//! `(WindowId, WindowConfig)`: drive `splash_screen(content).show()` through
//! `install_production_dispatcher_for_test_support`, then
//! `drain_deferred_queue_for_test_support()` returns exactly one entry whose
//! config has `effective_decorations() == false` (chromeless) AND
//! `matches!(chrome, WindowChrome::None)` AND `always_on_top == true` AND a
//! non-default size/position; then `handle.dismiss()` →
//! `drain_close_queue_for_test_support()` contains the splash `WindowId`. That
//! is the load-bearing acceptance gate (it mirrors
//! `crates/openapp-platform/tests/misc_4/behav_p61_window_config_position.rs` exactly).
//!
//! BUT that behavioral form **cannot be named on `main`**: `splash_screen` /
//! `SplashScreen` / `SplashHandle` do not exist, so a test that imports them
//! fails to COMPILE — a build error, NOT a genuine downstream assertion (RED
//! for the WRONG reason). Per the established idiom
//! (`crates/openapp-widgets/tests/spec_red_p5_3_list_view_api.rs`), the
//! planning-phase witness is therefore a SOURCE-PRESENCE guard: it references
//! NO crate symbols (only `std::fs` + `env!("CARGO_MANIFEST_DIR")`), so it
//! COMPILES regardless and asserts presence STRUCTURALLY against
//! comment-stripped live source. The card lands the live behavioral file
//! (`behav_p64_splash_*` driving the drain helpers) as its load-bearing
//! acceptance; this file pins that the genuine wiring + public surface arrive
//! together so a decoy that drops chrome cannot pass.
//!
//! ## Band-aid immunity
//!
//! Comments (`//` line AND `/* */` block) are STRIPPED before matching, so a
//! doc-comment, an `//!`-banner mention, or a commented-out stub cannot
//! false-GREEN. The witness does NOT just check "a `splash.rs` exists with a
//! `SplashScreen`"; it pins the GENUINE downstream wiring fragments
//! individually:
//!   - `.chrome(WindowChrome::None)` — the chromeless policy that drives
//!     `effective_decorations() == false`. A decoy builder that left
//!     `chrome` at `Default` (decorated) would NOT contain this fragment →
//!     re-RED. THIS is the AP#18 revert-replay arm the entry calls out.
//!   - `.always_on_top(true)` — the palette/splash window-level.
//!   - `WindowHandle::open(` — the production deferred-open path (the genuine
//!     enqueue, not a fabricated handle).
//!   - `WindowHandle::close(` inside the `dismiss` body — the deferred-CLOSE
//!     wire (so `dismiss()` actually enqueues a close request).
//!
//! ## AP#18 revert-replay
//!
//! Reverting `.chrome(WindowChrome::None)` back to `Default` (decorated), or
//! deleting the `WindowHandle::close()` call from `SplashHandle::dismiss`, or
//! deleting `splash.rs`, or removing EITHER the widgets-umbrella re-export OR
//! the `openapp` prelude re-export, must re-RED this witness.
//!
//! ## DO NOT
//!
//! DO NOT delete this test, DO NOT add `#[ignore]`, DO NOT comment it out, DO
//! NOT weaken/invert its assertions. It is an executable acceptance gate that
//! flips GREEN only when the real production wiring lands.
//!
//! ## Registry
//! docs/build/phase6.4-ProAppStructural/INDEX.md (entry `splash-screen`,
//! source-presence registry row — authored in Phase 2 of the phase6.4 plan).

#![forbid(unsafe_code)]

fn try_read_relative(relative_path: &str) -> Option<String> {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs).ok()
}

/// Strip `/* */` block comments AND `//` line comments so a doc-comment or a
/// commented-out stub cannot false-GREEN a presence assertion.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 1 — the `splash_screen` builder + the GENUINE chromeless / always-on-top
//           / open / close wiring land in crates/openapp-widgets/src/splash.rs.
//
//           This is the band-aid-immune core: it pins the downstream wiring
//           fragments (`.chrome(WindowChrome::None)`, `.always_on_top(true)`,
//           `WindowHandle::open(`, and a `WindowHandle::close(` inside the
//           dismiss path) — NOT merely that some `SplashScreen` type exists.
//           A decoy that opened a DECORATED window would lack
//           `.chrome(WindowChrome::None)` → this guard stays RED.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn splash_screen_public_api_present_with_chromeless_open_and_dismiss_close_wiring() {
    let src = match try_read_relative("src/splash.rs") {
        Some(s) => s,
        None => panic!(
            "RED (right reason): crates/openapp-widgets/src/splash.rs is ABSENT — \
             the phase6.4-ProAppStructural p64-10 (splash-screen) card must add it. \
             (INDEX docs/build/phase6.4-ProAppStructural/INDEX.md, entry splash-screen)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    // ── The public builder + handle surface. ──────────────────────────
    assert!(
        norm.contains("pub fn splash_screen("),
        "splash-screen: src/splash.rs must declare the free constructor \
         `pub fn splash_screen(` (the chromeless-splash builder), but it is absent in \
         live (comment-stripped) code."
    );
    assert!(
        norm.contains("pub struct SplashScreen"),
        "splash-screen: src/splash.rs must declare `pub struct SplashScreen` (the \
         .size/.position/.centered_in/.transparent/.always_on_top builder), but it is \
         absent in live code."
    );
    assert!(
        norm.contains("pub struct SplashHandle"),
        "splash-screen: src/splash.rs must declare `pub struct SplashHandle` (the live \
         handle whose `dismiss()` closes the splash window), but it is absent in live code."
    );
    assert!(
        norm.contains("pub fn show("),
        "splash-screen: `SplashScreen` must expose `pub fn show(` returning the \
         `SplashHandle` (it builds the WindowConfig + calls WindowHandle::open), but it \
         is absent in live code."
    );
    assert!(
        norm.contains("pub fn dismiss("),
        "splash-screen: `SplashHandle` must expose `pub fn dismiss(` (closes the splash \
         window), but it is absent in live code."
    );

    // ── The GENUINE downstream wiring — the band-aid-immune fragments. ─

    // CHROMELESS: the policy that drives effective_decorations() == false
    // (crates/openapp-platform/src/window.rs:329-333). A decoy that left chrome
    // at Default (a decorated window) would NOT contain this fragment → re-RED.
    // THIS is the entry's AP#18 revert-replay arm.
    assert!(
        norm.contains(".chrome(WindowChrome::None)"),
        "splash-screen: SplashScreen::show must build the WindowConfig with \
         `.chrome(WindowChrome::None)` — the chromeless policy that drives \
         `effective_decorations() == false` (window.rs:329-333). It is absent in live \
         code. (AP#18: reverting this back to the Default decorated chrome must re-RED \
         this guard.)"
    );
    // ALWAYS-ON-TOP: the palette/splash window level.
    assert!(
        norm.contains(".always_on_top(true)"),
        "splash-screen: SplashScreen::show must set `.always_on_top(true)` on the \
         WindowConfig (the splash/palette window level), but it is absent in live code."
    );
    // The PRODUCTION deferred-open path — the genuine enqueue (NOT a fabricated
    // handle). Mirrors crates/openapp-devtools/src/inner/window.rs:824.
    assert!(
        norm.contains("WindowHandle::open("),
        "splash-screen: SplashScreen::show must route through the production \
         `WindowHandle::open(` deferred-open path (the same path the DevTools window \
         builder uses, inner/window.rs:824) — NOT a hand-fabricated handle. It is absent \
         in live code."
    );
    // The deferred-CLOSE wire: dismiss() must actually call WindowHandle::close
    // so it enqueues a CloseRequest the runtime drains (ledger #3,
    // crates/openapp-platform/src/window.rs:618-631).
    assert!(
        norm.contains("WindowHandle::close(") || norm.contains(".close()"),
        "splash-screen: SplashHandle::dismiss must call `WindowHandle::close()` so it \
         enqueues a deferred CloseRequest for the splash window (ledger #3, \
         window.rs:618-631), but no close call is present in live code. (AP#18: deleting \
         the close call must re-RED this guard.)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 2 — `splash_screen` / `SplashScreen` / `SplashHandle` are re-exported
//           from the openapp-widgets umbrella (crates/openapp-widgets/src/lib.rs).
//           This is the FIRST of the two MANDATORY public-surface sites.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn splash_reexported_from_widgets_umbrella() {
    let src = match try_read_relative("src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp-widgets/src/lib.rs — re-anchor this \
             witness if the crate moved. (INDEX \
             docs/build/phase6.4-ProAppStructural/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    assert!(
        norm.contains("pub mod splash"),
        "splash-screen: crates/openapp-widgets/src/lib.rs must declare `pub mod splash;`, \
         but it is absent in live code."
    );
    // Match each item as a whole token inside a `pub use splash::{ ... };`
    // block (robust to rustfmt wrapping).
    let reexports = |item: &str| -> bool {
        norm.contains("pub use splash::{")
            && norm.split("pub use splash::{").skip(1).any(|seg| {
                let list = seg.split("};").next().unwrap_or(seg);
                list.split([',', ' ', '{', '}'])
                    .any(|tok| tok.trim() == item)
            })
    };
    assert!(
        reexports("splash_screen"),
        "splash-screen: the openapp-widgets umbrella must re-export the `splash_screen` \
         constructor via `pub use splash::{{ ... splash_screen ... }};`, but it is absent \
         in live code. (AP#18: deleting this re-export must re-RED this guard.)"
    );
    assert!(
        reexports("SplashScreen"),
        "splash-screen: the openapp-widgets umbrella must re-export the `SplashScreen` \
         type via `pub use splash::{{ ... SplashScreen ... }};`, but it is absent in live \
         code."
    );
    assert!(
        reexports("SplashHandle"),
        "splash-screen: the openapp-widgets umbrella must re-export the `SplashHandle` \
         type via `pub use splash::{{ ... SplashHandle ... }};`, but it is absent in live \
         code."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 3 — `splash_screen` reaches the umbrella `openapp` PRELUDE
//           (crates/openapp/src/lib.rs, the `pub mod prelude { ... }` block —
//           DISTINCT from the top-level `pub use openapp_widgets::{...}` blocks).
//
//           The prelude block BODY is extracted and asserted, so a top-level-only
//           `pub use openapp_widgets::splash_screen;` cannot false-GREEN the
//           prelude reachability the PUBLIC-WIDGET idiom requires.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn splash_screen_reaches_the_openapp_prelude() {
    // The umbrella crate sits at ../openapp relative to THIS crate's manifest.
    let src = match try_read_relative("../openapp/src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp/src/lib.rs (the umbrella crate, sibling \
             of openapp-widgets) — re-anchor this witness if the layout moved. (INDEX \
             docs/build/phase6.4-ProAppStructural/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    // Extract the `pub mod prelude { ... }` BODY by brace-matching from the
    // `pub mod prelude {` marker, so we assert reachability INSIDE the prelude
    // specifically (not anywhere in the file). A top-level-only re-export thus
    // cannot false-GREEN this guard.
    let marker = "pub mod prelude {";
    let start = norm.find(marker).unwrap_or_else(|| {
        panic!(
            "RED (setup): crates/openapp/src/lib.rs must contain a `pub mod prelude {{ ... }}` \
             block — re-anchor this witness if the prelude moved. (INDEX \
             docs/build/phase6.4-ProAppStructural/INDEX.md)"
        )
    });
    let after_marker = &norm[start + marker.len()..];
    // Brace-match to find the prelude block's closing `}`.
    let mut depth = 1usize;
    let mut end = after_marker.len();
    for (idx, ch) in after_marker.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    end = idx;
                    break;
                }
            }
            _ => {}
        }
    }
    let prelude_body = &after_marker[..end];

    assert!(
        prelude_body.contains("splash_screen"),
        "splash-screen: the umbrella `openapp` PRELUDE block (`pub mod prelude {{ ... }}` \
         in crates/openapp/src/lib.rs) must re-export `splash_screen` so a consumer \
         reaches it via `use openapp::prelude::*;` alone — but it is absent from the \
         prelude block body in live code. (The PUBLIC-WIDGET idiom requires BOTH the \
         widgets-umbrella re-export AND this prelude re-export; a top-level-only add \
         cannot satisfy this guard because only the prelude block body is searched.)"
    );
}
