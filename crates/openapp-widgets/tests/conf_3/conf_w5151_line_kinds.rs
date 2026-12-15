//! Card `w5-151` (R3, behavioural) — every line ink reads the role of what the
//! line IS, and what a line is is read at runtime.
//!
//! The SITES are every production read of `defaults::rule` / `defaults::handle` / `defaults::track`
//! in openapp-widget and openapp-widgets (a source census; `cfg(test)` code is
//! not a site). Each site's file has a FIXTURE — its widget mounted headless at
//! the stock light theme, configured interactive through its own builder doors
//! (`resizable(true)`, a declared divider, an open popup). The line's PIXELS are
//! found through the role, never a literal: three renders whose `lines` weight
//! for that role differs (stock, opaque, zero); a pixel is the line's when the
//! stock render shows the stock role ink over the zero render's ground AND the
//! opaque render shows the opaque ink over it. Then the KIND:
//!
//! - **part** — the widget's own `cursor_icon` answers a resize cursor ON the
//!   line (the pointer moved there through the harness): a gutter or handle the
//!   user grabs. It reads `handle`.
//! - **track** — across the frames, something other than the line covers some
//!   of its pixels (an indicator moving over it). It reads
//!   `track(indicator, theme)`, with an explicit part probe for zero/opaque
//!   renders (stock unmodified). Its own rule is: the INDICATOR ink — found where
//!   the track's pixels are covered — clears 3:1 against the track it covers
//!   AND against the ground (WCAG 1.4.11). That is its own arm,
//!   `every_indicator_clears_its_track_and_its_ground`.
//! - **decoration** — anything else: a line between things, a frame. It reads
//!   `rule`.
//!
//! The arm's own control: SheetView's body grid is DECORATION — its resize
//! hot zones are the header bands, so the cursor on a body line is the default.
//! A census site whose file has no fixture, or a fixture that finds no line
//! pixel, fails — never a skip.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use openapp_geo::space::Point;
use openapp_geo::Size;
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, CursorIcon, WindowConfig, WindowId};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::Signal;
use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::{defaults, Theme};
use openapp_widget::{HairlineStyle, RingStyle, Widget, WidgetApp};
use openapp_widgets::*;
use openapp_widgets_testkit::on_main;

use super::conf_w701a_every_stored_builder_argument_has_a_reader::BATCH_FILES;

const VIEWPORT: Size = Size {
    width: 600.0,
    height: 400.0,
};
/// Frames per render — enough for an animated indicator to move over a track.
const FRAMES: usize = 6;
/// The clock step between frames (off any lap length, so an indicator moves).
const FRAME_STEP: std::time::Duration = std::time::Duration::from_millis(97);

// ── the source census ──────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Role {
    Rule,
    Handle,
    Track,
}

fn test_only(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        let syn::Meta::List(list) = &a.meta else {
            return false;
        };
        let t = list.tokens.to_string();
        a.path().is_ident("cfg") && t.contains("test") && !t.contains("not")
    })
}

fn scan_tokens(tokens: proc_macro2::TokenStream, out: &mut Vec<(usize, Role)>) {
    use proc_macro2::TokenTree as T;
    let trees: Vec<T> = tokens.into_iter().collect();
    for (i, t) in trees.iter().enumerate() {
        match t {
            T::Group(g) => scan_tokens(g.stream(), out),
            T::Ident(id) if id == "defaults" => {
                let colons = matches!(trees.get(i + 1), Some(T::Punct(p)) if p.as_char() == ':')
                    && matches!(trees.get(i + 2), Some(T::Punct(p)) if p.as_char() == ':');
                let role = match trees.get(i + 3) {
                    Some(T::Ident(r)) if r == "rule" => Some(Role::Rule),
                    Some(T::Ident(r)) if r == "handle" => Some(Role::Handle),
                    Some(T::Ident(r)) if r == "track" => Some(Role::Track),
                    _ => None,
                };
                let called = matches!(trees.get(i + 4), Some(T::Group(g)) if g.delimiter() == proc_macro2::Delimiter::Parenthesis);
                if let (true, Some(role), true) = (colons, role, called) {
                    out.push((id.span().start().line, role));
                }
            }
            _ => {}
        }
    }
}

/// The line ranges of the `cfg(test)` items (modules, impls, fns) of a file.
fn test_ranges(items: &[syn::Item], out: &mut Vec<(usize, usize)>) {
    use syn::spanned::Spanned;
    for item in items {
        let attrs: &[syn::Attribute] = match item {
            syn::Item::Fn(f) => &f.attrs,
            syn::Item::Impl(i) => &i.attrs,
            syn::Item::Mod(m) => &m.attrs,
            syn::Item::Const(c) => &c.attrs,
            syn::Item::Static(s) => &s.attrs,
            _ => &[],
        };
        if test_only(attrs) {
            out.push((item.span().start().line, item.span().end().line));
            continue;
        }
        match item {
            syn::Item::Mod(m) => {
                if let Some((_, inner)) = &m.content {
                    test_ranges(inner, out);
                }
            }
            syn::Item::Impl(i) => {
                for it in &i.items {
                    if let syn::ImplItem::Fn(f) = it {
                        if test_only(&f.attrs) {
                            out.push((f.span().start().line, f.span().end().line));
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

/// file → its (line, role) sites.
fn sites() -> BTreeMap<String, Vec<(usize, Role)>> {
    let root = root();
    let mut out = BTreeMap::new();
    for dir in ["crates/openapp-widgets/src", "crates/openapp-widget/src"] {
        let mut stack = vec![root.join(dir)];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                if p.extension().is_none_or(|x| x != "rs") {
                    continue;
                }
                let src = std::fs::read_to_string(&p).unwrap();
                let file = syn::parse_file(&src).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
                if test_only(&file.attrs) {
                    continue;
                }
                let mut ranges = Vec::new();
                test_ranges(&file.items, &mut ranges);
                let mut found = Vec::new();
                scan_tokens(src.parse().unwrap(), &mut found);
                found.retain(|(line, _)| !ranges.iter().any(|(a, b)| a <= line && line <= b));
                if !found.is_empty() {
                    found.sort();
                    found.dedup();
                    out.insert(
                        p.strip_prefix(&root)
                            .unwrap()
                            .to_string_lossy()
                            .replace(std::path::MAIN_SEPARATOR, "/"),
                        found,
                    );
                }
            }
        }
    }
    out
}

// ── the fixtures ──────────────────────────────────────────────────────────

struct Fixture {
    build: fn() -> Box<dyn Widget>,
    /// Click the widget's trigger after mounting (opens the site's popup).
    opens: bool,
    /// Rest the pointer on the widget's centre after mounting (the site
    /// paints under hover: the chart's crosshair).
    hovers: bool,
}

fn menu() -> MenuDef {
    MenuDef::new(
        "Menu",
        vec![
            MenuItem::item(
                "One",
                None,
                "u48.fixture.crates.openapp-widgets.tests.conf_3.conf_w5151_line_kinds.rs:190",
                openapp_signals::Event::new(),
            ),
            MenuItem::separator(),
            MenuItem::item(
                "Two",
                None,
                "u48.fixture.crates.openapp-widgets.tests.conf_3.conf_w5151_line_kinds.rs:190",
                openapp_signals::Event::new(),
            ),
        ],
    )
}

/// The fixture that exercises `file`'s `role` sites — a file whose line reads
/// a different role per configuration (a resizable Splitter's gutter is a
/// handle, a fixed one's a rule) mounts each configuration.
fn fixture(file: &str, role: Role) -> Option<Fixture> {
    let in_tree = |build: fn() -> Box<dyn Widget>| {
        Some(Fixture {
            build,
            opens: false,
            hovers: false,
        })
    };
    match file.rsplit('/').next().unwrap_or(file) {
        "column_view.rs" => in_tree(|| {
            let mut t = openapp_model::MapTreeModel::<u64, String>::new(1, "root".into());
            t.insert_child(1, 10, "Apples".into()).unwrap();
            t.insert_child(1, 11, "Bananas".into()).unwrap();
            t.insert_child(10, 100, "Granny Smith".into()).unwrap();
            Box::new(
                column_view(t, TreeCell::display)
                    .selection(Signal::new(openapp_model::Selection::single(10))),
            )
        }),
        "command_palette.rs" => in_tree(|| {
            Box::new(
                command_palette::<String>(Signal::new(true))
                    .items(Signal::new(vec!["Alpha".into(), "Beta".into()])),
            )
        }),
        // Chart heat lane A: the value gridlines are decoration (a rule).
        "cartesian.rs" => in_tree(|| {
            Box::new(openapp_widgets::Chart::from(openapp_widgets::bar_chart([
                ("A", 3.0),
                ("B", 5.0),
            ])))
        }),
        // Chart heat lane C: the hover crosshair is decoration (a rule); it
        // paints only while the pointer rests on a line chart's plot.
        "interact.rs" => Some(Fixture {
            build: || {
                Box::new(openapp_widgets::Chart::from(openapp_widgets::line_chart(
                    vec![3.0, 5.0, 4.0, 6.0],
                )))
            },
            opens: false,
            hovers: true,
        }),
        "divider.rs" => in_tree(|| {
            Box::new(
                column()
                    .child(text("above"))
                    .child(divider())
                    .child(text("below")),
            )
        }),
        "group_box.rs" => in_tree(|| Box::new(group_box("Group").body(text("inside")))),
        "menu_bar.rs" => in_tree(|| {
            Box::new(MenuBar::new(MenuDef::new(
                "App",
                vec![MenuItem::submenu(menu())],
            )))
        }),
        "menu_chrome.rs" => Some(Fixture {
            build: || Box::new(column().gap(0.0).child(menu_button(menu()).label("Menu"))),
            opens: true,
            hovers: false,
        }),
        "mod.rs" if file.contains("/number/") => {
            in_tree(|| Box::new(number_field(Signal::new(Some(1.0f64)))))
        }
        "progress.rs" => in_tree(|| Box::new(progress_spinner())),
        "sheet_view.rs" => in_tree(|| {
            let model = SparseGridModel::new();
            model.set_cell(CellAddr::new(2, 1), CellContent::Value(CellValue::Int(42)));
            Box::new(sheet_view(model))
        }),
        "sidebar.rs" => in_tree(|| Box::new(sidebar(text("side")).resizable(true))),
        "splitter.rs" if role == Role::Handle => in_tree(|| {
            Box::new(
                splitter(vec![text("leading"), text("trailing")])
                    .resizable(true)
                    .divider_style(HairlineStyle::new()),
            )
        }),
        "splitter.rs" => in_tree(|| {
            Box::new(
                splitter(vec![text("leading"), text("trailing")])
                    .resizable(false)
                    .divider_style(HairlineStyle::new()),
            )
        }),
        "surface_fallback.rs" => Some(Fixture {
            build: || {
                let options = (0..3u16)
                    .map(|i| (i, format!("Option {i}").into()))
                    .collect::<Vec<_>>();
                Box::new(
                    column()
                        .gap(0.0)
                        .child(dropdown(Signal::new(0u16)).options(options)),
                )
            },
            opens: true,
            hovers: false,
        }),
        "toolbar.rs" => in_tree(|| {
            Box::new(
                toolbar()
                    .child(button("A").variant(ButtonVariant::Toolbar))
                    .separator()
                    .child(button("B").variant(ButtonVariant::Toolbar)),
            )
        }),
        _ => None,
    }
}

// ── the measurement ───────────────────────────────────────────────────────

/// `n` counted frames (w6-06b5: explicit ticks; no clock advance).
fn frames(h: &mut HeadlessHarness<WidgetApp>, n: usize) {
    for _ in 0..n {
        let _ = h.tick();
    }
}

fn mount(
    build: fn() -> Box<dyn Widget>,
    track_override: Option<Color>,
) -> HeadlessHarness<WidgetApp> {
    let mut app = WidgetApp::new(move || {
        WidgetApp::root(stack().child(match track_override {
            Some(ink) => Box::new(progress_spinner().track_style(RingStyle::new().color(ink)))
                as Box<dyn Widget>,
            None => build(),
        }))
    });
    let handle = empty_window_handle_for_test_support(WindowId::MAIN);
    app.window_created(
        WindowId::MAIN,
        &WindowConfig::default().title("w5151"),
        &handle,
    );
    let mut h = openapp_widgets_testkit::MountSpec::new(VIEWPORT)
        .scale_factor(1.0)
        .unpainted()
        .install(app);
    frames(&mut h, 3);
    h
}

fn with_line(role: Role, alpha: u8) -> Theme {
    let mut t = Theme::light();
    match role {
        Role::Rule => t.lines.rule = alpha,
        Role::Handle => t.lines.border = alpha,
        Role::Track => {}
    }
    t
}

fn ink(role: Role, t: &Theme) -> Color {
    match role {
        Role::Rule => defaults::rule(t),
        Role::Handle => defaults::handle(t),
        Role::Track => defaults::track(t.primary, t),
    }
}

/// The frames of `fixture` in `theme` (popup opened), and the live harness.
fn render(
    fixture: &Fixture,
    theme: Theme,
    track_override: Option<Color>,
) -> (Vec<Vec<u8>>, HeadlessHarness<WidgetApp>) {
    let _guard = force_system_theme_for_test(theme);
    let mut h = mount(fixture.build, track_override);
    if fixture.opens {
        let p = trigger_centre(&h.framebuffer_rgba());
        let _ = h.click_at(p);
        frames(&mut h, 3);
        let depth = h
            .app()
            .runtime(WindowId::MAIN)
            .expect("the MAIN runtime")
            .popup_stack_depth();
        assert_eq!(
            depth, 1,
            "precondition: the click at {p:?} opened the fixture's popup"
        );
    }
    if fixture.hovers {
        let p = trigger_centre(&h.framebuffer_rgba());
        let _ = h.mouse_move(p);
        frames(&mut h, 3);
    }
    let mut frames = Vec::new();
    for _ in 0..FRAMES {
        let _ = h.advance(FRAME_STEP);
        frames.push(h.framebuffer_rgba());
    }
    (frames, h)
}

/// The centre of what the mounted (closed) widget paints over the window's
/// ground — its trigger.
fn trigger_centre(frame: &[u8]) -> Point {
    let w = VIEWPORT.width as usize;
    let ground = px(frame, frame.len() / 4 - 1);
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
    for i in 0..frame.len() / 4 {
        if !near(px(frame, i), ground) {
            let (x, y) = (i % w, i / w);
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
    }
    assert!(
        x0 <= x1,
        "precondition: the popup fixture paints its trigger"
    );
    Point::new((x0 + x1) as f32 / 2.0, (y0 + y1) as f32 / 2.0)
}

fn over(src: Color, ground: [u8; 3]) -> [u8; 3] {
    let a = f64::from(src.a()) / 255.0;
    let ch = |s: u8, g: u8| (f64::from(s) * a + f64::from(g) * (1.0 - a)).round() as u8;
    [
        ch(src.r(), ground[0]),
        ch(src.g(), ground[1]),
        ch(src.b(), ground[2]),
    ]
}

fn px(frame: &[u8], i: usize) -> [u8; 3] {
    [frame[i * 4], frame[i * 4 + 1], frame[i * 4 + 2]]
}

fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 2)
}

#[derive(Debug, PartialEq, Eq)]
enum Kind {
    Part,
    Track,
    Decoration,
}

fn resize(c: CursorIcon) -> bool {
    matches!(
        c,
        CursorIcon::EResize
            | CursorIcon::NResize
            | CursorIcon::NeResize
            | CursorIcon::NwResize
            | CursorIcon::SResize
            | CursorIcon::SeResize
            | CursorIcon::SwResize
            | CursorIcon::WResize
            | CursorIcon::EwResize
            | CursorIcon::NsResize
            | CursorIcon::NeswResize
            | CursorIcon::NwseResize
    )
}

/// WCAG 1.4.11 — the bar an indicator clears against its track and its ground.
const INDICATOR_MIN_CONTRAST: f64 = 3.0;

/// A TRACK's measurement: the indicator ink against the track it covers and
/// against the ground.
#[derive(Clone, Copy, Debug)]
struct TrackContrast {
    indicator_on_track: f64,
    indicator_on_ground: f64,
}

/// One line's classification.
struct Classified {
    kind: Kind,
    /// Line pixels found (0 = the fixture did not paint the line).
    pixels: usize,
    /// The share of well-covered line samples on which the widget's cursor is
    /// a resize cursor.
    resize_share: f64,
    /// Set for a TRACK.
    track: Option<TrackContrast>,
}

fn rgb(p: [u8; 3]) -> Color {
    Color::rgb(p[0], p[1], p[2])
}

/// The kind of the `role` line `fixture` paints, with its measurements.
fn classify(fixture: &Fixture, role: Role) -> Classified {
    let stock_theme = Theme::light();
    let stock_alpha = match role {
        Role::Rule => stock_theme.lines.rule,
        Role::Handle => stock_theme.lines.border,
        Role::Track => defaults::track(stock_theme.primary, &stock_theme).a(),
    };
    let (zero, _) = render(
        fixture,
        with_line(role, 0),
        (role == Role::Track).then(|| stock_theme.primary.with_alpha(0)),
    );
    let (opaque, _) = render(
        fixture,
        with_line(role, 0xFF),
        (role == Role::Track).then(|| stock_theme.primary.with_alpha(0xFF)),
    );
    let stock_ink = ink(role, &with_line(role, stock_alpha));
    let opaque_ink = if role == Role::Track {
        stock_theme.primary
    } else {
        ink(role, &with_line(role, 0xFF))
    };
    let (stock, mut h) = render(fixture, with_line(role, stock_alpha), None);
    let n = (VIEWPORT.width * VIEWPORT.height) as usize;
    let alpha = f64::from(stock_ink.a()) / f64::from(opaque_ink.a().max(1));
    // A role pixel at ANY coverage `c`: stock − ground = c·a·(ink − ground) and
    // opaque − ground = c·(ink − ground), so their ratio is the stock alpha `a`
    // whatever the antialiased coverage. Returns the coverage, or None.
    let coverage = |k: usize, i: usize| -> Option<f64> {
        let (g, st, op) = (px(&zero[k], i), px(&stock[k], i), px(&opaque[k], i));
        let full = over(opaque_ink, g);
        let span = (0..3)
            .map(|c| (f64::from(full[c]) - f64::from(g[c])).abs())
            .fold(0.0, f64::max);
        let dop = (0..3)
            .map(|c| f64::from(op[c]) - f64::from(g[c]))
            .collect::<Vec<_>>();
        let dst = (0..3)
            .map(|c| f64::from(st[c]) - f64::from(g[c]))
            .collect::<Vec<_>>();
        let c = dop.iter().map(|d| d.abs()).fold(0.0, f64::max);
        if span < 16.0 || c < 8.0 {
            return None;
        }
        let ratio_ok = (0..3).all(|ch| (dst[ch] - alpha * dop[ch]).abs() <= 3.0);
        ratio_ok.then_some(c / span)
    };
    let sets: Vec<BTreeMap<usize, f64>> = (0..FRAMES)
        .map(|k| {
            (0..n)
                .filter_map(|i| coverage(k, i).map(|c| (i, c)))
                .collect()
        })
        .collect();
    let union: BTreeSet<usize> = sets.iter().flat_map(|m| m.keys().copied()).collect();
    let done = |kind, resize_share, track| Classified {
        kind,
        pixels: union.len(),
        resize_share,
        track,
    };
    if union.is_empty() {
        return done(Kind::Decoration, 0.0, None);
    }
    // part: the widget's own cursor answers a resize cursor ON the line — on
    // every well-covered sample, so the line IS the grab target along its run.
    let last: Vec<usize> = sets[FRAMES - 1]
        .iter()
        .filter(|(_, c)| **c >= 0.5)
        .map(|(i, _)| *i)
        .collect();
    let step = (last.len() / 48).max(1);
    let (mut sampled, mut resizing) = (0usize, 0usize);
    for &i in last.iter().step_by(step) {
        let p = Point::new(
            (i % VIEWPORT.width as usize) as f32 + 0.5,
            (i / VIEWPORT.width as usize) as f32 + 0.5,
        );
        let _ = h.mouse_move(p);
        frames(&mut h, 1);
        sampled += 1;
        if resize(h.last_resolved_cursor()) {
            resizing += 1;
        }
    }
    let share = if sampled == 0 {
        0.0
    } else {
        resizing as f64 / sampled as f64
    };
    if sampled > 0 && resizing == sampled {
        return done(Kind::Part, share, None);
    }
    // track: another ink moves over the line — a line pixel that some frame
    // shows the role on, and another frame shows covered (the role no longer
    // reaches it) by an ink that is not the ground it had.
    // The indicator ink is the covering ink at its fullest — the covered pixel
    // farthest from the ground it hides; the track is the stock role ink
    // over that ground.
    let mut indicator: Option<(f64, Color, Color)> = None;
    for &i in &union {
        let Some(j) = sets.iter().position(|m| m.contains_key(&i)) else {
            continue;
        };
        let ground = px(&zero[j], i);
        for k in 0..FRAMES {
            let cover = px(&zero[k], i);
            if !sets[k].contains_key(&i) && near(px(&opaque[k], i), cover) && !near(cover, ground) {
                let on_ground = rgb(cover).contrast_against(rgb(ground));
                if indicator.is_none_or(|(best, _, _)| on_ground > best) {
                    indicator = Some((on_ground, rgb(cover), rgb(over(stock_ink, ground))));
                }
            }
        }
    }
    if let Some((on_ground, ink, track)) = indicator {
        let measured = TrackContrast {
            indicator_on_track: ink.contrast_against(track),
            indicator_on_ground: on_ground,
        };
        return done(Kind::Track, share, Some(measured));
    }
    done(Kind::Decoration, share, None)
}

// ── the arms ──────────────────────────────────────────────────────────────

/// The text model registry, the test font and the widget catalog every mount needs.
fn setup() {
    openapp_text::install_default_text_model_registry_factory();
    openapp_text::test_font::install_test_font();
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_widget::animation::set_reduce_motion_for_test(false);
}

/// What the arm finds over the census sites in (or out of) the batch-7/8 files.
struct Findings {
    /// A line whose ink is not the role of what it is.
    roles: Vec<String>,
    /// An indicator that does not clear its track or its ground.
    tracks: Vec<String>,
    /// How many TRACK lines were measured.
    tracks_seen: usize,
}

fn findings(batch: bool) -> Findings {
    setup();
    let census = sites();
    assert!(
        census.len() >= 10,
        "precondition: the census sees the line inks' consumers: {census:?}"
    );
    let (mut out, mut tracks, mut tracks_seen) = (Vec::new(), Vec::new(), 0);
    let mut evidence = String::from(
        "# w5-151 — line kinds (runtime)\n\n| file | sites | kind | line pixels | resize cursor on the line | indicator on track | indicator on ground |\n|---|---|---|---|---|---|---|\n",
    );
    for (file, sites) in &census {
        if BATCH_FILES.contains(&file.as_str()) != batch {
            continue;
        }
        let lines: Vec<String> = sites.iter().map(|(l, r)| format!("{l} {r:?}")).collect();
        for role in sites.iter().map(|(_, r)| *r).collect::<BTreeSet<_>>() {
            let Some(fx) = fixture(file, role) else {
                out.push(format!(
                    "{file} ({}) — no fixture mounts this site: a census site is never skipped",
                    lines.join(", ")
                ));
                continue;
            };
            let Classified {
                kind,
                pixels,
                resize_share: share,
                track,
            } = classify(&fx, role);
            let (on_track, on_ground) = track.map_or(("".into(), "".into()), |t| {
                (
                    format!("{:.2}", t.indicator_on_track),
                    format!("{:.2}", t.indicator_on_ground),
                )
            });
            evidence.push_str(&format!(
                "| {file} | {} | {kind:?} | {pixels} | {:.0} % | {on_track} | {on_ground} |\n",
                lines.join(", "),
                share * 100.0
            ));
            if let Some(t) = track {
                tracks_seen += 1;
                for (what, r) in [
                    ("the track it covers", t.indicator_on_track),
                    ("the ground", t.indicator_on_ground),
                ] {
                    if r < INDICATOR_MIN_CONTRAST {
                        tracks.push(format!(
                            "{file} ({}): the indicator over this `{}` track is {r:.2}:1 against {what} (< {INDICATOR_MIN_CONTRAST})",
                            lines.join(", "),
                            format!("{role:?}").to_lowercase()
                        ));
                    }
                }
            }
            if pixels == 0 {
                out.push(format!("{file}: the fixture paints no `{role:?}` line pixel — the site is not exercised"));
                continue;
            }
            let wanted = match kind {
                Kind::Part => Some(Role::Handle),
                Kind::Decoration => Some(Role::Rule),
                Kind::Track => Some(Role::Track),
            };
            if let Some(w) = wanted {
                if w != role {
                    for (l, r) in sites.iter().filter(|(_, r)| *r == role) {
                        out.push(format!(
                            "{file}:{l} reads `defaults::{}` but the line is a {kind:?} (runtime) — it reads `defaults::{}`",
                            format!("{r:?}").to_lowercase(),
                            format!("{w:?}").to_lowercase()
                        ));
                    }
                }
            }
        }
    }
    let dir = root().join("target/style-axes-evidence/w5-151");
    std::fs::create_dir_all(&dir).unwrap();
    let name = if batch {
        "line-kinds-batch.md"
    } else {
        "line-kinds.md"
    };
    std::fs::write(dir.join(name), evidence).unwrap();
    Findings {
        roles: out,
        tracks,
        tracks_seen,
    }
}

// SEAM-TEST-TAXONOMY: cell=THEME × L6; kind=guard; mechanism=w5-151 R3 — every production read of defaults::rule / defaults::handle outside the batch-7/8 files is mounted; its line's pixels (found through the role) are a PART when the widget's own cursor_icon answers a resize cursor on them (reads handle), DECORATION otherwise (reads rule); a site with no fixture or no line pixel fails
#[test]
fn every_line_reads_the_role_of_what_it_is() {
    let f = on_main(|| findings(false).roles);
    assert!(
        f.is_empty(),
        "w5-151 R3 — a line ink that does not match what the line is:\n  {}",
        f.join("\n  ")
    );
}

// SEAM-TEST-TAXONOMY: cell=THEME × L6; kind=guard; mechanism=w5-151 R3 — the same over the batch-7/8 files (the splitter gutter: a resizable Splitter's is a part, a fixed one's a decoration)
#[test]
fn every_line_in_the_batch_files_reads_the_role_of_what_it_is() {
    let f = on_main(|| findings(true).roles);
    assert!(
        f.is_empty(),
        "w5-151 R3 — a line ink that does not match what the line is (batch files):\n  {}",
        f.join("\n  ")
    );
}

// SEAM-TEST-TAXONOMY: cell=THEME × L6; kind=guard; mechanism=w5-151 R3 (b) — every census line that is a TRACK (another ink moves over its pixels across frames): the indicator ink, found where the track is covered, clears 3:1 against the track it covers and against the ground
#[test]
fn every_indicator_clears_its_track_and_its_ground() {
    let (tracks, seen) = on_main(|| {
        let (a, b) = (findings(false), findings(true));
        ([a.tracks, b.tracks].concat(), a.tracks_seen + b.tracks_seen)
    });
    assert!(
        seen > 0,
        "precondition: the census holds a track (the spinner's)"
    );
    assert!(
        tracks.is_empty(),
        "w5-151 R3 (b) — an indicator that does not clear its track:\n  {}",
        tracks.join("\n  ")
    );
}

// SEAM-TEST-TAXONOMY: cell=THEME × L6; kind=guard; mechanism=w5-151 R3 control — SheetView's body grid is DECORATION: its resize hot zones are the header bands, so the cursor on a body grid line is the default; the arm discriminates
#[test]
fn the_sheet_body_grid_is_decoration_the_arm_discriminates() {
    let (kind, pixels, share) = on_main(|| {
        setup();
        let fx = fixture("crates/openapp-widgets/src/sheet_view.rs", Role::Rule)
            .expect("the sheet fixture");
        let c = classify(&fx, Role::Rule);
        (c.kind, c.pixels, c.resize_share)
    });
    assert!(pixels > 0, "precondition: the sheet paints its body grid");
    assert!(
        share < 1.0,
        "precondition: some of the sheet's grid line is not a resize hot zone ({:.0} %)",
        share * 100.0
    );
    assert_eq!(
        kind,
        Kind::Decoration,
        "the sheet's body grid lines are decoration (cursor Default on them)"
    );
}
