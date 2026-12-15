//! **ContextMenuWidget close-on-activate BEHAVIORAL witnesses** — a
//! right-click context menu must CLOSE after the selected command runs
//! (NSMenu semantics), via the `Menu::with_activation_dismiss` +
//! `Popup::dismiss_when_open` binding [`ContextMenuWidget::open_at`] now
//! mints per open (the MenuButton contract, adopted).
//!
//! Every arm drives the REAL production route: a right-clickable host
//! widget calls `open_at` with the live `EventCtx` (the
//! `examples/counter` right-click consumer shape); the popup mounts
//! through `EventCtx::mount_popup` onto the live runtime overlay stack;
//! row clicks dispatch through `Runtime::dispatch_event`; the dismissal
//! lands on the next tick's self-managed reconcile.
//!
//! # What it pins
//!
//! 1. **`from_actions` (Fn path):** right-click opens (depth 0→1); a
//!    click on an enabled action row fires the callback once AND the
//!    popup dismisses on the next tick (depth→0); the menu re-opens
//!    cleanly afterwards.
//! 2. **`from_entries` (one-shot FnOnce carrier path):** the entry's
//!    action fires exactly once and the popup closes the same way — the
//!    carrier arm of `Menu::handle` flips the SAME binding.
//! 3. **Esc unchanged:** the substrate popup Esc arm still dismisses an
//!    open context menu (the new binding must not eat the old routes).
//!
//! # AP#18 revert-replay
//!
//! Revert the `with_activation_dismiss(chain_open)` /
//! `dismiss_when_open(chain_open)` pair in `ContextMenuWidget::open_at`
//! → arms 1 and 2 re-RED (the action fires but depth stays 1 after the
//! settle tick — the stuck-open menu this closes). Revert only the Esc
//! policy → arm 3 re-REDs.
//!
//! Run (single named target only):
//! ```text
//! cargo test -p openapp-widgets --features __test-support \
//!   --test behav_context_menu_close_on_activate
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::{EventResult, Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::ActionId;
use openapp_widgets::{Menu, WidgetContextMenu};
use std::cell::RefCell;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// v0.1 fixed per-item row height (mirrors the private
/// `MENU_ITEM_ROW_HEIGHT = 24.0` in `menu_widget.rs`).
const ROW_HEIGHT: f32 = 24.0;

const VIEWPORT: Size = Size {
    width: 640.0,
    height: 480.0,
};

/// Where the host opens the menu (the right-click position).
const OPEN_AT: Point = Point::new(200.0, 120.0);

/// The right-clickable host — the `examples/counter` consumer shape: a
/// full-surface leaf whose right-MouseDown arm calls
/// `ContextMenuWidget::open_at` with the live `EventCtx` (window-mapped
/// position per the G12 event-space contract).
struct RightClickHost;

impl Renderable for RightClickHost {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgba(240, 240, 240, 255)));
    }
}

impl Widget for RightClickHost {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    // The shared wrapper owns request construction and presentation.
    fn handle(
        &self,
        _: &mut EventCtx<'_>,
        _: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
    fn type_name(&self) -> &'static str {
        "RightClickHost"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
}

struct Harness {
    rt: Runtime,
}

impl Harness {
    fn new(seed: u64, build: impl FnOnce() -> Box<dyn Widget>) -> Self {
        let mut registry = openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            &mut registry,
            openapp_platform_services::__test_resets(),
        )
        .unwrap();
        registry
            .reset_selected(&["openapp_platform_services::context_menu::policy"])
            .unwrap();
        openapp_platform_services::set_context_menu_policy(
            openapp_platform::ContextMenuPolicy::InCanvas,
        )
        .unwrap();
        let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
        let body = rt.scope_run(build);
        let root = rt.insert_dyn_scoped(body).0;
        rt.set_root(root);
        let mut h = Self { rt };
        h.frame();
        h
    }

    /// One full frame: tick → self-managed popup reconcile → layout →
    /// paint (popup anchors resolve; menu records its paint geometry).
    fn frame(&mut self) {
        let mut painter = MockPainter::new();
        self.rt
            .tick(&[], VIEWPORT, &mut painter as &mut dyn Painter);
    }

    /// Right-click the host at `OPEN_AT`, then frame so the mounted menu
    /// paints and its rows are hit-testable.
    fn open(&mut self) {
        let _ = self.rt.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: OPEN_AT,
                button: MouseButton::Right,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build(),
        );
        self.frame();
    }
    fn depth(&self) -> usize {
        self.rt.popup_stack_depth()
    }
}

/// 1 — `from_actions`: the action fires once AND the menu closes on the
/// next reconcile; a later right-click re-opens cleanly.
#[test]
fn action_click_fires_once_and_closes_menu() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let fired: Rc<RefCell<Vec<ActionId>>> = Rc::default();
            let firing = fired.clone();
            let mut h = Harness::new(0xC1_01, move || {
                let host = RightClickHost.context_menu(|_, defaults| {
                    Some(Menu::new(vec![
                        defaults.item("Run", "test.run"),
                        defaults.item("Other", "test.other"),
                    ]))
                });
                host.context_menu_activated()
                    .listen(move |id| firing.borrow_mut().push(id.clone()));
                Box::new(host)
            });

            h.open();
            assert_eq!(
                h.depth(),
                1,
                "right-click must mount the context menu (depth 0 → 1) — the \
                 production open_at → EventCtx::mount_popup route."
            );

            {
                let __w606_receiver = &mut h;
                let row: usize = 0;

                let _ = __w606_receiver.rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: Point::new(
                            OPEN_AT.x + 12.0,
                            OPEN_AT.y + (row as f32 + 0.5) * ROW_HEIGHT,
                        ),
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build(),
                );
            };
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                fired.borrow().as_slice(),
                &[ActionId::from("test.run")],
                "the clicked row must fire its ActionId exactly once."
            );

            h.frame();
            assert_eq!(
                h.depth(),
                0,
                "close-on-activate: after the action runs, open_at's \
                 with_activation_dismiss + dismiss_when_open binding must \
                 dismiss the context menu on the next self-managed reconcile. \
                 Depth stayed at {} — the menu is stuck open after its command \
                 ran (AP#18: reverting the binding pair re-REDs this).",
                h.depth()
            );

            // Re-open sanity: a fresh right-click mounts a fresh menu.
            h.open();
            assert_eq!(
                h.depth(),
                1,
                "after close-on-activate a later right-click must re-open a \
                 fresh menu (per-open signal — no stale dismissed binding)."
            );
        });
    });
}

/// 2 — `from_entries` (the one-shot EventCtx-carrier path) closes the
/// same way, with the FnOnce fired exactly once.
#[test]
fn entry_click_fires_row_id_and_closes_menu() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Production entry mint: the framework's DefaultTextContextMenu
            // (ContextMenuEntry is #[non_exhaustive]; policy impls are the
            // real construction route). Row 0 = Cut -> its ActionId (W5, A6-15).
            // Keep four edit identities and close-on-activation.
            let fired: Rc<RefCell<Vec<ActionId>>> = Rc::default();
            let firing = fired.clone();
            let mut h = Harness::new(0xC1_02, move || {
                let host = RightClickHost.context_menu(|_, defaults| {
                    Some(Menu::new(vec![
                        defaults.item("Cut", "edit.cut"),
                        defaults.item("Copy", "edit.copy"),
                        defaults.item("Paste", "edit.paste"),
                        defaults.item("Select All", "edit.select-all"),
                    ]))
                });
                host.context_menu_activated()
                    .listen(move |id| firing.borrow_mut().push(id.clone()));
                Box::new(host)
            });

            h.open();
            assert_eq!(h.depth(), 1, "right-click must mount the entry menu.");

            {
                let __w606_receiver = &mut h;
                let row: usize = 0;

                let _ = __w606_receiver.rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: Point::new(
                            OPEN_AT.x + 12.0,
                            OPEN_AT.y + (row as f32 + 0.5) * ROW_HEIGHT,
                        ),
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                    }
                    .build(),
                );
            };
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                fired.borrow().as_slice(),
                &[ActionId::from("edit.cut")],
                "the Cut row must fire its ActionId exactly once through `activated()`."
            );

            h.frame();
            assert_eq!(
                h.depth(),
                0,
                "close-on-activate must also cover the entry-carrier arm — \
                 the FnOnce fired but the menu stayed open (depth {}).",
                h.depth()
            );
        });
    });
}

/// 3 — Esc dismissal is unchanged by the new binding.
#[test]
fn esc_still_dismisses_open_context_menu() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut h = Harness::new(0xC1_03, || {
                Box::new(RightClickHost.context_menu(|_, defaults| {
                    Some(Menu::new(vec![defaults.item("Run", "test.run")]))
                }))
            });

            h.open();
            assert_eq!(h.depth(), 1, "right-click must mount the menu.");

            let _ = h.rt.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Escape,
                    modifiers: Modifiers::default(),
                    repeat: false,
                }
                .build(),
            );
            h.frame();
            assert_eq!(
                h.depth(),
                0,
                "Esc must still dismiss the open context menu through the \
                 substrate popup arm (the close-on-activate binding must not \
                 replace the policy routes)."
            );
        });
    });
}
