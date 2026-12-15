//! GREENFIELD acceptance witness — Phase 5.0-platform-services card p5ps-20 (Tray),
//! rewritten by heat 1 lane D (hunt U5-8): ONE `TrayIcon` on every host.
//!
//! The witness pins that the crate-root `TrayIcon`, the `tray::TrayIcon`
//! declaration and the type `TrayConfig.icon` carries are ONE type.
//!
//! ## What it asserts (band-aid-immune AP#15 observable — type identity via the compiler).
//!
//! Matching a `TrayConfig.icon` against `tray::TrayIcon::SystemTemplate(_)`
//! type-checks ONLY IF the three names are the same type — a parallel enum
//! makes the arm a type error (E0308). The runtime assert pins the carried
//! `"bell"` payload.
//!
//! ## DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertion.
//!
//! Registry: `docs/build/phase5.0-platform-services/INDEX.md` (card p5ps-20).

#![forbid(unsafe_code)]

use openapp_platform_services::tray::TrayIcon as DeclaredTrayIcon;
use openapp_platform_services::{TrayConfig, TrayIcon};

#[test]
fn tray_icon_is_one_type_on_every_host() {
    let cfg = TrayConfig::new().with_icon(TrayIcon::system_template("bell"));
    match cfg.icon {
        Some(DeclaredTrayIcon::SystemTemplate(name)) => {
            assert_eq!(name, "bell", "the SystemTemplate payload carried into TrayConfig.icon is the one constructed");
        }
        other => panic!(
            "expected TrayConfig.icon to be Some(TrayIcon::SystemTemplate(\"bell\")) — if this arm did not \
             type-check, a parallel TrayIcon enum exists (hunt U5-8); got {other:?}"
        ),
    }
}
