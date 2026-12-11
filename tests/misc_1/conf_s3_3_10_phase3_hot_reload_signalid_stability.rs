//! §3.10 CONFORMANCE — Seam-map row 151: `phase3_hot_reload_state_
//! preservation` cross-crate ship-gate — `theme_from_path` SignalId
//! stability across reloads.
//!
//! NORMATIVE SOURCE: docs/ARCHITECTURE.md §3.10 "Seam map (v0.1)",
//! row 151.
//!
//! DOC-CLAIMED CONTRACT (row 151 consumer/test columns): "Producer:
//! `openapp::theme_from_path(tempdir/theme.toml)` returns
//! `Signal<Theme>`; ... assert: (2) `theme_signal.id() ==
//! id_before_first_reload` (P3.10 Pitfall 9 BINDING — same SignalCell,
//! NOT a fresh allocation)."
//!
//! This is the canonical CROSS-CRATE ship-gate: it crosses the umbrella
//! `openapp` re-export (`theme_from_path` / `pump_pending_reloads`) →
//! `openapp-style` (the reload pipeline) → `openapp-signals` (the
//! `Signal<Theme>` cell + `SignalId` identity). Row 151 binds that the
//! producer mutates the SAME signal cell on every reload (via
//! `Signal::set`) rather than orphaning subscribers by re-allocating.
//!
//! The conformance test exercises the contract THROUGH the umbrella (as
//! the doc names it) and asserts the two load-bearing invariants:
//! SignalId stability + value propagation. CONFORMANT → GREEN.

use openapp::{pump_pending_reloads, theme_from_path};

/// Row 151 — DOC FEATURE: "`theme_signal.id() == id_before_first_reload`
/// (same SignalCell, NOT a fresh allocation)" across reloads, AND the
/// reloaded value propagates.
///
/// CONFORMANT → GREEN. `theme_from_path` at
/// `crates/openapp-style/src/hot_reload.rs:223` allocates the signal
/// once; the reload pump calls `signal.set(theme)` (never re-allocates).
#[test]
fn s151_theme_from_path_preserves_signal_id_across_reloads() {
    let dir = tempfile::TempDir::new().expect("tempdir");
    let path = dir.path().join("theme.toml");
    std::fs::write(&path, "[colors]\nbackground = \"#000000\"\n").expect("init write");

    // Producer: cross the umbrella boundary exactly as the doc names it.
    let signal = theme_from_path(&path).expect("ARCH §3.10 row 151: theme_from_path MUST succeed");
    let id_before = signal.id();
    // `Color(pub u32)` is packed `0xRRGGBBAA` (ARCH §3.4).
    assert_eq!(
        signal.peek().background.to_rgba_u32(),
        0x0000_00FF,
        "ARCH §3.10 row 151: initial parse MUST seed the signal with the file's color"
    );

    // Three spaced logical edits, each pumped to the main-thread signal.
    let reload_colors = [
        ("[colors]\nbackground = \"#ffffff\"\n", 0xFFFF_FFFFu32),
        ("[colors]\nbackground = \"#ff0000\"\n", 0xFF00_00FFu32),
        ("[colors]\nbackground = \"#00ff00\"\n", 0x00FF_00FFu32),
    ];
    for (content, expected) in reload_colors {
        std::fs::write(&path, content).expect("reload write");
        // Wait past the debounce window, pumping the main-thread drain.
        let mut propagated = false;
        for _ in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(25));
            let _ = pump_pending_reloads();
            if signal.peek().background.to_rgba_u32() == expected {
                propagated = true;
                break;
            }
        }
        assert!(
            propagated,
            "ARCH §3.10 row 151: a file edit MUST propagate to the Signal<Theme> value \
             within the reload budget (expected color {expected:#010X})"
        );
        // BINDING invariant: the SAME signal cell survives the reload.
        assert_eq!(
            signal.id(),
            id_before,
            "ARCH §3.10 row 151 (P3.10 Pitfall 9 BINDING): theme_from_path MUST call \
             Signal::set on the SAME cell across reloads (SignalId stable), NOT \
             re-allocate a fresh Signal (which would orphan subscribers)"
        );
    }
}
