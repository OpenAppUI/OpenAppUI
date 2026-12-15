//! **CARD G93 (GAPS G93) — `MenuButton::dismiss_chain()`: the app's door into
//! the activation-dismiss chain.**
//!
//! G84 gave the app the door to OPEN a peer [`Popup<W>`] beside a hot dropdown
//! row ([`MenuButton::highlighted_row_anchor_signal`]); G93 is its exact DUAL — the
//! door to CLOSE the whole menu chain when that peer commits. The framework
//! already owns the machinery: `MenuButton::build_menu_popup` threads the
//! button's own stable `is_open: Signal<bool>` through BOTH
//! [`Popup::dismiss_when_open`] (two-way) and [`Menu::with_activation_dismiss`],
//! so a command activation at any depth collapses the dropdown on the next
//! reconcile. Before G93 that flag was private (only the __test-support
//! `open_signal_for_test`), so an app that mounts its OWN peer popup off the
//! anchor surface could close its peer but never the row's own menu — the
//! CoWriterOA "Insert ▸ Table cascade leaves the Insert dropdown open" bug.
//!
//! `MenuButton::dismiss_chain() -> MenuDismiss` (w7-18a: a door, not the flag) wraps that
//! same stable flag; the peer's commit calls `close()` and the whole chain
//! collapses in one sweep.
//!
//! # What it pins (band-aid-immune, RELATIONAL — popup-stack depth + a model
//!   mutation count, never pixels)
//!
//! 1. **peer commit collapses the WHOLE chain** — with the dropdown up (depth 1)
//!    and an app-owned peer popup mounted beside it (depth 2), a commit that
//!    mutates the model once, closes its own latch AND writes
//!    `dismiss_chain().close()` drives the stack to 0 with EXACTLY one model
//!    mutation (a fix cannot pass by dropping the insert).
//! 2. **NEGATIVE control / bug repro** — closing ONLY the peer's own latch
//!    leaves the button's dropdown standing (depth 1). This is the pre-G93 bug,
//!    and it makes #1 band-aid-immune: a "fix" that made an outside-click into
//!    the peer dismiss the menu would flip this control, and a `dismiss_chain`
//!    that did not reach the button's flag would fail #1.
//! 3. **stable handle across opens** — `dismiss_chain()` returns the SAME
//!    underlying signal on every call and across the per-open menu rebuild
//!    (`SignalId` invariant), so the app binds it ONCE; it reads `true` while
//!    the chain is up and `false` when closed.
//! 4. **a second `MenuButton`'s chain is untouched** — two triggers own two
//!    distinct dismiss chains; dismissing one leaves the other's flag alone.
//!
//! # AP#18 revert-replay
//! Reverting the `pub fn dismiss_chain` accessor in `menu_button.rs` removes the
//! public door — this module no longer compiles (the surface is absent), the
//! band-aid-immune RED. Re-applying GREENs it, tree byte-identical.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Painter;
use openapp_platform::{Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{
    popup_when, EventCtx, EventResult, PaintCtx, PopupAnchor, Renderable, Runtime, StyleProps,
    Widget,
};
use openapp_widgets::menu_button;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// A surface comfortably fitting the trigger, its dropdown (Menu width 200) and
// a peer popup mounted to its side.
const SURFACE: Size = Size {
    width: 420.0,
    height: 360.0,
};
/// Trigger control height (`menu_button.rs` `TRIGGER_HEIGHT`).
const TRIGGER_HEIGHT: f32 = 28.0;

/// Prime the process-global `AccessibilityPreferences::signal()` inside a
/// deliberately-leaked scope so paint bodies reading the prefs signal have a live
/// handle (the `behav_b7_menu_button_side_open_anchor` helper verbatim).
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// The "Insert ▸ Table" fixture shape: a couple of plain command rows.
fn fixture_def() -> MenuDef {
    MenuDef::new(
        "Insert",
        vec![
            MenuItem::item("Image", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_g93_menu_button_dismiss_chain.rs:91", openapp_signals::Event::new()),
            MenuItem::item("Table", None, "u48.fixture.crates.openapp-widgets.tests.behav_19.behav_g93_menu_button_dismiss_chain.rs:92", openapp_signals::Event::new()),
        ],
    )
}

/// Mount the root widget `build` produces (adoption of children MUST happen in
/// the ambient build session, so the caller assembles the tree INSIDE this
/// closure — phase7.3 arena ownership) and run one layout+paint tick so the
/// trigger bounds are cached for the hit-test.
fn mount<W: Widget + 'static>(seed: u64, build: impl FnOnce() -> W) -> Runtime {
    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    let root = rt.scope_run(build);
    let (id, _h) = rt.insert_dyn_scoped(Box::new(root));
    rt.set_root(id);
    let mut painter = MockPainter::new();
    rt.tick(&[], SURFACE, &mut painter);
    rt
}

// One full settle frame (tick reconcile + layout + a forced overlay paint) — a
// freshly-mounted popup can be damage-gated out of `tick`'s paint, so paint the
// overlay explicitly (mirrors the B7 anchor harness `settle`).
// w6-06b5: explicit low-level frame phases replace the local settle wrapper.

/// The trigger centroid (root laid out at the origin, trigger at the column top).
fn trigger_center() -> Point {
    Point::new(20.0, TRIGGER_HEIGHT / 2.0)
}

// ── The peer popup content — the app's own side-opened surface. ─────────────

/// A minimal peer picker mounted as a sibling `Popup<W>` (the G84 side-open).
/// On a left `MouseDown` it "commits": bumps a model counter ONCE, closes its
/// OWN open latch, and — the G93 door — writes the `MenuButton`'s dismiss chain
/// `false` so the button's own dropdown collapses too. Commits on ANY left
/// press inside its box so the witness need not do cell arithmetic.
struct PeerPicker {
    /// The "model" — commit bumps it exactly once (one table inserted).
    model: Signal<u32>,
    /// This peer's own dismiss latch (`popup_when`'s two-way flag).
    own_open: Signal<bool>,
    /// The button's activation-dismiss chain, from `MenuButton::dismiss_chain()`.
    /// `None` in the NEGATIVE control (closing only the peer, not the chain).
    chain: Option<openapp_widgets::MenuDismiss>,
}

impl Renderable for PeerPicker {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for PeerPicker {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 140.0,
            height: 100.0,
        }))
    }
    fn style_properties(&self) -> Option<&StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::MouseDown {
            button: MouseButton::Left,
            ..
        } = event
        {
            // Commit: mutate the model ONCE, close our own latch, and — the G93
            // door — collapse the button's chain.
            self.model.set(self.model.peek() + 1);
            self.own_open.set(false);
            if let Some(chain) = &self.chain {
                chain.close();
            }
            return EventResult::Handled;
        }
        EventResult::Ignored
    }

    fn type_name(&self) -> &'static str {
        "PeerPicker"
    }
}

/// The fixed side-open anchor for the peer popup — clear of the dropdown
/// (Menu width 200 at the left edge), inside `SURFACE`, so a click at its
/// centre is deterministic.
const PEER_ANCHOR: Point = Point::new(240.0, 60.0);
/// A point in the middle of the peer popup (anchor + half its 140×100 box).
const PEER_HIT: Point = Point::new(PEER_ANCHOR.x + 70.0, PEER_ANCHOR.y + 50.0);

// ─────────────────────────────────────────────────────────────────────────
// 1 — a peer-popup commit through `dismiss_chain()` collapses the WHOLE chain.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn committing_from_a_peer_popup_collapses_the_whole_menu_chain() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let model: Signal<u32> = Signal::new(0);
                let peer_open: Signal<bool> = Signal::new(false);

                let mb = menu_button(fixture_def());
                // Bind ONCE, before mounting — the app's single wiring point.
                let chain = mb.dismiss_chain();

                // The peer host lives beside the trigger in the root tree; it
                // mounts the peer popup when `peer_open` flips true, anchored to
                // the button's side (the G84 `AtPoint(row.right, row.top)` shape).
                let host = {
                    let model = model.clone();
                    let peer_open = peer_open.clone();
                    let chain = chain.clone();
                    popup_when(peer_open.clone(), move || PeerPicker {
                        model: model.clone(),
                        own_open: peer_open.clone(),
                        chain: Some(chain.clone()),
                    })
                    .anchor(PopupAnchor::AtPoint(PEER_ANCHOR))
                };

                let mut rt = mount(0x93_01, move || {
                    openapp_widgets::column().child(mb).child(host)
                });

                // Open the dropdown (depth 1).
                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = trigger_center();
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    {
                        let __w606_input_0 = &mut *(rt);
                        let __w606_input_1 = p;
                        let rt: &mut Runtime = __w606_input_0;
                        let p: Point = __w606_input_1;
                        let _ = rt.dispatch_event(
                            &openapp_platform::input_recipe::MouseMove {
                                pos: p,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        );
                    };
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                {
                    let rt: &mut Runtime = &mut rt;
                    let mut painter = MockPainter::new();
                    rt.tick(&[], SURFACE, &mut painter);
                    rt.layout(SURFACE);
                    rt.paint(&mut painter as &mut dyn Painter);
                };
                assert_eq!(
                    rt.popup_stack_depth(),
                    1,
                    "harness: the trigger click mounts the dropdown"
                );

                // The app opens its OWN peer popup beside the row (depth 2).
                peer_open.set(true);
                {
                    let rt: &mut Runtime = &mut rt;
                    let mut painter = MockPainter::new();
                    rt.tick(&[], SURFACE, &mut painter);
                    rt.layout(SURFACE);
                    rt.paint(&mut painter as &mut dyn Painter);
                };
                assert_eq!(
                    rt.popup_stack_depth(),
                    2,
                    "harness: the app-owned peer popup mounts as a second entry"
                );

                // Commit inside the peer popup.
                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = PEER_HIT;
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    {
                        let __w606_input_0 = &mut *(rt);
                        let __w606_input_1 = p;
                        let rt: &mut Runtime = __w606_input_0;
                        let p: Point = __w606_input_1;
                        let _ = rt.dispatch_event(
                            &openapp_platform::input_recipe::MouseMove {
                                pos: p,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        );
                    };
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                {
                    let rt: &mut Runtime = &mut rt;
                    let mut painter = MockPainter::new();
                    rt.tick(&[], SURFACE, &mut painter);
                    rt.layout(SURFACE);
                    rt.paint(&mut painter as &mut dyn Painter);
                };
                // Arena/stack teardown is a per-frame reconcile; give the two-way
                // resets one more frame to drain, exactly like the app-side
                // `is_open := false` teardown witness.
                {
                    let rt: &mut Runtime = &mut rt;
                    let mut painter = MockPainter::new();
                    rt.tick(&[], SURFACE, &mut painter);
                    rt.layout(SURFACE);
                    rt.paint(&mut painter as &mut dyn Painter);
                };

                assert_eq!(
                    model.peek(),
                    1,
                    "G93 — the commit inserts EXACTLY one table (a fix cannot pass \
                     by dropping the insert); got {}",
                    model.peek()
                );
                assert_eq!(
                    rt.popup_stack_depth(),
                    0,
                    "G93 — a peer-popup commit that writes `dismiss_chain().close()` \
                     must collapse the WHOLE chain (the peer AND the button's own \
                     dropdown); depth stayed at {}",
                    rt.popup_stack_depth()
                );
                assert!(
                    !chain.open_signal().peek(),
                    "G93 — the chain flag reads false after the collapse"
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// 2 — NEGATIVE control / bug repro: closing ONLY the peer's own latch leaves
//     the button's dropdown standing. This is the pre-G93 bug and it makes
//     test #1 band-aid-immune.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn closing_only_the_peer_latch_leaves_the_menu_open() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let model: Signal<u32> = Signal::new(0);
                let peer_open: Signal<bool> = Signal::new(false);

                let mb = menu_button(fixture_def());
                let chain = mb.dismiss_chain();

                let host = {
                    let model = model.clone();
                    let peer_open = peer_open.clone();
                    // `chain: None` — this peer closes ONLY itself.
                    popup_when(peer_open.clone(), move || PeerPicker {
                        model: model.clone(),
                        own_open: peer_open.clone(),
                        chain: None,
                    })
                    .anchor(PopupAnchor::AtPoint(PEER_ANCHOR))
                };

                let mut rt = mount(0x93_02, move || {
                    openapp_widgets::column().child(mb).child(host)
                });

                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = trigger_center();
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    {
                        let __w606_input_0 = &mut *(rt);
                        let __w606_input_1 = p;
                        let rt: &mut Runtime = __w606_input_0;
                        let p: Point = __w606_input_1;
                        let _ = rt.dispatch_event(
                            &openapp_platform::input_recipe::MouseMove {
                                pos: p,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        );
                    };
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                {
                    let rt: &mut Runtime = &mut rt;
                    let mut painter = MockPainter::new();
                    rt.tick(&[], SURFACE, &mut painter);
                    rt.layout(SURFACE);
                    rt.paint(&mut painter as &mut dyn Painter);
                };
                assert_eq!(rt.popup_stack_depth(), 1, "harness: dropdown open");
                peer_open.set(true);
                {
                    let rt: &mut Runtime = &mut rt;
                    let mut painter = MockPainter::new();
                    rt.tick(&[], SURFACE, &mut painter);
                    rt.layout(SURFACE);
                    rt.paint(&mut painter as &mut dyn Painter);
                };
                assert_eq!(rt.popup_stack_depth(), 2, "harness: peer popup mounted");

                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = PEER_HIT;
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    {
                        let __w606_input_0 = &mut *(rt);
                        let __w606_input_1 = p;
                        let rt: &mut Runtime = __w606_input_0;
                        let p: Point = __w606_input_1;
                        let _ = rt.dispatch_event(
                            &openapp_platform::input_recipe::MouseMove {
                                pos: p,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        );
                    };
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                {
                    let rt: &mut Runtime = &mut rt;
                    let mut painter = MockPainter::new();
                    rt.tick(&[], SURFACE, &mut painter);
                    rt.layout(SURFACE);
                    rt.paint(&mut painter as &mut dyn Painter);
                };
                {
                    let rt: &mut Runtime = &mut rt;
                    let mut painter = MockPainter::new();
                    rt.tick(&[], SURFACE, &mut painter);
                    rt.layout(SURFACE);
                    rt.paint(&mut painter as &mut dyn Painter);
                };

                assert_eq!(model.peek(), 1, "harness: the peer committed once");
                assert_eq!(
                    rt.popup_stack_depth(),
                    1,
                    "G93 (negative control) — closing ONLY the peer's own latch \
                     must leave the button's dropdown STANDING; this is the \
                     pre-G93 bug that makes the positive witness band-aid-immune. \
                     Depth is {}",
                    rt.popup_stack_depth()
                );
                assert!(
                    chain.open_signal().peek(),
                    "G93 (negative control) — the button's chain is still open \
                     (the peer never touched it)"
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// 3 — `dismiss_chain()` is the SAME stable flag on every call and across the
//     per-open menu rebuild.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn dismiss_chain_is_the_stable_button_flag_across_opens() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let mb = menu_button(fixture_def());
                // Bind ONCE, before mounting.
                let chain = mb.dismiss_chain();
                let id = chain.open_signal().id();
                // A second call returns the SAME underlying signal.
                assert_eq!(
                    mb.dismiss_chain().open_signal().id(),
                    id,
                    "G93 — dismiss_chain() must return the same stable handle on \
                     every call"
                );
                assert!(
                    !chain.open_signal().peek(),
                    "G93 — closed trigger reads false"
                );

                let mut rt = mount(0x93_03, move || openapp_widgets::column().child(mb));

                // Open #1 — the flag reads true and is the SAME signal.
                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = trigger_center();
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    {
                        let __w606_input_0 = &mut *(rt);
                        let __w606_input_1 = p;
                        let rt: &mut Runtime = __w606_input_0;
                        let p: Point = __w606_input_1;
                        let _ = rt.dispatch_event(
                            &openapp_platform::input_recipe::MouseMove {
                                pos: p,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        );
                    };
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                {
                    let rt: &mut Runtime = &mut rt;
                    let mut painter = MockPainter::new();
                    rt.tick(&[], SURFACE, &mut painter);
                    rt.layout(SURFACE);
                    rt.paint(&mut painter as &mut dyn Painter);
                };
                assert_eq!(rt.popup_stack_depth(), 1, "harness: open #1");
                assert!(
                    chain.open_signal().peek(),
                    "G93 — the chain reads true while open"
                );
                assert_eq!(
                    chain.open_signal().id(),
                    id,
                    "G93 — the handle is unchanged by opening"
                );

                // Close (Esc, any dismissal route) — the flag falls to false.
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Escape,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                {
                    let rt: &mut Runtime = &mut rt;
                    let mut painter = MockPainter::new();
                    rt.tick(&[], SURFACE, &mut painter);
                    rt.layout(SURFACE);
                    rt.paint(&mut painter as &mut dyn Painter);
                };
                assert_eq!(rt.popup_stack_depth(), 0, "harness: Esc closed the menu");
                assert!(
                    !chain.open_signal().peek(),
                    "G93 — the chain reads false when closed"
                );

                // Open #2 rebuilds a FRESH Menu; the SAME grabbed handle re-tracks
                // it (the flag is the button's, not the per-open menu's).
                rt.focus_mut().focus_next();
                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = trigger_center();
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    {
                        let __w606_input_0 = &mut *(rt);
                        let __w606_input_1 = p;
                        let rt: &mut Runtime = __w606_input_0;
                        let p: Point = __w606_input_1;
                        let _ = rt.dispatch_event(
                            &openapp_platform::input_recipe::MouseMove {
                                pos: p,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        );
                    };
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                {
                    let rt: &mut Runtime = &mut rt;
                    let mut painter = MockPainter::new();
                    rt.tick(&[], SURFACE, &mut painter);
                    rt.layout(SURFACE);
                    rt.paint(&mut painter as &mut dyn Painter);
                };
                assert_eq!(rt.popup_stack_depth(), 1, "harness: open #2");
                assert!(
                    chain.open_signal().peek(),
                    "G93 — the once-bound handle re-tracks the rebuilt menu on the \
                     second open"
                );
                assert_eq!(
                    chain.open_signal().id(),
                    id,
                    "G93 — surviving the per-open rebuild, the handle keeps its id"
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// 4 — a second `MenuButton`'s dismiss chain is untouched.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn a_second_menu_buttons_dismiss_chain_is_untouched() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let mb_a = menu_button(fixture_def());
                let mb_b = menu_button(fixture_def());
                let chain_a = mb_a.dismiss_chain();
                let chain_b = mb_b.dismiss_chain();

                // Two triggers own two DISTINCT chains.
                assert_ne!(
                    chain_a.open_signal().id(),
                    chain_b.open_signal().id(),
                    "G93 — each MenuButton mints its own dismiss chain"
                );

                let mut rt = mount(0x93_04, move || {
                    openapp_widgets::column().child(mb_a).child(mb_b)
                });

                // Open A (the first trigger, at the column top).
                {
                    let __w606_input_0 = &mut rt;
                    let __w606_input_1 = trigger_center();
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    {
                        let __w606_input_0 = &mut *(rt);
                        let __w606_input_1 = p;
                        let rt: &mut Runtime = __w606_input_0;
                        let p: Point = __w606_input_1;
                        let _ = rt.dispatch_event(
                            &openapp_platform::input_recipe::MouseMove {
                                pos: p,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        );
                    };
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                {
                    let rt: &mut Runtime = &mut rt;
                    let mut painter = MockPainter::new();
                    rt.tick(&[], SURFACE, &mut painter);
                    rt.layout(SURFACE);
                    rt.paint(&mut painter as &mut dyn Painter);
                };
                assert_eq!(rt.popup_stack_depth(), 1, "harness: A is open");
                assert!(chain_a.open_signal().peek(), "A's chain is open");
                assert!(
                    !chain_b.open_signal().peek(),
                    "B's chain is untouched by opening A"
                );

                // Dismiss A through its OWN chain door.
                chain_a.close();
                {
                    let rt: &mut Runtime = &mut rt;
                    let mut painter = MockPainter::new();
                    rt.tick(&[], SURFACE, &mut painter);
                    rt.layout(SURFACE);
                    rt.paint(&mut painter as &mut dyn Painter);
                };
                assert_eq!(rt.popup_stack_depth(), 0, "harness: A collapsed");
                assert!(!chain_a.open_signal().peek(), "A's chain fell to false");
                assert!(
                    !chain_b.open_signal().peek(),
                    "G93 — dismissing A's chain leaves B's chain untouched"
                );
            });
        });
    });
}
