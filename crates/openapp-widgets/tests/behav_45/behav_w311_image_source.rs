//! Approved reactive-source door and stale-completion matrix. No sleeps or
//! network: a controlled Spawner delivers file-URL completions in chosen order.
use crate::common::on_main;
use openapp_async::{LocalBoxFuture, Spawner};
use openapp_geo::{Size, WidgetId};
use openapp_layout::AlignItems;
use openapp_paint::{test_support::MockPainter, ImageSource};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{Runtime, Sizable, Widget};
use openapp_widgets::{column, ImageWidget};
use std::{cell::RefCell, sync::Arc};
const VIEW: Size = Size {
    width: 240.0,
    height: 240.0,
};
#[derive(Default)]
pub(super) struct Deliveries(RefCell<Vec<Box<dyn FnOnce() + Send>>>);
impl Spawner for Deliveries {
    fn spawn_local(&self, f: LocalBoxFuture<'static, ()>) {
        openapp_async::noop_spawner().spawn_local(f);
    }
    fn spawn_blocking(&self, f: Box<dyn FnOnce() + Send>) {
        self.0.borrow_mut().push(f);
    }
}
/// The spawner double, shared the way `openapp_async::install_spawner` takes it.
/// The spawner slot is thread-local, so an `Arc` around this `!Sync` double
/// (its queue is a `RefCell`) never crosses a thread.
#[allow(clippy::arc_with_non_send_sync)]
pub(super) fn deliveries() -> Arc<Deliveries> {
    Arc::new(Deliveries::default())
}
impl Deliveries {
    pub(super) fn deliver(&self, index: usize) {
        let f = self.0.borrow_mut().remove(index);
        f();
        openapp_async::drain_main_thread_queue();
    }
    fn len(&self) -> usize {
        self.0.borrow().len()
    }
}
fn bytes(w: u32, h: u32) -> ImageSource {
    ImageSource::Bytes(Arc::from(
        openapp_paint::test_support::fixtures::sample_png_bytes(w, h, [30, 150, 220, 255]),
    ))
}
fn file(dir: &std::path::Path, name: &str, w: u32, h: u32) -> ImageSource {
    let path = dir.join(name);
    std::fs::write(
        &path,
        openapp_paint::test_support::fixtures::sample_png_bytes(w, h, [30, 150, 220, 255]),
    )
    .unwrap();
    ImageSource::file_url(&path).unwrap()
}
fn mount(source: Signal<ImageSource>) -> (Runtime, WidgetId) {
    let mut rt = Runtime::new(WindowId::MAIN);
    let root = rt.scope_run(|| -> Box<dyn Widget> {
        Box::new(
            column()
                .width(240.0)
                .height(240.0)
                .align(AlignItems::Start)
                .child(ImageWidget::new(source).width(96.0)),
        )
    });
    let (id, _) = rt.insert_dyn_scoped(root);
    rt.set_root(id);
    tick(&mut rt);
    let id = rt
        .bounds_snapshot_for_test()
        .into_iter()
        .find(|(id, _)| {
            rt.arena()
                .get(*id)
                .is_some_and(|w| w.type_name() == "Image")
        })
        .unwrap()
        .0;
    (rt, id)
}
fn tick(rt: &mut Runtime) {
    rt.tick(&[], VIEW, &mut MockPainter::new());
}
fn assert_size(rt: &Runtime, id: WidgetId, height: f32) {
    let r = rt
        .bounds_snapshot_for_test()
        .into_iter()
        .find(|(i, _)| *i == id)
        .unwrap()
        .1;
    assert!(
        (r.size.width - 96.0).abs() < 0.1 && (r.size.height - height).abs() < 0.1,
        "current image source must determine 96x{height}, got {:?}",
        r.size
    );
}
#[test]
fn a_signal_source_changes_intrinsic_geometry() {
    on_main(|| {
        let source = Signal::new(bytes(48, 24));
        let (mut rt, id) = mount(source.clone());
        assert_size(&rt, id, 48.0);
        source.set(bytes(24, 48));
        tick(&mut rt);
        assert_size(&rt, id, 192.0);
    });
}
#[test]
fn newer_url_completion_wins_when_older_url_finishes_last() {
    on_main(|| {
        let q = deliveries();
        openapp_async::install_spawner(q.clone());
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_widgets::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_widgets::url_image_loader"])
                .expect("reset after fixture teardown")
        };
        let dir = tempfile::tempdir().unwrap();
        let a = file(dir.path(), "a.png", 48, 24);
        let b = file(dir.path(), "b.png", 24, 48);
        let source = Signal::new(a);
        let (mut rt, id) = mount(source.clone());
        assert_eq!(q.len(), 1);
        source.set(b);
        tick(&mut rt);
        assert_eq!(q.len(), 2, "both identities requested");
        q.deliver(1);
        tick(&mut rt);
        assert_size(&rt, id, 192.0);
        let trace = openapp_trace::TestSubscriber::install();
        q.deliver(0);
        tick(&mut rt);
        assert_size(&rt, id, 192.0);
        assert_eq!(
            trace
                .subscriber()
                .records()
                .iter()
                .filter(|r| is_real_solve(r))
                .count(),
            0,
            "stale source completion must not schedule a layout of its replacement"
        );
    });
}
#[test]
fn late_url_completion_cannot_replace_synchronous_source() {
    on_main(|| {
        let q = deliveries();
        openapp_async::install_spawner(q.clone());
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_widgets::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_widgets::url_image_loader"])
                .expect("reset after fixture teardown")
        };
        let dir = tempfile::tempdir().unwrap();
        let source = Signal::new(file(dir.path(), "a.png", 48, 24));
        let (mut rt, id) = mount(source.clone());
        assert_eq!(q.len(), 1);
        source.set(bytes(24, 48));
        tick(&mut rt);
        assert_size(&rt, id, 192.0);
        q.deliver(0);
        tick(&mut rt);
        assert_size(&rt, id, 192.0);
    });
}
#[test]
fn late_url_completion_cannot_resurrect_a_broken_replacement() {
    on_main(|| {
        let q = deliveries();
        openapp_async::install_spawner(q.clone());
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_widgets::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_widgets::url_image_loader"])
                .expect("reset after fixture teardown")
        };
        let dir = tempfile::tempdir().unwrap();
        let source = Signal::new(file(dir.path(), "a.png", 48, 24));
        let (mut rt, id) = mount(source.clone());
        assert_eq!(q.len(), 1);
        source.set(ImageSource::Bytes(Arc::from(&b"broken"[..])));
        tick(&mut rt);
        assert_size(&rt, id, 0.0);
        q.deliver(0);
        tick(&mut rt);
        assert_size(&rt, id, 0.0);
    });
}

// layout::pass is the unconditional frame step, even on idle frames. Count
// actual engine solves so one delivery = one solve, idle/stale = zero solves.
pub(super) fn is_real_solve(r: &openapp_trace::TraceRecord) -> bool {
    r.name == "layout::solve"
        && matches!(r.kind, openapp_trace::TraceKind::SpanEnter)
        && r.fields
            .iter()
            .any(|(k, v)| k == "solve_skipped" && *v == openapp_trace::OwnedFieldValue::Bool(false))
}

#[test]
fn image_metadata_does_not_subscribe_the_enclosing_builder() {
    on_main(|| {
        use std::{cell::Cell, rc::Rc};
        let q = deliveries();
        openapp_async::install_spawner(q.clone());
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_widgets::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_widgets::url_image_loader"])
                .expect("reset after fixture teardown")
        };
        let dir = tempfile::tempdir().unwrap();
        let source = file(dir.path(), "builder.png", 48, 24);
        let builds = Rc::new(Cell::new(0));
        let image = Rc::new(RefCell::new(None));
        let build_count = builds.clone();
        let built_image = image.clone();
        let _builder = openapp_signals::guarded_root_effect(move || {
            build_count.set(build_count.get() + 1);
            *built_image.borrow_mut() = Some(ImageWidget::new(source.clone()));
        });
        assert_eq!(builds.get(), 1);
        let _ = image
            .borrow()
            .as_ref()
            .unwrap()
            .layout_style_resolved(&openapp_style::ComputedStyle::root_default());
        assert_eq!(q.len(), 1, "layout requests its own metadata");
        q.deliver(0);
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            builds.get(),
            1,
            "Image owns the source dependency; metadata must not rebuild its caller"
        );
        assert!(image.borrow().is_some());
    });
}

#[test]
fn url_request_waits_for_layout_so_the_app_can_choose_its_executor() {
    on_main(|| {
        let q = deliveries();
        openapp_async::install_spawner(q.clone());
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_widgets::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_widgets::url_image_loader"])
                .expect("reset after fixture teardown")
        };
        let dir = tempfile::tempdir().unwrap();
        let image = ImageWidget::new(file(dir.path(), "executor.png", 48, 24));
        assert_eq!(
            q.len(),
            0,
            "construction must leave executor selection to the app before its first frame"
        );
        let _ = image.layout_style();
        assert_eq!(
            q.len(),
            0,
            "container adoption reads declarations before executor selection"
        );
        let mut rt = Runtime::new(WindowId::MAIN);
        let root = rt.scope_run(|| -> Box<dyn Widget> { Box::new(column().child(image)) });
        let (id, _) = rt.insert_dyn_scoped(root);
        rt.set_root(id);
        assert_eq!(q.len(), 0, "adopting the image must not start a worker");
        tick(&mut rt);
        assert_eq!(q.len(), 1, "layout must request metadata before any paint");
        tick(&mut rt);
        assert_eq!(
            q.len(),
            1,
            "repeated layout reads must not duplicate a request"
        );
    });
}

#[test]
fn adopted_image_metadata_does_not_subscribe_the_enclosing_builder() {
    on_main(|| {
        let q = deliveries();
        openapp_async::install_spawner(q.clone());
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_widgets::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_widgets::url_image_loader"])
                .expect("reset after fixture teardown")
        };
        let dir = tempfile::tempdir().unwrap();
        let source = file(dir.path(), "adopted-builder.png", 48, 24);
        let builds = std::rc::Rc::new(std::cell::Cell::new(0));
        let build_count = builds.clone();
        let root = std::rc::Rc::new(RefCell::new(None));
        let built_root = root.clone();
        let mut rt = Runtime::new(WindowId::MAIN);
        let _builder = rt.scope_run(|| {
            openapp_signals::guarded_root_effect(move || {
                build_count.set(build_count.get() + 1);
                assert_eq!(
                    build_count.get(),
                    1,
                    "image metadata must not rerun the container builder"
                );
                *built_root.borrow_mut() = Some(column().child(ImageWidget::new(source.clone())));
            })
        });
        let (id, _) = rt.insert_dyn_scoped(Box::new(root.borrow_mut().take().unwrap()));
        rt.set_root(id);
        tick(&mut rt);
        assert_eq!(builds.get(), 1);
        assert_eq!(q.len(), 1);
        q.deliver(0);
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            builds.get(),
            1,
            "container adoption must not subscribe its builder to image metadata"
        );
    });
}
