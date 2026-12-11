//! A2-10 — source-presence GUARD: the four load-bearing module docs describe
//! the CURRENT mechanism, not the retired P4.15 mid-migration world.
//!
//! Four headers had drifted to state the inverse of the load-bearing truth:
//!
//!   * `shadow.rs` — "It **commits NOTHING** to `WidgetBounds`. The old
//!     per-container driver ... stays AUTHORITATIVE." The old driver
//!     (`layout_subtree`) is DELETED (P4.15.14-a); the connected `ShadowTree`
//!     IS the bounds source and its commit walk writes every `WidgetBounds`.
//!   * `runtime.rs` `shadow_tree` field doc — same inversion ("commits
//!     NOTHING", "driver stays AUTHORITATIVE").
//!   * `layout.rs` — "the Taffy bridge ... ship[s] in P1.7 ... until P1.7
//!     lands, this card imports from openapp-geo." P1.7 landed long ago.
//!   * `accessibility_publish.rs` — "NEITHER of which exists in
//!     `accesskit = "0.18"`" / "the 0.18 API", but the crate pins
//!     `accesskit = "0.24"` (Cargo.toml).
//!
//! This is the AP#15 source-presence idiom in its stale-doc form: assert the
//! retired-world phrasing is genuinely absent from the real `src` tree and the
//! documented dependency version matches the manifest pin. RED-first: before
//! the rewrite each stale phrase is present, so every assert is RED; it greens
//! only when the doc states the current mechanism.
//!
//! Scope note: the `adapter_handle.rs` reference to `accesskit = 0.18` is a
//! historical "issue CLOSED by the pin bump" note (not a live claim) and is
//! deliberately NOT scanned here — this guard targets exactly the four drifted
//! headers by path.
//!
//! Run:
//!   cargo nextest run -p openapp-widget \
//!     -E 'test(conf_a2_10_module_doc_truth::)'

#![forbid(unsafe_code)]

use std::path::PathBuf;

/// `crates/openapp-widget` — the manifest dir of THIS crate under test.
fn crate_root() -> PathBuf {
    PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"))
}

fn read_src(rel: &str) -> String {
    let path = crate_root().join("src").join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// Assert `needle` is ABSENT from the named source file.
fn assert_absent(rel: &str, needle: &str, why: &str) {
    let text = read_src(rel);
    let count = text.matches(needle).count();
    assert_eq!(
        count, 0,
        "src/{rel} still contains the retired-world phrase {needle:?} \
         ({count} occurrence(s)) — {why}"
    );
}

#[test]
fn shadow_module_doc_does_not_claim_it_commits_nothing() {
    // The connected ShadowTree is now the sole WidgetBounds writer.
    assert_absent(
        "shadow.rs",
        "commits NOTHING",
        "the connected ShadowTree IS the bounds source (its commit walk writes \
         every WidgetBounds); the old per-container driver is DELETED",
    );
    assert_absent(
        "shadow.rs",
        "stays AUTHORITATIVE",
        "authority no longer sits with a separate live driver — the shadow tree \
         is authoritative",
    );
}

#[test]
fn runtime_shadow_tree_field_doc_is_current() {
    assert_absent(
        "runtime.rs",
        "commits NOTHING",
        "the `shadow_tree` field doc must not say the connected solve commits \
         nothing — it is the authoritative bounds source",
    );
    assert_absent(
        "runtime.rs",
        "driver stays AUTHORITATIVE",
        "the retired per-container driver is DELETED (P4.15.14-a)",
    );
}

#[test]
fn layout_ctx_module_doc_does_not_defer_to_unlanded_p1_7() {
    assert_absent(
        "layout.rs",
        "until P1.7 lands",
        "P1.7 landed (and the layout context it described went with \
         `Renderable::layout`, heat 3 / U5-1 c)",
    );
    assert_absent(
        "layout.rs",
        "ship in P1.7",
        "the Taffy bridge / flex / grid / padding wrappers already shipped",
    );
}

#[test]
fn accessibility_publish_doc_names_the_real_accesskit_pin() {
    // The header must not describe the retired 0.18 API version.
    assert_absent(
        "accessibility_publish.rs",
        "accesskit = \"0.18\"",
        "the crate pins accesskit 0.24 (see Cargo.toml); the API facts \
         (TreeUpdate has no Default / no removed_node_ids) still hold at 0.24",
    );
    assert_absent(
        "accessibility_publish.rs",
        "the 0.18 API",
        "the module targets accesskit 0.24, not 0.18",
    );

    // Cross-check: the manifest pin is genuinely 0.24, and the header names it.
    let manifest = std::fs::read_to_string(
        crate_root()
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("Cargo.toml"),
    )
    .expect("read workspace Cargo.toml");
    assert!(
        manifest.contains("accesskit            = \"0.24\"")
            || manifest.contains("accesskit = \"0.24\""),
        "workspace Cargo.toml no longer pins accesskit 0.24 — update this guard \
         and the accessibility_publish.rs header together"
    );
    let header = read_src("accessibility_publish.rs");
    assert!(
        header.contains("0.24"),
        "accessibility_publish.rs header must reference the real accesskit 0.24 \
         pin rather than the retired 0.18 version"
    );
}
