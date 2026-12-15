//! **w6 — nested scopes: innermost wins WHOLESALE; a trailing sibling after the
//! inner subtree restores the OUTER palette (`SPEC.md` §Witness plan w6 / §Q8).**
//!
//! A `ThemeSpec` is self-contained (SPEC §Q8 — full replacement, no delta
//! algebra), so an inner `with_theme` inside an outer one wins wholesale for its
//! subtree. The dual-channel bracket is a save/restore, so a sibling declared
//! AFTER the inner scope's subtree sees the OUTER palette again — the
//! bracket-restore pin.
//!
//! Tree: `with_theme(OUTER, column([ with_theme(INNER, btn_inner), btn_trailing ]))`.
//! `btn_inner` paints the INNER palette base; `btn_trailing` paints the OUTER
//! palette base (the inner bracket restored before the trailing sibling paints).
//!
//! # Band-aid immunity
//!
//! REAL recorded `FillRrect` solids from a genuine paint pass; OUTER / INNER
//! primaries are distinct pure colors, each distinct from the window blue.
//! A non-restoring bracket paints `btn_trailing` with the INNER color (INNER
//! present twice, OUTER absent → RED); a non-overriding inner scope paints
//! `btn_inner` with the OUTER color (OUTER present twice, INNER absent → RED).
//! Expected via the public resolver.
//!
//! # RED-first (pre-bracket) evidence
//!
//! Authored before the `paint_subtree` scope bracket: with it absent BOTH
//! buttons paint the window blue, so `nesting_innermost_wins_outer_restores`
//! fails (the recorded solids contain neither the OUTER nor the INNER color).
//!
//! # AP#18 (revert-replay)
//!
//! - Reverting the channel-2 half of the bracket re-REDs the witness (both
//!   buttons window blue).
//! - Reverting the bracket's channel-2 RESTORE (`if let Some(a) = saved_app { … }`)
//!   re-REDs the `btn_trailing == OUTER` half: the inner scope leaks past its
//!   subtree onto the trailing sibling.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::WindowId;
use openapp_signals::SignalRuntime;
use openapp_style::{
    resolve_style_slots, AccessibilityPreferences, ComputedStyle, PseudoStates, ScopedTheme,
    StyleSlots, Theme, ThemeSpec,
};

fn primary_fallback(theme: &openapp_style::Theme) -> openapp_style::StyleSlots {
    openapp_style::defaults::button_slots(theme, openapp_style::ButtonVariantKind::Primary)
}
use openapp_widget::Runtime;
use openapp_widgets::{button, column, with_theme};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 160.0,
};

const OUTER_PRIMARY: Color = Color::rgb(0x11, 0x99, 0x44);
const INNER_PRIMARY: Color = Color::rgb(0xEE, 0x55, 0x11);

fn spec(primary: Color) -> ThemeSpec {
    ThemeSpec::from(Theme::light()).with_primary(primary)
}

fn solid(p: &Paint) -> Color {
    match p {
        Paint::Solid(c) => *c,
        other => panic!("expected Paint::Solid, got {other:?}"),
    }
}

fn base_button_bg(root: &ComputedStyle, theme: &openapp_style::Theme) -> Color {
    let computed = resolve_style_slots(
        root,
        &StyleSlots::default(),
        &primary_fallback(theme),
        AccessibilityPreferences::default(),
        PseudoStates::default(),
    );
    solid(&computed.fill(theme))
}

fn scoped_base(primary: Color) -> Color {
    let scoped = ScopedTheme::resolve(
        spec(primary),
        &openapp_style::AccessibilityPreferences::default(),
    );
    base_button_bg(&scoped.root, &scoped.theme)
}

fn fillrrect_solids(painter: &MockPainter) -> Vec<Color> {
    painter
        .calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRrect {
                paint: Paint::Solid(color),
                ..
            } => Some(*color),
            _ => None,
        })
        .collect()
}

#[test]
fn nesting_innermost_wins_outer_restores() {
    let solids = on_main(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x70006).unwrap()));
        // phase7.3 06c §1 idiom — composite construction runs inside
        // `scope_run` (the mounting runtime's build-arena session).
        let tree = runtime.scope_run(|| {
            with_theme(
                spec(OUTER_PRIMARY),
                column()
                    .child(with_theme(spec(INNER_PRIMARY), button("Inner")))
                    .child(button("Trailing")),
            )
        });
        let (root, _h) = runtime.insert_dyn_scoped(Box::new(tree));
        runtime.set_root(root);
        runtime.layout(VIEWPORT);
        let mut painter = MockPainter::new();
        runtime.paint(&mut painter as &mut dyn Painter);
        drop(runtime);
        SignalRuntime::flush();
        fillrrect_solids(&painter)
    });

    let outer_base = scoped_base(OUTER_PRIMARY);
    let inner_base = scoped_base(INNER_PRIMARY);
    let window_base = base_button_bg(&ComputedStyle::from_theme(&Theme::light()), &Theme::light());

    // Setup invariants — the three colors must be pairwise distinct.
    assert_ne!(outer_base, inner_base, "w6 setup — OUTER/INNER must differ");
    assert_ne!(
        outer_base, window_base,
        "w6 setup — OUTER must differ from window"
    );
    assert_ne!(
        inner_base, window_base,
        "w6 setup — INNER must differ from window"
    );

    assert!(
        solids.contains(&inner_base),
        "w6: btn_inner must paint the INNER palette base {inner_base:?} \
         (innermost wins wholesale). Recorded = {solids:?}."
    );
    assert!(
        solids.contains(&outer_base),
        "w6: btn_trailing (declared AFTER the inner subtree) must paint the OUTER \
         palette base {outer_base:?} — the inner bracket must RESTORE the outer \
         channels before the trailing sibling paints. Recorded = {solids:?}. If \
         the INNER color appears here instead, the bracket restore is missing / \
         reverted (AP#18)."
    );
    assert!(
        !solids.contains(&window_base),
        "w6: NO button should paint the window blue {window_base:?} — everything \
         is inside the outer scope. Recorded = {solids:?}. (Pre-bracket both \
         buttons ARE window blue — the RED-first state.)"
    );
}
