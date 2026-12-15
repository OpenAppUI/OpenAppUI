//! CARD A7 — the text family (`text_field` / `text_area` / `rich_text_field` /
//! `rich_text_area` / `text`) adopts the standardized PROPERTIES-axis trait
//! [`Styled`], replacing their ad-hoc per-widget builders.
//!
//! These witnesses pin the CARD CONTRACTS (band-aid-immune, relationship-level),
//! NOT absolute pixels:
//!
//!   * **Trait adoption** — all five builder-facing types implement [`Styled`]
//!     (a compile-time generic bound; a band-aid that only *added the method
//!     names* back as inherent copies would not satisfy the bound).
//!   * **`font_size` stays reactive** — a bound `Signal<f32>` written through the
//!     standardized `font_size` builder is stored as a live [`MaybeSignal`] whose
//!     `.get()` tracks the signal (the pre-A7 reactive capability, preserved).
//!   * **New properties resolve — the "style one, theme all" asymmetry closes** —
//!     a per-instance `background` on ONE field is stored while a sibling's is
//!     `None`, and — the load-bearing proof — the styled field's chrome fill
//!     actually PAINTS that background through the resolver, while the unstyled
//!     sibling paints the theme's (a band-aid that dropped `props.background` on
//!     the paint path would fail this).
//!   * **Resolution order honored against the sub-theme slot** — an unset RESET
//!     property paints the resolved `TextFieldTheme` slot value (byte-identical to
//!     pre-A7), a set one WINS.
//!
//! The exact resolved PIXELS are pinned separately by the ~400 paint goldens +
//! the A7 before/after framedump (sha256-identical); these witnesses pin the
//! WIRING and the reactive capability, which a golden cannot express.

#![allow(clippy::float_cmp)]

use std::num::NonZeroU64;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::{ComputedStyle, StyleProps, Styleable};
use openapp_text::{EditHistory, RichStyle, StyledString};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{
    column, rich_text_area, rich_text_field, text, text_area, text_field, Styled,
};

use crate::common::on_main;

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 300.0,
};

/// A deliberately off-theme fill so a chrome background carrying it is
/// unambiguous — no default `TextFieldTheme` palette produces this exact color.
const WITNESS_BG: Color = Color::rgba(7, 131, 89, 255);

fn eh(s: &str) -> EditHistory<openapp_text::GapBuffer> {
    EditHistory::new(openapp_text::GapBuffer::from(s.to_string()))
}

fn styled(s: &str) -> StyledString {
    StyledString::with_text(s, RichStyle::plain())
}

// ── Trait adoption: a compile-time proof all five builder types are `Styled`.
// A generic bound cannot be satisfied by inherent methods of the same name —
// only a real `impl Styled`.
fn assert_styled<T: Styled>(w: T) -> T {
    w
}

#[test]
fn a7_all_five_builders_impl_styled() {
    on_main(|| {
        // If any of the five did not `impl Styled`, this file would not compile.
        let _ = assert_styled(text_field(eh("x")));
        let _ = assert_styled(text_area(eh("x")));
        let _ = assert_styled(rich_text_field(styled("x")));
        let _ = assert_styled(rich_text_area(styled("x")));
        let _ = assert_styled(text("x"));
        // And the standardized RESET/INHERITED builders are reachable through the
        // trait on every one (same names, same `Into<MaybeSignal>` bound).
        let _ = text_field(eh("x"))
            .background(Paint::Solid(WITNESS_BG))
            .font_size(18.0);
        let _ = text_area(eh("x"))
            .background(Paint::Solid(WITNESS_BG))
            .color(WITNESS_BG);
        let _ = rich_text_field(styled("x"))
            .corner_radius(2.0)
            .font_size(18.0);
        let _ = rich_text_area(styled("x")).background(Paint::Solid(WITNESS_BG));
        let _ = text("x").font_size(18.0).color(WITNESS_BG);
    });
}

// ── `font_size` stays reactive on all five: the standardized builder stores a
/// The widget's DECLARED base slot — the one storage the property builders and
/// `.style(..)` write (empty when the widget declared nothing).
fn declared(w: &impl Styleable) -> StyleProps {
    w.style_slots().base.clone().unwrap_or_default()
}

// live `MaybeSignal` whose `.get()` tracks a bound `Signal<f32>` write.
#[test]
fn a7_font_size_stays_reactive_all_five() {
    on_main(|| {
        macro_rules! check {
            ($w:expr) => {{
                let sig = Signal::new(13.0_f32);
                let w = $w.font_size(sig.clone());
                let declared = declared(&w);
                let ms = declared
                    .font_size
                    .as_ref()
                    .expect("font_size builder must store the property");
                assert_eq!(
                    ms.get(),
                    openapp_style::FontSize::Px(13.0),
                    "reads the bound signal's value"
                );
                sig.set(31.0);
                assert_eq!(
                    ms.get(),
                    openapp_style::FontSize::Px(31.0),
                    "a Signal write must be observable through the stored MaybeSignal \
                     (font_size reactivity preserved by the trait migration)"
                );
            }};
        }
        check!(text_field(eh("x")));
        check!(text_area(eh("x")));
        check!(rich_text_field(styled("x")));
        check!(rich_text_area(styled("x")));
        check!(text("x"));
    });
}

// ── The "style one, theme all" asymmetry closes: a per-instance RESET property
// is stored on the styled instance and ABSENT on an unstyled sibling.
#[test]
fn a7_reset_property_asymmetry_is_per_instance() {
    on_main(|| {
        let styled_f = text_field(eh("x"))
            .background(Paint::Solid(WITNESS_BG))
            .corner_radius(1.5);
        let plain_f = text_field(eh("x"));
        assert!(
            declared(&styled_f).background.is_some(),
            "the styled field carries its per-instance background"
        );
        assert!(
            declared(&styled_f).corner_radius.is_some(),
            "the styled field carries its per-instance corner_radius"
        );
        assert!(
            declared(&plain_f).background.is_none(),
            "the sibling declares NO background — it must fall to the theme slot \
             (the asymmetry the family lacked before A7)"
        );
        assert!(
            declared(&plain_f).corner_radius.is_none(),
            "the sibling declares NO corner_radius — it must fall to the theme slot"
        );
    });
}

// ── Mount a text_field (chrome painted), paint once through the MockPainter,
// and return every recorded rect-fill paint. No skia — pure recording.
fn chrome_fill_paints<W: Widget + 'static>(build: impl FnOnce() -> W) -> Vec<Paint> {
    openapp_text::install_default_text_model_registry_factory();
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x_A7_01).unwrap()));
    let root: Box<dyn Widget> =
        runtime.scope_run(|| Box::new(column().child(column().child(build()))));
    runtime.set_theme(ComputedStyle::root_default());
    let (root_id, _h) = runtime.insert_dyn_scoped(root);
    runtime.set_root(root_id);
    runtime.layout(VIEWPORT);
    let mut painter = MockPainter::new();
    runtime.paint(&mut painter as &mut dyn Painter);
    painter
        .rect_fill_calls()
        .map(|(_rect, p): (Rect, &Paint)| p.clone())
        .collect()
}

fn paints_witness_bg(paints: &[Paint]) -> bool {
    paints.iter().any(|p| match p {
        Paint::Solid(c) => *c == WITNESS_BG,
        _ => false,
    })
}

// ── THE LOAD-BEARING RESOLUTION PROOF: a per-instance `.background()` actually
// reaches the chrome fill through the resolver, while an unstyled sibling paints
// the theme slot (which is NOT the witness color). A band-aid that stored the
// property but dropped it on the paint path would fail the first assert; a
// band-aid that always painted the widget property would fail the second.
#[test]
fn a7_per_instance_background_paints_and_theme_paints_otherwise() {
    on_main(|| {
        let styled_paints = chrome_fill_paints(|| {
            text_field(eh("hello"))
                .background(Paint::Solid(WITNESS_BG))
                .build()
        });
        assert!(
            paints_witness_bg(&styled_paints),
            "a per-instance `.background(Paint::Solid(WITNESS_BG))` MUST reach the chrome fill \
             through `resolve_reset` (the resolved paint, not just stored state)"
        );

        let plain_paints = chrome_fill_paints(|| text_field(eh("hello")).build());
        assert!(
            !paints_witness_bg(&plain_paints),
            "an unstyled field must paint the resolved TextFieldTheme slot \
             background, NEVER the per-instance witness color (byte-identical to \
             pre-A7: the slot is the only theme path for a RESET property)"
        );
        assert!(
            !plain_paints.is_empty(),
            "the unstyled field must still paint its themed chrome pill"
        );
    });
}
