//! **P3.7.5 — ButtonVariant × Interactive Matrix-1 closure (T2).**
//!
//! Pins the per-variant `on_click` callback parity. Matrix 1 row
//! `ButtonVariant × Interactive` was `◐ 1 [8]` pre-Phase-3.7 — the
//! existing `seam_d7_l2_button_variants_cross_distinct.rs` asserts
//! variant exclusivity at the `ComputedStyle` level only (Theme/Paint
//! axis) but does NOT pin that each variant's `on_click` callback
//! wires identically through the synthetic click-dispatch path. The
//! P3.7.5 closure (per `docs/build/phase3.7/p3-7-5-button-buttonvariant-
//! matrix1-closure.md` §2 + §3.1) lifts the cell to `✓` via this
//! parametric witness across all 4 variants.
//!
//! # What this pins
//!
//! `.variant(...)` is a paint-layer builder per
//! `crates/openapp-widgets/src/button.rs:370-374` — it mutates only
//! the private `variant` field. The click-dispatch path in
//! `<Button as Widget>::handle` (button.rs:764-849) reads
//! `self.on_click` unconditionally of `self.variant`. This file
//! drives the canonical runtime synthetic-click harness — exactly
//! the pattern used by `button_state_machine.rs` — across each of
//! the 4 variants and asserts the callback fires exactly once.
//!
//! # AP#15 disposition (Phase 3.7 INDEX D1 BINDING)
//!
//! Design intent (per WIDGETS.md §2): variant choice is purely
//! visual. Production matches intent on main HEAD; this witness
//! lands GREEN-on-landing per Phase 3.7 D1 BINDING.
//!
//! # AP#18 load-bearing analysis
//!
//! Revert `button.rs:782` (the `UiEvent::MouseUp { .. } =>` arm) to
//! `if self.variant != ButtonVariant::Destructive => ...` (gate the
//! click-dispatch on variant) → the corresponding per-variant test
//! flips RED with `fired == 0`. All 4 variants are individually
//! load-bearing.
//!
//! # Click harness — runtime synthetic dispatch
//!
//! Mirrors `button_state_machine.rs::button_state_machine_transitions_
//! match_diagram` exactly (the canonical pattern per card §6
//! Pitfall 2). The runtime's 5 transition arms in
//! `dispatch_event` are the canonical writers; this test drives
//! `MouseMove → MouseDown → MouseUp` at the button's centroid and
//! asserts the `on_click` callback fires on the `MouseUp`.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::SignalScope;
use openapp_widget::Runtime;
use openapp_widgets::{Button, ButtonVariant};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// 200×60 surface — fits a typical Phase-1 button + 12px padding (matches
// `button_state_machine.rs::SURFACE_W/H`).
const SURFACE_W: i32 = 200;
const SURFACE_H: i32 = 60;

/// Build a fresh single-window runtime with the supplied Button as
/// root, laid out to a viewport that contains the button at its
/// declared bounds. Returns the runtime + the button's id.
///
/// Mirrors `button_state_machine.rs::make_button_runtime` exactly.
fn make_button_runtime(btn: Button, window_seed: u64) -> (Runtime, WidgetId) {
    let mut runtime = Runtime::new(WindowId::from_raw(
        NonZeroU64::new(window_seed).expect("window seed is nonzero"),
    ));
    let (id, _h) = runtime.arena_mut().insert(Box::new(btn));
    runtime.set_root(id);
    runtime.layout(Size {
        width: SURFACE_W as f32,
        height: SURFACE_H as f32,
    });
    (runtime, id)
}

// SEAM-TEST-TAXONOMY: cell=D6×L6; kind=mechanism-witness; mechanism=ButtonVariant::Primary fires on_click exactly once per synthetic MouseDown→MouseUp click cycle — variant-independent click-dispatch per crates/openapp-widgets/src/button.rs:764-849
#[test]
fn button_variant_primary_fires_on_click_once_per_click() {
    {
        let __w606_input_0 = ButtonVariant::Primary;
        let __w606_input_1 = "Primary";
        let variant: ButtonVariant = __w606_input_0;
        let variant_label: &'static str = __w606_input_1;
        {
            let __w606_closure = &mut (|| -> () {
                on_main(move || {
                    let click_count = Arc::new(AtomicU32::new(0));
                    let cc = click_count.clone();
                    // `ButtonVariant` is `#[non_exhaustive]` per
                    // `crates/openapp-widgets/src/button.rs:122`; the wildcard arm
                    // is unreachable in v0.1 but required by the compiler. Per-
                    // variant test fns below pin the 4 v0.1 enumerants explicitly;
                    // future-variant additions are caught by the wildcard's
                    // `unreachable!` panic if a maker invokes this helper with an
                    // unrecognized variant before adding the per-variant seed.
                    let seed = match variant {
                        ButtonVariant::Primary => 2001,
                        ButtonVariant::Secondary => 2002,
                        ButtonVariant::Destructive => 2003,
                        ButtonVariant::Toolbar => 2004,
                        _ => unreachable!(
                            "v0.1 ButtonVariant has 4 enumerants; future-variant \
                 caller must add a seed before invoking this helper"
                        ),
                    };

                    let scope = SignalScope::new();
                    scope.run(|| {
                        let btn = Button::new("X").variant(variant);
                        let _sub_btn_clicked = btn.clicked().subscribe(move |_e| {
                            cc.fetch_add(1, Ordering::SeqCst);
                        });
                        let (mut runtime, _btn_id) = make_button_runtime(btn, seed);

                        // Centroid of the 200×60 viewport — root Button laid out to
                        // the full viewport. Matches button_state_machine.rs.
                        let centroid =
                            Point::new((SURFACE_W as f32) / 2.0, (SURFACE_H as f32) / 2.0);

                        let _ = runtime.dispatch_event(
                            &openapp_platform::input_recipe::MouseMove {
                                pos: centroid,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        );
                        let _ = runtime.dispatch_event(
                            &openapp_platform::input_recipe::MouseDown {
                                pos: centroid,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                                click_count: 1,
                            }
                            .build(),
                        );
                        let _ = runtime.dispatch_event(
                            &openapp_platform::input_recipe::MouseUp {
                                pos: centroid,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        );

                        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
                        let fired = click_count.load(Ordering::SeqCst);
                        assert_eq!(
                            fired, 1,
                            "P3.7.5 — ButtonVariant::{variant_label} on_click must \
                 fire exactly once per synthetic MouseDown→MouseUp click \
                 cycle. Variant choice is paint-layer only per \
                 WIDGETS.md §2; click-dispatch path in <Button as \
                 Widget>::handle (button.rs:764-849) reads \
                 self.on_click independently of self.variant. \
                 Got fired = {fired}.",
                        );
                    });
                });
            });
            __w606_closure()
        }
    };
}

// SEAM-TEST-TAXONOMY: cell=D6×L6; kind=mechanism-witness; mechanism=ButtonVariant::Secondary fires on_click exactly once per synthetic MouseDown→MouseUp click cycle — variant-independent click-dispatch per crates/openapp-widgets/src/button.rs:764-849
#[test]
fn button_variant_secondary_fires_on_click_once_per_click() {
    {
        let __w606_input_0 = ButtonVariant::Secondary;
        let __w606_input_1 = "Secondary";
        let variant: ButtonVariant = __w606_input_0;
        let variant_label: &'static str = __w606_input_1;
        {
            let __w606_closure = &mut (|| -> () {
                on_main(move || {
                    let click_count = Arc::new(AtomicU32::new(0));
                    let cc = click_count.clone();
                    // `ButtonVariant` is `#[non_exhaustive]` per
                    // `crates/openapp-widgets/src/button.rs:122`; the wildcard arm
                    // is unreachable in v0.1 but required by the compiler. Per-
                    // variant test fns below pin the 4 v0.1 enumerants explicitly;
                    // future-variant additions are caught by the wildcard's
                    // `unreachable!` panic if a maker invokes this helper with an
                    // unrecognized variant before adding the per-variant seed.
                    let seed = match variant {
                        ButtonVariant::Primary => 2001,
                        ButtonVariant::Secondary => 2002,
                        ButtonVariant::Destructive => 2003,
                        ButtonVariant::Toolbar => 2004,
                        _ => unreachable!(
                            "v0.1 ButtonVariant has 4 enumerants; future-variant \
                 caller must add a seed before invoking this helper"
                        ),
                    };

                    let scope = SignalScope::new();
                    scope.run(|| {
                        let btn = Button::new("X").variant(variant);
                        let _sub_btn_clicked = btn.clicked().subscribe(move |_e| {
                            cc.fetch_add(1, Ordering::SeqCst);
                        });
                        let (mut runtime, _btn_id) = make_button_runtime(btn, seed);

                        // Centroid of the 200×60 viewport — root Button laid out to
                        // the full viewport. Matches button_state_machine.rs.
                        let centroid =
                            Point::new((SURFACE_W as f32) / 2.0, (SURFACE_H as f32) / 2.0);

                        let _ = runtime.dispatch_event(
                            &openapp_platform::input_recipe::MouseMove {
                                pos: centroid,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        );
                        let _ = runtime.dispatch_event(
                            &openapp_platform::input_recipe::MouseDown {
                                pos: centroid,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                                click_count: 1,
                            }
                            .build(),
                        );
                        let _ = runtime.dispatch_event(
                            &openapp_platform::input_recipe::MouseUp {
                                pos: centroid,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        );

                        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
                        let fired = click_count.load(Ordering::SeqCst);
                        assert_eq!(
                            fired, 1,
                            "P3.7.5 — ButtonVariant::{variant_label} on_click must \
                 fire exactly once per synthetic MouseDown→MouseUp click \
                 cycle. Variant choice is paint-layer only per \
                 WIDGETS.md §2; click-dispatch path in <Button as \
                 Widget>::handle (button.rs:764-849) reads \
                 self.on_click independently of self.variant. \
                 Got fired = {fired}.",
                        );
                    });
                });
            });
            __w606_closure()
        }
    };
}

// SEAM-TEST-TAXONOMY: cell=D6×L6; kind=mechanism-witness; mechanism=ButtonVariant::Destructive fires on_click exactly once per synthetic MouseDown→MouseUp click cycle — variant-independent click-dispatch per crates/openapp-widgets/src/button.rs:764-849
#[test]
fn button_variant_destructive_fires_on_click_once_per_click() {
    {
        let __w606_input_0 = ButtonVariant::Destructive;
        let __w606_input_1 = "Destructive";
        let variant: ButtonVariant = __w606_input_0;
        let variant_label: &'static str = __w606_input_1;
        {
            let __w606_closure = &mut (|| -> () {
                on_main(move || {
                    let click_count = Arc::new(AtomicU32::new(0));
                    let cc = click_count.clone();
                    // `ButtonVariant` is `#[non_exhaustive]` per
                    // `crates/openapp-widgets/src/button.rs:122`; the wildcard arm
                    // is unreachable in v0.1 but required by the compiler. Per-
                    // variant test fns below pin the 4 v0.1 enumerants explicitly;
                    // future-variant additions are caught by the wildcard's
                    // `unreachable!` panic if a maker invokes this helper with an
                    // unrecognized variant before adding the per-variant seed.
                    let seed = match variant {
                        ButtonVariant::Primary => 2001,
                        ButtonVariant::Secondary => 2002,
                        ButtonVariant::Destructive => 2003,
                        ButtonVariant::Toolbar => 2004,
                        _ => unreachable!(
                            "v0.1 ButtonVariant has 4 enumerants; future-variant \
                 caller must add a seed before invoking this helper"
                        ),
                    };

                    let scope = SignalScope::new();
                    scope.run(|| {
                        let btn = Button::new("X").variant(variant);
                        let _sub_btn_clicked = btn.clicked().subscribe(move |_e| {
                            cc.fetch_add(1, Ordering::SeqCst);
                        });
                        let (mut runtime, _btn_id) = make_button_runtime(btn, seed);

                        // Centroid of the 200×60 viewport — root Button laid out to
                        // the full viewport. Matches button_state_machine.rs.
                        let centroid =
                            Point::new((SURFACE_W as f32) / 2.0, (SURFACE_H as f32) / 2.0);

                        let _ = runtime.dispatch_event(
                            &openapp_platform::input_recipe::MouseMove {
                                pos: centroid,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        );
                        let _ = runtime.dispatch_event(
                            &openapp_platform::input_recipe::MouseDown {
                                pos: centroid,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                                click_count: 1,
                            }
                            .build(),
                        );
                        let _ = runtime.dispatch_event(
                            &openapp_platform::input_recipe::MouseUp {
                                pos: centroid,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        );

                        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
                        let fired = click_count.load(Ordering::SeqCst);
                        assert_eq!(
                            fired, 1,
                            "P3.7.5 — ButtonVariant::{variant_label} on_click must \
                 fire exactly once per synthetic MouseDown→MouseUp click \
                 cycle. Variant choice is paint-layer only per \
                 WIDGETS.md §2; click-dispatch path in <Button as \
                 Widget>::handle (button.rs:764-849) reads \
                 self.on_click independently of self.variant. \
                 Got fired = {fired}.",
                        );
                    });
                });
            });
            __w606_closure()
        }
    };
}

// SEAM-TEST-TAXONOMY: cell=D6×L6; kind=mechanism-witness; mechanism=ButtonVariant::Toolbar fires on_click exactly once per synthetic MouseDown→MouseUp click cycle — variant-independent click-dispatch per crates/openapp-widgets/src/button.rs:764-849
#[test]
fn button_variant_toolbar_fires_on_click_once_per_click() {
    {
        let __w606_input_0 = ButtonVariant::Toolbar;
        let __w606_input_1 = "Toolbar";
        let variant: ButtonVariant = __w606_input_0;
        let variant_label: &'static str = __w606_input_1;
        {
            let __w606_closure = &mut (|| -> () {
                on_main(move || {
                    let click_count = Arc::new(AtomicU32::new(0));
                    let cc = click_count.clone();
                    // `ButtonVariant` is `#[non_exhaustive]` per
                    // `crates/openapp-widgets/src/button.rs:122`; the wildcard arm
                    // is unreachable in v0.1 but required by the compiler. Per-
                    // variant test fns below pin the 4 v0.1 enumerants explicitly;
                    // future-variant additions are caught by the wildcard's
                    // `unreachable!` panic if a maker invokes this helper with an
                    // unrecognized variant before adding the per-variant seed.
                    let seed = match variant {
                        ButtonVariant::Primary => 2001,
                        ButtonVariant::Secondary => 2002,
                        ButtonVariant::Destructive => 2003,
                        ButtonVariant::Toolbar => 2004,
                        _ => unreachable!(
                            "v0.1 ButtonVariant has 4 enumerants; future-variant \
                 caller must add a seed before invoking this helper"
                        ),
                    };

                    let scope = SignalScope::new();
                    scope.run(|| {
                        let btn = Button::new("X").variant(variant);
                        let _sub_btn_clicked = btn.clicked().subscribe(move |_e| {
                            cc.fetch_add(1, Ordering::SeqCst);
                        });
                        let (mut runtime, _btn_id) = make_button_runtime(btn, seed);

                        // Centroid of the 200×60 viewport — root Button laid out to
                        // the full viewport. Matches button_state_machine.rs.
                        let centroid =
                            Point::new((SURFACE_W as f32) / 2.0, (SURFACE_H as f32) / 2.0);

                        let _ = runtime.dispatch_event(
                            &openapp_platform::input_recipe::MouseMove {
                                pos: centroid,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        );
                        let _ = runtime.dispatch_event(
                            &openapp_platform::input_recipe::MouseDown {
                                pos: centroid,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                                click_count: 1,
                            }
                            .build(),
                        );
                        let _ = runtime.dispatch_event(
                            &openapp_platform::input_recipe::MouseUp {
                                pos: centroid,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        );

                        openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
                        let fired = click_count.load(Ordering::SeqCst);
                        assert_eq!(
                            fired, 1,
                            "P3.7.5 — ButtonVariant::{variant_label} on_click must \
                 fire exactly once per synthetic MouseDown→MouseUp click \
                 cycle. Variant choice is paint-layer only per \
                 WIDGETS.md §2; click-dispatch path in <Button as \
                 Widget>::handle (button.rs:764-849) reads \
                 self.on_click independently of self.variant. \
                 Got fired = {fired}.",
                        );
                    });
                });
            });
            __w606_closure()
        }
    };
}
