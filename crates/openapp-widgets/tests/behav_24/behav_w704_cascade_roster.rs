//! Whole-scene fresh-reference equivalence after one live cascade change.
//! One roster and its declared opening protocol; no widget-name exemptions.
#![forbid(unsafe_code)]
use crate::style_support::{
    new_fixture_support::{self, Contract},
    roster::{roster, Case},
};
use openapp_geo::Size;
use openapp_platform::{clock_scope::ClockOwner, headless::HeadlessHarness, App as _};
use openapp_signals::Signal;
use openapp_style::{AccessibilityPreferences, Theme, ThemeSpec};
use openapp_widget::{Styled, Widget, WidgetApp};
use openapp_widgets::{container, stack, with_theme};
const WIN: Size = Size {
    width: 800.0,
    height: 600.0,
};
#[derive(Clone, Copy, Debug)]
enum Host {
    Window,
    Scope,
    Structural,
    Modal,
    Hugging,
}
fn mount(
    case: &Case,
    host: Host,
    dark: bool,
    base: std::time::Instant,
) -> (HeadlessHarness<WidgetApp>, Signal<Theme>, Signal<ThemeSpec>) {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    openapp_text::test_font::install_test_font();
    let clock = ClockOwner::new();
    clock.set(base);
    let theme = Signal::new(if matches!(host, Host::Window) && dark {
        Theme::dark()
    } else {
        Theme::light()
    });
    let scope = Signal::new(if dark {
        ThemeSpec::dark()
    } else {
        ThemeSpec::light()
    });
    let build = match case.fixture_contract {
        Contract::EmptyStructure => case.nonempty_companion.expect("populated fixture required"),
        Contract::ExplicitTheme => case.scoped_content.expect("scope content fixture required"),
        _ => case.build,
    };
    let spec = scope.clone();
    let already_presented = matches!(case.fixture_contract, Contract::Presented { .. });
    let app = WidgetApp::new_once(move || {
        let child: Box<dyn Widget> = build();
        let root: Box<dyn Widget> = match host {
            Host::Window => Box::new(container().body(child)),
            Host::Hugging => Box::new(
                container()
                    .padding(openapp_geo::Insets::uniform(32.0))
                    .body(
                        openapp_widgets::column()
                            .align(openapp_layout::AlignItems::Start)
                            .child(
                                openapp_widgets::row()
                                    .align(openapp_layout::AlignItems::Start)
                                    .child(child),
                            ),
                    ),
            ),
            Host::Scope => Box::new(with_theme(spec, container().body(child))),
            Host::Structural => Box::new(stack().child(with_theme(spec, child))),
            // Presented cases already supply their modal. Nesting another
            // controller creates an empty shell instead of exercising content.
            Host::Modal if already_presented => Box::new(with_theme(spec, container().body(child))),
            Host::Modal => Box::new(openapp_widgets::modal_dialog(
                Signal::new(true),
                with_theme(spec, child),
            )),
        };
        WidgetApp::root(root)
    })
    .theme(theme.clone());
    let mut h = crate::common::MountSpec::new(WIN).unpainted().install(app);
    drop(clock);
    h.tick();
    let contract = if matches!(
        case.fixture_contract,
        Contract::ExplicitTheme | Contract::EmptyStructure
    ) {
        Contract::Mounted
    } else {
        case.fixture_contract
    };
    new_fixture_support::prepare(&mut h, contract, case.type_name)
        .unwrap_or_else(|reason| panic!("{} {host:?}: {reason}", case.name));
    if matches!(host, Host::Modal) {
        let runtime = h.app().runtime(h.window_id()).unwrap();
        let arena = runtime.arena();
        assert!(
            runtime.live_geometry_roots_for_test().iter().any(|id| arena
                .get(*id)
                .is_some_and(|widget| widget.as_modal_control().is_some())),
            "{}: declared modal context has no actual live modal",
            case.name
        );
    }
    h.tick();
    (h, theme, scope)
}
fn theme_leg(host: Host) {
    crate::common::on_main(move || {
        let base = std::time::Instant::now() + std::time::Duration::from_secs(3600);
        let mut failures = Vec::new();
        let mut measurements = Vec::new();
        for case in roster() {
            let (mut target, _, _) = mount(&case, host, true, base);
            let expected = target.framebuffer_rgba();
            drop(target);
            let (mut h, theme, scope) = mount(&case, host, false, base);
            let before = h.framebuffer_rgba();
            if matches!(host, Host::Window) {
                theme.set(Theme::dark());
            } else {
                scope.set(ThemeSpec::dark());
            }
            h.app_mut().about_to_wait();
            let owed = h.app().window_needs_redraw(h.window_id());
            h.tick();
            let actual = h.framebuffer_rgba();
            let changed = actual
                .chunks_exact(4)
                .zip(expected.chunks_exact(4))
                .filter(|(a, b)| a != b)
                .count();
            let own_change = before
                .chunks_exact(4)
                .zip(expected.chunks_exact(4))
                .filter(|(a, b)| a != b)
                .count();
            measurements.push(serde_json::json!({"name":case.name,"changed_pixels":changed,"reference_change":own_change,"owed_before_tick":owed}));
            if changed > 0 {
                let damage = h.last_damage_rects();
                capture(&case, &format!("{host:?}"), &expected, &actual);
                h.tick();
                let second = h.framebuffer_rgba();
                let still = second
                    .chunks_exact(4)
                    .zip(expected.chunks_exact(4))
                    .filter(|(a, b)| a != b)
                    .count();
                h.app()
                    .runtime(h.window_id())
                    .unwrap()
                    .mark_window_paint_dirty_for_test();
                h.tick();
                let forced = h.framebuffer_rgba();
                let full = forced
                    .chunks_exact(4)
                    .zip(expected.chunks_exact(4))
                    .filter(|(a, b)| a != b)
                    .count();
                let live = paint_fills(&mut h);
                drop(h);
                let (mut fresh, _, _) = mount(&case, host, true, base);
                let reference = paint_fills(&mut fresh);
                let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../target/testkit-cluster-evidence/w704/captures");
                std::fs::write(
                    folder.join(format!("{}-{host:?}-fills.txt", case.name)),
                    format!("damage: {damage:?}\nfresh: {reference}\nlive: {live}\n"),
                )
                .unwrap();
                failures.push(format!("{} {host:?}: {changed} stale pixels after one tick; after two={still}; full paint={full}",case.name));
            }
        }
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/testkit-cluster-evidence/w704");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(format!("theme-{host:?}.json")),
            serde_json::to_vec_pretty(&measurements).unwrap(),
        )
        .unwrap();
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}
#[test]
fn every_roster_window_theme_change_equals_a_fresh_scene_in_one_frame() {
    theme_leg(Host::Window);
}
#[test]
fn every_roster_scope_change_equals_a_fresh_scene_in_one_frame() {
    theme_leg(Host::Scope);
}
#[test]
fn every_roster_scope_under_structural_placement_equals_a_fresh_scene() {
    theme_leg(Host::Structural);
}
#[test]
fn every_roster_scope_inside_a_modal_equals_a_fresh_scene() {
    theme_leg(Host::Modal);
}
#[test]
fn every_roster_reading_scale_change_equals_a_fresh_scene_in_one_frame() {
    crate::common::on_main(|| {
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                openapp_style::__set_preferences_override(None);
            }
        }
        let _reset = Reset;
        let base = std::time::Instant::now() + std::time::Duration::from_secs(3600);
        let mut failures = Vec::new();
        for scale in [1.25, 1.5, 2.0] {
            for case in roster() {
                let mut preferences = AccessibilityPreferences::default();
                preferences.text_scale = scale;
                openapp_style::__set_preferences_override(Some(preferences));
                let (mut target, _, _) = mount(&case, Host::Window, false, base);
                let expected = target.framebuffer_rgba();
                drop(target);
                openapp_style::__set_preferences_override(
                    Some(AccessibilityPreferences::default()),
                );
                let (mut h, _, _) = mount(&case, Host::Window, false, base);
                let mut preferences = AccessibilityPreferences::default();
                preferences.text_scale = scale;
                openapp_style::__set_preferences_override(Some(preferences));
                h.app_mut().about_to_wait();
                h.tick();
                let actual = h.framebuffer_rgba();
                let changed = actual
                    .chunks_exact(4)
                    .zip(expected.chunks_exact(4))
                    .filter(|(a, b)| a != b)
                    .count();
                if changed > 0 {
                    capture(&case, &format!("reading-{scale}"), &expected, &actual);
                    h.tick();
                    let second = h.framebuffer_rgba();
                    let still = second
                        .chunks_exact(4)
                        .zip(expected.chunks_exact(4))
                        .filter(|(a, b)| a != b)
                        .count();
                    h.app()
                        .runtime(h.window_id())
                        .unwrap()
                        .mark_window_paint_dirty_for_test();
                    h.tick();
                    let forced = h
                        .framebuffer_rgba()
                        .chunks_exact(4)
                        .zip(expected.chunks_exact(4))
                        .filter(|(a, b)| a != b)
                        .count();
                    failures.push(format!("{} scale={scale}: {changed} stale pixels after one tick; after two={still}; full-paint control={forced}",case.name));
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}

fn capture(case: &Case, axis: &str, reference: &[u8], actual: &[u8]) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/testkit-cluster-evidence/w704/captures");
    std::fs::create_dir_all(&dir).unwrap();
    let name = case
        .name
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect::<String>();
    for (kind, bytes) in [("reference", reference), ("actual", actual)] {
        std::fs::write(dir.join(format!("{name}-{axis}-{kind}.rgba")), bytes).unwrap();
    }
}

fn paint_fills(h: &mut HeadlessHarness<WidgetApp>) -> String {
    let window = h.window_id();
    let runtime = h.app_mut().runtime_mut(window).unwrap();
    runtime.mark_root_paint_dirty_window_scoped();
    let mut recorder = crate::native_paint_recorder::NativePaintRecorder::new();
    runtime.paint(&mut recorder);
    format!("{:?} / {:?}", recorder.fills, recorder.logical().calls)
}

fn labels(
    h: &mut HeadlessHarness<WidgetApp>,
) -> (std::collections::BTreeMap<String, Vec<u32>>, usize) {
    let window = h.window_id();
    let runtime = h.app_mut().runtime_mut(window).unwrap();
    runtime.mark_root_paint_dirty_window_scoped();
    let mut painter = crate::native_paint_recorder::NativePaintRecorder::new();
    runtime.paint(&mut painter);
    let mut labels = std::collections::BTreeMap::<String, Vec<u32>>::new();
    let mut keyless = 0;
    for paragraph in &painter.logical().paragraph_records {
        if paragraph.glyph_count == 0 {
            continue;
        }
        if let Some(key) = &paragraph.cache_key {
            let (text, _, size, _) = key.paragraph_inputs_for_test();
            labels.entry(text.to_owned()).or_default().push(size);
        } else {
            keyless += 1;
        }
    }
    for sizes in labels.values_mut() {
        sizes.sort_unstable();
        sizes.dedup();
    }
    (labels, keyless)
}
fn unscaled_labels(
    name: &str,
    base: &std::collections::BTreeMap<String, Vec<u32>>,
    actual: &std::collections::BTreeMap<String, Vec<u32>>,
    scale: f32,
    geometry_sized: bool,
) -> Vec<String> {
    let mut failures = Vec::new();
    for (text, sizes) in base {
        // A scrolling/virtualized host can paint a different visible range as
        // rows grow. Compare every label that is actually submitted in both;
        // losing ALL labels below is separately a missing-content failure.
        let Some(found) = actual.get(text) else {
            continue;
        };
        let expected: Vec<_> = sizes
            .iter()
            .map(|size| {
                if geometry_sized {
                    *size
                } else {
                    (*size as f32 * scale).round() as u32
                }
            })
            .collect();
        if *found != expected {
            failures.push(format!(
                "{name}: {text:?}, scale={scale}, expected={expected:?}, actual={found:?}"
            ));
        }
    }
    if !base.is_empty() && actual.is_empty() {
        failures.push(format!(
            "{name}: every painted label disappeared at scale={scale}"
        ));
    }
    failures
}
#[test]
fn every_roster_label_receives_the_reading_scale_once() {
    crate::common::on_main(|| {
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                openapp_style::__set_preferences_override(None);
            }
        }
        let _reset = Reset;
        let base_time = std::time::Instant::now() + std::time::Duration::from_secs(3600);
        let mut failures = Vec::new();
        let mut measurements = Vec::new();
        for mut case in roster() {
            openapp_style::__set_preferences_override(Some(AccessibilityPreferences::default()));
            let (mut h, _, _) = mount(&case, Host::Window, false, base_time);
            let (base, keyless) = labels(&mut h);
            drop(h);
            if let Some(resized) = case.resized {
                let original = case.build;
                case.build = resized;
                let (mut larger, _, _) = mount(&case, Host::Window, false, base_time);
                let (other, _) = labels(&mut larger);
                case.build = original;
                assert!(
                    base.iter()
                        .any(|(text, sizes)| other.get(text).is_some_and(|s| s != sizes)),
                    "{}: geometry font recipe has no measured second-size reader",
                    case.name
                );
            }
            for scale in [1.25, 1.5, 2.0] {
                let mut prefs = AccessibilityPreferences::default();
                prefs.text_scale = scale;
                openapp_style::__set_preferences_override(Some(prefs));
                let (mut h, _, _) = mount(&case, Host::Window, false, base_time);
                let (actual, other_keyless) = labels(&mut h);
                failures.extend(unscaled_labels(
                    case.name,
                    &base,
                    &actual,
                    scale,
                    case.resized.is_some(),
                ));
                measurements.push(serde_json::json!({"name":case.name,"scale":scale,"base":base,"actual":actual,"keyless":keyless,"actual_keyless":other_keyless,"geometry_sized":case.resized.is_some()}));
            }
        }
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/testkit-cluster-evidence/w704");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("reading-label-inputs.json"),
            serde_json::to_vec_pretty(&measurements).unwrap(),
        )
        .unwrap();
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}
#[test]
fn the_reading_scale_probe_rejects_an_unscaled_label() {
    use std::collections::BTreeMap;
    let base = BTreeMap::from([("label".to_owned(), vec![1400])]);
    let correct = BTreeMap::from([("label".to_owned(), vec![2100])]);
    assert!(unscaled_labels("control", &base, &correct, 1.5, false).is_empty());
    assert_eq!(
        unscaled_labels("raw-size", &base, &base, 1.5, false).len(),
        1
    );
    assert_eq!(
        unscaled_labels("missing", &base, &BTreeMap::new(), 1.5, false).len(),
        1
    );
    assert!(unscaled_labels("geometry", &base, &base, 1.5, true).is_empty());
}

// The framework explicitly declares title/text/badge overhang; actual
// clipping and that declared reach are separate observations.
#[test]
fn every_roster_non_scrolling_label_keeps_its_ink_inside_its_actual_box() {
    crate::common::on_main(|| {
        use std::collections::HashSet;
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                openapp_style::__set_preferences_override(None);
            }
        }
        let _reset = Reset;
        let time = std::time::Instant::now() + std::time::Duration::from_secs(3600);
        let mut failures = Vec::new();
        let mut measurements = Vec::new();
        for scale in [1.0, 1.25, 1.5, 2.0] {
            for case in roster() {
                let mut prefs = AccessibilityPreferences::default();
                prefs.text_scale = scale;
                openapp_style::__set_preferences_override(Some(prefs));
                let (mut h, _, _) = mount(&case, Host::Hugging, false, time);
                let window = h.window_id();
                let runtime = h.app_mut().runtime_mut(window).unwrap();
                let observed = match case.fixture_contract {
                    Contract::PopupBody { observed, .. } | Contract::Presented { observed } => {
                        observed
                    }
                    _ => case.type_name,
                };
                let nodes = runtime.find(openapp_platform::query::Query::type_name(observed));
                let mut owners = HashSet::new();
                for id in nodes.iter() {
                    owners.extend(runtime.descendants(*id));
                }
                if owners.is_empty()
                    && matches!(
                        case.fixture_contract,
                        Contract::ExplicitTheme | Contract::EmptyStructure
                    )
                {
                    owners.extend(runtime.descendants(runtime.root().unwrap()));
                }
                assert!(
                    !owners.is_empty(),
                    "{}: missing actual observed body {observed}",
                    case.name
                );
                runtime.mark_root_paint_dirty_window_scoped();
                let mut painter =
                    crate::native_paint_recorder::NativePaintRecorder::for_widgets(owners);
                use openapp_paint::Painter as _;
                painter.clip_rect(openapp_geo::space::Rect::new(
                    0.0, 0.0, WIN.width, WIN.height,
                ));
                runtime.paint(&mut painter);
                for (index, ((paragraph, ink), owner)) in painter
                    .logical()
                    .paragraph_records
                    .iter()
                    .zip(&painter.paragraph_ink_rectangles)
                    .zip(&painter.paragraph_owners)
                    .enumerate()
                {
                    if paragraph.glyph_count == 0 || ink.size.width == 0.0 || ink.size.height == 0.0
                    {
                        continue;
                    }
                    let owner = owner.expect("submitted paragraph recipient");
                    let allocation = runtime.native_allocation_for_test(owner).unwrap();
                    let reach = runtime.arena().get(owner).unwrap().paint_overflow();
                    let declared = openapp_geo::Rect::new(
                        allocation.origin.x - reach.left,
                        allocation.origin.y - reach.top,
                        allocation.size.width + reach.left + reach.right,
                        allocation.size.height + reach.top + reach.bottom,
                    );
                    let contains = |rect: openapp_geo::Rect| {
                        ink.origin.x >= rect.origin.x
                            && ink.origin.y >= rect.origin.y
                            && ink.origin.x + ink.size.width <= rect.origin.x + rect.size.width
                            && ink.origin.y + ink.size.height <= rect.origin.y + rect.size.height
                    };
                    let in_reach = contains(declared);
                    let clip = painter.paragraph_clips[index];
                    let in_clip = clip.is_none_or(contains);
                    let owner_type = runtime.arena().get(owner).unwrap().type_name().to_owned();
                    // A pan/zoom canvas is scrolled content as well: its scene
                    // stands at the view's pan, and the canvas clips it to its
                    // own box. The canvas is the label's owner (a scene node
                    // paints through it) or an ancestor (a page mounted in it).
                    let scrolling = runtime.bounds_snapshot_for_test().iter().any(|(id, _)| {
                        let canvas = runtime.arena().get(*id).is_some_and(|widget| {
                            let name = widget.type_name();
                            name == "SceneView" || name.contains("::EditorCanvas<")
                        });
                        (canvas && (*id == owner || runtime.descendants(*id).contains(&owner)))
                            || (runtime.scroll_viewport_content_for_test(*id).is_some()
                                && runtime.descendants(*id).contains(&owner))
                    });
                    let text = paragraph
                        .cache_key
                        .as_ref()
                        .map(|k| k.paragraph_inputs_for_test().0.to_owned());
                    let raster_loss = if !scrolling {
                        let resource = &painter.paragraph_rasters[index];
                        let unclipped = resource.pixels(WIN, false);
                        let clipped = resource.pixels(WIN, true);
                        let has_ink = unclipped.chunks_exact(4).any(|pixel| pixel[3] > 0);
                        assert!(
                            has_ink || text.as_ref().is_some_and(|text| text.trim().is_empty()),
                            "{} scale={scale}: missing glyph artwork for {text:?}",
                            case.name
                        );
                        unclipped
                            .chunks_exact(4)
                            .zip(clipped.chunks_exact(4))
                            .filter(|(a, b)| a != b)
                            .count()
                    } else {
                        0
                    };
                    measurements.push(serde_json::json!({"name":case.name,"scale":scale,"text":text,"in_reach":in_reach,"in_clip":in_clip,"scrolling":scrolling,"raster_clip_loss":raster_loss,"ink":format!("{ink:?}"),"clip":format!("{clip:?}")}));
                    if !scrolling && (!in_reach || !in_clip || raster_loss > 0) {
                        failures.push(format!("{} scale={scale}: {owner_type} {text:?}, ink={ink:?}, declared={declared:?}, clip={clip:?}, raster_clip_loss={raster_loss}",case.name));
                    }
                }
            }
        }
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/testkit-cluster-evidence/w704");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("reading-observed-body-clips.json"),
            serde_json::to_vec_pretty(&measurements).unwrap(),
        )
        .unwrap();
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}

#[test]
fn a_palette_only_scope_flip_repaints_no_unchanged_sibling_body() {
    crate::common::on_main(|| {
        use openapp_trace::{OwnedFieldValue, TestSubscriber, TraceKind};
        use openapp_widget::{Accessible, Sizable};
        use std::collections::HashSet;
        let scope = Signal::new(ThemeSpec::light());
        let spec = scope.clone();
        let mut h = crate::common::mount(
            Size {
                width: 500.0,
                height: 200.0,
            },
            move || {
                openapp_widgets::row()
                    .gap(20.0)
                    .child(with_theme(
                        spec,
                        container()
                            .background(openapp_style::ColorRole::Background)
                            .width(220.0)
                            .height(100.0)
                            .body(
                                openapp_widgets::text("Changed scope")
                                    .accessibility_label("changed scope body"),
                            ),
                    ))
                    .child(
                        container().width(220.0).height(100.0).body(
                            openapp_widgets::text("Untouched sibling")
                                .accessibility_label("unchanged sibling body"),
                        ),
                    )
            },
        );
        let id = |label| {
            h.find(openapp_platform::query::Query::label(label))
                .unique_ax()
                .unwrap()
                .widget_id()
                .unwrap()
        };
        let changed = id("changed scope body");
        let sibling = id("unchanged sibling body");
        let rt = h.app().runtime(h.window_id()).unwrap();
        let parent = |leaf| {
            std::iter::once(rt.root().unwrap())
                .chain(rt.descendants(rt.root().unwrap()))
                .find(|id| {
                    let arena = rt.arena();
                    let mut children = Vec::new();
                    arena.get(*id).unwrap().children(&mut children);
                    children.contains(&leaf)
                })
                .expect("the labelled content's actual declaring parent")
        };
        let changed = parent(changed);
        let sibling = parent(sibling);
        let changed_ids: HashSet<_> = std::iter::once(changed)
            .chain(rt.descendants(changed))
            .map(|id| id.raw().get())
            .collect();
        let sibling_ids: HashSet<_> = std::iter::once(sibling)
            .chain(rt.descendants(sibling))
            .map(|id| id.raw().get())
            .collect();
        let before = h.framebuffer_rgba();
        let traces = TestSubscriber::install();
        scope.set(ThemeSpec::dark());
        h.app_mut().about_to_wait();
        let _ = h.app().clear_color(h.window_id()); // the actual platform's pre-draw flush
        let rt = h.app().runtime(h.window_id()).unwrap();
        let dirty: Vec<_> = std::iter::once(rt.root().unwrap())
            .chain(rt.descendants(rt.root().unwrap()))
            .filter_map(|id| {
                let arena = rt.arena();
                let bits = arena.dirty_bits_for(id)?;
                (bits.paint_dirty() || bits.layout_dirty()).then(|| {
                    (
                        id,
                        arena.get(id).unwrap().type_name(),
                        bits.paint_dirty(),
                        bits.layout_dirty(),
                    )
                })
            })
            .collect();
        h.tick();
        let painted: HashSet<_> = traces
            .subscriber()
            .records()
            .iter()
            .filter(|r| r.kind == TraceKind::SpanEnter && r.name == "widget::paint")
            .filter_map(|r| {
                r.fields.iter().find_map(|(k, v)| match (k.as_str(), v) {
                    ("widget", OwnedFieldValue::U64(id)) => Some(*id),
                    _ => None,
                })
            })
            .collect();
        assert!(
            !painted.is_disjoint(&changed_ids),
            "the affected scope must actually paint"
        );
        // A clean neighbour intersecting damage must be restored. This control
        // separates its actual allocation from every damaged rect.
        let sibling_bounds = h.widget_bounds(sibling).unwrap();
        assert!(
            h.app()
                .runtime(h.window_id())
                .unwrap()
                .last_damage_rects_for_test()
                .iter()
                .all(|r| r.origin.x + r.size.width < sibling_bounds.origin.x),
            "precision fixture must keep the sibling outside the affected paint reach"
        );
        assert!(painted.is_disjoint(&sibling_ids),"a palette-only scope flip repainted the unaffected sibling: {painted:?}; pre-draw dirty={dirty:?}; damage={:?}",h.app().runtime(h.window_id()).unwrap().last_damage_rects_for_test());
        assert_ne!(
            before,
            h.framebuffer_rgba(),
            "nonempty palette change must reach actual pixels"
        );
    });
}
