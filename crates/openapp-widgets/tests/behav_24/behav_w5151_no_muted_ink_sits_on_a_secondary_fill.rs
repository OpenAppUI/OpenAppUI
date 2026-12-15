//! Card `w5-151` (R4, D4) — no muted ink sits on a `secondary` fill.
//!
//! The `on_background_muted` role is measured against the page and the
//! surfaces; on the neutral `secondary` fill it clears only 4.41:1 (dark) and
//! 3.95:1 (graphite) — under the 4.5:1 text bar. A secondary ink ON that fill is
//! `defaults::muted_ink(theme, GroundRole::Secondary)` (the fill's own ink at the
//! muted strength), never the page's grey role.
//!
//! The pairs are the painters' own, read at runtime — no list of sites: every
//! widget of the w5-131 roster, on a fixed ground, in the light and the dark
//! host, is rendered three times — stock, with the `on_background_muted` role
//! moved to a probe colour, and with the `secondary` role moved to another. A
//! pixel that BOTH probes move is the muted ink blended over the secondary fill
//! (an antialiased glyph edge over its ground): muted ink on a secondary fill.
//! The probes are colours no stock role paints. Each finding names the widget,
//! the host and the pixel count.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use openapp_paint::Color;
use openapp_style::{defaults, ColorRole, GroundRole, Theme, ThemeColor};
use openapp_widget::{Styled, Widget};
use openapp_widgets::{container, text};

use super::behav_w5131_a_theme_change_reaches_every_look::{grounded, roster, setup, Build};
use crate::common::on_main;

/// The muted role's probe — a saturated green no stock role paints.
const MUTED_PROBE: Color = Color::rgb(0x13, 0xF7, 0x2B);
/// The secondary role's probe — a saturated magenta no stock role paints.
const SECONDARY_PROBE: Color = Color::rgb(0xF1, 0x0B, 0xD3);

fn moved(a: &[u8], b: &[u8]) -> Vec<bool> {
    a.chunks(4)
        .zip(b.chunks(4))
        .map(|(x, y)| x[..3].iter().zip(&y[..3]).any(|(p, q)| p.abs_diff(*q) > 2))
        .collect()
}

/// The pixels of `build` (in `host`, on the fixed ground) that move with BOTH
/// probes, and whether each probe reached any pixel.
fn muted_over_secondary(build: Build, host: &Theme) -> (usize, bool, bool) {
    let base = grounded(build, host, None);
    let mut m = host.clone();
    m.on_background_muted = MUTED_PROBE;
    let mut s = host.clone();
    s.secondary = SECONDARY_PROBE;
    let by_muted = moved(&base, &grounded(build, &m, None));
    let by_secondary = moved(&base, &grounded(build, &s, None));
    let both = by_muted
        .iter()
        .zip(&by_secondary)
        .filter(|(a, b)| **a && **b)
        .count();
    (
        both,
        by_muted.iter().any(|b| *b),
        by_secondary.iter().any(|b| *b),
    )
}

fn findings() -> (Vec<String>, usize, usize) {
    setup();
    let (mut out, mut muted_rows, mut secondary_rows) = (Vec::new(), 0, 0);
    for r in roster() {
        for host in [Theme::light(), Theme::dark()] {
            let look = if host.is_dark() { "dark" } else { "light" };
            let (both, muted, secondary) = muted_over_secondary(r.build, &host);
            muted_rows += usize::from(muted);
            secondary_rows += usize::from(secondary);
            if both > 0 {
                out.push(format!(
                    "{} ({look}): {both} px are the muted ink over the secondary fill — read `defaults::muted_ink(theme, GroundRole::Secondary)` there",
                    r.name
                ));
            }
        }
    }
    (out, muted_rows, secondary_rows)
}

// SEAM-TEST-TAXONOMY: cell=THEME × L8; kind=guard; mechanism=w5-151 D4 — every w5-131 roster widget in the light and the dark host, on a fixed ground, rendered stock / with on_background_muted probed / with secondary probed: no pixel moves with BOTH probes (the muted role's ink blended over a secondary fill)
#[test]
fn no_muted_ink_sits_on_a_secondary_fill() {
    let (f, muted_rows, secondary_rows) = on_main(findings);
    assert!(
        muted_rows > 0,
        "precondition: the muted probe reaches some roster widget's pixels"
    );
    assert!(
        secondary_rows > 0,
        "precondition: the secondary probe reaches some roster widget's pixels"
    );
    assert!(
        f.is_empty(),
        "w5-151 D4 — muted ink on a secondary fill:\n  {}",
        f.join("\n  ")
    );
}

// SEAM-TEST-TAXONOMY: cell=THEME × L8; kind=control; mechanism=w5-151 D4 control — the arm discriminates: muted-role text on a secondary fill is found in both hosts; the fill's own muted ink (on_secondary at the muted strength) on the same fill is not
#[test]
fn the_arm_finds_muted_role_text_on_a_secondary_fill_and_not_the_fills_own_ink() {
    fn on_fill(ink: ThemeColor) -> Box<dyn Widget> {
        Box::new(
            container()
                .background(ColorRole::Secondary)
                .padding(8.0)
                .body(Styled::color(text("Muted words on the neutral fill"), ink)),
        )
    }
    let stray: Build = || on_fill(ColorRole::OnBackgroundMuted.into());
    let own: Build = || on_fill(defaults::muted_ink(&Theme::light(), GroundRole::Secondary));
    on_main(move || {
        setup();
        for host in [Theme::light(), Theme::dark()] {
            let (both, muted, secondary) = muted_over_secondary(stray, &host);
            assert!(
                muted && secondary,
                "precondition: both probes reach the control's pixels"
            );
            assert!(
                both > 0,
                "the muted role's text on the secondary fill is found ({})",
                if host.is_dark() { "dark" } else { "light" }
            );
            let (both, _, secondary) = muted_over_secondary(own, &host);
            assert!(
                secondary,
                "precondition: the secondary probe reaches the control's fill"
            );
            assert_eq!(both, 0, "the fill's own muted ink is not the muted role");
        }
    });
}
