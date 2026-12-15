//! ===========================================================================
//! **Style-consistency sniffer #1 — the TOKEN MATRIX SWEEP (mock lane).**
//! ===========================================================================
//!
//! `docs/WIDGETS.md` "Convention — Styling": *every widget's stock appearance
//! is computed on read from the `Theme` tokens* — the colour roles, a
//! `font_family`, four ramps (`type_scale`, `spacing`, `radius`, `elevation`)
//! and the `is_dark` mode bit.
//!
//! This sweep is the behavioral audit of that sentence, token by token. Every
//! roster widget (`style_support::roster`) is MOUNTED in a real `Runtime` (real
//! layout, registered children, prepared geometry) and painted into a
//! `MockPainter` under a base brand and under one variant per token:
//!
//! | variant            | what moves                       | what is compared          |
//! |--------------------|----------------------------------|---------------------------|
//! | `role[i]`          | ONE color role (`ROLE_NAMES`)    | fills, strokes, shadows, text ink |
//! | `mode`             | `is_dark` only (same roles)      | the same                  |
//! | `radius`           | every radius step                | rounded-rect radii        |
//! | `type_scale`       | every type step                  | paragraph font sizes      |
//! | `font_family`      | the family token                 | paragraph families        |
//! | `elevation`        | every shadow preset              | drawn shadows             |
//! | `spacing`          | the whole ramp ×1.5              | the widget's box + rect / paragraph geometry |
//!
//! Text ink, family and size come from the paragraph's `PaintCacheKey`
//! (`paragraph_inputs_for_test`) — the mock records no pixels, but the key
//! carries exactly the inputs the widget shaped its label with.
//!
//! # Verdicts (each failure line names the widget, the value, the token)
//!
//! * a widget that reads NO color role at all (with the cause per color:
//!   a mode-switched constant moves with `is_dark` only; a true constant
//!   moves with nothing);
//! * a hardcoded FOREIGN color — not a role, not a `defaults` pack value, not
//!   a palette constant, not fixture content — that no role moves;
//! * a MODE-SWITCHED constant — a colour that moves with `is_dark` alone and
//!   under no single-role move (a `_LIGHT` / `_DARK` pair on the mode bit);
//! * a label whose ink no role moves;
//! * a rounded rect whose radius the `radius` ramp does not move (pills and
//!   circles — radius = half the short side — are geometry, and exempt);
//! * a label whose size the `type_scale` ramp does not move (a label the
//!   roster declares geometry-sized must follow its box on a second mount);
//! * a label whose family the `font_family` token does not move;
//! * a label that ignores the INHERITED `text_transform` / `text_decoration`
//!   a parent sets (`Styled`, `cascade.rs`): it must shape the transformed
//!   display text AND carry the decoration;
//! * CONTENT that takes chrome typography (the content-vs-label rule below);
//! * a drawn shadow the `elevation` ramp does not move;
//! * a widget with a PADDED CONTENT BOX (a label laid inside its own box) whose
//!   box and geometry the `spacing` ramp does not move (card `padding-defaults`:
//!   stock padding / gaps come from the default pack, the pack from
//!   `theme.spacing`). A widget with no label inset inside its box — an
//!   indicator, a rule, a stock-zero container — has only geometry, and is
//!   recognised by that observation, never by name;
//! * a widget type that `impl Widget` in the crate but is not in the roster.
//!
//! # Content vs label (card `w5-74`)
//!
//! A LABEL is chrome: it takes the inherited `text_transform` /
//! `text_decoration` and its size comes from the `type_scale` ramp. CONTENT is
//! a value a host paints from its MODEL (a sheet cell): it takes no chrome
//! transformation or decoration, and its size is the content channel (the
//! host's content size under the reading scale), not the ramp. The sweep
//! classifies by the kind the paragraph is stamped with
//! (`openapp_paint::TextKind`, through the one content door
//! `typography::content_paragraph`) — never by "any paragraph", never by
//! widget. The ramp and inherited-property arms read labels; the content arm
//! reads content, in the other direction. Ink, family and every other arm read
//! both. Scope today: model values a host paints itself (SheetView); rows a
//! collection builds from widgets and an editor's value are outside the rule
//! until ruled.
//!
//! # Status
//!
//! RED on the branch until the named widgets derive the named value from the
//! named token. There is no allow-list.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::{defaults, palette, TextDecoration, TextTransform, Theme};
use openapp_text::TextTransformExt;
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{container, custom_paint, Styled};

use crate::common::on_main;
use crate::style_support::roster::{
    brand_a, brand_b, framed, rgb_key, rgba_key, roles, roster, with_elevation_moved,
    with_font_family_moved, with_mode_flipped, with_radius_moved, with_role_moved,
    with_spacing_moved, with_type_scale_moved, Case, Class, Oracle, ROLE_NAMES,
};

use crate::native_paint_recorder;
use native_paint_recorder::NativePaintRecorder;

const VIEW: Size = Size {
    width: 640.0,
    height: 480.0,
};

// ─────────────────────────────────────────────────────────────────────────────
// ONE MOUNTED FRAME, as facts.
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Default, Clone, PartialEq)]
struct Frame {
    /// Every solid color handed to a fill / stroke / shadow / gradient stop.
    colors: BTreeSet<u32>,
    /// Rounded-rect radii in centi-px, EXCLUDING pills / circles.
    radii: BTreeSet<u32>,
    /// Drawn shadows: (rgba, blur centi, dx centi, dy centi).
    shadows: BTreeSet<(u32, i64, i64, i64)>,
    /// Keyed paragraphs: text → (family, size centi-px, ink rgba).
    labels: BTreeMap<String, (String, u32, u32)>,
    /// Keyed paragraphs: text → the decoration byte the key carries.
    label_decorations: BTreeMap<String, Option<u8>>,
    /// Keyed paragraphs stamped CONTENT (`TextKind::Content`, card `w5-74`);
    /// every other keyed paragraph is a label. They stay in `labels` too, for
    /// the arms that read both.
    content: BTreeSet<String>,
    /// Paragraphs with no cache key (rich editors) — ink not observable here.
    keyless_paragraphs: usize,
    /// Every rect + paragraph origin, rounded — the geometry fingerprint.
    geometry: BTreeSet<(i64, i64, i64, i64)>,
    /// Origins (centi-px) of every paragraph that shaped at least one glyph.
    label_origins: BTreeSet<(i64, i64)>,
    /// The probed widget's own laid-out box (centi-px), when the probe located
    /// it in the mounted arena ([`mounted_case`]).
    widget: Option<(i64, i64, i64, i64)>,
}

fn centi(v: f32) -> i64 {
    (v * 100.0).round() as i64
}

fn push_paint(out: &mut BTreeSet<u32>, p: &Paint) {
    match p {
        Paint::Solid(c) => {
            out.insert(rgba_key(*c));
        }
        Paint::LinearGradient(g) => out.extend(g.stops.iter().map(|(_, c)| rgba_key(*c))),
        Paint::RadialGradient(g) => out.extend(g.stops.iter().map(|(_, c)| rgba_key(*c))),
        _ => {}
    }
}

fn covers_view(r: &Rect) -> bool {
    r.origin.x <= 0.5
        && r.origin.y <= 0.5
        && r.size.width >= VIEW.width - 0.5
        && r.size.height >= VIEW.height - 0.5
}

fn absorb(frame: &mut Frame, m: &MockPainter) {
    for call in &m.calls {
        match call {
            PaintCall::FillRect { rect, paint } => {
                // A full-viewport fill is the window clear, not the widget.
                if covers_view(rect) {
                    continue;
                }
                push_paint(&mut frame.colors, paint);
                frame.geometry.insert((
                    centi(rect.origin.x),
                    centi(rect.origin.y),
                    centi(rect.size.width),
                    centi(rect.size.height),
                ));
            }
            PaintCall::FillRrect {
                rect,
                radius,
                paint,
            }
            | PaintCall::StrokeRrect {
                rect,
                radius,
                paint,
            } => {
                if covers_view(rect) {
                    continue;
                }
                push_paint(&mut frame.colors, paint);
                frame.geometry.insert((
                    centi(rect.origin.x),
                    centi(rect.origin.y),
                    centi(rect.size.width),
                    centi(rect.size.height),
                ));
                let half_short = rect.size.width.min(rect.size.height) / 2.0;
                let is_pill = (*radius - half_short).abs() < 0.75 || *radius >= half_short;
                if *radius > 0.5 && !is_pill {
                    frame.radii.insert((*radius * 100.0).round() as u32);
                }
            }
            PaintCall::StrokePath { paint, .. } => push_paint(&mut frame.colors, paint),
            PaintCall::DrawShadow { shadow } => {
                frame.colors.insert(rgba_key(shadow.color));
                frame.shadows.insert((
                    rgba_key(shadow.color),
                    centi(shadow.blur),
                    centi(shadow.offset.x),
                    centi(shadow.offset.y),
                ));
            }
            _ => {}
        }
    }
    // `fill_circle` is recorded beside `calls` (the call itself is only an
    // `Other` marker there): an Avatar's status dot + its ring, a Radio's dot.
    // Their colours are chrome like any fill — reading only `calls` made every
    // circle invisible to the colour verdicts (card `w3-04`). Colours only: a
    // circle has no radius step to audit and adds nothing to the geometry
    // fingerprint the spacing arm compares.
    for circle in &m.circles {
        push_paint(&mut frame.colors, &circle.paint);
    }
    for rec in &m.paragraph_records {
        frame.geometry.insert((
            centi(rec.origin.x),
            centi(rec.origin.y),
            centi(rec.intrinsic_size.width),
            centi(rec.intrinsic_size.height),
        ));
        if rec.glyph_count == 0 {
            continue;
        }
        frame
            .label_origins
            .insert((centi(rec.origin.x), centi(rec.origin.y)));
        match &rec.cache_key {
            Some(key) => {
                let (text, family, size, rgba) = key.paragraph_inputs_for_test();
                frame
                    .labels
                    .insert(text.to_string(), (family.to_string(), size, rgba));
                frame
                    .label_decorations
                    .insert(text.to_string(), key.paragraph_decoration_for_test());
                if key.paragraph_text_kind_for_test() == openapp_paint::TextKind::Content {
                    frame.content.insert(text.to_string());
                }
            }
            None => frame.keyless_paragraphs += 1,
        }
    }
}

/// Retain logical style inputs but use the actual painter-state transform for
/// every spatial observation. No raw Mock coordinate is treated as native.
fn absorb_native(frame: &mut Frame, painter: &NativePaintRecorder) {
    let mut current = Frame::default();
    absorb(&mut current, painter.logical());
    current.geometry.clear();
    current.label_origins.clear();
    for rect in &painter.rectangles {
        current.geometry.insert((
            centi(rect.origin.x),
            centi(rect.origin.y),
            centi(rect.size.width),
            centi(rect.size.height),
        ));
    }
    assert_eq!(
        painter.paragraphs.len(),
        painter.logical().paragraph_records.len()
    );
    assert_eq!(painter.paragraph_rectangles.len(), painter.paragraphs.len());
    for ((origin, rect), record) in painter
        .paragraphs
        .iter()
        .zip(&painter.paragraph_rectangles)
        .zip(&painter.logical().paragraph_records)
    {
        current.geometry.insert((
            centi(rect.origin.x),
            centi(rect.origin.y),
            centi(rect.size.width),
            centi(rect.size.height),
        ));
        if record.glyph_count > 0 {
            current
                .label_origins
                .insert((centi(origin.x), centi(origin.y)));
        }
    }
    frame.colors.extend(current.colors);
    frame.radii.extend(current.radii);
    frame.shadows.extend(current.shadows);
    frame.labels.extend(current.labels);
    frame.label_decorations.extend(current.label_decorations);
    frame.content.extend(current.content);
    frame.keyless_paragraphs += current.keyless_paragraphs;
    frame.geometry.extend(current.geometry);
    frame.label_origins.extend(current.label_origins);
}

/// Resolve one actual live node, then attribute ink only to that node's shown
/// subtree. Trigger/anchor paint cannot supply the observed body's token reads.
fn capture_case(runtime: &mut Runtime, type_name: &str) -> Frame {
    let id = {
        (runtime)
            .find(openapp_platform::query::Query::type_name(type_name))
            .first()
            .copied()
    }
    .unwrap_or_else(|| panic!("{type_name}: missing canonical live node"));
    let mut owners = std::collections::HashSet::new();
    {
        let arena = runtime.arena();
        let mut stack = vec![id];
        while let Some(next) = stack.pop() {
            if arena
                .visibility(next)
                .eq(&openapp_widget::Visibility::HiddenSubtree)
                || !owners.insert(next)
            {
                continue;
            }
            arena
                .get(next)
                .expect("live observed child")
                .children(&mut stack);
        }
    }
    let rect = runtime.native_allocation_for_test(id).unwrap_or_else(|| panic!(
        "{type_name} ({id:?}): no native allocation; committed={:?}, hidden={}, live_roots={:?}",
        runtime.bounds_for_test_support().get(id), runtime.arena().visibility(id).eq(&openapp_widget::Visibility::HiddenSubtree), runtime.live_geometry_roots_for_test()));
    runtime.mark_root_paint_dirty_window_scoped();
    let mut painter = NativePaintRecorder::for_widgets(owners);
    runtime.paint(&mut painter);
    let mut frame = Frame::default();
    absorb_native(&mut frame, &painter);
    frame.widget = Some((
        centi(rect.origin.x),
        centi(rect.origin.y),
        centi(rect.size.width),
        centi(rect.size.height),
    ));
    frame
}

/// Mount `build()` in a fresh `Runtime` under `theme`, paint three frames into
/// recording painters, and return the union of facts.
fn mounted_frame(theme: &Theme, build: fn() -> Box<dyn Widget>) -> Frame {
    mounted_root(theme, move || Box::new(framed(build())))
}

/// Mount one roster case like [`mounted_frame`], and also record the widget's
/// own laid-out box: the first node (depth-first from the root) whose short
/// `type_name` is the case's.
fn mounted_case(theme: &Theme, case: &Case) -> Frame {
    mounted_case_mode(theme, case, false, false)
}

/// Route by declared installation semantics; every branch still paints a real
/// mounted widget. Explicit scopes vary their OWN input with a fixed outer brand.
fn mounted_case_mode(theme: &Theme, case: &Case, hugging: bool, inherited: bool) -> Frame {
    use crate::style_support::new_fixture_support::{self, Contract};
    let build = if matches!(case.fixture_contract, Contract::EmptyStructure) {
        case.nonempty_companion
            .expect("empty structure requires its declared populated token fixture")
    } else {
        case.build
    };
    let scoped = matches!(case.fixture_contract, Contract::ExplicitTheme);
    let content = if scoped {
        Some(
            case.scoped_content
                .expect("explicit scope requires a declared content companion"),
        )
    } else {
        None
    };
    let input = theme.clone();
    let root = move || -> Box<dyn Widget> {
        let child = content.unwrap_or(build)();
        let child: Box<dyn Widget> = if inherited {
            Box::new(
                container()
                    .text_transform(TextTransform::Uppercase)
                    .text_decoration(TextDecoration::Underline)
                    .body(child),
            )
        } else {
            child
        };
        let child: Box<dyn Widget> = if scoped {
            Box::new(openapp_widgets::with_theme(
                openapp_style::ThemeSpec::from_roles(input.clone(), input.is_dark()),
                child,
            ))
        } else {
            child
        };
        if hugging {
            Box::new(
                openapp_widgets::column()
                    .align(openapp_layout::AlignItems::Start)
                    .child(
                        openapp_widgets::row()
                            .align(openapp_layout::AlignItems::Start)
                            .child(child),
                    ),
            )
        } else {
            Box::new(framed(child))
        }
    };
    let outer = if scoped { brand_a() } else { theme.clone() };
    let opened = matches!(
        case.fixture_contract,
        Contract::PopupBody { .. }
            | Contract::Presented { .. }
            | Contract::FindBar
            | Contract::DetachedTooltip
    );
    if opened {
        if matches!(case.fixture_contract, Contract::FindBar) {
            // Text models still need their concrete registry before root construction.
            // The FindBar fixture protocol configures its actual window capability.

            openapp_text::install_default_text_model_registry_factory();
        }
        let app = openapp_widget::WidgetApp::new(move || openapp_widget::WidgetApp::root(root()))
            .theme(Signal::new(outer));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = VIEW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        if matches!(case.fixture_contract, Contract::FindBar) {
            let app = harness.app();
            assert!(
                app.runtime(app.primary_window())
                    .unwrap()
                    .arena()
                    .findable_registry()
                    .count()
                    > 0,
                "FindBar fixture must have a real registered document before opening"
            );
        }
        let observed = match case.fixture_contract {
            Contract::PopupBody { observed, .. } | Contract::Presented { observed } => observed,
            _ => case.type_name,
        };
        new_fixture_support::prepare(&mut harness, case.fixture_contract, observed)
            .unwrap_or_else(|error| panic!("{}: actual opening failed: {error}", case.name))
            .expect("detached contract must produce an observed allocation");
        let window = harness.app().primary_window();
        let runtime = harness
            .app_mut()
            .runtime_mut(window)
            .expect("actual receiving runtime");
        assert!(
            {
                (runtime)
                    .find(openapp_platform::query::Query::type_name(case.type_name))
                    .first()
                    .copied()
            }
            .is_some(),
            "{}: declared fixture node {} must exist in the canonical live forest",
            case.name,
            case.type_name
        );
        // A popup controller can legitimately have zero layout extent. Its
        // declared observed body owns the actual ink and allocation under test.
        capture_case(runtime, observed)
    } else {
        let (mut runtime, _) = mounted_runtime(&outer, root);
        capture_case(&mut runtime, case.type_name)
    }
}

fn mounted_build(theme: &Theme, build: fn() -> Box<dyn Widget>, type_name: &str) -> Frame {
    let (rt, mut frame) = mounted_runtime(theme, move || Box::new(framed(build())));
    frame.widget = locate_in(&rt, type_name);
    frame
}

/// The laid-out box (centi-px) of the first node, depth-first from the root,
/// whose short `type_name` is `type_name`.
fn locate_in(rt: &Runtime, type_name: &str) -> Option<(i64, i64, i64, i64)> {
    let id = {
        (rt).find(openapp_platform::query::Query::type_name(type_name))
            .first()
            .copied()
    }?;
    rt.native_allocation_for_test(id).map(|rect| {
        (
            centi(rect.origin.x),
            centi(rect.origin.y),
            centi(rect.size.width),
            centi(rect.size.height),
        )
    })
}

/// Mount one roster case in a HUGGING frame — a start-aligned row inside a
/// start-aligned column, so the widget takes its content size on both axes —
/// and record its own laid-out box like [`mounted_case`].
fn mounted_hugging(theme: &Theme, case: &Case) -> Frame {
    mounted_case_mode(theme, case, true, false)
}
fn mounted_root(theme: &Theme, root: impl FnOnce() -> Box<dyn Widget>) -> Frame {
    mounted_runtime(theme, root).1
}

/// [`mounted_root`], keeping the runtime so a probe can read its arena.
fn mounted_runtime(theme: &Theme, root: impl FnOnce() -> Box<dyn Widget>) -> (Runtime, Frame) {
    let mut rt = Runtime::new(WindowId::MAIN);
    rt.subscribe_theme(Signal::new(theme.clone()));
    let root_widget = rt.scope_run(root);
    let (root, _) = rt.insert_dyn_scoped(root_widget);
    rt.set_root(root);
    let mut frame = Frame::default();
    for _ in 0..3 {
        let mut p = NativePaintRecorder::new();
        rt.tick(&[], VIEW, &mut p);
        absorb_native(&mut frame, &p);
    }
    (rt, frame)
}

// ─────────────────────────────────────────────────────────────────────────────
// THE PROBE — one widget under the base brand and every token variant.
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Variant {
    Role(usize),
    Mode,
    Radius,
    TypeScale,
    FontFamily,
    Elevation,
    Spacing,
}

fn themed(base: &Theme, v: Variant) -> Theme {
    match v {
        Variant::Role(i) => with_role_moved(base, i),
        Variant::Mode => with_mode_flipped(base),
        Variant::Radius => with_radius_moved(base),
        Variant::TypeScale => with_type_scale_moved(base),
        Variant::FontFamily => with_font_family_moved(base),
        Variant::Elevation => with_elevation_moved(base),
        Variant::Spacing => with_spacing_moved(base),
    }
}

struct Probe {
    name: &'static str,
    content_font_family: Option<&'static str>,
    base: Frame,
    variants: BTreeMap<Variant, Frame>,
    /// The fixture's data colours: caller `content` + what the widget
    /// `derived` from its data (the roster's datum, never a guess).
    content: Vec<Color>,
}

impl Probe {
    fn v(&self, v: Variant) -> &Frame {
        &self.variants[&v]
    }

    /// Roles (by index) under which the widget's colors OR label ink moved.
    fn roles_read(&self) -> Vec<usize> {
        (0..ROLE_NAMES.len())
            .filter(|i| {
                let f = self.v(Variant::Role(*i));
                f.colors != self.base.colors || ink_of(f) != ink_of(&self.base)
            })
            .collect()
    }

    fn paints_ink(&self) -> bool {
        !self.base.colors.is_empty() || !self.base.labels.is_empty()
    }
}

fn ink_of(f: &Frame) -> BTreeMap<&str, u32> {
    f.labels
        .iter()
        .map(|(t, (_, _, c))| (t.as_str(), *c))
        .collect()
}

fn probe_all(variants: &[Variant]) -> Vec<Probe> {
    let variants = variants.to_vec();
    on_main(move || {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let base_theme = brand_a();
        roster()
            .iter()
            .map(|case: &Case| Probe {
                name: case.name,
                content_font_family: case.content_font_family,
                base: mounted_case(&base_theme, case),
                variants: variants
                    .iter()
                    .map(|v| (*v, mounted_case(&themed(&base_theme, *v), case)))
                    .collect(),
                content: case
                    .content
                    .iter()
                    .copied()
                    .chain(case.derived.iter().copied())
                    .collect(),
            })
            .collect()
    })
}

fn all_roles() -> Vec<Variant> {
    (0..ROLE_NAMES.len()).map(Variant::Role).collect()
}

fn hex(v: u32) -> String {
    format!("0x{v:08X}")
}

fn hex_list<'a>(set: impl IntoIterator<Item = &'a u32>) -> String {
    set.into_iter()
        .map(|v| hex(*v))
        .collect::<Vec<_>>()
        .join(", ")
}

fn key_color(k: u32) -> Color {
    Color::rgba((k >> 24) as u8, (k >> 16) as u8, (k >> 8) as u8, k as u8)
}

// ─────────────────────────────────────────────────────────────────────────────
// COLOR ROLES
// ─────────────────────────────────────────────────────────────────────────────

fn print_role_matrix(probes: &[Probe]) {
    eprintln!(
        "\n── widget × color-role dependency matrix (● = paint moved when ONLY that role moved) ──"
    );
    eprintln!(
        "{:<20}{}  mode",
        "",
        ROLE_NAMES
            .iter()
            .map(|r| format!("{:<14}", r))
            .collect::<String>()
    );
    for p in probes {
        if !p.paints_ink() {
            eprintln!("{:<20}(paints no ink when mounted)", p.name);
            continue;
        }
        let read = p.roles_read();
        let cells: String = (0..ROLE_NAMES.len())
            .map(|i| format!("{:<14}", if read.contains(&i) { "●" } else { "·" }))
            .collect();
        let mode = p.v(Variant::Mode);
        let mode_moved = mode.colors != p.base.colors || ink_of(mode) != ink_of(&p.base);
        eprintln!(
            "{:<20}{}  {}",
            p.name,
            cells,
            if mode_moved { "●" } else { "·" }
        );
    }
    eprintln!();
}

/// **theme-roles** — every colour role has a READER: moving the role alone
/// moves something some roster case paints (the roster carries the off-default
/// variant cases — Destructive / Secondary button, each toast kind, a
/// misspelled editor, each badge / banner severity — so a role read only off
/// the default is credited). An unread role is a dead token: a brand that sets
/// it changes nothing.
#[test]
fn every_color_role_has_a_reader() {
    let probes = probe_all(&all_roles());
    let unread: Vec<&str> = (0..ROLE_NAMES.len())
        .filter(|i| !probes.iter().any(|p| p.roles_read().contains(i)))
        .map(|i| ROLE_NAMES[i])
        .collect();
    assert!(
        unread.is_empty(),
        "{} colour role(s) no widget reads — moving the role alone moved nothing \
         any roster case paints: {unread:?}",
        unread.len()
    );
}

#[test]
fn every_widget_reads_at_least_one_color_role() {
    let mut variants = all_roles();
    variants.push(Variant::Mode);
    let probes = probe_all(&variants);
    print_role_matrix(&probes);
    let mut offenders = Vec::new();
    for p in &probes {
        if !p.paints_ink() || !p.roles_read().is_empty() {
            continue;
        }
        let mode = p.v(Variant::Mode);
        let oracle = Oracle::for_theme(&brand_a(), &p.content);
        let chrome: Vec<String> = p
            .base
            .colors
            .iter()
            .filter(|k| oracle.classify(key_color(**k)) != Class::Content)
            .map(|k| {
                let cause = if mode.colors.contains(k) {
                    "true constant"
                } else {
                    "mode-switched constant: moves with `is_dark` only"
                };
                format!(
                    "{} [{:?}, {cause}]",
                    hex(*k),
                    oracle.classify(key_color(*k))
                )
            })
            .collect();
        let ink: Vec<String> = p
            .base
            .labels
            .iter()
            .map(|(t, (_, _, c))| {
                let cause = if mode.labels.get(t).map(|l| l.2) == Some(*c) {
                    "true constant"
                } else {
                    "mode-switched constant"
                };
                format!("label {t:?} ink {} [{cause}]", hex(*c))
            })
            .collect();
        if chrome.is_empty() && ink.is_empty() {
            continue; // only fixture content was painted
        }
        offenders.push(format!(
            "{}: moving each colour role ALONE changed nothing it paints — {}",
            p.name,
            chrome.into_iter().chain(ink).collect::<Vec<_>>().join("; ")
        ));
    }
    assert!(
        offenders.is_empty(),
        "{} widget(s) read no color role at all (WIDGETS.md \"Convention — \
         Styling\": every widget's stock appearance is a function of the Theme \
         tokens). Derive each color from a role — a `defaults` helper that only \
         selects on `is_dark` is not a token read:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

#[test]
fn no_widget_paints_a_hardcoded_foreign_color() {
    let probes = probe_all(&all_roles());
    let mut offenders = Vec::new();
    for p in &probes {
        let oracle = Oracle::for_theme(&brand_a(), &p.content);
        let constant: Vec<u32> = p
            .base
            .colors
            .iter()
            .filter(|k| oracle.classify(key_color(**k)) == Class::Foreign)
            .filter(|k| (0..ROLE_NAMES.len()).all(|i| p.v(Variant::Role(i)).colors.contains(k)))
            .copied()
            .collect();
        if !constant.is_empty() {
            offenders.push(format!(
                "{}: [{}] is not a theme role, not an `openapp_style::defaults` pack \
                 value, not an `openapp_style::palette` constant, not fixture content, \
                 and no role moves it — a literal in a paint body",
                p.name,
                hex_list(&constant)
            ));
        }
    }
    assert!(
        offenders.is_empty(),
        "{} widget(s) paint a hardcoded color with no theme home:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

#[test]
fn every_label_ink_tracks_a_color_role() {
    let probes = probe_all(&all_roles());
    let mut offenders = Vec::new();
    for p in &probes {
        for (text, (_, _, ink)) in &p.base.labels {
            let moved = (0..ROLE_NAMES.len()).any(|i| {
                p.v(Variant::Role(i))
                    .labels
                    .get(text)
                    .map(|l| l.2 != *ink)
                    .unwrap_or(true)
            });
            if !moved {
                offenders.push(format!(
                    "{}: label {text:?} is inked {} under every single-role move — its \
                     text color is not the cascaded `color` / `on_accent` and not any \
                     other role",
                    p.name,
                    hex(*ink)
                ));
            }
        }
        if p.base.keyless_paragraphs > 0 {
            eprintln!(
                "{}: {} paragraph(s) carry no cache key — their ink is checked in the pixel lane",
                p.name, p.base.keyless_paragraphs
            );
        }
    }
    assert!(
        offenders.is_empty(),
        "{} label(s) are inked with a color no theme role moves (inherited \
         `color` reaches a widget through the cascade rooted at \
         `ComputedStyle::from_theme`):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// NON-COLOR TOKENS
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn radius_ramp_reaches_every_rounded_rect() {
    let probes = probe_all(&[Variant::Radius]);
    let mut offenders = Vec::new();
    for p in &probes {
        let stuck: Vec<String> = p
            .base
            .radii
            .intersection(&p.v(Variant::Radius).radii)
            .map(|r| format!("{:.2}px", *r as f32 / 100.0))
            .collect();
        if !stuck.is_empty() {
            offenders.push(format!(
                "{}: rounded rect radius [{}] is identical after EVERY `theme.radius` \
                 step was tripled (pills / circles are exempt) — it is not derived from the ramp",
                p.name,
                stuck.join(", ")
            ));
        }
    }
    assert!(
        offenders.is_empty(),
        "{} widget(s) round their chrome with a radius the `radius` ramp does \
         not move. Read a named step (`theme.radius.sm` / `md` / `lg` / `xl`):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// The roster's `resized` datum, mounted: for every case whose label is sized
/// by its own geometry, the same fixture at its second box size.
fn resized_frames() -> BTreeMap<&'static str, Frame> {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let base = brand_a();
        roster()
            .iter()
            .filter_map(|case| {
                let build = case.resized?;
                Some((case.name, mounted_build(&base, build, case.type_name)))
            })
            .collect()
    })
}

#[test]
fn type_scale_ramp_reaches_every_label() {
    let probes = probe_all(&[Variant::TypeScale]);
    let resized = resized_frames();
    let mut offenders = Vec::new();
    for p in &probes {
        // Labels only: content sizes by the content channel (the content arm).
        for (text, (_, size, _)) in p
            .base
            .labels
            .iter()
            .filter(|(t, _)| !p.base.content.contains(*t))
        {
            if p.v(Variant::TypeScale).labels.get(text).map(|l| l.1) == Some(*size) {
                // A label the roster declares GEOMETRY-sized (an Avatar's
                // initials) must then follow its box: shaped at another size
                // on the second mount. A literal size follows neither.
                if let Some(second) = resized.get(p.name) {
                    let follows_box = second.labels.get(text).is_some_and(|l| l.1 != *size);
                    if !follows_box {
                        offenders.push(format!(
                            "{}: label {text:?} is shaped at {:.2}px under every \
                             `theme.type_scale` step AND at the roster's second box size — \
                             neither the ramp nor its own geometry sizes it",
                            p.name,
                            *size as f32 / 100.0
                        ));
                    }
                    continue;
                }
                offenders.push(format!(
                    "{}: label {text:?} is shaped at {:.2}px before and after every \
                     `theme.type_scale` step was scaled ×1.5 — a literal font size",
                    p.name,
                    *size as f32 / 100.0
                ));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "{} label(s) ignore the `type_scale` ramp (theme.rs \"THE SUB-THEME RULE\": \
         a widget whose type ramp differs from body text reads a NAMED `TypeScale` \
         step off the cascade — never an absolute size):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

#[test]
fn font_family_token_reaches_every_label() {
    let probes = probe_all(&[Variant::FontFamily]);
    let mut offenders = Vec::new();
    for p in &probes {
        for (text, (family, _, _)) in &p.base.labels {
            // Pin an explicitly declared host face positively in both frames.
            if p.base.content.contains(text)
                && let Some(expected) = p.content_font_family
            {
                let variant = p
                    .v(Variant::FontFamily)
                    .labels
                    .get(text)
                    .map(|l| l.0.as_str());
                if family != expected || variant != Some(expected) {
                    offenders.push(format!("{}: content {text:?} must retain its declared {expected:?} face, got {family:?}/{variant:?}",p.name));
                }
                continue;
            }
            if p.v(Variant::FontFamily).labels.get(text).map(|l| &l.0) == Some(family) {
                offenders.push(format!(
                    "{}: label {text:?} is shaped in {family:?} although \
                     `theme.font_family` moved to \"Menlo\" — a literal family",
                    p.name
                ));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "{} label(s) ignore `theme.font_family` (an INHERITED property — it \
         reaches every widget through the cascade):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

#[test]
fn elevation_ramp_reaches_every_shadow() {
    let probes = probe_all(&[Variant::Elevation]);
    let mut offenders = Vec::new();
    for p in &probes {
        let stuck: Vec<String> = p
            .base
            .shadows
            .intersection(&p.v(Variant::Elevation).shadows)
            .map(|(c, blur, dx, dy)| {
                format!(
                    "{} blur {:.1} offset ({:.1}, {:.1})",
                    hex(*c),
                    *blur as f32 / 100.0,
                    *dx as f32 / 100.0,
                    *dy as f32 / 100.0
                )
            })
            .collect();
        if !stuck.is_empty() {
            offenders.push(format!(
                "{}: shadow [{}] is identical after every `theme.elevation` preset \
                 was replaced — a private shadow beside the elevation ramp",
                p.name,
                stuck.join("; ")
            ));
        }
    }
    assert!(
        offenders.is_empty(),
        "{} widget(s) draw a shadow the `elevation` ramp does not move:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// Card `padding-defaults` — stock padding and gaps come from each control's
/// default pack, and the pack from `theme.spacing`. Scaling the WHOLE ramp
/// ×1.5 must move every widget that has a padded content box: its solved box
/// or its rect / label geometry changes, in the definite frame or in a
/// hugging (start-aligned row + column) frame — at the stock type ramp, or
/// with the labels grown by the `type_scale` ramp (so a size floor that
/// dominates the stock labels, e.g. a segment's minimum width, cannot mask
/// the padding).
///
/// "Padded content box" is OBSERVED, not listed. Padding is the space between
/// a box and the content that sizes it, so a widget has one when (a) in the
/// hugging frame its box follows its content — it grows when the `type_scale`
/// ramp grows its labels — and (b) a label sits inside the box, not flush with
/// its leading edge. A widget whose box does not follow its content (a
/// fixed-size glyph box, a fill surface) or with no inset label (an indicator,
/// a rule, a stock-zero container) has only geometry, and is exempt by that
/// observation.
#[test]
fn spacing_ramp_reaches_every_padded_widget() {
    let (probes, hugged) = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let base = brand_a();
        let spacing = themed(&base, Variant::Spacing);
        let types = themed(&base, Variant::TypeScale);
        let types_spacing = themed(&types, Variant::Spacing);
        let probes: Vec<(&'static str, Frame, Frame)> = roster()
            .iter()
            .map(|case| {
                (
                    case.name,
                    mounted_case(&base, case),
                    mounted_case(&spacing, case),
                )
            })
            .collect();
        let hugged: Vec<(Frame, Frame, Frame, Frame)> = roster()
            .iter()
            .map(|case| {
                (
                    mounted_hugging(&base, case),
                    mounted_hugging(&spacing, case),
                    mounted_hugging(&types, case),
                    mounted_hugging(&types_spacing, case),
                )
            })
            .collect();
        (probes, hugged)
    });
    let mut offenders = Vec::new();
    let mut geometry_only = Vec::new();
    for ((name, base, scaled), (hug, hug_scaled, hug_types, hug_types_scaled)) in
        probes.iter().zip(&hugged)
    {
        let (Some(bounds), Some(hug_bounds)) = (base.widget, hug.widget) else {
            offenders.push(format!(
                "{name}: its node was not found in the mounted arena — the probe cannot \
                 observe its content box"
            ));
            continue;
        };
        let size = |f: &Frame| f.widget.map(|w| (w.2, w.3));
        let follows_content = size(hug_types) != size(hug);
        // The label nearest the leading edge; a padded box has none flush.
        let inset = hug
            .label_origins
            .iter()
            .map(|(x, _)| x - hug_bounds.0)
            .min();
        let inset = inset.filter(|dx| *dx > 50);
        let (true, Some(inset)) = (follows_content, inset) else {
            geometry_only.push(*name);
            continue;
        };
        let moved = scaled.widget != base.widget
            || scaled.geometry != base.geometry
            || hug_scaled.widget != hug.widget
            || hug_scaled.geometry != hug.geometry
            || hug_types_scaled.widget != hug_types.widget
            || hug_types_scaled.geometry != hug_types.geometry;
        if !moved {
            offenders.push(format!(
                "{name}: its content-sized box lays a label {:.2}px inside (hugging box \
                 {:.2}×{:.2}), yet its box and every rect / label origin are IDENTICAL \
                 after `theme.spacing` was scaled ×1.5 (definite frame {:.2}×{:.2} and \
                 hugging frame alike, at the stock and the grown type ramp) — its \
                 padding / gaps are private literals, not the ramp",
                inset as f32 / 100.0,
                hug_bounds.2 as f32 / 100.0,
                hug_bounds.3 as f32 / 100.0,
                bounds.2 as f32 / 100.0,
                bounds.3 as f32 / 100.0,
            ));
        }
    }
    eprintln!(
        "geometry-only (no content-sized box with an inset label): {}",
        geometry_only.join(", ")
    );
    assert!(
        offenders.is_empty(),
        "{} widget(s) with a padded content box ignore the `spacing` ramp:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// **A mode-switched constant is not a token read** (card `w3-04`, promoted
/// from the report that used to explain `every_widget_reads_at_least_one_color_role`).
/// A painted colour that moves when ONLY `is_dark` flips and under NO
/// single-role move is a `_LIGHT` / `_DARK` pair picked on the mode bit: a
/// brand that re-colours every role leaves it exactly where it was, and a
/// `with_theme` scope or increase-contrast never reaches it. Derive it from a
/// role the way `defaults::rule` / `wash` / `scroll_thumb` do.
#[test]
fn no_widget_paints_a_mode_switched_constant() {
    let mut variants = all_roles();
    variants.push(Variant::Mode);
    let probes = probe_all(&variants);
    let mut offenders = Vec::new();
    for p in &probes {
        let mode = p.v(Variant::Mode);
        let switched: Vec<u32> = p
            .base
            .colors
            .iter()
            .filter(|k| !mode.colors.contains(k))
            .filter(|k| (0..ROLE_NAMES.len()).all(|i| p.v(Variant::Role(i)).colors.contains(k)))
            .copied()
            .collect();
        if !switched.is_empty() {
            offenders.push(format!(
                "{}: [{}] moves when ONLY `is_dark` flips and under no single-role move",
                p.name,
                hex_list(&switched)
            ));
        }
    }
    assert!(
        offenders.is_empty(),
        "{} widget(s) paint a mode-switched constant — a light/dark pair selected on \
         the mode bit, which no brand, scope or accessibility adaptation reaches:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// ROSTER COMPLETENESS
// ─────────────────────────────────────────────────────────────────────────────

/// Widget types the sweep cannot mount as a standalone leaf, with the reason.
/// This is a ROSTER (structure), not an allow-list of findings.
const NOT_SWEPT: &[(&str, &str)] = &[
    ("Column", "layout primitive — paints no chrome of its own"),
    (
        "ComboboxBody",
        "popup body — opened and audited by the pixel lane's overlay arm",
    ),
    (
        "DropdownBody",
        "popup body — opened and audited by the pixel lane's overlay arm",
    ),
    ("PaletteBody", "CommandPalette popup body — runtime overlay"),
    (
        "ContextMenuWrapper",
        "wrapper — its menu is opened by the pixel lane's overlay arm",
    ),
    (
        "MenuBar",
        "in-window menu-bar overlay painter, no standalone mount",
    ),
    ("Row", "layout primitive"),
    ("Stack", "layout primitive"),
    ("Grid", "layout primitive"),
    ("Spacer", "layout primitive"),
    ("Sticky", "layout wrapper"),
    ("MenuBarGroup", "native menu-bar host, no in-window paint"),
    (
        "ThemeScope",
        "scope wrapper — covered by e2e_theme_scope_reaches_paint",
    ),
    ("CustomPaint", "paints whatever the caller draws"),
    ("ImageWidget", "paints caller pixels"),
    ("TypedChart", "the chart constructors' typed front: it mounts as the `Chart` it builds, whose case the roster sweeps"),
    ("ContentPanel", "the content panel's front: it mounts as the `Column` it composes and paints nothing itself"),
    (
        "FormDialog",
        "needs a FormFields impl — covered through ModalDialog",
    ),
    (
        "FindBar",
        "runtime overlay — covered by the pixel lane's overlay arm",
    ),
    (
        "CommandPalette",
        "runtime overlay — covered by the pixel lane's overlay arm",
    ),
    ("DockArea", "needs a DockLayout + registered panels"),
    ("DockPanel", "only paints inside a DockArea"),
    ("ColumnView", "needs a full TreeModel fixture"),
    ("SheetView", "grid substrate — own conformance family"),
    ("InlineFilePicker", "reads the file system"),
    ("RichDocArea", "document tier — own conformance family"),
    ("ChipGroup", "composes Chip"),
    ("BadgedWidget", "composes Badge over a child"),
];

/// Identifiers the crate root re-exports (`pub use …`) — the PUBLIC surface.
fn public_exports() -> BTreeSet<String> {
    let lib =
        fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs")).unwrap();
    let mut out = BTreeSet::new();
    let mut in_use = false;
    for l in xtask::walk::lex(&lib)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
    {
        let code = l;
        if code.trim_start().starts_with("pub use ") {
            in_use = true;
        }
        if in_use {
            for tok in code.split(|c: char| !(c.is_alphanumeric() || c == '_')) {
                if tok
                    .chars()
                    .next()
                    .map(|c| c.is_uppercase())
                    .unwrap_or(false)
                {
                    out.insert(tok.to_string());
                }
            }
            if code.contains(';') {
                in_use = false;
            }
        }
    }
    out
}

fn widget_impls_in_src() -> BTreeSet<String> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().map(|x| x == "rs").unwrap_or(false) {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    walk(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    let mut out = BTreeSet::new();
    for f in files {
        let text = fs::read_to_string(&f).unwrap();
        let mut in_tests = false;
        let lines: Vec<&str> = text.lines().collect();
        for (i, l) in lines.iter().enumerate() {
            let t = l.trim_start();
            if t.starts_with("#[cfg(")
                && t.contains("test")
                && (1..=2).any(|k| {
                    lines
                        .get(i + k)
                        .map(|n| n.trim_start().starts_with("mod "))
                        .unwrap_or(false)
                })
            {
                in_tests = true;
            }
            if in_tests || !t.starts_with("impl") {
                continue;
            }
            if let Some(idx) = t.find(" Widget for ") {
                let ty: String = t[idx + " Widget for ".len()..]
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                if !ty.is_empty() && ty != "Box" {
                    out.insert(ty);
                }
            }
        }
    }
    out
}

#[test]
fn every_widget_type_is_in_the_roster() {
    // Ordinary detached presenters use the shared real hover/deadline/slide
    // fixtures. Their declared type is checked against the mounted tree by
    // the pixel lane, which also retains its nonempty and brand-delta verdicts.
    let cases = roster();
    let presenters = crate::style_support::overlay::overlay_cases();
    let swept: BTreeSet<&str> = cases
        .iter()
        .map(|c| c.type_name)
        .chain(
            presenters
                .iter()
                .filter_map(|c| c.presenter_type)
                .map(|name| crate::style_support::overlay::short(name())),
        )
        .collect();
    let excused: BTreeSet<&str> = NOT_SWEPT.iter().map(|(n, _)| *n).collect();
    let public = public_exports();
    let impls: BTreeSet<String> = widget_impls_in_src()
        .into_iter()
        .filter(|t| public.contains(t))
        .collect();
    let missing: Vec<&String> = impls
        .iter()
        .filter(|t| !swept.contains(t.as_str()) && !excused.contains(t.as_str()))
        .collect();
    let stale: Vec<&&str> = excused.iter().filter(|t| !impls.contains(**t)).collect();
    assert!(
        missing.is_empty() && stale.is_empty(),
        "the style-sweep roster drifted from the crate's PUBLIC `impl Widget for` set.\n\
         widget types with NO roster case (add a real leaf or typed presenter case, \
         or a `NOT_SWEPT` line with the reason): {missing:?}\n\
         `NOT_SWEPT` lines naming a type that no longer exists: {stale:?}"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// DISCRIMINATOR CONTROLS
// ─────────────────────────────────────────────────────────────────────────────

/// The mounted probe threads the theme AND the per-role mover is surgical:
/// `Button` fills with `primary`, moves when ONLY `primary` moves, and does
/// not move when ONLY `error` moves.
#[test]
fn control_button_reads_primary_and_not_error() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let a = brand_a();
        let build: fn() -> Box<dyn Widget> = || Box::new(openapp_widgets::button("OK"));
        let base = mounted_frame(&a, build);
        assert!(
            base.colors.contains(&rgba_key(a.primary)),
            "Button must fill with the brand's `primary` {:?}; painted [{}]",
            a.primary,
            hex_list(&base.colors)
        );
        assert!(
            !base.colors.contains(&rgba_key(Theme::light().primary)),
            "the stock light `primary` leaked — the runtime is not honouring `subscribe_theme`"
        );
        assert_ne!(
            mounted_frame(&with_role_moved(&a, 0), build).colors,
            base.colors
        );
        assert_eq!(
            mounted_frame(&with_role_moved(&a, 6), build).colors,
            base.colors
        );
        assert!(
            base.labels.contains_key("OK"),
            "the label's cache key must be readable: {:?}",
            base.labels
        );
        assert_eq!(base.labels["OK"].2, rgba_key(a.on_primary));
    });
}

/// A synthetic widget that fills a literal and rounds with a literal is
/// caught by every arm that applies: no role read, Foreign + constant, and a
/// radius the ramp does not move.
#[test]
fn control_synthetic_literal_widget_is_caught() {
    on_main(|| {
        let build: fn() -> Box<dyn Widget> = || {
            Box::new(custom_paint(
                Size {
                    width: 80.0,
                    height: 40.0,
                },
                |p, size| {
                    p.fill_rrect(
                        openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                            0.0,
                            0.0,
                            size.width,
                            size.height,
                        ),
                        7.0,
                        &openapp_paint::Paint::<openapp_geo::space::Local>::Solid(Color::rgb(
                            1, 2, 3,
                        )),
                    );
                },
            ))
        };
        let a = brand_a();
        let base = mounted_frame(&a, build);
        assert_eq!(base.colors, BTreeSet::from([0x0102_03FFu32]));
        assert_eq!(base.radii, BTreeSet::from([700u32]));
        for i in 0..ROLE_NAMES.len() {
            assert_eq!(
                mounted_frame(&with_role_moved(&a, i), build).colors,
                base.colors
            );
        }
        assert_eq!(
            mounted_frame(&with_radius_moved(&a), build).radii,
            base.radii
        );
        let oracle = Oracle::for_theme(&a, &[]);
        assert_eq!(oracle.classify(Color::rgb(1, 2, 3)), Class::Foreign);
        assert_eq!(oracle.classify(a.surface.with_alpha(0x40)), Class::Token);
        // A role-derived border is a Token (rule-stragglers: the control
        // border is `on_background` at an alpha, no longer a mode constant).
        assert_eq!(oracle.classify(defaults::border(&a)), Class::Token);
        // A pack value no role yields (the dialog scrim's shadow ink) is Pack.
        // (Card `w3-03` retired the segmented-indicator pair this used to read:
        // the pill is `raised_surface`, here brand A's `surface` role.)
        assert_eq!(oracle.classify(defaults::scrim(&a)), Class::Pack);
        assert_eq!(oracle.classify(defaults::raised_surface(&a)), Class::Token);
        assert_eq!(oracle.classify(defaults::neutral_fill(&a)), Class::Token);
        assert_eq!(
            oracle.classify(palette::COLOR_PICKER_NONE_SEED),
            Class::Palette
        );
        assert_eq!(
            Oracle::for_theme(&a, &[Color::rgb(1, 2, 3)]).classify(Color::rgb(1, 2, 3)),
            Class::Content
        );
        for (x, y) in roles(&a).iter().zip(roles(&brand_b()).iter()) {
            assert_ne!(rgb_key(*x), rgb_key(*y), "brand roles must differ pairwise");
        }
        // A 40px-tall pill (radius 20) is geometry, not a literal radius.
        let pill: fn() -> Box<dyn Widget> = || {
            Box::new(custom_paint(
                Size {
                    width: 80.0,
                    height: 40.0,
                },
                |p, size| {
                    p.fill_rrect(
                        openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                            0.0,
                            0.0,
                            size.width,
                            size.height,
                        ),
                        20.0,
                        &openapp_paint::Paint::<openapp_geo::space::Local>::Solid(Color::rgb(
                            1, 2, 3,
                        )),
                    );
                },
            ))
        };
        assert!(mounted_frame(&a, pill).radii.is_empty());
        let _ = openapp_geo::space::Point::<openapp_geo::space::Local>::new(0.0, 0.0);
    });
}

// ─────────────────────────────────────────────────────────────────────────────
// INHERITED TEXT PROPERTIES — `text_transform` + `text_decoration` (tt-2).
// ─────────────────────────────────────────────────────────────────────────────

/// One line per label that drops a parent's inherited `text_transform
/// (Uppercase)` / `text_decoration(Underline)`: every keyed label of the
/// unstyled `base` frame must appear in the `styled` frame as its uppercased
/// text, carrying the underline byte.
fn text_property_offenders(name: &str, base: &Frame, styled: &Frame) -> Vec<String> {
    let underline = Some(TextDecoration::Underline.cache_discriminant());
    let mut out = Vec::new();
    // Labels only: content takes no chrome transform (the content arm).
    for text in base.labels.keys().filter(|t| !base.content.contains(*t)) {
        let want = TextTransform::Uppercase.apply(text).into_owned();
        match styled.label_decorations.get(&want) {
            None => out.push(format!(
                "{name}: label {text:?} is not shaped as {want:?} under a parent \
                 `.text_transform(Uppercase)`{}",
                if styled.labels.contains_key(text) {
                    " — it is still shaped verbatim"
                } else {
                    ""
                }
            )),
            Some(d) if *d != underline => out.push(format!(
                "{name}: label {want:?} carries decoration byte {d:?}, not Underline \
                 ({underline:?}), under a parent `.text_decoration(Underline)`"
            )),
            Some(_) => {}
        }
    }
    out
}

/// A parent's `.text_transform(..)` and `.text_decoration(..)` reach every
/// label: both are INHERITED `Styled` properties (`cascade.rs`), so a label
/// that shapes its text without them has silently dropped a documented
/// builder the app called.
#[test]
fn inherited_text_transform_and_decoration_reach_every_label() {
    let probes: Vec<(&'static str, Frame, Frame)> = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let theme = brand_a();
        roster()
            .iter()
            .map(|case: &Case| {
                let styled = mounted_case_mode(&theme, case, false, true);
                (case.name, mounted_case(&theme, case), styled)
            })
            .collect()
    });
    let mut offenders = Vec::new();
    for (name, base, styled) in &probes {
        offenders.extend(text_property_offenders(name, base, styled));
    }
    assert!(
        offenders.is_empty(),
        "{} label(s) drop an inherited text property (`text_transform` / \
         `text_decoration` are INHERITED `Styled` properties — a parent's value \
         reaches every label in its subtree):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// Both source and gutter paragraphs must stay observable through the content
/// door. This is an additional positive oracle over the shared roster recipes;
/// it grants no exemption from the token, ink, geometry, or typography sweeps.
#[test]
fn code_editor_line_typography_contract() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let cases = roster();
        let editors: Vec<_> = cases
            .iter()
            .filter(|case| case.name == "CodeArea")
            .collect();
        assert_eq!(editors.len(), 1, "one canonical populated CodeArea fixture");
        let case = editors[0];
        let theme = brand_a();
        let check = |frame: &Frame, family: &str, size: u32| {
            let wanted: BTreeSet<&str> = ["1", "fn main() {}"].into_iter().collect();
            let seen: BTreeSet<&str> = frame.labels.keys().map(String::as_str).collect();
            assert_eq!(seen, wanted, "both source line and gutter must be recorded");
            assert_eq!(
                frame.keyless_paragraphs, 0,
                "actual shaped inputs remain observable"
            );
            let content: BTreeSet<&str> = frame.content.iter().map(String::as_str).collect();
            assert_eq!(
                content, wanted,
                "LineShapeCache must stamp body and gutter as Content"
            );
            for text in wanted {
                let (seen_family, seen_size, _) = &frame.labels[text];
                assert_eq!(seen_family, family, "{text}: resolved code content family");
                assert_eq!(*seen_size, size, "{text}: resolved code content size");
                assert_eq!(
                    frame.label_decorations.get(text),
                    Some(&None),
                    "{text}: no chrome decoration"
                );
            }
        };
        check(&mounted_case(&theme, case), "monospace-ui", 1300);
        check(
            &mounted_case(&with_font_family_moved(&theme), case),
            "monospace-ui",
            1300,
        );
        check(
            &mounted_case(&with_type_scale_moved(&theme), case),
            "monospace-ui",
            1300,
        );
        check(
            &mounted_case_mode(&theme, case, false, true),
            "monospace-ui",
            1300,
        );
        // The code-family token and explicit declarations must reach BOTH
        // actual paragraphs; a frozen face, missing gutter, or bypass is red.
        let mut code_theme = theme.clone();
        code_theme.code_font_family = "Times New Roman".into();
        check(&mounted_case(&code_theme, case), "Times New Roman", 1300);
        let own_family = mounted_frame(&code_theme, || {
            Box::new(
                openapp_widgets::code_area(openapp_text::EditHistory::new(
                    openapp_text::GapBuffer::from("fn main() {}".to_owned()),
                ))
                .font_family("monospace-ui"),
            )
        });
        check(&own_family, "monospace-ui", 1300);
        let own_size = mounted_frame(&theme, || {
            Box::new(
                openapp_widgets::code_area(openapp_text::EditHistory::new(
                    openapp_text::GapBuffer::from("fn main() {}".to_owned()),
                ))
                .font_size(21.0),
            )
        });
        check(&own_size, "monospace-ui", 2100);
    });
}

/// Discriminator control for [`text_property_offenders`]: a verbatim label, a
/// transformed-but-undecorated label and a vanished label are each caught; a
/// transformed, underlined label is not.
#[test]
fn control_text_property_detector() {
    let frame = |labels: &[(&str, Option<u8>)]| {
        let mut f = Frame::default();
        for (t, d) in labels {
            f.labels.insert(t.to_string(), (String::new(), 0, 0));
            f.label_decorations.insert(t.to_string(), *d);
        }
        f
    };
    let base = frame(&[("hello", None)]);
    let good = frame(&[("HELLO", Some(1))]);
    assert!(text_property_offenders("W", &base, &good).is_empty());
    let verbatim = text_property_offenders("W", &base, &frame(&[("hello", Some(1))]));
    assert_eq!(verbatim.len(), 1);
    assert!(
        verbatim[0].contains("still shaped verbatim"),
        "{verbatim:?}"
    );
    let bare = text_property_offenders("W", &base, &frame(&[("HELLO", None)]));
    assert_eq!(bare.len(), 1);
    assert!(bare[0].contains("not Underline"), "{bare:?}");
    let gone = text_property_offenders("W", &base, &Frame::default());
    assert_eq!(gone.len(), 1);
    assert!(!gone[0].contains("verbatim"), "{gone:?}");
}

/// One line per CONTENT paragraph (card `w5-74`) that takes chrome typography:
/// under a parent `.text_transform(Uppercase)` + `.text_decoration(Underline)`
/// it must still be shaped verbatim, undecorated, and stamped content; under a
/// ×1.5 `type_scale` it must keep its size (the content channel, not the ramp).
fn content_offenders(
    name: &str,
    recipe: Option<crate::style_support::roster::ContentFontRecipe>,
    base: &Frame,
    styled: &Frame,
    ramped: &Frame,
) -> Vec<String> {
    let mut out = Vec::new();
    for text in &base.content {
        match styled.label_decorations.get(text) {
            None => out.push(format!(
                "{name}: content {text:?} is not shaped verbatim under a parent \
                 `.text_transform(Uppercase)` — it took the chrome transform"
            )),
            Some(Some(d)) => out.push(format!(
                "{name}: content {text:?} carries decoration byte {d} under a parent \
                 `.text_decoration(Underline)` — it took the chrome decoration"
            )),
            Some(None) if !styled.content.contains(text) => out.push(format!(
                "{name}: content {text:?} is shaped as a LABEL under a styled parent"
            )),
            Some(None) => {}
        }
        let size = base.labels.get(text).map(|l| l.1);
        // A windowed list fits its box and windows by its row pitch, which
        // follows the type ramp: the ramped frame shows FEWER rows. A text the
        // ramped frame does not show has no ramped size to check; the control
        // below keeps the ramp arm from going vacuous.
        let ramped_size = ramped.labels.get(text).map(|l| l.1);
        match recipe {
            None => out.push(format!(
                "{name}: content {text:?} has no declared font recipe"
            )),
            Some(recipe) => {
                let theme = brand_a();
                let expected = recipe.size(&theme);
                let expected_ramped = recipe.size(&themed(&theme, Variant::TypeScale));
                if size != Some(expected) || ramped_size.is_some_and(|r| r != expected_ramped) {
                    out.push(format!("{name}: content {text:?} violates {recipe:?}: {size:?}/{ramped_size:?}, expected {expected}/{expected_ramped}"));
                }
            }
        }
    }
    if !base.content.is_empty()
        && !base
            .content
            .iter()
            .any(|text| ramped.labels.contains_key(text))
    {
        out.push(format!("{name}: no content paragraph of the base frame is painted under the ×1.5 type ramp — the ramp arm checked nothing"));
    }
    out
}

/// Content takes no chrome typography (card `w5-74`, the content-vs-label
/// rule): a model value a host paints is shaped verbatim, undecorated, at its
/// content size, whatever transform / decoration / type ramp the chrome sets.
#[test]
// Row hosts keep their role sizing; each fixture positively pins its
// role/fixed recipe.
fn content_takes_no_chrome_transform_decoration_and_follows_its_font_recipe() {
    let probes: Vec<(
        &'static str,
        Option<crate::style_support::roster::ContentFontRecipe>,
        Frame,
        Frame,
        Frame,
    )> = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let theme = brand_a();
        roster()
            .iter()
            .map(|case: &Case| {
                let build = case.build;
                let styled = mounted_root(&theme, move || {
                    Box::new(
                        container()
                            .text_transform(TextTransform::Uppercase)
                            .text_decoration(TextDecoration::Underline)
                            .body(framed(build())),
                    )
                });
                let ramped = mounted_frame(&themed(&theme, Variant::TypeScale), case.build);
                (
                    case.name,
                    case.content_font_recipe,
                    mounted_frame(&theme, case.build),
                    styled,
                    ramped,
                )
            })
            .collect()
    });
    let mut offenders = Vec::new();
    let mut content = 0usize;
    for (name, recipe, base, styled, ramped) in &probes {
        content += base.content.len();
        offenders.extend(content_offenders(name, *recipe, base, styled, ramped));
    }
    assert!(
        content > 0,
        "harness control: no roster widget painted a content paragraph (SheetView's cell values are content)"
    );
    assert!(
        offenders.is_empty(),
        "{} content paragraph(s) take chrome typography (a model value is content: no \
         inherited transform or decoration, the content size — not the type ramp):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

/// Discriminator control for [`content_offenders`]: transformed, decorated,
/// label-stamped and ramp-sized content are each caught; verbatim,
/// undecorated content at its own size is not.
#[test]
fn control_content_detector() {
    let frame = |rows: &[(&str, Option<u8>, u32, bool)]| {
        let mut f = Frame::default();
        for (t, d, size, is_content) in rows {
            f.labels.insert(t.to_string(), (String::new(), *size, 0));
            f.label_decorations.insert(t.to_string(), *d);
            if *is_content {
                f.content.insert(t.to_string());
            }
        }
        f
    };
    let base = frame(&[("cell", None, 1300, true)]);
    assert!(content_offenders(
        "W",
        Some(crate::style_support::roster::ContentFontRecipe::Fixed(13.0)),
        &base,
        &base,
        &base
    )
    .is_empty());
    assert!(
        !content_offenders("W", None, &base, &base, &base).is_empty(),
        "missing recipe fails"
    );
    let role =
        crate::style_support::roster::ContentFontRecipe::Role(openapp_style::TypeStep::Small);
    assert!(content_offenders(
        "W",
        Some(role),
        &base,
        &base,
        &frame(&[("cell", None, 1950, true)])
    )
    .is_empty());
    assert!(
        !content_offenders("W", Some(role), &base, &base, &base).is_empty(),
        "a stuck role font fails"
    );
    let unshown = content_offenders("W", Some(role), &base, &base, &frame(&[]));
    assert!(
        unshown.len() == 1 && unshown[0].contains("checked nothing"),
        "a ramp frame showing none of the content fails: {unshown:?}"
    );
    let transformed = content_offenders(
        "W",
        Some(crate::style_support::roster::ContentFontRecipe::Fixed(13.0)),
        &base,
        &frame(&[("CELL", None, 1300, true)]),
        &base,
    );
    assert!(
        transformed.len() == 1 && transformed[0].contains("chrome transform"),
        "{transformed:?}"
    );
    let decorated = content_offenders(
        "W",
        Some(crate::style_support::roster::ContentFontRecipe::Fixed(13.0)),
        &base,
        &frame(&[("cell", Some(1), 1300, true)]),
        &base,
    );
    assert!(
        decorated.len() == 1 && decorated[0].contains("chrome decoration"),
        "{decorated:?}"
    );
    let as_label = content_offenders(
        "W",
        Some(crate::style_support::roster::ContentFontRecipe::Fixed(13.0)),
        &base,
        &frame(&[("cell", None, 1300, false)]),
        &base,
    );
    assert!(
        as_label.len() == 1 && as_label[0].contains("as a LABEL"),
        "{as_label:?}"
    );
    let ramped = content_offenders(
        "W",
        Some(crate::style_support::roster::ContentFontRecipe::Fixed(13.0)),
        &base,
        &base,
        &frame(&[("cell", None, 1950, true)]),
    );
    assert!(
        ramped.len() == 1 && ramped[0].contains("violates"),
        "{ramped:?}"
    );
}

/// Keyed label text → (paint origin x, painted width), for the flip witness.
fn painted_labels(m: &MockPainter) -> BTreeMap<String, (f32, f32)> {
    m.paragraph_records
        .iter()
        .filter_map(|rec| {
            let key = rec.cache_key.as_ref()?;
            let (text, ..) = key.paragraph_inputs_for_test();
            Some((text.to_string(), (rec.origin.x, rec.intrinsic_size.width)))
        })
        .collect()
}

/// A `Signal<TextTransform>` flip on a parent RE-SHAPES the labels (they
/// paint the new display text) AND RE-MEASURES them: the sibling to the
/// right moves by exactly the width the labels grew, so the reserved box is
/// the box of the text that is painted.
#[test]
fn text_transform_flip_reshapes_and_remeasures_labels() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let transform = Signal::new(TextTransform::None);
        let mut rt = Runtime::new(WindowId::MAIN);
        rt.subscribe_theme(Signal::new(brand_a()));
        let bound = transform.clone();
        let root: Box<dyn Widget> = rt.scope_run(move || {
            Box::new(
                // `|` has no case, so the transform leaves it verbatim; it sits
                // in the same hugging row right after the two labels.
                openapp_widgets::column().child(
                    container().text_transform(bound).body(
                        openapp_widgets::row()
                            .child(openapp_widgets::text("straße"))
                            .child(openapp_widgets::button("weiß"))
                            .child(openapp_widgets::text("|")),
                    ),
                ),
            )
        });
        let (root, _) = rt.insert_dyn_scoped(root);
        rt.set_root(root);
        // The runtime paints only what is damaged after the first frame, so a
        // frame's labels are the union over its ticks (later ticks win).
        let mut frame = || {
            let mut labels = BTreeMap::new();
            for _ in 0..3 {
                let mut p = MockPainter::default();
                rt.tick(&[], VIEW, &mut p);
                labels.extend(painted_labels(&p));
            }
            labels
        };

        let before = frame();
        transform.set(TextTransform::Uppercase);
        let after = frame();

        for (model, display) in [("straße", "STRASSE"), ("weiß", "WEISS")] {
            assert!(
                before.contains_key(model),
                "fixture: {model:?} painted: {before:?}"
            );
            assert!(
                after.contains_key(display) && !after.contains_key(model),
                "after the flip to Uppercase the label must paint {display:?}, not \
                 {model:?}: {after:?}"
            );
        }
        let grew =
            (after["STRASSE"].1 - before["straße"].1) + (after["WEISS"].1 - before["weiß"].1);
        let moved = after["|"].0 - before["|"].0;
        assert!(
            grew > 1.0,
            "fixture: the uppercase labels must be wider (grew {grew})"
        );
        assert!(
            (moved - grew).abs() < 1.0,
            "the sibling after the labels moved {moved}px but the painted labels grew \
             {grew}px — the measured box is not the box of the painted text"
        );
    });
}

#[test]
fn explicit_scope_matrix_moves_its_own_tokens_and_preserves_outer_isolation() {
    on_main(|| {
        use crate::style_support::new_fixture_support::{self, Contract};
        let cases = roster();
        let case = cases
            .iter()
            .find(|case| matches!(case.fixture_contract, Contract::ExplicitTheme))
            .expect("explicit scope fixture exists");
        assert!(new_fixture_support::observe_static(case.build, case.fixture_contract).is_some(),
            "the original fixed scope still proves outer-brand isolation and missing-scope rejection");
        let base = brand_a();
        let original = mounted_case(&base, case);
        assert!(
            !original.labels.is_empty(),
            "scope companion must produce actual glyph inputs"
        );
        let family = mounted_case(&with_font_family_moved(&base), case);
        let sizes = mounted_case(&with_type_scale_moved(&base), case);
        assert_ne!(
            original.labels, family.labels,
            "own family token changes with the outer brand held fixed"
        );
        assert_ne!(
            original.labels, sizes.labels,
            "own type ramp changes with the outer brand held fixed"
        );
        assert!(
            (0..ROLE_NAMES.len()).any(|role| {
                mounted_case(&with_role_moved(&base, role), case).labels != original.labels
            }),
            "own ink token changes with the outer brand held fixed"
        );
        let invalid = Case {
            scoped_content: None,
            ..roster()
                .into_iter()
                .find(|case| matches!(case.fixture_contract, Contract::ExplicitTheme))
                .unwrap()
        };
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| mounted_case(
                &base, &invalid
            )))
            .is_err(),
            "missing companion cannot silently skip scope coverage"
        );
    });
}

#[test]
fn opened_matrix_contract_requires_the_actual_declared_live_node() {
    on_main(|| {
        use crate::style_support::new_fixture_support::Contract;
        openapp_text::install_default_text_model_registry_factory();
        let case = roster()
            .into_iter()
            .find(|case| matches!(case.fixture_contract, Contract::PopupBody { .. }))
            .expect("popup body fixture exists");
        let good = mounted_case(&brand_a(), &case);
        assert!(good.widget.is_some());
        assert!(
            !good.colors.is_empty() || !good.labels.is_empty(),
            "opened fixture must paint actual ink"
        );
        let wrong = Case {
            type_name: "AbsentDeclaredBody",
            ..case
        };
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| mounted_case(
                &brand_a(),
                &wrong
            )))
            .is_err(),
            "a painted trigger cannot substitute for an absent declared body"
        );
    });
}

#[test]
fn responsive_trigger_cannot_green_a_frozen_observed_body() {
    fn build() -> Box<dyn Widget> {
        Box::new(
            openapp_widgets::column()
                .child(openapp_widgets::text("Responsive trigger"))
                .child(custom_paint(
                    Size {
                        width: 60.0,
                        height: 32.0,
                    },
                    |painter, size| {
                        painter.fill_rect(
                            openapp_geo::space::Rect::new(0.0, 0.0, size.width, size.height),
                            &openapp_paint::Paint::Solid(Color::rgb(7, 19, 31)),
                        );
                    },
                )),
        )
    }
    on_main(|| {
        use crate::style_support::new_fixture_support::Contract;
        let original = roster()
            .into_iter()
            .find(|case| matches!(case.fixture_contract, Contract::CallerPaint))
            .unwrap();
        let case = Case {
            build,
            content: &[],
            fixture_contract: Contract::Mounted,
            ..original
        };
        let theme = brand_a();
        let base = mounted_case(&theme, &case);
        assert!(base.colors.contains(&rgba_key(Color::rgb(7, 19, 31))));
        assert!(
            base.labels.is_empty(),
            "trigger label is outside the observed body"
        );
        let variants = all_roles()
            .into_iter()
            .map(|variant| (variant, mounted_case(&themed(&theme, variant), &case)))
            .collect();
        let probe = Probe {
            name: "frozen body",
            content_font_family: None,
            base,
            variants,
            content: Vec::new(),
        };
        assert!(
            probe.roles_read().is_empty(),
            "frozen body must fail the role-reader requirement despite a responsive trigger"
        );
        let whole = mounted_frame(&theme, build);
        assert!(
            (0..ROLE_NAMES.len()).any(|role| mounted_frame(&with_role_moved(&theme, role), build)
                .labels
                != whole.labels),
            "negative premise: the actual unrelated trigger really responds to a role"
        );
    });
}

#[test]
fn empty_structure_matrix_cases_prove_empty_and_populated_contracts() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        use crate::style_support::new_fixture_support::{self, Contract};
        let cases: Vec<_> = roster()
            .into_iter()
            .filter(|case| matches!(case.fixture_contract, Contract::EmptyStructure))
            .collect();
        assert!(!cases.is_empty());
        for case in cases {
            new_fixture_support::observe_empty(case.build, case.type_name);
            let populated = mounted_case(&brand_a(), &case);
            assert!(
                populated.widget.is_some(),
                "{}: populated companion must be truly allocated",
                case.name
            );
            assert!(
                !populated.colors.is_empty() || !populated.labels.is_empty(),
                "{}: populated companion must paint",
                case.name
            );
            let missing = Case {
                nonempty_companion: None,
                ..case
            };
            assert!(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| mounted_case(
                    &brand_a(),
                    &missing
                )))
                .is_err(),
                "missing populated companion cannot silently skip the matrix"
            );
        }
    });
}

#[test]
fn native_observation_preserves_content_kind_for_raw_and_recorded_paragraphs() {
    on_main(|| {
        use openapp_paint::Painter;
        openapp_text::test_font::install_test_font();
        let make = |text| {
            openapp_text::LaidOutParagraph::from_simple_string(
                text,
                13.0,
                openapp_paint::Color::rgb(0, 0, 0),
                openapp_geo::LayoutDirection::Ltr,
            )
        };
        let raw = make("raw content").with_text_kind(openapp_paint::TextKind::Content);
        let recorded = make("recorded content")
            .with_text_kind(openapp_paint::TextKind::Content)
            .recorded();
        let label = make("chrome label");
        let mut painter = NativePaintRecorder::new();
        let origin = openapp_geo::space::Point::<openapp_geo::space::Committed>::ZERO;
        painter.draw_paragraph(&raw, origin);
        painter.draw_recorded_paragraph(&recorded, origin);
        painter.draw_paragraph(&label, origin);
        let mut frame = Frame::default();
        absorb_native(&mut frame, &painter);
        assert_eq!(
            frame.content,
            BTreeSet::from(["raw content".to_owned(), "recorded content".to_owned()]),
            "native geometry observation must preserve the producer's semantic text kind"
        );
        assert_eq!(
            frame.labels.len(),
            3,
            "both content and chrome glyph inputs stay observable"
        );
        assert!(
            !frame.content.contains("chrome label"),
            "a normal label cannot acquire a content exemption"
        );
    });
}
