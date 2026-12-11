//! Public runtime acceptance gates for the preparation boundary.
//! No paint occurs before the interaction assertions in this file.
use openapp_widgets_testkit::EditorProbeExt as _;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::{CursorIcon, EventResult, Key, Modifiers, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_style::Dimension;
use openapp_widget::{
    EventCtx, GeometryBounds, GeometryCtx, LayoutStyle, PaintCtx, Renderable, Runtime, Widget,
};
use openapp_widgets_testkit::on_main;

struct Probe {
    width: Signal<f32>,
    content_revision: Signal<u32>,
    bounds: GeometryBounds,
    prepares: Rc<Cell<usize>>,
    prepared_revision: Rc<Cell<u32>>,
    received: Rc<RefCell<Vec<Rect>>>,
}
impl Renderable for Probe {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Probe {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: self.width.get(),
            height: 40.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn layout_style(&self) -> LayoutStyle {
        LayoutStyle::default()
            .with_width(Dimension::Px(self.width.get()))
            .with_height(Dimension::Px(40.0))
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.bounds))
    }
    fn prepare_geometry(
        &self,
        _ctx: &GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        assert_eq!(
            self.bounds.get(),
            Some(bounds),
            "callback and shared source observe one committed rectangle"
        );
        self.prepares.set(self.prepares.get() + 1);
        self.prepared_revision.set(self.content_revision.get());
    }
    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if matches!(event, UiEvent::MouseMove { .. }) {
            self.received
                .borrow_mut()
                .push(self.bounds.get().expect("prepared input bounds"));
            EventResult::Handled
        } else {
            EventResult::Ignored
        }
    }
    fn cursor_icon(
        &self,
        _local: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<CursorIcon> {
        Some(CursorIcon::Pointer)
    }
}

struct Fixture {
    runtime: Runtime,
    width: Signal<f32>,
    revision: Signal<u32>,
    prepares: Rc<Cell<usize>>,
    prepared_revision: Rc<Cell<u32>>,
    received: Rc<RefCell<Vec<Rect>>>,
}
impl Fixture {
    fn new() -> Self {
        Self::for_window(WindowId::MAIN)
    }

    fn for_window(window_id: WindowId) -> Self {
        let mut runtime = Runtime::new(window_id);
        runtime.set_find_bar(openapp_widgets::find_bar_surface);
        let (probe, width, revision, prepares, prepared_revision, received) =
            runtime.scope_run(|| {
                let width = Signal::new(80.0);
                let revision = Signal::new(0);
                let prepares = Rc::new(Cell::new(0));
                let prepared_revision = Rc::new(Cell::new(0));
                let received = Rc::new(RefCell::new(Vec::new()));
                let probe = Probe {
                    width: width.clone(),
                    content_revision: revision.clone(),
                    bounds: GeometryBounds::default(),
                    prepares: prepares.clone(),
                    prepared_revision: prepared_revision.clone(),
                    received: received.clone(),
                };
                (
                    probe,
                    width,
                    revision,
                    prepares,
                    prepared_revision,
                    received,
                )
            });
        let row = runtime.scope_run(|| openapp_widgets::row().child(probe));
        let (root, _) = runtime.insert_dyn_scoped(Box::new(row));
        runtime.set_root(root);
        runtime.layout(Size {
            width: 400.0,
            height: 80.0,
        });
        runtime.prepare_geometry();
        Self {
            runtime,
            width,
            revision,
            prepares,
            prepared_revision,
            received,
        }
    }
}

#[test]
fn unchanged_preparation_skips_work_and_tracked_change_prepares_once() {
    on_main(|| {
        let mut f = Fixture::new();
        let initial = f.prepares.get();
        assert!(initial > 0, "non-vacuity: initial geometry was prepared");
        f.runtime.prepare_geometry();
        assert_eq!(
            f.prepares.get(),
            initial,
            "unchanged preparation must skip expensive widget work"
        );
        f.revision.set(1);
        f.runtime.prepare_geometry();
        assert_eq!(
            f.prepared_revision.get(),
            1,
            "a preparation-only dependency must refresh"
        );
        assert_eq!(
            f.prepares.get(),
            initial + 1,
            "one change should not cause repeated recomputation"
        );
        f.runtime.prepare_geometry();
        assert_eq!(f.prepares.get(), initial + 1);
    });
}

#[test]
fn layout_mutation_is_committed_before_next_dispatch_without_paint() {
    on_main(|| {
        let mut f = Fixture::new();
        let event = openapp_platform::input_recipe::MouseMove {
            pos: openapp_geo::space::Point::new(170.0, 20.0),
            modifiers: Modifiers::NONE,
        }
        .build();
        f.runtime.dispatch_event(&event);
        assert!(
            f.received.borrow().is_empty(),
            "initial 80px leaf must not receive x=170"
        );
        f.width.set(220.0);
        // Deliberately no layout(), prepare_geometry(), tick() or paint() here.
        f.runtime.dispatch_event(&event);
        let received = f.received.borrow();
        let bounds = received
            .last()
            .expect("dispatch must target the newly expanded leaf");
        assert!(
            (bounds.size.width - 220.0).abs() < 0.01,
            "event sees fresh layout bounds"
        );
        assert_eq!(
            f.runtime.last_resolved_cursor(),
            CursorIcon::Pointer,
            "cursor uses the same fresh target"
        );
    });
}

#[test]
fn findbar_first_input_uses_prepared_embedded_field_without_overlay_paint() {
    on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        let i18n_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
        openapp_i18n::install_translator(std::rc::Rc::new(
            openapp_i18n::FluentTranslator::from_roots(&[openapp_geo::Locale::EN_US], &[i18n_dir])
                .unwrap(),
        ));
        let mut runtime = Runtime::new(WindowId::MAIN);
        runtime.set_find_bar(openapp_widgets::find_bar_surface);
        let field = runtime.scope_run(|| {
            openapp_widgets::text_field(openapp_text::EditHistory::new(
                openapp_text::GapBuffer::from("document".to_owned()),
            ))
            .build()
        });
        let (root, _) = runtime.insert_dyn_scoped(Box::new(field));
        runtime.set_root(root);
        runtime.layout(Size {
            width: 800.0,
            height: 600.0,
        });
        runtime.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".into()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build(),
        );
        runtime.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "x".into() }.build(),
        );
        // Option D (main-green D1, ARCH §4.3 "Event boundary"): a handler's
        // write is observed at the NEXT flush, and interaction geometry is
        // re-prepared by the revision-gated walk at the next event boundary
        // or frame — never inside the input's own dispatch. Deliver a neutral
        // event: its boundary flushes the pending write and re-prepares the
        // embedded field BEFORE delivery. Still no layout()/tick()/paint()
        // call by the test — the assertion below stays "prepared without an
        // overlay paint".
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::space::Point::new(1.0, 1.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        let focused = runtime
            .focus()
            .focused()
            .expect("embedded search focus")
            .id();
        assert_ne!(focused, root);
        let bounds = runtime
            .bounds_for_test_support()
            .get(focused)
            .expect("embedded input bounds committed");
        assert!(bounds.origin.x > 100.0 && bounds.size.width > 0.0);
        let field = runtime
            .widget::<openapp_widgets::TextField<openapp_text::EditHistory<openapp_text::GapBuffer>>>(focused)
            .unwrap();
        let paragraph = field
            .probe()
            .paragraph()
            .expect("embedded field prepared before painting");
        assert_eq!(
            paragraph.text_byte_len(),
            1,
            "first input is reflected in the prepared text at the next event boundary (option D), without any overlay paint"
        );
    });
}

#[test]
fn rich_doc_composition_reuses_one_paragraph_for_preparation_caret_and_paint() {
    on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        let mut runtime = Runtime::new(WindowId::MAIN);
        runtime.set_find_bar(openapp_widgets::find_bar_surface);
        let editor = runtime.scope_run(openapp_widgets::rich_doc_area);
        let (root, _) = runtime.insert_dyn_scoped(Box::new(editor));
        runtime.set_root(root);
        runtime.layout(Size {
            width: 320.0,
            height: 160.0,
        });
        runtime.set_focus(Some(root));
        runtime.dispatch_event(&UiEvent::ImeComposition {
            preedit: "候補".into(),
            cursor: Some((6, 6)),
        });
        runtime.prepare_geometry();
        let first = runtime
            .widget::<openapp_widgets::RichDocArea>(root)
            .unwrap()
            .preedit_paragraph_for_test()
            .expect("prepared composition paragraph");
        runtime.paint(&mut openapp_paint::test_support::mock::MockPainter::new());
        let painted = runtime
            .widget::<openapp_widgets::RichDocArea>(root)
            .unwrap()
            .preedit_paragraph_for_test()
            .unwrap();
        assert!(
            Rc::ptr_eq(&first, &painted),
            "paint must consume the same composition paragraph as caret preparation"
        );
        runtime.dispatch_event(&UiEvent::ImeComposition {
            preedit: "候補".into(),
            cursor: Some((0, 0)),
        });
        runtime.prepare_geometry();
        let moved = runtime
            .widget::<openapp_widgets::RichDocArea>(root)
            .unwrap()
            .preedit_paragraph_for_test()
            .unwrap();
        assert!(
            Rc::ptr_eq(&painted, &moved),
            "moving the IME cursor must not reshape unchanged text"
        );
        runtime.dispatch_event(&UiEvent::ImeComposition {
            preedit: "別候補".into(),
            cursor: Some((9, 9)),
        });
        runtime.prepare_geometry();
        let edited = runtime
            .widget::<openapp_widgets::RichDocArea>(root)
            .unwrap()
            .preedit_paragraph_for_test()
            .unwrap();
        assert!(
            !Rc::ptr_eq(&moved, &edited),
            "changed composition must invalidate its paragraph"
        );
        assert_eq!(edited.text_byte_len(), "別候補".len());
    });
}

#[test]
fn dispatching_one_window_preserves_other_windows_pending_layout() {
    on_main(|| {
        let window = |id| WindowId::from_raw(std::num::NonZeroU64::new(id).unwrap());
        let mut a = Fixture::for_window(window(0x8301));
        let mut b = Fixture::for_window(window(0x8302));
        let event = openapp_platform::input_recipe::MouseMove {
            pos: openapp_geo::space::Point::new(170.0, 20.0),
            modifiers: Modifiers::NONE,
        }
        .build();
        // Both windows begin with an 80px leaf. Each must retain its own owed
        // layout when the other runtime drains shared signal notifications.
        a.width.set(220.0);
        b.width.set(260.0);
        a.runtime.dispatch_event(&event);
        let a_bounds = *a
            .received
            .borrow()
            .last()
            .expect("window A hit its expanded leaf");
        assert!((a_bounds.size.width - 220.0).abs() < 0.01);
        // No extra write, explicit layout, preparation, tick, or paint rescues B.
        b.runtime.dispatch_event(&event);
        let b_bounds = *b
            .received
            .borrow()
            .last()
            .expect("window A must not consume window B's pending layout");
        assert!((b_bounds.size.width - 260.0).abs() < 0.01);
        assert_eq!(a.runtime.last_resolved_cursor(), CursorIcon::Pointer);
        assert_eq!(b.runtime.last_resolved_cursor(), CursorIcon::Pointer);
    });
}

#[test]
fn preparing_after_root_removal_is_inert() {
    on_main(|| {
        let mut f = Fixture::new();
        let root = f.runtime.root().unwrap();
        let count = f.prepares.get();
        f.runtime.remove_widget(root);
        f.runtime.prepare_geometry();
        f.runtime.drain_drop_queue_for_test_support();
        assert!(f.runtime.root().is_none());
        f.runtime.prepare_geometry();
        f.runtime.prepare_geometry();
        assert_eq!(
            f.prepares.get(),
            count,
            "removed widgets cannot be prepared again"
        );
    });
}

#[test]
fn mapping_publication_during_a_flush_preserves_the_other_windows_new_layout() {
    struct Mapped(openapp_widget::Mapping);
    impl Renderable for Mapped {
        fn paint(&self, _: &mut PaintCtx<'_>, _: Rect) {}
    }
    impl Widget for Mapped {
        fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
            Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
        }
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }
        fn mapping(&self) -> openapp_widget::Mapping {
            self.0.clone()
        }
    }
    on_main(|| {
        let window = |id| WindowId::from_raw(std::num::NonZeroU64::new(id).unwrap());
        let mut b = Fixture::for_window(window(0x8312));
        let mut a = Runtime::new(window(0x8311));
        let input = a.scope_run(|| Signal::new(0.0f32));
        let armed = Rc::new(Cell::new(false));
        let source = input.clone();
        let width = b.width.clone();
        let ready = armed.clone();
        let mapping = openapp_widget::Mapping::new().transform(
            openapp_widget::MappingValue::computed(move |_| {
                let x = source.get();
                if ready.replace(false) {
                    width.set(260.0);
                }
                openapp_geo::Affine::translate(x, 0.0)
            }),
        );
        let (root, _) = a.insert_dyn_scoped(Box::new(Mapped(mapping)));
        a.set_root(root);
        a.layout(Size {
            width: 400.0,
            height: 80.0,
        });
        openapp_signals::SignalRuntime::flush();
        Runtime::clear_pending_signal_dirty();
        armed.set(true);
        input.set(1.0);
        a.flush_signals();
        assert!(
            !armed.get(),
            "actual mapping publication executed during owner application"
        );
        assert_eq!(b.width.peek(), 260.0);
        assert!(
            openapp_signals::SignalRuntime::owner_has_pending_widget_dirty(0x8312),
            "A's consumer cannot erase work its mapping wrote for B"
        );
        b.runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::space::Point::new(170.0, 20.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        let bounds = *b
            .received
            .borrow()
            .last()
            .expect("B hit its newly expanded leaf");
        assert!((bounds.size.width - 260.0).abs() < 0.01);
        assert_eq!(b.runtime.last_resolved_cursor(), CursorIcon::Pointer);
    });
}
