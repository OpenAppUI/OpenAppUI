//! # INTENTIONAL RED — EXPECTED TO FAIL until popup-unification PU-3.
//!
//! HARD-RED architecture-conformance guard — ARCHITECTURE.md §3.11:
//! `Popup::on_dismiss` must accept a `Fn(PopupDismissReason)` handler so
//! user code can branch on *why* the popup dismissed (Escape vs.
//! OutsideClick vs. Programmatic vs. ...).
//!
//! Doc signature (ARCHITECTURE.md §3.11, L1445 / L1672):
//!   `pub fn on_dismiss<F: Fn(PopupDismissReason) + 'static>(self, handler: F) -> Self;`
//!
//! ## Gap (file:line)
//! `crates/openapp-widget/src/popup.rs:496` — the shipped builder is
//! `pub fn on_dismiss(mut self, handler: impl Fn() + 'static) -> Self`, i.e.
//! the handler takes NO argument. The stored type is
//! `PopupDismissHandler = Rc<dyn Fn() + 'static>` (popup.rs:321), invoked
//! arg-less by the runtime at `runtime.rs:2925` (`(entry.on_dismiss)()`),
//! so user code cannot distinguish an Escape dismissal from an OutsideClick
//! or Programmatic dismissal at callback time — even though the runtime has
//! already computed the `PopupDismissReason` and feeds it only to the
//! `popup::close` trace event (`runtime.rs:2933`).
//!
//! ## Why RED
//! This is a SOURCE-PRESENCE conformance test (AP#15 supplement): it
//! references NO crate symbols (so it always COMPILES), reads the owning
//! crate source, strips line-comments, and asserts the exact spec'd
//! normalized signature is present. It FAILS today because the shipped
//! builder is the no-arg `impl Fn() + 'static` form, which does not match
//! the spec'd `Fn(PopupDismissReason)` handler.
//!
//! NOTE (coverage-shape / band-aid immunity): this witness is
//! string-matching — weaker than a band-aid-immune BEHAVIORAL witness, since
//! an execution maker could in principle match the asserted string. It is a
//! SUPPLEMENT to PU-3's behavioral witnesses (which drive the production
//! dismiss path and assert the reason actually reaches the user closure),
//! NOT the primary gate. It is retained because the signature change is the
//! literal spec-mandated public-surface deliverable for PU-3.
//!
//! ## How it greens
//! GREEN once the PU-3 production mechanism lands the builder signature
//! change at popup.rs:496 to
//! `pub fn on_dismiss<F: Fn(PopupDismissReason) + 'static>(self, handler: F) -> Self`
//! (with the coordinated `PopupDismissHandler` arity change at popup.rs:321
//! and the reason-threading at runtime.rs:2925).
//!
//! ## AP#18 revert-replay
//! After PU-3 greens this test, reverting the popup.rs:496 builder signature
//! back to `impl Fn() + 'static` MUST re-RED it (the normalized-signature
//! `assert!` fails again). If a revert leaves it GREEN, the witness has been
//! band-aided or weakened — restore it.
//!
//! ## DO NOT touch to make CI green
//! DO NOT `#[ignore]`, delete, comment out, or weaken/invert this test — it
//! is a TRACKED intentional RED. It flips GREEN ONLY when the real PU-3
//! production wiring lands, never by editing the test.
//!
//! ## Registry
//! docs/build/popup-unification/INDEX.md (RED-test registry, entry PU-3).

#![forbid(unsafe_code)]

/// Reads a file relative to this crate's manifest dir (crates/openapp-widget).
fn read_crate_source(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs)
        .unwrap_or_else(|e| panic!("failed to read crate source {abs}: {e}"))
}

/// Collapse all ASCII whitespace runs to a single space so signature matching
/// is robust to formatting/line-wrapping in the source. Strips line-comments
/// first (drops lines whose trimmed start is `//`) so a doc-comment containing
/// the literal signature cannot false-green the assertion.
fn normalize_ws(s: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(s)
        .expect("source-presence input must lex")
        .without_comments()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// **§3.11 L1445 — `Popup::on_dismiss` receives the `PopupDismissReason`.**
///
/// RED today: src/popup.rs declares the no-arg `on_dismiss(self, handler:
/// impl Fn() + 'static)` builder (popup.rs:496); the spec'd
/// `Fn(PopupDismissReason)` handler is absent. GREEN once the builder
/// accepts a `Fn(PopupDismissReason)`-bound handler.
#[test]
fn dismiss_reason_rides_the_event_not_a_handler() {
    let src = read_crate_source("src/popup.rs");
    assert!(
        src.contains("enum PopupDismissReason"),
        "precondition: the `PopupDismissReason` enum should exist in src/popup.rs (ARCH §3.11)"
    );
    let norm = normalize_ws(&src);
    // Owner ruling #1 (A6-15, W5): the dismiss REASON reaches app code through
    // the `dismissed()` Event, never through a handler — the `on_dismiss`
    // builder (W4 RED-listed relay) is gone; its in-sweep bookkeeping is
    // declared as data (`reset_on_dismiss` / `requires_open`).
    assert!(
        norm.contains("pub fn dismissed(&self) -> Event<PopupDismissReason>"),
        "ARCH §3.11 / A6-15: `Popup::dismissed(&self) -> Event<PopupDismissReason>` is the \
         reason-carrying dismiss channel in src/popup.rs"
    );
    assert!(
        !norm.contains("pub fn on_dismiss"),
        "owner ruling #1 (A6-15 / W5): `Popup` must NOT expose an `on_dismiss(handler)` \
         builder — a `pub fn on_dismiss` reappeared in src/popup.rs"
    );
    assert!(
        norm.contains(
            "pub fn reset_on_dismiss<T>( mut self, signal: impl Into<openapp_signals::SignalBinding<T>>, value: T, ) -> Self"
        ),
        "W5: `Popup::reset_on_dismiss(signal, value)` — the declarative in-sweep write — \
         is the data successor of the relay closure in src/popup.rs"
    );
    // The one-way parent contract now belongs to the mounted binding controller.
    let binding = read_crate_source("src/signal_mounted_popup.rs");
    let binding = normalize_ws(&binding);
    assert!(
        binding.contains("pub fn within(self, parent: &PopupWhen) -> Self"),
        "the shared PopupWhen parent guard remains the one app-facing chain declaration"
    );
    assert!(
        !norm.contains("pub fn requires_open"),
        "the old polling builder is retired"
    );
}
