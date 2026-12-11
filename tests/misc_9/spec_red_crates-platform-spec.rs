// SPEC-RED tests for chunk `crates-platform-spec`.
//
// These are HARD-RED architecture-conformance guards: each test COMPILES today
// and FAILS today, and turns GREEN only when the workspace-substrate config is
// brought into line with docs/CRATES.md (the canonical CRATES spec referenced by
// docs/ARCHITECTURE.md's cross-cutting workspace-configuration contract).
//
// The remaining finding in this chunk is a P0 `partial` *constraint* on a
// workspace-root config file (deny.toml) — not a crate-source API. The correct
// mechanism is therefore SOURCE-PRESENCE: read the target config file and assert
// the documented invariant. The reads use `env!("CARGO_MANIFEST_DIR")`, which —
// for the `openapp-workspace-tests` crate that hosts this `tests/` dir — resolves
// to the repository root, so the relative paths below hit the real root files.
//

use std::fs;

/// Reads a repo-root file relative to the workspace-tests crate manifest dir.
fn read_root(rel: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("failed to read {path}: {e}"))
}

// SPEC-RED: deny.toml cargo-deny pin is the 0.19.4 floor (not 0.16.2) — ARCH docs/CRATES.md L3650-3657
//
// CRATES.md L3650-3657 ("deny.toml notes / Q22") specifies that the workspace
// pinned `cargo-deny 0.19.4` after the v0.14 schema migration, and that this is a
// *floor* pin "to keep CVSS 4.0 advisory parsing working". The deny.toml file's
// own documentation must reflect that floor. Today deny.toml lines 8-13 instead
// state "The CI workflow pins cargo-deny 0.16.2" — a stale pin below the
// documented 0.19.4 floor.
//
// FAILS today: deny.toml asserts a 0.16.2 pin and never mentions the 0.19.4 floor
//   in its pin documentation.
// GREENS when: deny.toml's cargo-deny pin documentation is updated to the 0.19.4
//   floor (and the stale 0.16.2 pin claim is removed) per Q22.
#[test]
fn deny_toml_cargo_deny_pin_is_0_19_4_floor() {
    let deny = read_root("deny.toml");

    assert!(
        !deny.contains("0.16.2"),
        "deny.toml still documents the stale `cargo-deny 0.16.2` pin; CRATES.md \
         L3650-3657 (Q22) specifies a 0.19.4 *floor* pin (the 0.16.2 reference \
         must be removed)."
    );
    assert!(
        deny.contains("0.19.4"),
        "deny.toml must document the `cargo-deny 0.19.4` floor pin per CRATES.md \
         L3650-3657 (Q22) — the floor exists to keep CVSS 4.0 advisory parsing \
         working."
    );
}
