//! WITNESS BATTERY — **arena-severance blast radius of `FontPicker`**
//! (architectural_debt.md Entry 1, the `Dialog`/`SceneView` severer class).
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  THE SEVERER + ITS SPECIALIZED PAYLOAD
//! ════════════════════════════════════════════════════════════════════════════
//!
//! `FontPicker` (`crates/openapp-widgets/src/font_picker.rs`) holds a FIXED
//! inner `Combobox<String>` BY VALUE and renders it via the inline-paint
//! shortcut — `self.combobox.paint(ctx, bounds)` at `font_picker.rs:172`,
//! `self.combobox.layout(..)` at `font_picker.rs:164`, `self.combobox.handle(..)`
//! at `font_picker.rs:182`. Its `children()` is a no-op (`font_picker.rs:209`)
//! and it never overrides `register_children` (the leaf default no-op). So the
//! inner combobox is NEVER handed to `WidgetArena::insert_dyn` — it never enters
//! the arena, exactly the `Dialog` severance, reached through a SPECIALIZED
//! payload (a fixed self-managing combobox) rather than arbitrary `C: Widget`.
//!
//! Unlike `Dialog`, `FontPicker` has NO user-content-injection point: you cannot
//! make its body a `dynamic` / `text_field` / `Tree`. So the recipe hooks
//! that require injecting a specific capability-bearing child are characterized
//! against WHAT FontPicker's payload actually is — a `Combobox` that itself
//! carries NO arena-keyed capability (verified from source: no `register_children`,
//! no `register_text_model`, no `Findable` impl, no `register_drop_targets`, no
//! `widget_id_sink`). The findings:
//!
//!   * RENDER (HOOK 1)          — GREEN. The trigger label paragraph is drawn
//!                                (since card `w3-33` by the combobox's own
//!                                trigger `TextField`, which needs the text-model
//!                                registry every app installs), so severance is
//!                                SPECIFIC, not total.
//!   * ARENA-REACHABILITY (H2)  — **RED (the severance).** The inner combobox is
//!                                unreachable in the live arena; a bare combobox
//!                                mounted directly IS reachable.
//!   * REACTIVE-SWAP (HOOK 3)   — N/A-by-shape → characterized GREEN. FontPicker
//!                                owns no `dynamic`/`for_each` node; its reactive
//!                                path is the combobox's self-managing PaintOnly
//!                                signal subscription, which SURVIVES severance
//!                                because paint is delegated inline under
//!                                FontPicker's OWN (registered, root) id — the
//!                                subscription attaches to a real arena id.
//!   * SELF-REPAINT (HOOK 4)    — N/A-by-shape → characterized GREEN. Neither
//!                                FontPicker nor its combobox declares a
//!                                `widget_id_sink`, so the own_id self-repaint
//!                                hook is structurally ABSENT (nothing to sever);
//!                                the analogous reactivity is HOOK 3.
//!   * TEXT-MODEL (HOOK 5)      — APPLICABLE since card `w3-33` → GREEN. The
//!                                payload `Combobox`'s trigger IS a `TextField`,
//!                                so it registers one text model; FontPicker's
//!                                payload registers it too, and the field is
//!                                reachable from the FontPicker root — not
//!                                severed.
//!   * FINDABLE (HOOK 6)        — N/A-by-shape → characterized GREEN. `Combobox`
//!                                has no `Findable` impl; it is not findable even
//!                                as a bare root (positive control: a real
//!                                `text_field` IS findable).
//!   * DROP-TARGET (HOOK 7)     — N/A-by-shape → characterized GREEN. `Combobox`
//!                                registers no drop target (positive control: a
//!                                real `DropTarget<DragPayload>` leaf DOES).
//!
//! Net blast radius: FontPicker's ONE concrete severance is arena-unreachability
//! of its payload (HOOK 2, RED). Everything else either survives (render,
//! self-managing signal reactivity) or is a hook the payload never carried.
//!
//! Each subject is paired with a NON-VACUITY CONTROL mounting the SAME payload
//! (a bare `Combobox`) — or, for the N/A capability hooks, a positive control on
//! a real capability-bearing widget — so a RED is attributable to the wrapper,
//! not harness misuse. Verdicts are read off the LIVE arena / real dirty-channel
//! (band-aid-immune). DO NOT `#[ignore]`, weaken, or fix the HOOK-2 RED — it is
//! the acceptance gate for migrating the FontPicker payload into the arena.

#![forbid(unsafe_code)]

use openapp_widget::WidgetInternals;
use std::any::Any;
use std::cell::Cell;
use std::num::NonZeroU64;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Once;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::{FieldTag, Signal, SignalRuntime};
use openapp_text::EditHistory;
use openapp_widget::{
    EventCtx, EventResult, LayoutStyle, PaintCtx, Renderable, Runtime, Sizable, UiEvent, Widget,
    WidgetArena,
};
use openapp_widgets::{font_picker, text_field, Combobox, DragPayload, TextField};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, MockPainter};

// ── Helpers ─────────────────────────────────────────────────────────────────

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(n).unwrap())
}
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// A bare `Combobox<String>` (the SAME payload type FontPicker wraps) seeded
/// with `text` so its closed trigger paints a label paragraph.
fn bare_combobox(text: &str) -> Combobox<String> {
    Combobox::new(Signal::new(text.to_string()))
}

// ── A minimal concrete `DropTarget<DragPayload>` leaf (positive control for
//    HOOK 7). `impl DropTarget<T>` must be on a concrete type — here the erased
//    registration is inlined directly in `register_drop_targets` (the canonical
//    body per `widget.rs:706-763`), so no `impl DropTarget` block is needed. ──

/// The erased drop-target closure shapes `register_drop_target_erased` takes.
type CanAccept = Rc<dyn Fn(&dyn Any, openapp_geo::space::Point<openapp_geo::space::Local>) -> bool>;
type OnEnter = Rc<dyn Fn(&dyn Any)>;

struct DropProbe {
    sizing: LayoutStyle,
    dropped: Rc<Cell<bool>>,
}

impl Renderable for DropProbe {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Sizable for DropProbe {
    fn sizing(&self) -> &LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut LayoutStyle {
        &mut self.sizing
    }
}

impl Widget for DropProbe {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 10.0,
            height: 10.0,
        }))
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
    fn type_name(&self) -> &'static str {
        "DropProbe"
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        let flag = self.dropped.clone();
        let handler: Rc<dyn Fn(DragPayload, openapp_geo::space::Point<openapp_geo::space::Local>)> =
            Rc::new(move |_p, _pos| flag.set(true));
        let can_accept: CanAccept = Rc::new(|_a, _pos| true);
        let on_enter: OnEnter = Rc::new(|_a| {});
        let on_leave: Rc<dyn Fn()> = Rc::new(|| {});
        mount.drop_target({
            let handler = handler;
            let accept = can_accept;
            let enter = on_enter;
            let leave = on_leave;
            openapp_widget::DropDecl::new(move |value: DragPayload, pos| handler(value, pos))
                .resolve(move |value, pos| {
                    accept(value as &dyn std::any::Any, pos)
                        .then_some(openapp_widget::DropPlacement::Accept)
                })
                .enter_probe_for_test(move |value| enter(value as &dyn std::any::Any))
                .leave_probe_for_test(move || leave())
        });
    }
}

// ── A leaf that DOES declare a `widget_id_sink` (positive control for the HOOK-4
//    self-repaint / own_id N/A pin). The arena writes the canonical id into the
//    shared cell at insert (`arena.rs:1519-1520`). ─────────────────────────────

struct RepaintProbe {
    sizing: LayoutStyle,
    own_id: openapp_widget::IdPublication,
}

impl Renderable for RepaintProbe {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Sizable for RepaintProbe {
    fn sizing(&self) -> &LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut LayoutStyle {
        &mut self.sizing
    }
}

impl Widget for RepaintProbe {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 10.0,
            height: 10.0,
        }))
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
    fn type_name(&self) -> &'static str {
        "RepaintProbe"
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.publish_id(&self.own_id);
    }
}

// ════════════════════════════════════════════════════════════════════════════
//  HOOK 1 — RENDER (baseline)                                     expected GREEN
// ════════════════════════════════════════════════════════════════════════════

/// EXPECTED GREEN (works) — proves severance is SPECIFIC, not total: FontPicker's
/// inline `combobox.paint` (font_picker.rs:172) still draws the trigger's family
/// label paragraph even though the combobox is not in the arena.
#[test]
fn font_picker_leaf_trigger_renders() {
    let (paragraphs, calls) = on_main(|| {
        // Card `w3-33` — the trigger label is the trigger's `TextField`, which
        // lives only with a text-model registry (every app installs one).
        install_defaults();
        let mut runtime = Runtime::new(wid(9401));
        let fp = font_picker(Signal::new("Menlo".to_string()));
        let (id, _h) = runtime.insert_dyn_scoped(Box::new(fp));
        runtime.set_root(id);
        runtime.layout(Size {
            width: 800.0,
            height: 600.0,
        });
        let mut painter = MockPainter::new();
        runtime.paint(&mut painter);
        (painter.paragraph_calls().count(), painter.call_count())
    });

    assert!(
        paragraphs >= 1,
        "FontPicker must paint its combobox trigger label (the trigger's own \
         TextField, card w3-33). Got {paragraphs} paragraph calls out of {calls} \
         total."
    );
}

/// NON-VACUITY CONTROL — the SAME payload (a bare `Combobox`) mounted directly as
/// root also renders its trigger paragraph. EXPECTED GREEN (harness sanity).
#[test]
fn font_picker_control_bare_combobox_renders() {
    let paragraphs = on_main(|| {
        install_defaults();
        let mut runtime = Runtime::new(wid(9402));
        let cb = bare_combobox("Menlo");
        let (id, _h) = runtime.insert_dyn_scoped(Box::new(cb));
        runtime.set_root(id);
        runtime.layout(Size {
            width: 800.0,
            height: 600.0,
        });
        let mut painter = MockPainter::new();
        runtime.paint(&mut painter);
        painter.paragraph_calls().count()
    });

    assert!(
        paragraphs >= 1,
        "control: a bare Combobox mounted as root must paint its trigger label \
         (harness sanity for the render assertion above)"
    );
}

// ════════════════════════════════════════════════════════════════════════════
//  HOOK 2 — ARENA-REACHABILITY                                      expected RED
// ════════════════════════════════════════════════════════════════════════════

/// SUBJECT — EXPECTED RED (severance). Asserts the DESIRED behavior: FontPicker's
/// inner combobox is a live arena node reachable from root via `children()`. It
/// is NOT: FontPicker's `register_children` is the no-op default and `children()`
/// is empty (font_picker.rs:209), so the combobox is never inserted. This RED
/// flips GREEN once the payload is arena-migrated. DO NOT weaken / `#[ignore]`.
#[test]
fn font_picker_inner_combobox_registers_in_arena() {
    let reachable = on_main(|| {
        let mut runtime = Runtime::new(wid(9403));
        let fp = font_picker(Signal::new("Menlo".to_string()));
        let (id, _h) = runtime.insert_dyn_scoped(Box::new(fp));
        runtime.set_root(id);
        runtime.layout(Size {
            width: 800.0,
            height: 600.0,
        });
        // The `Ref` guard is a tail-expression temporary; since edition 2024 it
        // drops before the closure locals (the p7-3-01b `let` binding that used
        // to force that order is no longer needed).
        {
            // mounted: observe constructor registration before layout or teardown.
            runtime
                .find(
                    openapp_platform::query::Query::type_name("Combobox")
                        .in_subtree(id)
                        .mounted(),
                )
                .first()
                .copied()
        }
        .is_some()
    });

    assert!(
        reachable,
        "SEVERANCE BUG: FontPicker's inner Combobox is not reachable in the live \
         arena. FontPicker holds it inline by value, `children()` is a no-op \
         (font_picker.rs:209) and it never registers the combobox, so \
         `insert_dyn` never runs — the combobox node has no WidgetId and is \
         invisible to the arena walk (and thus to devtools / a11y descendant \
         walks / any arena-keyed hook). FIX: register the payload into the arena \
         (drain it in `register_children` + a Taffy contribution + stop \
         inline-painting it)."
    );
}

/// NON-VACUITY CONTROL — the SAME payload (a bare `Combobox`) mounted directly as
/// root IS reachable in the arena. EXPECTED GREEN, proving the walk + type_name +
/// harness work, so the subject RED is attributable to the FontPicker severance.
#[test]
fn font_picker_control_bare_combobox_registers_in_arena() {
    let reachable = on_main(|| {
        let mut runtime = Runtime::new(wid(9404));
        let cb = bare_combobox("Menlo");
        let (id, _h) = runtime.insert_dyn_scoped(Box::new(cb));
        runtime.set_root(id);
        runtime.layout(Size {
            width: 800.0,
            height: 600.0,
        });
        // The `Ref` guard is a tail-expression temporary; since edition 2024 it
        // drops before the closure locals (the p7-3-01b `let` binding that used
        // to force that order is no longer needed).
        {
            // mounted: observe constructor registration before layout or teardown.
            runtime
                .find(
                    openapp_platform::query::Query::type_name("Combobox")
                        .in_subtree(id)
                        .mounted(),
                )
                .first()
                .copied()
        }
        .is_some()
    });

    assert!(
        reachable,
        "control: a bare Combobox mounted as root must be reachable in the live \
         arena (harness sanity for the reachability RED above)"
    );
}

// ════════════════════════════════════════════════════════════════════════════
//  HOOK 3 — REACTIVE-SWAP (N/A by shape → self-managing analog)   expected GREEN
// ════════════════════════════════════════════════════════════════════════════

/// SUBJECT — EXPECTED GREEN (works despite severance). The classic reactive-swap
/// hook (`dynamic`/`for_each` minting a subtree + trigger in `register_children`)
/// is N/A: FontPicker holds a fixed self-managing combobox and injects no
/// reactive node. Its reactive path is the selection `Signal` bound two-way to
/// the combobox's trigger `TextField` (card `w3-33`: `text_field_bound`): an
/// external write reaches the field's model at the flush and marks the FIELD
/// paint-dirty.
/// This SURVIVES severance: paint is delegated inline under FontPicker's OWN
/// registered (root) id, so the subscription attaches to a real arena id and an
/// external `selected.set(..)` marks THAT id paint-dirty. Characterizes why
/// FontPicker has no reactive-swap severance bug (contrast the `Dialog` case).
#[test]
fn font_picker_selection_signal_marks_repaint() {
    let (field_id, marked) = on_main(|| {
        install_defaults();
        let mut runtime = Runtime::new(wid(9405));
        let selected = Signal::new("Menlo".to_string());
        let fp = font_picker(selected.clone());
        let (id, _h) = runtime.insert_dyn_scoped(Box::new(fp));
        runtime.set_root(id);
        runtime.layout(Size {
            width: 800.0,
            height: 600.0,
        });
        // Paint once to establish the PaintOnly subscription under `id`.
        {
            let mut painter = MockPainter::new();
            runtime.paint(&mut painter);
        }
        // Drain any startup dirt so the observation is attributable to the set.
        let _ = SignalRuntime::take_pending_widget_dirty();
        // p7-3-15 RECONCILE (HOOK-3 mark-id root → combobox): POST-migration the
        // inner combobox is registered through FontPicker's `register_children`
        // drain and painted by the runtime walk under its OWN arena id, so its
        // subscribing `self.text.get()` read attaches the PaintOnly subscription
        // to the COMBOBOX id, NOT the FontPicker root. Resolve the now-reachable
        // combobox id via the live arena walk (the same `find_named` HOOK-2 uses;
        // the `Ref` temp drops at the statement's semicolon).
        let combobox_id = {
            // mounted: observe constructor registration before layout or teardown.
            runtime
                .find(
                    openapp_platform::query::Query::type_name("Combobox")
                        .in_subtree(id)
                        .mounted(),
                )
                .first()
                .copied()
        }
        .expect("post-migration the inner combobox is arena-reachable (HOOK 2)");
        // w3-33 — the text is painted by the combobox's trigger field.
        let field_id = {
            // mounted: observe constructor registration before layout or teardown.
            runtime
                .find(
                    openapp_platform::query::Query::type_name("TextField")
                        .in_subtree(combobox_id)
                        .mounted(),
                )
                .first()
                .copied()
        }
        .expect("the combobox's trigger field is reachable under it (w3-33)");
        // External selection change (the shared SignalCell), delivered to the
        // field's bound model at the flush.
        // Shaped baseline measurement reads this text revision; LayoutAffecting
        // includes repaint and keeps the same field identity.
        selected.set("Arial".to_string());
        SignalRuntime::flush();
        let dirty = SignalRuntime::take_pending_widget_dirty();
        let marked = dirty
            .iter()
            .any(|(w, t)| *w == field_id && *t == FieldTag::LayoutAffecting);
        (field_id, marked)
    });

    assert!(
        marked,
        "FontPicker's self-managing selection reactivity must survive the arena \
         migration: an external `selected.set(..)` must mark the inner combobox's \
         trigger field (id {field_id:?}) paint-dirty (PaintOnly) — the selection is \
         bound two-way to that field (card w3-33), which paints the text. (Classic \
         arena reactive-swap is N/A here — FontPicker owns no `dynamic`/`for_each` \
         node.)"
    );
}

/// NON-VACUITY CONTROL — the SAME payload (a bare `Combobox`) mounted directly as
/// root marks ITS id paint-dirty on a selection change. EXPECTED GREEN (proves
/// the signal-subscription harness works).
#[test]
fn font_picker_control_bare_combobox_selection_marks_repaint() {
    let marked = on_main(|| {
        install_defaults();
        let mut runtime = Runtime::new(wid(9406));
        let selected = Signal::new("Menlo".to_string());
        let cb: Combobox<String> = Combobox::new(selected.clone());
        let (id, _h) = runtime.insert_dyn_scoped(Box::new(cb));
        runtime.set_root(id);
        runtime.layout(Size {
            width: 800.0,
            height: 600.0,
        });
        {
            let mut painter = MockPainter::new();
            runtime.paint(&mut painter);
        }
        let _ = SignalRuntime::take_pending_widget_dirty();
        let field = {
            // mounted: observe constructor registration before layout or teardown.
            runtime
                .find(
                    openapp_platform::query::Query::type_name("TextField")
                        .in_subtree(id)
                        .mounted(),
                )
                .first()
                .copied()
        }
        .expect("a bare Combobox's trigger field is reachable under it (w3-33)");
        // Shaped baseline measurement reads this text revision; LayoutAffecting
        // includes repaint and keeps the same field identity.
        selected.set("Arial".to_string());
        SignalRuntime::flush();
        let dirty = SignalRuntime::take_pending_widget_dirty();
        dirty
            .iter()
            .any(|(w, t)| *w == field && *t == FieldTag::LayoutAffecting)
    });

    assert!(
        marked,
        "control: a bare Combobox mounted as root must mark its trigger field \
         paint-dirty on a selection change (harness sanity for the reactivity \
         assertion above)"
    );
}

// ════════════════════════════════════════════════════════════════════════════
//  HOOK 4 — SELF-REPAINT (N/A by shape → own_id hook absent)      expected GREEN
// ════════════════════════════════════════════════════════════════════════════

/// EXPECTED GREEN (characterization — RECONCILED at the 2026-07-11 equalize
/// merge). The own_id self-repaint hook (`widget_id_sink` → `own_id` bound at
/// `arena.rs:1514-1522`, the SceneView mechanism) is STRUCTURALLY ABSENT from
/// the WRAPPER: FontPicker overrides no `widget_id_sink` (the `None` default,
/// `widget.rs:664`), so there is no wrapper-level own_id binding to sever.
///
/// The inner Combobox writes its target signal at mount; the live popup
/// must anchor to the drained Combobox's own ring-bearing box.
#[test]
fn font_picker_self_repaint_own_id_hook_absent() {
    let (fp_sink_none, cb_anchor_bound, cb_id) = on_main(|| {
        install_defaults();
        // Anchor ownership is independent of the host font enumeration.
        let fp = font_picker(Signal::new("Menlo".to_string()))
            .families(vec!["Menlo".to_string(), "Arial".to_string()]);
        // The outer picker has no outside identity reader; its mounted
        // Combobox owns the anchor.
        let source = syn::parse_file(include_str!("../../src/font_picker.rs")).unwrap();
        let fp_sink_none = source
            .items
            .iter()
            .filter_map(|item| match item {
                syn::Item::Struct(widget) if widget.ident == "FontPicker" => Some(widget),
                _ => None,
            })
            .all(|widget| {
                widget.fields.iter().all(|field| {
                    !matches!(&field.ty,
            syn::Type::Path(path) if path.path.segments.last().unwrap().ident == "IdPublication")
                })
            });
        let mut runtime = Runtime::new(wid(9410));
        let (fp_id, _h) = runtime.insert_dyn_scoped(Box::new(fp));
        runtime.set_root(fp_id);
        let cb_id = runtime
            .find(
                openapp_platform::query::Query::type_name("Combobox")
                    .in_subtree(fp_id)
                    .mounted(),
            )
            .first()
            .copied();
        let viewport = Size {
            width: 800.0,
            height: 600.0,
        };
        let mut painter = MockPainter::new();
        runtime.tick(&[], viewport, &mut painter);
        // A raw number is not a published target. Refusal must leave the
        // adapter queue empty before the real Combobox request below.
        let absent = openapp_geo::WidgetId::from_raw(std::num::NonZeroU64::new(u64::MAX).unwrap());
        assert!(!runtime.ax_enqueue_action(
            openapp_platform::AxTarget::Widget(absent),
            openapp_platform::AxGesture::Press
        ));
        assert!(
            !runtime.has_pending_ax_actions(),
            "an unpublished target cannot enqueue an action"
        );
        // Open through the production AX router and inspect the actual
        // mounted popup's resolved target.
        assert!(runtime.ax_enqueue_action(
            openapp_platform::AxTarget::Widget(cb_id.expect("drained Combobox")),
            openapp_platform::AxGesture::Press,
        ));
        for _ in 0..3 {
            runtime.tick(&[], viewport, &mut painter);
        }
        let cb_anchor_bound = runtime.popup_stack_topmost_id().and_then(|popup| {
            runtime
                .arena()
                .get(popup.widget_id())
                .map(|widget| widget.popup_anchor_target_for_overlay_paint())
        });
        (fp_sink_none, cb_anchor_bound, cb_id)
    });
    assert!(
        fp_sink_none,
        "FontPicker has no wrapper-level widget_id_sink to sever"
    );
    assert_eq!(
        cb_anchor_bound,
        Some(cb_id),
        "the live list popup must anchor to the drained Combobox's own box"
    );
    assert!(
        cb_id.is_some(),
        "the drained Combobox must be arena-reachable"
    );
}

/// NON-VACUITY CONTROL for HOOK 4 — EXPECTED GREEN. A `RepaintProbe` that DOES
/// declare a `widget_id_sink`, mounted directly, has its `own_id` bound to its
/// arena id at insert (`arena.rs:1519-1520`). This proves the own_id binding path
/// is LIVE, so the absent-sink assertions above are a genuine by-shape capability
/// gap (FontPicker + its Combobox simply never opt into own_id self-repaint), not
/// a dead binder that would report `None` for every widget.
#[test]
fn font_picker_control_repaint_probe_binds_own_id() {
    let (bound, probe_id) = on_main(|| {
        let sink = openapp_widget::IdPublication::new();
        let probe = RepaintProbe {
            sizing: LayoutStyle::default(),
            own_id: sink.clone(),
        };
        let mut runtime = Runtime::new(wid(9409));
        let (id, _h) = runtime.insert_dyn_scoped(Box::new(probe));
        runtime.set_root(id);
        runtime.layout(Size {
            width: 800.0,
            height: 600.0,
        });
        (sink.read_only().peek(), id)
    });

    assert_eq!(
        bound,
        Some(probe_id),
        "control: a widget that DOES declare a `widget_id_sink` must bind its \
         own_id to its arena id at insert (arena.rs:1519-1520) — proving the \
         binding path FontPicker's stack never uses is live, so its `None` sinks \
         above are a real capability absence"
    );
}

// ════════════════════════════════════════════════════════════════════════════
//  HOOK 5 — TEXT-MODEL (N/A by shape → payload is not a text field) exp. GREEN
// ════════════════════════════════════════════════════════════════════════════

/// EXPECTED GREEN. The text-model hook (`register_text_model` growing the
/// window's `TextModelRegistry`, `arena.rs:1465`) APPLIES since card `w3-33`:
/// the payload `Combobox`'s trigger IS a `TextField`, so a bare Combobox
/// registers exactly one text model, and FontPicker's payload registers its
/// one too — through the wrapper's `register_children` drain, with the field
/// reachable from the FontPicker root, so the model is not severed. The
/// POSITIVE CONTROL (a real `text_field`) proves the harness + hook + factory
/// are live.
#[test]
fn font_picker_text_model_reaches_the_payloads_field() {
    let (base, after_field, after_combobox, after_font_picker, field_reachable) = on_main(|| {
        install_defaults();
        let mut runtime = Runtime::new(wid(9407));
        let base = runtime.arena().text_registry().count();

        // Positive control: a real text_field registers a text-model.
        let tf: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(EditHistory::new(
            openapp_text::GapBuffer::from("hi".to_string()),
        ))
        .build();
        let (_tf_id, _h1) = runtime.insert_dyn_scoped(Box::new(tf));
        let after_field = runtime.arena().text_registry().count();

        // w3-33 — a bare Combobox registers its trigger field's text model.
        let (_cb_id, _h2) = runtime.insert_dyn_scoped(Box::new(bare_combobox("Menlo")));
        let after_combobox = runtime.arena().text_registry().count();

        // FontPicker's payload combobox registers through the wrapper's
        // `register_children` drain (p7-3-15), its trigger field with it.
        let fp = font_picker(Signal::new("Menlo".to_string()));
        let (fp_id, _h3) = runtime.insert_dyn_scoped(Box::new(fp));
        let after_font_picker = runtime.arena().text_registry().count();
        let field_reachable = {
            // mounted: observe constructor registration before layout or teardown.
            runtime
                .find(
                    openapp_platform::query::Query::type_name("TextField")
                        .in_subtree(fp_id)
                        .mounted(),
                )
                .first()
                .copied()
        }
        .is_some();

        (
            base,
            after_field,
            after_combobox,
            after_font_picker,
            field_reachable,
        )
    });

    assert!(
        after_field > base,
        "positive control: inserting a real text_field must grow the text-model \
         registry ({base} -> {after_field}) — proves the hook + factory are live"
    );
    assert_eq!(
        after_combobox,
        after_field + 1,
        "a bare Combobox registers exactly ONE text model — its trigger IS a \
         TextField (card w3-33) — ({after_field} -> {after_combobox})"
    );
    assert_eq!(
        after_font_picker,
        after_combobox + 1,
        "FontPicker's payload combobox registers its trigger field's text model \
         through the wrapper's drain ({after_combobox} -> {after_font_picker})"
    );
    assert!(
        field_reachable,
        "the payload's trigger field is reachable from the FontPicker root — its \
         text model is not severed"
    );
}

// ════════════════════════════════════════════════════════════════════════════
//  HOOK 6 — FINDABLE (N/A by shape → payload is not Findable)      exp. GREEN
// ════════════════════════════════════════════════════════════════════════════

/// EXPECTED GREEN (characterization). The Cmd+F findable hook
/// (`register_findable` → `FindableRegistry`, `arena.rs:1490-1496`) is N/A:
/// `Combobox` has no `Findable` impl (only TextField/TextArea/RichTextArea/Text
/// do — `findable_impls.rs`), so a bare combobox is not findable. The POSITIVE
/// CONTROL (a real `text_field`) IS findable — proving the registry is live, so
/// the combobox's `false` is a genuine capability absence. Severance is subsumed
/// by HOOK 2 (re-pinned via reachability).
#[test]
fn font_picker_findable_not_applicable() {
    let (field_findable, combobox_findable, payload_reachable) = on_main(|| {
        install_defaults();
        let mut runtime = Runtime::new(wid(9408));

        // Positive control: a real text_field IS findable.
        let tf: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(EditHistory::new(
            openapp_text::GapBuffer::from("hello".to_string()),
        ))
        .build();
        let (tf_id, _h1) = runtime.insert_dyn_scoped(Box::new(tf));

        // Capability absence: a bare Combobox is NOT findable.
        let (cb_id, _h2) = runtime.insert_dyn_scoped(Box::new(bare_combobox("Menlo")));

        // p7-3-15 RECONCILE: FontPicker's payload combobox IS now arena-reachable.
        let fp = font_picker(Signal::new("Menlo".to_string()));
        let (fp_id, _h3) = runtime.insert_dyn_scoped(Box::new(fp));

        let field_findable = runtime
            .arena()
            .findable_registry()
            .is_widget_findable(tf_id);
        let combobox_findable = runtime
            .arena()
            .findable_registry()
            .is_widget_findable(cb_id);
        let payload_reachable = {
            // mounted: observe constructor registration before layout or teardown.
            runtime
                .find(
                    openapp_platform::query::Query::type_name("Combobox")
                        .in_subtree(fp_id)
                        .mounted(),
                )
                .first()
                .copied()
        }
        .is_some();
        (field_findable, combobox_findable, payload_reachable)
    });

    assert!(
        field_findable,
        "positive control: a real text_field inserted via insert_dyn must register \
         as Findable — proves the Findable registry + factory are live"
    );
    assert!(
        !combobox_findable,
        "N/A-by-shape: Combobox has no Findable impl, so FontPicker's payload is \
         not findable even as a bare root — there is no findable registration to \
         sever"
    );
    assert!(
        payload_reachable,
        "post-migration re-pin (HOOK 2): FontPicker's payload combobox IS now \
         arena-reachable — it registers through the wrapper's `register_children` \
         drain. The N/A capability clause above still holds: Combobox has no \
         `Findable` impl (`!combobox_findable`), so the migration adds a reachable \
         NODE, not a findable registration."
    );
}

// ════════════════════════════════════════════════════════════════════════════
//  HOOK 7 — DROP-TARGET (N/A by shape → payload is not a drop target) exp. GREEN
// ════════════════════════════════════════════════════════════════════════════

/// EXPECTED GREEN (characterization). The drop-target hook
/// (`register_drop_targets` → erased drop registry, `arena.rs:1548-1554`) is N/A:
/// `Combobox` overrides no `register_drop_targets`, so it registers no
/// `DragPayload` sidecar. The POSITIVE CONTROL (a minimal `DropProbe` that DOES
/// register + fires on invoke) proves the erased-registry seam is live, so the
/// combobox's absence is genuine. Severance is subsumed by HOOK 2 (re-pinned via
/// reachability over the same `WidgetArena`).
#[test]
fn font_picker_drop_target_not_applicable() {
    let (probe_registered, probe_fired, combobox_registered, payload_reachable) = on_main(|| {
        let mut arena = WidgetArena::new();

        // Positive control: a real DropTarget<DragPayload> leaf registers + fires.
        let dropped = Rc::new(Cell::new(false));
        let probe = DropProbe {
            sizing: LayoutStyle::default(),
            dropped: dropped.clone(),
        };
        let (probe_id, _h1) = arena.insert_dyn(Box::new(probe));
        let probe_registered = arena.has_drop_target::<DragPayload>(probe_id);
        let _ = arena.invoke_drop_target::<DragPayload>(
            probe_id,
            DragPayload::new(vec![PathBuf::from("notes.md")]),
            openapp_geo::space::Point::new(1.0, 1.0),
        );
        let probe_fired = dropped.get();

        // Capability absence: a bare Combobox registers NO drop target.
        let (cb_id, _h2) = arena.insert_dyn(Box::new(bare_combobox("Menlo")));
        let combobox_registered = arena.has_drop_target::<DragPayload>(cb_id);

        // p7-3-15 RECONCILE: FontPicker's payload combobox IS now arena-reachable.
        let fp = font_picker(Signal::new("Menlo".to_string()));
        let (fp_id, _h3) = arena.insert_dyn(Box::new(fp));
        let payload_reachable = {
            // Constructor-only fixture: pin the declared owned child edge directly.
            let mut registered = Vec::new();
            arena.structural_children(fp_id, &mut registered);
            registered.into_iter().find(|child| {
                arena
                    .get(*child)
                    .is_some_and(|widget| widget.type_name() == "Combobox")
            })
        }
        .is_some();

        (
            probe_registered,
            probe_fired,
            combobox_registered,
            payload_reachable,
        )
    });

    assert!(
        probe_registered && probe_fired,
        "positive control: a concrete DropTarget<DragPayload> leaf must register an \
         erased sidecar (registered={probe_registered}) and route an invoked drop \
         to its handler (fired={probe_fired}) — proves the drop-registry seam is live"
    );
    assert!(
        !combobox_registered,
        "N/A-by-shape: Combobox overrides no register_drop_targets, so FontPicker's \
         payload registers no DragPayload drop target — there is none to sever"
    );
    assert!(
        payload_reachable,
        "post-migration re-pin (HOOK 2): FontPicker's payload combobox IS now \
         arena-reachable — it registers through the wrapper's `register_children` \
         drain. The N/A capability clause above still holds: Combobox overrides no \
         `register_drop_targets` (`!combobox_registered`), so the migration adds a \
         reachable NODE, not a drop-target registration."
    );
}
