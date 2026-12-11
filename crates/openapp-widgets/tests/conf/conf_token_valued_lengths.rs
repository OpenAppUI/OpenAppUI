//! Token-valued declarations must compile AND run; no compile-fail oracle.
//! The probes compile with this target and RUN in-process (card `w5-58`: they
//! were trybuild `.pass` fixtures, 90–300 s each per loop).
use std::collections::BTreeSet;
use std::path::PathBuf;

#[test]
fn font_step_values_resolve_at_the_node_and_scale_once() {
    token_font_values::run();
}
#[test]
fn spacing_values_cover_properties_parts_states_and_margins() {
    token_inset_values::run();
}
#[test]
fn reactive_token_values_relayout_and_follow_scoped_themes() {
    token_reactive_values::run();
}
#[test]
fn all_existing_and_token_input_forms_reach_the_shared_builders() {
    token_input_forms::run();
}
fn fields(body: &str) -> BTreeSet<String> {
    let item: syn::ItemStruct = syn::parse_str(body).unwrap();
    item.fields
        .iter()
        .map(|field| field.ident.as_ref().unwrap().to_string())
        .collect()
}
/// The sub-key names of `pub struct <name> { .. }` inside a `theme_scale!`
/// invocation's tokens: each comma-separated line, its attributes (`#[..]`,
/// doc comments included) skipped, starts with the sub-key's identifier.
fn theme_scale_fields(tokens: proc_macro2::TokenStream, name: &str) -> Option<BTreeSet<String>> {
    use proc_macro2::TokenTree;
    let trees: Vec<TokenTree> = tokens.into_iter().collect();
    let at = trees.windows(2).position(|w| {
        matches!((&w[0], &w[1]), (TokenTree::Ident(s), TokenTree::Ident(n)) if s == "struct" && n == name)
    })?;
    let Some(TokenTree::Group(body)) = trees.get(at + 2) else {
        return None;
    };
    let mut out = BTreeSet::new();
    let mut at_line_start = true;
    let mut skip_attr = false;
    for tree in body.stream() {
        match tree {
            TokenTree::Punct(p) if p.as_char() == ',' => at_line_start = true,
            TokenTree::Punct(p) if at_line_start && p.as_char() == '#' => skip_attr = true,
            TokenTree::Group(_) if skip_attr => skip_attr = false,
            TokenTree::Ident(id) if at_line_start => {
                out.insert(id.to_string());
                at_line_start = false;
            }
            _ => {}
        }
    }
    Some(out)
}
#[test]
fn theme_scale_field_reader_has_negative_controls() {
    let tokens: proc_macro2::TokenStream = "/// doc\n#[derive(Clone)]\npub struct Ramp {\n    /// a step\n    body: f32 = positive(15.0),\n    #[doc = \"x\"]\n    heading: f32 = positive(25.0),\n}"
        .parse()
        .unwrap();
    assert_eq!(
        theme_scale_fields(tokens.clone(), "Ramp"),
        Some(BTreeSet::from(["body".to_owned(), "heading".to_owned()]))
    );
    assert_eq!(theme_scale_fields(tokens, "Other"), None);
}
#[test]
fn every_type_ramp_field_has_a_public_step() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../openapp-style/src");
    let mut items = Vec::new();
    for entry in std::fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "rs") {
            items.extend(
                syn::parse_file(&std::fs::read_to_string(path).unwrap())
                    .unwrap()
                    .items,
            );
        }
    }
    let mut ramp = None;
    let mut variants = None;
    for item in items {
        match item {
            syn::Item::Struct(s) if s.ident == "TypeScale" => {
                ramp = Some(
                    s.fields
                        .iter()
                        .map(|f| f.ident.as_ref().unwrap().to_string())
                        .collect::<BTreeSet<_>>(),
                );
            }
            // Card w3-26: each scale is ONE `theme_scale!` invocation — its
            // sub-key lines `name: Type = kind(sample),`.
            syn::Item::Macro(m)
                if m.mac
                    .path
                    .segments
                    .last()
                    .is_some_and(|s| s.ident == "theme_scale") =>
            {
                if let Some(found) = theme_scale_fields(m.mac.tokens.clone(), "TypeScale") {
                    ramp = Some(found);
                }
            }
            syn::Item::Enum(e) if e.ident == "TypeStep" => {
                variants = Some(
                    e.variants
                        .iter()
                        .map(|v| v.ident.to_string().to_ascii_lowercase())
                        .collect::<BTreeSet<_>>(),
                );
            }
            _ => {}
        }
    }
    let ramp = ramp.expect("TypeScale");
    let variants = variants.expect("TypeStep: no public type-ramp value door");
    assert_eq!(ramp, variants, "one public step per actual type-ramp field");
}
#[test]
fn type_ramp_completeness_detector_has_negative_controls() {
    let ramp = fields("pub struct Ramp { pub body: f32, pub heading: f32 }");
    assert_ne!(ramp, BTreeSet::from(["body".to_owned()]));
    assert_eq!(
        ramp,
        BTreeSet::from(["body".to_owned(), "heading".to_owned()])
    );
}
#[test]
fn text_semantic_faces_have_one_step_plus_override_source() {
    let src =
        std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/text.rs"))
            .unwrap();
    let parsed = syn::parse_file(&src).unwrap();
    let text = parsed
        .items
        .into_iter()
        .find_map(|item| match item {
            syn::Item::Struct(s) if s.ident == "Text" => Some(s),
            _ => None,
        })
        .expect("Text");
    let names: BTreeSet<_> = text
        .fields
        .iter()
        .filter_map(|f| f.ident.as_ref().map(ToString::to_string))
        .collect();
    assert!(
        !names.contains("title_size") && !names.contains("caption_size"),
        "Text still stores two independent role selectors; use one step + optional override source"
    );
}
#[test]
fn existing_pixel_signal_forms_are_a_compiling_and_running_control() {
    token_legacy_control::run();
}

#[test]
fn stack_margins_use_the_resolved_child_scope_and_follow_live_changes() {
    token_stack_margins::run();
}

#[test]
fn stack_pixel_margin_frames_are_stable_for_each_placement_arm() {
    token_stack_pixels::run();
}

/// In-process probe.
mod token_font_values {

    use openapp_paint::test_support::MockPainter;
    use openapp_style::{
        resolve_style_slots, resolve_style_slots_for_layout, AccessibilityPreferences,
        ComputedStyle, PseudoStates, StyleSlots, Styleable, Theme, TypeStep,
    };
    use openapp_widget::{Styled, Widget};
    use openapp_widgets::text;
    use openapp_widgets_testkit::{paint_prepared_fixture, PaintFixture};
    pub(super) fn run() {
        openapp_widgets_testkit::on_main(|| {
            for theme in [Theme::light(), Theme::dark()] {
                let mut grown = theme.clone();
                grown.type_scale.caption *= 1.5;
                grown.type_scale.small *= 1.5;
                grown.type_scale.body *= 1.5;
                grown.type_scale.title *= 1.5;
                grown.type_scale.heading *= 1.5;
                for (step, size) in [
                    (TypeStep::Caption, theme.type_scale.caption),
                    (TypeStep::Small, theme.type_scale.small),
                    (TypeStep::Body, theme.type_scale.body),
                    (TypeStep::Title, theme.type_scale.title),
                    (TypeStep::Heading, theme.type_scale.heading),
                ] {
                    let widget = text("token probe").font_size(step);
                    for (current, factor) in [(&theme, 1.0), (&grown, 1.5)] {
                        let parent = ComputedStyle::from_theme(current);
                        for scale in [1.0, 1.75] {
                            let mut prefs = AccessibilityPreferences::default();
                            prefs.text_scale = scale;
                            let painted = resolve_style_slots(
                                &parent,
                                widget.style_slots(),
                                &StyleSlots::default(),
                                prefs,
                                PseudoStates::default(),
                            );
                            let measured = resolve_style_slots_for_layout(
                                &parent,
                                widget.style_slots(),
                                &StyleSlots::default(),
                                prefs,
                                PseudoStates::default(),
                            );
                            assert!((painted.font_size - size * factor * scale).abs() < 0.001);
                            assert_eq!(
                                painted.font_size, measured.font_size,
                                "measure and paint must share resolution"
                            );
                        }
                    }
                }
                for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, 0.0] {
                    let widget = text("invalid").font_size(invalid);
                    let parent = ComputedStyle::from_theme(&grown);
                    let resolved = resolve_style_slots(
                        &parent,
                        widget.style_slots(),
                        &StyleSlots::default(),
                        Default::default(),
                        Default::default(),
                    );
                    assert_eq!(
                        resolved.font_size, parent.font_size,
                        "invalid px preserves inherited-size fallback"
                    );
                }
                let px = text("px").font_size(19.0);
                let last_px = text("last").font_size(TypeStep::Heading).font_size(19.0);
                let last_step = text("last").font_size(19.0).font_size(TypeStep::Heading);
                for w in [&px, &last_px] {
                    let resolved = resolve_style_slots(
                        &ComputedStyle::from_theme(&grown),
                        w.style_slots(),
                        &StyleSlots::default(),
                        Default::default(),
                        Default::default(),
                    );
                    assert_eq!(
                        resolved.font_size, 19.0,
                        "px must ignore ramp and last call wins"
                    );
                }
                let resolved = resolve_style_slots(
                    &ComputedStyle::from_theme(&grown),
                    last_step.style_slots(),
                    &StyleSlots::default(),
                    Default::default(),
                    Default::default(),
                );
                assert_eq!(resolved.font_size, grown.type_scale.heading);
                let render = |w: &dyn Widget| {
                    let mut p = MockPainter::new();
                    paint_prepared_fixture(
                        (
                            w,
                            openapp_geo::space::Rect::new(0.0, 0.0, 300.0, 100.0),
                            &PaintFixture::new(&grown),
                        ),
                        &mut p,
                    );
                    p.calls
                        .iter()
                        .filter_map(|c| c.paragraph_intrinsic_size())
                        .map(|s| s.height)
                        .fold(0.0, f32::max)
                };
                assert!(
                    render(&last_step) > render(&last_px),
                    "a step must reach actual shaped text"
                );
            }
        });
    }
}

/// In-process probe.
mod token_inset_values {
    use openapp_geo::Insets;
    use openapp_style::{
        resolve_style_slots, ComputedStyle, Spacing, SpacingInsets, SpacingStep, Style, StyleSlots,
        Styleable, Theme,
    };
    use openapp_widget::{InkSurfaceStyle, Styled, SurfaceStyle, Widget};
    use openapp_widgets::container;
    pub(super) fn run() {
        openapp_widgets_testkit::on_main(|| {
            let theme = Theme::light();
            let mut grown = theme.clone();
            grown.spacing.xs *= 1.5;
            grown.spacing.sm *= 1.5;
            grown.spacing.md *= 1.5;
            grown.spacing.lg *= 1.5;
            grown.spacing.xl *= 1.5;
            let mixed = SpacingInsets::new(
                3.0,
                SpacingStep::Md,
                SpacingStep::Sm.half(),
                SpacingStep::Lg.double(),
            );
            for current in [&theme, &grown] {
                let parent = ComputedStyle::from_theme(current);
                let widget = openapp_widgets::button("inset state witness")
                    .padding(mixed)
                    .hover_style(Style::default().with_padding(SpacingStep::Xl));
                let resolved = resolve_style_slots(
                    &parent,
                    widget.style_slots(),
                    &StyleSlots::default(),
                    Default::default(),
                    Default::default(),
                );
                let expected = mixed.resolve(&current.spacing);
                assert_eq!(resolved.padding, expected);
                assert_eq!(expected.top, 3.0);
                assert_eq!(expected.right, current.spacing.md);
                assert_eq!(expected.bottom, current.spacing.sm / 2.0);
                assert_eq!(expected.left, current.spacing.lg * 2.0);
                let hover = resolve_style_slots(
                    &parent,
                    widget.style_slots(),
                    &StyleSlots::default(),
                    Default::default(),
                    openapp_style::PseudoStates::new().with_hover(true),
                );
                assert_eq!(
                    hover.padding,
                    SpacingInsets::from(SpacingStep::Xl).resolve(&current.spacing)
                );
                for declaration in [
                    SurfaceStyle::new().padding(mixed).padding.unwrap().get(),
                    InkSurfaceStyle::new()
                        .padding(mixed)
                        .surface
                        .padding
                        .unwrap()
                        .get(),
                ] {
                    assert_eq!(declaration.resolve(&current.spacing), expected);
                }
                let margin = container()
                    .margin(mixed)
                    .layout_style_resolved(&parent)
                    .margin
                    .unwrap();
                assert_eq!(
                    margin.resolve(&current.spacing),
                    expected,
                    "margin's resolved declaration has identical geometry"
                );
                let last = container()
                    .padding(SpacingStep::Xl)
                    .padding(Insets::uniform(7.0));
                let resolved = resolve_style_slots(
                    &parent,
                    last.style_slots(),
                    &StyleSlots::default(),
                    Default::default(),
                    Default::default(),
                );
                assert_eq!(resolved.padding, Insets::uniform(7.0));
                for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -2.0] {
                    assert_eq!(
                        SpacingInsets::from(Spacing::Px(bad)).resolve(&current.spacing),
                        Insets::uniform(0.0)
                    );
                }
            }
        });
    }
}

/// In-process probe.
mod token_reactive_values {
    use openapp_geo::{Rect, Size};
    use openapp_platform::{headless::HeadlessHarness, WindowId};
    use openapp_signals::Signal;
    use openapp_style::{SpacingStep, ThemeSpec, TypeStep};
    use openapp_widget::{Styled, WidgetApp};
    use openapp_widgets::{container, text, with_theme};
    fn text_bounds(h: &HeadlessHarness<WidgetApp>) -> Rect {
        let rt = h.app().runtime(WindowId::MAIN).unwrap();
        let arena = rt.arena();
        let mut todo = vec![rt.root().unwrap()];
        while let Some(id) = todo.pop() {
            let w = arena.get(id).unwrap();
            if w.type_name() == "Text" {
                return h.widget_bounds(id).unwrap();
            }
            w.children(&mut todo);
        }
        panic!("Text must actually mount");
    }
    pub(super) fn run() {
        openapp_widgets_testkit::on_main(|| {
            let padding = Signal::new(SpacingStep::Md);
            let face = Signal::new(TypeStep::Body);
            let scoped = Signal::new(ThemeSpec::light());
            let (p, f, t) = (padding.clone(), face.clone(), scoped.clone());
            let app = WidgetApp::new(move || {
                WidgetApp::root(with_theme(
                    t.clone(),
                    container()
                        .align(openapp_geo::Alignment::TopLeft)
                        .padding(p.clone())
                        .body(text("reactive token witness").font_size(f.clone())),
                ))
            });
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: 440.0,
                    height: 200.0,
                };
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let first = text_bounds(&h);
            let frame = h.framebuffer_rgba();
            padding.set(SpacingStep::Lg);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let padded = text_bounds(&h);
            let light = ThemeSpec::light().resolve();
            assert!(
                (padded.origin.x - first.origin.x - (light.spacing.lg - light.spacing.md)).abs()
                    < 0.1,
                "a token Signal write must relayout the mounted child without a click"
            );
            assert_ne!(
                frame,
                h.framebuffer_rgba(),
                "paint follows changed geometry"
            );
            face.set(TypeStep::Heading);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let heading = text_bounds(&h);
            assert!(
                heading.size.height > padded.size.height,
                "type-step Signal write must remeasure: {padded:?} -> {heading:?}"
            );
            let mut spacing = light.spacing.clone();
            spacing.lg *= 1.5;
            let mut ramp = light.type_scale.clone();
            ramp.heading *= 1.5;
            scoped.set(
                ThemeSpec::light()
                    .with_spacing(spacing)
                    .with_type_scale(ramp),
            );
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let grown = text_bounds(&h);
            assert!(
                (grown.origin.x - heading.origin.x - light.spacing.lg * 0.5).abs() < 0.1,
                "step follows the covering scope rather than a captured window theme"
            );
            assert!(grown.size.height > heading.size.height);
        });
    }
}

/// In-process probe.
mod token_input_forms {
    use openapp_geo::Insets;
    use openapp_signals::{MaybeSignal, Signal};
    use openapp_style::{SpacingStep, TypeStep};
    use openapp_widget::{InkSurfaceStyle, Styled, SurfaceStyle};
    use openapp_widgets::{container, text};
    pub(super) fn run() {
        openapp_widgets_testkit::on_main(|| {
            let px = Signal::new(18.0_f32);
            let face = Signal::new(TypeStep::Heading);
            let insets = Signal::new(Insets::uniform(4.0));
            let step = Signal::new(SpacingStep::Md);
            let _ = text("a")
                .font_size(18.0)
                .font_size(px.clone())
                .font_size(px.read_only())
                .font_size(MaybeSignal::<f32>::from(px));
            let _ = text("b")
                .font_size(TypeStep::Heading)
                .font_size(face.clone())
                .font_size(face.read_only())
                .font_size(MaybeSignal::<TypeStep>::from(face));
            let _ = container()
                .padding(Insets::uniform(4.0))
                .padding(insets.clone())
                .padding(insets.read_only())
                .padding(MaybeSignal::<Insets>::from(insets));
            let _ = container()
                .padding(SpacingStep::Md)
                .padding(step.clone())
                .padding(step.read_only())
                .padding(MaybeSignal::<SpacingStep>::from(step.clone()));
            let _ = SurfaceStyle::new()
                .padding(SpacingStep::Md)
                .padding(step.clone())
                .padding(step.read_only());
            let _ = InkSurfaceStyle::new()
                .padding(SpacingStep::Md)
                .padding(step.clone())
                .padding(MaybeSignal::<SpacingStep>::from(step));
            let _ = openapp_widgets::row().margin(SpacingStep::Md);
            let _ = openapp_widgets::column().margin(SpacingStep::Md);
            let _ = container().margin(SpacingStep::Md);
        });
    }
}

/// In-process probe.
mod token_legacy_control {
    use openapp_geo::Insets;
    use openapp_signals::{MaybeSignal, Signal};
    use openapp_style::{resolve_style_slots, ComputedStyle, StyleSlots, Styleable, Theme};
    use openapp_widget::Styled;
    pub(super) fn run() {
        openapp_widgets_testkit::on_main(|| {
            let px = Signal::new(19.0_f32);
            let pad = Signal::new(Insets::uniform(7.0));
            let w = openapp_widgets::text("legacy control").font_size(px.clone());
            let c = openapp_widgets::container().padding(pad.clone());
            let theme = ComputedStyle::from_theme(&Theme::light());
            let resolve = |slots| {
                resolve_style_slots(
                    &theme,
                    slots,
                    &StyleSlots::default(),
                    Default::default(),
                    Default::default(),
                )
            };
            assert_eq!(resolve(w.style_slots()).font_size, 19.0);
            assert_eq!(resolve(c.style_slots()).padding, Insets::uniform(7.0));
            px.set(27.0);
            pad.set(Insets::uniform(11.0));
            assert_eq!(resolve(w.style_slots()).font_size, 27.0);
            assert_eq!(resolve(c.style_slots()).padding, Insets::uniform(11.0));
            let _ = openapp_widgets::text("read-only")
                .font_size(px.read_only())
                .font_size(MaybeSignal::<f32>::from(px));
            let _ = openapp_widgets::container()
                .padding(pad.read_only())
                .padding(MaybeSignal::<Insets>::from(pad));
        });
    }
}

/// In-process probe.
mod token_stack_margins {
    use openapp_geo::{Alignment, Rect, Size};
    use openapp_platform::{headless::HeadlessHarness, WindowId};
    use openapp_signals::Signal;
    use openapp_style::{SpacingInsets, SpacingStep, ThemeSpec};
    use openapp_widget::{Sizable, WidgetApp};
    use openapp_widgets::{container, stack, text, with_theme};
    fn child_bounds(h: &HeadlessHarness<WidgetApp>) -> Rect {
        let rt = h.app().runtime(WindowId::MAIN).unwrap();
        let arena = rt.arena();
        let mut todo = vec![rt.root().unwrap()];
        while let Some(id) = todo.pop() {
            let w = arena.get(id).unwrap();
            let mut children = Vec::new();
            w.children(&mut children);
            if w.type_name() == "Stack" {
                return h
                    .widget_bounds(children[0])
                    .expect("Stack child has committed geometry");
            }
            todo.extend(children);
        }
        panic!("Stack must mount");
    }
    pub(super) fn run() {
        openapp_widgets_testkit::on_main(|| {
            for own_scope in [false, true] {
                let baseline = ThemeSpec::light().resolve().spacing;
                let mut initial = baseline.clone();
                initial.md *= 1.5;
                let ramp = Signal::new(ThemeSpec::light().with_spacing(initial));
                let source = ramp.clone();
                let app = WidgetApp::new(move || {
                    let leaf = container()
                        .body(text("margin witness"))
                        .width(90.0)
                        .height(30.0)
                        .hug();
                    let margin = SpacingInsets::new(3.0, SpacingStep::Sm, 5.0, SpacingStep::Md);
                    if own_scope {
                        let mut scoped = with_theme(source.clone(), leaf)
                            .width(90.0)
                            .height(30.0)
                            .hug();
                        scoped.sizing_mut().margin = Some(margin);
                        WidgetApp::root(stack().align(Alignment::TopLeft).child(scoped))
                    } else {
                        WidgetApp::root(with_theme(
                            source.clone(),
                            stack().align(Alignment::TopLeft).child(leaf.margin(margin)),
                        ))
                    }
                });
                let mut h = {
                    let __w606_mount_app = app;
                    let __w606_mount_size = Size {
                        width: 280.0,
                        height: 140.0,
                    };
                    openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                        .unpainted()
                        .install(__w606_mount_app)
                };
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                let first = child_bounds(&h);
                assert_eq!(
                    first.size,
                    Size {
                        width: 90.0,
                        height: 30.0
                    },
                    "fixture must actually be intrinsic-sized"
                );
                assert!(
                    (first.origin.x - baseline.md * 1.5).abs() < 0.1,
                    "scope={own_scope}: {first:?}"
                );
                assert_eq!(first.origin.y, 3.0, "px top margin stays fixed");
                let mut changed = baseline.clone();
                changed.md *= 2.0;
                ramp.set(ThemeSpec::light().with_spacing(changed));
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                let second = child_bounds(&h);
                assert!(
                    (second.origin.x - baseline.md * 2.0).abs() < 0.1,
                    "live scope={own_scope}: {second:?}"
                );
                assert_eq!(second.origin.y, first.origin.y);
                assert_eq!(
                    second.size, first.size,
                    "intrinsic placement math stays unchanged"
                );
            }
        });
    }
}

/// In-process probe.
mod token_stack_pixels {
    use openapp_geo::{Alignment, Insets, Size};
    use openapp_platform::headless::dump_dir;
    use openapp_style::palette;
    use openapp_widget::{Sizable, Styled, WidgetApp};
    use openapp_widgets::{container, stack, text};
    pub(super) fn run() {
        openapp_widgets_testkit::on_main(|| {
            for (label, align, fill) in [
                ("leading", Alignment::TopLeft, false),
                ("center", Alignment::Center, false),
                ("trailing", Alignment::BottomRight, false),
                ("fill", Alignment::Center, true),
            ] {
                let app = WidgetApp::new(move || {
                    let child = container()
                        .background(palette::NEUTRAL_TEXT_BLACK)
                        .margin(Insets {
                            top: 3.0,
                            right: 7.0,
                            bottom: 11.0,
                            left: 13.0,
                        })
                        .body(text("Px margin parity"));
                    let child = if fill {
                        child.fill()
                    } else {
                        child.width(130.0).height(32.0)
                    };
                    WidgetApp::root(stack().align(align).child(child))
                });
                let mut h = {
                    let __w606_mount_app = app;
                    let __w606_mount_size = Size {
                        width: 280.0,
                        height: 140.0,
                    };
                    openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                        .unpainted()
                        .install(__w606_mount_app)
                };
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                openapp_widgets_testkit::dump(&mut h, &format!("token-stack-px/{label}"))
                    .expect("scenario dump");
                let rt = h.app().runtime(openapp_platform::WindowId::MAIN).unwrap();
                let arena = rt.arena();
                let mut children = Vec::new();
                arena
                    .get(rt.root().unwrap())
                    .unwrap()
                    .children(&mut children);
                let geometry = h.widget_bounds(children[0]).unwrap();
                std::fs::write(
                    dump_dir("token-stack-px").join(format!("{label}.txt")),
                    format!("{geometry:?}\n"),
                )
                .unwrap();
                drop(arena);
                let frame = h.framebuffer_rgba();
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                assert_eq!(
                    frame,
                    h.framebuffer_rgba(),
                    "unchanged px layout is stable: {label}"
                );
            }
        });
    }
}
