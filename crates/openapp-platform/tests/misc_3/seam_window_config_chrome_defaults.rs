//! P3.7.29 — WindowChrome dead-field hot-fix — AP#15 diagnostic tests
//!
//! # SEAM-TEST-TAXONOMY: D11 × L2 (platform-window-config × type-contract)
//!
//! Three diagnostic tests landed BEFORE the production fix (AP#15 BINDING)
//! that pin the WindowConfig defaults + WindowChrome wiring contract.
//!
//! Per `docs/build/phase3.7/p3-7-29-windowchrome-dead-field-hotfix.md`.
//!
//! ## Defect summary (RED-on-main lineage)
//!
//! Defect 1 — `WindowConfig::Default` derive gives wrong bool defaults:
//! `#[derive(Clone, Debug, Default)]` on a struct with `pub resizable: bool`
//! and `pub decorations: bool` resolves both fields to `false` because
//! `bool::default() == false`. Result: every OpenApp window since v0.1
//! shipped with no resize, no decorations (no traffic lights), no
//! minimize / zoom / close via mouse.
//!
//! Defect 2 — `build_attributes` ignores `config.chrome`. The `WindowChrome`
//! enum (Default / None / Custom) is purely decorative; it has no effect on
//! the produced winit `WindowAttributes`. The doc-comment promise that
//! `WindowChrome::Custom` returns `PlatformError::ChromeUnsupported` was
//! also dead — the variant was never inspected by `build_attributes`.
//!
//! ## RED-on-main per diagnostic
//!
//! 1. `window_config_default_has_sensible_defaults` — RED on main because
//!    derive-Default gives `resizable=false, decorations=false`. GREEN
//!    post-fix with manual `impl Default`.
//! 2. `window_chrome_none_opts_out_of_decorations` — RED-by-compile-error
//!    on main because the production fix introduces
//!    `WindowConfig::effective_decorations(&self) -> bool` as the
//!    structural seam tests inspect. GREEN post-fix.
//! 3. `window_chrome_custom_passes_the_preflight` — the pre-flight
//!    `openapp_platform::window::validate_chrome(&WindowConfig)` accepts
//!    custom chrome (it once refused it) and refuses only a malformed one.
//!
//! Tests 2 + 3 RED-by-compile-error is AP#15-compliant: the test SHAPE
//! expresses the design intent, and the structural seam those tests
//! depend on (`effective_decorations` + `validate_chrome`) is the
//! production fix that flips them GREEN.

use openapp_platform::window::validate_chrome;
use openapp_platform::{PlatformError, WindowChrome, WindowConfig};

// SEAM-TEST-TAXONOMY: cell=D11 × L2; kind=diagnostic; mechanism=WindowConfig::default()
// returns resizable=true AND decorations=true per the manual `impl Default`
// installed in commit [P3.7.29-fix] — catches the derive-Default bug that
// shipped no traffic lights / no resize on every OpenApp window since v0.1
#[test]
fn window_config_default_has_sensible_defaults() {
    let cfg = WindowConfig::default();

    // Sensible defaults — user expects a resizable, decorated window
    // unless they explicitly opt out.
    assert!(
        cfg.resizable,
        "WindowConfig::default().resizable must be true so users get \
         resize-by-corner-drag without opting in. RED on main because \
         #[derive(Default)] sets bool fields to false."
    );
    assert!(
        cfg.decorations,
        "WindowConfig::default().decorations must be true so users get \
         OS chrome (title bar + traffic lights) without opting in. RED \
         on main because #[derive(Default)] sets bool fields to false."
    );

    // Chrome defaults to the OS-chrome variant (already correct on main
    // via the manual `impl Default for WindowChrome` — included here for
    // load-bearing-snapshot completeness).
    assert!(
        matches!(cfg.chrome, WindowChrome::Default),
        "WindowConfig::default().chrome must be WindowChrome::Default \
         (OS chrome). Defensive snapshot — already correct on main."
    );
}

// SEAM-TEST-TAXONOMY: cell=D11 × L2; kind=diagnostic; mechanism=WindowConfig::effective_decorations
// returns false when chrome=WindowChrome::None — wires the WindowChrome enum
// into the produced winit decorations so the Default/None variants
// stop being dead code (Defect 2 in card)
#[test]
fn window_chrome_none_opts_out_of_decorations() {
    let cfg = WindowConfig::default().chrome(WindowChrome::None);

    // WindowChrome::None forces decorations=false even though the base
    // WindowConfig default has decorations=true. This is the load-bearing
    // assertion: WindowChrome::None must take precedence over the
    // decorations field for the bare-window use case (splash, popover).
    assert!(
        !cfg.effective_decorations(),
        "WindowChrome::None must produce effective_decorations()=false \
         regardless of the decorations field. RED-by-compile-error on \
         main because effective_decorations does not exist there."
    );

    // Conversely, WindowChrome::Default honors the decorations field.
    let cfg_default = WindowConfig::default();
    assert!(
        cfg_default.effective_decorations(),
        "WindowChrome::Default must defer to the decorations field \
         (which defaults to true post-fix)."
    );

    // And an explicit opt-out via decorations=false on Default chrome
    // also produces effective_decorations=false.
    let cfg_opt_out = WindowConfig::default().decorations(false);
    assert!(
        !cfg_opt_out.effective_decorations(),
        "WindowChrome::Default + decorations=false must produce \
         effective_decorations=false — the decorations field is the \
         opt-out without setting WindowChrome::None explicitly."
    );
}

// SEAM-TEST-TAXONOMY: cell=D11 × L2; kind=mechanism-witness; mechanism=validate_chrome
// accepts every chrome policy that can lay out a window — Custom included — and
// refuses a Custom title bar with no usable height with the typed InvalidChrome
#[test]
fn window_chrome_custom_passes_the_preflight() {
    let cfg_custom = WindowConfig::default().chrome(WindowChrome::custom(32.0));
    validate_chrome(&cfg_custom).expect("WindowChrome::Custom must open a window");

    let cfg_default = WindowConfig::default();
    validate_chrome(&cfg_default).expect("WindowChrome::Default must pass validate_chrome");

    let cfg_none = WindowConfig::default().chrome(WindowChrome::None);
    validate_chrome(&cfg_none).expect("WindowChrome::None must pass validate_chrome");

    let cfg_flat = WindowConfig::default().chrome(WindowChrome::custom(0.0));
    assert!(
        matches!(
            validate_chrome(&cfg_flat),
            Err(PlatformError::InvalidChrome { .. })
        ),
        "a zero-height custom title bar is refused with InvalidChrome"
    );
}
