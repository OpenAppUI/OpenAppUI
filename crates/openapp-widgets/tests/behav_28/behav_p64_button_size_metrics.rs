//! INTENTIONAL RED — EXPECTED TO FAIL until phase6.4-ProAppStructural
//! button-extras (card p64-16, the `.size(ControlSize)` builder + the
//! `ControlSize { Small, Medium, Large }` enum threaded into the
//! intrinsic-size + paint-padding levers).
//!
//! # What this pins (band-aid-immune, BEHAVIORAL — REAL computed bounds from
//!   the production `Renderable::layout` solve + REAL MockPainter label-origin)
//!
//! WIDGETS.md / the catalog `button-extras` row specifies a presentational
//! size scale on `Button`: a `ControlSize` enum (`Small` / `Medium` / `Large`)
//! selected via a `.size(...)` consuming builder, where a larger size means
//! larger padding (and therefore a larger laid-out control) for the SAME
//! label. This witness drives the GENUINE production layout path — NEVER a
//! return-value / config-getter / trace / `NextWake` proxy — and asserts the
//! contract on the REAL resolved `Size` the parent flex/row would allocate
//! against:
//!
//! ## Observable A — RESOLVED SIZE (the headline, band-aid-immune bounds)
//!
//! For ONE identical label rendered under ONE identical loose
//! `BoxConstraints`, the `Size` returned by `Renderable::layout`
//! (`crates/openapp-widgets/src/button.rs:1248`) must be STRICTLY GREATER for
//! `ControlSize::Large` than for `ControlSize::Small` on BOTH axes:
//!
//!   - `large.width  > small.width`  — the larger horizontal padding box
//!     (the `+12.0/+12.0` h-pad lever in `button_intrinsic_from_label_size`,
//!     `button.rs:415-420`, scaled by `self.size`); AND
//!   - `large.height > small.height` — the larger vertical padding box
//!     (the `+6.0/+6.0` v-pad lever, same helper).
//!
//! The resolved `Size` is the production-computed bounds the runtime's
//! flex/row solver consumes — the very number that drives on-screen control
//! geometry. A `.size()` that stored the enum but did NOT thread it into the
//! `button_intrinsic_from_label_size` padding box (the AP#18 band-aid) would
//! collapse `small == large` → this assertion re-REDs. There is NO
//! "padding getter" on `Button` to proxy against; the observable is the
//! genuine `layout()`-resolved geometry.
//!
//! ## Observable B — PAINTED LABEL ORIGIN (corroborating MockPainter op-stream)
//!
//! When painted through the REAL production `Renderable::paint`
//! (`button.rs:1109-1112`, the `label_origin` padding read), a `Large`
//! button's label paragraph is drawn at a LARGER x-offset from the button's
//! origin than a `Small` button's — the same `self.size`→padding lever feeds
//! BOTH `layout` and `paint`, so the painted label origin shifts in lockstep
//! with the resolved width. Read from the MockPainter `DrawParagraph` origin
//! (the captured vector op-stream the painter recorded), NOT a getter.
//!
//! # Why these are band-aid-immune
//!
//! Observable A reads the production `Renderable::layout` return — but it is
//! NOT a "return-value proxy" in the AP#15-forbidden sense: it is the resolved
//! *computed bounds* (the spec-mandated downstream geometry), the same number
//! the live flex solver lays the control out against. The padding levers it
//! measures are the EXACT constants `paint` also reads, so a `layout`-only
//! band-aid is caught by Observable B and a `paint`-only band-aid is caught by
//! Observable A. Storing the field without threading it into EITHER lever
//! leaves `small == large` and `origin_small == origin_large`.
//!
//! # Why this is RED on `main` right now (the gap)
//!
//! There is NO `ControlSize` enum and NO `Button::size(...)` builder anywhere
//! under `crates/openapp-widgets/src` — only a STALE doc comment naming the
//! deferred primitive at `crates/openapp-widgets/src/button.rs:51`
//! ("`ControlSize` enum ... upstream primitive"). The
//! `button_intrinsic_from_label_size` helper (`button.rs:415-420`) hardcodes
//! the `+12.0` h-pad / `+6.0` v-pad with no size lever, and `paint`'s
//! `label_origin` (`button.rs:1109`) reads only `computed.padding`. So
//! `use openapp_widgets::ControlSize;` and `Button::new(..).size(..)` do not
//! resolve — this file fails to COMPILE against `main`, which is RED for the
//! right reason: the spec'd public surface genuinely does not exist yet.
//! Once p64-16 adds the `ControlSize` enum + the `.size()` builder (field
//! defaulting to `Medium`) + threads `self.size` into a
//! `size -> (h_pad, v_pad, font_scale)` lookup consumed by BOTH
//! `button_intrinsic_from_label_size`/the `layout` path AND `paint`'s
//! `label_origin`, AND re-exports `ControlSize` from
//! `crates/openapp-widgets/src/lib.rs` (next to the existing
//! `pub use button::{... Button, ButtonVariant, IconPosition ...}`), this
//! file compiles and both observables flip GREEN.
//!
//! # AP#18 revert-replay (verified by the execution maker)
//!
//! - Delete `enum ControlSize` / `fn size` from `src/button.rs` → this file
//!   fails to compile → re-RED.
//! - Revert the `self.size -> padding` threading so the helper ignores the
//!   size (Small and Large both use the `+12/+6` box) → Observable A's
//!   `large > small` strict-inequality collapses to `small == large` → re-RED,
//!   and Observable B's label-origin offset collapses to equality → re-RED.
//!
//! # Greenability trace
//!
//! p64-16 wires `Button { size: ControlSize (default Medium) }` + the
//! `.size(ControlSize) -> Self` builder + the `ControlSize` enum + the
//! `size -> (h_pad, v_pad, font_scale)` lookup threaded into
//! `button_intrinsic_from_label_size` (consumed by `Renderable::layout`,
//! `button.rs:1248`) AND `paint`'s `label_origin` padding (`button.rs:1109`),
//! plus the `pub use button::ControlSize` re-export. Each observable here is
//! reached by exactly that wiring — RED-for-right-reason AND
//! structurally-greenable by the named card.
//!
//! DO NOT delete this file, DO NOT add `#[ignore]`, DO NOT weaken/invert the
//! assertions. It is an executable acceptance gate for the button-extras
//! `.size()` wiring. Flip it GREEN only by landing the real p64-16 production
//! code.
//!
//! Registry:
//! `docs/build/phase6.4-ProAppStructural/INDEX.md` (RED-test registry).
//!
//! Run (single named target only — never the whole-crate suite, which carries
//! an intentional RED-spec backlog):
//!
//! ```text
//! export CARGO_TARGET_DIR=/tmp/p64-target
//! cd $WORKTREE
//! cargo test -p openapp-widgets --test behav_p64_button_size_metrics
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::{BoxConstraints, Size};
use openapp_widgets::{Button, ControlSize};

use common::{on_main, paint_into_mock, solved_size};

/// The identical label both size arms measure — a multi-char latin string so
/// the (size-independent) shaped-label width is non-trivial and the
/// padding-driven delta is the only thing varying between the two arms.
const LABEL: &str = "Save Changes";

/// A generously-loose constraint so neither arm is clamped by `c.constrain` —
/// each button resolves to its own intrinsic size, exposing the padding-driven
/// difference (the `large > small` contract is about the INTRINSIC box, not a
/// clamp).
fn loose() -> BoxConstraints {
    BoxConstraints {
        min: Size {
            width: 0.0,
            height: 0.0,
        },
        max: Size {
            width: f32::INFINITY,
            height: f32::INFINITY,
        },
    }
}

// ── Observable A — resolved Size is strictly greater for Large than Small. ──

#[test]
fn large_button_resolves_strictly_larger_bounds_than_small() {
    // `on_main` serializes every widget-test body onto ONE worker thread so the
    // main-thread-pinned `openapp-signals` runtime (touched via the reactive
    // label `Signal`) is not reached from cargo's parallel test threads — the
    // documented thread-affinity flake (task_7cb0d392). No assertion change.
    on_main(|| {
        let small = || Button::new(LABEL).size(ControlSize::Small);
        let large = || Button::new(LABEL).size(ControlSize::Large);

        let small_size = solved_size(loose(), small);
        let large_size = solved_size(loose(), large);

        // Larger size ⇒ larger horizontal padding box ⇒ strictly wider.
        assert!(
            large_size.width > small_size.width,
            "ControlSize::Large must resolve a STRICTLY WIDER control than \
             ControlSize::Small for the same label {LABEL:?}: large.width = {} \
             must be > small.width = {}. (The `self.size` -> h_pad lever in \
             `button_intrinsic_from_label_size` (button.rs:415-420), consumed \
             by `Renderable::layout` (button.rs:1248), is what produces this \
             delta — a `.size()` that stored the enum without threading it \
             into the padding box collapses these to equality.)",
            large_size.width,
            small_size.width,
        );

        // Larger size ⇒ larger vertical padding box ⇒ strictly taller.
        assert!(
            large_size.height > small_size.height,
            "ControlSize::Large must resolve a STRICTLY TALLER control than \
             ControlSize::Small for the same label {LABEL:?}: large.height = {} \
             must be > small.height = {}. (The `self.size` -> v_pad lever in \
             `button_intrinsic_from_label_size`, same helper.)",
            large_size.height,
            small_size.height,
        );
    });
}

// ── Observable B — painted label origin shifts in lockstep with the size. ───

#[test]
fn large_button_paints_label_at_larger_origin_offset_than_small() {
    on_main(|| {
        // **Button-label-centering amendment (2026-07-05).** The label is now
        // anchored at the content-box CENTER by default. Painting BOTH arms
        // into ONE shared fixed bounds
        // would make the size-driven padding CANCEL: for a centered label the
        // origin is `content_x + (content_w - ls.width)/2 = bounds.x +
        // (bounds.width - ls.width)/2` — the symmetric `pad_l`/`pad_r` drop
        // out, so `large.x == small.x`. That is correct centering behavior,
        // not a regression, so this observable now paints each arm into its
        // OWN HUG-FIT (intrinsic) bounds. In a hug-fit box `content_w ==
        // ls.width`, the centering delta is zero, and the label origin is
        // `bounds.origin + pad_l` — the Large arm's larger padding lever pushes
        // its label to a strictly larger origin than the Small arm's. The
        // size-lever contract is thus still observed through the REAL paint
        // `label_origin`, in lockstep with Observable A's resolved bounds.
        let small_build = || Button::new(LABEL).size(ControlSize::Small);
        let small = small_build();
        let large_build = || Button::new(LABEL).size(ControlSize::Large);
        let large = large_build();

        // Each arm's own intrinsic box, anchored at the same (0, 0) origin so
        // the captured origins are directly comparable.
        let small_size = solved_size(loose(), small_build);
        let large_size = solved_size(loose(), large_build);
        let small_bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: small_size,
        };
        let large_bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: large_size,
        };

        let small_mock = paint_into_mock(&small, small_bounds);
        let large_mock = paint_into_mock(&large, large_bounds);

        let small_origin = small_mock
            .paragraph_calls()
            .next()
            .map(|(o, _)| o)
            .expect("Small button must paint its label paragraph");
        let large_origin = large_mock
            .paragraph_calls()
            .next()
            .map(|(o, _)| o)
            .expect("Large button must paint its label paragraph");

        // The larger size's larger padding pushes the label origin further
        // along BOTH axes (the same `self.size` -> padding lever feeds paint's
        // `label_origin`, button.rs:1109-1112).
        assert!(
            large_origin.x > small_origin.x,
            "ControlSize::Large must paint its label at a LARGER x-offset than \
             ControlSize::Small (larger left padding): large.x = {} must be > \
             small.x = {}. (paint's `label_origin = bounds.origin + \
             padding.left` at button.rs:1109; the same `self.size` -> padding \
             lever that drives `layout`.)",
            large_origin.x,
            small_origin.x,
        );
        assert!(
            large_origin.y > small_origin.y,
            "ControlSize::Large must paint its label at a LARGER y-offset than \
             ControlSize::Small (larger top padding): large.y = {} must be > \
             small.y = {}.",
            large_origin.y,
            small_origin.y,
        );
    });
}
