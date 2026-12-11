//! Mounted hover-dwell contract: a real runtime-owned target, ordinary timer
//! and detached widget paint path must emit tooltip text only after the dwell.
//! The PRE-DELAY / POST-DELAY / HOVER-AWAY op-stream assertions remain intact.
#![forbid(unsafe_code)]

#[path = "../support/mounted_tooltip_fixture.rs"]
mod tooltip_fixture;
use tooltip_fixture::MountedTooltipFixture;

use std::time::{Duration, Instant};

use openapp_geo::{Point, Size};
use openapp_signals::SignalScope;

// GREENFIELD: `TooltipOverlay` / `Tooltip` do not exist yet. This `use`
// is the compile-RED gap — it greens when the button-extras tooltip card
// adds the `Tooltip` primitive + the `openapp-widgets` re-export. (The
// umbrella re-export — the OTHER public-surface site this card must wire
// — is pinned by the source-presence guards
// `tooltip_reexported_at_umbrella_top_level` /
// `tooltip_in_umbrella_prelude_block` below, so a widgets-only add cannot
// false-green the full public-surface contract.)

#[allow(unused_imports)]
use crate::common;
use common::{on_main, PaintCall};

// ── The hover-dwell delay the tooltip waits before showing. The witness
//    straddles it: SHORT (< delay) must NOT show; LONG (>= delay) must
//    show. Concrete values are deliberately well clear of the boundary so
//    the assertion is not flaky on the exact-equal edge. ────────────────
const TOOLTIP_DELAY: Duration = Duration::from_millis(500);
const SHORT: Duration = Duration::from_millis(100); // < delay → hidden
const LONG: Duration = Duration::from_millis(900); //  >= delay → shown

// ── The target the tooltip is registered against, and the full overlay
//    viewport it paints into. The hover point sits squarely inside the
//    target rect. ────────────────────────────────────────────────────
const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

fn target_rect() -> openapp_geo::space::Rect<openapp_geo::space::Local> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(100.0, 80.0),
        size: Size {
            width: 120.0,
            height: 32.0,
        },
    }
}

/// A point squarely inside [`target_rect`] (its centre).
fn point_inside_target() -> Point {
    let r = target_rect();
    Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

/// Render the ordinary mounted tree. The blank target scene emits no text,
/// so every recorded paragraph belongs to the actual Tooltip bubble.
fn tooltip_paragraphs(fixture: &mut MountedTooltipFixture) -> usize {
    fixture
        .paint_ops()
        .iter()
        .filter(|call| matches!(call, PaintCall::DrawParagraph { .. }))
        .count()
}

// SEAM-TEST-TAXONOMY: cell=button-extras×L4; kind=behavioral; mechanism=overlay-tooltip-hover-dwell-delay-gated-paint
#[test]
fn tooltip_paints_only_after_hover_delay_elapses() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Build the singleton overlay, set its viewport, and register
            // ONE target (text + its bounds). This is the self-managing
            // path: NO `dynamic`/`show` reactive node, NO `finalize(queue)`.
            let mut overlay = MountedTooltipFixture::new(
                VIEWPORT,
                TOOLTIP_DELAY,
                vec![(target_rect(), "Save changes")],
            );

            let t0 = Instant::now();
            overlay.advance(t0);

            // ── PRE-DELAY arm ──────────────────────────────────────────
            // Pointer enters the target at t0; advance the clock by SHORT
            // (< delay). The dwell timer has NOT elapsed → no bubble.
            overlay.hover(Some(point_inside_target()));
            overlay.advance(t0 + SHORT);
            assert_eq!(
                tooltip_paragraphs(&mut overlay),
                0,
                "PRE-DELAY: with the hover dwelling only {SHORT:?} (< delay \
                 {TOOLTIP_DELAY:?}), the tooltip overlay must NOT have painted \
                 its text bubble yet — the op-stream must record ZERO \
                 DrawParagraph. A tooltip that paints immediately (ignoring \
                 the dwell timer) re-REDs this (AP#18)."
            );

            // ── POST-DELAY arm ─────────────────────────────────────────
            // Same continuous hover; advance the clock to LONG (>= delay).
            // The dwell timer has elapsed → the bubble appears.
            overlay.advance(t0 + LONG);
            assert!(
                tooltip_paragraphs(&mut overlay) >= 1,
                "POST-DELAY: after the hover has dwelt {LONG:?} (>= delay \
                 {TOOLTIP_DELAY:?}) inside the target, the tooltip overlay \
                 MUST paint its registered text bubble — the op-stream must \
                 record at least one DrawParagraph. A paint body that never \
                 draws the bubble re-REDs this (AP#18)."
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=button-extras×L4; kind=behavioral; mechanism=overlay-tooltip-hover-away-resets-dwell-before-delay
#[test]
fn tooltip_does_not_paint_when_hover_leaves_before_delay() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut overlay = MountedTooltipFixture::new(
                VIEWPORT,
                TOOLTIP_DELAY,
                vec![(target_rect(), "Save changes")],
            );

            let t0 = Instant::now();
            overlay.advance(t0);

            // Pointer enters the target at t0, then LEAVES before the
            // delay elapses (the dwell is interrupted, the timer resets).
            overlay.hover(Some(point_inside_target()));
            overlay.advance(t0 + SHORT); // still pre-delay; nothing shown
            overlay.hover(None); // hover moves off the target

            // Even after a LONG tick, the bubble must NOT appear — the
            // dwell never completed for any registered target.
            overlay.advance(t0 + LONG);
            assert_eq!(
                tooltip_paragraphs(&mut overlay),
                0,
                "HOVER-AWAY: the pointer left the target before the delay \
                 elapsed, so the dwell timer reset — the tooltip overlay must \
                 NOT paint any text bubble even after a {LONG:?} tick. The \
                 op-stream must record ZERO DrawParagraph. A tooltip whose \
                 dwell is not reset on hover-leave re-REDs this (AP#18)."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────
// Public-surface source-presence guards (the new-widget public-surface
// idiom). These pin the umbrella re-export at BOTH distinct sites: the
// top-level `pub use openapp_widgets::{...}` blocks AND the `pub mod
// prelude { ... }` block body. Comments are stripped before matching so a
// mention in a `//` comment (e.g. the STALE deferral notes in button.rs /
// avatar.rs, were they to migrate) does not count. The prelude body is
// EXTRACTED and checked on its own, so a top-level-only re-export cannot
// false-green the prelude guard.
// ─────────────────────────────────────────────────────────────────────

/// Read the umbrella crate's `lib.rs`, comment-stripped (whole-line `//`
/// comments removed), so source-presence checks pin REAL `pub use` lines,
/// not prose.
fn umbrella_lib_rs_no_comments() -> String {
    let src = include_str!("../../../openapp/src/lib.rs");
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n")
}

/// Extract just the body of the umbrella `pub mod prelude { ... }` block
/// so a top-level re-export elsewhere in the file cannot satisfy the
/// prelude guard.
fn umbrella_prelude_body() -> String {
    let src = umbrella_lib_rs_no_comments();
    let start = src
        .find("pub mod prelude")
        .expect("umbrella lib.rs must declare `pub mod prelude`");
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
fn tooltip_reexported_at_umbrella_top_level() {
    let src = umbrella_lib_rs_no_comments();
    assert!(
        src.contains("TooltipOverlay"),
        "P64 WITNESS (public-surface, INTENDED RED until button-extras lands the umbrella \
         re-export): the umbrella crate `crates/openapp/src/lib.rs` must re-export \
         `TooltipOverlay` from `openapp_widgets` at the top level (a \
         `pub use openapp_widgets::{{...}}` block)."
    );
}

#[test]
fn tooltip_in_umbrella_prelude_block() {
    let prelude = umbrella_prelude_body();
    assert!(
        prelude.contains("TooltipOverlay"),
        "P64 WITNESS (public-surface, INTENDED RED until button-extras lands the prelude \
         re-export): the umbrella `pub mod prelude {{ ... }}` block body must carry \
         `TooltipOverlay` so `use openapp::prelude::*;` reaches it. A top-level-only re-export \
         does NOT satisfy this — the prelude body is extracted and checked on its own."
    );
}
