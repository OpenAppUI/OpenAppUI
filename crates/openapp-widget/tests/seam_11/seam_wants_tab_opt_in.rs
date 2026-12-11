//! **Tab opt-in (`Widget::wants_tab`) — a focused widget can claim
//! `Tab` / `Shift+Tab` before the focus-cycle intercept.**
//!
//! # The contract
//!
//! The runtime intercepts `Key::Tab` / `Shift+Tab` for focus cycling
//! (`focus_next` / `focus_prev`) BEFORE the generic three-phase dispatch,
//! so by default a focused widget's `handle()` NEVER sees Tab — v0.1
//! behavior: Tab ALWAYS cycles focus. `Widget::wants_tab` is the opt-in
//! that reverses this FOR THE FOCUSED WIDGET ONLY (mirrors the G18 IME
//! opt-out, but OPT-IN because Tab — unlike IME/KeyDown — is otherwise
//! unconditionally consumed):
//!
//! - A focused widget whose `wants_tab()` returns `true` receives a bare
//!   `Tab` / `Shift+Tab` (no Cmd/accelerator) in its `handle()` like any
//!   other `KeyDown`.
//! - It returns `EventResult::Handled` to CONSUME the Tab (focus does not
//!   cycle), or `EventResult::Ignored` to DECLINE it — in which case the
//!   runtime falls back to the default focus cycle.
//! - A widget that does NOT opt in keeps the v0.1 Tab-cycles-focus
//!   behavior: its `handle()` never sees Tab.
//!
//! # Production path driven
//!
//! `Runtime::dispatch_event(KeyDown { Tab })` →
//! `Runtime::dispatch_event_inner`: the guarded `Key::Tab` focus-cycle arms
//! (`&& !self.focused_wants_tab()`) step aside for an opted-in focused
//! widget so the bare Tab flows through the generic three-phase dispatch to
//! that widget's `handle()`; the post-dispatch "Tab opt-in fallback"
//! restores the focus cycle when the widget IGNORES it.
//!
//! Three arms:
//! 1. `wants_tab()` + `Handled` → widget's `handle()` sees Tab / Shift+Tab;
//!    focus does NOT move.
//! 2. `wants_tab()` + `Ignored` → widget's `handle()` sees the Tab AND the
//!    runtime falls back to cycling focus.
//! 3. default (`wants_tab() == false`) → `handle()` never sees Tab; focus
//!    cycles (the pre-existing v0.1 behavior — the no-regression sentinel).
//!
//! Run: `cargo test -p openapp-widget --test seam_wants_tab_opt_in`

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::WidgetId;
use openapp_platform::event::{EventResult, UiEvent};
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, PaintCtx, Renderable, Runtime, Widget, WidgetArena, WidgetHandle};

// ───────────────────────────────────────────────────────────────────
// Singleton worker thread — `openapp-signals` enforces a process-global
// single-threaded contract (P0.3); `cargo test` runs tests in parallel.
// Route every `SignalScope` / `Runtime` touch through one worker (the
// established pattern, cf. `seam_gate_8_keyboard_bubbles_to_ancestor.rs`).
// ───────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ───────────────────────────────────────────────────────────────────
// `TabLeaf` — focusable leaf configured with:
//   * `wants_tab`  — the `Widget::wants_tab` opt-in return value, and
//   * `consume`    — whether its `handle()` returns `Handled` (consume)
//                    or `Ignored` (decline) for a `Tab` KeyDown.
// It records the `modifiers.shift` of every `Tab` KeyDown it actually
// sees in `handle()` (so the test can assert both COUNT and DIRECTION).
// ───────────────────────────────────────────────────────────────────

struct TabLeaf {
    wants_tab: bool,
    consume: bool,
    /// One entry per `Tab` KeyDown seen in `handle()`; `true` ⟺ Shift+Tab.
    tabs_seen: Rc<RefCell<Vec<bool>>>,
}

impl Renderable for TabLeaf {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for TabLeaf {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _: &mut EventCtx<'_>,
        e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::KeyDown {
            key: Key::Tab,
            modifiers,
            ..
        } = e
        {
            self.tabs_seen.borrow_mut().push(modifiers.shift);
            return if self.consume {
                EventResult::Handled
            } else {
                EventResult::Ignored
            };
        }
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn wants_tab(&self) -> bool {
        self.wants_tab
    }
    fn type_name(&self) -> &'static str {
        "TabLeaf"
    }
}

// ───────────────────────────────────────────────────────────────────
// `Container` — multi-child structural container mirroring the real
// `Container` child-registration discipline (`register_children` drains
// the inline boxed children into the arena; `children` reports their ids
// post-registration), so the arena stamps `parent_of(child) -> self`.
// ───────────────────────────────────────────────────────────────────

struct Container {
    inline: Option<Vec<Box<dyn Widget>>>,
    ids: Vec<WidgetId>,
}

impl Renderable for Container {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for Container {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn is_focusable(&self) -> bool {
        false
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(kids) = self.inline.take() {
            for k in kids {
                let (id, _h) = arena.insert_dyn(k);
                self.ids.push(id);
            }
        }
    }
    fn type_name(&self) -> &'static str {
        "Container"
    }
}

/// Build a runtime whose root is a `Container` over `leaves`, seed keyboard
/// focus on the first child, and return `(runtime, child_ids)` (child ids in
/// declaration order). The tab ring is rebuilt so `focus_next` / `focus_prev`
/// have a populated ring to walk.
fn setup(leaves: Vec<Box<dyn Widget>>) -> (Runtime, Vec<WidgetId>) {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(77).unwrap()));
    let container = Container {
        inline: Some(leaves),
        ids: Vec::new(),
    };
    let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(container));
    runtime.set_root(root_id);

    // Recover the registered child ids in declaration order.
    let mut ids: Vec<WidgetId> = Vec::new();
    runtime
        .arena()
        .get(root_id)
        .expect("root container must be registered after set_root")
        .children(&mut ids);

    // Populate the tab ring so focus cycling has somewhere to go.
    runtime.rebuild_focus_tab_ring_for_test_support();

    // Seed focus on the first child.
    runtime
        .focus_mut()
        .focus(WidgetHandle::<dyn Widget>::from_id(ids[0]));
    assert_eq!(
        runtime.focus().focused().map(|h| h.id()),
        Some(ids[0]),
        "focus must be seeded on the first child"
    );

    (runtime, ids)
}

/// **Arm 1 — `wants_tab()` + `Handled`: the focused widget receives
/// `Tab` / `Shift+Tab` in `handle()`, and focus does NOT cycle.**
#[test]
fn wants_tab_widget_consumes_tab_and_shift_tab() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let seen = Rc::new(RefCell::new(Vec::new()));
            let leaf_a = TabLeaf {
                wants_tab: true,
                consume: true,
                tabs_seen: Rc::clone(&seen),
            };
            // A second, default focusable so a ring exists to (wrongly) cycle
            // into — proving focus stays put is only meaningful with a target.
            let leaf_b = TabLeaf {
                wants_tab: false,
                consume: false,
                tabs_seen: Rc::new(RefCell::new(Vec::new())),
            };

            let (mut runtime, ids) = setup(vec![Box::new(leaf_a), Box::new(leaf_b)]);
            let (a, b) = (ids[0], ids[1]);

            // Tab → reaches A's handle (Tab, not Shift), consumed.
            let r = runtime.dispatch_event(&{
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Tab,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            assert_eq!(
                r,
                EventResult::Handled,
                "opted-in widget consuming Tab must yield Handled"
            );
            assert_eq!(
                *seen.borrow(),
                vec![false],
                "A's handle() must see exactly one Tab (shift=false)"
            );
            assert_eq!(
                runtime.focus().focused().map(|h| h.id()),
                Some(a),
                "consumed Tab must NOT cycle focus — focus stays on A"
            );

            // Shift+Tab → reaches A's handle (shift=true), consumed.
            let r = runtime.dispatch_event(&{
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Tab,
                    modifiers: Modifiers::NONE.with_shift(true),
                    repeat: false,
                }
                .build()
            });
            assert_eq!(r, EventResult::Handled);
            assert_eq!(
                *seen.borrow(),
                vec![false, true],
                "A's handle() must also see Shift+Tab (shift=true)"
            );
            assert_eq!(
                runtime.focus().focused().map(|h| h.id()),
                Some(a),
                "consumed Shift+Tab must NOT cycle focus either"
            );

            // Sanity: B never got involved.
            assert_ne!(a, b, "the two leaves are distinct widgets");
        });
    });
}

/// **Arm 2 — `wants_tab()` + `Ignored`: the focused widget receives the
/// Tab in `handle()`, AND the runtime falls back to cycling focus.**
#[test]
fn wants_tab_widget_ignoring_tab_falls_through_to_focus_cycle() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let seen_a = Rc::new(RefCell::new(Vec::new()));
            let leaf_a = TabLeaf {
                wants_tab: true,
                consume: false, // opts IN, then declines → fallback cycles
                tabs_seen: Rc::clone(&seen_a),
            };
            let leaf_b = TabLeaf {
                wants_tab: false,
                consume: false,
                tabs_seen: Rc::new(RefCell::new(Vec::new())),
            };

            let (mut runtime, ids) = setup(vec![Box::new(leaf_a), Box::new(leaf_b)]);
            let (_a, b) = (ids[0], ids[1]);

            let r = runtime.dispatch_event(&{
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Tab,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });

            // The opted-in widget DID receive the Tab in handle()...
            assert_eq!(
                *seen_a.borrow(),
                vec![false],
                "opted-in A must still see the Tab in handle() even though it declines"
            );
            // ...and because it declined (Ignored), the runtime cycled focus.
            assert_eq!(
                runtime.focus().focused().map(|h| h.id()),
                Some(b),
                "an opted-in widget that IGNORES Tab falls back to the default \
                 focus cycle — focus advances A → B"
            );
            assert_eq!(
                r,
                EventResult::Handled,
                "the fallback focus cycle reports Handled (the Tab was consumed \
                 by navigation)"
            );
        });
    });
}

/// **Arm 3 (no-regression sentinel) — a default widget (`wants_tab()`
/// == false) never sees Tab in `handle()`; the focus-cycle intercept
/// consumes it before dispatch, exactly as in v0.1.**
#[test]
fn default_widget_never_sees_tab_and_focus_cycles() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let seen_a = Rc::new(RefCell::new(Vec::new()));
            let leaf_a = TabLeaf {
                wants_tab: false, // DEFAULT — does not opt in
                consume: false,
                tabs_seen: Rc::clone(&seen_a),
            };
            let leaf_b = TabLeaf {
                wants_tab: false,
                consume: false,
                tabs_seen: Rc::new(RefCell::new(Vec::new())),
            };

            let (mut runtime, ids) = setup(vec![Box::new(leaf_a), Box::new(leaf_b)]);
            let (_a, b) = (ids[0], ids[1]);

            let r = runtime.dispatch_event(&{
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Tab,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });

            assert!(
                seen_a.borrow().is_empty(),
                "a non-opted-in focused widget must NEVER see Tab in handle() — \
                 the focus-cycle intercept consumes it first (v0.1 behavior)"
            );
            assert_eq!(
                runtime.focus().focused().map(|h| h.id()),
                Some(b),
                "Tab cycles focus A → B for a default widget"
            );
            assert_eq!(
                r,
                EventResult::Handled,
                "the focus-cycle intercept returns Handled"
            );
        });
    });
}
