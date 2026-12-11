//! ══════════════════════════════════════════════════════════════════════════
//! Card K2 — `RichDocAreaHandle` OBSERVABLE model-version + caret/selection
//! `ReadSignal`s (consumer gaps G28/G29 from the CoWriter shadow app; the
//! shadow's module-doc gaps 2 + 4 — the `nudge_repaint` hack and the "toolbar
//! read-back doesn't follow caret moves made by typing/clicking INSIDE the
//! widget" gap).
//!
//! Band-aid-immune behavioral ship-gate driving the REAL widget pipeline (a
//! `RichDocArea` mounted in a `HeadlessHarness`, plus a paged `paint_into_mock`
//! + direct-dispatch arm), mirroring the existing handle witnesses
//! (`rich_doc_area_handle_insert_shipgate.rs`) exactly.
//! ══════════════════════════════════════════════════════════════════════════
//!
//! The new surface:
//!   * `handle.version_signal() -> ReadSignal<u64>` — the widget's model-version
//!     MIRROR. Fires on EVERY committed edit: widget-internal typing / IME /
//!     paste AND every handle mutator. Retires the CoWriter `nudge_repaint`
//!     hack (gap 2).
//!   * `handle.caret_signal() -> ReadSignal<DocCaret>` — fires on caret moves
//!     from clicking / typing INSIDE the widget (gap 4 — the toolbar read-back
//!     that never followed in-widget caret moves).
//!   * `handle.selection_signal() -> ReadSignal<Option<(DocCaret, DocCaret)>>`
//!     — normalized `(min, max)`, `None` when collapsed.
//!
//! Witnesses map to the card:
//!   (a) `version_signal` fires on a handle mutator (`toggle_format` over a
//!       selection) WITHOUT any nudge — a live `effect` subscriber counter ticks;
//!   (b) `caret_signal` fires when the caret moves via a pointer click AND via
//!       typing (real events through the harness);
//!   (c) `selection_signal` transitions `None -> Some` on a shift-extend and
//!       back to `None` on collapse (latest value captured off a live effect);
//!   (d) toolbar read-back: after a click lands the caret inside BOLD text, a
//!       subscriber recomputing `handle.caret_format()` off `caret_signal`
//!       observes `bold == On` (the exact CoWriter `FormatSignals` gap);
//!   (e) PAGED arm: `caret_signal` fires on a click in paged mode too.
//!
//! ── Why RED at HEAD (right reason, not a proxy) ─────────────────────────────
//! At HEAD `RichDocAreaHandle` has no `version_signal` / `caret_signal` /
//! `selection_signal` methods, so this file is COMPILE-RED (the AP#15
//! source-presence idiom for a not-yet-existing additive API). It greens ONLY
//! when K2 lands those methods in `rich_doc_area.rs`.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Reverting the K2 production diff re-REDs this file (it stops compiling — the
//! three signal accessors vanish).
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT `#[ignore]`, delete, comment out, or invert these assertions. Green
//! them ONLY by landing the K2 production seam in `rich_doc_area.rs`.

#![forbid(unsafe_code)]

use openapp_widget::Styled as _;
use openapp_widgets_testkit::EditorProbeExt as _;
use openapp_widgets_testkit::RichDocProbe as _;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{EventResult, Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::{guarded_effect, SignalRuntime, SignalScope};
use openapp_text::{DocCaret, PageSetup, RichDocModel, RichStyle, RunFormat};
use openapp_widget::{EventCtx, InterceptionStack, Widget, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocArea, RichDocAreaHandle};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock};

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};
/// `rich_doc_area::PAD` (content inset) — a click just inside it focuses the
/// widget and lands the caret in the leading paragraph.
const PAD: f32 = 16.0;

// ── mount ─────────────────────────────────────────────────────────────────────

/// Mount `model` and return the harness plus a handle sharing its state (grabbed
/// BEFORE the builder moves the area into the app closure) and the root id.
fn mount(
    model: openapp_text::SharedRichDocModel,
) -> (HeadlessHarness<WidgetApp>, RichDocAreaHandle, WidgetId) {
    let area = rich_doc_area_shared(model).font_size(16.0);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let root = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .root()
        .expect("root set");
    // Focus + land the caret (collapsed) in the leading paragraph.
    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    (h, handle, root)
}

fn with_area<R>(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    f: impl FnOnce(&RichDocArea) -> R,
) -> R {
    use std::any::Any;
    let runtime = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena = runtime.arena();
    let area = (arena.get(root).expect("root present") as &dyn Any)
        .downcast_ref::<RichDocArea>()
        .expect("root is a RichDocArea");
    f(area)
}

// ── model fixtures ──────────────────────────────────────────────────────────────

/// One long plain paragraph (block 0), so a click far to the right lands a
/// caret at a genuinely different byte than the mount click at pos ~0.
fn model_one_long_para() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph("Alpha the quick brown fox jumps over", RichStyle::plain());
    openapp_text::SharedRichDocModel::new(m)
}

/// Block 0 = plain "Plain leading paragraph", block 1 = a fully-BOLD paragraph
/// — the toolbar read-back fixture (witness d). A click into block 1 must make
/// `caret_format().bold` read `On`.
fn model_plain_then_bold() -> openapp_text::SharedRichDocModel {
    let bold = RichStyle::plain().with_bold(true);
    let mut m = RichDocModel::new();
    m.push_paragraph("Plain leading paragraph", RichStyle::plain());
    m.push_paragraph("Boldboldbold heading", bold);
    openapp_text::SharedRichDocModel::new(m)
}

// ── keyboard / mouse helpers ─────────────────────────────────────────────────────

// ══════════════════════════════════════════════════════════════════════════
// (a) version_signal FIRES on a handle mutator WITHOUT any nudge
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn version_signal_fires_on_handle_toggle_format_without_nudge() {
    on_main(|| {
        let model = model_one_long_para();
        let (mut h, handle, _root) = mount(model);

        // A live subscriber counting every version-signal fire.
        let ver = handle.version_signal();
        let fires = Rc::new(Cell::new(0_u32));
        let fires_c = Rc::clone(&fires);
        let _sub = guarded_effect(move || {
            let _ = ver.get();
            fires_c.set(fires_c.get() + 1);
        });
        SignalRuntime::flush();
        let base = fires.get(); // registration run

        // Make a NON-EMPTY selection (block 0, first 5 bytes) — this moves the
        // caret / sets the anchor but does NOT commit an edit, so it must not
        // bump the version.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Home;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let k: Key = __w606_input_1;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: k,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        for _ in 0..5 {
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = Key::ArrowRight;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let k: Key = __w606_input_1;
                {
                    let _ = h.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key: k,
                            modifiers: Modifiers::NONE.with_shift(true),
                            repeat: false,
                        }
                        .build(),
                    );
                    h.tick()
                };
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
        }
        SignalRuntime::flush();
        assert_eq!(
            fires.get(),
            base,
            "extending a selection is not an edit — version_signal must not fire"
        );

        // A handle mutator that COMMITS an edit — no nudge_repaint anywhere.
        handle.toggle_format(RunFormat::Bold);
        SignalRuntime::flush();
        assert!(
            fires.get() > base,
            "version_signal must fire on a committed handle edit (toggle_format \
             over a selection) with no nudge (RED at HEAD: no version_signal)"
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// (b) caret_signal FIRES on a pointer click AND on typing
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn caret_signal_fires_on_pointer_click_and_typing() {
    on_main(|| {
        let model = model_one_long_para();
        let (mut h, handle, root) = mount(model);

        let caret_sig = handle.caret_signal();
        let fires = Rc::new(Cell::new(0_u32));
        let fires_c = Rc::clone(&fires);
        let _sub = guarded_effect(move || {
            let _ = caret_sig.get();
            fires_c.set(fires_c.get() + 1);
        });
        SignalRuntime::flush();
        let base = fires.get();

        // ── pointer click that MOVES the caret ──
        let before = with_area(&h, root, |a| a.probe().doc_caret());
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(180.0, PAD + 8.0);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        let after_click = with_area(&h, root, |a| a.probe().doc_caret());
        assert_ne!(
            before, after_click,
            "the far-right click must genuinely move the caret (test precondition)"
        );
        SignalRuntime::flush();
        let after_click_fires = fires.get();
        assert!(
            after_click_fires > base,
            "caret_signal must fire on a pointer click that moves the caret \
             (RED at HEAD: no caret_signal)"
        );

        // ── typing that MOVES the caret ──
        let before_type = with_area(&h, root, |a| a.probe().doc_caret());
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "Z";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let text: &str = __w606_input_1;

            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        let after_type = with_area(&h, root, |a| a.probe().doc_caret());
        assert_ne!(
            before_type, after_type,
            "typing must advance the caret (test precondition)"
        );
        SignalRuntime::flush();
        assert!(
            fires.get() > after_click_fires,
            "caret_signal must fire again when typing advances the caret"
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// (c) selection_signal transitions None -> Some -> None
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn selection_signal_none_to_some_to_none() {
    on_main(|| {
        let model = model_one_long_para();
        let (mut h, handle, _root) = mount(model);

        // Own the derived (last-handle-drop reclaim) + capture its latest value.
        let sel_sig = handle.selection_signal();
        let latest: Rc<RefCell<Option<core::ops::Range<DocCaret>>>> = Rc::new(RefCell::new(None));
        let latest_c = Rc::clone(&latest);
        let sel_for_effect = sel_sig.clone();
        let _sub = guarded_effect(move || {
            *latest_c.borrow_mut() = sel_for_effect.get();
        });

        // Collapse to a known start.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Home;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let k: Key = __w606_input_1;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: k,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        SignalRuntime::flush();
        assert_eq!(
            *latest.borrow(),
            None,
            "a collapsed caret reports no selection"
        );
        assert_eq!(
            sel_sig.peek(),
            None,
            "selection_signal peeks None while collapsed"
        );

        // Shift-extend → Some(min, max).
        for _ in 0..4 {
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = Key::ArrowRight;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let k: Key = __w606_input_1;
                {
                    let _ = h.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key: k,
                            modifiers: Modifiers::NONE.with_shift(true),
                            repeat: false,
                        }
                        .build(),
                    );
                    h.tick()
                };
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
        }
        SignalRuntime::flush();
        let some = latest.borrow().clone();
        assert!(
            some.is_some(),
            "a shift-extend must transition selection_signal None -> Some \
             (RED at HEAD: no selection_signal)"
        );
        let core::ops::Range { start: lo, end: hi } = some.clone().expect("selection Some");
        assert!(lo < hi, "the reported pair is normalized (min < max)");
        assert_eq!(
            some,
            sel_sig.peek(),
            "the effect's captured value matches a fresh peek"
        );

        // Collapse (plain ArrowRight drops the anchor) → back to None.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::ArrowRight;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let k: Key = __w606_input_1;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: k,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        SignalRuntime::flush();
        assert_eq!(
            *latest.borrow(),
            None,
            "collapsing the selection transitions selection_signal Some -> None"
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// (d) toolbar read-back — caret_signal drives caret_format().bold == On
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn caret_signal_drives_toolbar_bold_readback() {
    on_main(|| {
        let model = model_plain_then_bold();
        let (mut h, handle, root) = mount(model);

        // The toolbar's reactive read-back: recompute caret_format() whenever the
        // caret moves, mirroring CoWriter's FormatSignals.bold.
        let caret_sig = handle.caret_signal();
        let handle_for_effect = handle.clone();
        let bold_seen = Rc::new(Cell::new(false));
        let bold_seen_c = Rc::clone(&bold_seen);
        let _sub = guarded_effect(move || {
            let _ = caret_sig.get();
            bold_seen_c.set(handle_for_effect.caret_format().bold.is_on());
        });
        SignalRuntime::flush();

        // After mount the caret sits in the PLAIN block 0 → bold Off.
        assert!(
            !bold_seen.get(),
            "the leading plain paragraph reads bold Off"
        );

        // Click into the MIDDLE of the bold block 1 (so the probed char-before is
        // bold). Move there by keyboard-independent pointer click on line 2.
        // Land the caret in block 1, then step a few chars in.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::ArrowDown;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let k: Key = __w606_input_1;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: k,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::ArrowRight;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let k: Key = __w606_input_1;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: k,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::ArrowRight;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let k: Key = __w606_input_1;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: k,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::ArrowRight;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let k: Key = __w606_input_1;
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: k,
                        modifiers: Modifiers::default(),
                        repeat: false,
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        let landed = with_area(&h, root, |a| a.probe().doc_caret());
        assert_eq!(landed.block, 1, "caret moved into the bold block 1");
        assert!(landed.pos.0 > 0, "caret is a few chars into the bold text");

        SignalRuntime::flush();
        assert!(
            bold_seen.get(),
            "a subscriber recomputing caret_format() off caret_signal observes \
             bold == On once the caret enters bold text (the CoWriter \
             FormatSignals gap; RED at HEAD: no caret_signal)"
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// (e) PAGED arm — caret_signal fires on a click in paged mode too
// ══════════════════════════════════════════════════════════════════════════

/// A compact three-page paged document (mirrors `rda_paged_caret.rs`).
fn three_page_area() -> RichDocArea {
    let setup = (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(400.0)
        .with_page_height(260.0)
        .with_margin_top(20.0)
        .with_margin_right(20.0)
        .with_margin_bottom(20.0)
        .with_margin_left(20.0)
        .with_column_count(1)
        .with_column_gap(24.0);
    let mut m = RichDocModel::new();
    assert!(m.set_page_setup(setup.clone()));
    m.push_paragraph("Alpha page zero paragraph.", RichStyle::plain());
    m.push_page_break();
    m.push_paragraph("Bravo page one paragraph.", RichStyle::plain());
    m.push_page_break();
    m.push_paragraph("Charlie page two paragraph.", RichStyle::plain());
    rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m)).paged(true)
}

fn dispatch(
    scope: &SignalScope,
    w: &dyn Widget,
    e: &UiEvent<openapp_geo::space::Committed>,
) -> EventResult {
    let mut interception = InterceptionStack::default();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
    w.handle(&mut ctx, e)
}

const TALL: openapp_geo::space::Rect<openapp_geo::space::Committed> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 500.0,
        height: 6000.0,
    },
};

#[test]
fn caret_signal_fires_on_click_in_paged_mode() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut area = three_page_area();
            let handle = area.handle();
            // Paint once so the paged carve is built (page cards + fragments).
            // Since `b46801d00` the carve runs in `prepare_geometry`, not
            // `paint` (`geometry-implementation-report.md:66-68` — detached
            // fixtures "bind/prepare … before painting"; the paint-time fallback
            // "was not restored"), so bind + prepare the interaction geometry
            // through the sanctioned testkit helper first, as the sibling
            // `rda_paged_caret.rs` fixture does. Prepared BEFORE the caret-signal
            // effect below so the carve does not count as a caret fire.
            let _bounds_source = common::prepare_widget_geometry(&mut area, TALL);
            let _ = paint_into_mock(&area, TALL);

            let caret_sig = handle.caret_signal();
            let fires = Rc::new(Cell::new(0_u32));
            let fires_c = Rc::clone(&fires);
            let _sub = guarded_effect(move || {
                let _ = caret_sig.get();
                fires_c.set(fires_c.get() + 1);
            });
            SignalRuntime::flush();
            let base = fires.get();

            // Click inside block 2's page-1 fragment (a genuinely different
            // caret than the un-clicked start).
            let frag = area.probe_paged_block_fragments(2);
            assert_eq!(frag.len(), 1, "block 2 is a single fragment");
            assert_eq!(frag[0].page, 1, "block 2 is on page index 1");
            let click: openapp_geo::space::Point<openapp_geo::space::Committed> =
                openapp_geo::space::Point::new(
                    frag[0].paint_origin.x + 5.0,
                    frag[0].clip_top_window + 3.0,
                );
            assert_eq!(
                dispatch(&scope, &area, &{
                    let __w606_input_0 = click.x;
                    let __w606_input_1 = click.y;
                    let x: f32 = __w606_input_0;
                    let y: f32 = __w606_input_1;

                    openapp_platform::input_recipe::MouseDown {
                        pos: openapp_geo::space::Point::new(x, y),
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build()
                }),
                EventResult::Handled
            );
            assert_eq!(
                area.probe().doc_caret().block,
                2,
                "the paged click landed the caret in block 2 (test precondition)"
            );

            SignalRuntime::flush();
            assert!(
                fires.get() > base,
                "caret_signal must fire on a click in PAGED mode too \
                 (RED at HEAD: no caret_signal)"
            );
        });
    });
}
