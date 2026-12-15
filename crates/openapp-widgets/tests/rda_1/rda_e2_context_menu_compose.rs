//! **E2 context-menu policy — the defaults are COMPOSABLE, not silently lost.**
//!
//! An installed `.context_menu(..)` policy used to receive only the
//! `DocMenuRequest` and return `Option<ContextMenu>`, so installing ANY policy
//! silently dropped the editable-text rows (Cut / Copy / Paste / Select All)
//! AND the spell-correction rows. The rows an app most wants to keep are the
//! ones it cannot rebuild: the correction rows close over widget-internal
//! provider/store state. "Extend the default menu" — the common case — was
//! therefore inexpressible, and the loss was invisible at the call site.
//!
//! The policy now receives the rows the widget WOULD have shown
//! (`DocMenuDefaults`) alongside the request. Keeping them is a call
//! (`defaults.into_menu()`); dropping them is a deliberate act, not the
//! default outcome.
//!
//! # Observables (band-aid immunity, AP#15)
//!
//! The MOUNTED popup's real row labels (the `rda_e2_context_menu_seam`
//! introspection idiom), never a policy-side echo:
//!
//! 1. **Extend** — a policy returning `defaults.into_menu()` + its own rows
//!    mounts the default rows FOLLOWED BY the app's, in that order.
//! 2. **Replace** — a policy that ignores `defaults` mounts exactly its own
//!    rows (the pre-existing behavior stays expressible).
//! 3. **Suppress** — `None` still mounts nothing.
//! 4. **The defaults are the real default menu** — what the policy is handed
//!    equals what the SAME right-click mounts with no policy installed.
//!
//! # AP#18 revert-replay
//!
//! Card w5-192: the request / defaults / answer are the one door's
//! `MenuRequest` / `MenuDefaults` / `Menu` (were `DocMenuRequest` /
//! `DocMenuDefaults` / `DocContextMenu`); app rows are `MenuDefaults::item`.
//!
//! Reverting the `DocMenuDefaults` argument (policy back to
//! `Fn(&DocMenuRequest)`) makes 1 and 4 unwritable — the default rows are
//! unreachable from a policy — and re-REDs them.
//!
//! # DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

#![forbid(unsafe_code)]

use openapp_widget::Styled as _;
use openapp_widgets::WidgetContextMenu as _; // U4-5: the shared extension replaces inherent host doors.
use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_text::{RichDocModel, RichStyle};
use openapp_widget::WidgetApp;
use openapp_widgets::{rich_doc_area_shared, Menu, MenuDefaults, MenuRequest};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};

/// The translator-free harness echoes i18n keys; with no selection and an
/// EMPTY mock clipboard the family default is exactly the Select All row.
const DEFAULT_ROW: &str = "Select All";

/// What a policy did with the defaults it was handed.
#[derive(Clone, Copy)]
enum Policy {
    /// Keep the defaults, then append the app's own rows.
    Extend,
    /// Ignore the defaults entirely (the legacy replace-all behavior).
    Replace,
    /// Deliberate suppression.
    Suppress,
}

/// The labels each policy invocation SAW in its `MenuDefaults`.
type SeenDefaults = Rc<RefCell<Vec<Vec<String>>>>;

fn harness(
    model: openapp_text::SharedRichDocModel,
    policy: Policy,
    seen: SeenDefaults,
) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let app = WidgetApp::new(move || {
        let seen = Rc::clone(&seen);
        let area = rich_doc_area_shared(model.clone())
            .font_size(16.0)
            .context_menu(move |_req: &MenuRequest, defaults: MenuDefaults| {
                seen.borrow_mut().push(defaults.labels().collect());
                match policy {
                    Policy::Extend => {
                        let cite = defaults.item("app-insert-citation", "test.app-insert-citation");
                        let track = defaults.item("app-track-changes", "test.app-track-changes");
                        let mut items = defaults.into_menu().items().to_vec();
                        items.extend([cite, track]);
                        Some(Menu::new(items))
                    }
                    Policy::Replace => Some(Menu::new(vec![
                        defaults.item("app-only-row", "test.app-only-row")
                    ])),
                    Policy::Suppress => None,
                }
            });
        WidgetApp::root(area)
    });
    finish(app)
}

fn harness_no_policy(
    model: openapp_text::SharedRichDocModel,
) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let app = WidgetApp::new(move || {
        WidgetApp::root(rich_doc_area_shared(model.clone()).font_size(16.0))
    });
    finish(app)
}

fn finish(app: WidgetApp) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let mut h = {
        let __w606_mount_app = app;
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
    (h, root)
}

fn popup_depth(h: &HeadlessHarness<WidgetApp>) -> usize {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .popup_stack_depth()
}

fn labels(h: &HeadlessHarness<WidgetApp>) -> Option<Vec<String>> {
    common::popup_menu_labels(h.app().runtime(WindowId::MAIN).expect("MAIN runtime"))
}

fn model_with_text() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph("hello world", RichStyle::plain());
    openapp_text::SharedRichDocModel::new(m)
}

/// A point inside the first text line (PAD = 16, font 16).
const CLICK: Point = Point::new(30.0, 24.0);

// ──────────────────────────────────────────────────────────────────────────
// Observable 1 — extend: defaults FIRST, then the app's own rows.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn policy_can_extend_the_default_rows() {
    on_main(|| {
        with_mock_backend(|| {
            let seen: SeenDefaults = Rc::default();
            let (mut h, _root) = harness(model_with_text(), Policy::Extend, Rc::clone(&seen));
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = CLICK;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                {
                    let _ = h.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos,
                            button: MouseButton::Right,
                            modifiers: Modifiers::default(),
                            click_count: 1,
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

            assert_eq!(popup_depth(&h), 1, "the composed menu mounts");
            let rows = labels(&h).expect("a Popup<Menu> must be mounted");
            assert_eq!(
                rows,
                vec![
                    DEFAULT_ROW.to_owned(),
                    "app-insert-citation".to_owned(),
                    "app-track-changes".to_owned(),
                ],
                "the default rows survive and the app's rows follow them — \
                 installing a policy no longer silently drops the defaults"
            );
        });
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 2 — replace stays expressible (ignore the defaults).
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn policy_can_still_replace_the_default_rows() {
    on_main(|| {
        with_mock_backend(|| {
            let seen: SeenDefaults = Rc::default();
            let (mut h, _root) = harness(model_with_text(), Policy::Replace, Rc::clone(&seen));
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = CLICK;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                {
                    let _ = h.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos,
                            button: MouseButton::Right,
                            modifiers: Modifiers::default(),
                            click_count: 1,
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

            assert_eq!(popup_depth(&h), 1, "the app's menu mounts");
            assert_eq!(
                labels(&h).expect("a Popup<Menu> must be mounted"),
                vec!["app-only-row".to_owned()],
                "dropping the defaults is still possible — but now deliberate"
            );
        });
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 3 — None still suppresses entirely.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn policy_none_still_suppresses() {
    on_main(|| {
        with_mock_backend(|| {
            let seen: SeenDefaults = Rc::default();
            let (mut h, _root) = harness(model_with_text(), Policy::Suppress, Rc::clone(&seen));
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = CLICK;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                {
                    let _ = h.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos,
                            button: MouseButton::Right,
                            modifiers: Modifiers::default(),
                            click_count: 1,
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

            assert_eq!(popup_depth(&h), 0, "policy None mounts nothing");
            assert!(labels(&h).is_none());
        });
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 4 — what the policy is handed IS the real default menu.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn defaults_handed_to_the_policy_equal_the_no_policy_menu() {
    on_main(|| {
        with_mock_backend(|| {
            // What the same right-click mounts with NO policy installed.
            let (mut h0, _r0) = harness_no_policy(model_with_text());
            {
                let __w606_input_0 = &mut h0;
                let __w606_input_1 = CLICK;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                {
                    let _ = h.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos,
                            button: MouseButton::Right,
                            modifiers: Modifiers::default(),
                            click_count: 1,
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
            let without_policy = labels(&h0).expect("the family default mounts");

            // What a policy is HANDED for the same click.
            let seen: SeenDefaults = Rc::default();
            let (mut h1, _r1) = harness(model_with_text(), Policy::Suppress, Rc::clone(&seen));
            {
                let __w606_input_0 = &mut h1;
                let __w606_input_1 = CLICK;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                {
                    let _ = h.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos,
                            button: MouseButton::Right,
                            modifiers: Modifiers::default(),
                            click_count: 1,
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

            let handed = seen.borrow();
            assert_eq!(handed.len(), 1, "the policy ran exactly once");
            assert_eq!(
                handed[0], without_policy,
                "the rows handed to the policy ARE the rows the widget would \
                 have shown — not an approximation the app must rebuild"
            );
        });
    });
}
