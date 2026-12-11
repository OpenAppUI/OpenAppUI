//! **CARD B5 — the STATES axis on `Checkbox` / `Switch`, and the ONE shared
//! precedence across the family.**
//!
//! `Checkbox` and `Switch` gain the [`openapp_style::Styleable`] surface
//! (`.style()` / `.hover_style()` / `.focus_style()` / `.active_style()` /
//! `.disabled_style()`) over a ONE-`StyleSlots` carrier, resolved through the
//! SAME [`openapp_style::resolve_style_slots`] substrate `Button` / `TextField`
//! use. These witnesses pin, band-aid-immune through a REAL `Runtime::paint`:
//!
//!   * **nothing / property / slot / both** — the full chain: a base `.style(..)`
//!     is the resting appearance; a `.hover_style(..)` STATE slot beats it while
//!     hovered; absent a slot the base stands.
//!   * **disabled slot beats hover** — a disabled control shows its
//!     `disabled_style`, never its `hover_style`.
//!   * **Button's precedence == TextField's** — a state slot beats the resting
//!     appearance identically on both (no widget-specific precedence).
//!   * **a `focus_style` that changes background must not hide the framework
//!     focus ring** — the focus-ring / hairline STROKES are byte-identical with
//!     and without a background `focus_style`, while the FILL changes.
//!
//! Observable: `Switch` (OFF) fills its track with the resolved
//! `computed.background` surface (`fills[0]`); `Checkbox` (unchecked) fills its
//! box interior surface from `computed.background` (`fills[1]`); `Button` fills
//! its background pill (`fills[0]`). The default family colors come from the
//! cascaded ACCENT / foreground ROLES, so a slot restyling `background` reaches
//! exactly these surfaces. Marker colors are off-theme.
//!
//! ## RED-first (source-presence, AP#15 idiom)
//!
//! Pre-B5 `Checkbox` / `Switch` implemented no `Styleable` — `.hover_style(..)`
//! did not exist, so this module does not compile against HEAD (the new-API
//! RED). Post-B5 it compiles and the assertions green.
//!
//! ## AP#18 (revert-replay)
//!
//! Reverting `Checkbox::paint` / `Switch::paint` to the pre-B5
//! `cascade_with_accessibility` + `if disabled { 0.5 }` body (dropping the
//! `resolve_style_slots` call over `self.slots`) re-REDs `*_hover_style_beats_
//! base` / `*_disabled_style_beats_hover` (the slot no longer reaches the fill),
//! while the default-parity arms stay green.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::SignalRuntime;
use openapp_style::{Style, Styleable};
use openapp_widget::{pseudo, Widget};
use openapp_widgets::{button, checkbox, switch, Button};

use crate::common::on_main;

const VIEWPORT: Size = Size {
    width: 220.0,
    height: 60.0,
};

/// Off-theme resting/base marker.
const BASE_BG: Color = Color::rgba(7, 131, 89, 255);
/// Off-theme hover-slot marker, distinct from every other.
const HOVER_BG: Color = Color::rgba(196, 61, 143, 255);
/// Off-theme disabled-slot marker, distinct from every other.
const DIS_BG: Color = Color::rgba(214, 158, 33, 255);
/// Off-theme focus-slot marker.
const FOCUS_BG: Color = Color::rgba(33, 99, 214, 255);

/// A `Style` whose only set field is a solid `background`.
fn bg(color: Color) -> Style {
    Style::default().with_background(color)
}

/// A disabled slot that paints exactly `color`: the fill, plus opacity's
/// explicit none, so the stock disabled dim (which a user slot now overlays
/// per field, state-slot-overlay) does not fade the probed fill.
fn undimmed_bg(color: Color) -> Style {
    bg(color).with_opacity(1.0)
}

/// What a paint pass recorded: the solid `FillRrect` colors and the solid
/// `StrokeRrect` colors, both in record order.
struct Recorded {
    fills: Vec<Color>,
    strokes: Vec<Color>,
}

/// Mount `build()`'s widget under `Theme::light()`, drive the requested arena
/// pseudo bits before paint, run a real `Runtime::paint`, and return the solid
/// fill + stroke colors. `disabled` is driven by the widget's own
/// `.disabled(..)` builder (its `poll_disabled` preamble sets the DISABLED bit),
/// so only `extra_bits` (HOVER / FOCUS / …) are seeded here.
fn record<F, W>(rt_seed: u64, extra_bits: openapp_widget::PseudoBits, build: F) -> Recorded
where
    F: FnOnce() -> W + Send + 'static,
    W: Widget + 'static,
{
    on_main(move || {
        openapp_text::install_default_text_model_registry_factory();
        use openapp_widgets_testkit::{drive, mount};
        let _ = rt_seed; // Mount owns window identity.
        let mut h = mount(VIEWPORT, build);
        let window = h.window_id();
        let root = h.app().runtime(window).unwrap().root().unwrap();
        if extra_bits & pseudo::FOCUS != 0 {
            drive::focus(&mut h, root);
        }
        if extra_bits & pseudo::HOVER != 0 {
            let disabled = h
                .app()
                .runtime(window)
                .unwrap()
                .arena()
                .pseudo_state_bits(root)
                & pseudo::DISABLED
                != 0;
            // A disabled node keeps its declared disabled slot; pointer input
            // cannot make it interactive.
            if !disabled {
                drive::hover(&mut h, root);
            } else {
                let bounds = h.widget_bounds(root).expect("disabled control bounds");
                h.mouse_move(openapp_geo::Point::new(
                    bounds.origin.x + bounds.size.width * 0.5,
                    bounds.origin.y + bounds.size.height * 0.5,
                ));
                assert_ne!(
                    h.app()
                        .runtime(window)
                        .unwrap()
                        .arena()
                        .pseudo_state_bits(root)
                        & pseudo::DISABLED,
                    0,
                    "a real pointer request must not enable a disabled control"
                );
            }
        }
        let mut painter = MockPainter::new();
        h.app()
            .runtime(window)
            .unwrap()
            .mark_window_paint_dirty_for_test();
        h.app_mut()
            .runtime_mut(window)
            .unwrap()
            .paint(&mut painter as &mut dyn Painter);

        let mut fills = Vec::new();
        let mut strokes = Vec::new();
        for call in &painter.calls {
            match call {
                PaintCall::FillRrect {
                    paint: Paint::Solid(c),
                    ..
                } => fills.push(*c),
                PaintCall::StrokeRrect {
                    paint: Paint::Solid(c),
                    ..
                } => strokes.push(*c),
                _ => {}
            }
        }
        assert!(
            !fills.is_empty(),
            "expected at least one solid FillRrect; calls = {:?}",
            painter.calls
        );

        drop(h);
        SignalRuntime::flush();
        Recorded { fills, strokes }
    })
}

// ══════════════════════════════════════════════════════════════════════════
// Switch — track surface is `fills[0]` (OFF).
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn switch_default_off_track_is_not_a_marker() {
    let r = record(0xB520, 0, || switch(openapp_signals::Signal::new(false)));
    assert!(
        !r.fills.contains(&BASE_BG) && !r.fills.contains(&HOVER_BG) && !r.fills.contains(&DIS_BG),
        "a default Switch must paint role-derived chrome, never a marker. \
         Fills: {:?}",
        r.fills
    );
}

#[test]
fn switch_base_style_paints_and_stands_without_slot() {
    let r = record(0xB521, 0, || {
        switch(openapp_signals::Signal::new(false)).style(bg(BASE_BG))
    });
    assert_eq!(
        r.fills[0], BASE_BG,
        "a resting Switch with `.style(bg(BASE_BG))` must fill its OFF track \
         with the base slot (no state slot competes). Fills: {:?}",
        r.fills
    );
}

#[test]
fn switch_hover_style_beats_base_while_hovered() {
    // Resting: base stands.
    let resting = record(0xB522, 0, || {
        switch(openapp_signals::Signal::new(false))
            .style(bg(BASE_BG))
            .hover_style(bg(HOVER_BG))
    });
    assert_eq!(
        resting.fills[0], BASE_BG,
        "unhovered: the base slot stands (hover slot inert). Fills: {:?}",
        resting.fills
    );
    // Hovered: hover slot wins.
    let hovered = record(0xB523, pseudo::HOVER, || {
        switch(openapp_signals::Signal::new(false))
            .style(bg(BASE_BG))
            .hover_style(bg(HOVER_BG))
    });
    assert_eq!(
        hovered.fills[0], HOVER_BG,
        "hovered: the `.hover_style(bg(HOVER_BG))` STATE slot must beat the base \
         `.style(bg(BASE_BG))`. Fills: {:?}",
        hovered.fills
    );
}

#[test]
fn switch_disabled_style_beats_hover() {
    let r = record(0xB524, pseudo::HOVER, || {
        switch(openapp_signals::Signal::new(false))
            .disabled(true)
            .hover_style(bg(HOVER_BG))
            .disabled_style(undimmed_bg(DIS_BG))
    });
    assert_eq!(
        r.fills[0], DIS_BG,
        "a disabled Switch must show its `disabled_style`, never its \
         `hover_style` (disabled beats hover). Fills: {:?}",
        r.fills
    );
}

// ══════════════════════════════════════════════════════════════════════════
// Checkbox — box interior surface is `fills[0]` (heat 1 / U5-5: the unchecked
// box is ONE resolved surface; its frame is the resolved border STROKE).
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn checkbox_default_unchecked_surface_is_not_a_marker() {
    let r = record(0xB530, 0, || {
        checkbox("x", openapp_signals::Signal::new(false))
    });
    assert!(
        !r.fills.contains(&BASE_BG) && !r.fills.contains(&HOVER_BG) && !r.fills.contains(&DIS_BG),
        "a default Checkbox must paint role-derived chrome, never a marker. \
         Fills: {:?}",
        r.fills
    );
}

#[test]
fn checkbox_base_style_paints_interior_surface() {
    let r = record(0xB531, 0, || {
        checkbox("x", openapp_signals::Signal::new(false)).style(bg(BASE_BG))
    });
    assert!(
        !r.fills.is_empty(),
        "unchecked Checkbox paints its interior surface. Fills: {:?}",
        r.fills
    );
    assert_eq!(
        r.fills[0], BASE_BG,
        "a Checkbox `.style(bg(BASE_BG))` must fill its box interior surface \
         with the base slot. Fills: {:?}",
        r.fills
    );
}

#[test]
fn checkbox_hover_style_beats_base_while_hovered() {
    let resting = record(0xB532, 0, || {
        checkbox("x", openapp_signals::Signal::new(false))
            .style(bg(BASE_BG))
            .hover_style(bg(HOVER_BG))
    });
    assert_eq!(
        resting.fills[0], BASE_BG,
        "unhovered: the base interior surface stands. Fills: {:?}",
        resting.fills
    );
    let hovered = record(0xB533, pseudo::HOVER, || {
        checkbox("x", openapp_signals::Signal::new(false))
            .style(bg(BASE_BG))
            .hover_style(bg(HOVER_BG))
    });
    assert_eq!(
        hovered.fills[0], HOVER_BG,
        "hovered: the `.hover_style` STATE slot beats the base `.style`. \
         Fills: {:?}",
        hovered.fills
    );
}

#[test]
fn checkbox_disabled_style_beats_hover() {
    let r = record(0xB534, pseudo::HOVER, || {
        checkbox("x", openapp_signals::Signal::new(false))
            .disabled(true)
            .hover_style(bg(HOVER_BG))
            .disabled_style(undimmed_bg(DIS_BG))
    });
    assert_eq!(
        r.fills[0], DIS_BG,
        "a disabled Checkbox shows its `disabled_style`, never its `hover_style`. \
         Fills: {:?}",
        r.fills
    );
}

// ══════════════════════════════════════════════════════════════════════════
// Button precedence == TextField precedence: a state slot beats the resting
// appearance, identically. (TextField's focus-slot-beats-property is pinned in
// `behav_b5_state_slot_beats_property`; Button mirrors it here through the SAME
// resolver.)
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn button_focus_style_beats_base_like_text_field() {
    // Resting: base stands.
    let resting = record(0xB540, 0, || {
        Button::new("B")
            .style(bg(BASE_BG))
            .focus_style(bg(FOCUS_BG))
    });
    assert_eq!(
        resting.fills[0], BASE_BG,
        "unfocused Button: the base `.style` stands. Fills: {:?}",
        resting.fills
    );
    // Focused: focus slot wins — the SAME precedence TextField gives its
    // property vs focus_style (no widget-specific rule).
    let focused = record(0xB541, pseudo::FOCUS, || {
        Button::new("B")
            .style(bg(BASE_BG))
            .focus_style(bg(FOCUS_BG))
    });
    assert_eq!(
        focused.fills[0], FOCUS_BG,
        "focused Button: the `.focus_style` STATE slot beats the resting base — \
         identical precedence to TextField's focus_style over `.background()`. \
         Fills: {:?}",
        focused.fills
    );
}

// ══════════════════════════════════════════════════════════════════════════
// A focus_style that changes background must not hide the framework focus ring.
// The ring / hairline STROKES are byte-identical with and without the focus_
// style; only the FILL moves.
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn switch_focus_style_background_does_not_hide_focus_ring() {
    // Keyboard focus (FOCUS set, FOCUS_POINTER clear) → the ring paints.
    let plain = record(0xB550, pseudo::FOCUS, || {
        switch(openapp_signals::Signal::new(false))
    });
    let styled = record(0xB551, pseudo::FOCUS, || {
        switch(openapp_signals::Signal::new(false)).focus_style(bg(FOCUS_BG))
    });
    assert!(
        !plain.strokes.is_empty(),
        "a keyboard-focused Switch must stroke its hairline + focus ring. \
         Strokes: {:?}",
        plain.strokes
    );
    assert_eq!(
        styled.strokes, plain.strokes,
        "a `.focus_style` that recolors the track background must NOT change the \
         focus-ring / hairline STROKES (the ring stays visible). Plain: {:?}, \
         styled: {:?}",
        plain.strokes, styled.strokes
    );
    assert_eq!(
        styled.fills[0], FOCUS_BG,
        "the focus_style background DID reach the track fill (so the ring is \
         proven to survive a real background change, not a no-op). Fills: {:?}",
        styled.fills
    );
}

#[test]
fn checkbox_focus_style_background_does_not_hide_focus_ring() {
    let plain = record(0xB552, pseudo::FOCUS, || {
        checkbox("x", openapp_signals::Signal::new(false))
    });
    let styled = record(0xB553, pseudo::FOCUS, || {
        checkbox("x", openapp_signals::Signal::new(false)).focus_style(bg(FOCUS_BG))
    });
    assert!(
        !plain.strokes.is_empty(),
        "a keyboard-focused Checkbox must stroke its focus ring. Strokes: {:?}",
        plain.strokes
    );
    assert_eq!(
        styled.strokes, plain.strokes,
        "a `.focus_style` that recolors the box surface must NOT change the \
         focus-ring STROKE. Plain: {:?}, styled: {:?}",
        plain.strokes, styled.strokes
    );
    assert_eq!(
        styled.fills[0], FOCUS_BG,
        "the focus_style background DID reach the box interior surface. Fills: {:?}",
        styled.fills
    );
}

// A sanity floor: the free-fn constructors and Styleable coexist (compile-level
// proof that `button` / `checkbox` / `switch` all carry the trait).
#[test]
fn family_all_impl_styleable() {
    on_main(|| {
        fn assert_styleable<T: Styleable>(w: T) -> T {
            w
        }
        let _ = assert_styleable(checkbox("x", openapp_signals::Signal::new(false)));
        let _ = assert_styleable(switch(openapp_signals::Signal::new(false)));
        let _ = assert_styleable(button("x"));
    });
}
