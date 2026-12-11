//! du-06 — the DevTools **Accessibility** workspace: the published AX tree
//! (LEFT) + a node inspector with live actions (RIGHT), driving the inspected
//! window through the du-01 inspection bridge.
//!
//! OBSERVABLE (the genuine downstream effects the panes must produce — never a
//! pane setter or an `active_group`-index read):
//!
//!  (a) The tree lists ONE row per `ax_hits()` entry, in the SAME order; the
//!      synthetic tab items sit under the tab strip row (indent level +1),
//!      pinned via the tree pane's projected row model (the SAME projection its
//!      paint draws).
//!  (b) Clicking the "Increment" row makes the inspector read role = `button`,
//!      name = `Increment`, bounds == the snapshot bounds == `h.widget_bounds`
//!      of the inspected button.
//!  (c) `[Press]` fires `AxPerform{Press}` through the bridge → the inspected
//!      counter Signal is `1` after one inspected tick.
//!  (d) `[Focus]` on the "Name" row fires `AxPerform{Focus}` → the inspected
//!      window's `focused_widget()` is the text field.
//!  (e) `[Set value…]` "0.25" on the "Volume" row fires `AxPerform{SetValue}` →
//!      the slider's value Signal is `0.25` AND its knob pixel moved.
//!  (f) Up / Down on the tree moves the selection and the inspector follows.
//!  (g) Leaving the workspace turns the AX-snapshot demand OFF (`ax_snapshot()`
//!      stops refreshing — it goes empty and stays empty across further ticks).
//!  (h) Dumps of the Accessibility workspace at 1000×650 and 600×400 to
//!      `OPENAPP_DUMP_DIR/devtools/du-06/` (the one dump policy), looked at by the maker.
//!
//! RED before du-06 lands: the Accessibility workspace shows a PLACEHOLDER (or
//! the inert du-06 shell), so the tree lists no rows, the inspector shows no
//! node, and the action chips do not exist — every arm fails at its genuine
//! downstream precondition/assertion. GREEN through the `AxTreePane` snapshot
//! projection + roving selection + demand gate and the `AxInspectorPane`
//! kv-row projection + `AxPerform` action chips. AP#18: reverting the pane
//! wiring (keeping this witness) re-REDs every arm.
//!
//! Two-harness recipe (du-04 / du-05): the DevTools window (`hd`, hosting the
//! Accessibility panes) is a DIFFERENT `HeadlessHarness` from the inspected app
//! (`hi`); they share the process thread-local bridge. `hd` is built AS the
//! DevTools window (`WidgetApp::new_as` — the one identity door, card `w6-06a`,
//! card `w5-68`) beside the inspected `MAIN`, so the snapshot the panes read
//! is only ever the inspected tree. A bridge request is drained by whichever
//! `WidgetApp` ticks next (`hd` drops one addressed to a `MAIN` it does not
//! own), so a chip is clicked WITHOUT a trailing `hd` tick and `hi` is ticked
//! to apply it.
//!
//! DO NOT delete this file. DO NOT `#[ignore]`. DO NOT weaken/invert an
//! assertion. Registry: docs/build/devtools-upgrade/INDEX.md.

#![forbid(unsafe_code)]
#![cfg(all(feature = "devtools", feature = "widget-body"))]

use openapp_devtools::{
    install_devtools_with, AxInspectorPane, AxTreePane, DevToolsConfig, DevToolsRoot,
};
use openapp_geo::{Point, Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{AxTarget, Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_text::{install_default_text_model_registry_factory, EditHistory};
use openapp_widget::devtools_bridge::{self, InspectRequest};
use openapp_widget::Accessible as _;
use openapp_widget::WidgetApp;
use openapp_widgets::{button, column, segmented_control, text_field, Slider};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN_WIDE: Size = Size {
    width: 1000.0,
    height: 650.0,
};
const WIN_SMALL: Size = Size {
    width: 600.0,
    height: 400.0,
};
const WIN_INSPECTED: Size = Size {
    width: 300.0,
    height: 260.0,
};

// ─── Inspected app ──────────────────────────────────────────────────────────

/// Handles onto the inspected app's reactive state.
struct Fixture {
    count: Signal<u32>,
    volume: Signal<f32>,
}

/// Build the inspected `WidgetApp`: an "Increment" button (counter Signal), a
/// "Name" text field, a "Volume" slider (value Signal 0..1), and a three-tab
/// segmented control (synthetic Item hits).
fn build_inspected() -> (WidgetApp, Fixture) {
    let count: Signal<u32> = Signal::new(0);
    let volume: Signal<f32> = Signal::new(0.5);
    let tab: Signal<usize> = Signal::new(0);

    let count_body = count.clone();
    let count_click = count.clone();
    let volume_body = volume.clone();
    let tab_body = tab.clone();
    let app = WidgetApp::new_once(move || {
        let field = text_field(EditHistory::new(openapp_text::GapBuffer::new()))
            .accessibility_label("Name")
            .build();
        WidgetApp::root(
            column()
                .child(openapp_widgets::text!("Count: {}", count_body.get()))
                .child({
                    let increment = button("Increment");
                    let count = count_click.clone();
                    increment
                        .clicked()
                        .listen(move |_| count.update(|c| *c += 1));
                    increment
                })
                .child(field)
                .child(
                    Slider::new(volume_body.clone())
                        .range(0.0, 1.0)
                        .accessibility_label("Volume"),
                )
                .child(
                    segmented_control(tab_body.clone())
                        .segment(0usize, "One")
                        .segment(1usize, "Two")
                        .segment(2usize, "Three"),
                ),
        )
    });
    (app, Fixture { count, volume })
}
// ─── DevTools window (hd) ─────────────────────────────────────────────────────

/// The DevTools window's OWN identity beside the inspected `MAIN` (card
/// `w5-68`): `hd` is built as this window, so it never publishes into — or is
/// probed as — the inspected window. (The retired shim ran both apps as
/// `MAIN`; `hd`'s frames overwrote the inspected snapshot and the keyed
/// selection rightly dropped its key.)
const DEVTOOLS_RAW: u64 = 7;

fn devtools_window() -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(DEVTOOLS_RAW).expect("non-zero"))
}

fn is_devtools_window(window: WindowId) -> bool {
    window.raw().get() == DEVTOOLS_RAW
}

/// Mount a fresh `DevToolsRoot` at `size` and settle two frames.
fn mount_devtools(size: Size) -> HeadlessHarness<WidgetApp> {
    let _ = install_devtools_with(DevToolsConfig::default());
    install_default_text_model_registry_factory();
    let _ = openapp_widget::set_devtools_window_predicate(is_devtools_window);
    let root = openapp_widget::build_arena::paint_build(|| {
        DevToolsRoot::new_for_test(openapp_platform::WindowId::MAIN, devtools_window())
    });
    let app =
        openapp_devtools::in_instrument_palette(WidgetApp::new_as_once(devtools_window(), || {
            WidgetApp::root(root)
        }));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = size;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    let _ = h.tick();
    let _ = h.tick();
    h
}

/// Focus the DevToolsRoot so non-spatial KeyDowns route to it.
fn focus_root(h: &mut HeadlessHarness<WidgetApp>) {
    let window = h.window_id();
    let root = h
        .app()
        .runtime(window)
        .expect("the harness's runtime")
        .root()
        .expect("root mounted");
    h.app_mut()
        .runtime_mut(window)
        .expect("the harness's runtime")
        .set_focus(Some(root));
    let _ = h.tick();
}

/// Switch the DevTools rail to the Accessibility workspace (Cmd+Alt+5). This
/// fires the tree pane's demand effect (AX-snapshot demand ON).
fn goto_accessibility(h: &mut HeadlessHarness<WidgetApp>) {
    focus_root(h);
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: Key::Character("5".to_string()),
            modifiers: Modifiers::NONE
                .with_cmd(true)
                .with_alt(true)
                .with_accelerator(true),
            repeat: false,
        }
        .build(),
    );
    let _ = h.tick();
    let _ = h.tick();
    assert!(
        h.app()
            .runtime(h.window_id())
            .and_then(|runtime| runtime
                .find(openapp_platform::query::Query::type_name("AxTreePane"))
                .first()
                .copied())
            .is_some(),
        "du-06: Cmd+Alt+5 must mount the Accessibility workspace's AxTreePane"
    );
    assert!(
        h.app()
            .runtime(h.window_id())
            .and_then(|runtime| runtime
                .find(openapp_platform::query::Query::type_name("AxInspectorPane"))
                .first()
                .copied())
            .is_some(),
        "du-06: the Accessibility workspace must mount the AxInspectorPane"
    );
}

/// Build the inspected app + publish its AX tree into the shared snapshot cell.
fn inspected_published() -> (HeadlessHarness<WidgetApp>, Fixture) {
    let (app, fx) = build_inspected();
    let mut hi = HeadlessHarness::new(app, WIN_INSPECTED);
    {
        let __w606_frame_count: u64 = 2;
        let _ = hi.now();
        for _ in 0..__w606_frame_count {
            let _ = hi.tick();
        }
    };
    devtools_bridge::request(InspectRequest::AxSnapshot {
        window: WindowId::MAIN,
        enabled: true,
    });
    {
        let __w606_frame_count: u64 = 1;
        let _ = hi.now();
        for _ in 0..__w606_frame_count {
            let _ = hi.tick();
        }
    };
    (hi, fx)
}

/// The mounted (wide) `AxTreePane`, downcast so the witness reads its row model.
fn with_tree<R>(h: &HeadlessHarness<WidgetApp>, f: impl FnOnce(&AxTreePane) -> R) -> R {
    let rt = h
        .app()
        .runtime(h.window_id())
        .expect("the harness's runtime");
    let id = h
        .app()
        .runtime(h.window_id())
        .and_then(|runtime| {
            runtime
                .find(openapp_platform::query::Query::type_name("AxTreePane"))
                .first()
                .copied()
        })
        .expect("du-06: AxTreePane mounted");
    let arena = rt.arena();
    let w = arena.get(id).expect("AxTreePane arena node");
    let pane = (w as &dyn std::any::Any)
        .downcast_ref::<AxTreePane>()
        .expect("du-06: the mounted pane downcasts to AxTreePane");
    f(pane)
}

/// The mounted (wide) `AxInspectorPane`, downcast for the witness.
fn with_inspector<R>(h: &HeadlessHarness<WidgetApp>, f: impl FnOnce(&AxInspectorPane) -> R) -> R {
    let rt = h
        .app()
        .runtime(h.window_id())
        .expect("the harness's runtime");
    let id = h
        .app()
        .runtime(h.window_id())
        .and_then(|runtime| {
            runtime
                .find(openapp_platform::query::Query::type_name("AxInspectorPane"))
                .first()
                .copied()
        })
        .expect("du-06: AxInspectorPane mounted");
    let arena = rt.arena();
    let w = arena.get(id).expect("AxInspectorPane arena node");
    let pane = (w as &dyn std::any::Any)
        .downcast_ref::<AxInspectorPane>()
        .expect("du-06: the mounted pane downcasts to AxInspectorPane");
    f(pane)
}

/// The snapshot index of the first hit announced as `label`.
fn snapshot_index(label: &str) -> usize {
    devtools_bridge::ax_snapshot()
        .iter()
        .position(|h| h.announced_label.as_deref() == Some(label))
        .unwrap_or_else(|| panic!("du-06: the snapshot must list a `{label}` node"))
}

/// Select the tree row announced as `label` by clicking its centre (the
/// selection + armed target are written synchronously in the pane's
/// `handle`).
fn select_row(hd: &mut HeadlessHarness<WidgetApp>, label: &str) {
    let idx = snapshot_index(label);
    let center = with_tree(hd, |t| {
        t.row_center_for_test(idx)
            .unwrap_or_else(|| panic!("du-06: the tree must lay out the `{label}` row"))
    });
    let center = pane_native_point(hd, "AxTreePane", center);
    {
        let __w606_input_0 = &mut *hd;
        let __w606_input_1 = center;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;

        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build(),
        );
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build(),
        );
    };
}

/// Repaint the DevTools window, then tick the inspected app (which drains any
/// queued bridge request and re-publishes its tree).
fn repaint_hd_keep(hd: &mut HeadlessHarness<WidgetApp>, hi: &mut HeadlessHarness<WidgetApp>) {
    {
        let __w606_frame_count: u64 = 1;
        let _ = hd.now();
        for _ in 0..__w606_frame_count {
            let _ = hd.tick();
        }
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = hi.now();
        for _ in 0..__w606_frame_count {
            let _ = hi.tick();
        }
    };
}

fn dump(h: &mut HeadlessHarness<WidgetApp>, name: &str) {
    openapp_widgets_testkit::dump(h, &format!("devtools/du-06/{name}")).expect("scenario dump");
}

/// A coarse signature of the inspected slider's painted region (for "knob
/// pixel moved").
fn slider_signature(hi: &mut HeadlessHarness<WidgetApp>, rect: Rect) -> Vec<[u8; 4]> {
    let mut out = Vec::new();
    let mut x = rect.origin.x + 1.0;
    while x < rect.origin.x + rect.size.width - 1.0 {
        let y = rect.origin.y + rect.size.height * 0.5;
        out.push(hi.pixel_at_logical(x, y));
        x += 2.0;
    }
    out
}

/// Reset process-global inspection state before each `#[test]`.
fn reset() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_style::accessibility"])
            .expect("reset after fixture teardown")
    };
    openapp_widget::clear_devtools_window_predicate();
    install_default_text_model_registry_factory();
    // Clear any snapshot demand a previous test in this process left on.
    devtools_bridge::request(InspectRequest::AxSnapshot {
        window: WindowId::MAIN,
        enabled: false,
    });
}

// ─── (a) tree lists one row per hit; tab items nest under the strip ───────────
#[test]
fn du06_tree_lists_hits_in_order_with_items_indented() {
    on_main(|| {
        reset();
        let mut hd = mount_devtools(WIN_WIDE);
        goto_accessibility(&mut hd);
        let (mut hi, _fx) = inspected_published();

        // Read the snapshot + row projection.
        let snapshot = devtools_bridge::ax_snapshot();
        assert!(
            snapshot.len() >= 6,
            "du-06 (a) precondition: the inspected tree publishes the button/field/slider + 3 tabs; \
             got {} hits",
            snapshot.len()
        );

        let rows = with_tree(&hd, |t| t.rows());
        assert_eq!(
            rows.len(),
            snapshot.len(),
            "du-06 (a): the tree must list exactly one row per ax_hits() entry, in order"
        );

        // Every synthetic Item hit → its row is indented one level under the
        // preceding owner (a level-0 widget row).
        let mut item_rows = 0usize;
        for (i, hit) in snapshot.iter().enumerate() {
            match hit.target {
                AxTarget::Widget(_) => {
                    assert_eq!(
                        rows[i].level, 0,
                        "du-06 (a): a real widget node sits at level 0 (row {i})"
                    );
                }
                AxTarget::Item { owner, .. } => {
                    item_rows += 1;
                    assert_eq!(
                        rows[i].level, 1,
                        "du-06 (a): a synthetic collection item must indent one level under its \
                         owner (row {i})"
                    );
                    // The owning widget's row sits ABOVE this item at level 0.
                    let owner_row = snapshot
                        .iter()
                        .position(|h| h.target == AxTarget::Widget(owner))
                        .unwrap_or_else(|| {
                            panic!("du-06 (a): the item's owner must be a listed node")
                        });
                    assert!(
                        owner_row < i && rows[owner_row].level == 0,
                        "du-06 (a): the tab items must sit under their owner's level-0 row"
                    );
                }
            }
        }
        assert!(
            item_rows >= 3,
            "du-06 (a): the three-tab segmented control must publish >= 3 indented item rows; got {item_rows}"
        );

        // Now repaint for a populated dump.
        select_row(&mut hd, "Increment");
        repaint_hd_keep(&mut hd, &mut hi);
        dump(&mut hd, "accessibility_1000x650");
    });
}

// ─── (b) click Increment row → inspector reads role/name/bounds ──────────────
#[test]
fn du06_click_row_populates_inspector() {
    on_main(|| {
        reset();
        let mut hd = mount_devtools(WIN_WIDE);
        goto_accessibility(&mut hd);
        let (hi, _fx) = inspected_published();

        let idx = snapshot_index("Increment");
        let button_bounds = devtools_bridge::ax_snapshot()[idx].bounds;
        let button_id = devtools_bridge::ax_snapshot()[idx]
            .widget_id()
            .expect("Increment is a real widget");
        assert_eq!(
            button_bounds,
            hi.widget_bounds(button_id),
            "du-06 (b) precondition: the snapshot bounds equal the inspected widget bounds"
        );

        select_row(&mut hd, "Increment");

        let view = with_inspector(&hd, |i| i.selected_view_for_test())
            .expect("du-06 (b): clicking a row must select a node the inspector renders");
        assert_eq!(
            view.role, "button",
            "du-06 (b): the inspector must read the selected node's role"
        );
        assert_eq!(
            view.name, "Increment",
            "du-06 (b): the inspector must read the selected node's name"
        );
        assert_eq!(
            view.bounds, button_bounds,
            "du-06 (b): the inspector must read the selected node's bounds == widget_bounds"
        );
    });
}

// ─── (c) [Press] → the inspected counter increments ──────────────────────────
#[test]
fn du06_press_chip_drives_counter() {
    on_main(|| {
        reset();
        let mut hd = mount_devtools(WIN_WIDE);
        goto_accessibility(&mut hd);
        let (mut hi, fx) = inspected_published();

        select_row(&mut hd, "Increment");
        assert_eq!(fx.count.peek(), 0, "precondition: counter starts at 0");

        let chip = with_inspector(&hd, |i| i.press_chip_center_for_test())
            .expect("du-06 (c): the inspector must lay out a [Press] chip for the selected node");
        let chip = pane_native_point(&hd, "AxInspectorPane", chip);
        {
            let __w606_input_0 = &mut hd;
            let __w606_input_1 = chip;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = hi.now();
            for _ in 0..__w606_frame_count {
                let _ = hi.tick();
            }
        };

        assert_eq!(
            fx.count.peek(),
            1,
            "du-06 (c): [Press] must fire AxPerform{{Press}} through the bridge and increment the \
             inspected counter. AP#18: reverting the chip's request leaves it 0 -> RED."
        );
    });
}

// ─── (d) [Focus] on Name → the inspected field is focused ────────────────────
#[test]
fn du06_focus_chip_focuses_field() {
    on_main(|| {
        reset();
        let mut hd = mount_devtools(WIN_WIDE);
        goto_accessibility(&mut hd);
        let (mut hi, _fx) = inspected_published();

        let field_id = hi
            .app()
            .runtime(hi.window_id())
            .and_then(|runtime| {
                runtime
                    .find(openapp_platform::query::Query::type_name("TextField"))
                    .first()
                    .copied()
            })
            .expect("inspected TextField mounted");
        select_row(&mut hd, "Name");

        let chip = with_inspector(&hd, |i| i.focus_chip_center_for_test())
            .expect("du-06 (d): the inspector must lay out a [Focus] chip");
        let chip = pane_native_point(&hd, "AxInspectorPane", chip);
        {
            let __w606_input_0 = &mut hd;
            let __w606_input_1 = chip;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = hi.now();
            for _ in 0..__w606_frame_count {
                let _ = hi.tick();
            }
        };

        assert_eq!(
            hi.focused_widget(),
            Some(field_id),
            "du-06 (d): [Focus] must fire AxPerform{{Focus}} -> the inspected field is focused. \
             Got {:?}",
            hi.focused_widget()
        );
    });
}

// ─── (e) [Set value…] "0.25" on Volume → slider value + knob move ────────────
#[test]
fn du06_set_value_chip_sets_slider() {
    on_main(|| {
        reset();
        let mut hd = mount_devtools(WIN_WIDE);
        goto_accessibility(&mut hd);
        let (mut hi, fx) = inspected_published();

        let slider_id = hi
            .app()
            .runtime(hi.window_id())
            .and_then(|runtime| {
                runtime
                    .find(openapp_platform::query::Query::type_name("Slider"))
                    .first()
                    .copied()
            })
            .expect("inspected Slider mounted");
        let slider_bounds = hi
            .widget_bounds(slider_id)
            .expect("the slider is laid out (bounds)");
        let before = slider_signature(&mut hi, slider_bounds);
        // Re-publish so the snapshot is fresh for the selection resolve.
        {
            let __w606_frame_count: u64 = 1;
            let _ = hi.now();
            for _ in 0..__w606_frame_count {
                let _ = hi.tick();
            }
        };

        select_row(&mut hd, "Volume");
        assert!(
            (fx.volume.peek() - 0.5).abs() < 1e-4,
            "precondition: the slider starts at 0.5"
        );

        // Open the inline field (armed target = the slider), place + focus it.
        let chip = with_inspector(&hd, |i| i.set_value_chip_center_for_test())
            .expect("du-06 (e): the inspector must lay out a [Set value...] chip");
        let chip = pane_native_point(&hd, "AxInspectorPane", chip);
        {
            let __w606_input_0 = &mut hd;
            let __w606_input_1 = chip;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
        };
        repaint_hd_keep(&mut hd, &mut hi);

        let field_id = hd
            .app()
            .runtime(hd.window_id())
            .and_then(|runtime| {
                runtime
                    .find(openapp_platform::query::Query::type_name("TextField"))
                    .first()
                    .copied()
            })
            .expect("du-06 (e): the [Set value...] chip must reveal an inline text field");
        hd.app_mut()
            .runtime_mut(devtools_window())
            .unwrap()
            .set_focus(Some(field_id));
        let _ = hd.tick();
        hd.type_str("0.25");
        // Return commits via the field's submit seam -> pushes AxPerform{SetValue}
        // against the ARMED target; dispatch WITHOUT a trailing hd tick so the
        // inspected drain applies it.
        let _ = hd.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Enter,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = hi.now();
            for _ in 0..__w606_frame_count {
                let _ = hi.tick();
            }
        };

        assert!(
            (fx.volume.peek() - 0.25).abs() < 1e-3,
            "du-06 (e): [Set value...] '0.25' must fire AxPerform{{SetValue}} -> the slider value \
             is 0.25; got {}. AP#18: reverting the submit request leaves it 0.5 -> RED.",
            fx.volume.peek()
        );
        let after = slider_signature(&mut hi, slider_bounds);
        assert_ne!(
            before, after,
            "du-06 (e): setting the value must move the slider knob's pixels"
        );
    });
}

// ─── (f) Up/Down on the tree moves selection; inspector follows ──────────────
#[test]
fn du06_arrow_keys_move_selection() {
    on_main(|| {
        reset();
        let mut hd = mount_devtools(WIN_WIDE);
        goto_accessibility(&mut hd);
        let (mut hi, _fx) = inspected_published();

        // Focus the tree pane so ArrowDown routes to it; the focus tick would
        // clobber the shared snapshot, so restore it after.
        let tree_id = hd
            .app()
            .runtime(hd.window_id())
            .and_then(|runtime| {
                runtime
                    .find(openapp_platform::query::Query::type_name("AxTreePane"))
                    .first()
                    .copied()
            })
            .expect("AxTreePane mounted");
        hd.app_mut()
            .runtime_mut(devtools_window())
            .unwrap()
            .set_focus(Some(tree_id));
        repaint_hd_keep(&mut hd, &mut hi);

        assert_eq!(
            with_tree(&hd, |t| t.selected_row()),
            None,
            "precondition: nothing selected"
        );

        // Dispatch WITHOUT a trailing hd tick (selection is written in `handle`;
        // a tick would clobber the snapshot `move_selection` reads for its len).
        let arrow = |hd: &mut HeadlessHarness<WidgetApp>, key: Key| {
            let _ = hd.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
        };

        arrow(&mut hd, Key::ArrowDown);
        assert_eq!(
            with_tree(&hd, |t| t.selected_row()),
            Some(0),
            "du-06 (f): the first ArrowDown seeds the selection at the top row"
        );
        arrow(&mut hd, Key::ArrowDown);
        assert_eq!(
            with_tree(&hd, |t| t.selected_row()),
            Some(1),
            "du-06 (f): ArrowDown advances the selection"
        );
        arrow(&mut hd, Key::ArrowUp);
        assert_eq!(
            with_tree(&hd, |t| t.selected_row()),
            Some(0),
            "du-06 (f): ArrowUp retreats the selection"
        );
        // The inspector follows the tree's selection (row 0 == the first hit).
        let follow = with_inspector(&hd, |i| i.selected_view_for_test());
        assert!(
            follow.is_some(),
            "du-06 (f): the inspector must render the keyboard-selected node"
        );
    });
}

// ─── (g) leaving the workspace turns the demand OFF ──────────────────────────
#[test]
fn du06_leaving_workspace_disables_demand() {
    on_main(|| {
        reset();
        let mut hd = mount_devtools(WIN_WIDE);
        goto_accessibility(&mut hd);
        // The pane's demand effect enabled the AX-snapshot demand; publish the
        // inspected tree so the snapshot is non-empty.
        let (mut hi, _fx) = inspected_published();
        assert!(
            !devtools_bridge::ax_snapshot().is_empty(),
            "du-06 (g) precondition: while the workspace is active the snapshot refreshes"
        );

        // Leave for the Performance workspace (Cmd+Alt+1) -> the pane effect
        // re-fires with active_group != Accessibility -> AxSnapshot{disable}.
        let _ = hd.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Character("1".to_string()),
                modifiers: Modifiers::NONE
                    .with_cmd(true)
                    .with_alt(true)
                    .with_accelerator(true),
                repeat: false,
            }
            .build(),
        );
        // The dispatch's flush runs the pane effect, which queues the
        // `disable`; the inspected app (the owner of `MAIN`) drains it. An `hd`
        // frame first would drain it and drop it (`hd` owns no `MAIN`).
        // Even re-ticking the inspected window must not refresh the snapshot now.
        {
            let __w606_frame_count: u64 = 2;
            let _ = hi.now();
            for _ in 0..__w606_frame_count {
                let _ = hi.tick();
            }
        };
        assert!(
            devtools_bridge::ax_snapshot().is_empty(),
            "du-06 (g): leaving the workspace must turn the AX-snapshot demand OFF (the snapshot \
             clears + stays empty). AP#18: reverting the demand gate keeps it published -> RED."
        );
    });
}

// ─── (h) small-window dump ────────────────────────────────────────────────────
#[test]
fn du06_small_window_dump() {
    on_main(|| {
        reset();
        let mut hd = mount_devtools(WIN_SMALL);
        goto_accessibility(&mut hd);
        let (mut hi, _fx) = inspected_published();
        select_row(&mut hd, "Increment");
        repaint_hd_keep(&mut hd, &mut hi);
        dump(&mut hd, "accessibility_600x400");
    });
}

#[test]
fn accessibility_small_tree_scroll_reaches_last_real_node() {
    on_main(|| {
        let mut hd = mount_devtools(WIN_SMALL);
        goto_accessibility(&mut hd);
        let (_hi, _fx) = inspected_published();
        {
            let __w606_frame_count: u64 = 2;
            let _ = hd.now();
            for _ in 0..__w606_frame_count {
                let _ = hd.tick();
            }
        };
        let pane = hd
            .widget_bounds(
                hd.app()
                    .runtime(hd.window_id())
                    .and_then(|runtime| {
                        runtime
                            .find(openapp_platform::query::Query::type_name("AxTreePane"))
                            .first()
                            .copied()
                    })
                    .unwrap(),
            )
            .unwrap();
        let last = with_tree(&hd, |p| p.rows().len() - 1);
        hd.dispatch_event(&UiEvent::Scroll {
            pos: Point::new(pane.origin.x + 30.0, pane.origin.y + 50.0),
            delta_x: 0.0,
            delta_y: 1000.0,
            modifiers: Modifiers::NONE,
            phase: openapp_platform::ScrollPhase::Moved,
        });
        {
            let __w606_frame_count: u64 = 2;
            let _ = hd.now();
            for _ in 0..__w606_frame_count {
                let _ = hd.tick();
            }
        };
        let center = with_tree(&hd, |p| p.row_center_for_test(last).unwrap());
        let center = pane_native_point(&hd, "AxTreePane", center);
        assert!(
            center.y > pane.origin.y + 28.0 && center.y < pane.origin.y + pane.size.height,
            "last row must scroll into its own tree viewport: {center:?} in {pane:?}"
        );
        {
            let __w606_input_0 = &mut hd;
            let __w606_input_1 = center;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
        };
        assert_eq!(
            with_tree(&hd, |p| p.selected_row()),
            Some(last),
            "pointer row index must include the actual scroll offset"
        );
        {
            let __w606_frame_count: u64 = 1;
            let _ = hd.now();
            for _ in 0..__w606_frame_count {
                let _ = hd.tick();
            }
        };
        dump(&mut hd, "accessibility_600x400_scrolled");
    });
}

fn pane_native_point(
    h: &HeadlessHarness<WidgetApp>,
    kind: &str,
    point: openapp_geo::space::Point<openapp_geo::space::Local>,
) -> Point {
    // The pane lives in the DevTools window (`new_as(devtools_window())`, the
    // one identity door).
    let runtime = h.app().runtime(devtools_window()).expect("mounted runtime");
    let ids = runtime.find(openapp_platform::query::Query::type_name(kind));
    assert_eq!(
        ids.len(),
        1,
        "fixture requires one shown owning pane: {kind}"
    );
    let arena = runtime.arena();
    let widget = arena.get(ids[0]).unwrap();
    runtime
        .with_geometry_frame_for_test(ids[0], |frame| {
            let any = widget as &dyn std::any::Any;
            if let Some(pane) = any.downcast_ref::<openapp_devtools::AxTreePane>() {
                pane.native_point_for_test(frame, point)
            } else {
                any.downcast_ref::<openapp_devtools::AxInspectorPane>()
                    .expect("AX pane")
                    .native_point_for_test(frame, point)
            }
        })
        .flatten()
        .expect("live invertible pane owner")
}
