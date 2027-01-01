#![forbid(unsafe_code)]
use openapp_geo::{Point, Size};
use openapp_model::{
    ListModel, Page, PageLimits, PagedListModel, Selection, SelectionMode, VecModel,
};
use openapp_platform::{headless::HeadlessHarness, Key};
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_widget::{Sizable, Widget, WidgetApp};
use openapp_widgets::*;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
type Harness = HeadlessHarness<WidgetApp>;
#[derive(Clone)]
struct Asset {
    id: u32,
    title: String,
}
fn assets(count: u32) -> Vec<Asset> {
    (0..count)
        .map(|id| Asset {
            id,
            title: format!("Asset {id:03}"),
        })
        .collect()
}
fn dump(h: &mut Harness, name: &str) {
    if let Some(dir) = std::env::var_os("OPENAPP_COLLECTION_FRAMES") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        h.snapshot().write_png(&dir.join(format!("{name}.png")));
        std::fs::write(
            dir.join(format!("{name}.ax.txt")),
            format!("{:#?}", h.ax_walk()),
        )
        .unwrap();
    }
}
#[test]
fn native_tiles_preserve_editor_composition_through_append_reflow_and_scroll_out() {
    openapp_widgets_testkit::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let model = Rc::new(VecModel::from(assets(100_000)));
        let input = model.clone();
        let selection = Signal::new(Selection::new(SelectionMode::MultipleWithModifier));
        let draft = Signal::new("draft".to_owned());
        let note = draft.clone();
        let editor = Rc::new(RefCell::new(None));
        let out = editor.clone();
        let rows = Rc::new(RefCell::new(None));
        let row_out = rows.clone();
        let scroll = ScrollController::new();
        let controller = scroll.clone();
        let minted = Rc::new(Cell::new(0));
        let built = minted.clone();
        let app = WidgetApp::new_once(move || {
            let view = collection_view(
                input,
                selection,
                |a| a.id,
                move |item, _| -> Box<dyn Widget> {
                    built.set(built.get() + 1);
                    let first = item.get().unwrap().id == 0;
                    let title = item.clone();
                    let mut tile = column().gap(8.0).child(text::text_fn(move || {
                        title.get().map_or_else(String::new, |a| a.title)
                    }));
                    if first {
                        let field =
                            text_field_bound(note.clone()).accessibility_label("Tile draft");
                        *out.borrow_mut() = Some(field.handle());
                        tile = tile.child(field.build());
                    } else {
                        tile = tile.child(text("A native tile"));
                    }
                    Box::new(container().padding(10.0).body(tile))
                },
            )
            .tile_size(150.0, 130.0, 12.0)
            .scroll(controller)
            .accessibility_label("Asset gallery");
            *row_out.borrow_mut() = Some(view.item_rows_for_test());
            WidgetApp::root(view)
        });
        let mut h = Harness::new(
            app,
            Size {
                width: 900.0,
                height: 480.0,
            },
        );
        h.tick_until_presented();
        let rows = rows.borrow().as_ref().unwrap().clone();
        let field = editor.borrow().as_ref().unwrap().clone();
        let id = field.widget_id();
        let tile = rows.row_of(&0).unwrap();
        let count = minted.get();
        assert!(count < 80);
        h.click_label("Tile draft");
        field.select(1..3);
        h.compose("あ", None);
        assert!(field.composition_range().is_some());
        let caret = field.selection_signal().get();
        let append_started = std::time::Instant::now();
        model.push(Asset {
            id: 100_000,
            title: "New arrival".into(),
        });
        h.tick_until_presented();
        if let Some(dir) = std::env::var_os("OPENAPP_COLLECTION_FRAMES") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("gallery-work.json"), format!(
                "{{\"records\":100001,\"initial_native_mints\":{},\"mints_after_append\":{},\"append_and_eight_frames_us\":{}}}\n",
                count, minted.get(), append_started.elapsed().as_micros())).unwrap();
        }
        assert_eq!(minted.get(), count);
        assert_eq!(rows.row_of(&0), Some(tile));
        assert_eq!(field.widget_id(), id);
        assert_eq!(h.focused_widget(), id);
        assert_eq!(field.selection_signal().get(), caret);
        assert!(field.composition_range().is_some());
        dump(&mut h, "gallery-wide-editing");
        h.resize(Size {
            width: 430.0,
            height: 480.0,
        });
        h.tick_until_presented();
        assert_eq!(rows.row_of(&0), Some(tile));
        assert_eq!(h.focused_widget(), id);
        assert!(field.composition_range().is_some());
        dump(&mut h, "gallery-narrow-editing");
        scroll.scroll_to(openapp_geo::space::Point::new(0.0, 4000.0));
        h.tick_until_presented();
        assert_eq!(rows.row_of(&0), Some(tile));
        assert_eq!(h.focused_widget(), id);
        assert!(field.composition_range().is_some());
        let mut children = Vec::new();
        rows.children(&mut children);
        assert!(children.len() < 50);
        h.commit("あ");
        assert!(draft.peek().contains('あ'));
    });
}
#[test]
fn gallery_grid_selection_geometry_rtl_and_reflow_anchor_agree() {
    openapp_widgets_testkit::on_main(|| {
        let model = Rc::new(VecModel::from(assets(200)));
        let input = model.clone();
        let selected = Signal::new(Selection::new(SelectionMode::MultipleWithModifier));
        let source = selected.clone();
        let scroll = ScrollController::new();
        let controller = scroll.clone();
        let rows = Rc::new(RefCell::new(None));
        let out = rows.clone();
        let app = WidgetApp::new_once(move || {
            let view = collection_view(
                input,
                source,
                |a| a.id,
                |item, _| text::text_fn(move || item.get().unwrap().title),
            )
            .tile_size(150.0, 120.0, 12.0)
            .row_enabled(|asset| asset.id != 3)
            .scroll(controller)
            .accessibility_label("Assets");
            *out.borrow_mut() = Some(view.item_rows_for_test());
            WidgetApp::root(view)
        });
        let mut h = Harness::new(
            app,
            Size {
                width: 800.0,
                height: 420.0,
            },
        );
        h.tick_until_presented();
        let rows = rows.borrow().as_ref().unwrap().clone();
        let rect = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .native_allocation_for_test(rows.row_of(&0).unwrap())
            .unwrap();
        h.click_at(Point::new(rect.origin.x + 20.0, rect.origin.y + 80.0));
        assert!(selected.peek().contains(&0));
        h.press_key(Key::ArrowRight);
        h.tick_until_presented();
        assert!(selected.peek().contains(&1));
        h.press_key(Key::ArrowDown);
        h.tick_until_presented();
        assert!(selected.peek().contains(&5));
        let publication = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .publish_full_ax_tree();
        assert!(publication
            .accesskit()
            .nodes
            .iter()
            .any(|(_, node)| format!("{:?}", node.role()) == "Grid"));
        let cells: Vec<_> = h
            .ax_walk()
            .into_iter()
            .filter(|hit| hit.node.role == openapp_a11y::AxRole::Cell)
            .collect();
        assert!(!cells.is_empty());
        assert!(cells
            .iter()
            .all(|hit| hit.actions.press != hit.node.state.disabled));
        let disabled = cells
            .iter()
            .find(|hit| hit.node.state.disabled)
            .unwrap()
            .target;
        let win = h.window_id();
        let before_disabled_action = selected.peek();
        assert!(h
            .app_mut()
            .runtime_mut(win)
            .unwrap()
            .ax_enqueue_action(disabled, openapp_platform::AxGesture::Press));
        h.tick_until_presented();
        assert_eq!(
            selected.peek(),
            before_disabled_action,
            "the wire queue accepts delivery, but the live disabled binding refuses activation"
        );
        let target = cells
            .iter()
            .find(|hit| hit.node.state.row_index == Some(0) && hit.node.state.col_index == Some(2))
            .unwrap()
            .target;
        let win = h.window_id();
        assert!(h
            .app_mut()
            .runtime_mut(win)
            .unwrap()
            .ax_enqueue_action(target, openapp_platform::AxGesture::Press));
        h.tick_until_presented();
        assert!(selected.peek().contains(&2));
        let mut shift = openapp_platform::Modifiers::NONE;
        shift.shift = true;
        for _ in 0..2 {
            h.raw_key(Key::ArrowDown, true, shift, None);
            h.raw_key(Key::ArrowDown, false, shift, None);
            h.tick_until_presented();
        }
        assert_eq!(selected.peek().anchor(), Some(&2));
        assert_eq!(selected.peek().current(), Some(&10));
        // The range from 2 to 10 leaves out the disabled 3.
        assert!(!selected.peek().contains(&3));
        assert_eq!(selected.peek().len(), 8);
        let mut accelerator = openapp_platform::Modifiers::NONE;
        accelerator.ctrl = !cfg!(target_os = "macos");
        accelerator.cmd = cfg!(target_os = "macos");
        accelerator.accelerator = true;
        for key in [Key::ArrowRight, Key::ArrowLeft] {
            h.raw_key(key.clone(), true, accelerator, None);
            h.raw_key(key, false, accelerator, None);
            h.tick_until_presented();
            assert_eq!(selected.peek().len(), 8);
        }
        assert_eq!(selected.peek().current(), Some(&10));
        let publication = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .publish_full_ax_tree();
        let focused = publication
            .accesskit()
            .nodes
            .iter()
            .find(|(id, _)| *id == publication.accesskit().focus)
            .unwrap();
        assert_eq!(format!("{:?}", focused.1.role()), "Cell");
        dump(&mut h, "gallery-selected");
        scroll.scroll_to(openapp_geo::space::Point::new(0.0, 1320.0));
        h.tick_until_presented();
        h.resize(Size {
            width: 400.0,
            height: 420.0,
        });
        h.tick_until_presented();
        assert!(
            (scroll.offset_signal().peek().y - 2640.0).abs() < 3.0,
            "{:?}",
            scroll.offset_signal().peek()
        );
        model.move_item(40, 70);
        h.resize(Size {
            width: 600.0,
            height: 420.0,
        });
        h.tick_until_presented();
        assert!(
            (scroll.offset_signal().peek().y - 3036.0).abs() < 3.0,
            "reflow follows the old leading key through a simultaneous move: {:?}",
            scroll.offset_signal().peek()
        );
        let win = h.window_id();
        h.app_mut()
            .set_layout_direction(win, openapp_geo::LayoutDirection::Rtl);
        h.tick_until_presented();
        dump(&mut h, "gallery-rtl-scrolled");
    });
}
#[test]
fn paging_queries_retry_refresh_and_scope_retirement_use_one_task_owner() {
    openapp_widgets_testkit::on_main(|| {
        openapp_async::install_spawner(openapp_async::tokio_spawner());
        let owner = SignalScope::new();
        let model = Rc::new(PagedListModel::new(|v: &u32| *v, PageLimits::default()));
        let fail = Rc::new(Cell::new(true));
        let failure = fail.clone();
        let requests = Rc::new(RefCell::new(Vec::new()));
        let out = requests.clone();
        let paging = PagedCollection::new(&owner, 10u32, model.clone(), move |r| {
            out.borrow_mut().push((r.query, r.continuation));
            let fail = failure.replace(false);
            async move {
                if fail {
                    Err("offline".to_owned())
                } else {
                    Ok(Page::new(
                        vec![r.query + r.continuation.unwrap_or(0)],
                        if r.continuation.is_none() {
                            Some(1u32)
                        } else {
                            None
                        },
                    ))
                }
            }
        });
        let drain = || {
            for _ in 0..8 {
                openapp_async::try_drain_main_thread_queue();
                SignalRuntime::flush();
            }
        };
        assert!(paging.load_more());
        assert!(!paging.load_more());
        drain();
        assert_eq!(
            paging.phase_signal().peek(),
            openapp_widget::TaskPhase::Failed
        );
        assert_eq!(model.len(), 0);
        assert!(paging.retry());
        drain();
        assert_eq!(model.item(0), Some(10));
        assert!(paging.load_more());
        drain();
        assert_eq!(model.item(1), Some(11));
        assert!(model.exhausted());
        assert!(paging.refresh());
        assert_eq!(model.len(), 2);
        drain();
        assert_eq!(model.len(), 1);
        assert!(paging.set_query(20));
        assert_eq!(model.len(), 0);
        drain();
        assert_eq!(model.item(0), Some(20));
        drop(owner);
        assert!(!paging.load_more());
        assert_eq!(
            paging.phase_signal().peek(),
            openapp_widget::TaskPhase::Retired
        );
        assert_eq!(
            *requests.borrow(),
            vec![
                (10, None),
                (10, None),
                (10, Some(1)),
                (10, None),
                (20, None)
            ]
        );
    });
}
#[test]
fn infinite_scroll_bounds_empty_autofill_and_has_native_retry_and_status() {
    openapp_widgets_testkit::on_main(|| {
        openapp_async::install_spawner(openapp_async::tokio_spawner());
        let owner = SignalScope::new();
        let model = Rc::new(PagedListModel::new(|v: &u32| *v, PageLimits::default()));
        let calls = Rc::new(Cell::new(0));
        let count = calls.clone();
        let paging = PagedCollection::new(&owner, (), model.clone(), move |request| {
            count.set(count.get() + 1);
            async move {
                Ok::<_, String>(Page::new(
                    Vec::new(),
                    Some(request.continuation.unwrap_or(0u32) + 1),
                ))
            }
        });
        let app = WidgetApp::new_once(move || {
            let list = list_view(model, |v, _| text(v.to_string())).height(300.0);
            WidgetApp::root(infinite_scroll(list, paging))
        });
        let mut h = Harness::new(
            app,
            Size {
                width: 700.0,
                height: 420.0,
            },
        );
        h.tick_until_presented();
        assert_eq!(calls.get(), 1);
        dump(&mut h, "paging-empty-paused");
        h.click_label("Resume automatic loading");
        h.tick_until_presented();
        assert_eq!(calls.get(), 2);
        h.click_label("Load more");
        h.tick_until_presented();
        assert_eq!(calls.get(), 3);
        assert!(format!("{:?}", h.ax_walk()).contains("loaded"));
    });
}

#[test]
fn short_pages_have_a_bounded_autofill_without_a_request_storm() {
    openapp_widgets_testkit::on_main(|| {
        openapp_async::install_spawner(openapp_async::tokio_spawner());
        let owner = SignalScope::new();
        let model = Rc::new(PagedListModel::new(|v: &u32| *v, PageLimits::default()));
        let calls = Rc::new(Cell::new(0));
        let out = calls.clone();
        let paging = PagedCollection::new(&owner, 0u32, model.clone(), move |r| {
            out.set(out.get() + 1);
            async move {
                let id = r.continuation.unwrap_or(0u32);
                Ok::<_, String>(Page::new(vec![r.query * 100 + id], Some(id + 1)))
            }
        });
        let commands = paging.clone();
        let app = WidgetApp::new_once(move || {
            let list = list_view(model, |v, _| text(format!("Record {v}"))).height(300.0);
            WidgetApp::root(infinite_scroll(list, paging))
        });
        let mut h = Harness::new(
            app,
            Size {
                width: 700.0,
                height: 420.0,
            },
        );
        h.tick_until_presented();
        h.tick_until_presented();
        assert_eq!(calls.get(), 3, "first page plus two autofill pages");
        dump(&mut h, "paging-bounded-autofill");
        h.click_label("Load more");
        h.tick_until_presented();
        assert_eq!(calls.get(), 4);
        assert!(commands.set_query(1));
        h.tick_until_presented();
        h.tick_until_presented();
        assert_eq!(
            calls.get(),
            7,
            "a new query gets a fresh bounded autofill allowance"
        );
        assert_eq!(commands.model().len(), 3);
    });
}

#[test]
fn native_loading_failure_retry_and_refresh_keep_the_accepted_page() {
    openapp_widgets_testkit::on_main(|| {
        openapp_async::install_spawner(openapp_async::tokio_spawner());
        let owner = SignalScope::new();
        let model = Rc::new(PagedListModel::new(|v: &u32| *v, PageLimits::default()));
        let gate = Rc::new(Cell::new(false));
        let wake = Rc::new(RefCell::new(None::<std::task::Waker>));
        let fail = Rc::new(Cell::new(true));
        let (ready, waiter, failure) = (gate.clone(), wake.clone(), fail.clone());
        let paging = PagedCollection::new(&owner, (), model.clone(), move |_| {
            let (ready, waiter) = (ready.clone(), waiter.clone());
            let fail = failure.replace(false);
            std::future::poll_fn(move |cx| {
                if !ready.get() {
                    *waiter.borrow_mut() = Some(cx.waker().clone());
                    return std::task::Poll::Pending;
                }
                std::task::Poll::Ready(if fail {
                    Err("offline".to_owned())
                } else {
                    Ok(Page::<_, u32>::new(vec![10, 11, 12], None).with_total(Some(3)))
                })
            })
        });
        let controller = paging.clone();
        let source = model.clone();
        let app = WidgetApp::new_once(move || {
            let list = list_view(source, |v, _| text(format!("Record {v}"))).height(280.0);
            WidgetApp::root(infinite_scroll(list, paging).manual(true))
        });
        let mut h = Harness::new(
            app,
            Size {
                width: 800.0,
                height: 400.0,
            },
        );
        h.tick_until_presented();
        assert!(controller.pending_signal().peek());
        dump(&mut h, "paging-loading");
        gate.set(true);
        wake.borrow_mut().take().unwrap().wake();
        h.tick_until_presented();
        assert_eq!(
            controller.phase_signal().peek(),
            openapp_widget::TaskPhase::Failed
        );
        dump(&mut h, "paging-retry");
        h.click_label("Retry");
        h.tick_until_presented();
        assert_eq!(model.len(), 3);
        dump(&mut h, "paging-exhausted");
        fail.set(true);
        assert!(controller.refresh());
        h.tick_until_presented();
        assert_eq!(
            controller.phase_signal().peek(),
            openapp_widget::TaskPhase::Failed
        );
        assert_eq!(model.len(), 3);
        dump(&mut h, "paging-refresh-retry");
        h.click_label("Retry");
        h.tick_until_presented();
        assert_eq!(
            controller.phase_signal().peek(),
            openapp_widget::TaskPhase::Succeeded
        );
        assert_eq!(model.len(), 3);
        drop(h);
        assert_eq!(model.len(), 3);
    });
}

#[test]
fn replacing_unpolled_query_a_b_a_runs_only_latest_snapshot() {
    openapp_widgets_testkit::on_main(|| {
        openapp_async::install_spawner(openapp_async::tokio_spawner());
        let owner = SignalScope::new();
        let calls = Rc::new(RefCell::new(Vec::new()));
        let out = calls.clone();
        let model = Rc::new(PagedListModel::new(|v: &u32| *v, PageLimits::default()));
        let paging = PagedCollection::new(&owner, 1u32, model.clone(), move |r| {
            out.borrow_mut().push(r.query);
            async move { Ok::<_, String>(Page::<_, u32>::new(vec![r.query], None)) }
        });
        paging.load_more();
        paging.set_query(2);
        paging.set_query(1);
        for _ in 0..8 {
            openapp_async::try_drain_main_thread_queue();
            SignalRuntime::flush();
        }
        assert_eq!(*calls.borrow(), vec![1]);
        assert_eq!(model.item(0), Some(1));
        assert_eq!(model.len(), 1);
    });
}

#[test]
fn rolling_pages_protect_native_composition_then_evict_with_stable_list_and_tile_anchors() {
    openapp_widgets_testkit::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        for tiled in [false, true] {
            let model = Rc::new(
                PagedListModel::new(
                    |a: &Asset| a.id,
                    PageLimits::default()
                        .max_items(300)
                        .max_pages(3)
                        .max_page_items(100),
                )
                .retention(openapp_model::PageRetention::EvictOldest),
            );
            for start in [0, 100, 200] {
                model
                    .admit(
                        &model.request_next().unwrap(),
                        Page::new(
                            assets(100)
                                .into_iter()
                                .map(|mut a| {
                                    a.id += start;
                                    a.title = format!("Asset {:03}", a.id);
                                    a
                                })
                                .collect(),
                            Some(start + 100),
                        ),
                    )
                    .unwrap();
            }
            let selection = Signal::new(Selection::single(0u32));
            let selected = selection.clone();
            let draft = Signal::new("draft".to_owned());
            let note = draft.clone();
            let editor = Rc::new(RefCell::new(None));
            let out = editor.clone();
            let rows = Rc::new(RefCell::new(None));
            let row_out = rows.clone();
            let scroll = ScrollController::new();
            let controller = scroll.clone();
            let input = model.clone();
            let app = WidgetApp::new_once(move || {
                let mut view = ListView::new_live(input, move |item, _| -> Box<dyn Widget> {
                    let key = item.get().unwrap().id;
                    if key == 0 {
                        let field =
                            text_field_bound(note.clone()).accessibility_label("Retained draft");
                        *out.borrow_mut() = Some(field.handle());
                        Box::new(field.build())
                    } else {
                        Box::new(text::text_fn(move || {
                            item.get().map_or_else(String::new, |a| a.title)
                        }))
                    }
                })
                .selection(selected, |a| a.id)
                .row_height(30.0)
                .scroll(controller)
                .accessibility_label("Rolling records");
                if tiled {
                    view = view.tile_size(150.0, 80.0, 10.0);
                }
                *row_out.borrow_mut() = Some(view.item_rows_for_test());
                WidgetApp::root(view)
            });
            let mut h = Harness::new(
                app,
                Size {
                    width: 600.0,
                    height: 300.0,
                },
            );
            h.tick_until_presented();
            h.click_label("Retained draft");
            h.compose("あ", None);
            h.tick_until_presented();
            let field = editor.borrow().as_ref().unwrap().clone();
            let id = field.widget_id();
            scroll.scroll_to(openapp_geo::space::Point::new(0.0, 6300.0));
            h.tick_until_presented();
            let page = || {
                Page::new(
                    (300..400)
                        .map(|id| Asset {
                            id,
                            title: format!("Asset {id:03}"),
                        })
                        .collect(),
                    Some(400),
                )
            };
            let ticket = model.request_next().unwrap();
            assert_eq!(
                model.admit(&ticket, page()),
                Err(openapp_model::PageAdmissionError::RetentionBlocked)
            );
            assert_eq!(model.item(0).unwrap().id, 0);
            assert_eq!(h.focused_widget(), id);
            assert!(field.composition_range().is_some());
            dump(
                &mut h,
                if tiled {
                    "rolling-grid-pinned"
                } else {
                    "rolling-list-pinned"
                },
            );
            h.commit("あ");
            assert!(draft.peek().contains('あ'));
            h.press_key(Key::Escape);
            h.tick_until_presented();
            scroll.scroll_to(openapp_geo::space::Point::new(0.0, 6300.0));
            h.tick_until_presented();
            let offset = scroll.offset_signal().peek().y;
            let columns = if tiled { 3 } else { 1 };
            let pitch = if tiled { 90.0 } else { 30.0 };
            let leading = (offset / pitch).floor() as u32 * columns;
            let name = format!("Asset {leading:03}");
            let before = h
                .ax_walk()
                .into_iter()
                .find(|hit| hit.node.name.as_deref() == Some(name.as_str()))
                .unwrap()
                .bounds
                .unwrap();
            let receipt = model
                .admit(&ticket, page())
                .expect("offscreen rows release their page guards");
            assert_eq!(
                (receipt.evicted, receipt.loaded, receipt.retained),
                (100, 400, 300)
            );
            h.tick_until_presented();
            assert!(
                !selection.peek().contains(&0),
                "eviction uses canonical vanished-key cleanup"
            );
            let after = h
                .ax_walk()
                .into_iter()
                .find(|hit| hit.node.name.as_deref() == Some(name.as_str()))
                .unwrap()
                .bounds
                .unwrap();
            assert!(
                (before.origin.y - after.origin.y).abs() < 1.0,
                "anchor {before:?} -> {after:?}"
            );
            assert!(scroll.offset_signal().peek().y < offset);
            assert!(rows.borrow().as_ref().unwrap().row_of(&0).is_none());
            dump(
                &mut h,
                if tiled {
                    "rolling-grid-evicted"
                } else {
                    "rolling-list-evicted"
                },
            );
        }
    });
}

#[test]
fn rolling_footer_explains_blocked_retention_and_retry_after_scrolling_releases_it() {
    openapp_widgets_testkit::on_main(|| {
        openapp_async::install_spawner(openapp_async::tokio_spawner());
        let owner = SignalScope::new();
        let model = Rc::new(
            PagedListModel::new(
                |v: &u32| *v,
                PageLimits::default()
                    .max_items(300)
                    .max_pages(3)
                    .max_page_items(100),
            )
            .retention(openapp_model::PageRetention::EvictOldest),
        );
        for start in [0, 100, 200] {
            model
                .admit(
                    &model.request_next().unwrap(),
                    Page::new((start..start + 100).collect(), Some(start + 100)),
                )
                .unwrap();
        }
        let gate = Rc::new(Cell::new(false));
        let ready = gate.clone();
        let waiter = Rc::new(RefCell::new(None::<std::task::Waker>));
        let wake = waiter.clone();
        let paging = PagedCollection::new(&owner, (), model.clone(), move |request| {
            let (ready, wake) = (ready.clone(), wake.clone());
            std::future::poll_fn(move |cx| {
                if !ready.get() {
                    *wake.borrow_mut() = Some(cx.waker().clone());
                    return std::task::Poll::Pending;
                }
                let start = request.continuation.unwrap_or(0);
                std::task::Poll::Ready(Ok::<_, String>(Page::new(
                    (start..start + 100).collect(),
                    Some(start + 100),
                )))
            })
        });
        let commands = paging.clone();
        let input = model.clone();
        let scroll = ScrollController::new();
        let controller = scroll.clone();
        let viewport = scroll.clone();
        let app = WidgetApp::new_once(move || {
            let list = ListView::new_live(input, |item, _| {
                text::text_fn(move || {
                    item.get()
                        .map_or_else(String::new, |v| format!("Record {v}"))
                })
            })
            .selection(Signal::new(Selection::single(0)), |v| *v)
            .row_height(30.0)
            .scroll(controller);
            WidgetApp::root(infinite_scroll_with(list, paging, scroll).manual(true))
        });
        let mut h = Harness::new(
            app,
            Size {
                width: 800.0,
                height: 400.0,
            },
        );
        h.tick_until_presented();
        assert!(commands.pending_signal().peek());
        gate.set(true);
        waiter.borrow_mut().take().unwrap().wake();
        h.tick_until_presented();
        assert!(matches!(
            commands.state_signal().peek(),
            openapp_widget::TaskState::Failed(PageError::Admission(
                openapp_model::PageAdmissionError::RetentionBlocked
            ))
        ));
        assert!(h.ax_walk().iter().any(|hit| hit
            .node
            .name
            .as_ref()
            .is_some_and(|s| s.contains("Retained records are still in use"))));
        dump(&mut h, "rolling-retention-blocked");
        viewport.scroll_to(openapp_geo::space::Point::new(0.0, 6300.0));
        h.tick_until_presented();
        h.click_label("Retry");
        h.tick_until_presented();
        assert_eq!(
            commands.phase_signal().peek(),
            openapp_widget::TaskPhase::Succeeded
        );
        assert_eq!(
            (model.loaded_items(), model.len(), model.discarded_items()),
            (400, 300, 100)
        );
        assert!(h
            .ax_walk()
            .iter()
            .any(|hit| hit.node.name.as_ref().is_some_and(|s| s
                .replace(['\u{2068}', '\u{2069}'], "")
                .contains("300 retained in this window"))));
        dump(&mut h, "rolling-retention-retried");
    });
}

#[test]
fn gallery_window_and_geometry_share_the_scrollbar_width_at_a_column_boundary() {
    openapp_widgets_testkit::on_main(|| {
        let scroll = ScrollController::new();
        let controller = scroll.clone();
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(
                collection_view(
                    VecModel::from(assets(200)),
                    Signal::new(Selection::new(SelectionMode::MultipleWithModifier)),
                    |a| a.id,
                    |item, _| text::text_fn(move || item.get().unwrap().title),
                )
                .tile_size(150.0, 120.0, 12.0)
                .scroll(controller),
            )
        });
        let mut h = Harness::new(
            app,
            Size {
                width: 640.0,
                height: 300.0,
            },
        );
        h.tick_until_presented();
        let third = h
            .ax_walk()
            .into_iter()
            .find(|hit| hit.node.name.as_deref() == Some("Asset 003"))
            .unwrap()
            .bounds
            .unwrap();
        assert!(
            third.origin.y >= 120.0,
            "the reserved scrollbar leaves three columns"
        );
        scroll.scroll_to(openapp_geo::space::Point::new(0.0, 1320.0));
        h.tick_until_presented();
        let first = h
            .ax_walk()
            .into_iter()
            .find(|hit| hit.node.name.as_deref() == Some("Asset 030"))
            .expect("the band must include the geometry's leading row")
            .bounds
            .unwrap();
        assert!(first.origin.y.abs() < 1.0, "{first:?}");
        dump(&mut h, "rolling-grid-column-boundary");
    });
}

#[test]
fn native_variable_rows_measure_content_retain_editors_and_align_grid_peers() {
    openapp_widgets_testkit::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        for tiled in [false, true] {
            let model = Rc::new(VecModel::from(
                (0..60)
                    .map(|id| Asset {
                        id,
                        title: format!(
                            "Card {id:03}\n{}",
                            "Native wrapped content. ".repeat(if id == 1 {
                                if tiled {
                                    10
                                } else {
                                    35
                                }
                            } else {
                                1 + (id % 4) as usize
                            })
                        ),
                    })
                    .collect::<Vec<_>>(),
            ));
            let input = model.clone();
            let draft = Signal::new("draft".to_owned());
            let note = draft.clone();
            let editor = Rc::new(RefCell::new(None));
            let out = editor.clone();
            let rows = Rc::new(RefCell::new(None));
            let mounted = rows.clone();
            let app = WidgetApp::new_once(move || {
                let mut view = ListView::new_live(input, move |item, _| {
                    let id = item.get().unwrap().id;
                    let mut body = column()
                        .gap(4.0)
                        .child(text::text_fn(move || item.get().unwrap().title).fill_cross());
                    if id == 0 {
                        let field =
                            text_field_bound(note.clone()).accessibility_label("Variable draft");
                        *out.borrow_mut() = Some(field.handle());
                        body = body.child(field.build());
                    }
                    body
                })
                .selection(Signal::new(Selection::single(0)), |a| a.id);
                if tiled {
                    view = view.tile_size(150.0, 64.0, 12.0);
                }
                view = view.variable_height(64.0);
                *mounted.borrow_mut() = Some(view.item_rows_for_test());
                WidgetApp::root(view)
            });
            let mut h = Harness::new(
                app,
                Size {
                    width: 600.0,
                    height: 420.0,
                },
            );
            for _ in 0..24 {
                h.tick();
            }
            let rows = rows.borrow().as_ref().unwrap().clone();
            let rect = |h: &Harness, key| {
                h.app()
                    .runtime(h.window_id())
                    .unwrap()
                    .native_allocation_for_test(rows.row_of(&key).unwrap())
                    .unwrap()
            };
            let first = rect(&h, 0);
            let second = rect(&h, 1);
            if tiled {
                assert!((first.size.height - second.size.height).abs() < 1.0);
                assert!(second.size.height > 100.0);
            } else {
                assert!(
                    second.size.height > first.size.height * 1.5,
                    "{first:?}, {second:?}"
                );
                assert!(second.origin.y >= first.origin.y + first.size.height - 0.5);
            }
            let field = editor.borrow().as_ref().unwrap().clone();
            h.click_label("Variable draft");
            h.compose("あ", None);
            let id = field.widget_id();
            let caret = field.selection_signal().peek();
            let row = rows.row_of(&0).unwrap();
            model.update(
                0,
                Asset {
                    id: 0,
                    title: format!(
                        "Card 000\n{}",
                        "New larger paragraph. ".repeat(if tiled { 14 } else { 50 })
                    ),
                },
            );
            for _ in 0..24 {
                h.tick();
            }
            assert_eq!(rows.row_of(&0), Some(row));
            assert_eq!(h.focused_widget(), id);
            assert_eq!(field.selection_signal().peek(), caret);
            assert!(field.composition_range().is_some());
            assert!(rect(&h, 0).size.height > first.size.height);
            for hit in h.ax_walk() {
                let Some(name) = hit.node.name.as_deref() else {
                    continue;
                };
                let Some(key) = name
                    .strip_prefix("Card ")
                    .and_then(|s| s.split_whitespace().next())
                    .and_then(|s| s.parse::<u32>().ok())
                else {
                    continue;
                };
                if rows.row_of(&key).is_some() {
                    let band = rect(&h, key);
                    if let Some(content) = hit.bounds {
                        assert!(
                            content.size.height <= band.size.height + 0.5,
                            "native content exceeds measured row {key}: {content:?} vs {band:?}"
                        );
                    }
                }
            }
            dump(
                &mut h,
                if tiled {
                    "variable-grid-editing"
                } else {
                    "variable-list-editing"
                },
            );
            if tiled {
                let win = h.window_id();
                h.app_mut()
                    .set_layout_direction(win, openapp_geo::LayoutDirection::Rtl);
                h.resize(Size {
                    width: 430.0,
                    height: 620.0,
                });
                for _ in 0..24 {
                    h.tick();
                }
                assert_eq!(rows.row_of(&0), Some(row));
                assert_eq!(h.focused_widget(), id);
                assert!(field.composition_range().is_some());
                let first = rect(&h, 0);
                let second = rect(&h, 1);
                assert!(
                    first.origin.x > second.origin.x,
                    "RTL uses the same measured grid geometry"
                );
                assert!((first.size.height - second.size.height).abs() < 1.0);
                dump(&mut h, "variable-grid-rtl-reflow");
            }
            let stable = rows.row_of(&0);
            for _ in 0..24 {
                h.tick();
            }
            assert_eq!(
                rows.row_of(&0),
                stable,
                "idle measurement must preserve native rows"
            );
            h.commit("あ");
            assert!(draft.peek().contains('あ'));
            let grown = rect(&h, 0).size.height;
            model.update(
                0,
                Asset {
                    id: 0,
                    title: "Card 000\nShort content".into(),
                },
            );
            for _ in 0..24 {
                h.tick();
            }
            assert!(
                rect(&h, 0).size.height < grown,
                "native floors must shrink as well as grow"
            );
            assert_eq!(rows.row_of(&0), Some(row));
            assert_eq!(h.focused_widget(), id);
            assert!(draft.peek().contains('あ'));
        }
    });
}

#[test]
fn backward_loading_uses_the_existing_owner_retry_and_preserves_a_measured_anchor() {
    openapp_widgets_testkit::on_main(|| {
        openapp_async::install_spawner(openapp_async::tokio_spawner());
        let owner = SignalScope::new();
        let model = Rc::new(PagedListModel::new(
            |a: &Asset| a.id,
            PageLimits::default().max_page_items(20),
        ));
        let requests = Rc::new(RefCell::new(Vec::new()));
        let seen = requests.clone();
        let fail = Rc::new(Cell::new(true));
        let failure = fail.clone();
        let paging = PagedCollection::new(
            &owner,
            (),
            model.clone(),
            move |request: openapp_model::PageRequest<(), u32>| {
                seen.borrow_mut().push((request.side, request.continuation));
                let failed =
                    request.side == openapp_model::PageSide::Before && failure.replace(false);
                async move {
                    if failed {
                        return Err("offline".to_owned());
                    }
                    let start = match (request.side, request.continuation) {
                        (openapp_model::PageSide::Before, Some(end)) => end - 20,
                        (_, Some(start)) => start,
                        _ => 100,
                    };
                    Ok(Page::new(
                        (start..start + 20)
                            .map(|id| Asset {
                                id,
                                title: format!(
                                    "Message {id:03}\n{}",
                                    "Native history content. ".repeat(1 + (id % 4) as usize)
                                ),
                            })
                            .collect(),
                        Some(start + 20),
                    )
                    .with_previous((start > 0).then_some(start)))
                }
            },
        );
        let commands = paging.clone();
        let input = model.clone();
        let scroll = ScrollController::new();
        let controller = scroll.clone();
        let app = WidgetApp::new_once(move || {
            let list = ListView::new_live(input, |item, _| {
                text::text_fn(move || item.get().unwrap().title).fill_cross()
            })
            .selection(
                Signal::new(Selection::new(SelectionMode::MultipleWithModifier)),
                |a| a.id,
            )
            .variable_height(64.0)
            .scroll(controller);
            WidgetApp::root(infinite_scroll_with(list, paging, scroll).manual(true))
        });
        let mut h = Harness::new(
            app,
            Size {
                width: 520.0,
                height: 420.0,
            },
        );
        for _ in 0..24 {
            h.tick();
        }
        let message = h
            .ax_walk()
            .into_iter()
            .find(|hit| {
                hit.node
                    .name
                    .as_ref()
                    .is_some_and(|s| s.starts_with("Message 103"))
            })
            .unwrap();
        let before = message.bounds.unwrap();
        let id = format!("{:?}", message.target);
        h.click_label("Load earlier");
        h.tick_until_presented();
        assert_eq!(
            commands.phase_signal().peek(),
            openapp_widget::TaskPhase::Failed
        );
        assert!(h
            .ax_walk()
            .iter()
            .any(|hit| hit.node.name.as_deref() == Some("Retry earlier records")));
        dump(&mut h, "backward-retry");
        h.click_label("Retry earlier records");
        for _ in 0..24 {
            h.tick();
        }
        assert_eq!(model.item(0).unwrap().id, 80);
        assert_eq!(model.loaded_items(), 40);
        let message = h
            .ax_walk()
            .into_iter()
            .find(|hit| {
                hit.node
                    .name
                    .as_ref()
                    .is_some_and(|s| s.starts_with("Message 103"))
            })
            .unwrap();
        assert_eq!(format!("{:?}", message.target), id);
        assert!(
            (message.bounds.unwrap().origin.y - before.origin.y).abs() < 1.0,
            "prepend must preserve the measured anchor"
        );
        assert_eq!(
            requests.borrow().as_slice(),
            &[
                (openapp_model::PageSide::After, None),
                (openapp_model::PageSide::Before, Some(100)),
                (openapp_model::PageSide::Before, Some(100))
            ]
        );
        dump(&mut h, "backward-loaded");
    });
}

#[test]
fn earlier_empty_pages_pause_and_query_replacement_retires_the_same_request() {
    openapp_widgets_testkit::on_main(|| {
        openapp_async::install_spawner(openapp_async::tokio_spawner());
        let owner = SignalScope::new();
        let model = Rc::new(PagedListModel::new(|v: &u32| *v, PageLimits::default()));
        let requests = Rc::new(RefCell::new(Vec::new()));
        let seen = requests.clone();
        let paging = PagedCollection::new(
            &owner,
            0u32,
            model.clone(),
            move |request: openapp_model::PageRequest<u32, u32>| {
                seen.borrow_mut().push((request.query, request.side));
                async move {
                    if request.query == 0 && request.side == openapp_model::PageSide::Before {
                        Ok::<_, String>(Page::new(vec![], Some(10)).with_previous(Some(8)))
                    } else {
                        Ok(Page::new(vec![request.query + 10], None).with_previous(Some(9)))
                    }
                }
            },
        );
        assert!(paging.load_more());
        assert!(
            !paging.load_before(),
            "one in-flight request across both directions"
        );
        for _ in 0..8 {
            openapp_async::try_drain_main_thread_queue();
            SignalRuntime::flush();
        }
        assert_eq!(model.item(0), Some(10));
        assert!(paging.load_before());
        for _ in 0..8 {
            openapp_async::try_drain_main_thread_queue();
            SignalRuntime::flush();
        }
        assert!(!paging.automatic_allowed_signal().peek());
        assert_eq!(model.len(), 1);
        assert!(paging.load_before());
        assert!(paging.set_query(20));
        for _ in 0..8 {
            openapp_async::try_drain_main_thread_queue();
            SignalRuntime::flush();
        }
        assert_eq!(model.item(0), Some(30));
        assert_eq!(paging.side_signal().peek(), openapp_model::PageSide::After);
        drop(owner);
        assert!(!paging.load_before());
        assert!(!paging.load_more());
        assert!(requests.borrow().len() <= 4);
    });
}

#[test]
fn backward_prefetch_requires_fresh_upward_motion_and_keeps_the_beginning_control() {
    openapp_widgets_testkit::on_main(|| {
        openapp_async::install_spawner(openapp_async::tokio_spawner());
        let owner = SignalScope::new();
        let model = Rc::new(PagedListModel::new(
            |a: &Asset| a.id,
            PageLimits::default().max_page_items(20),
        ));
        let calls = Rc::new(RefCell::new(Vec::new()));
        let seen = calls.clone();
        let paging = PagedCollection::new(
            &owner,
            (),
            model.clone(),
            move |r: openapp_model::PageRequest<(), u32>| {
                seen.borrow_mut().push(r.side);
                async move {
                    let start = if r.side == openapp_model::PageSide::Before {
                        0
                    } else {
                        20
                    };
                    Ok::<_, String>(
                        Page::new(
                            (start..start + 20)
                                .map(|id| Asset {
                                    id,
                                    title: format!("Entry {id}"),
                                })
                                .collect(),
                            (start == 0).then_some(20),
                        )
                        .with_previous((start > 0).then_some(20))
                        .with_total(Some(40)),
                    )
                }
            },
        );
        let input = model.clone();
        let scroll = ScrollController::new();
        let controller = scroll.clone();
        let app = WidgetApp::new_once(move || {
            let list =
                ListView::new_live(input, |a, _| text::text_fn(move || a.get().unwrap().title))
                    .selection(Signal::new(Selection::single(20)), |a| a.id)
                    .row_height(40.0)
                    .scroll(controller);
            WidgetApp::root(infinite_scroll_with(list, paging, scroll).autofill_pages(1))
        });
        let mut h = Harness::new(
            app,
            Size {
                width: 520.0,
                height: 420.0,
            },
        );
        h.tick_until_presented();
        assert_eq!(*calls.borrow(), vec![openapp_model::PageSide::After]);
        let header = h
            .ax_walk()
            .into_iter()
            .find(|hit| hit.node.name.as_deref() == Some("Load earlier"))
            .unwrap()
            .target;
        openapp_widgets_testkit::wheel(&mut h, Point::new(100.0, 150.0), 0.0, 180.0);
        h.tick_until_presented();
        assert_eq!(calls.borrow().len(), 1);
        openapp_widgets_testkit::wheel(&mut h, Point::new(100.0, 150.0), 0.0, -100.0);
        h.tick_until_presented();
        assert_eq!(
            *calls.borrow(),
            vec![
                openapp_model::PageSide::After,
                openapp_model::PageSide::Before
            ]
        );
        assert!(model.beginning());
        let final_header = h
            .ax_walk()
            .into_iter()
            .find(|hit| hit.node.name.as_deref() == Some("Load earlier"))
            .unwrap();
        assert_eq!(
            format!("{:?}", header),
            format!("{:?}", final_header.target)
        );
        assert!(final_header.node.state.disabled);
        for _ in 0..32 {
            h.tick();
        }
        assert_eq!(calls.borrow().len(), 2, "no idle reverse request loop");
        dump(&mut h, "backward-beginning");
    });
}
