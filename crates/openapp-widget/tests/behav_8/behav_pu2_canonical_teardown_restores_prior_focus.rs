// Window-id seeds in this file are grouped MNEMONICALLY (card id + arm),
// not by digit size.
#![allow(clippy::unusual_byte_groupings)]
//! BEHAVIORAL (PU-2) — the canonical popup teardown RESTORES the prior
//! scope's focus.
//!
//! ## GREEN — landed by popup-unification PU-2 (card 03b).
//!
//! This witness was authored as an INTENTIONAL RED and flipped GREEN when
//! popup-unification-03b wired the canonical-teardown prior-focus restore. The
//! banner below is retained as the historical gap record + AP#18 revert-replay
//! contract (reverting the restore arm re-REDs it). Do NOT delete / `#[ignore]`
//! / invert it — it is a load-bearing regression guard for the §3.11 L1731
//! restore mandate.
//!
//! - **Gap it pinned (now closed):** `Runtime::dismiss_topmost_popup`
//!   (`crates/openapp-widget/src/runtime.rs:3061`) is the ONE canonical popup
//!   teardown (Esc / outside-click / the p6.3 self-managed reconcile all funnel
//!   through it). At HEAD `42b1524c4` it popped the popup-stack entry and fired
//!   `on_dismiss` but NEVER restored the focus that was live when the popup was
//!   pushed; neither the production mount route (`EventCtx::mount_popup`'s drain
//!   closure, `event.rs:266-326`) nor the canonical teardown snapshotted or
//!   restored prior focus. So a document field focused when a menu/combobox
//!   popup opened did NOT get its focus back on canonical dismiss:
//!   `FocusManager::focused()` (`focus.rs:454`) was stranded on the dismissed
//!   popup body. **03b closed this** — `push_popup` snapshots `prior_focus` onto
//!   the `PopupStackEntry` (field at `runtime.rs:1424`, captured at push time)
//!   and the teardown restores it via `self.focus.focus(prior)`
//!   (`runtime.rs:3110`) after 03a's `pop_scope`.
//! - **The §3.11 mandate:** ARCHITECTURE.md §3.11:1731 — "on dismiss the prior
//!   scope's focus is restored." The canonical teardown is the one place that
//!   mandate can be honored for EVERY dismiss path.
//! - **Why RED now:** with the doc field focused at popup-push time, focus
//!   moved into the popup body, and the popup dismissed via the canonical
//!   `dismiss_topmost_popup`, `focused()` still reads the DISMISSED popup body
//!   (proven via the `_probe_pu2_focus_scope` scratch probe: after canonical
//!   dismiss, `focused()` is the popup body, not the doc field). The doc field's
//!   focus is lost.
//! - **What greened it (PU-2 card 03b):** `prior_focus` is threaded onto the
//!   `PopupStackEntry` (`runtime.rs:1424`) at push time (the snapshot of
//!   `focus().focused()` `push_popup` takes), and `dismiss_topmost_popup`
//!   restores it (`self.focus.focus(prior)`, `runtime.rs:3110`) after 03a's
//!   `pop_scope` — so the canonical teardown returns focus to the pre-mount
//!   widget.
//! - **AP#18 revert-replay:** delete the restore arm (the
//!   `self.focus.focus(prior)` call at `runtime.rs:3110` in
//!   `dismiss_topmost_popup`) and this witness re-REDs — `focused()` stays on
//!   the dismissed popup body. The witness is GREEN ONLY with the genuine
//!   prior-focus-restore wiring in place.
//! - **Band-aid-immune:** the observable is the REAL focus `Signal` state read
//!   back through `FocusManager::focused()` (`focus.rs:454`) — NOT a return
//!   value, NOT a trace span, NOT `NextWake`. A band-aid that merely `pop_scope`s
//!   or blurs (clearing focus to `None`) without restoring the snapshotted prior
//!   id leaves `focused() != doc_field` → stays RED (the `None`-vs-doc assertion
//!   below catches a blur-only shortcut too).
//! - **DO NOT** delete / `#[ignore]` / invert this witness to make the suite
//!   pass. It is a TRACKED intentional RED that greens ONLY when the real
//!   canonical-teardown prior-focus-restore wiring lands.
//! - **Registry:** popup-unification INDEX — see
//!   `docs/build/popup-unification/INDEX.md` (BEHAVIORAL registry, row PU-2).
//!
//! ## Why this drives the PRODUCTION path (not a hook)
//!
//! The popup is mounted through the REAL production route: a focusable document
//! field whose `Widget::handle` calls `ctx.mount_popup(Popup::new(..))` on
//! a `KeyDown` (the combobox/menu "open on key" idiom). `dispatch_event`'s
//! deferred mount-queue drain (`runtime.rs:6575`) runs the `EventCtx::mount_popup`
//! closure — the exact hand-rolled drain that PU-1/PU-2 fold into the canonical
//! push. The doc field is focused BEFORE the `KeyDown` (a non-spatial event that
//! does NOT auto-focus, so focus is preserved), so `focused() == doc_field` when
//! the popup is pushed — the snapshot the fix must capture. Focus then moves into
//! the popup body, and the popup is dismissed via the canonical
//! `Runtime::dismiss_topmost_popup` (the SAME method Esc / outside-click / the
//! self-managed reconcile use). No `__p4_3_*` hook is touched.
//!
//! ## Harness
//!
//! `on_main` single-worker serializer (the thread-affinity-flake fix
//! task_7cb0d392: every body that touches the main-thread-pinned signals runtime
//! runs on the singleton worker, never a fresh cargo OS thread). Verbatim from
//! the sibling `behav_p63_self_managed_popup_dismiss_reclaims_arena.rs`.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{EventResult, Key, Modifiers, UiEvent, WindowId};
use openapp_widget::{
    EventCtx, PaintCtx, Popup, PopupDismissReason, Renderable, Runtime, Widget, WidgetHandle,
};

// ─── main-thread worker (signals runtime is main-thread-pinned) ────────────

use openapp_test_worker::on_main;

fn fresh_runtime() -> Runtime {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(0x0902_0000));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

// ─── The popup body content ────────────────────────────────────────────────

/// A minimal leaf standing in for a menu/combobox popup body.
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

// ─── The document field (the widget that owns focus before the popup) ──────

/// A focusable document field that, on a `KeyDown`, mounts a popup via the
/// production `EventCtx::mount_popup` queue — the combobox/menu "open on key"
/// idiom. It flips a spy the FIRST time it mounts (so a re-entrant KeyDown does
/// not double-mount). The field is `is_focusable()` so a programmatic
/// `focus()` on it is meaningful.
struct DocField {
    popup_children: crate::popup_children::PopupChildren,
    open: openapp_signals::Signal<bool>,
    mounted: Rc<Cell<bool>>,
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
        self.popup_children.add(
            arena,
            openapp_widget::PopupWhen::from_popup(self.open.clone(), || {
                Popup::new(PopupBody)
                    .dismiss_on_escape(true)
                    .dismiss_on_outside_click(true)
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

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 100.0,
};

// ═══════════════════════════════════════════════════════════════════════════
// PU-2 — canonical teardown restores the prior scope's focus.
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn canonical_dismiss_restores_focus_to_the_prior_document_field() {
    on_main(|| {
        let mut runtime = fresh_runtime();

        // The document field — focused BEFORE the popup opens (prior_focus=doc).
        let mounted = Rc::new(Cell::new(false));
        let (doc_id, doc_handle) = runtime.arena_mut().insert_dyn(Box::new(DocField {
            popup_children: Default::default(),
            open: openapp_signals::Signal::new(false),
            mounted: Rc::clone(&mounted),
        }) as Box<dyn Widget>);
        runtime.set_root(doc_id);
        runtime.layout(VIEWPORT);

        // ── Focus the doc field. This is the "prior scope's focus" the §3.11
        //    mandate says must be restored on dismiss. ────────────────────────
        runtime.focus_mut().focus(doc_handle);
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(doc_id),
            "PU-2 setup: the document field must be focused before the popup opens \
             (this is the prior focus the canonical teardown must restore)"
        );

        // ── OPEN: a KeyDown routes to the focused doc field, whose handle calls
        //    ctx.mount_popup(..). dispatch_event's deferred mount-queue drain runs
        //    the production EventCtx::mount_popup closure — the popup lands on the
        //    arena + popup stack. A KeyDown is non-spatial and does NOT auto-focus,
        //    so the doc field STILL has focus when the popup is pushed: the
        //    snapshot the fix captures is `doc`. ─────────────────────────────────
        let r = runtime.dispatch_event(&{
            // A non-spatial, non-Left-Mouse event: it resolves to the FOCUSED widget
            // and does NOT trigger the click-to-focus auto-fallback, so the doc field
            // keeps focus through the dispatch → the popup-push snapshot reads the doc.
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        assert_eq!(r, EventResult::Handled, "the doc field claims the KeyDown");
        // The doc field kept focus across the KeyDown (non-spatial ⇒ no
        // click-to-focus): so prior_focus at push time was the doc field.
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(doc_id),
            "PU-2 setup: the doc field must STILL be focused after the opening key, before its receiving mount frame (the KeyDown does not steal focus) — this is what makes \
             prior_focus == doc at push time"
        );

        runtime.layout(VIEWPORT);
        assert!(
            mounted.get(),
            "PU-2 setup: the doc field's handle mounted the popup on the KeyDown"
        );
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "PU-2 setup: exactly one popup is on the runtime overlay stack after mount"
        );

        let popup_body_id: WidgetId = runtime
            .popup_stack_topmost_id()
            .expect("PU-2 setup: the topmost popup id is present after mount")
            .widget_id();
        assert_ne!(
            popup_body_id, doc_id,
            "PU-2 setup: the popup body is a distinct widget from the doc field"
        );

        // ── Focus moves INTO the popup body (a menu-row / combobox-row taking
        //    focus once the overlay is up). Now `focused()` is the popup body. ──
        runtime
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(popup_body_id));
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(popup_body_id),
            "PU-2 setup: focus is now inside the popup body (the row that took focus)"
        );

        // ── DISMISS via the ONE canonical teardown (the SAME method Esc /
        //    outside-click / the self-managed reconcile funnel through). ────────
        let dismissed = runtime.dismiss_topmost_popup(PopupDismissReason::Escape);
        assert!(dismissed, "PU-2 setup: the topmost popup was dismissed");
        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "PU-2 setup: the popup stack is empty after the canonical dismiss"
        );

        // ── BAND-AID-IMMUNE ASSERTION: the §3.11:1731 mandate — on dismiss the
        //    prior scope's focus is restored. `focused()` must return to the
        //    document field. RED today: it is stranded on the dismissed popup
        //    body (the canonical teardown never restores prior focus). A blur-only
        //    shortcut (focus == None) also fails this equality. ──────────────────
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(doc_id),
            "PU-2 (§3.11:1731): after the canonical `dismiss_topmost_popup`, focus \
             MUST be restored to the prior document field (WidgetId {doc_id:?}). It \
             is instead {:?} — the canonical teardown popped the popup but never \
             restored the prior scope's focus (it is stranded on the dismissed \
             popup body, or blurred to None). GREEN only when `prior_focus` is \
             snapshotted onto the PopupStackEntry at push time and restored via \
             `self.focus.focus(prior)` in `dismiss_topmost_popup`.",
            runtime.focus().focused().map(|h| h.id()),
        );
    });
}
