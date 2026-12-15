//! Card `w5-187` — a mounted SheetView under no input asks for NO frame, even
//! after another window's `Runtime` on the same thread was dropped while it
//! still owed a paint.
//!
//! **The finding.** Codex's Ledger example saw three `behav_16` grid tests
//! exhaust `tick_until_idle`'s budget when the target ran as one binary (they
//! pass alone). The producer was not the sheet: the in-cell-edit fixture's bare
//! `Runtime` was dropped owing a paint, and `Runtime::drop` scrubbed its
//! subscription rows (`SignalRuntime::forget_owner`) but not its entry in the
//! thread's pending-paint attribution. That residual kept `has_pending()` up,
//! and `WidgetApp::about_to_wait`'s effect-only fallback turned it into a real
//! frame for the lowest window — the NEXT test's MAIN — on every wake.
//!
//! **The contract (the w3-18 rule).** A widget with no input, no animation and
//! no pending model change requests no frame. Each arm drops a runtime that
//! provably owes a paint (the precondition is asserted, so the arm cannot pass
//! vacuously), then mounts a SheetView with frozen panes, a selection and a
//! scrolled position — the three Ledger shapes — and requires it to reach idle
//! within [`openapp_platform::headless::IDLE_FRAME_BUDGET`] frames and stay idle for [`M`] more. All in ONE test process:
//! nextest's process-per-test isolation would otherwise hide the leak.

use std::num::NonZeroU64;

use openapp_geo::space::Point as SpacePoint;
use openapp_geo::{Point, Size};
use openapp_grid::engine::Frozen;
use openapp_model::SparseGridModel;
use openapp_platform::app::NextWake;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{App, EventResult, Key, Modifiers, MouseButton, WindowId};
use openapp_signals::{SignalRuntime, SignalScope};
use openapp_widget::{Runtime, Sizable, WidgetApp};
use openapp_widgets::{ScrollController, SheetView};

use crate::common;
use common::on_main;

/// Frames a settled mount, a click, a key walk or a wheel notch may take to
/// reach idle: the framework's one budget, never a local one.
/// Frames the sheet must then stay idle for.
const M: u32 = 16;

const WINDOW: Size = Size {
    width: 600.0,
    height: 400.0,
};
const SHEET: Size = Size {
    width: 500.0,
    height: 300.0,
};
const DEAD_WINDOW: u64 = 0x5187;

/// Build a SheetView in a bare `Runtime` (the in-cell-edit fixture's shape),
/// select a cell and type into it so the in-cell editor mounts, then drop the
/// runtime while it still owes a paint.
fn drop_a_runtime_that_owes_paint() {
    let scope = SignalScope::new();
    scope.run(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        let window = WindowId::from_raw(NonZeroU64::new(DEAD_WINDOW).unwrap());
        let mut runtime = Runtime::new(window);
        let (host, handle) =
            runtime.insert_dyn_scoped(Box::new(SheetView::new(SparseGridModel::new())));
        runtime.set_root(host);
        runtime.focus_mut().focus(handle);
        let mut p = common::MockPainter::new();
        runtime.tick(&[], SHEET, &mut p);
        let press = openapp_platform::input_recipe::MouseDown {
            pos: SpacePoint::new(84.0, 32.0),
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build();
        runtime.tick(&[press], SHEET, &mut p);
        // Drop after the actual input dispatch,
        // before its paint, so this still proves teardown of real owed work.
        runtime.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: "5".to_string(),
            }
            .build(),
        );
        // Request a real repaint of the still-mounted window root. Input can
        // settle during dispatch now; relying on leftover input debt would
        // make this teardown witness vacuous under the new frame policy.
        assert!(runtime.mark_root_paint_dirty_window_scoped());
        SignalRuntime::mark_pending_paint_for(DEAD_WINDOW);
        assert!(
            runtime.needs_redraw(),
            "the real mounted root must owe its paint before disposal"
        );
        assert!(
            SignalRuntime::owner_has_pending_paint(DEAD_WINDOW),
            "precondition: the runtime must owe a paint when it is dropped, \
             else this arm proves nothing"
        );
        drop(runtime);
    });
}

/// Mount a SheetView with frozen panes at [`SHEET`] in the window's top-left
/// corner (the shape `common::mount_at` builds), WITHOUT its idle settle, so
/// the arm measures the settle itself.
fn mount_frozen_sheet() -> (HeadlessHarness<WidgetApp>, ScrollController) {
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let sink = std::rc::Rc::clone(&slot);
    openapp_text::install_default_text_model_registry_factory();
    let app = WidgetApp::new(move || {
        let view = SheetView::new(SparseGridModel::new()).frozen(Frozen::new(1, 1));
        *sink.borrow_mut() = Some(view.controller().clone());
        WidgetApp::root(
            openapp_widgets::column().child(
                openapp_widgets::container()
                    .width(SHEET.width)
                    .height(SHEET.height)
                    .body(view),
            ),
        )
    });
    let h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WINDOW;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    let scroll = slot.borrow_mut().take().expect("the sheet was built");
    (h, scroll)
}

// Run frames until MAIN owes nothing (at most [`openapp_platform::headless::IDLE_FRAME_BUDGET`]), then require [`M`]
// further frames to stay idle — `window_needs_redraw` read BEFORE each tick,
// the wake read after it.
// w6-06b5: canonical reactive settling and the following idle-frame proof are explicit at each arm.

/// Ledger shape 1 (`cursor_scroll_follows_the_active_cell_below_the_fold`).
#[test]
fn a_cursor_walk_below_the_fold_settles_after_a_dropped_runtime() {
    on_main(|| {
        drop_a_runtime_that_owes_paint();
        let (mut h, scroll) = mount_frozen_sheet();
        {
            let h: &mut HeadlessHarness<WidgetApp> = &mut h;
            let shape: &str = "mount";
            let main = h.window_id();
            h.tick_until_idle();
            for i in 0..M {
                assert!(
                    !h.app().window_needs_redraw(main),
                    "{shape}: idle frame {i} of {M} — MAIN owes a frame again (owed: {:?})",
                    h.last_frame().map(|r| r.owes)
                );
                let wake = h.tick();
                assert!(
                    !matches!(wake, NextWake::Soon),
                    "{shape}: idle frame {i} of {M} — the loop was scheduled Soon"
                );
            }
        }
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.mouse_down(Point::new(84.0, 32.0));
            h.mouse_up(Point::new(84.0, 32.0));
        };
        for _ in 0..20 {
            h.press_key(Key::ArrowDown);
        }
        {
            let h: &mut HeadlessHarness<WidgetApp> = &mut h;
            let shape: &str = "cursor walk below the fold";
            let main = h.window_id();
            h.tick_until_idle();
            for i in 0..M {
                assert!(
                    !h.app().window_needs_redraw(main),
                    "{shape}: idle frame {i} of {M} — MAIN owes a frame again (owed: {:?})",
                    h.last_frame().map(|r| r.owes)
                );
                let wake = h.tick();
                assert!(
                    !matches!(wake, NextWake::Soon),
                    "{shape}: idle frame {i} of {M} — the loop was scheduled Soon"
                );
            }
        }
        assert!(
            scroll.offset_signal().get().y > 0.0,
            "the cursor walk scrolled the body"
        );
    });
}

/// Ledger shape 2 (`wheel_scroll_clamps_at_the_origin`).
#[test]
fn a_wheel_clamped_at_the_origin_settles_after_a_dropped_runtime() {
    on_main(|| {
        drop_a_runtime_that_owes_paint();
        let (mut h, scroll) = mount_frozen_sheet();
        {
            let h: &mut HeadlessHarness<WidgetApp> = &mut h;
            let shape: &str = "mount";
            let main = h.window_id();
            h.tick_until_idle();
            for i in 0..M {
                assert!(
                    !h.app().window_needs_redraw(main),
                    "{shape}: idle frame {i} of {M} — MAIN owes a frame again (owed: {:?})",
                    h.last_frame().map(|r| r.owes)
                );
                let wake = h.tick();
                assert!(
                    !matches!(wake, NextWake::Soon),
                    "{shape}: idle frame {i} of {M} — the loop was scheduled Soon"
                );
            }
        }
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.mouse_down(Point::new(84.0, 32.0));
            h.mouse_up(Point::new(84.0, 32.0));
        };
        let _ = common::wheel(&mut h, Point::new(200.0, 150.0), 10.0, 10.0);
        let _ = common::wheel(&mut h, Point::new(200.0, 150.0), -500.0, -500.0);
        {
            let h: &mut HeadlessHarness<WidgetApp> = &mut h;
            let shape: &str = "wheel clamped at the origin";
            let main = h.window_id();
            h.tick_until_idle();
            for i in 0..M {
                assert!(
                    !h.app().window_needs_redraw(main),
                    "{shape}: idle frame {i} of {M} — MAIN owes a frame again (owed: {:?})",
                    h.last_frame().map(|r| r.owes)
                );
                let wake = h.tick();
                assert!(
                    !matches!(wake, NextWake::Soon),
                    "{shape}: idle frame {i} of {M} — the loop was scheduled Soon"
                );
            }
        }
        let off = scroll.offset_signal().get();
        assert!(
            off.x.abs() < 0.75 && off.y.abs() < 0.75,
            "clamped at the origin; got {off:?}"
        );
    });
}

/// Ledger shape 3 (`wheel_scroll_translates_the_offset_both_axes`).
#[test]
fn a_wheel_on_both_axes_settles_after_a_dropped_runtime() {
    on_main(|| {
        drop_a_runtime_that_owes_paint();
        let (mut h, scroll) = mount_frozen_sheet();
        {
            let h: &mut HeadlessHarness<WidgetApp> = &mut h;
            let shape: &str = "mount";
            let main = h.window_id();
            h.tick_until_idle();
            for i in 0..M {
                assert!(
                    !h.app().window_needs_redraw(main),
                    "{shape}: idle frame {i} of {M} — MAIN owes a frame again (owed: {:?})",
                    h.last_frame().map(|r| r.owes)
                );
                let wake = h.tick();
                assert!(
                    !matches!(wake, NextWake::Soon),
                    "{shape}: idle frame {i} of {M} — the loop was scheduled Soon"
                );
            }
        }
        {
            let __w606_input_0 = &mut h;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            h.mouse_down(Point::new(84.0, 32.0));
            h.mouse_up(Point::new(84.0, 32.0));
        };
        assert_eq!(
            common::wheel(&mut h, Point::new(200.0, 150.0), 30.0, 100.0),
            EventResult::Handled
        );
        {
            let h: &mut HeadlessHarness<WidgetApp> = &mut h;
            let shape: &str = "wheel on both axes";
            let main = h.window_id();
            h.tick_until_idle();
            for i in 0..M {
                assert!(
                    !h.app().window_needs_redraw(main),
                    "{shape}: idle frame {i} of {M} — MAIN owes a frame again (owed: {:?})",
                    h.last_frame().map(|r| r.owes)
                );
                let wake = h.tick();
                assert!(
                    !matches!(wake, NextWake::Soon),
                    "{shape}: idle frame {i} of {M} — the loop was scheduled Soon"
                );
            }
        }
        let off = scroll.offset_signal().get();
        assert!(
            off.x > 0.0 && off.y > 0.0,
            "the wheel scrolled both axes; got {off:?}"
        );
    });
}
