//! P4.25 #LIFE-1 wiring-witness seam — Popup<W> Drop arm carve-out.
//!
//! Per `docs/build/phase4/p4-25-v23-ship-gate-behavioral-upgrade.md`
//! § 3 #LIFE-1, the spec called for `impl Drop for Popup<W>`. The
//! P4.25 maker investigated and observed that
//! `CommandPalette<I>::with_placeholder` /
//! `::with_max_visible_rows` deconstruct
//! `let CommandPalette { popup, .. } = self;` and MOVE `popup.content`
//! out by value to rewrap with a fresh `Popup<W>` on builder-chain
//! calls (see `crates/openapp-widgets/src/command_palette.rs:316,338`).
//! Rust forbids partial moves out of types that implement `Drop` —
//! adding `impl Drop for Popup<W>` would break this load-bearing move.
//!
//! The `PopupMount` payload (24-byte plain-data struct) inside
//! `RefCell<Option<PopupMount>>` has a canonical derived Drop; the
//! authoritative unmounter is `Runtime::pop_popup`. Per-widget Drop
//! for Popup is the defensive backup AND would cost the command-
//! palette builder chain.
//!
//! **Resolution.** The Toast/Tree arms of #LIFE-1 close per the
//! spec; the Popup arm is documented in `popup.rs` as an explicit
//! non-closure carve-out. This file pins the carve-out TWO ways
//! (capstone B2 — the original inline destructure of a Copy builder
//! field was VACUOUS: moving a Copy field out of a Drop-implementing
//! type copies and compiles fine, so it could never E0509):
//!
//! 1. `p4_25_popup_has_no_explicit_drop_impl` — AP#15 source-presence:
//!    reads `src/popup.rs`, strips comments, and asserts NO
//!    `impl Drop for Popup` item exists.
//! 2. The GENUINE E0509 witness lives in-crate (the field is
//!    `pub(crate)`): `popup.rs` `mod tests::
//!    p4_25_partial_move_of_non_copy_field` partial-moves the NON-Copy
//!    `on_dismiss: PopupDismissHandler` out of `Popup`, which stops
//!    compiling the moment an explicit `impl Drop for Popup` is added.
//!
//! Plus the implicit-Drop walk check (`RefCell`+`Cell` fields drop
//! cleanly on widget drop).
//!
//! # SEAM-TEST-TAXONOMY
//!
//! cell=D8 × L8; kind=wiring-witness; mechanism=Popup implicit-Drop
//! carve-out — no explicit `impl Drop for Popup` in source + Drop walks
//! RefCell fields cleanly.

use openapp_widget::{Popup, Widget};

use openapp_test_worker::on_main;

/// Minimal Widget stub for the Popup<W> content type parameter.
struct StubContent;

impl openapp_widget::Renderable for StubContent {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for StubContent {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        _ev: &openapp_platform::event::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        openapp_widget::EventResult::Ignored
    }

    fn type_name(&self) -> &'static str {
        "StubContent"
    }
}

#[test]
fn p4_25_popup_drop_runs_on_widget_drop_without_panic() {
    on_main(|| {
        let popup: Popup = Popup::new(StubContent);
        // Drop the popup — the IMPLICIT (derived) Drop walks the
        // RefCell<Option<PopupMount>> + Cell<bool> fields. Pre-P4.25
        // there was no explicit Drop either; the carve-out documented
        // in popup.rs confirms this is intentional.
        drop(popup);
    });
}

/// AP#15 source-presence witness (capstone B2 replacement for the old
/// vacuous Copy-field destructure): assert `popup.rs` contains NO
/// `impl Drop for Popup` item. Comments are stripped BEFORE matching so
/// the carve-out prose in `popup.rs` (which MENTIONS the spelling) can
/// never false-RED, and a commented-out impl can never false-GREEN the
/// inverse. The genuine E0509 compile witness (partial move of the
/// NON-Copy `pub(crate) on_dismiss` field) lives in-crate in
/// `popup.rs::tests::p4_25_partial_move_of_non_copy_field`.
#[test]
fn p4_25_popup_has_no_explicit_drop_impl() {
    let abs = format!("{}/src/popup.rs", env!("CARGO_MANIFEST_DIR"));
    let src =
        std::fs::read_to_string(&abs).unwrap_or_else(|e| panic!("p4-25 — cannot read {abs}: {e}"));
    let code = normalize_ws(&strip_comments(&src));
    assert!(
        !code.contains("impl Drop for Popup"),
        "p4-25 #LIFE-1 carve-out violated: an explicit `impl Drop for \
         Popup` appeared in crates/openapp-widget/src/popup.rs. The \
         carve-out (documented beside the Tooltip section of popup.rs) \
         intentionally leaves Popup with only the IMPLICIT field-walk \
         Drop so partial-move-out patterns keep compiling. If the Drop \
         impl is now intended, retire this witness + the in-crate \
         `p4_25_partial_move_of_non_copy_field` witness together with \
         the carve-out doc."
    );
}

/// Strip `//` line comments and (nesting-aware) `/* */` block comments so
/// prose mentions of the spelling cannot affect the match — the house
/// source-presence idiom (see
/// `tests/behav_p58_crossfade_no_leak_through_swaps.rs`).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse whitespace runs to single spaces so the match is robust to
/// rustfmt line-wrapping choices.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn p4_25_popup_needs_drop_witness() {
    on_main(|| {
        assert!(
            std::mem::needs_drop::<Popup>(),
            "Popup<W> must require Drop walking due to the implicit \
             Drop on RefCell<Option<PopupMount>> + Cell<bool> fields. \
             The carve-out in popup.rs documents the intentional \
             absence of an EXPLICIT impl Drop; the implicit walk \
             still runs."
        );
    });
}
