//! w4-07 / w5-79: compare the FIRST actual presentation frame with its next
//! inputless frame, unconditionally. The existing behav_20 w5-79 test retains
//! its separate conditional frame-3/frame-4 contract.
//!
//! Only the closed/base scene is settled. HeadlessHarness::tick advances no
//! synthetic time. Reduced motion makes Toast's first frame visibly onscreen
//! (its stock slide starts offscreen); ordinary motion has existing witnesses.
//! Tooltip discovery uses a real accessible owner and pointer event; its hover
//! frame precedes dwell expiry, so the appearance delta excludes hover chrome.
#![forbid(unsafe_code)]

use crate::common::on_main;
use openapp_geo::{Point, Size};
use openapp_platform::{headless::HeadlessHarness, HeadlessAxDemand, Modifiers, WindowId};
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Sizable, Widget, WidgetApp};
use openapp_widgets::{
    about_dialog, button, column, form_dialog, modal_dialog, text, FormError, FormField,
    FormFields, Toast, ToastQueue, TooltipOverlay,
};
use std::{
    cell::RefCell,
    io::Write,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

const WINDOW: Size = Size {
    width: 640.0,
    height: 480.0,
};
const BYTE_LEN: usize = 640 * 480 * 4;

struct ReducedMotion;
impl ReducedMotion {
    fn new() -> Self {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        openapp_widget::animation::set_reduce_motion_for_test(true);
        Self
    }
}
impl Drop for ReducedMotion {
    fn drop(&mut self) {
        openapp_widget::animation::set_reduce_motion_for_test(false);
    }
}

fn harness(app: WidgetApp) -> HeadlessHarness<WidgetApp> {
    let theme = app
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .scope_run(|| Signal::new(Theme::light()));
    {
        let __w606_mount_app = app.theme(theme);
        let __w606_mount_size = WINDOW;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    }
    .with_ax_demand(HeadlessAxDemand::Incremental)
}

struct Frame {
    rgba: Vec<u8>,
    redraw: bool,
    paint_ops: usize,
    index: u64,
}
fn frame(h: &mut HeadlessHarness<WidgetApp>) -> Frame {
    let rgba = h.framebuffer_rgba();
    assert_eq!(rgba.len(), BYTE_LEN, "explicit 1x RGBA8888 Premul fixture");
    Frame {
        rgba,
        redraw: h
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime")
            .needs_redraw(),
        paint_ops: h.last_frame().expect("actual painted frame").paint_ops,
        index: h.last_frame().expect("actual painted frame").frame_index,
    }
}
fn changed(a: &Frame, b: &Frame) -> usize {
    assert_eq!(a.rgba.len(), BYTE_LEN);
    assert_eq!(b.rgba.len(), BYTE_LEN);
    a.rgba
        .chunks_exact(4)
        .zip(b.rgba.chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count()
}
fn settled_base(h: &mut HeadlessHarness<WidgetApp>) -> Frame {
    h.tick_until_idle();
    let before = frame(h);
    assert!(!before.redraw, "closed/base fixture must owe no frame");
    let now = h.now();
    h.tick();
    let after = frame(h);
    assert_eq!(h.now(), now, "bare ticks must preserve injected time");
    assert_eq!(
        changed(&before, &after),
        0,
        "closed/base fixture itself must be pixel-stable"
    );
    after
}

fn capture_directory() -> Option<PathBuf> {
    match (
        std::env::var_os("OPENAPP_W407_MOUNT_FRAME_CAPTURE_DIR"),
        std::env::var_os("OPENAPP_W407_MOUNT_FRAME_CAPTURE_LEG"),
    ) {
        (None, None) => None,
        (Some(root), Some(leg)) => {
            assert!(
                matches!(leg.to_str(), Some("G1" | "G2")),
                "capture leg must be G1 or G2"
            );
            Some(PathBuf::from(root).join(leg))
        }
        _ => panic!("mount-frame capture requires both DIR and LEG"),
    }
}
fn write_new(path: &Path, bytes: &[u8]) {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .unwrap_or_else(|error| panic!("preserve capture {}: {error}", path.display()));
    file.write_all(bytes).expect("write new capture bytes");
}

/// Called immediately after exactly ONE presentation tick; never settles it.
/// Export every leg before returning the mismatch so multi-case runs retain
/// their first frames even when old modal production is RED.
fn first_pair(
    h: &mut HeadlessHarness<WidgetApp>,
    name: &str,
    before: Frame,
    label: &str,
) -> Option<String> {
    let first = frame(h);
    assert_eq!(
        first.index,
        before.index + 1,
        "{name}: no hidden presentation warmup frame"
    );
    let label_present = !h
        .find(openapp_platform::query::Query::label(label))
        .into_ax()
        .is_empty();
    let now = h.now();
    assert_eq!(
        openapp_platform::clock::now(),
        now,
        "{name}: actual injected frame clock"
    );
    h.tick();
    let next = frame(h);
    assert_eq!(
        next.index,
        first.index + 1,
        "{name}: compare the immediately following frame"
    );
    assert_eq!(
        h.now(),
        now,
        "{name}: presentation comparison must not advance time"
    );
    assert_eq!(
        openapp_platform::clock::now(),
        now,
        "{name}: actual injected clock must remain fixed"
    );
    let appeared = changed(&before, &first);
    let drift = changed(&first, &next);
    if let Some(dir) = capture_directory() {
        std::fs::create_dir_all(&dir).expect("mount-frame capture directory");
        for (phase, captured) in [("base", &before), ("first", &first), ("next", &next)] {
            write_new(&dir.join(format!("{name}-{phase}.rgba")), &captured.rgba);
        }
        let metadata = serde_json::json!({"name": name, "width": 640, "height": 480,
            "format": "RGBA8888 Premul", "theme": "light", "reduce_motion": true,
            "comparison_time_delta_ns": 0, "label": label, "label_present_first": label_present,
            "appearance_pixels": appeared, "first_to_next_changed_pixels": drift,
            "frame_indices": [before.index, first.index, next.index],
            "redraw": [before.redraw, first.redraw, next.redraw],
            "paint_ops": [before.paint_ops, first.paint_ops, next.paint_ops]});
        write_new(
            &dir.join(format!("{name}.json")),
            &serde_json::to_vec_pretty(&metadata).expect("metadata"),
        );
    }
    (appeared == 0 || first.paint_ops == 0 || !label_present || drift != 0).then(|| format!(
        "{name}: first appearance pixels={appeared}, first paint ops={}, first label present={label_present}, \
         first→next changed pixels={drift}, needs_redraw first/next={}/{}",
        first.paint_ops, first.redraw, next.redraw))
}
fn require_final(failures: Vec<String>) {
    assert!(
        failures.is_empty(),
        "[w4-07 mount frame is final]\n{}",
        failures.join("\n")
    );
}

struct NoFields;
impl FormFields for NoFields {
    type Values = ();
    fn fields(&self) -> Vec<FormField> {
        Vec::new()
    }
    fn values(&self) {}
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

#[test]
fn opening_a_modal_from_a_settled_base_paints_its_final_frame_first() {
    on_main(|| {
        let _motion = ReducedMotion::new();
        let mut failures = Vec::new();
        for name in ["ModalDialog", "FormDialog", "AboutDialog"] {
            let visibility = Rc::new(RefCell::new(None));
            let output = visibility.clone();
            let app = WidgetApp::new_once(move || {
                let visible = Signal::new(false);
                *output.borrow_mut() = Some(visible.clone());
                let dialog: Box<dyn Widget> = match name {
                    "ModalDialog" => Box::new(
                        modal_dialog(visible, text("First-frame modal body")).action(button("OK")),
                    ),
                    "FormDialog" => {
                        Box::new(form_dialog(visible, NoFields).title("First-frame form"))
                    }
                    "AboutDialog" => Box::new(about_dialog(visible).app_name("First-frame app")),
                    _ => unreachable!(),
                };
                WidgetApp::root(
                    column()
                        .child(text("Settled underlying page"))
                        .child_boxed(dialog),
                )
            });
            let mut h = harness(app);
            let visible = visibility
                .borrow_mut()
                .take()
                .expect("factory-owned visibility");
            let before = settled_base(&mut h);
            assert_eq!(
                h.app()
                    .runtime(WindowId::MAIN)
                    .unwrap()
                    .dialog_stack_depth(),
                0
            );
            visible.set(true);
            h.tick(); // EXACT first frame after open: no mount warmup here.
            assert_eq!(
                h.app()
                    .runtime(WindowId::MAIN)
                    .unwrap()
                    .dialog_stack_depth(),
                1,
                "{name}: the real modal lifecycle must mount on the measured frame"
            );
            let label = match name {
                "ModalDialog" => "First-frame modal body",
                "FormDialog" => "First-frame form",
                _ => "First-frame app",
            };
            if let Some(failure) = first_pair(&mut h, name, before, label) {
                failures.push(failure);
            }
        }
        require_final(failures);
    });
}

#[test]
fn a_toast_first_visible_frame_is_final_at_fixed_time() {
    on_main(|| {
        let _motion = ReducedMotion::new();
        let app = WidgetApp::new_once(|| {
            WidgetApp::root(
                openapp_widgets::container()
                    .width(WINDOW.width)
                    .height(WINDOW.height)
                    .body(text("Settled underlying page")),
            )
        });
        let queue = app
            .runtime(WindowId::MAIN)
            .unwrap()
            .scope_run(ToastQueue::new);
        let mut h = harness({
            let detached_app = app;
            let receiving_window = detached_app.primary_window();
            detached_app.with_detached(receiving_window, openapp_widget::OverlayOrigin::Window, {
                let presenter = queue.clone();
                move || presenter
            })
        });
        let before = settled_base(&mut h);
        let runtime = h.app().runtime(WindowId::MAIN).unwrap();
        let root = runtime.root().expect("actual window root");
        assert_eq!(
            runtime
                .bounds_snapshot_for_test()
                .into_iter()
                .find(|(id, _)| *id == root)
                .unwrap()
                .1
                .size,
            WINDOW,
            "the overlay fixture must actually supply the full window viewport"
        );
        assert_eq!(queue.visible_count(), 0);
        h.app().runtime(WindowId::MAIN).unwrap().scope_run(|| {
            queue.push_at(Toast::info("First-frame notification"), h.now());
        });
        assert_eq!(queue.visible_count(), 1);
        assert!(
            openapp_style::AccessibilityPreferences::signal()
                .peek()
                .reduce_motion,
            "the measured Toast premise must actually have reduced motion enabled"
        );
        eprintln!(
            "[w407 Toast baseline] reduced_motion=true, slide={:?}, endpoints={:?}",
            queue.slide_in_value(0),
            queue.slide_in_endpoints(0)
        );
        h.tick(); // EXACT first frame with a toast; reduced motion exposes its whole card now.
        let failure = first_pair(&mut h, "Toast", before, "First-frame notification");
        require_final(failure.into_iter().collect());
    });
}

#[test]
fn a_discovered_tooltip_first_dwell_frame_is_final_at_fixed_time() {
    on_main(|| {
        let _motion = ReducedMotion::new();
        let delay = Duration::from_millis(500);
        let app = {
            let detached_app = WidgetApp::new_once(|| {
                WidgetApp::root(
                    column()
                        .child(button("Tooltip owner").tooltip("First-frame tooltip"))
                        .child(text("Settled underlying page")),
                )
            });
            let receiving_window = detached_app.primary_window();
            detached_app.with_detached(
                receiving_window,
                openapp_widget::OverlayOrigin::Window,
                move || {
                    let mut tooltip = TooltipOverlay::new();
                    tooltip.set_delay(delay);
                    tooltip
                },
            )
        };
        let mut h = harness(app);
        let _ = settled_base(&mut h);
        let owner = h
            .find(openapp_platform::query::Query::label("Tooltip owner"))
            .unique_ax()
            .expect("actual accessible Button owner");
        assert!(
            owner.widget_id().is_some(),
            "hover target must be a real arena widget"
        );
        let bounds = owner.bounds.expect("laid-out owner bounds");
        assert!(bounds.size.width > 0.0 && bounds.size.height > 0.0);
        let pos = Point::new(
            bounds.origin.x + bounds.size.width * 0.5,
            bounds.origin.y + bounds.size.height * 0.5,
        );
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        h.tick(); // Hover styling is painted BEFORE the bubble appears.
        assert!(
            h.find(openapp_platform::query::Query::label("First-frame tooltip"))
                .into_ax()
                .is_empty(),
            "dwell premise: no tooltip yet"
        );
        let before = frame(&mut h);
        h.advance(delay); // EXACT first frame at dwell expiry, not a post-appearance settle.
        let failure = first_pair(&mut h, "Tooltip", before, "First-frame tooltip");
        require_final(failure.into_iter().collect());
    });
}

#[test]
fn a_settled_motion_toast_is_visible_without_an_unrelated_repaint() {
    on_main(|| {
        let _motion = ReducedMotion::new();
        let app = WidgetApp::new_once(|| {
            WidgetApp::root(
                openapp_widgets::container()
                    .width(WINDOW.width)
                    .height(WINDOW.height)
                    .body(text("Settled underlying page")),
            )
        });
        let queue = app
            .runtime(WindowId::MAIN)
            .unwrap()
            .scope_run(ToastQueue::new);
        let mut h = harness({
            let detached_app = app;
            let receiving_window = detached_app.primary_window();
            detached_app.with_detached(receiving_window, openapp_widget::OverlayOrigin::Window, {
                let presenter = queue.clone();
                move || presenter
            })
        });
        let before = settled_base(&mut h);
        let runtime = h.app().runtime(WindowId::MAIN).unwrap();
        let root = runtime.root().expect("actual window root");
        assert_eq!(
            runtime
                .bounds_snapshot_for_test()
                .into_iter()
                .find(|(id, _)| *id == root)
                .unwrap()
                .1
                .size,
            WINDOW,
            "the overlay fixture must actually supply the full window viewport"
        );
        queue.push_at(Toast::info("Wake-owned notification"), h.now());
        assert!(
            openapp_style::AccessibilityPreferences::signal()
                .peek()
                .reduce_motion
        );
        h.tick(); // The ordinary row mounts its animation during this first frame.
        let (_, target) = queue.slide_in_endpoints(0).expect("one real toast");
        assert_eq!(
            queue.slide_in_value(0),
            Some(target),
            "the first mounted frame must settle reduced motion"
        );
        let unforced = frame(&mut h);
        assert!(h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .mark_root_paint_dirty_window_scoped());
        h.tick();
        let forced = frame(&mut h);
        assert!(
            changed(&before, &forced) > 0,
            "forced ordinary painting proves the toast is drawable"
        );
        assert_eq!(changed(&unforced, &forced), 0,
            "publishing a drawable toast must wake the same frame an unrelated repaint would reveal");
    });
}

/// The static style roster is distinct from the first-frame fixtures above:
/// each of its four severity cases must mount real children and emit real ink.
#[test]
fn toast_roster_cases_mount_real_pills_and_emit_all_four_kinds_at_rest() {
    on_main(|| {
        use crate::style_support::roster::{brand_a, framed, toast_cases};
        use openapp_paint::{
            test_support::mock::{MockPainter, PaintCall},
            Paint,
        };
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let theme = brand_a();
        let cases = toast_cases();
        assert_eq!(
            cases.each_ref().map(|case| case.name),
            [
                "Toast (Info)",
                "Toast (Success)",
                "Toast (Warning)",
                "Toast (Error)"
            ]
        );
        for (case, expected_fill) in
            cases
                .into_iter()
                .zip([theme.info, theme.success, theme.warning, theme.error])
        {
            let mut runtime = openapp_widget::Runtime::new(WindowId::MAIN);
            runtime.subscribe_theme(Signal::new(theme.clone()));
            let tree = runtime.scope_run(|| framed((case.build)()));
            let (root, _) = runtime.insert_dyn_scoped(Box::new(tree));
            runtime.set_root(root);
            runtime.layout(WINDOW);
            let (rows, pills) = {
                let arena = runtime.arena();
                let mut stack = vec![root];
                let mut rows = Vec::new();
                let mut pills = Vec::new();
                while let Some(id) = stack.pop() {
                    let widget = arena.get(id).expect("mounted roster descendant");
                    match widget.type_name() {
                        "ToastRow" => rows.push(id),
                        "ToastPill" => pills.push(id),
                        _ => {}
                    }
                    widget.children(&mut stack);
                }
                (rows, pills)
            };
            assert_eq!(rows.len(), 1, "{} must use one real keyed row", case.name);
            assert_eq!(
                pills.len(),
                1,
                "{} must use one real ordinary pill",
                case.name
            );
            let mut painter = MockPainter::new();
            runtime.paint(&mut painter);
            assert!(
                painter.paragraph_records.iter().any(|record| record
                    .cache_key
                    .as_ref()
                    .is_some_and(|key| key.paragraph_inputs_for_test().0 == "Saved")
                    && record.intrinsic_size.width > 0.0),
                "{} must emit the real nonempty Saved paragraph",
                case.name
            );
            assert!(
                painter.calls.iter().any(|call| matches!(call,
                PaintCall::FillRrect { rect, paint: Paint::Solid(color), .. }
                    if *color == expected_fill && rect.size.width > 0.0 && rect.size.height > 0.0
                        && rect.origin.x >= 0.0 && rect.origin.y >= 0.0
                        && rect.origin.x + rect.size.width <= WINDOW.width
                        && rect.origin.y + rect.size.height <= WINDOW.height)),
                "{} must emit its distinct severity fill inside the viewport",
                case.name
            );
        }
    });
}
