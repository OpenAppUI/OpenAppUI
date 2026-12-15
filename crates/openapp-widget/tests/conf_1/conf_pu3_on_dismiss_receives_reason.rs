//! INTENTIONAL RED — popup-unification PU-3.
//!
//! EXPECTED TO FAIL until popup-unification PU-3
//! ("Thread `on_dismiss(PopupDismissReason)` + rename Action→Programmatic").
//!
//! ── What this witnesses (band-aid-immune, AP#15) ──────────────────────────
//! ARCHITECTURE.md §3.11 (docs/ARCHITECTURE.md:1672) mandates:
//!   `pub fn on_dismiss<F: Fn(PopupDismissReason) + 'static>(self, handler: F) -> Self;`
//! i.e. the user's dismiss callback must LEARN WHY the popup dismissed
//! (Escape vs. OutsideClick vs. Programmatic). This is the genuine
//! spec-mandated downstream effect — the callback receives the reason.
//!
//! This test drives the PRODUCTION dismissal path end-to-end. It mounts a
//! popup via the REAL production route (`EventCtx::mount_popup` from inside a
//! focusable widget's `Widget::handle`, driven by `Runtime::dispatch_event`'s
//! deferred mount-queue drain — the exact hand-rolled drain PU-1 folds into the
//! canonical push), installs an `on_dismiss` handler that WRITES the received
//! reason into a real spy `Cell<Option<PopupDismissReason>>`, dispatches a genuine
//! outside-click `UiEvent::MouseDown`, and asserts the spy observed
//! `Some(PopupDismissReason::OutsideClick)`. It touches NO `__p4_3_*` __test-support
//! hook (re-anchored onto production per Council-2 R3). The observable is a real
//! `Cell` state mutation — never a return-value, trace, or NextWake proxy. The
//! production `mount_popup` drain (event.rs:308) pushes the entry with
//! `content_bounds == None`, so any `MouseDown` is an OUTSIDE click (the
//! outside-click arm reads `bounds_opt.is_some_and(rect_contains)` → `false` when
//! bounds are `None`), driving the canonical dismiss without any bounds setup.
//!
//! ── Why it is RED at HEAD (the gap) ───────────────────────────────────────
//! At HEAD (origin/main 42b1524c4) the `on_dismiss` handler is ZERO-ARG:
//!   * popup.rs:321 — `PopupDismissHandler = Rc<dyn Fn() + 'static>`
//!   * popup.rs:496 — `pub fn on_dismiss(mut self, handler: impl Fn() + 'static) -> Self`
//!   * popup.rs:460 — default `Rc::new(|| {})`
//!   * runtime.rs:1349/1386 — stored `on_dismiss: Box<dyn FnMut()>`
//!   * runtime.rs:2925 — fired arg-less `(entry.on_dismiss)()` inside
//!     `dismiss_topmost_popup(reason)`, while the already-computed `reason`
//!     is fed ONLY to the `popup::close` trace at runtime.rs:2933.
//!   * event.rs:309 / popup.rs:552 — both mount routes rewrap the handler
//!     as a zero-arg `Box::new(move || (on_dismiss)())`.
//! Because the closure CANNOT receive the reason today, the spy is never
//! written and stays at its `None` default. The assertion below
//! (`spy == Some(OutsideClick)`) therefore fails at the genuine downstream
//! observable: `None != Some(OutsideClick)`. It is RED for the RIGHT REASON
//! (a real state mismatch on the spec-mandated effect), not a compile /
//! setup / proxy error.
//!
//! (Wave-1 mount precondition: card 01 makes the production mount push the
//! trapping focus scope. This witness does not read the scope stack — it reads
//! only the `on_dismiss` reason spy — so it is greenable by PU-3 (card 05b)
//! alone once card 01's production mount is in place; card 01 is the Wave-1
//! precondition that the popup mounts + dismisses on the live route at all.)
//!
//! ── How PU-3 greens it (the mechanism) ────────────────────────────────────
//! PU-3 changes popup.rs:321/496 to `Fn(PopupDismissReason)`, the stored
//! field runtime.rs:1386 to `Box<dyn FnMut(PopupDismissReason)>`, fires
//! `(entry.on_dismiss)(reason)` at runtime.rs:2925, and threads the reason
//! through both mount rewraps (event.rs:309 / popup.rs:552 →
//! `Box::new(move |reason| (on_dismiss)(reason))`). At that point the
//! closure receives `OutsideClick` and writes it to the spy.
//!
//! ── Rewrite-on-green (the repo's established signature-gap idiom) ──────────
//! Because the handler is arity-changing, the RED-and-compiling form here
//! installs a ZERO-ARG closure (the only shape that compiles at HEAD), which
//! cannot write the reason. When PU-3 lands, the EXECUTION CARD REWRITES the
//! closure to `move |reason| spy_for_closure.set(Some(reason))` — the
//! minimal edit that makes the spy observe the reason. See the sibling
//! source-presence pin `arch_s3_3_11_on_dismiss_callback_fires.rs` (same
//! class: zero-arg-today vs. reason-carrying spec) whose closures the same
//! card rewrites to `|_reason|`. The single `// PU-3 REWRITE-ON-GREEN`
//! marker on the closure line below is the exact edit site.
//!
//! ── AP#18 revert-replay ───────────────────────────────────────────────────
//! Once GREEN, reverting the PU-3 wiring (restoring the zero-arg
//! `(entry.on_dismiss)()` at runtime.rs:2925 and the `Fn()` handler type)
//! must re-RED this test — the closure loses its reason argument and the spy
//! reverts to `None`.
//!
//! ── DO NOT delete / DO NOT `#[ignore]` this test ──────────────────────────
//! This is a TRACKED intentional RED. Do NOT add `#[ignore]`, delete it,
//! comment it out, or weaken/invert its assertion. It flips GREEN ONLY when
//! the real PU-3 production wiring lands (per the rewrite-on-green note).
//!
//! Registry: docs/build/popup-unification/INDEX.md (entry PU-3).

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Point, Size};
use openapp_platform::{EventResult, Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_widget::{EventCtx, PaintCtx, Popup, PopupDismissReason, Renderable, Runtime, Widget};

// ─── Singleton main-thread worker ──────────────────────────────────────────
// The openapp-signals runtime is main-thread-pinned; each `#[test]` runs on a
// fresh cargo OS thread. Serialize all runtime work onto ONE named worker so
// `assert_main_thread` (the same worker for every job) never trips — the exact
// idiom used by the sibling `arch_s3_3_11_on_dismiss_callback_fires.rs`.

use openapp_test_worker::on_main;

// ─── The popup body content ────────────────────────────────────────────────

struct PopupBody;
impl Renderable for PopupBody {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for PopupBody {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }

    fn type_name(&self) -> &'static str {
        "PopupBody"
    }
}

// ─── The document field that mounts a popup via the PRODUCTION route ────────
//
// A focusable document field that, on a `KeyDown`, mounts a builder popup via
// the production `EventCtx::mount_popup` queue. It carries the on_dismiss spy so
// the mounted popup's `on_dismiss` handler is wired at construction. It flips a
// spy the FIRST time it mounts (so a re-entrant KeyDown does not double-mount).

struct DocField {
    popup_children: crate::popup_children::PopupChildren,
    open: openapp_signals::Signal<bool>,
    mounted: Rc<Cell<bool>>,
    spy: Rc<Cell<Option<PopupDismissReason>>>,
}
impl Renderable for DocField {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for DocField {
    fn children(&self, out: &mut Vec<openapp_geo::WidgetId>) {
        self.popup_children.children(out);
    }
    fn forget_child(&mut self, id: openapp_geo::WidgetId) {
        self.popup_children.forget(id);
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.popup_children.contribution()
    }
    fn structural_placement(
        &self,
        _: openapp_geo::LayoutDirection,
        _: &openapp_style::ComputedStyle,
        own: Size,
        _: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        self.popup_children.placement(own)
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        let spy = self.spy.clone();
        self.popup_children.add(
            arena,
            openapp_widget::PopupWhen::from_popup(self.open.clone(), move || {
                let popup = Popup::new(PopupBody).dismiss_on_outside_click(true);
                let spy = spy.clone();
                popup
                    .dismissed()
                    .listen(move |reason| spy.set(Some(*reason)));
                popup
            }),
        );
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::KeyDown { .. } = event {
            if !self.mounted.get() {
                self.mounted.set(true);
                self.open.set_if_changed(true);
            }
            return EventResult::Handled;
        }
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }

    fn type_name(&self) -> &'static str {
        "DocField"
    }
}

fn fresh_runtime() -> Runtime {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(7301));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 300.0,
};

/// The band-aid-immune behavioral witness: an outside-click dismissal must
/// deliver `PopupDismissReason::OutsideClick` to the user's `on_dismiss`
/// callback (ARCHITECTURE.md §3.11:1672). The callback writes the received
/// reason into a real `Cell` spy; we assert the spy observed
/// `Some(OutsideClick)`.
fn outside_click_delivers_reason_to_callback() {
    let mut runtime = fresh_runtime();

    // The genuine downstream observable: the reason the callback learned.
    let spy: Rc<Cell<Option<PopupDismissReason>>> = Rc::new(Cell::new(None));

    let mounted = Rc::new(Cell::new(false));
    let (doc_id, doc_handle) = runtime.arena_mut().insert_dyn(Box::new(DocField {
        popup_children: Default::default(),
        open: openapp_signals::Signal::new(false),
        mounted: Rc::clone(&mounted),
        spy: Rc::clone(&spy),
    }) as Box<dyn Widget>);
    runtime.set_root(doc_id);
    runtime.layout(VIEWPORT);

    // Focus the doc field so the non-spatial KeyDown routes to it.
    runtime.focus_mut().focus(doc_handle);

    // ── MOUNT via the PRODUCTION route: a KeyDown routes to the focused doc
    //    field, whose handle calls `ctx.mount_popup(..)`; `dispatch_event`'s
    //    deferred mount-queue drain runs the `EventCtx::mount_popup` closure. ──
    let r = runtime.dispatch_event(&{
        openapp_platform::input_recipe::KeyDown {
            key: Key::Character("f".to_string()),
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build()
    });
    assert_eq!(r, EventResult::Handled, "the doc field claims the KeyDown");
    runtime.layout(VIEWPORT);
    assert!(
        mounted.get(),
        "setup: the doc field's handle mounted the popup on the KeyDown"
    );
    assert_eq!(
        runtime.popup_stack_depth(),
        1,
        "setup: exactly one popup is on the runtime overlay stack after mount"
    );

    // W4: `dismissed()` is an Event — delivered at the flush, not inside the dismissal.
    openapp_signals::SignalRuntime::flush();
    assert_eq!(
        spy.get(),
        None,
        "precondition: no reason observed before any dismissal"
    );

    // Genuine outside-click: the production mount leaves `content_bounds == None`,
    // so ANY `MouseDown` is treated as outside the popup (the outside-click arm
    // reads `bounds_opt.is_some_and(rect_contains)` → false when bounds are None).
    let outside_event = openapp_platform::input_recipe::MouseDown {
        pos: Point::new(50.0, 50.0),
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
        click_count: 1,
    }
    .build();
    let result = runtime.dispatch_event(&outside_event);
    assert_eq!(
        result,
        EventResult::Handled,
        "outside-click must be consumed by the popup dismiss arm"
    );
    assert_eq!(
        runtime.popup_stack_depth(),
        0,
        "setup: the outside-click canonical dismiss popped the popup"
    );

    // ── THE band-aid-immune downstream assertion ──────────────────────────
    // RED at HEAD: the zero-arg callback cannot receive the reason, so the
    // spy is still `None` — `None != Some(OutsideClick)`. GREEN once PU-3
    // threads the reason into the handler and the rewrite-on-green closure
    // records it.
    // W4: `dismissed()` is an Event — delivered at the flush, not inside the dismissal.
    openapp_signals::SignalRuntime::flush();
    assert_eq!(
        spy.get(),
        Some(PopupDismissReason::OutsideClick),
        "ARCHITECTURE.md §3.11:1672 — the user `on_dismiss` callback MUST \
         receive the `PopupDismissReason` describing WHY the popup dismissed. \
         An outside-click dismissal (production path: \
         EventCtx::mount_popup drain → dispatch_event outside-click \
         arm → Runtime::dismiss_topmost_popup(OutsideClick) at \
         runtime.rs:2925) must deliver `PopupDismissReason::OutsideClick` to \
         the callback. At HEAD the handler is zero-arg \
         (`Fn()`, popup.rs:496) so the reason — already computed and fed only \
         to the `popup::close` trace at runtime.rs:2933 — never reaches user \
         code; the spy observed {:?}. GREEN when PU-3 widens the handler to \
         `Fn(PopupDismissReason)` and fires `(entry.on_dismiss)(reason)`.",
        spy.get(),
    );
}

// SEAM-TEST-TAXONOMY: cell=D4 × L6; kind=behavioral-downstream-observable;
// mechanism=production outside-click dismissal (EventCtx::mount_popup drain →
// dispatch_event outside-click arm → Runtime::dismiss_topmost_popup(OutsideClick)
// at runtime.rs:2925) must deliver the PopupDismissReason into the user
// on_dismiss callback, observed via a real Cell<Option<PopupDismissReason>> spy
// (ARCH §3.11:1672).
#[test]
fn conf_pu3_on_dismiss_callback_receives_outside_click_reason() {
    on_main(outside_click_delivers_reason_to_callback);
}
