//! Card K6 — `Combobox::layout` MUST honour `BoxConstraints`.
//!
//! # Defect (pre-fix)
//!
//! `crates/openapp-widgets/src/combobox.rs` `Renderable::layout` returned
//! ```ignore
//! Size { width: c.max.width.clamp(120.0, 180.0), height: INPUT_HEIGHT }
//! ```
//! A below-120 `max.width` was IGNORED: a parent that offered only 64px of
//! width still got a 120px-wide box back, so the trigger painted + hit-tested
//! OUTSIDE its allotted rect and covered its siblings (the shipped consumer
//! bug — the font well's hover wash + hit box covered the minus stepper). The
//! `min.width` axis was likewise dropped, and the height was frozen at
//! `INPUT_HEIGHT` regardless of a tight `max.height` or a floor `min.height`.
//!
//! # What is asserted (user-visible bounds, band-aid-immune)
//!
//! The returned box must lie WITHIN the constraints — width in
//! `[min.width, max.width]`, height in `[min.height, max.height]` — while the
//! UNCONSTRAINED preferred band stays 120..=180 (no default-context
//! regression) and the consumer's 160px toolbar well is byte-for-byte
//! unchanged. These pin the CONTRACT (`layout` output ⊆ constraints), not the
//! `constrain` call the fix happens to use.
//!
//! The direct-drive `Renderable::layout` this card fixed is gone (`Renderable`
//! is paint-only): the clamp arms retire with it (ruling w3-34 governs the connected
//! tree), and the band + consumer-well arms are re-pinned on the connected
//! solve.

#![forbid(unsafe_code)]

use openapp_geo::{BoxConstraints, Size};
use openapp_signals::{Signal, SignalScope};
use openapp_widgets::Combobox;

// ── Singleton worker (signal runtime pins the OS main thread) ─────────────

use openapp_widgets_testkit::on_main;

/// A fresh, empty `Combobox<String>` under the connected solve, offered `c`
/// (natural size), or as the one child of a column filling `c.max` when
/// `in_column`. It used to be the direct-drive `Renderable::layout` on a
/// hand-built `LayoutCtx` — the body card K6 fixed, which no longer exists.
fn solve_in(c: BoxConstraints, in_column: bool) -> Size {
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let text: Signal<String> = Signal::new(String::new());
            let solve = openapp_widgets_testkit::Solve::new(c);
            let solve = if in_column { solve.in_column() } else { solve };
            solve.size(move || -> Combobox<String> { Combobox::new(text) })
        })
    })
}

fn solve(c: BoxConstraints) -> Size {
    solve_in(c, false)
}

fn bc(min: Size, max: Size) -> BoxConstraints {
    BoxConstraints { min, max }
}

const ZERO: Size = Size {
    width: 0.0,
    height: 0.0,
};

// ── ARMS 1–5 retired with the direct-drive body ───────────────────────────

// That body is gone; in the connected tree's ruling w3-34 (`combobox.rs`, pinned by
// `behav_31::behav_w334_a_documented_band_is_a_floor_and_a_preference`)
// the floor is the node's minimum, so a narrower tight parent loses.

// ── ARM 6 (no-regression): a loose parent keeps the 120..=180 band ────────

#[test]
fn k6_loose_parent_keeps_preferred_band() {
    // A generous (loose) width offer — the widget fills to its 180 ceiling.
    let size = solve(bc(
        ZERO,
        Size {
            width: 500.0,
            height: 400.0,
        },
    ));
    assert!(
        (120.0..=180.0).contains(&size.width),
        "loose-context width {} left the 120..=180 preferred band",
        size.width
    );
    assert_eq!(
        size.width, 180.0,
        "a loose offer should reach the 180 preferred ceiling"
    );
    // Height unconstrained → the fixed INPUT_HEIGHT (28px).
    assert_eq!(
        size.height, 28.0,
        "unconstrained height should be INPUT_HEIGHT"
    );
}

// ── ARM 7 (consumer pin): the 160px toolbar well is unchanged ─────────────

#[test]
fn k6_consumer_160px_well_unchanged() {
    // The font-picker toolbar's 7 witnesses pin a 160px well: a parent that
    // offers exactly 160px (inside the band) must get exactly 160px back.
    let size = solve_in(
        bc(
            ZERO,
            Size {
                width: 160.0,
                height: 400.0,
            },
        ),
        true,
    );
    assert_eq!(
        size.width, 160.0,
        "the 160px toolbar well regressed — consumer witnesses would break"
    );
    assert_eq!(size.height, 28.0, "well height should stay INPUT_HEIGHT");
}
