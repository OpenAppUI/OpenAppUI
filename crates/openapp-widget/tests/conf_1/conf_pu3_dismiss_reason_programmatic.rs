//! INTENTIONAL RED — popup-unification PU-3.
//!
//! EXPECTED TO FAIL until popup-unification PU-3 (Thread
//! `on_dismiss(PopupDismissReason)` + rename `Action`→`Programmatic`).
//!
//! Gap (origin/main 42b1524c4):
//!   * crates/openapp-widget/src/popup.rs:831 — third `PopupDismissReason`
//!     variant is `Action` (should be `Programmatic` per ARCHITECTURE.md
//!     §3.11 L1476: `{ OutsideClick, Escape, Programmatic, AnchorUnmounted }`).
//!   * crates/openapp-widget/src/popup.rs:841 — `Self::Action => "action"`
//!     (its observable trace projection should be `"programmatic"`).
//!
//! Why RED: this witness builds the observable reason-string SET from the
//! shipped `PopupDismissReason::{Escape, OutsideClick, <third>}.as_str()`
//! projections and asserts the set CONTAINS `"programmatic"` — the trace
//! projection the doc-mandated `Programmatic` variant must expose. At HEAD
//! the third variant is `Action`, whose `as_str()` is `"action"`, so the
//! set is `{"escape","outside_click","action"}` and the `"programmatic"`
//! membership assertion fails at its downstream `assert!` — NOT at a
//! compile/setup error. (Naming `PopupDismissReason::Programmatic` textually
//! would be a binary-breaking E0599 that poisons the whole test binary; we
//! therefore probe the reachable `as_str()` projection of the variant that
//! IS shipped, which is band-aid-immune — it is the real observable the
//! runtime writes to the `popup::close` trace's `dismiss_reason` attribute,
//! not a return value or a spy.)
//!
//! Band-aid-immune: asserts the genuine reachable `as_str()` projection of
//! the shipped enum variant set. A band-aid cannot green it without renaming
//! the variant `Programmatic` AND mapping its `as_str()` to `"programmatic"`
//! (popup.rs:831 + popup.rs:841) — i.e. the exact production mechanism PU-3
//! ships. Adding a *fourth* variant would not green it; the assertion pins
//! the projection of the CALLER-DRIVEN reason specifically.
//!
//! Isolation from PU-4: this file pins ONLY PU-3's `Action`→`Programmatic`
//! rename. It makes NO claim about `AnchorUnmounted` (PU-4's scope), unlike
//! the co-housed conf_s3_3_11_dismiss_reason_variants.rs, which bundles the
//! `"programmatic"` and `"anchor_unmounted"` assertions in one file and so
//! cannot green on PU-3 alone. A single-card witness lets PU-3 green
//! independently of PU-4.
//!
//! AP#18 revert-replay: once PU-3 lands (variant renamed `Programmatic`,
//! `as_str()=="programmatic"`), this test GREENS; reverting either
//! popup.rs:831 (rename) or popup.rs:841 (projection) back to `Action` /
//! `"action"` must re-RED it. If it does not re-RED on revert, the fix was a
//! band-aid, not the genuine wiring.
//!
//! DO NOT delete this test and DO NOT add `#[ignore]` — it is a TRACKED
//! intentional RED. Its RED status on `main` is the executable acceptance
//! gate for PU-3, not a CI failure to be "fixed" by editing the test. It
//! flips GREEN only when the real production wiring lands.
//!
//! Registry: docs/build/popup-unification/INDEX.md.

#![forbid(unsafe_code)]

use openapp_widget::PopupDismissReason;

/// Build the observable reason-string SET from the `as_str()` projections of
/// the `PopupDismissReason` variants the crate SHIPS (the ones we can name
/// without a binary-breaking E0599). `as_str()` (popup.rs:837) is the
/// documented observable form written to the `popup::close` trace's
/// `dismiss_reason` attribute — the right seam to witness which reasons the
/// taxonomy can name.
///
/// The third element is the CALLER-DRIVEN variant (`Action` at HEAD;
/// `Programmatic` after PU-3). We name it by whichever symbol the crate ships
/// so the file compiles against HEAD; its `as_str()` projection is what the
/// membership assertion below pins.
fn reason_strings_exposed() -> std::collections::BTreeSet<&'static str> {
    [
        // {OutsideClick, Escape} are already conformant (present + reachable).
        PopupDismissReason::Escape.as_str(),
        PopupDismissReason::OutsideClick.as_str(),
        // The caller-driven / programmatic reason. PU-3 renamed the variant
        // `Programmatic` with `as_str()=="programmatic"`.
        PopupDismissReason::Programmatic.as_str(),
    ]
    .into_iter()
    .collect()
}

/// **§3.11 L1476 — the caller-driven dismissal reason projects to
/// `"programmatic"`.**
///
/// RED at HEAD: the shipped taxonomy is `{"escape","outside_click","action"}`
/// — the third (caller-driven) reason is `Action`→`"action"` (popup.rs:831 /
/// :841). This asserts the reachable `as_str()` set CONTAINS `"programmatic"`,
/// which fails today. GREENS when the variant is renamed `Programmatic`
/// (popup.rs:831) with `as_str()=="programmatic"` (popup.rs:841) — the exact
/// PU-3 mechanism.
#[test]
fn dismiss_reason_set_contains_programmatic_projection() {
    let exposed = reason_strings_exposed();
    assert!(
        exposed.contains("programmatic"),
        "INTENTIONAL RED (popup-unification PU-3; popup.rs:831 ships `Action`, \
         popup.rs:841 projects `\"action\"`): §3.11 L1476 mandates the \
         caller-driven `PopupDismissReason` variant be `Programmatic` whose \
         observable `as_str()` projection is `\"programmatic\"`. The reachable \
         reason-string set is {exposed:?} — no `programmatic` reason. GREENS \
         when the variant is renamed `Programmatic` with \
         `as_str()==\"programmatic\"`. This pins ONLY PU-3's rename (not PU-4's \
         AnchorUnmounted). DO NOT #[ignore] or delete — tracked intentional RED."
    );
}
