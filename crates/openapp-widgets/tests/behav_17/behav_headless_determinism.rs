//! **hu-11 — determinism check via `common::assert_deterministic`.**
//!
//! Two identical headless runs must paint identical frames — no wall-clock,
//! hash-order or uninitialised-state leak. The observable is genuine downstream
//! widget/pixel/bounds state, never the mechanism's own return value:
//!
//! - **(a) a deterministic settings-like root passes.** `column[button,
//!   text_field, slider]` driven by a fixed 12-step input script (click, type,
//!   Tab, Enter, drag) paints byte-identical frames across two fresh mounts —
//!   `assert_deterministic` returns cleanly. This proves the check does NOT
//!   false-positive on a genuinely deterministic tree (the synthetic clock does
//!   not advance under bare ticks, so caret phase / animation state coincide).
//!
//! - **(b) a planted non-deterministic root fails, naming a pixel.** A root
//!   that paints a `HashMap<u32, Color>` in ITERATION order (24 distinct-color
//!   entries, built from `RandomState` so the order differs per instance)
//!   makes the two runs paint different columns of colour. `assert_deterministic`
//!   PANICS, and the panic message names the first differing physical pixel.
//!   The precondition — that two independently-built maps really do iterate
//!   differently — is asserted first, so a passing (b) can never be vacuous.
//!
//! AP#18: reverting the production body of `assert_deterministic` (restoring the
//! no-op skeleton, keeping this witness) removes the frame comparison, so the
//! planted-nondeterminism run no longer panics → `(b)`'s `catch_unwind(...)
//! .is_err()` goes false → RED at its genuine assertion.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::collections::HashMap;

use common::{assert_deterministic, on_main};
use openapp_geo::{Size, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_platform::event::Key;
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_text::EditHistory;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};
use openapp_widgets::{button, column, text_field, Slider};

const WINDOW: Size = Size {
    width: 240.0,
    height: 180.0,
};

/// Number of distinct-colour cells the planted non-deterministic root paints.
/// 24 entries: two `RandomState` `HashMap`s iterating in the SAME order is
/// ~`1/24!` — the precondition guard catches the (never-observed) coincidence
/// loudly rather than letting `(b)` pass vacuously.
const CELLS: u32 = 24;

// ── (a) A deterministic settings-like root ───────────────────────────────────

/// The 12-step input script both `(a)` runs replay. Coordinate-/key-based only
/// (no captured per-instance `WidgetId`), so it drives the second mount exactly
/// as it drove the first.
fn settings_script(h: &mut HeadlessHarness<WidgetApp>) {
    let _ = h.click_at(openapp_geo::space::Point::new(120.0, 90.0)); // 1 — into the field band
    h.type_str("a"); // 2
    h.type_str("b"); // 3
    let _ = h.press_key(Key::Tab); // 4
    let _ = h.press_key(Key::Tab); // 5
    h.type_str("c"); // 6
    let _ = h.press_key(Key::Enter); // 7
    let _ = h.press_key(Key::Tab); // 8
    let _ = h.drag(
        openapp_geo::space::Point::new(20.0, 140.0),
        openapp_geo::space::Point::new(220.0, 140.0),
        3,
    ); // 9
    let _ = h.click_at(openapp_geo::space::Point::new(60.0, 24.0)); // 10 — the button band
    let _ = h.press_key(Key::Enter); // 11
    let _ = h.drag(
        openapp_geo::space::Point::new(220.0, 140.0),
        openapp_geo::space::Point::new(20.0, 140.0),
        2,
    );
    // 12
}

#[test]
fn deterministic_settings_root_passes_the_check() {
    on_main(|| {
        // `button` / `text_field` / `slider` — a small settings surface. The
        // field carries a caret (time-dependent blink) and the slider an
        // animatable thumb, so a wall-clock or animation-phase leak would show
        // as a pixel divergence; the synthetic clock staying at 0 keeps both
        // runs in the same phase.
        assert_deterministic(
            WINDOW,
            || {
                let field = text_field(EditHistory::new(openapp_text::GapBuffer::new())).build();
                column()
                    .child(button("Add"))
                    .child(field)
                    .child(Slider::new(Signal::new(3.0_f32)).range(0.0, 10.0))
            },
            settings_script,
        );
    });
}

// ── (b) A planted non-deterministic root ─────────────────────────────────────

/// Build the planted colour map: keys `0..CELLS`, each a DISTINCT colour (the
/// red channel strictly increases, so no two entries share a colour). Fresh
/// `HashMap` (default `RandomState`) each call → a per-instance iteration order.
fn planted_map() -> HashMap<u32, Color> {
    let mut m = HashMap::new();
    for k in 0..CELLS {
        // r strictly increasing (10, 19, 28, …) → all 24 colours distinct.
        let r = (10 + k * 9) as u8;
        let g = (k * 5) as u8;
        let b = (240 - k * 9) as u8;
        m.insert(k, Color::rgb(r, g, b));
    }
    m
}

/// A root whose paint depends on `HashMap` ITERATION order: it fills `CELLS`
/// equal-width vertical stripes left-to-right, the i-th stripe coloured by the
/// i-th ITERATED entry. Two instances built from `RandomState` iterate in
/// different orders → different colour at (almost) every column.
struct PlantedNonDeterministic {
    cells: HashMap<u32, Color>,
}

impl PlantedNonDeterministic {
    fn new() -> Self {
        Self {
            cells: planted_map(),
        }
    }
}

impl Renderable for PlantedNonDeterministic {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let n = self.cells.len().max(1) as f32;
        let cw = b.size.width / n;
        for (i, (_k, color)) in self.cells.iter().enumerate() {
            let rect = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(b.origin.x + (i as f32) * cw, b.origin.y),
                size: Size {
                    width: cw,
                    height: b.size.height,
                },
            };
            ctx.painter.fill_rect(rect, &Paint::Solid(*color));
        }
    }
}

impl Widget for PlantedNonDeterministic {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "PlantedNonDeterministic"
    }
}

#[test]
fn planted_nondeterministic_root_fails_the_check_naming_a_pixel() {
    on_main(|| {
        // Precondition: two independently-built maps really do iterate
        // differently — otherwise a passing test below would be vacuous.
        let order = |m: &HashMap<u32, Color>| m.keys().copied().collect::<Vec<_>>();
        assert_ne!(
            order(&planted_map()),
            order(&planted_map()),
            "precondition: two RandomState HashMaps must iterate in different \
             orders; if this fires the planted root is not actually \
             non-deterministic and (b) would pass vacuously"
        );

        // The check must PANIC — the two runs paint different colour columns.
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            assert_deterministic(WINDOW, PlantedNonDeterministic::new, |h| {
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            });
        }));
        let payload = caught.expect_err(
            "assert_deterministic must PANIC on a root whose paint depends on \
             HashMap iteration order (the two runs paint different columns of \
             colour); it returned cleanly",
        );

        // The panic names a differing PIXEL (the genuine downstream observable),
        // not a bare 'frames differ'.
        let msg = payload
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| payload.downcast_ref::<&str>().copied())
            .unwrap_or("<non-string panic payload>");
        assert!(
            msg.contains("physical pixel"),
            "the determinism failure must name the first differing physical \
             pixel; panic message was: {msg:?}"
        );
    });
}
