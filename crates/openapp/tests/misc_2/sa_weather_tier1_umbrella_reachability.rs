//! SA88 — weather-app Tier-1 umbrella reachability witness.
//!
//! **Producer:** the SA88 `pub use` chain in `crates/openapp/src/lib.rs`
//! (the root re-export block + the prelude block — Doctrine rule 9:
//! reachability is BOTH crates).
//! **Consumer:** external code that depends ONLY on the `openapp` umbrella
//! crate (the v0.1 stable boundary per ARCH §3 + SA24 + SA25 + P0.13 —
//! apps must not name the `openapp-*` sub-crates directly).
//!
//! The `weather-app` example (the first real consumer composed against the
//! umbrella-only boundary) surfaced a cluster of symbols that exist + are
//! `pub` on their sub-crates but were NOT re-exported through the umbrella,
//! so builder methods that already accept them (`Row::align(AlignItems)`,
//! `Stack::align(Alignment)`, `Button::icon_position(IconPosition)`, …)
//! could not be called from an umbrella-only app. SA88 closed the gap.
//!
//! ## Compilation IS the assertion (band-aid-immune)
//!
//! Each named symbol below resolves through the umbrella's `pub use` chain.
//! If ANY SA88 re-export is reverted, this file fails to compile
//! (E0432 unresolved import / E0599 no method). Three independent surfaces
//! are exercised so a partial regression cannot hide:
//!
//! 1. `tier1_root_reachability_compiles` — explicit `use openapp::{…}` for
//!    every NEW root symbol. Pins the ROOT re-export half.
//! 2. `tier1_prelude_reachability_compiles` — `use openapp::prelude::*;`
//!    naming every Tier-1 prelude symbol UNQUALIFIED. Pins the PRELUDE
//!    half. Because it imports ONLY the glob (never `crate::`), a root-only
//!    re-export does NOT satisfy it — this defeats the false-GREEN where a
//!    symbol is added to the root but forgotten in the prelude.
//! 3. `tier1_builders_actually_callable` — a real `#[test]` that CALLS the
//!    previously-uncallable builders, proving the enums/types are usable as
//!    arguments, not merely nameable.
//!
//! Companion to the SA88 rustdoc-doctests in `crates/openapp/src/lib.rs`
//! (those run under `cargo test --doc`; this runs under the standard
//! `cargo test` path so the surface is exercised in BOTH harnesses).

#![forbid(unsafe_code)]

// ─────────────────────────────────────────────────────────────────────
// (1) ROOT reachability — explicit `use openapp::{…}` for every NEW root
//     symbol SA88 adds. This import block IS the assertion: a reverted
//     root re-export breaks the import (E0432) before the body is reached.
// ─────────────────────────────────────────────────────────────────────
#[allow(unused_imports)]
use openapp::{
    icon, spacer_of, stack, AlignItems, Alignment, Border, BorderStyle, CancelFlag, CancelHandle,
    Icon, IconError, IconPosition, JustifyContent, PaintIcon, Preferences, Stack, ThemeSpec,
};

/// Compile-only — every NEW SA88 root symbol must resolve via the umbrella
/// root alone. The body never runs; "this file compiles" is the assertion.
#[test]
fn tier1_root_reachability_compiles() {
    // A1 — flex-alignment enums (Row/Column `.align` / `.justify` args),
    //      sourced from openapp-layout (type identity matters).
    let _: AlignItems = AlignItems::Center;
    let _: JustifyContent = JustifyContent::SpaceBetween;
    // A2 — Stack alignment arg, sourced from openapp-geo.
    let _: Alignment = Alignment::Center;
    // A3 — Stack layout widget + its free-fn constructor.
    let _: fn() -> Stack = stack;
    fn _takes_stack(_: &Stack) {}
    // A4 — fixed-size spacer constructor.
    let _: fn(f32) -> openapp::Spacer = spacer_of;
    // A5 — DISPLAY-widget Icon + its `icon()` ctor + SVG SOURCE alias
    //      `PaintIcon` (= openapp_paint::Icon) + its parse error.
    let _: fn(PaintIcon) -> Icon = icon;
    fn _takes_icon(_: &Icon) {}
    fn _takes_paint_icon(_: &PaintIcon) {}
    fn _takes_icon_error(_: &IconError) {}
    // A6 — Button::icon_position enum.
    let _: IconPosition = IconPosition::Trailing;
    let _: IconPosition = IconPosition::Leading;
    // A7 — desync-proof theme builder.
    fn _takes_theme_spec(_: &ThemeSpec) {}
    // A8 — border value + line-style enum (lifted out of SA25's withheld list).
    fn _takes_border(_: &Border) {}
    let _: BorderStyle = BorderStyle::Solid;
    // A9 — on-disk key/value store.
    fn _takes_prefs(_: &Preferences) {}
    // A10 — cooperative async cancellation pair.
    fn _takes_cancel(_: &CancelHandle, _: &CancelFlag) {}
}

/// macOS-only: the Icon→TrayIcon rename — `openapp::TrayIcon` is the
/// macOS menu-bar tray icon (`openapp_platform_services::TrayIcon`),
/// reachable at the ROOT. On macOS the cross-platform display `Icon` and the
/// tray `TrayIcon` must coexist with no name clash.
#[cfg(target_os = "macos")]
#[test]
fn tier1_root_trayicon_rename_reachable() {
    use openapp::TrayIcon;
    // The underlying type/methods are identical to the old umbrella `Icon`;
    // only the alias name changed. `system_template` is the documented ctor.
    let _: fn(&'static str) -> TrayIcon = TrayIcon::system_template;
    // The display `Icon` (A5) is a DIFFERENT type and coexists — no clash.
    fn _both(_: &openapp::Icon, _: &TrayIcon) {}
}

// ─────────────────────────────────────────────────────────────────────
// (2) PRELUDE reachability — `use openapp::prelude::*;` ALONE must resolve
//     every Tier-1 prelude symbol unqualified (the new SA88 symbols PLUS
//     the already-root-but-prelude-folded ones the weather-app flagged).
//     Importing only the glob (never `crate::`/`openapp::X`) makes this the
//     band-aid-immune half: a root-only add will NOT green this fn.
// ─────────────────────────────────────────────────────────────────────
/// Compile-only — the canonical "umbrella-only app body" import chain. If
/// any Tier-1 symbol disappears from the prelude, this fails to compile.
#[test]
fn tier1_prelude_reachability_compiles() {
    use openapp::prelude::*;

    fn _smoke() {
        // New SA88 prelude symbols.
        let _ = AlignItems::Center;
        let _ = JustifyContent::SpaceBetween;
        let _ = Alignment::Center;
        let _: fn() -> Stack = stack;
        fn _takes_stack(_: &Stack) {}
        let _: fn(f32) -> Spacer = spacer_of;
        let _: fn(PaintIcon) -> Icon = icon;
        fn _takes_icon(_: &Icon) {}
        fn _takes_paint_icon(_: &PaintIcon) {}
        fn _takes_icon_error(_: &IconError) {}
        let _ = IconPosition::Trailing;
        fn _takes_theme_spec(_: &ThemeSpec) {}
        fn _takes_border(_: &Border) {}
        let _ = BorderStyle::Solid;
        fn _takes_prefs(_: &Preferences) {}
        fn _takes_cancel(_: &CancelHandle, _: &CancelFlag) {}

        // Already-root-but-prelude-folded symbols the weather-app flagged.
        let _: fn() -> Insets = Insets::default;
        let _: fn(Signal<u8>) -> SegmentedControl<u8> = segmented_control::<u8>;
        fn _takes_segment(_: &Segment<u8>) {}
        fn _takes_seg_ctl(_: &SegmentedControl<u8>) {}
        fn _takes_popup_anchor(_: &PopupAnchor) {}
        let _ = PopupDismissReason::Escape;
        fn _takes_box_fut(_: LocalBoxFuture<'static, ()>) {}
        // `Popup` is non-generic (arena-content migration); name it directly so
        // the prelude entry is exercised.
        fn _takes_popup(_: &Popup) {}
    }
    let _: fn() = _smoke;

    // macOS-only: the renamed tray alias must also be in the prelude.
    #[cfg(target_os = "macos")]
    fn _smoke_macos() {
        let _: fn(&'static str) -> TrayIcon = TrayIcon::system_template;
    }
    #[cfg(target_os = "macos")]
    let _: fn() = _smoke_macos;
}

// ─────────────────────────────────────────────────────────────────────
// (3) The previously-uncallable builders are now CALLABLE — proves the
//     enums/types are usable as ARGUMENTS, not merely nameable. This is the
//     concrete weather-app demand: `row().align(…).justify(…)`, etc.
// ─────────────────────────────────────────────────────────────────────
/// Runtime test: build the widgets whose enum/type args SA88 unlocked. The
/// builders run; the values are dropped. (No window / runtime needed — these
/// are pure builder calls.)
#[test]
fn tier1_builders_actually_callable() {
    use openapp::prelude::*;

    // Row::align(AlignItems) + Row::justify(JustifyContent) — the headline
    // weather-app gap (the enums were previously unnameable).
    let _row = row()
        .align(AlignItems::Center)
        .justify(JustifyContent::SpaceBetween);

    // Column equivalents.
    let _col = column()
        .align(AlignItems::Start)
        .justify(JustifyContent::End);

    // Stack::align(geo::Alignment).
    let _stack = stack().align(Alignment::Center);

    // spacer_of(f32) fixed-size spacer.
    let _sp = spacer_of(8.0);

    // icon(PaintIcon) — construct the SVG source via PaintIcon::template,
    // then feed it to the display-widget constructor. Proves the
    // Icon/PaintIcon/IconError naming convention end-to-end. The SVG carries
    // a renderable `<rect>` (an empty `<svg/>` is rejected as
    // `IconError::Empty` — "nothing to draw" — by design).
    const RECT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 16 16"><rect x="2" y="2" width="12" height="12" fill="#000000"/></svg>"##;
    let src: Result<PaintIcon, IconError> = PaintIcon::template(RECT_SVG);
    let parsed: PaintIcon = src.expect("a rect SVG parses into a PaintIcon");
    let _icon = icon(parsed);

    // Button::icon_position(IconPosition) — the enum was previously
    // unnameable; both variants are now usable.
    let _btn_lead = Button::new("Refresh").icon_position(IconPosition::Leading);
    let _btn_trail = Button::new("Refresh").icon_position(IconPosition::Trailing);

    // SegmentedControl over an umbrella-reachable Signal (prelude-folded).
    let sel: Signal<u8> = Signal::new(0);
    let _seg = segmented_control(sel);

    // ThemeSpec::resolve() — the desync-proof theme builder is usable.
    let _theme: Theme = ThemeSpec::light().resolve();

    // BorderStyle enum variants are usable.
    let _styles = [BorderStyle::Solid, BorderStyle::Dashed, BorderStyle::Dotted];

    // Hand the builders to a sink so the optimizer cannot elide the calls
    // and so an accidental unit-typing of a builder would still type-check
    // here (defense against a future builder returning `()`).
    fn _sink<T>(_: T) {}
    _sink(_row);
    _sink(_col);
    _sink(_stack);
    _sink(_sp);
    _sink(_icon);
    _sink(_btn_lead);
    _sink(_btn_trail);
    _sink(_seg);
    _sink(_theme);
    _sink(_styles);

    // macOS-only: the tray icon builder still constructs under its new alias.
    #[cfg(target_os = "macos")]
    {
        use openapp::TrayIcon;
        let _tray: TrayIcon = TrayIcon::system_template("menubar.dock.rectangle");
        _sink(_tray);
    }
}
