//! CARD A6 / `style-one-storage` — behavioural witnesses for the PROPERTIES
//! axis: the [`Styled`] builder vocabulary over a widget's ONE style storage
//! ([`StyleSlots<StyleProps>`]), and the ONE resolver
//! ([`resolve_style_slots`]) every value is read back through.
//!
//! What each witness pins, band-aid-immune:
//!
//! * **Ladder (RESET)** — `corner_radius`: nothing declared → the
//!   cascade-reset default; a stock pack slot → the pack (pack BEATS the
//!   default); declared → the declaration (declared BEATS the pack AND the
//!   default). A fix that dropped the pack arm, or let the default win over a
//!   pack, or let a pack win over a declaration, fails one arm.
//! * **Ladder (INHERITED)** — `font_size`: nothing declared → the cascade
//!   (cascade BEATS the bare default); declared → the declaration. Distinct
//!   cascade inputs (14.0 vs 99.0) prove the cascade value FLOWS THROUGH
//!   rather than a hardcoded default.
//! * **ONE resolver** — a reset field and an inherited field come out of the
//!   SAME `resolve_style_slots` call: there is no second path for either.
//! * **Two accessors + `supports` → the whole vocabulary** — a widget that
//!   writes only the `Styleable` accessors gets every property builder (all 19
//!   exercised), each writing the declared BASE slot.
//! * **Every builder is reactive** — a `Signal` bound through a builder and
//!   read back through the resolver drives a re-running `effect`: `set()`
//!   re-fires it with the NEW resolved value. A resolver that `peek`ed (or a
//!   builder that snapshotted) would not re-fire.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};
use openapp_style::{
    resolve_style_slots, AccessibilityPreferences, Border, ComputedStyle, CursorIcon, FontStyle,
    FontWeight, Outline, PseudoStates, Style, StyleProps, StyleSlots, StyleTarget, Styleable,
    TextAlign, TextDecoration, TextTransform,
};
use openapp_widget::Styled;

use openapp_geo::Insets;
use openapp_paint::{Color, Paint, Shadow};

// ── inline single-threaded worker (the signals runtime is `!Send`/main-only) ──

use openapp_test_worker::on_main;

/// The minimal participant: ONE `slots` field + the `Styleable` accessors.
/// Everything else (every property builder) is trait default, through the
/// blanket `impl<T: Styleable> Styled for T`.
#[derive(Default)]
struct Dummy {
    slots: StyleSlots<StyleProps>,
}

impl Styleable for Dummy {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }
    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }
    /// The probe honours everything (rejection has its own witnesses).
    fn supports(&self, _target: StyleTarget) -> bool {
        true
    }
}

/// `d`'s style through the ONE resolver, over `pack` and a `parent` cascade
/// whose font size is `cascade_font_size`.
fn resolved(d: &Dummy, pack: &StyleSlots, cascade_font_size: f32) -> ComputedStyle {
    // Field-by-field, not a functional update: the cascade's ink is
    // crate-private to openapp-style (card `role-valued-colors`), so
    // `..root_default()` cannot name it from here.
    let mut parent = ComputedStyle::root_default();
    parent.font_size = cascade_font_size;
    resolve_style_slots(
        &parent,
        d.style_slots(),
        pack,
        AccessibilityPreferences::default(),
        PseudoStates::default(),
    )
}

/// A stock pack whose base sets `corner_radius`.
fn pack_radius(radius: f32) -> StyleSlots {
    StyleSlots::default().with_base(Style::default().with_corner_radius(radius))
}

// ─────────────────────────── RESET resolution order ──────────────────────────

#[test]
fn reset_nothing_declared_yields_the_cascade_reset_default() {
    // Nothing declared, no pack → the cascade-reset default.
    let got = resolved(&Dummy::default(), &StyleSlots::default(), 14.0).corner_radius;
    assert_eq!(got, 0.0, "RESET with nothing set must be the default");
}

#[test]
fn reset_stock_pack_beats_the_default() {
    let got = resolved(&Dummy::default(), &pack_radius(8.0), 14.0).corner_radius;
    assert_eq!(
        got, 8.0,
        "RESET: an undeclared field falls to the stock pack, not the default"
    );
}

#[test]
fn reset_declared_beats_the_pack_and_the_default() {
    let d = Dummy::default().corner_radius(12.0);
    let got = resolved(&d, &pack_radius(8.0), 14.0).corner_radius;
    assert_eq!(
        got, 12.0,
        "RESET: a declared property beats the pack (8.0) AND the default (0.0)"
    );
}

// ───────────────────────── INHERITED resolution order ────────────────────────

#[test]
fn inherited_nothing_declared_yields_the_cascade() {
    // Nothing declared → the cascade value flows through (NOT a hardcoded
    // default): two distinct cascades produce two distinct results.
    let empty = StyleSlots::default();
    assert_eq!(resolved(&Dummy::default(), &empty, 14.0).font_size, 14.0);
    assert_eq!(
        resolved(&Dummy::default(), &empty, 99.0).font_size,
        99.0,
        "INHERITED with nothing set must return the CASCADE value, whatever it is"
    );
}

#[test]
fn inherited_declared_beats_the_cascade() {
    let d = Dummy::default().font_size(20.0);
    let got = resolved(&d, &StyleSlots::default(), 14.0).font_size;
    assert_eq!(
        got, 20.0,
        "INHERITED: a declared property beats the cascade"
    );
}

// ───────────────────────────── ONE resolver, both ────────────────────────────

#[test]
fn one_resolve_carries_the_reset_and_the_inherited_field() {
    // The reset `corner_radius` and the inherited `font_size` come out of the
    // SAME call: the widget reads its style once, not once per field class.
    let d = Dummy::default().corner_radius(6.0).font_size(21.0);
    let out = resolved(&d, &pack_radius(8.0), 14.0);
    assert_eq!((out.corner_radius, out.font_size), (6.0, 21.0));
}

// ─────────────── two accessors → the entire builder vocabulary ────────────────

#[test]
fn two_accessors_grant_every_builder() {
    // Exercise every property builder on the minimal `Dummy` (which wrote only
    // the `Styleable` accessors). Each must compile (same name, `impl
    // Into<MaybeSignal<T>>` bound) and declare its field in the BASE slot.
    let d = Dummy::default()
        // RESET
        .background(Paint::TRANSPARENT)
        .padding(Insets::default())
        .border(Border::NONE)
        .corner_radius(1.0)
        .shadow(Shadow::NONE)
        .outline(Outline::NONE)
        .opacity(0.5)
        // INHERITED
        .color(Color::rgb(0, 0, 0))
        .font_family("Inter")
        .font_size(10.0)
        .font_weight(FontWeight::Bold)
        .font_style(FontStyle::Italic)
        .text_align(TextAlign::Center)
        .line_height(1.2)
        .letter_spacing(0.5)
        .word_spacing(0.5)
        .text_decoration(TextDecoration::Underline)
        .text_transform(TextTransform::Uppercase)
        .cursor(CursorIcon::Default);

    let p = d
        .style_slots()
        .base
        .as_ref()
        .expect("the builders declare a base");
    assert!(p.background.is_some(), "background builder wrote nothing");
    assert!(p.padding.is_some(), "padding builder wrote nothing");
    assert!(p.border.is_some(), "border builder wrote nothing");
    assert!(
        p.corner_radius.is_some(),
        "corner_radius builder wrote nothing"
    );
    assert!(p.shadow.is_some(), "shadow builder wrote nothing");
    assert!(p.outline.is_some(), "outline builder wrote nothing");
    assert!(p.opacity.is_some(), "opacity builder wrote nothing");
    assert!(p.color.is_some(), "color builder wrote nothing");
    assert!(p.font_family.is_some(), "font_family builder wrote nothing");
    assert!(p.font_size.is_some(), "font_size builder wrote nothing");
    assert!(p.font_weight.is_some(), "font_weight builder wrote nothing");
    assert!(p.font_style.is_some(), "font_style builder wrote nothing");
    assert!(p.text_align.is_some(), "text_align builder wrote nothing");
    assert!(p.line_height.is_some(), "line_height builder wrote nothing");
    assert!(
        p.letter_spacing.is_some(),
        "letter_spacing builder wrote nothing"
    );
    assert!(
        p.word_spacing.is_some(),
        "word_spacing builder wrote nothing"
    );
    assert!(
        p.text_decoration.is_some(),
        "text_decoration builder wrote nothing"
    );
    assert!(
        p.text_transform.is_some(),
        "text_transform builder wrote nothing"
    );
    assert!(p.cursor.is_some(), "cursor builder wrote nothing");
}

// ─────────────── every builder is reactive (Signal → set → re-fire) ───────────

#[test]
fn reset_property_bound_to_signal_is_reactive() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let sig = Signal::new(4.0f32);
            let d = Dummy::default().corner_radius(sig.clone());

            let seen: Rc<RefCell<Vec<f32>>> = Rc::new(RefCell::new(Vec::new()));
            let seen2 = Rc::clone(&seen);
            // The effect reads the RESOLVED value through the resolver, whose
            // `.get()` subscribes it to the signal.
            let _h = guarded_effect(move || {
                let v = resolved(&d, &StyleSlots::default(), 14.0).corner_radius;
                seen2.borrow_mut().push(v);
            });

            sig.set(9.0);
            SignalRuntime::flush();

            assert_eq!(
                *seen.borrow(),
                vec![4.0, 9.0],
                "a Signal bound through `.corner_radius(..)` must re-fire the resolver's \
                 reader on `set()` (4.0 initial run, 9.0 after set) — proves the RESET \
                 resolver subscribes rather than snapshots"
            );
        });
    });
}

#[test]
fn inherited_property_bound_to_signal_is_reactive() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let sig = Signal::new(12.0f32);
            let d = Dummy::default().font_size(sig.clone());

            let seen: Rc<RefCell<Vec<f32>>> = Rc::new(RefCell::new(Vec::new()));
            let seen2 = Rc::clone(&seen);
            let _h = guarded_effect(move || {
                // The cascade fallback (16.0) is never used here — the property
                // is declared — so the recorded values track the signal.
                let v = resolved(&d, &StyleSlots::default(), 16.0).font_size;
                seen2.borrow_mut().push(v);
            });

            sig.set(22.0);
            SignalRuntime::flush();

            assert_eq!(
                *seen.borrow(),
                vec![12.0, 22.0],
                "a Signal bound through `.font_size(..)` must re-fire the resolver's reader \
                 on `set()` — proves the INHERITED resolver subscribes rather than snapshots"
            );
        });
    });
}
