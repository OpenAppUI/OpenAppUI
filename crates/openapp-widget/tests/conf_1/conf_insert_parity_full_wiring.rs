//! Both arena insertion entry points preserve child adoption, text-model
//! registration, canonical IDs, direct find capability and mounted drop targets.
//! Reactive registration remains covered by the source delegation pin because
//! its internal Rebuildable trait is not public.

#![allow(clippy::type_complexity)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::Size;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetArena, WidgetId};

/// Marker payload for the probe's drop-target registration.
#[derive(Clone, Copy)]
struct ProbePayload;

/// Leaf child for the children-drain arm.
struct Leaf;

impl Renderable for Leaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Leaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
}

/// Probe widget exercising five independent insert-time wiring channels:
/// inline-children drain (`register_children`), the pre-`insert_inner`
/// text-model registration (`register_text_model`), the post-`insert_inner`
/// direct find capability (`as_findable`), the
/// canonical-id bind (`widget_id_sink`), and the erased drop-target sidecar
/// (`mount`).
struct Probe {
    inline: RefCell<Vec<Box<dyn Widget>>>,
    child_ids: RefCell<Vec<WidgetId>>,
    bound_id: openapp_widget::IdPublication,
    drop_registered_flag: Rc<Cell<bool>>,
    /// Latched inside the `register_text_model` override (fires PRE-slot,
    /// after `register_children`). A bare flag is a sufficient observation:
    /// we do not register a real `TextModel`, only prove the hook ran.
    /// Shared `Rc` so `observe()` reads it through the same external-cell
    /// mechanism as `drop_registered_flag` (no downcast to the concrete type).
    text_model_flag: Rc<Cell<bool>>,
}

/// The three externally-shared observation cells a `Probe` latches from
/// inside its overrides (bundled so both entry-point call sites construct a
/// probe + its observation handles symmetrically).
struct Handles {
    drop: Rc<Cell<bool>>,
    text_model: Rc<Cell<bool>>,
}

impl Handles {
    fn new() -> Self {
        Self {
            drop: Rc::new(Cell::new(false)),
            text_model: Rc::new(Cell::new(false)),
        }
    }
}

impl Probe {
    fn new(h: &Handles) -> Self {
        Self {
            inline: RefCell::new(vec![Box::new(Leaf)]),
            child_ids: RefCell::new(Vec::new()),
            bound_id: openapp_widget::IdPublication::new(),
            drop_registered_flag: Rc::clone(&h.drop),
            text_model_flag: Rc::clone(&h.text_model),
        }
    }
}

impl Renderable for Probe {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Findable for Probe {
    fn find(&self, _: &str, _: openapp_widget::FindOptions) -> Vec<openapp_widget::FindMatch> {
        Vec::new()
    }
}
impl Widget for Probe {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child_ids.borrow().iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut *self.inline.borrow_mut());
        let mut ids = self.child_ids.borrow_mut();
        for child in drained {
            let (id, _h) = arena.insert_dyn(child);
            ids.push(id);
        }
    }
    // The parity observation latches inside the post-ID owned model factory, the
    // real registration door.
    fn as_findable(&self) -> Option<&dyn openapp_widget::Findable> {
        Some(self)
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.publish_id(&self.bound_id);
        let text_model_flag = Rc::clone(&self.text_model_flag);
        assert_eq!(self.bound_id.read_only().peek(), Some(mount.widget_id()));
        mount.editor(openapp_widget::EditorMount::ime(
            openapp_widget::ImeBinding::model(Box::new(()), move |_| {
                text_model_flag.set(true);
                // Lane-A closer: the caret observation is a placement.
                (
                    openapp_signals::Signal::new(openapp_widget::CaretPlacement::new(
                        0,
                        openapp_widget::Affinity::Downstream,
                    ))
                    .into(),
                    openapp_widget::CaretView::new(
                        openapp_signals::Signal::new(false),
                        Rc::new(|| None),
                    ),
                )
            }),
        ));
        self.drop_registered_flag.set(true);
        let handler: Rc<
            dyn Fn(ProbePayload, openapp_geo::space::Point<openapp_geo::space::Local>),
        > = Rc::new(|_p, _pos| {});
        let can_accept: Rc<
            dyn Fn(
                &dyn std::any::Any,
                openapp_geo::space::Point<openapp_geo::space::Local>,
            ) -> bool,
        > = Rc::new(|any, _pos| any.downcast_ref::<ProbePayload>().is_some());

        mount.drop_target({
            let handler = handler;
            let accept = can_accept;
            let enter = Rc::new(|_any: &dyn std::any::Any| {});
            let leave = Rc::new(|| {});
            openapp_widget::DropDecl::new(move |value: ProbePayload, pos| handler(value, pos))
                .resolve(move |value, pos| {
                    accept(value as &dyn std::any::Any, pos)
                        .then_some(openapp_widget::DropPlacement::Accept)
                })
                .enter_probe_for_test(move |value| enter(value as &dyn std::any::Any))
                .leave_probe_for_test(move || leave())
        });
    }
}

/// The wiring facts observable after an insertion, gathered through the
/// same public seams production consumes (arena trait reads) plus the
/// external observation cells the Probe latches from inside its own hook
/// overrides.
// (`parent_of` is `pub(crate)`, so the P3.7 parent-link stamp is not
// directly observable from an integration test — and the reactive-trigger
// install is unreachable too: the `Rebuildable` trait a probe would impl
// lives in the PRIVATE `mod reactive;` and is NOT re-exported, and the only
// public seam that pushes an ambient reactive queue (`Runtime::scope_run`)
// needs a main-thread `Runtime`. Both are documented in the module header;
// they stay covered by `insert_body_delegates_to_insert_dyn`. The six
// channels below are the directly-observable wiring facts.)
#[derive(Debug, PartialEq)]
struct Wiring {
    child_count: usize,
    text_model_hook_ran: bool,
    /// Both insertion entry points preserve the concrete find capability.
    findable_view_available: bool,
    bound_id_is_own_id: bool,
    drop_hook_ran: bool,
    erased_sidecar_present: bool,
}

fn observe(arena: &WidgetArena, id: WidgetId, h: &Handles) -> Wiring {
    let widget = arena.get(id).expect("inserted probe is reachable");
    let mut children = Vec::new();
    widget.children(&mut children);
    let bound = (widget as &dyn std::any::Any)
        .downcast_ref::<Probe>()
        .and_then(|probe| probe.bound_id.read_only().peek())
        .is_some_and(|bound| bound == id);
    Wiring {
        child_count: children.len(),
        text_model_hook_ran: h.text_model.get(),
        findable_view_available: widget.as_findable().is_some(),
        bound_id_is_own_id: bound,
        drop_hook_ran: h.drop.get(),
        erased_sidecar_present: arena.has_drop_target::<ProbePayload>(id),
    }
}

#[test]
fn insert_runs_the_full_wiring_sequence() {
    let mut arena = WidgetArena::with_registry(Box::new(openapp_widget::NoopTextModelRegistry));
    let h = Handles::new();
    let (id, _typed_handle) = arena.insert(Box::new(Probe::new(&h)));

    assert_eq!(
        observe(&arena, id, &h),
        Wiring {
            child_count: 1,
            text_model_hook_ran: true,
            findable_view_available: true,
            bound_id_is_own_id: true,
            drop_hook_ran: true,
            erased_sidecar_present: true,
        },
        "`insert` must run the SAME insert-time wiring as `insert_dyn` — \
         a bare-slotmap zombie insert is not a framework state"
    );
}

/// Structural pin (council advisory): the outcome-based parity tests
/// above observe 6 of the 7 wiring channels — the reactive-trigger install
/// (channel 6) is unreachable from an integration test (the `Rebuildable`
/// trait a probe would impl lives in the private `mod reactive;` and is not
/// re-exported; the ambient-queue seam needs a main-thread `Runtime`), so a
/// deliberate full REIMPLEMENTATION fork of `insert` that duplicated the
/// wiring but silently dropped the reactive-trigger install could keep the
/// outcome tests green while re-opening the drift class this fix closed —
/// seven phases of hooks accreted onto `insert_dyn` only, precisely because
/// there were two bodies to maintain. This arm pins the single-body design
/// itself: `insert`'s source delegates to `insert_dyn` (the house
/// source-presence idiom), so the un-probeable reactive-trigger channel
/// stays covered.
#[test]
fn insert_body_delegates_to_insert_dyn() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/arena.rs"))
        .expect("arena.rs readable");
    let insert_fn_start = src
        .find("pub fn insert<W: Widget>")
        .expect("WidgetArena::insert declaration present in arena.rs");
    // The next fn boundary bounds the body scan.
    let body = &src[insert_fn_start..];
    let body_end = body["pub fn ".len()..]
        .find("pub fn ")
        .map(|i| i + "pub fn ".len())
        .unwrap_or(body.len());
    let body = &body[..body_end];
    assert!(
        body.contains("self.insert_dyn("),
        "WidgetArena::insert must DELEGATE to insert_dyn — one insertion \
         semantics, one body. A reimplementation fork re-opens the \
         hook-drift class the §43 parity fix closed."
    );
    assert!(
        !body.contains("self.insert_inner("),
        "WidgetArena::insert must not reach insert_inner directly — the \
         bare slot path bypasses the wiring sequence."
    );
}

#[test]
fn insert_and_insert_dyn_wire_identically() {
    let mut arena = WidgetArena::with_registry(Box::new(openapp_widget::NoopTextModelRegistry));

    let h_typed = Handles::new();
    let (typed_id, _handle) = arena.insert(Box::new(Probe::new(&h_typed)));

    let h_dyn = Handles::new();
    let (dyn_id, _handle) = arena.insert_dyn(Box::new(Probe::new(&h_dyn)));

    assert_eq!(
        observe(&arena, typed_id, &h_typed),
        observe(&arena, dyn_id, &h_dyn),
        "the two entry points are two SPELLINGS of one insertion semantics"
    );
}
