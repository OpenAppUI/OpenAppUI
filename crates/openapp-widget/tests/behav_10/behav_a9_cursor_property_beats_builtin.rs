//! Declared StyleProps cursors take priority over intrinsic cursor_icon values.
//!
//! Exercise the real runtime path, nested ancestor fallback, explicit Default,
//! signal/computed declarations, and Box<dyn Widget> forwarding. The native
//! sink and last_resolved_cursor must agree after pointer movement.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{CursorIcon, Modifiers, WindowId};
use openapp_signals::SignalScope;
use openapp_style::Dimension;
use openapp_widget::{
    LayoutStyle, PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena,
};

use openapp_test_worker::on_main;

/// A leaf that returns a fixed BUILT-IN `cursor_icon` and an optional
/// declaration stored in the same StyleProps used by concrete widgets.
struct CursorLeaf {
    builtin: Option<CursorIcon>,
    props: openapp_widget::StyleProps,
}

impl Renderable for CursorLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for CursorLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.0,
            height: 100.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        Some(&self.props)
    }

    fn cursor_icon(
        &self,
        _local_pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<CursorIcon> {
        self.builtin
    }
}

/// An editor PARENT: `cursor_icon` → `IBeam` (like `code_area`/`rich_doc_area`),
/// placing one leaf CHILD at an explicit rect so the hit path is
/// `[parent, child]` — the "app affordance over an editor" topology.
struct EditorParent {
    props: openapp_widget::StyleProps,
    child: Option<Box<dyn Widget>>,
    child_id: Option<WidgetId>,
    child_rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
}

impl EditorParent {
    fn new(
        child: Box<dyn Widget>,
        child_rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) -> Self {
        Self {
            props: Default::default(),
            child: Some(child),
            child_id: None,
            child_rect,
        }
    }
}

impl Renderable for EditorParent {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for EditorParent {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        Some(&self.props)
    }

    fn type_name(&self) -> &'static str {
        "EditorParent"
    }
    fn layout_style(&self) -> LayoutStyle {
        LayoutStyle::default()
            .with_width(Dimension::Px(200.0))
            .with_height(Dimension::Px(200.0))
    }
    /// The editor's own built-in cursor — `IBeam` everywhere, unconditionally
    /// (the exact `code_area::cursor_icon` shape).
    fn cursor_icon(
        &self,
        _local_pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<CursorIcon> {
        Some(CursorIcon::IBeam)
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child_id.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(child) = self.child.take() {
            let (id, _h) = arena.insert_dyn(child);
            self.child_id = Some(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        _own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        Some(StructuralPlacement::new(
            self.child_id
                .iter()
                .map(|&id| StructuralChildPlacement::new(id, self.child_rect))
                .collect(),
        ))
    }
}

/// Drive a `MouseMove` at `pos` over the root the `build` closure produces and
/// return BOTH observation seams: the icon the runtime pushed to the platform
/// sink (`set_cursor_icon_request`, the pre-A9 recorder path) AND
/// `Runtime::last_resolved_cursor()` (the CARD A9 accessor). They must agree.
/// (`build` runs ON the worker thread so a `Box<dyn Widget>` root — not `Send` —
/// never crosses the thread boundary.)
fn resolved(
    build: impl FnOnce() -> Box<dyn Widget> + Send + 'static,
    pos: Point,
    raw_window_id: u64,
) -> (Option<CursorIcon>, CursorIcon) {
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(raw_window_id).unwrap()));

            let recorder: Rc<Cell<Option<CursorIcon>>> = Rc::new(Cell::new(None));
            {
                let rec = Rc::clone(&recorder);
                runtime.bind_window_sink(std::rc::Rc::new(
                    openapp_widget::test_support::RecordingWindowSink::with_observer({
                        let callback: std::rc::Rc<dyn Fn(openapp_geo::CursorIcon)> =
                            Rc::new(move |icon: CursorIcon| {
                                rec.set(Some(icon));
                            });
                        std::rc::Rc::new(move |event| match event {
                            openapp_widget::test_support::WindowSinkEvent::CursorIcon(value) => {
                                callback(value);
                                true
                            }
                            _ => true,
                        })
                    }),
                ));
            }

            let (id, _h) = runtime.arena_mut().insert_dyn(build());
            runtime.set_root(id);
            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });

            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );

            (recorder.get(), runtime.last_resolved_cursor())
        })
    })
}

const AT: Point = openapp_geo::space::Point::new(50.0, 50.0);

/// #1 (G87 core): a node with BOTH a built-in `cursor_icon` (`IBeam`) AND a
/// declared cursor (`Grabbing`) resolves `Grabbing` — the property BEATS the built-in.
#[test]
fn declared_cursor_beats_builtin_cursor_icon() {
    let (sink, accessor) = resolved(
        || {
            Box::new(CursorLeaf {
                builtin: Some(CursorIcon::IBeam),
                props: openapp_widget::StyleProps::default().with_cursor(CursorIcon::Grabbing),
            })
        },
        AT,
        910,
    );
    assert_eq!(
        sink,
        Some(CursorIcon::Grabbing),
        "CARD A9/G87: a set `cursor` PROPERTY must beat the widget's built-in \
         `cursor_icon` — the §5.4 walk consults declared cursor FIRST. Got the \
         built-in IBeam instead, so the property does not reach resolution."
    );
    assert_eq!(
        accessor,
        CursorIcon::Grabbing,
        "Runtime::last_resolved_cursor() must report the SAME resolved cursor \
         as the platform sink."
    );
}

/// #2 (no regression): the SAME node with NO property resolves its built-in
/// `IBeam` — a widget that sets no `cursor` property is unaffected.
#[test]
fn no_property_keeps_builtin_ibeam() {
    let (sink, accessor) = resolved(
        || {
            Box::new(CursorLeaf {
                builtin: Some(CursorIcon::IBeam),
                props: Default::default(),
            })
        },
        AT,
        911,
    );
    assert_eq!(
        sink,
        Some(CursorIcon::IBeam),
        "no property → built-in IBeam"
    );
    assert_eq!(accessor, CursorIcon::IBeam);
}

/// #3 (innermost-`Some` unchanged): a non-IBeam built-in (a table-border
/// `EwResize`) with no property resolves `EwResize` — the built-in region
/// cursors (RichDocArea's `EwResize`/`NsResize`) are NOT regressed.
#[test]
fn builtin_ew_resize_survives_when_no_property() {
    let (sink, _accessor) = resolved(
        || {
            Box::new(CursorLeaf {
                builtin: Some(CursorIcon::EwResize),
                props: Default::default(),
            })
        },
        AT,
        912,
    );
    assert_eq!(
        sink,
        Some(CursorIcon::EwResize),
        "a widget with a built-in EwResize and NO property must still resolve \
         EwResize — the property channel must not shadow the built-in when unset."
    );
}

/// #4a (nested, the real topology): an editor PARENT (`cursor_icon` → `IBeam`)
/// with a leaf CHILD over it that declares a `Grabbing` PROPERTY resolves `Grabbing` —
/// the innermost PROPERTY beats the ANCESTOR's built-in IBeam. This is the
/// "app affordance over an image/editor reports Grabbing where it previously read
/// IBeam" witness, inverted to positive.
#[test]
fn affordance_property_over_editor_reports_grabbing() {
    let (sink, accessor) = resolved(
        || {
            let child = Box::new(CursorLeaf {
                builtin: None,
                props: openapp_widget::StyleProps::default().with_cursor(CursorIcon::Grabbing),
            });
            Box::new(EditorParent::new(
                child,
                openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(10.0, 10.0),
                    size: Size {
                        width: 80.0,
                        height: 80.0,
                    },
                },
            ))
        },
        openapp_geo::space::Point::new(40.0, 40.0),
        913,
    );
    assert_eq!(
        sink,
        Some(CursorIcon::Grabbing),
        "CARD A9/G87: an app affordance with `.cursor(Grabbing)` OVER an editor \
         whose built-in cursor is IBeam must resolve Grabbing — the innermost \
         property beats the ancestor's built-in."
    );
    assert_eq!(accessor, CursorIcon::Grabbing);
}

/// #4b (nested, no regression): the SAME editor+child topology but the child
/// declares NO property — the ancestor editor's built-in `IBeam` stands (the
/// pre-A9 behavior: the child contributes nothing, innermost-`Some` keeps the
/// ancestor's claim).
#[test]
fn no_affordance_property_leaves_editor_ibeam() {
    let (sink, accessor) = resolved(
        || {
            let child = Box::new(CursorLeaf {
                builtin: None,
                props: Default::default(),
            });
            Box::new(EditorParent::new(
                child,
                openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(10.0, 10.0),
                    size: Size {
                        width: 80.0,
                        height: 80.0,
                    },
                },
            ))
        },
        openapp_geo::space::Point::new(40.0, 40.0),
        914,
    );
    assert_eq!(
        sink,
        Some(CursorIcon::IBeam),
        "no property on the child → the ancestor editor's built-in IBeam \
         survives (innermost-Some unchanged)."
    );
    assert_eq!(accessor, CursorIcon::IBeam);
}

/// #5 (accessor default): before any `MouseMove`, `last_resolved_cursor()` is
/// the platform default arrow (seeded), and after a `MouseMove` it reflects the
/// resolution — proving the accessor is a live read, not a constant.
#[test]
fn last_resolved_cursor_tracks_mouse_move() {
    let flip = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(915).unwrap()));
            let before = runtime.last_resolved_cursor();
            let (id, _h) = runtime.arena_mut().insert_dyn(Box::new(CursorLeaf {
                builtin: Some(CursorIcon::Grabbing),
                props: Default::default(),
            }) as Box<dyn Widget>);
            runtime.set_root(id);
            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: AT,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            let after = runtime.last_resolved_cursor();
            (before, after)
        })
    });
    assert_eq!(
        flip.0,
        CursorIcon::Default,
        "last_resolved_cursor() is seeded to the platform default before the \
         first MouseMove."
    );
    assert_eq!(
        flip.1,
        CursorIcon::Grabbing,
        "after a MouseMove over a Grab widget, last_resolved_cursor() reflects \
         the resolved Grabbing — it is a live read of the resolution."
    );
}

#[test]
fn explicit_default_overrides_builtin_and_ancestor() {
    let (_, cursor) = resolved(
        || {
            Box::new(EditorParent::new(
                Box::new(CursorLeaf {
                    builtin: Some(CursorIcon::IBeam),
                    props: openapp_widget::StyleProps::default().with_cursor(CursorIcon::Default),
                }),
                openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::ZERO,
                    size: Size {
                        width: 100.0,
                        height: 100.0,
                    },
                },
            ))
        },
        AT,
        916,
    );
    assert_eq!(cursor, CursorIcon::Default);
}

#[test]
fn signal_and_computed_declarations_resolve_through_boxed_widgets() {
    for computed in [false, true] {
        let (_, cursor) = resolved(
            move || {
                let signal = openapp_signals::Signal::new(CursorIcon::Wait);
                let declaration = if computed {
                    let dependency = signal.clone();
                    openapp_widget::MaybeSignal::computed(move || dependency.get())
                } else {
                    signal.clone().into()
                };
                let leaf: Box<dyn Widget> = Box::new(CursorLeaf {
                    builtin: Some(CursorIcon::IBeam),
                    props: openapp_widget::StyleProps::default().with_cursor(declaration),
                });
                signal.set(CursorIcon::Pointer);
                // The `impl Widget for Box<dyn Widget>` forwarding of the
                // declaration and the built-in cursor, read off a double box.
                let double: Box<dyn Widget> = Box::new(Box::new(CursorLeaf {
                    builtin: Some(CursorIcon::IBeam),
                    props: openapp_widget::StyleProps::default().with_cursor(CursorIcon::Wait),
                }) as Box<dyn Widget>);
                assert!(
                    double
                        .style_properties()
                        .is_some_and(|p| p.cursor.is_some()),
                    "the Box forwards the declaration"
                );
                assert_eq!(
                    double.cursor_icon(openapp_geo::space::Point::ZERO),
                    Some(CursorIcon::IBeam),
                    "the Box forwards the built-in cursor"
                );
                leaf
            },
            AT,
            917 + u64::from(computed),
        );
        assert_eq!(cursor, CursorIcon::Pointer);
    }
}

/// Ancestors provide a fallback, not a forced subtree override. A descendant's
/// intrinsic contribution still replaces an ancestor's explicit declaration.
#[test]
fn ancestor_declared_cursor_is_inherited_until_a_child_contributes() {
    for (builtin, expected) in [
        (None, CursorIcon::Wait),
        (Some(CursorIcon::IBeam), CursorIcon::IBeam),
    ] {
        let (_, cursor) = resolved(
            move || {
                let mut parent = EditorParent::new(
                    Box::new(CursorLeaf {
                        builtin,
                        props: Default::default(),
                    }),
                    openapp_geo::space::Rect {
                        origin: openapp_geo::space::Point::ZERO,
                        size: Size {
                            width: 100.0,
                            height: 100.0,
                        },
                    },
                );
                parent.props.cursor = Some(CursorIcon::Wait.into());
                Box::new(parent)
            },
            AT,
            919,
        );
        assert_eq!(cursor, expected);
    }
}
