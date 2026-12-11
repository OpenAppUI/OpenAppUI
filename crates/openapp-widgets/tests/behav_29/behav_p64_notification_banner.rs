//! INTENTIONAL RED — EXPECTED TO FAIL until phase6.4-ProAppStructural
//! p64-09 (notification-banner).
//!
//! # What this pins (band-aid-immune, BEHAVIORAL — the real `MockPainter`
//!   op-stream emitted by the production `NotificationBanner::paint` body)
//!
//! WIDGETS.md §47 (docs/WIDGETS.md:2161-2202) specifies a page-level
//! `NotificationBanner` — an inline (in-content-flow) notification surface,
//! distinct from v0.1's window-level `Toast`. It carries a `message`, a
//! severity `level` that "selects icon + accent colour from the active
//! `Theme`" (§47 State Model, WIDGETS.md:2186), and a `visible: Signal<bool>`
//! that controls show/hide (`dismissible(true)` flips it to false). This
//! witness drives the GENUINE production paint path — `common::paint_into_mock`
//! runs the REAL `Renderable::paint` body into a recording `MockPainter`
//! (op-stream = `PaintCall`, mock.rs:31), routed through `common::on_main` so
//! the `visible` Signal read happens on the main-thread-pinned signals runtime
//! — and asserts the recorded op-stream (the genuine downstream paint output,
//! never a getter / return-value / trace / `NextWake` proxy):
//!
//! ## Observable (1) — MESSAGE
//!
//! The banner paints its `message`: the op-stream carries a
//! `PaintCall::DrawParagraph` with a NON-ZERO `intrinsic_size` (a shaped,
//! non-empty paragraph — `mock.rs:74`/`intrinsic_size` doubles as the
//! "paragraph is non-empty" indicator). A banner whose paint body never shapes
//! the message re-REDs this.
//!
//! ## Observable (2) — SEVERITY STYLING (the EXACT accent color)
//!
//! With `Severity::Warning`, the banner fills its background rounded-rect with
//! the EXACT severity-keyed accent color: a `PaintCall::FillRrect` whose
//! `paint` is `Paint::Solid(Theme::light().warning)` — the stock `warning` role is
//! `openapp_style::palette::WARNING_FILL` (`Color::rgb(0xFF, 0x9F, 0x0A)`),
//! the SAME accent the exported `Severity::Warning` keys for the sibling
//! `Badge` / `Toast` "ephemeral notification" surfaces (badge.rs:144). This is
//! band-aid-immune because it pins the SPECIFIC color, not "some fill": a paint
//! body that fills with a wrong / default / hard-coded color re-REDs. The
//! `Color` newtype (`Color(pub u32)`, `#[derive(PartialEq, Eq)]`) is compared
//! by value against the canonical palette constant.
//!
//! ## Observable (3) — DISMISS / HIDE (the `visible` gate)
//!
//! With the caller-owned `visible: Signal<bool>` set to FALSE, the production
//! paint body early-returns BEFORE recording any drawing primitive:
//! `common::painted_any_visible_primitive(&mock) == false` (zero non-empty
//! paragraph / non-zero-area fill / stroke / shadow). Flipping the SAME signal
//! to TRUE → `painted_any_visible_primitive(&mock) == true`. The gate reads the
//! real `visible` Signal value on every paint (the self-managing
//! RadioGroup/DisclosureGroup idiom — NOT a reactive-swap node; the react-gap
//! P0 fence). A banner that paints regardless of `visible` re-REDs the hidden
//! arm; one that never paints re-REDs the visible arm.
//!
//! # Why these are band-aid-immune
//!
//! Every assertion reads the recorded `MockPainter` op-stream captured AFTER
//! the production `Renderable::paint` body ran — the genuine downstream paint
//! output. There is no getter / boolean-return / trace proxy: a `DrawParagraph`
//! with non-zero intrinsic size is a really-shaped paragraph; a
//! `FillRrect { paint: Paint::Solid(col) }` carries the really-emitted fill
//! color; the visible-gate arm asserts the ABSENCE of any primitive (the AP#18
//! no-op revert shape).
//!
//! ## Why RED today (the gap, re-derived on b6253acc)
//!
//! There is NO `NotificationBanner` / `notification_banner(...)` anywhere under
//! `crates/openapp-widgets/src` (`grep -rn 'NotificationBanner\|notification_banner'
//! crates/openapp-widgets/src` is EMPTY), and nothing is re-exported from
//! `crates/openapp-widgets/src/lib.rs` (the `Badge`/`Severity` family export is
//! at lib.rs:498) nor the umbrella `crates/openapp/src/lib.rs` (top-level
//! pub-use blocks ~:701-879, `pub mod prelude` ~:1390). So
//! `use openapp_widgets::{notification_banner, NotificationBanner};` does NOT
//! COMPILE — a RED for the right reason: the production API surface is absent.
//! (`Severity` already exists — badge.rs:125, exported at lib.rs:498 — and its
//! `Warning` variant already keys `the `warning` role`, badge.rs:144, so
//! the banner reuses the SAME severity-accent identity.) Once the
//! notification-banner card adds the widget + the re-export, this compiles and
//! the three observables pass.
//!
//! ## Greens on
//!
//! phase6.4-ProAppStructural p64-09 (notification-banner):
//!   * NEW `crates/openapp-widgets/src/notification_banner.rs` defining
//!     `pub struct NotificationBanner` + the free fn
//!     `notification_banner(message: impl Into<MaybeSignal<String>>)`, with
//!     `.level(Severity)` / `.visible(Signal<bool>)` (+ `.dismissible` /
//!     `.icon` / `.action` / `.on_dismiss`) builders;
//!   * the `Renderable::paint` body: (a) the `visible.get()` early-return gate
//!     (the self-managing signal-read idiom — NOT a `dynamic`/`show` reactive
//!     node, the react-gap P0 fence); (b) the severity-keyed background
//!     `FillRrect` using the `Severity` → accent mapping (`Severity::Warning`
//!     → `the `warning` role`, the badge.rs:144 identity); (c) the
//!     message `DrawParagraph`;
//!   * `mod notification_banner;` + `pub use notification_banner::{
//!     notification_banner, NotificationBanner};` in
//!     `crates/openapp-widgets/src/lib.rs`, AND re-export from BOTH the
//!     top-level umbrella `pub use openapp_widgets::{ ... }` block AND the
//!     `pub mod prelude` block body in `crates/openapp/src/lib.rs` (the two
//!     DISTINCT umbrella surface sites — a top-level-only add must NOT
//!     false-green the prelude requirement; the prelude body is extracted and
//!     checked on its own below).
//!
//! ## AP#18 revert-replay (verified by the execution maker)
//!
//! - Revert the `visible.get()` early-return gate (always paint) → the
//!   hidden-banner arm records primitives → `painted_any_visible_primitive`
//!   becomes `true` for `visible == false` → Observable (3) re-REDs.
//! - Revert the severity-accent fill (or hard-code a wrong / default color) →
//!   the `FillRrect` no longer carries `Paint::Solid(the `warning` role)` →
//!   Observable (2) re-REDs.
//! - A no-op paint body (early `return` before any draw) → no `DrawParagraph`
//!   and no visible primitive → Observables (1) + (3, visible arm) re-RED.
//!
//! GREEN ⇔ the banner paints its message paragraph, fills its background with
//! the exact `Severity`-keyed accent, and honors the `visible` Signal gate.
//!
//! DO NOT delete, #[ignore], or weaken this test. Registry:
//! docs/build/phase6.4-ProAppStructural/INDEX.md.
//!
//! Run (single named target only — never the whole-crate suite, which carries
//! an intentional RED-spec backlog):
//!
//! ```text
//! export CARGO_TARGET_DIR=/tmp/p64-target
//! cargo test -p openapp-widgets --test behav_p64_notification_banner
//! ```

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::Paint;
use openapp_signals::{Signal, SignalScope};
use openapp_style::Theme;

// GREENFIELD: `notification_banner` / `NotificationBanner` do not exist yet.
// This `use` is the compile-RED gap — it greens when the notification-banner
// card adds the widget + the `openapp-widgets` re-export. `Severity` already
// exists (badge.rs:125; re-exported at lib.rs:498). (The umbrella re-export —
// the OTHER public-surface site this card must wire — is pinned by the
// source-presence guards `notification_banner_reexported_at_umbrella_top_level`
// / `notification_banner_in_umbrella_prelude_block` below, so a widgets-only
// add cannot false-green the full public-surface contract.)
use openapp_widgets::{notification_banner, NotificationBanner, Severity};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock, painted_any_visible_primitive, MockPainter, PaintCall};

// ── The bounds the banner paints into. Page-level banner sits inline in the
//    content flow — a wide, short band at the top of a page. ────────────────
const BANNER_W: f32 = 360.0;
const BANNER_H: f32 = 56.0;

fn bounds() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: BANNER_W,
            height: BANNER_H,
        },
    }
}

const MESSAGE: &str = "You have unsaved changes.";

/// `true` iff the op-stream carries a `DrawParagraph` with a non-zero
/// intrinsic size — i.e. the banner shaped + drew its (non-empty) message.
fn painted_nonempty_message(mock: &MockPainter) -> bool {
    mock.calls.iter().any(|c| match c {
        PaintCall::DrawParagraph { intrinsic_size, .. } => {
            intrinsic_size.width > 0.0 && intrinsic_size.height > 0.0
        }
        _ => false,
    })
}

/// `true` iff the op-stream carries a `FillRrect` whose fill paint is exactly
/// `Paint::Solid(want)` — the severity-keyed background accent. Pins the EXACT
/// color (`Color` is `Color(pub u32)` with `#[derive(PartialEq, Eq)]`), not
/// "some fill", so a wrong / default / hard-coded color re-REDs.
fn filled_rrect_with_exact_accent(mock: &MockPainter, want: openapp_paint::Color) -> bool {
    mock.calls.iter().any(|c| match c {
        PaintCall::FillRrect {
            paint: Paint::Solid(col),
            ..
        } => *col == want,
        _ => false,
    })
}

/// Build a `Severity::Warning` `NotificationBanner` whose `visible` Signal is
/// the supplied one, with the canonical message. Constructed INSIDE the active
/// `SignalScope` on the `on_main` worker so the `MaybeSignal<String>` message +
/// the `visible` Signal live on the signals runtime.
fn warning_banner(visible: Signal<bool>) -> NotificationBanner {
    notification_banner(MESSAGE)
        .level(Severity::Warning)
        .visible(visible)
}

/// Observable (1) MESSAGE + Observable (2) SEVERITY STYLING: a VISIBLE
/// `Severity::Warning` banner paints its message paragraph AND fills its
/// background rounded-rect with the exact `the `warning` role` accent.
#[test]
fn p64_notification_banner_paints_message_and_severity_accent() {
    let mock = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let visible = Signal::new(true);
            let banner = warning_banner(visible);
            paint_into_mock(&banner, bounds())
        })
    });

    // (1) MESSAGE — a non-empty paragraph was shaped + drawn.
    assert!(
        painted_nonempty_message(&mock),
        "P64 WITNESS (Observable 1, MESSAGE — INTENDED RED until the \
         notification-banner card lands NotificationBanner::paint): a visible \
         NotificationBanner must paint its message as a non-empty \
         DrawParagraph (non-zero intrinsic size). Calls: {:?}",
        mock.calls
    );

    // (2) SEVERITY STYLING — the background fill is EXACTLY the warning accent.
    let warning = Theme::light().warning;
    assert!(
        filled_rrect_with_exact_accent(&mock, warning),
        "P64 WITNESS (Observable 2, SEVERITY STYLING — INTENDED RED until the \
         notification-banner card maps Severity::Warning -> the `warning` role in \
         NotificationBanner::paint): a Severity::Warning banner must fill its \
         background rounded-rect with Paint::Solid(Theme::light().warning) = {:?}. \
         Pinning the EXACT color (not 'some fill') is band-aid-immune: a wrong / \
         default / hard-coded color re-REDs. Calls: {:?}",
        warning,
        mock.calls
    );
}

/// Observable (3) DISMISS / HIDE: with `visible` set to FALSE the paint body
/// records ZERO drawing primitives; flipping the SAME signal to TRUE makes
/// primitives appear. Drives the genuine `visible.get()` gate in the production
/// paint body (the self-managing signal-read idiom — NOT a reactive-swap node).
#[test]
fn p64_notification_banner_visible_signal_gates_all_drawing() {
    // HIDDEN: visible == false → no visible drawing primitive recorded.
    let hidden_mock = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let visible = Signal::new(false);
            let banner = warning_banner(visible);
            paint_into_mock(&banner, bounds())
        })
    });
    assert!(
        !painted_any_visible_primitive(&hidden_mock),
        "P64 WITNESS (Observable 3, HIDDEN arm — INTENDED RED until the \
         notification-banner card lands the visible.get() early-return gate in \
         NotificationBanner::paint): with visible == false the paint body must \
         record ZERO drawing primitives (no non-empty paragraph / non-zero-area \
         fill / stroke / shadow). A banner that paints regardless of `visible` \
         re-REDs this. Calls: {:?}",
        hidden_mock.calls
    );

    // VISIBLE: the SAME widget shape with visible == true → primitives present.
    let visible_mock = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let visible = Signal::new(true);
            let banner = warning_banner(visible);
            paint_into_mock(&banner, bounds())
        })
    });
    assert!(
        painted_any_visible_primitive(&visible_mock),
        "P64 WITNESS (Observable 3, VISIBLE arm): with visible == true the \
         banner must record at least one visible drawing primitive (the \
         severity-accent fill + the message paragraph). A no-op paint body \
         re-REDs this. Calls: {:?}",
        visible_mock.calls
    );
}

// ── PUBLIC-SURFACE source-presence guards: pin the dual umbrella re-export at
//    BOTH sites independently (the new-widget public-surface idiom). ──────────
//
// The `use openapp_widgets::{notification_banner, NotificationBanner};` at the
// top already requires the `openapp-widgets`-level re-export (lib.rs:498
// idiom). These source-presence guards additionally pin the UMBRELLA surface:
// the top-level `pub use openapp_widgets::{...}` re-export AND the umbrella
// `pub mod prelude` block body must BOTH carry `NotificationBanner` +
// `notification_banner`. The prelude body is EXTRACTED and checked on its own,
// so a top-level-only add cannot false-green the prelude guard. Comments are
// stripped before matching so a mention in a `//` comment does not count (the
// AP#15 source-presence idiom for a cross-crate re-export — the umbrella is a
// separate crate this test does not depend on).

/// Read the umbrella crate's `lib.rs`, comment-stripped (whole-line `//`
/// comments removed), so source-presence checks pin REAL `pub use` lines, not
/// prose.
fn umbrella_lib_rs_no_comments() -> String {
    let src = include_str!("../../../openapp/src/lib.rs");
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n")
}

/// Extract just the body of the umbrella `pub mod prelude { ... }` block so a
/// top-level re-export elsewhere in the file cannot satisfy the prelude guard.
fn umbrella_prelude_body() -> String {
    let src = umbrella_lib_rs_no_comments();
    let start = src
        .find("pub mod prelude")
        .expect("umbrella lib.rs must declare `pub mod prelude`");
    // Walk braces from the first `{` after the declaration to its match.
    let after = &src[start..];
    let open = after.find('{').expect("prelude block opening brace");
    let bytes = after.as_bytes();
    let mut depth = 0usize;
    let mut end = open;
    for (i, &b) in bytes.iter().enumerate().skip(open) {
        match b {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    end = i;
                    break;
                }
            }
            _ => {}
        }
    }
    after[open + 1..end].to_string()
}

#[test]
fn notification_banner_reexported_at_umbrella_top_level() {
    let src = umbrella_lib_rs_no_comments();
    assert!(
        src.contains("NotificationBanner"),
        "P64 WITNESS (public-surface, top-level — INTENDED RED until the \
         notification-banner card lands the umbrella re-export): the umbrella \
         crate `crates/openapp/src/lib.rs` must re-export `NotificationBanner` \
         from `openapp_widgets` at the top level (a `pub use \
         openapp_widgets::{{...}}` block)."
    );
    assert!(
        src.contains("notification_banner"),
        "P64 WITNESS (public-surface, top-level): the umbrella crate must also \
         re-export the `notification_banner` free fn at the top level."
    );
}

#[test]
fn notification_banner_in_umbrella_prelude_block() {
    let prelude = umbrella_prelude_body();
    assert!(
        prelude.contains("NotificationBanner"),
        "P64 WITNESS (public-surface, prelude — INTENDED RED until the \
         notification-banner card lands the prelude re-export): the umbrella \
         `pub mod prelude {{ ... }}` block body must carry `NotificationBanner` \
         so `use openapp::prelude::*;` reaches it. A top-level-only re-export \
         does NOT satisfy this — the prelude body is extracted and checked on \
         its own."
    );
    assert!(
        prelude.contains("notification_banner"),
        "P64 WITNESS (public-surface, prelude): the umbrella prelude block body \
         must also carry the `notification_banner` free fn."
    );
}
