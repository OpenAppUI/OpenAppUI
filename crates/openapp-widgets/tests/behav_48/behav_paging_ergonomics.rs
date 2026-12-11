//! Paged collections without plumbing: the query is a binding whose write
//! starts the new query, an infinite scroll takes a scrollable that carries
//! its own controller, and a model request names what it asks for.
use openapp_geo::Size;
use openapp_model::{ListModel, Page, PageLimits, PagedListModel};
use openapp_signals::{SignalRuntime, SignalScope};
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::*;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
fn drain() {
    for _ in 0..8 {
        openapp_async::try_drain_main_thread_queue();
        SignalRuntime::flush();
    }
}

#[test]
fn writing_the_query_binding_starts_the_new_query() {
    openapp_widgets_testkit::on_main(|| {
        openapp_async::install_spawner(openapp_async::tokio_spawner());
        let owner = SignalScope::new();
        let model = Rc::new(PagedListModel::<u32, u32, u32>::new(
            |v: &u32| *v,
            PageLimits::default(),
        ));
        let asked = Rc::new(RefCell::new(Vec::new()));
        let log = asked.clone();
        let paging = PagedCollection::new(&owner, 10u32, model.clone(), move |r| {
            log.borrow_mut().push(r.query);
            async move { Ok::<_, String>(Page::new(vec![r.query], None)) }
        });
        assert!(paging.load_more());
        drain();
        assert_eq!(model.item(0), Some(10));
        let query = paging.query_binding();
        assert_eq!(query.peek(), 10);
        query.set(20);
        assert_eq!(model.len(), 0, "the old query's records are discarded");
        drain();
        assert_eq!(model.item(0), Some(20));
        assert_eq!(*asked.borrow(), vec![10, 20]);
        assert_eq!(paging.query_signal().peek(), 20);
        assert_eq!(query.peek(), 20);
    });
}

#[test]
fn infinite_scroll_takes_a_list_that_carries_its_controller() {
    openapp_widgets_testkit::on_main(|| {
        openapp_async::install_spawner(openapp_async::tokio_spawner());
        let owner = SignalScope::new();
        let model = Rc::new(PagedListModel::new(|v: &u32| *v, PageLimits::default()));
        let calls = Rc::new(Cell::new(0));
        let count = calls.clone();
        let paging = PagedCollection::new(&owner, (), model.clone(), move |r| {
            count.set(count.get() + 1);
            let start = r.continuation.unwrap_or(0u32);
            async move { Ok::<_, String>(Page::new((start..start + 5).collect(), Some(start + 5))) }
        });
        let app = WidgetApp::new_once(move || {
            let list = list_view(model, |v, _| text(v.to_string())).height(300.0);
            WidgetApp::root(infinite_scroll(list, paging))
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 600.0,
            height: 400.0,
        })
        .unpainted()
        .install(app);
        h.tick_until_presented();
        assert!(calls.get() >= 1, "the list's own viewport drives loading");
    });
}

#[test]
fn a_model_request_names_whether_it_continues_or_starts_over() {
    let model = PagedListModel::new(|v: &u32| *v, PageLimits::default());
    let first = model.request_next().unwrap();
    model
        .admit(&first, Page::new(vec![1, 2], Some(2u32)))
        .unwrap();
    let next = model.request_next().unwrap();
    assert_eq!(next.continuation(), Some(2));
    let over = model.request_first().unwrap();
    assert_eq!(over.continuation(), None);
}
