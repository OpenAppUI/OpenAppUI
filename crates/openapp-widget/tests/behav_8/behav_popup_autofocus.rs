//! BEHAVIORAL witness — `Popup::autofocus()` places initial focus on the
//! popup content's first focusable descendant at mount time.
//!
//! For a keyboard-first modal (a dialog with a text field, an arrow-navigable
//! grid) opened from a command, the first keystroke should land INSIDE the
//! popup's trapping scope rather than nowhere. These pin:
//!   1. `.autofocus()` + `push_popup` focuses the content's first focusable.
//!   2. Default (no `.autofocus()`) leaves focus unset — opt-in only.
//!   3. `.autofocus()` is a harmless no-op when the content has no focusable
//!      descendant (a pointer-only picker) — no panic, focus stays unset.
//!   4. `popup_when(..).autofocus()` forwards the opt-in through the
//!      command-driven mount.
//!
//! AP#18 revert-replay: deleting the `(6b) autofocus` arm in
//! `Runtime::push_popup` re-REDs obs 1 + obs 4 (`focused()` stays `None`).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::{popup_when, PaintCtx, Popup, Renderable, Runtime, Widget};

// ─── main-thread worker ────────────────────────────────────────────────────

use openapp_test_worker::on_main;

fn fresh_runtime() -> Runtime {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(0xAF0_0000));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

const SIZE: Size = Size {
    width: 300.0,
    height: 200.0,
};

// ─── leaves + container ────────────────────────────────────────────────────

struct EmptyLeaf;
impl Renderable for EmptyLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for EmptyLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "EmptyLeaf"
    }
}

struct FocusableLeaf;
impl Renderable for FocusableLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FocusableLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    // The receiving RootLayout consumes this declaration, not Renderable::layout.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 80.0,
            height: 30.0,
        }))
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn type_name(&self) -> &'static str {
        "FocusableLeaf"
    }
}

struct Container {
    inline: Option<Vec<Box<dyn Widget>>>,
    ids: Vec<WidgetId>,
}
impl Renderable for Container {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Container {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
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

/// Runtime rooted on a trivial leaf, with no layout run (push_popup does not
/// require one).
fn runtime_with_root() -> Runtime {
    let mut runtime = fresh_runtime();
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(EmptyLeaf) as Box<dyn Widget>);
    runtime.set_root(root_id);
    runtime
}

/// The popup's content child id (the first arena child of the popup widget).
fn popup_content_id(runtime: &Runtime, popup_widget_id: WidgetId) -> WidgetId {
    let mut kids = Vec::new();
    runtime
        .arena()
        .get(popup_widget_id)
        .expect("popup widget resident")
        .children(&mut kids);
    assert!(!kids.is_empty(), "popup widget must have a content child");
    kids[0]
}

// ───────────────────────────────────────────────────────────────────────────
// Obs 1 — autofocus focuses the content's first focusable.
// ───────────────────────────────────────────────────────────────────────────

#[test]
fn autofocus_focuses_first_focusable_content() {
    on_main(|| {
        let mut runtime = runtime_with_root();
        assert!(
            runtime.focus().focused().is_none(),
            "precondition: no focus"
        );

        let popup = Popup::new(FocusableLeaf).autofocus();
        let id = runtime.push_popup(popup, openapp_widget::OverlayOrigin::Window);
        let content = popup_content_id(&runtime, id.widget_id());

        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(content),
            "autofocus must place initial focus on the popup content's first \
             focusable descendant at mount time"
        );
    });
}

// ───────────────────────────────────────────────────────────────────────────
// Obs 2 — default (no autofocus) leaves focus unset (opt-in only).
// ───────────────────────────────────────────────────────────────────────────

#[test]
fn default_no_autofocus_leaves_content_unfocused() {
    on_main(|| {
        let mut runtime = runtime_with_root();
        let popup = Popup::new(FocusableLeaf); // NO .autofocus()
        let _id = runtime.push_popup(popup, openapp_widget::OverlayOrigin::Window);
        assert!(
            runtime.focus().focused().is_none(),
            "without .autofocus() the mount must NOT move focus into the popup \
             (byte-identical to pre-autofocus behavior)"
        );
    });
}

// ───────────────────────────────────────────────────────────────────────────
// Obs 3 — autofocus is a harmless no-op when the content has no focusable.
// ───────────────────────────────────────────────────────────────────────────

#[test]
fn autofocus_noop_when_content_has_no_focusable() {
    on_main(|| {
        let mut runtime = runtime_with_root();
        let popup = Popup::new(EmptyLeaf).autofocus(); // pointer-only content
        let _id = runtime.push_popup(popup, openapp_widget::OverlayOrigin::Window);
        assert!(
            runtime.focus().focused().is_none(),
            "autofocus on non-focusable content is a no-op — no panic, focus unset"
        );
    });
}

// ───────────────────────────────────────────────────────────────────────────
// Obs 4 — popup_when(..).autofocus() forwards the opt-in through the mount.
// ───────────────────────────────────────────────────────────────────────────

#[test]
fn popup_when_autofocus_passthrough() {
    on_main(|| {
        let mut runtime = fresh_runtime();
        let open = Signal::new(false);
        let container = Container {
            inline: Some(vec![Box::new(
                popup_when(open.clone(), || FocusableLeaf).autofocus(),
            )]),
            ids: Vec::new(),
        };
        let (root_id, _) = runtime.arena_mut().insert_dyn(Box::new(container));
        runtime.set_root(root_id);
        runtime.layout(SIZE);

        open.set(true);
        SignalRuntime::flush();
        runtime.layout(SIZE);

        let popup_widget = runtime
            .popup_stack_topmost_id()
            .expect("popup mounted")
            .widget_id();
        let content = popup_content_id(&runtime, popup_widget);
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(content),
            "popup_when(..).autofocus() must focus the content's first focusable \
             through the command-driven mount"
        );
    });
}

#[test]
fn modal_popup_explicit_return_target_overrides_the_previous_control() {
    on_main(|| {
        let mut runtime = runtime_with_root();
        let (previous, _) = runtime
            .arena_mut()
            .insert_dyn(Box::new(FocusableLeaf) as Box<dyn Widget>);
        let (target, _) = runtime
            .arena_mut()
            .insert_dyn(Box::new(FocusableLeaf) as Box<dyn Widget>);
        runtime
            .focus_mut()
            .focus(openapp_widget::WidgetHandle::<dyn Widget>::from_id(
                previous,
            ));
        let popup = Popup::new(EmptyLeaf)
            .restore_focus_to(openapp_widget::WidgetHandle::<dyn Widget>::from_id(target));
        let id = runtime.push_popup(popup, openapp_widget::OverlayOrigin::Window);
        assert!(runtime.dismiss_popup(id, openapp_widget::PopupDismissReason::Escape));
        assert_eq!(runtime.focus().focused().map(|h| h.id()), Some(target));
    });
}
#[test]
fn accessory_popup_does_not_apply_a_focus_return_override() {
    on_main(|| {
        let mut runtime = runtime_with_root();
        let (previous, _) = runtime
            .arena_mut()
            .insert_dyn(Box::new(FocusableLeaf) as Box<dyn Widget>);
        let (target, _) = runtime
            .arena_mut()
            .insert_dyn(Box::new(FocusableLeaf) as Box<dyn Widget>);
        runtime
            .focus_mut()
            .focus(openapp_widget::WidgetHandle::<dyn Widget>::from_id(
                previous,
            ));
        let popup = Popup::new(EmptyLeaf)
            .focus_role(openapp_widget::PopupFocus::Accessory)
            .restore_focus_to(openapp_widget::WidgetHandle::<dyn Widget>::from_id(target));
        let id = runtime.push_popup(popup, openapp_widget::OverlayOrigin::Window);
        assert!(runtime.dismiss_popup(id, openapp_widget::PopupDismissReason::Escape));
        assert_eq!(runtime.focus().focused().map(|h| h.id()), Some(previous));
    });
}
