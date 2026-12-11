//! Real Palette mount identity and synchronous dismiss data across composition.
use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{headless::HeadlessHarness, Key, Modifiers, MouseButton};
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::{
    crossfade_from, dynamic, for_each, Popup, PopupDismissReason, PopupId, Runtime, WidgetApp,
};
use openapp_widgets::{column, CommandPalette};
use openapp_widgets_testkit::on_main;
use std::{cell::RefCell, rc::Rc};

const VIEW: Size = Size {
    width: 800.0,
    height: 600.0,
};
type State = (
    openapp_signals::ReadSignal<String>,
    openapp_signals::ReadSignal<Option<usize>>,
);
type PaletteFixture = (
    HeadlessHarness<WidgetApp>,
    Signal<bool>,
    Signal<u32>,
    Rc<RefCell<Vec<State>>>,
);

#[derive(Clone, Copy)]
enum Composition {
    Dynamic,
    ForEach,
    CrossFade,
}
fn fixture() -> PaletteFixture {
    composed_fixture(Composition::Dynamic)
}
fn composed_fixture(composition: Composition) -> PaletteFixture {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();

    let open = Signal::new(false);
    let rebuild = Signal::new(0);
    let observed = Rc::new(RefCell::new(Vec::new()));
    let visibility = open.clone();
    let generation = rebuild.clone();
    let states = observed.clone();
    let app = WidgetApp::new_once(move || {
        let make_palette = move |_: &u32| {
            let palette = CommandPalette::new(visibility.clone()).items(Signal::new(vec![
                String::from("Beta"),
                String::from("Banana"),
                String::from("Other"),
            ]));
            states
                .borrow_mut()
                .push((palette.query_signal(), palette.cursor_signal()));
            palette
        };
        match composition {
            Composition::Dynamic => WidgetApp::root(column().child(dynamic(generation, (), {
                let build = make_palette;
                move |key, _| build(key)
            }))),
            Composition::ForEach => WidgetApp::root(column().child(for_each(
                move || vec![generation.get()],
                |key: &u32| *key,
                make_palette,
            ))),
            Composition::CrossFade => {
                WidgetApp::root(column().child(crossfade_from(generation, make_palette)))
            }
        }
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = VIEW;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(h.open_popup_count(), 0);
    (h, open, rebuild, observed)
}
fn runtime(h: &HeadlessHarness<WidgetApp>) -> &Runtime {
    h.app()
        .runtime(h.app().primary_window())
        .expect("receiving runtime")
}
fn popup(h: &HeadlessHarness<WidgetApp>) -> PopupId {
    runtime(h)
        .popup_stack_topmost_id()
        .expect("one live Palette popup")
}
fn descendant(runtime: &Runtime, root: WidgetId, name: &str) -> WidgetId {
    let arena = runtime.arena();
    let matches: Vec<_> = runtime
        .descendants(root)
        .into_iter()
        .filter(|id| {
            arena
                .get(*id)
                .is_some_and(|widget| widget.type_name() == name)
        })
        .collect();
    assert_eq!(matches.len(), 1, "exactly one {name} in the tested subtree");
    matches[0]
}
fn edit(h: &mut HeadlessHarness<WidgetApp>, state: &State) {
    h.dispatch_event(
        &openapp_platform::input_recipe::TextInput {
            text: String::from("b"),
        }
        .build(),
    );
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        state.0.peek(),
        "b",
        "the actual focused field must edit the query"
    );
    h.dispatch_event(&{
        let __w606_input_0 = Key::ArrowDown;
        let key: Key = __w606_input_0;
        openapp_platform::input_recipe::KeyDown {
            key,
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build()
    });
    SignalRuntime::flush();
    assert_eq!(
        state.1.peek(),
        Some(1),
        "the actual row navigation makes reset observable"
    );
}

#[test]
fn an_open_palette_keeps_popup_and_body_identity_through_dynamic_remint() {
    on_main(|| {
        let (mut h, open, rebuild, states) = fixture();
        open.set(true);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(h.open_popup_count(), 1);
        let original_popup = popup(&h);
        let original_body = descendant(runtime(&h), original_popup.widget_id(), "PaletteBody");
        let original_host = descendant(runtime(&h), runtime(&h).root().unwrap(), "CommandPalette");
        let state = states.borrow()[0].clone();
        edit(&mut h, &state);
        rebuild.set(1);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            states.borrow().len(),
            2,
            "the enclosing Dynamic really minted a second host"
        );
        let host = descendant(runtime(&h), runtime(&h).root().unwrap(), "CommandPalette");
        assert_ne!(host, original_host);
        assert_eq!(
            h.open_popup_count(),
            1,
            "a host remint must not duplicate the still-open Palette"
        );
        assert_eq!(
            popup(&h),
            original_popup,
            "the bound popup identity survives its transient host"
        );
        assert_eq!(
            descendant(runtime(&h), popup(&h).widget_id(), "PaletteBody"),
            original_body,
            "the live editing body is retained, not silently closed and reopened"
        );
        assert_eq!(state.0.peek(), "b", "remint must not reset the live query");
        assert_eq!(
            state.1.peek(),
            Some(1),
            "remint must not reset live selection"
        );
        open.set(false);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            h.open_popup_count(),
            0,
            "the replacement host closes the same mounted popup"
        );
    });
}

#[test]
fn mounted_palette_dismissal_resets_query_and_selection_before_its_observer() {
    on_main(|| {
        for reason in [
            PopupDismissReason::Escape,
            PopupDismissReason::OutsideClick,
            PopupDismissReason::Programmatic,
        ] {
            let (mut h, open, _, states) = fixture();
            open.set(true);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let state = states.borrow()[0].clone();
            edit(&mut h, &state);
            let id = popup(&h);
            let dismissed = runtime(&h)
                .widget::<Popup>(id.widget_id())
                .expect("actual mounted Popup")
                .dismissed();
            let observations = Rc::new(RefCell::new(Vec::new()));
            let output = observations.clone();
            let query = state.0.clone();
            let selected = state.1.clone();
            let visibility = open.clone();
            let _subscription = dismissed.subscribe(move |reason| {
                output.borrow_mut().push((
                    *reason,
                    visibility.peek(),
                    query.peek(),
                    selected.peek(),
                ));
            });
            match reason {
                PopupDismissReason::Escape => {
                    h.dispatch_event(&{
                        let __w606_input_0 = Key::Escape;
                        let key: Key = __w606_input_0;
                        openapp_platform::input_recipe::KeyDown {
                            key,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build()
                    });
                }
                PopupDismissReason::OutsideClick => {
                    h.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: Point::new(0.0, 0.0),
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                }
                PopupDismissReason::Programmatic => {
                    open.set(false);
                    {
                        let __w606_frame_count: u64 = 1;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                }
                _ => unreachable!(),
            }
            // Escape/outside dispatch must reset synchronously, before this
            // explicit event-delivery flush. Programmatic close uses its frame.
            assert!(!open.peek());
            assert!(
                state.0.peek().is_empty(),
                "query reset is part of the dismiss relay"
            );
            assert_eq!(
                state.1.peek(),
                None,
                "selection reset is part of the dismiss relay"
            );
            assert_eq!(h.open_popup_count(), 0);
            SignalRuntime::flush();
            assert_eq!(
                *observations.borrow(),
                [(reason, false, String::new(), None)]
            );
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            assert_eq!(
                h.open_popup_count(),
                0,
                "the next reconcile must not reopen or duplicate dismissal"
            );
            assert_eq!(observations.borrow().len(), 1);
            open.set(true);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            assert_eq!(h.open_popup_count(), 1);
            assert_ne!(popup(&h), id, "a later open builds a fresh popup");
            h.dispatch_event(
                &openapp_platform::input_recipe::TextInput {
                    text: String::from("b"),
                }
                .build(),
            );
            SignalRuntime::flush();
            assert_eq!(
                state.0.peek(),
                "b",
                "the reopened embedded field owns focus and receives typing"
            );
        }
    });
}

#[test]
fn mounted_palette_anchor_tracks_resize_before_and_after_host_remint() {
    on_main(|| {
        let (mut h, open, rebuild, states) = fixture();
        open.set(true);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        capture_palette_resize(&mut h, "initial-800x600", VIEW, None);
        assert_eq!(h.open_popup_count(), 1);
        let original = popup(&h);
        for (index, view) in [
            Size {
                width: 1000.0,
                height: 300.0,
            },
            Size {
                width: 1200.0,
                height: 280.0,
            },
        ]
        .into_iter()
        .enumerate()
        {
            if index == 1 {
                rebuild.set(1);
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                assert_eq!(
                    states.borrow().len(),
                    2,
                    "the second resize follows an actual host remint"
                );
                assert_eq!(h.open_popup_count(), 1);
                assert_eq!(popup(&h), original);
            }
            h.resize(view);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            capture_palette_resize(
                &mut h,
                if index == 0 {
                    "resize-1000x300"
                } else {
                    "remint-resize-1200x280"
                },
                view,
                Some(original),
            );
            let rect = h
                .widget_bounds(original.widget_id())
                .expect("the retained popup has committed geometry");
            assert_eq!(
                rect.size.width, 600.0,
                "the fixture's fitting stock Palette width is unchanged"
            );
            assert_eq!(rect.origin.x, (view.width - rect.size.width) * 0.5,
                "the mounted body follows the current committed viewport, including a replacement host");
            assert_eq!(
                rect.origin.y,
                (view.height * 0.25).min(80.0),
                "the staged vertical anchor follows the current viewport"
            );
        }
    });
}

fn assert_composed_remint_keeps_editing_body(composition: Composition) {
    let (mut h, open, rebuild, states) = composed_fixture(composition);
    open.set(true);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let original = popup(&h);
    let body = descendant(runtime(&h), original.widget_id(), "PaletteBody");
    let host = descendant(runtime(&h), runtime(&h).root().unwrap(), "CommandPalette");
    let state = states.borrow()[0].clone();
    edit(&mut h, &state);
    rebuild.set(1);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        states.borrow().len(),
        2,
        "the keyed composition built a replacement Palette"
    );
    if matches!(composition, Composition::CrossFade) {
        assert!(
            runtime(&h).arena().get(host).is_some(),
            "outgoing host stays resident during the actual fade"
        );
        let root = runtime(&h).root().unwrap();
        let arena = runtime(&h).arena();
        let count = runtime(&h)
            .descendants(root)
            .into_iter()
            .filter(|id| {
                arena
                    .get(*id)
                    .is_some_and(|widget| widget.type_name() == "CommandPalette")
            })
            .count();
        assert_eq!(
            count, 2,
            "incoming and retired outgoing hosts really coexist"
        );
        assert!(
            runtime(&h).has_active_animations(),
            "the retained outgoing subtree has not finished fading"
        );
    } else {
        assert!(
            runtime(&h).arena().get(host).is_none(),
            "the replaced ForEach key leaves the real arena"
        );
        assert_ne!(
            descendant(runtime(&h), runtime(&h).root().unwrap(), "CommandPalette"),
            host
        );
    }
    assert_eq!(
        h.open_popup_count(),
        1,
        "a replacement host never mounts a second Palette"
    );
    assert_eq!(popup(&h), original);
    assert_eq!(
        descendant(runtime(&h), original.widget_id(), "PaletteBody"),
        body
    );
    assert_eq!(state.0.peek(), "b");
    assert_eq!(state.1.peek(), Some(1));
    // Exercise the live body, not only stored Signal values, after host replacement.
    h.dispatch_event(
        &openapp_platform::input_recipe::TextInput {
            text: String::from("a"),
        }
        .build(),
    );
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        state.0.peek(),
        "ba",
        "retained search-field focus still edits the retained body"
    );
    if matches!(composition, Composition::CrossFade) {
        h.advance(std::time::Duration::from_secs(1));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            runtime(&h).arena().get(host).is_none(),
            "normal fade completion releases the outgoing host"
        );
        assert_eq!(h.open_popup_count(), 1);
        assert_eq!(popup(&h), original);
    }
    open.set(false);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(h.open_popup_count(), 0);
}

#[test]
fn an_open_palette_keeps_its_editing_body_through_foreach_key_replacement() {
    on_main(|| assert_composed_remint_keeps_editing_body(Composition::ForEach));
}

#[test]
fn an_open_palette_keeps_its_editing_body_while_crossfade_hosts_coexist() {
    on_main(|| {
        let preferences = openapp_style::AccessibilityPreferences::signal();
        struct Restore(openapp_style::AccessibilityPreferences);
        impl Drop for Restore {
            fn drop(&mut self) {
                openapp_style::AccessibilityPreferences::set_system_for_test(self.0);
            }
        }
        let _restore = Restore(preferences.peek());
        let mut current = preferences.peek();
        current.reduce_motion = false;
        openapp_style::AccessibilityPreferences::set_system_for_test(current);
        assert_composed_remint_keeps_editing_body(Composition::CrossFade);
    });
}

/// Export only the already-rendered measured frame. No tick, flush, event or
/// additional layout is performed; every original assertion follows unchanged.
fn capture_palette_resize(
    h: &mut HeadlessHarness<WidgetApp>,
    name: &str,
    viewport: Size,
    expected_popup: Option<PopupId>,
) {
    use std::io::Write;
    let Some(directory) = std::env::var_os("OPENAPP_W401_PALETTE_CAPTURE_DIR") else {
        return;
    };
    let directory = std::path::PathBuf::from(directory);
    std::fs::create_dir_all(&directory).expect("Palette capture directory");
    let id = expected_popup.or_else(|| runtime(h).popup_stack_topmost_id());
    let rect = id.and_then(|id| h.widget_bounds(id.widget_id()));
    let (width, height) = h.physical_size();
    let metadata = serde_json::json!({
        "case": name, "format": "RGBA8888", "alpha": "Premul",
        "width": width, "height": height,
        "viewport": [viewport.width, viewport.height],
        "frame_index": h.last_frame().map(|frame| frame.frame_index),
        "popup_count": h.open_popup_count(),
        "popup_widget_id": id.map(|id| id.widget_id().raw().get()),
        "popup_rect": rect.map(|rect| [rect.origin.x, rect.origin.y, rect.size.width, rect.size.height]),
    });
    let rgba = h.framebuffer_rgba();
    assert_eq!(
        rgba.len(),
        width as usize * height as usize * 4,
        "explicit RGBA8888 readback size"
    );
    let write_new = |extension: &str, bytes: &[u8]| {
        let path = directory.join(format!("{name}.{extension}"));
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap_or_else(|error| panic!("preserve capture {}: {error}", path.display()));
        file.write_all(bytes).expect("write Palette capture");
    };
    write_new("rgba", &rgba);
    write_new(
        "json",
        &serde_json::to_vec_pretty(&metadata).expect("Palette capture metadata"),
    );
}
