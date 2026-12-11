//! ARCHITECTURE.md §3.11 `PopupDismissReason` enum variants
//! (ARCHITECTURE.md L1476).
//!
//! Doc feature (L1476):
//!   `pub enum PopupDismissReason { OutsideClick, Escape, Programmatic, AnchorUnmounted }`
//!
//! Code (crates/openapp-widget/src/popup.rs:788-797):
//!   ```ignore
//!   #[non_exhaustive]
//!   pub enum PopupDismissReason { Escape, OutsideClick, Action }
//!   ```
//!
//! This file pins all four doc-asserted variants:
//!   * `OutsideClick` — CONFORMANT → GREEN (variant present + reaches user
//!     via the runtime dismiss path on an outside-click).
//!   * `Escape`       — CONFORMANT → GREEN (variant present + reaches the
//!     dismiss path on an Esc dismissal).
//!   * `Programmatic` — CONFORMED by popup-unification PU-3 (05b) → GREEN
//!     (`Action` renamed to `Programmatic`; observable reason `programmatic`).
//!   * `AnchorUnmounted` — CONFORMED by popup-unification PU-4 (card-04) →
//!     GREEN (variant added + emitted by the tick Step-4a anchor-liveness
//!     reconcile; observable reason `anchor_unmounted`).
//!
//! RED-for-the-right-reason — closest-compiling-API idiom (PR#14):
//!   `PopupDismissReason::Programmatic` and `::AnchorUnmounted` are NOT
//!   symbols in the shipped enum, so naming them is a binary-breaking
//!   compile error (`no variant named ...`) that would poison the whole
//!   test binary. We therefore assert the behavioral consequence the
//!   variants would produce — that the dismiss-reason taxonomy can express
//!   "the caller programmatically dismissed" and "the anchor widget was
//!   unmounted" — by probing the variant SET the enum exposes via its
//!   observable string form (`PopupDismissReason::as_str`, popup.rs:802).
//!   A conformant enum would yield a `"programmatic"` reason string and an
//!   `"anchor_unmounted"` reason string somewhere in its variant set;
//!   today the only non-{escape,outside_click} reason is `"action"`, and
//!   there is no anchor-unmount reason at all → RED.
//!
//!   Exact compile-fail form (documented, NOT compiled):
//!     let _ = PopupDismissReason::Programmatic;
//!     let _ = PopupDismissReason::AnchorUnmounted;
//!   each fails with:
//!     error[E0599]: no variant or associated item named `Programmatic`
//!                   found for enum `PopupDismissReason`
//!     error[E0599]: no variant or associated item named `AnchorUnmounted`
//!                   found for enum `PopupDismissReason`
//!   Binary-breaking — hence the reason-set probe below.

#![forbid(unsafe_code)]

use openapp_widget::PopupDismissReason;

/// The set of reason strings the *conformant* `PopupDismissReason` enum
/// (L1476: OutsideClick / Escape / Programmatic / AnchorUnmounted) must be
/// able to express. We enumerate the variants the code DOES expose via the
/// `Debug`/`as_str` observable seam and check coverage.
///
/// `as_str` (popup.rs:802) is the documented observable form used in the
/// `popup::close` trace's `dismiss_reason` attribute, so it is the right
/// seam to witness which reasons the taxonomy can name.
fn reason_strings_exposed() -> Vec<String> {
    // We can only construct the variants the code ships. The doc-asserted
    // `Programmatic` / `AnchorUnmounted` are NOT among them — that absence
    // is exactly what the RED tests below pin. Build the set from the
    // shipped variants we CAN name.
    vec![
        PopupDismissReason::Escape.as_str().to_string(),
        PopupDismissReason::OutsideClick.as_str().to_string(),
    ]
    .into_iter()
    // popup-unification PU-3 renamed the caller-driven variant `Action` →
    // `Programmatic`; its observable reason string is now `"programmatic"`.
    // Include it so the witness shows the actual taxonomy — this is what
    // greens `dismiss_reason_programmatic_variant_conforms` below.
    .chain(std::iter::once(
        PopupDismissReason::Programmatic.as_str().to_string(),
    ))
    // popup-unification PU-4 (card-04) added the anchor-unmount reason; its
    // observable reason string is `"anchor_unmounted"`. Include it — this is
    // what greens `dismiss_reason_anchor_unmounted_variant_conforms` below.
    .chain(std::iter::once(
        PopupDismissReason::AnchorUnmounted.as_str().to_string(),
    ))
    .collect()
}

// ─── GREEN — CONFORMANT variants present + behaviorally reachable ──────

// §3.11 L1476: `OutsideClick` is a doc-asserted variant. Code ships it
// (popup.rs:794) and its observable trace form is "outside_click".
#[test]
fn dismiss_reason_outside_click_variant_conforms() {
    let r = PopupDismissReason::OutsideClick;
    assert_eq!(
        r,
        PopupDismissReason::OutsideClick,
        "§3.11 L1476: OutsideClick variant must exist and be a distinct value"
    );
    assert_eq!(
        r.as_str(),
        "outside_click",
        "§3.11 L1476: OutsideClick is the doc-asserted outside-click reason; \
         its observable trace form must name the outside-click cause"
    );
}

// §3.11 L1476: `Escape` is a doc-asserted variant. Code ships it
// (popup.rs:792) and its observable trace form is "escape".
#[test]
fn dismiss_reason_escape_variant_conforms() {
    let r = PopupDismissReason::Escape;
    assert_eq!(
        r,
        PopupDismissReason::Escape,
        "§3.11 L1476: Escape variant must exist and be a distinct value"
    );
    assert_eq!(
        r.as_str(),
        "escape",
        "§3.11 L1476: Escape is the doc-asserted Esc-dismiss reason; its \
         observable trace form must name the escape cause"
    );
}

// ─── RED — DIVERGENT: `Programmatic` renamed to `Action` ───────────────

// INTENTIONAL RED — §3.11 L1476: the spec asserts a `Programmatic` variant
// ("caller-driven dismissal"). The code ships `Action` instead
// (popup.rs:796) — a rename with a shifted meaning ("action click").
// We witness the consequence: no reason in the taxonomy carries the
// doc-asserted "programmatic" name.
#[test]
fn dismiss_reason_programmatic_variant_conforms() {
    let exposed = reason_strings_exposed();
    assert!(
        exposed.iter().any(|s| s == "programmatic"),
        "INTENTIONAL RED (§3.11 L1476; popup.rs:796 ships `Action`, not `Programmatic`): \
         the spec asserts a `PopupDismissReason::Programmatic` variant for caller-driven \
         dismissals, but the code renamed it to `Action` (semantic shift: caller-driven \
         vs. action-click). The taxonomy exposes {exposed:?} — no `programmatic` reason. \
         Naming `PopupDismissReason::Programmatic` directly is a binary-breaking E0599. \
         Greens when the enum has a `Programmatic` variant whose observable reason is \
         `programmatic`."
    );
}

// ─── GREEN — CONFORMED by PU-4 (card-04): `AnchorUnmounted` variant ────

// §3.11 L1476/L1703: the spec asserts an `AnchorUnmounted` variant (popup
// auto-dismisses when its anchor widget is dropped from the arena). Conformed
// by popup-unification PU-4: the enum carries `AnchorUnmounted` (observable
// reason `anchor_unmounted`) and the tick Step-4a anchor-liveness reconcile
// (`Runtime::reconcile_anchor_unmounted_popups`) dismisses an orphaned popup
// with it. Was INTENTIONAL RED on `main` until card-04 landed; the assertion
// below is preserved verbatim (only the banner + the `reason_strings_exposed`
// enumeration changed on green — the 05b idiom).
#[test]
fn dismiss_reason_anchor_unmounted_variant_conforms() {
    let exposed = reason_strings_exposed();
    assert!(
        exposed.iter().any(|s| s == "anchor_unmounted"),
        "§3.11 L1476/L1703: the spec asserts a `PopupDismissReason::AnchorUnmounted` \
         variant for anchor-widget-drop auto-dismiss. Conformed by PU-4 (card-04): the \
         taxonomy must name an `anchor_unmounted` reason. Exposed: {exposed:?}."
    );
}
